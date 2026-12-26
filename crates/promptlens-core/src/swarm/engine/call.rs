//! Uma chamada do plano: cota, gravação antes da rede, conferências, máscara e desfecho.

use super::review::invalidate_dependents;
use super::stream_redact::StreamingRedactor;
use super::*;
use crate::runtime::race_cancel;
use crate::swarm::agent::{SwarmCall, SwarmCallError};
use crate::swarm::prompts;
use std::time::Duration;
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::JoinSet;

/// Trecho novo, em bytes, antes de mascarar e mostrar a parcial outra vez.
const PARTIAL_STEP: usize = 80;
/// Intervalo mínimo, em milissegundos, entre atualizações parciais após a primeira.
const PARTIAL_INTERVAL_MS: i64 = 100;
/// Tempo para a chamada cancelada se encerrar (matar o processo do CLI) antes de ser derrubada.
const CANCEL_GRACE: Duration = Duration::from_millis(1500);

/// Um pedido do roteiro. `step` identifica a posição: se ela já produziu artefato, a retomada o reaproveita.
pub(super) struct Order {
    pub spec: SwarmTaskSpec,
    pub prompt: String,
    pub inputs: Vec<ArtifactRef>,
    pub step: String,
    /// Id do artefato quando não é o da tarefa.
    pub artifact_id: Option<String>,
}

pub(super) enum CallResult {
    Success(Box<SwarmArtifact>),
    QuotaExhausted,
    /// Falhou, ficou com resultado desconhecido ou a execução foi parada; o motivo está no estado.
    Stopped,
}

struct Reserved {
    run_id: String,
    attempt_id: String,
    request_id: String,
}

enum Reservation {
    Ready(Reserved),
    QuotaExhausted,
    Stopped,
}

pub(super) fn refs(artifacts: &[SwarmArtifact]) -> Vec<ArtifactRef> {
    artifacts.iter().map(SwarmArtifact::reference).collect()
}

pub(super) type OutputValidator = Box<dyn FnOnce(&str) -> Result<String, &'static str> + Send>;

pub(super) struct CallOptions {
    pub system_override: Option<String>,
    pub include_plan_context: bool,
    pub validate_output: Option<OutputValidator>,
}

impl Default for CallOptions {
    fn default() -> Self {
        Self {
            system_override: None,
            include_plan_context: true,
            validate_output: None,
        }
    }
}

impl Session {
    pub(super) async fn call(&self, order: Order) -> CallResult {
        self.call_with(order, CallOptions::default()).await
    }

    pub(super) async fn call_with(&self, order: Order, options: CallOptions) -> CallResult {
        if !order.step.is_empty()
            && let Some(done) = self.run().and_then(|run| {
                let done = run.artifacts.iter().rfind(|a| a.step == order.step);
                done.cloned()
            })
        {
            return CallResult::Success(Box::new(done));
        }
        match race_cancel(&self.cancel, Arc::clone(&self.gate).acquire_owned()).await {
            Some(Ok(_permit)) => self.call_once(order, options).await,
            _ => CallResult::Stopped,
        }
    }

    /// Faz os pedidos ao mesmo tempo, até o limite de concorrência, e devolve os textos na ordem pedida.
    pub(super) async fn call_all(&self, orders: Vec<Order>) -> Vec<SwarmArtifact> {
        let mut calls = JoinSet::new();
        for (index, order) in orders.into_iter().enumerate() {
            let session = self.clone();
            calls.spawn(async move { (index, session.call(order).await) });
        }
        let mut done = Vec::new();
        while let Some(result) = calls.join_next().await {
            if let Ok((index, CallResult::Success(artifact))) = result {
                done.push((index, artifact));
            }
        }
        done.sort_by_key(|(index, _)| *index);
        done.into_iter().map(|(_, artifact)| *artifact).collect()
    }

