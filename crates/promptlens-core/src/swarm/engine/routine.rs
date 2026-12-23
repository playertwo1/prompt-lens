//! Rotinas (S17/S18): etapas tipadas com entradas declaradas, revisão bloqueante e falha paralela contida.

use super::call::{CallOptions, CallResult, Order};
use super::*;
use crate::swarm::routine::{
    CompiledRoutineStep, RoutineInputSource, RoutineValueType, build_system_prompt,
    build_user_prompt, compile_routine_with_inputs, parse_routine_output, resolve_step_inputs,
};
use crate::swarm::variant::ROUTINE_REVIEW_REJECTED;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use tokio::task::JoinSet;

impl Session {
    pub(super) async fn routine(&self, plan: Arc<SwarmPlan>) {
        let Some(routine) = &plan.routine else {
            return;
        };
        let compiled = compile_routine_with_inputs(
            &routine.spec,
            &routine.subroutines,
            Some(plan.budget.max_calls),
            routine.isolated_step_id.as_deref(),
            Some(&routine.input_values),
        );
        if !compiled.is_valid() {
            self.finish(|run| ending(run, &HashMap::new())).await;
            return;
        }
        let step_by_id: Arc<HashMap<String, CompiledRoutineStep>> = Arc::new(
            compiled
                .steps
                .into_iter()
                .map(|s| (s.qualified_id.clone(), s))
                .collect(),
        );

        let mut jobs: JoinSet<bool> = JoinSet::new();
        let mut started: HashSet<String> = HashSet::new();
        let mut stop_dispatch = false;

        while let Some(run) = self.run() {
            // A falha aparece no estado antes de a tarefa terminar de gravar: sem olhar aqui, um ramo que
            // acaba nesse intervalo liberaria mais uma chamada.
            stop_dispatch |= run.tasks.iter().any(|t| {
                started.contains(&t.task_id)
                    && matches!(
                        t.status,
                        SwarmTaskStatus::Failed
                            | SwarmTaskStatus::Uncertain
                            | SwarmTaskStatus::Blocked
                    )
            });
            let slots = usize::try_from(plan.budget.max_concurrency.max(1)).unwrap_or(1);
            let ready = plan
                .tasks
                .iter()
                .filter(|spec| is_ready(&run, spec, &step_by_id));
            for spec in ready {
                if stop_dispatch || jobs.len() >= slots {
                    break;
                }
                if started.insert(spec.id.clone())
                    && let Some(compiled_step) = step_by_id.get(&spec.id).cloned()
                {
                    let (session, plan, spec) = (self.clone(), Arc::clone(&plan), spec.clone());
                    jobs.spawn(
                        async move { session.routine_task(&plan, spec, compiled_step).await },
                    );
                }
            }
            match jobs.join_next().await {
                Some(result) => {
                    // Qualquer falha em paralelo suspende novos despachos e preserva o que já concluiu.
                    let failed = result.unwrap_or(true);
                    stop_dispatch |= failed;
                }
                None => break,
            }
        }
        while jobs.join_next().await.is_some() {}
        self.block_rejected_dependents(&plan, &step_by_id).await;
        let steps_for_end = Arc::clone(&step_by_id);
        self.finish(move |run| ending(run, &steps_for_end)).await;
    }

    async fn block_rejected_dependents(
        &self,
        plan: &SwarmPlan,
        step_by_id: &HashMap<String, CompiledRoutineStep>,
    ) {
        self.change_and_save(|run| {
            let mut blocked = BTreeSet::new();
            for task in &run.tasks {
                if task.status == SwarmTaskStatus::Completed
                    && !is_step_approved(run, &task.task_id, step_by_id)
                {
                    blocked.extend(descendants(plan, &task.task_id));
                }
            }
            for task in &mut run.tasks {
                if blocked.contains(&task.task_id) && task.status == SwarmTaskStatus::Pending {
                    task.status = SwarmTaskStatus::Blocked;
                    task.last_failure = Some(ROUTINE_REVIEW_REJECTED.into());
                }
            }
        })
        .await;
    }

