//! Paralelo: entregas independentes, integração na ordem do plano e verificação.

use super::call::{CallResult, Order, refs};
use super::*;
use crate::swarm::prompts;
use tokio::task::JoinSet;

impl Session {
    pub(super) async fn parallel(&self, plan: Arc<SwarmPlan>) {
        let mut jobs: JoinSet<bool> = JoinSet::new();
        let mut started: HashSet<String> = HashSet::new();
        let mut exhausted = false;
        while let Some(run) = self.run() {
            // Só ocupa as vagas livres, para as tarefas saírem na ordem do plano.
            let slots = usize::try_from(plan.budget.max_concurrency).unwrap_or(1);
            let ready = plan.tasks.iter().filter(|spec| is_ready(&run, spec));
            for spec in ready {
                if exhausted || jobs.len() >= slots {
                    break;
                }
                // Cada tarefa sai uma vez por época.
                if started.insert(spec.id.clone()) {
                    let (session, plan, spec) = (self.clone(), Arc::clone(&plan), spec.clone());
                    jobs.spawn(async move { session.parallel_task(&plan, spec).await });
                }
            }
            match jobs.join_next().await {
                Some(result) => exhausted |= result.unwrap_or(false),
                None => break,
            }
        }
        // Execução parada: as chamadas canceladas ainda têm um instante para se encerrar.
        while jobs.join_next().await.is_some() {}
        // Se o processo morreu entre a resposta do verificador e o parecer, o parecer ainda é registrado.
        for spec in &plan.tasks {
            self.parallel_verdict(&plan, spec).await;
        }
        self.finish(ending).await;
    }

    /// Devolve verdadeiro se a cota acabou.
    async fn parallel_task(&self, plan: &SwarmPlan, spec: SwarmTaskSpec) -> bool {
        let Some(run) = self.run() else { return false };
        let inputs = ordered_inputs(&run, plan, &spec);
        let result = self
            .call(Order {
                prompt: prompts::parallel(plan, &spec, &inputs),
                inputs: refs(&inputs),
                step: String::new(),
                artifact_id: None,
                spec: spec.clone(),
            })
            .await;
        if matches!(result, CallResult::Success(_)) {
            self.parallel_verdict(plan, &spec).await;
        }
        matches!(result, CallResult::QuotaExhausted)
    }

    async fn parallel_verdict(&self, plan: &SwarmPlan, spec: &SwarmTaskSpec) {
        if spec.role != SwarmRole::Verifier {
            return;
        }
        let Some(run) = self.run() else { return };
        let Some(response) = run.latest_valid_artifact(&spec.id) else {
            return;
        };
        let inputs = ordered_inputs(&run, plan, spec);
        self.record_verdict(spec, inputs.last().unwrap_or(response), response)
            .await;
    }
}

fn is_ready(run: &SwarmRun, spec: &SwarmTaskSpec) -> bool {
    let done = |id: &String| {
        run.task(id).is_some_and(|t| {
            t.status == SwarmTaskStatus::Completed
                && t.latest_artifact_id
                    .as_ref()
                    .is_none_or(|a| run.latest_valid_artifact(a).is_some())
        })
    };
    run.task(&spec.id)
        .is_some_and(|t| t.status == SwarmTaskStatus::Pending)
        && spec.depends_on.iter().all(done)
}

/// Entradas de uma tarefa na ordem do plano, não na de chegada.
fn ordered_inputs(run: &SwarmRun, plan: &SwarmPlan, spec: &SwarmTaskSpec) -> Vec<SwarmArtifact> {
    let gathers = matches!(spec.role, SwarmRole::Integrator | SwarmRole::Verifier);
    plan.tasks
        .iter()
        .filter(|t| {
            if spec.depends_on.is_empty() {
                gathers && t.id != spec.id && t.role == SwarmRole::Worker
            } else {
                spec.depends_on.contains(&t.id)
            }
        })
        .filter_map(|t| run.latest_valid_artifact(&t.id).cloned())
        .collect()
}

fn ending(run: &SwarmRun) -> Ending {
    let tasks = &run.plan.tasks;
    let incomplete = run
        .tasks
        .iter()
        .any(|t| t.status != SwarmTaskStatus::Completed);
    // Só um parecer válido sobre a versão atual aprova: ilegível, antigo ou ausente deixa parcial.
    let approved = tasks
        .iter()
        .filter(|t| t.role == SwarmRole::Verifier)
        .all(|verifier| {
            let review = run.reviews.iter().rfind(|r| r.task_id == verifier.id);
            review.is_some_and(|r| !r.invalidated && r.verdict == Verdict::Approve)
        });
    let content = |spec: &SwarmTaskSpec| {
        run.latest_valid_artifact(&spec.id)
            .map(|a| a.content.clone())
    };
    let summary = tasks
        .iter()
        .rfind(|t| t.role == SwarmRole::Integrator)
        .and_then(content)
        .or_else(|| {
            let parts: Vec<String> = run.plan.producers().filter_map(content).collect();
            (!parts.is_empty()).then(|| parts.join("\n\n"))
        });
    Ending {
        status: if run.any_task(SwarmTaskStatus::Uncertain) {
            SwarmTaskStatus::Uncertain
        } else if incomplete {
            SwarmTaskStatus::Failed
        } else {
            SwarmTaskStatus::Completed
        },
        outcome: if incomplete || !approved {
            SwarmOutcome::Partial
        } else {
            SwarmOutcome::Complete
        },
        summary,
        question: None,
        minority: Vec::new(),
    }
}