    /// A cota é gasta aqui, antes da rede: pausar, falhar ou ficar incerto nunca abre chamada extra.
    fn reserve(&self, task_id: &str) -> Reservation {
        use SwarmTaskStatus as S;
        let now = self.inner.now();
        self.change_with_partials(|run, unsent, partials| {
            let spent = run.calls_spent >= run.plan.budget.max_calls;
            let run_id = run.id.clone();
            let Some(task) = run.task_mut(task_id) else {
                return Reservation::Stopped;
            };
            // Falha e resultado desconhecido só são repetidos a pedido da pessoa.
            if matches!(task.status, S::Uncertain | S::Failed) {
                return Reservation::Stopped;
            }
            if spent {
                return Reservation::QuotaExhausted;
            }
            let reserved = Reserved {
                run_id,
                attempt_id: self.new_id(),
                request_id: self.new_id(),
            };
            task.status = S::Running;
            task.partial_text.clear();
            if partials.contains_key(task_id) {
                Arc::make_mut(partials).remove(task_id);
            }
            task.last_failure = None;
            task.attempts.push(SwarmAttempt {
                attempt_id: reserved.attempt_id.clone(),
                request_id: reserved.request_id.clone(),
                task_id: task_id.into(),
                number: i32::try_from(task.attempts.len() + 1).unwrap_or(i32::MAX),
                status: S::Running,
                started_at: now,
                finished_at: None,
                failure: None,
                artifact_id: None,
                artifact_version: None,
            });
            unsent.insert(reserved.attempt_id.clone());
            run.calls_spent += 1;
            Reservation::Ready(reserved)
        })
        .unwrap_or(Reservation::Stopped)
    }

    async fn call_once(&self, order: Order, options: CallOptions) -> CallResult {
        let reserved = match self.reserve(&order.spec.id) {
            Reservation::Ready(reserved) => reserved,
            Reservation::QuotaExhausted => return CallResult::QuotaExhausted,
            Reservation::Stopped => return CallResult::Stopped,
        };
        let call = match self
            .prepare(
                &order,
                &reserved,
                options.system_override.as_deref(),
                options.include_plan_context,
            )
            .await
        {
            Ok(call) => call,
            Err(reason) => {
                return self
                    .fail(&order.spec.id, &reserved.attempt_id, reason, true)
                    .await;
            }
        };
        // A partir daqui a chamada conta. Se a execução parou durante a conferência, nada sai.
        let sent = self.change(|_, unsent| unsent.remove(&reserved.attempt_id));
        if sent.is_none() {
            return CallResult::Stopped;
        }
        let answer = match self.send(call, &order.spec.id, &reserved.attempt_id).await {
            Some(answer) => answer,
            None => return CallResult::Stopped,
        };
        let text = answer.and_then(|text| {
            (self.inner.services.redact)(&text).ok_or(SwarmCallError::OutcomeUnknown)
        });
        match text {
            Ok(text) => {
                if let Some(validator) = options.validate_output {
                    match validator(&text) {
                        Ok(canonical) => {
                            self.complete(order, &reserved.attempt_id, canonical).await
                        }
                        Err(reason) => {
                            self.fail(&order.spec.id, &reserved.attempt_id, reason, false)
                                .await
                        }
                    }
                } else {
                    self.complete(order, &reserved.attempt_id, text).await
                }
            }
            Err(error) => {
                self.fail(&order.spec.id, &reserved.attempt_id, error.key(), false)
                    .await
            }
        }
    }

