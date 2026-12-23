//! Rotinas (S17): etapas tipadas com entradas declaradas e falha paralela contida.

use super::call::{CallOptions, CallResult, Order};
use super::*;
use crate::swarm::routine::{
    CompiledRoutineStep, RoutineInputSource, build_system_prompt, build_user_prompt,
    compile_routine, parse_routine_output, resolve_step_inputs,
};
use std::collections::HashMap;
use tokio::task::JoinSet;

impl Session {
    pub(super) async fn routine(&self, plan: Arc<SwarmPlan>) {
        let Some(routine) = &plan.routine else {
            return;
        };
        let compiled = compile_routine(
            &routine.spec,
            &routine.subroutines,
            Some(plan.budget.max_calls),
            routine.isolated_step_id.as_deref(),
        );
        if !compiled.is_valid() {
            self.finish(ending).await;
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
            let slots = usize::try_from(plan.budget.max_concurrency.max(1)).unwrap_or(1);
            let ready = plan.tasks.iter().filter(|spec| is_ready(&run, spec));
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
        self.finish(ending).await;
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

fn ending(run: &SwarmRun) -> Ending {
    let incomplete = run
        .tasks
        .iter()
        .any(|t| t.status != SwarmTaskStatus::Completed);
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
        outcome: if incomplete {
            SwarmOutcome::Partial
        } else {
            SwarmOutcome::Complete
        },
        summary,
        question: None,
        minority: Vec::new(),
    }
}
