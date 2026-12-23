//! JSON versionado de planos e execuções, o mesmo contrato do Android.

use super::models::SwarmPlan;
use super::plan::validate_plan;
use super::run::{SwarmOutcome, SwarmRun, SwarmTaskState, SwarmTaskStatus};
pub use crate::remote::Decoded;
use crate::remote::versioned;
use serde::Deserialize;
use serde_json::Value;

/// Versão do JSON de plano.
pub const SWARM_PLAN_SCHEMA_VERSION: i64 = 1;
/// Versão do JSON de execução.
pub const SWARM_RUN_SCHEMA_VERSION: i64 = 1;

/// Plano em JSON.
pub fn encode_plan(plan: &SwarmPlan) -> serde_json::Result<Value> {
    let mut root = serde_json::to_value(plan)?;
    root["schema"] = SWARM_PLAN_SCHEMA_VERSION.into();
    Ok(root)
}

/// Lê e valida um plano.
pub fn decode_plan(root: &Value) -> Decoded<SwarmPlan> {
    versioned(root, SWARM_PLAN_SCHEMA_VERSION, |root| {
        SwarmPlan::deserialize(root)
            .ok()
            .filter(|plan| validate_plan(plan).is_empty())
            .into()
    })
}

/// Execução em JSON.
pub fn encode_run(run: &SwarmRun) -> serde_json::Result<Value> {
    let mut root = serde_json::to_value(run)?;
    root["schema"] = SWARM_RUN_SCHEMA_VERSION.into();
    root["plan"]["schema"] = SWARM_PLAN_SCHEMA_VERSION.into();
    Ok(root)
}

/// Lê uma execução. O que estava em andamento volta parado: a chamada pode ter terminado e sido cobrada,
/// então fica com resultado desconhecido e só repete a pedido.
pub fn decode_run(root: &Value) -> Decoded<SwarmRun> {
    versioned(root, SWARM_RUN_SCHEMA_VERSION, |root| read_run(root).into())
}

fn read_run(root: &Value) -> Option<SwarmRun> {
    decode_plan(root.get("plan")?).ok()?;
    let mut run = SwarmRun::deserialize(root).ok()?;
    if run.status == SwarmTaskStatus::Running {
        run.status = SwarmTaskStatus::Interrupted;
        run.outcome.get_or_insert(SwarmOutcome::Interrupted);
    }
    let settle = |status: &mut SwarmTaskStatus| {
        if *status == SwarmTaskStatus::Running {
            *status = SwarmTaskStatus::Uncertain;
        }
    };
    for task in &mut run.tasks {
        settle(&mut task.status);
        task.attempts.iter_mut().for_each(|a| settle(&mut a.status));
    }
    for spec in &run.plan.tasks {
        if !run.tasks.iter().any(|t| t.task_id == spec.id) {
            run.tasks.push(SwarmTaskState::new(&spec.id));
        }
    }
    Some(run)
}