    /// Devolve verdadeiro se houve falha, cota esgotada ou interrupção (suspende novos despachos).
    async fn routine_task(
        &self,
        plan: &SwarmPlan,
        spec: SwarmTaskSpec,
        step: CompiledRoutineStep,
    ) -> bool {
        let Some(run) = self.run() else { return true };
        let resolved_inputs = resolve_step_inputs(plan, &run, &step);
        let mut input_refs = Vec::new();
        for source in step.inputs.values() {
            if let RoutineInputSource::StepOutput { task_id, .. } = source
                && let Some(art) = run.latest_valid_artifact(task_id)
            {
                let r = art.reference();
                if !input_refs.contains(&r) {
                    input_refs.push(r);
                }
            }
        }
        let expected_outputs = step.outputs.clone();
        let result = self
            .call_with(
                Order {
                    prompt: build_user_prompt(&spec, &step, &resolved_inputs),
                    inputs: input_refs,
                    step: spec.id.clone(),
                    artifact_id: None,
                    spec,
                },
                CallOptions {
                    system_override: Some(build_system_prompt(&step)),
                    include_plan_context: false,
                    validate_output: Some(Box::new(move |raw| {
                        parse_routine_output(raw, &expected_outputs)
                    })),
                },
            )
            .await;
        !matches!(result, CallResult::Success(_))
    }
}

fn is_step_approved(
    run: &SwarmRun,
    task_id: &str,
    step_by_id: &HashMap<String, CompiledRoutineStep>,
) -> bool {
    let Some(step) = step_by_id.get(task_id) else {
        return true;
    };
    let verdict_fields: Vec<&String> = step
        .outputs
        .iter()
        .filter(|&(_, &t)| t == RoutineValueType::Veredito)
        .map(|(k, _)| k)
        .collect();
    if verdict_fields.is_empty() {
        return true;
    }
    let Some(artifact) = run.latest_valid_artifact(task_id) else {
        return false;
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&artifact.content) else {
        return false;
    };
    verdict_fields.iter().all(|field| {
        parsed
            .get(field.as_str())
            .and_then(Value::as_str)
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("approve"))
    })
}

fn is_ready(
    run: &SwarmRun,
    spec: &SwarmTaskSpec,
    step_by_id: &HashMap<String, CompiledRoutineStep>,
) -> bool {
    let done = |id: &String| {
        run.task(id).is_some_and(|t| {
            t.status == SwarmTaskStatus::Completed
                && t.latest_artifact_id
                    .as_ref()
                    .is_none_or(|a| run.latest_valid_artifact(a).is_some())
        }) && is_step_approved(run, id, step_by_id)
    };
    run.task(&spec.id)
        .is_some_and(|t| t.status == SwarmTaskStatus::Pending)
        && spec.depends_on.iter().all(done)
}

fn ending(run: &SwarmRun, step_by_id: &HashMap<String, CompiledRoutineStep>) -> Ending {
    let incomplete = run
        .tasks
        .iter()
        .any(|t| t.status != SwarmTaskStatus::Completed);
    let any_rejected = run.tasks.iter().any(|t| {
        t.status == SwarmTaskStatus::Completed && !is_step_approved(run, &t.task_id, step_by_id)
    });
    let summary = run.plan.tasks.iter().rev().find_map(|spec| {
        run.latest_valid_artifact(&spec.id)
            .map(|a| a.content.clone())
    });
    Ending {
        status: if run.any_task(SwarmTaskStatus::Uncertain) {
            SwarmTaskStatus::Uncertain
        } else if incomplete {
            SwarmTaskStatus::Failed
        } else {
            SwarmTaskStatus::Completed
        },
        outcome: if incomplete || any_rejected {
            SwarmOutcome::Partial
        } else {
            SwarmOutcome::Complete
        },
        summary,
        question: None,
        minority: Vec::new(),
    }
}
