//! Uma execução do enxame: comandos da pessoa, cota, gravação antes do envio e retrato para a interface.
//!
//! Cada comando que para ou recomeça a execução abre uma nova época. Uma chamada da época anterior não
//! consegue mais mudar o estado, então resposta tardia nunca é aceita.

mod boost;
mod call;
mod debate;
mod parallel;
mod review;
mod routine;
mod stream_redact;
mod teamwork;

use super::agent::SwarmAgent;
use super::models::*;
use super::plan::{
    PlanValidationError, calls_per_round, can_add_round, estimate_calls, validate_plan,
};
use super::run::*;
use crate::context::CancellationToken;
use crate::fallback::BoxFuture;
pub use crate::remote::SourceCheck;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, watch};

/// Motivo de bloqueio: a conta não está disponível.
pub const BLOCK_ACCOUNT: &str = "account_unavailable";
/// Motivo de bloqueio: a fonte foi revogada ou retirada.
pub const BLOCK_SOURCE: &str = "source_blocked";
/// Motivo de bloqueio: não deu para confirmar o acesso à fonte agora.
pub const BLOCK_UNCONFIRMED: &str = "source_unconfirmed";

/// Conferências feitas antes de cada chamada.
pub trait SwarmAccess: Send + Sync {
    /// A conta pode ser usada agora? Precisa responder na hora, sem rede.
    fn is_usable(&self, account: &AccountRef) -> bool;
    /// Confere o acesso às fontes dos anexos com estes ids. Id que não é de fonte remota vale `Ok`.
    fn check_sources<'a>(&'a self, context_ids: &'a [String]) -> BoxFuture<'a, SourceCheck>;
}

/// Oculta dados sensíveis; `None` se não conseguiu, e então nada é enviado.
pub type Redact = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;
/// Grava a execução e diz se conseguiu. Pode bloquear: o motor chama fora do executor.
pub type Persist = Arc<dyn Fn(&SwarmRun) -> bool + Send + Sync>;

/// O que o motor usa do resto do app.
#[derive(Clone)]
pub struct SwarmServices {
    pub agent: Arc<dyn SwarmAgent>,
    pub access: Arc<dyn SwarmAccess>,
    pub redact: Redact,
    pub ids: Arc<dyn Fn() -> String + Send + Sync>,
    /// Milissegundos desde 1970.
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    pub runtime: Handle,
    /// Aumenta a cada mudança em qualquer execução destes serviços.
    pub bell: watch::Sender<u64>,
    /// Projeto aberto agora; execução de outro projeto não recomeça.
    pub project: Arc<Mutex<Option<SwarmProject>>>,
}

impl SwarmServices {
    /// Serviços do app: máscara de segredos, relógio, ids e runtime compartilhado.
    pub fn new(agent: Arc<dyn SwarmAgent>, access: Arc<dyn SwarmAccess>) -> Self {
        Self {
            agent,
            access,
            redact: Arc::new(|text| Some(crate::context::secrets::redact_secrets(text))),
            ids: Arc::new(crate::storage::new_id),
            clock: Arc::new(crate::storage::now_ms),
            runtime: crate::runtime::shared().handle().clone(),
            bell: watch::Sender::new(0),
            project: Arc::default(),
        }
    }
}

/// Retrato imutável de uma execução.
#[derive(Debug, Clone)]
pub struct SwarmSnapshot {
    /// Aumenta a cada mudança.
    pub revision: u64,
    pub run: Arc<SwarmRun>,
    /// Texto parcial ao vivo por tarefa durante o streaming, sem clonar o `SwarmRun` inteiro.
    pub partials: Arc<HashMap<String, String>>,
}

impl SwarmSnapshot {
    /// Texto parcial atual de uma tarefa, combinando o overlay ao vivo com o estado consolidado.
    pub fn partial_text<'a>(&'a self, task_id: &str) -> &'a str {
        if let Some(live) = self.partials.get(task_id) {
            live.as_str()
        } else {
            self.run
                .task(task_id)
                .map_or("", |t| t.partial_text.as_str())
        }
    }
}

struct Core {
    run: Arc<SwarmRun>,
    partials: Arc<HashMap<String, String>>,
    epoch: u64,
    cancel: CancellationToken,
    /// Tentativas que já gastaram cota mas ainda não chegaram à rede.
    unsent: HashSet<String>,
}

struct Inner {
    services: SwarmServices,
    persist: Persist,
    core: Mutex<Core>,
    view: watch::Sender<SwarmSnapshot>,
    save_lock: Arc<tokio::sync::Mutex<()>>,
}