    /// Grava, confere conta e fontes e mascara. O erro é o motivo de nada ter sido enviado.
    async fn prepare(
        &self,
        order: &Order,
        reserved: &Reserved,
        system_override: Option<&str>,
        include_plan_context: bool,
    ) -> Result<SwarmCall, &'static str> {
        const STOPPED: &str = "interrupted";
        if !self.inner.save().await {
            return Err("storage_unavailable");
        }
        let services = &self.inner.services;
        let material = if include_plan_context {
            self.run().ok_or(STOPPED)?.plan.context.clone()
        } else {
            Vec::new()
        };
        if !services.access.is_usable(&order.spec.account) {
            return Err(BLOCK_ACCOUNT);
        }
        if !material.is_empty() {
            let ids: Vec<String> = material.iter().map(|c| c.id.clone()).collect();
            let check = race_cancel(&self.cancel, services.access.check_sources(&ids))
                .await
                .ok_or(STOPPED)?;
            // Relido depois da conferência: a fonte pode ter sido retirada enquanto ela rodava.
            let run = self.run().ok_or(STOPPED)?;
            if run.plan.context.iter().any(|c| c.text.is_empty()) {
                return Err(BLOCK_SOURCE);
            }
            match check {
                SourceCheck::Ok => {}
                SourceCheck::Blocked => return Err(BLOCK_SOURCE),
                SourceCheck::Unconfirmed => return Err(BLOCK_UNCONFIRMED),
            }
        }
        let raw_system = system_override
            .map(str::to_string)
            .unwrap_or_else(|| prompts::system(&order.spec));
        let raw_message = if include_plan_context {
            prompts::context_block(&material) + order.prompt.as_str()
        } else {
            order.prompt.clone()
        };
        let system = (services.redact)(&raw_system);
        let message = (services.redact)(&raw_message);
        let (Some(system), Some(message)) = (system, message) else {
            return Err("mask_failed");
        };
        Ok(SwarmCall {
            request_id: reserved.request_id.clone(),
            run_id: reserved.run_id.clone(),
            account: order.spec.account.clone(),
            model_id: order.spec.model_id.clone(),
            effort: order.spec.effort.clone(),
            system,
            message,
        })
    }

    /// Fala com o modelo mostrando a parcial. `None` se a execução foi parada.
    async fn send(
        &self,
        call: SwarmCall,
        task_id: &str,
        attempt_id: &str,
    ) -> Option<Result<String, SwarmCallError>> {
        let (sender, mut pieces) = unbounded_channel::<String>();
        let (agent, cancel) = (Arc::clone(&self.inner.services.agent), self.cancel.clone());
        // Em tarefa própria, um pânico do agente vira resultado desconhecido em vez de derrubar o roteiro.
        let mut task = JoinSet::new();
        task.spawn(async move {
            let partial = move |text: &str| {
                // Sem ninguém ouvindo, a execução já foi parada.
                let _ = sender.send(text.to_string());
            };
            agent.call(&call, &cancel, &partial).await
        });
        let stopped = async {
            self.cancel.cancelled().await;
            tokio::time::sleep(CANCEL_GRACE).await;
        };
        tokio::pin!(stopped);
        let mut redactor = StreamingRedactor::new();
        let mut shown = 0usize;
        let mut last_shown_at: Option<i64> = None;
        let answer = loop {
            tokio::select! {
                biased;
                Some(piece) = pieces.recv() => {
                    redactor.push(&piece);
                    let now = self.inner.now();
                    let ready_by_time = last_shown_at.is_none_or(|prev| {
                        now < prev || now.saturating_sub(prev) >= PARTIAL_INTERVAL_MS
                    });
                    if shown == 0
                        || (redactor.total_len() - shown >= PARTIAL_STEP && ready_by_time)
                    {
                        shown = redactor.total_len();
                        last_shown_at = Some(now);
                        self.show_partial(task_id, attempt_id, &mut redactor);
                    }
                }
                joined = task.join_next() => break match joined {
                    Some(Ok(answer)) => answer,
                    _ => Err(SwarmCallError::OutcomeUnknown),
                },
                () = &mut stopped => return None,
            }
        };
        // O que sobrou do fluxo continua visível se a resposta não se completar.
        while let Ok(piece) = pieces.try_recv() {
            redactor.push(&piece);
        }
        if answer.is_err() && redactor.total_len() > shown {
            self.show_partial(task_id, attempt_id, &mut redactor);
        }
        (!self.cancel.is_cancelled()).then_some(answer)
    }

    fn show_partial(&self, task_id: &str, attempt_id: &str, redactor: &mut StreamingRedactor) {
        let Some(text) = redactor.redact_preview(&self.inner.services.redact) else {
            return;
        };
        self.update_partial(task_id, attempt_id, text);
    }

    async fn complete(&self, order: Order, attempt_id: &str, content: String) -> CallResult {
        let now = self.inner.now();
        let artifact = self
            .change_with_partials_and_save(|run, partials| {
                let id = order.artifact_id.unwrap_or_else(|| order.spec.id.clone());
                let previous = run.artifacts.iter().filter(|a| a.id == id);
                let version = previous.map(|a| a.version).max().unwrap_or(0) + 1;
                let artifact = SwarmArtifact {
                    id,
                    version,
                    task_id: order.spec.id.clone(),
                    author_role: order.spec.role,
                    account: order.spec.account,
                    model_id: order.spec.model_id,
                    content,
                    input_refs: order.inputs,
                    created_at: now,
                    invalidated: false,
                    step: order.step,
                };
                if partials.contains_key(&order.spec.id) {
                    Arc::make_mut(partials).remove(&order.spec.id);
                }
                if let Some(task) = run.task_mut(&order.spec.id) {
                    task.status = SwarmTaskStatus::Completed;
                    task.latest_artifact_id = Some(artifact.id.clone());
                    task.latest_artifact_version = version;
                    task.partial_text.clear();
                    task.last_failure = None;
                    if let Some(attempt) = task
                        .attempts
                        .iter_mut()
                        .find(|a| a.attempt_id == attempt_id)
                    {
                        attempt.status = SwarmTaskStatus::Completed;
                        attempt.finished_at = Some(now);
                        attempt.artifact_id = Some(artifact.id.clone());
                        attempt.artifact_version = Some(version);
                    }
                }
                run.artifacts.push(artifact.clone());
                if version > 1 {
                    invalidate_dependents(run, &artifact.id, version);
                }
                artifact
            })
            .await;
        artifact.map_or(CallResult::Stopped, |done| {
            CallResult::Success(Box::new(done))
        })
    }

    /// Registra a falha e bloqueia o que depende da tarefa. `refund` devolve a cota do que não saiu.
    async fn fail(
        &self,
        task_id: &str,
        attempt_id: &str,
        reason: &str,
        refund: bool,
    ) -> CallResult {
        let now = self.inner.now();
        let status = if reason == SwarmCallError::OutcomeUnknown.key() {
            SwarmTaskStatus::Uncertain
        } else {
            SwarmTaskStatus::Failed
        };
        let changed = self.change_with_partials(|run, unsent, partials| {
            unsent.remove(attempt_id);
            if refund {
                run.calls_spent -= 1;
            }
            let live_partial = if partials.contains_key(task_id) {
                Arc::make_mut(partials).remove(task_id)
            } else {
                None
            };
            let branch = descendants(&run.plan, task_id);
            for task in &mut run.tasks {
                if task.task_id == task_id {
                    task.status = status;
                    task.last_failure = Some(reason.into());
                    if let Some(partial) = live_partial.as_ref() {
                        task.partial_text = partial.clone();
                    }
                    for a in task
                        .attempts
                        .iter_mut()
                        .filter(|a| a.attempt_id == attempt_id)
                    {
                        a.status = status;
                        a.finished_at = Some(now);
                        a.failure = Some(reason.into());
                    }
                } else if branch.contains(&task.task_id) && task.status == SwarmTaskStatus::Pending
                {
                    task.status = SwarmTaskStatus::Blocked;
                }
            }
        });
        if changed.is_some() {
            self.inner.save().await;
        }
        CallResult::Stopped
    }
}