impl Inner {
    fn core(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> i64 {
        (self.services.clock)()
    }

    fn in_project(&self, plan: &SwarmPlan) -> bool {
        let open = self.services.project.lock();
        plan.belongs_to(open.unwrap_or_else(|e| e.into_inner()).as_ref())
    }

    fn commit(&self, core: &mut Core, mut run: SwarmRun) {
        run.updated_at = self.now();
        core.run = Arc::new(run);
        self.view.send_modify(|view| {
            view.revision += 1;
            view.run = Arc::clone(&core.run);
            view.partials = Arc::clone(&core.partials);
        });
        self.services.bell.send_modify(|n| *n += 1);
    }

    /// Encerra a época atual: as chamadas em curso são canceladas e perdem o acesso ao estado.
    fn next_epoch(core: &mut Core) {
        core.cancel.cancel();
        core.cancel = CancellationToken::new();
        core.epoch += 1;
        core.unsent.clear();
    }

    fn launch(self: &Arc<Self>, core: &mut Core, mut run: SwarmRun) {
        Self::next_epoch(core);
        run.status = SwarmTaskStatus::Running;
        run.outcome = None;
        run.paused = false;
        self.commit(core, run);
        let permits = usize::try_from(core.run.plan.budget.max_concurrency).unwrap_or(1);
        let session = Session {
            inner: Arc::clone(self),
            epoch: core.epoch,
            cancel: core.cancel.clone(),
            gate: Arc::new(Semaphore::new(permits.clamp(1, Semaphore::MAX_PERMITS))),
        };
        let plan = Arc::new(core.run.plan.clone());
        self.services.runtime.spawn(async move {
            if plan.routine.is_some() {
                session.routine(plan).await;
                return;
            }
            match plan.mode {
                SwarmMode::Parallel => session.parallel(plan).await,
                SwarmMode::Boost => session.boost(&plan).await,
                SwarmMode::Teamwork => session.teamwork(&plan).await,
                SwarmMode::Debate => session.debate(plan).await,
            }
        });
    }

    /// Grava sempre o estado mais novo. A trava acompanha a gravação até o fim, mesmo que quem pediu
    /// desista, para uma gravação atrasada não desfazer outra.
    async fn save(self: &Arc<Self>) -> bool {
        let guard = Arc::clone(&self.save_lock).lock_owned().await;
        let inner = Arc::clone(self);
        let task = self.services.runtime.spawn_blocking(move || {
            let _guard = guard;
            let run = snapshot_run_with_partials(&inner.core());
            (inner.persist)(&run)
        });
        task.await.unwrap_or(false)
    }

    fn save_later(self: &Arc<Self>) {
        let inner = Arc::clone(self);
        self.services
            .runtime
            .spawn(async move { inner.save().await });
    }
}

/// Uma execução em andamento ou guardada. Clonar não duplica a execução.
#[derive(Clone)]
pub struct SwarmEngine(Arc<Inner>);

impl SwarmEngine {
    /// Valida o plano e começa a executar.
    pub fn start(
        services: SwarmServices,
        persist: Persist,
        plan: SwarmPlan,
    ) -> Result<Self, Vec<PlanValidationError>> {
        let errors = validate_plan(&plan);
        if !errors.is_empty() {
            return Err(errors);
        }
        let now = (services.clock)();
        let run = SwarmRun {
            id: (services.ids)(),
            status: SwarmTaskStatus::Pending,
            outcome: None,
            paused: false,
            calls_spent: 0,
            iterations_used: 0,
            tasks: plan
                .tasks
                .iter()
                .map(|t| SwarmTaskState::new(&t.id))
                .collect(),
            artifacts: Vec::new(),
            reviews: Vec::new(),
            objections: Vec::new(),
            final_summary: None,
            pending_question: None,
            minority_arguments: Vec::new(),
            owner_answers: Vec::new(),
            created_at: now,
            updated_at: now,
            plan,
        };
        let engine = Self::restore(services, persist, run.clone());
        engine.0.launch(&mut engine.0.core(), run);
        Ok(engine)
    }

    /// Abre uma execução guardada sem enviar nada.
    pub fn restore(services: SwarmServices, persist: Persist, run: SwarmRun) -> Self {
        let run = Arc::new(run);
        let partials: Arc<HashMap<String, String>> = Arc::default();
        Self(Arc::new(Inner {
            services,
            persist,
            view: watch::Sender::new(SwarmSnapshot {
                revision: 0,
                run: Arc::clone(&run),
                partials: Arc::clone(&partials),
            }),
            core: Mutex::new(Core {
                run,
                partials,
                epoch: 0,
                cancel: CancellationToken::new(),
                unsent: HashSet::new(),
            }),
            save_lock: Arc::default(),
        }))
    }

    /// Retrato atual.
    pub fn snapshot(&self) -> SwarmSnapshot {
        self.0.view.borrow().clone()
    }

    /// Estado atual da execução.
    pub fn run(&self) -> Arc<SwarmRun> {
        snapshot_run_with_partials(&self.0.core())
    }

    /// Canal com o retrato mais novo.
    pub fn subscribe(&self) -> watch::Receiver<SwarmSnapshot> {
        self.0.view.subscribe()
    }

    /// Espera o estado atual ir para o disco. Devolve falso se não deu para gravar.
    pub async fn flush(&self) -> bool {
        self.0.save().await
    }

    /// Para as chamadas em curso sem perder o que já ficou pronto.
    pub fn pause(&self) -> bool {
        self.stop(SwarmTaskStatus::Interrupted, |status| {
            status == SwarmTaskStatus::Running
        })
    }

    /// Cancela a execução. A que já terminou não muda.
    pub fn cancel(&self) -> bool {
        self.stop(SwarmTaskStatus::Cancelled, |status| {
            matches!(
                status,
                SwarmTaskStatus::Running | SwarmTaskStatus::Interrupted
            )
        })
    }

    fn stop(&self, status: SwarmTaskStatus, allowed: fn(SwarmTaskStatus) -> bool) -> bool {
        let mut core = self.0.core();
        if !allowed(core.run.status) {
            return false;
        }
        let now = self.0.now();
        let mut run = (*core.run).clone();
        if !core.partials.is_empty() {
            apply_partials(&mut run, &core.partials);
            core.partials = Arc::default();
        }
        for task in &mut run.tasks {
            if task.status != SwarmTaskStatus::Running {
                continue;
            }
            task.status = status;
            for attempt in &mut task.attempts {
                if attempt.status == SwarmTaskStatus::Running {
                    attempt.status = status;
                    attempt.finished_at = Some(now);
                    // Chamada parada antes da rede não foi usada.
                    if core.unsent.contains(&attempt.attempt_id) {
                        run.calls_spent -= 1;
                    }
                }
            }
        }
        run.status = status;
        run.outcome = Some(SwarmOutcome::Interrupted);
        run.paused = status == SwarmTaskStatus::Interrupted;
        Inner::next_epoch(&mut core);
        self.0.commit(&mut core, run);
        drop(core);
        self.0.save_later();
        true
    }

    /// Retoma o que foi parado. Falha e resultado desconhecido pedem [`Self::retry`].
    pub fn resume(&self) -> bool {
        let mut core = self.0.core();
        if !is_stopped(core.run.status) || !self.0.in_project(&core.run.plan) {
            return false;
        }
        let mut run = (*core.run).clone();
        for task in run.tasks.iter_mut().filter(|t| is_stopped(t.status)) {
            task.status = SwarmTaskStatus::Pending;
        }
        self.0.launch(&mut core, run);
        true
    }

    /// Repete uma tarefa e o ramo que depende dela, sem refazer o que já está pronto. O limite de chamadas
    /// cresce só o que falta. Devolve falso se a tarefa não existe, já está pronta ou a execução está andando.
    pub fn retry(&self, task_id: &str) -> bool {
        use SwarmTaskStatus as S;
        let mut core = self.0.core();
        let mut run = (*core.run).clone();
        if run.status == S::Running
            || !self.0.in_project(&run.plan)
            || !run.plan.tasks.iter().any(|t| t.id == task_id)
        {
            return false;
        }
        let Some(target) = run.task(task_id) else {
            return false;
        };
        let ready = target
            .latest_artifact_id
            .as_ref()
            .is_some_and(|id| run.latest_valid_artifact(id).is_some());
        if target.status == S::Completed && ready {
            return false;
        }
        let branch = descendants(&run.plan, task_id);
        // Outro ramo parado continua segurando o que depende dele, até a pessoa repetir esse ramo também.
        let held: HashSet<String> = run
            .tasks
            .iter()
            .filter(|t| t.task_id != task_id && !branch.contains(&t.task_id))
            .filter(|t| matches!(t.status, S::Failed | S::Uncertain))
            .flat_map(|t| descendants(&run.plan, &t.task_id))
            .collect();
        for task in &mut run.tasks {
            let free = !held.contains(&task.task_id);
            let in_branch = branch.contains(&task.task_id)
                && free
                && (is_stopped(task.status) || matches!(task.status, S::Blocked | S::Failed));
            if task.task_id == task_id || in_branch {
                task.status = S::Pending;
                task.last_failure = None;
                task.partial_text.clear();
                if core.partials.contains_key(&task.task_id) {
                    Arc::make_mut(&mut core.partials).remove(&task.task_id);
                }
            } else if is_stopped(task.status) && free {
                // Repetir também retoma o que a pausa tinha parado; senão ficaria sem saída.
                task.status = S::Pending;
            }
        }
        let needed = run.calls_spent.saturating_add(calls_to_retry(&run));
        run.plan.budget.max_calls = run.plan.budget.max_calls.max(needed);
        self.0.launch(&mut core, run);
        true
    }

    /// Entrega a resposta da pessoa à pergunta do árbitro e pede só um novo parecer.
    pub fn answer(&self, text: &str) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        let Some(masked) = (self.0.services.redact)(text.trim()) else {
            return false;
        };
        let mut core = self.0.core();
        if core.run.outcome != Some(SwarmOutcome::NeedsInput) || !self.0.in_project(&core.run.plan)
        {
            return false;
        }
        let mut run = (*core.run).clone();
        let needed = run.calls_spent.saturating_add(1);
        run.plan.budget.max_calls = run.plan.budget.max_calls.max(needed);
        run.pending_question = None;
        run.owner_answers.push(masked);
        self.0.launch(&mut core, run);
        true
    }

    /// Mais uma rodada de correção em Boost ou Teamwork, quando o limite acabou sem aprovação.
    pub fn add_round(&self) -> bool {
        let mut core = self.0.core();
        if !can_add_round(&core.run) || !self.0.in_project(&core.run.plan) {
            return false;
        }
        let mut run = (*core.run).clone();
        let calls = run.calls_spent.saturating_add(calls_per_round(&run.plan));
        let budget = &mut run.plan.budget;
        budget.max_iterations = budget
            .max_iterations
            .max(run.iterations_used)
            .saturating_add(1);
        budget.max_calls = budget.max_calls.max(calls);
        for task in &mut run.tasks {
            if task.status == SwarmTaskStatus::Blocked {
                task.status = SwarmTaskStatus::Pending;
            }
        }
        self.0.launch(&mut core, run);
        true
    }

    /// Apaga do plano o texto do material retirado. As chamadas seguintes ficam bloqueadas.
    pub fn drop_context(&self, matches: impl Fn(&str) -> bool) {
        let mut core = self.0.core();
        let mut run = (*core.run).clone();
        for item in run.plan.context.iter_mut().filter(|c| matches(&c.id)) {
            item.text.clear();
        }
        if run == *core.run {
            return;
        }
        self.0.commit(&mut core, run);
        drop(core);
        self.0.save_later();
    }
}

fn is_stopped(status: SwarmTaskStatus) -> bool {
    matches!(
        status,
        SwarmTaskStatus::Interrupted | SwarmTaskStatus::Cancelled
    )
}

fn calls_to_retry(run: &SwarmRun) -> i32 {
    let plan = &run.plan;
    let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    let pending = |spec: &&SwarmTaskSpec| {
        run.task(&spec.id)
            .is_some_and(|t| t.status == SwarmTaskStatus::Pending)
    };
    match plan.mode {
        SwarmMode::Parallel => count(plan.tasks.iter().filter(pending).count()),
        SwarmMode::Boost => calls_per_round(plan),
        SwarmMode::Teamwork => {
            calls_per_round(plan).max(2 * count(plan.producers().filter(pending).count()))
        }
        // O que já foi proposto e criticado é reaproveitado; o árbitro sempre julga de novo.
        SwarmMode::Debate => {
            let kept = run
                .artifacts
                .iter()
                .filter(|a| !a.invalidated && a.author_role != SwarmRole::Arbiter)
                .count();
            estimate_calls(plan) - count(kept)
        }
    }
}

/// Tudo o que depende de uma tarefa, direta ou indiretamente.
fn descendants(plan: &SwarmPlan, root: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut queue = vec![root.to_string()];
    while let Some(current) = queue.pop() {
        for task in &plan.tasks {
            if task.depends_on.contains(&current) && found.insert(task.id.clone()) {
                queue.push(task.id.clone());
            }
        }
    }
    found
}

/// Fecho de uma execução.
struct Ending {
    status: SwarmTaskStatus,
    outcome: SwarmOutcome,
    summary: Option<String>,
    question: Option<String>,
    minority: Vec<String>,
}

/// Acesso de um roteiro ao estado, válido só enquanto a época dele durar.
#[derive(Clone)]
struct Session {
    inner: Arc<Inner>,
    epoch: u64,
    cancel: CancellationToken,
    gate: Arc<Semaphore>,
}

impl Session {
    /// Estado atual, ou `None` se a execução foi parada ou recomeçada.
    fn run(&self) -> Option<Arc<SwarmRun>> {
        let core = self.inner.core();
        (core.epoch == self.epoch).then(|| Arc::clone(&core.run))
    }

    /// Altera o estado se a época ainda vale. Sem mudança de fato, nada é publicado.
    fn change<T>(&self, edit: impl FnOnce(&mut SwarmRun, &mut HashSet<String>) -> T) -> Option<T> {
        self.change_with_partials(|run, unsent, _| edit(run, unsent))
    }

    fn change_with_partials<T>(
        &self,
        edit: impl FnOnce(&mut SwarmRun, &mut HashSet<String>, &mut Arc<HashMap<String, String>>) -> T,
    ) -> Option<T> {
        let mut core = self.inner.core();
        if core.epoch != self.epoch {
            return None;
        }
        let mut run = (*core.run).clone();
        let partials_before = Arc::clone(&core.partials);
        let core_ref = &mut *core;
        let result = edit(&mut run, &mut core_ref.unsent, &mut core_ref.partials);
        if run != *core.run || !Arc::ptr_eq(&partials_before, &core.partials) {
            self.inner.commit(&mut core, run);
        }
        Some(result)
    }

    /// Atualiza apenas o texto parcial ao vivo sem clonar `SwarmRun` nem compará-lo por inteiro.
    fn update_partial(&self, task_id: &str, attempt_id: &str, text: String) {
        let mut core = self.inner.core();
        if core.epoch != self.epoch {
            return;
        }
        let active = core.run.task(task_id).is_some_and(|task| {
            task.attempts
                .last()
                .is_some_and(|a| a.attempt_id == attempt_id)
        });
        if !active {
            return;
        }
        if core.partials.get(task_id).map(String::as_str) == Some(text.as_str()) {
            return;
        }
        Arc::make_mut(&mut core.partials).insert(task_id.to_string(), text);
        self.inner.view.send_modify(|view| {
            view.revision += 1;
            view.partials = Arc::clone(&core.partials);
        });
        self.inner.services.bell.send_modify(|n| *n += 1);
    }

    async fn change_and_save<T>(&self, edit: impl FnOnce(&mut SwarmRun) -> T) -> Option<T> {
        let result = self.change(|run, _| edit(run))?;
        self.inner.save().await;
        Some(result)
    }

    async fn change_with_partials_and_save<T>(
        &self,
        edit: impl FnOnce(&mut SwarmRun, &mut Arc<HashMap<String, String>>) -> T,
    ) -> Option<T> {
        let result = self.change_with_partials(|run, _, partials| edit(run, partials))?;
        self.inner.save().await;
        Some(result)
    }

    fn new_id(&self) -> String {
        (self.inner.services.ids)()
    }

    fn use_iteration(&self, iteration: i32) {
        self.change(|run, _| run.iterations_used = run.iterations_used.max(iteration));
    }

    async fn finish(&self, ending: impl FnOnce(&SwarmRun) -> Ending) {
        self.change_and_save(|run| {
            let end = ending(run);
            run.status = end.status;
            run.outcome = Some(end.outcome);
            run.final_summary = end.summary;
            run.pending_question = end.question;
            run.minority_arguments = end.minority;
        })
        .await;
    }
}

fn apply_partials(run: &mut SwarmRun, partials: &HashMap<String, String>) {
    for task in &mut run.tasks {
        if let Some(live) = partials.get(&task.task_id) {
            task.partial_text = live.clone();
        }
    }
}

fn snapshot_run_with_partials(core: &Core) -> Arc<SwarmRun> {
    if core.partials.is_empty() {
        Arc::clone(&core.run)
    } else {
        let mut merged = (*core.run).clone();
        apply_partials(&mut merged, &core.partials);
        Arc::new(merged)
    }
}

/// Situação final de um roteiro que não foi aprovado.
fn unapproved_status(run: &SwarmRun) -> SwarmTaskStatus {
    [SwarmTaskStatus::Uncertain, SwarmTaskStatus::Failed]
        .into_iter()
        .find(|s| run.any_task(*s))
        .unwrap_or(SwarmTaskStatus::Completed)
}
