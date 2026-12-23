//! Decisões da área Enxame: o que mostrar e o que habilitar. Sem janela e sem serviço.

use crate::i18n::L;
use promptlens_core::agent_hub::account_of;
use promptlens_core::presets::{Profile, ProviderKind, effective_model};
use promptlens_core::providers::ModelInfo;
use promptlens_core::swarm::{
    AccountRef, ArtifactRef, PlanValidationError, ROUTINE_INVALID_OUTPUT, ROUTINE_REVIEW_REJECTED,
    RoutineValidationError, RoutineValueType, SwarmArtifact, SwarmDraft, SwarmMode, SwarmPlan,
    SwarmReview, SwarmRole, SwarmRun, SwarmSeat, SwarmStart, SwarmTaskSpec, SwarmTaskStatus,
    Verdict, can_add_round, estimate_calls, validate_plan,
};
use serde_json::Value;
use std::collections::HashSet;

pub const MAX_ROUNDS: i32 = 5;

/// Tela aberta dentro da área.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Screen {
    #[default]
    Runs,
    Scope,
    Mode,
    Roles,
    Run(String),
    Output {
        run: String,
        target: Target,
    },
}

/// O que a tela de saída mostra: uma versão entregue ou o que uma tarefa tem até agora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Artifact(ArtifactRef),
    Task(String),
}

/// Para onde `Esc` leva. `None`: a janela segue o comportamento de sempre.
pub fn back_of(screen: &Screen) -> Option<Screen> {
    match screen {
        Screen::Runs => None,
        Screen::Scope | Screen::Run(_) => Some(Screen::Runs),
        Screen::Mode => Some(Screen::Scope),
        Screen::Roles => Some(Screen::Mode),
        Screen::Output { run, .. } => Some(Screen::Run(run.clone())),
    }
}

// --- Rótulos ---

pub fn mode_label(mode: SwarmMode) -> &'static str {
    match mode {
        SwarmMode::Parallel => "ui.swarm_mode_parallel",
        SwarmMode::Boost => "ui.swarm_mode_boost",
        SwarmMode::Teamwork => "ui.swarm_mode_teamwork",
        SwarmMode::Debate => "ui.swarm_mode_debate",
    }
}

/// Nome do plano na tela: a rotina usa o motor paralelo, mas roda em sequência.
pub fn plan_label(plan: &SwarmPlan) -> &'static str {
    if plan.routine.is_some() {
        "ui.swarm_routine_pilot_title"
    } else {
        mode_label(plan.mode)
    }
}

pub fn mode_description(mode: SwarmMode) -> &'static str {
    match mode {
        SwarmMode::Parallel => "ui.swarm_desc_parallel",
        SwarmMode::Boost => "ui.swarm_desc_boost",
        SwarmMode::Teamwork => "ui.swarm_desc_teamwork",
        SwarmMode::Debate => "ui.swarm_desc_debate",
    }
}

pub fn mode_explanation(mode: SwarmMode) -> &'static str {
    match mode {
        SwarmMode::Parallel => "ui.swarm_explain_parallel",
        SwarmMode::Boost => "ui.swarm_explain_boost",
        SwarmMode::Teamwork => "ui.swarm_explain_teamwork",
        SwarmMode::Debate => "ui.swarm_explain_debate",
    }
}

pub fn mode_glyph(mode: SwarmMode) -> &'static str {
    match mode {
        SwarmMode::Parallel => "▦",
        SwarmMode::Boost => "⚡",
        SwarmMode::Teamwork => "✓",
        SwarmMode::Debate => "◈",
    }
}

pub fn role_label(role: SwarmRole) -> &'static str {
    match role {
        SwarmRole::Worker => "ui.swarm_role_worker",
        SwarmRole::Integrator => "ui.swarm_role_integrator",
        SwarmRole::Verifier => "ui.swarm_role_verifier",
        SwarmRole::Candidate => "ui.swarm_role_candidate",
        SwarmRole::Challenger => "ui.swarm_role_challenger",
        SwarmRole::Executor => "ui.swarm_role_executor",
        SwarmRole::Reviewer => "ui.swarm_role_reviewer",
        SwarmRole::Debater => "ui.swarm_role_debater",
        SwarmRole::Critic => "ui.swarm_role_critic",
        SwarmRole::Arbiter => "ui.swarm_role_arbiter",
    }
}

fn role_name_key(role: SwarmRole) -> &'static str {
    match role {
        SwarmRole::Worker => "ui.swarm_name_worker",
        SwarmRole::Integrator => "ui.swarm_name_integrator",
        SwarmRole::Verifier => "ui.swarm_name_verifier",
        SwarmRole::Candidate => "ui.swarm_name_candidate",
        SwarmRole::Challenger => "ui.swarm_name_challenger",
        SwarmRole::Executor => "ui.swarm_name_executor",
        SwarmRole::Reviewer => "ui.swarm_name_reviewer",
        SwarmRole::Debater => "ui.swarm_name_debater",
        SwarmRole::Critic => "ui.swarm_name_critic",
        SwarmRole::Arbiter => "ui.swarm_name_arbiter",
    }
}

/// Nome padrão de uma tarefa nova.
pub fn task_name(l: L, role: SwarmRole, number: usize) -> String {
    l.f(role_name_key(role), &[("n", &number.to_string())])
}

pub fn status_label(status: SwarmTaskStatus) -> &'static str {
    match status {
        SwarmTaskStatus::Pending => "ui.swarm_task_pending",
        SwarmTaskStatus::Running => "ui.swarm_task_running",
        SwarmTaskStatus::Completed => "ui.swarm_task_completed",
        SwarmTaskStatus::Failed => "ui.swarm_task_failed",
        SwarmTaskStatus::Blocked => "ui.swarm_task_blocked",
        SwarmTaskStatus::Cancelled => "ui.swarm_task_cancelled",
        SwarmTaskStatus::Interrupted => "ui.swarm_task_interrupted",
        SwarmTaskStatus::Uncertain => "ui.swarm_task_uncertain",
    }
}

/// O símbolo acompanha o texto: o estado nunca depende só de cor.
pub fn status_glyph(status: SwarmTaskStatus) -> &'static str {
    match status {
        SwarmTaskStatus::Pending => "○",
        SwarmTaskStatus::Running => "◐",
        SwarmTaskStatus::Completed => "✓",
        SwarmTaskStatus::Failed | SwarmTaskStatus::Cancelled => "✕",
        SwarmTaskStatus::Blocked => "⊘",
        SwarmTaskStatus::Interrupted => "‖",
        SwarmTaskStatus::Uncertain => "?",
    }
}

pub fn verdict_label(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Approve => "ui.swarm_verdict_approve",
        Verdict::Reject => "ui.swarm_verdict_reject",
        Verdict::Tie => "ui.swarm_verdict_tie",
        Verdict::NeedsInput => "ui.swarm_verdict_needs_input",
        Verdict::Invalid => "ui.swarm_verdict_invalid",
    }
}

pub fn review_label(review: &SwarmReview) -> &'static str {
    if review.invalidated {
        "ui.swarm_review_discarded"
    } else {
        verdict_label(review.verdict)
    }
}

/// Estado geral que a pessoa lê, combinando status, resultado e pausa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Running,
    Paused,
    Complete,
    Partial,
    Refused,
    Interrupted,
    Cancelled,
    NeedsInput,
    Uncertain,
    Failed,
}

impl RunState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "ui.swarm_state_running",
            Self::Paused => "ui.swarm_state_paused",
            Self::Complete => "ui.swarm_state_complete",
            Self::Partial => "ui.swarm_state_partial",
            Self::Refused => "ui.swarm_state_refused",
            Self::Interrupted => "ui.swarm_state_interrupted",
            Self::Cancelled => "ui.swarm_state_cancelled",
            Self::NeedsInput => "ui.swarm_state_needs_input",
            Self::Uncertain => "ui.swarm_state_uncertain",
            Self::Failed => "ui.swarm_state_failed",
        }
    }

    pub fn note(self) -> Option<&'static str> {
        Some(match self {
            Self::Running => return None,
            Self::Paused => "ui.swarm_note_paused",
            Self::Complete => "ui.swarm_note_complete",
            Self::Partial => "ui.swarm_note_partial",
            Self::Refused => "ui.swarm_note_refused",
            Self::Interrupted => "ui.swarm_note_interrupted",
            Self::Cancelled => "ui.swarm_note_cancelled",
            Self::NeedsInput => "ui.swarm_note_needs_input",
            Self::Uncertain => "ui.swarm_note_uncertain",
            Self::Failed => "ui.swarm_note_failed",
        })
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Self::Running => "◐",
            Self::Paused => "‖",
            Self::Complete => "✓",
            Self::Partial => "◑",
            Self::Refused | Self::Cancelled | Self::Failed => "✕",
            Self::Interrupted => "⊘",
            Self::NeedsInput | Self::Uncertain => "?",
        }
    }
}

pub fn run_state(run: &SwarmRun) -> RunState {
    use SwarmTaskStatus as S;
    use promptlens_core::swarm::SwarmOutcome as O;
    let refused = || {
        run.final_summary.is_none()
            && run
                .tasks
                .iter()
                .any(|t| t.last_failure.as_deref() == Some("refused"))
    };
    if run.paused {
        RunState::Paused
    } else if run.status == S::Running {
        RunState::Running
    } else if run.status == S::Cancelled {
        RunState::Cancelled
    } else if run.outcome == Some(O::NeedsInput) {
        RunState::NeedsInput
    } else if run.status == S::Uncertain {
        RunState::Uncertain
    } else if run.outcome == Some(O::Complete) {
        RunState::Complete
    } else if run.outcome == Some(O::Refused) || refused() {
        RunState::Refused
    } else if run.status == S::Interrupted || run.outcome == Some(O::Interrupted) {
        RunState::Interrupted
    } else if run.status == S::Failed && run.final_summary.is_none() {
        RunState::Failed
    } else {
        RunState::Partial
    }
}

/// Motivo em linguagem simples para os códigos gravados pelo motor.
pub fn failure_key(code: &str) -> &'static str {
    use promptlens_core::swarm::engine::{BLOCK_ACCOUNT, BLOCK_SOURCE, BLOCK_UNCONFIRMED};
    match code {
        "reauth" => "ui.swarm_fail_reauth",
        "forbidden" => "ui.swarm_fail_forbidden",
        "usage_limit" => "ui.swarm_fail_usage_limit",
        "offline" => "ui.swarm_fail_offline",
        "outcome_unknown" => "ui.swarm_fail_uncertain",
        "service_unavailable" => "ui.swarm_fail_service",
        "storage_unavailable" => "ui.swarm_fail_storage",
        "model_unavailable" => "ui.swarm_fail_model",
        "refused" => "ui.swarm_fail_refused",
        "output_limit" => "ui.swarm_fail_output_limit",
        "request_too_large" => "ui.swarm_fail_too_large",
        "mask_failed" => "ui.swarm_fail_mask",
        ROUTINE_INVALID_OUTPUT => "ui.swarm_fail_invalid_output",
        ROUTINE_REVIEW_REJECTED => "ui.swarm_fail_review_rejected",
        BLOCK_ACCOUNT => "ui.swarm_fail_account",
        BLOCK_SOURCE => "ui.swarm_fail_source",
        BLOCK_UNCONFIRMED => "ui.swarm_fail_source_unconfirmed",
        _ => "ui.swarm_fail_unexpected",
    }
}

// --- Acompanhamento ---

pub fn status_of(run: &SwarmRun, task_id: &str) -> SwarmTaskStatus {
    run.task(task_id)
        .map_or(SwarmTaskStatus::Pending, |t| t.status)
}

pub fn spec<'a>(run: &'a SwarmRun, task_id: &str) -> Option<&'a SwarmTaskSpec> {
    run.plan.tasks.iter().find(|t| t.id == task_id)
}

/// Nome do modelo para a tela; vazio nos CLIs que usam o padrão deles.
pub fn model_of(l: L, spec: &SwarmTaskSpec) -> String {
    if !spec.model_name.is_empty() {
        spec.model_name.clone()
    } else if !spec.model_id.is_empty() {
        spec.model_id.clone()
    } else {
        l.t("ui.model_default").to_string()
    }
}

pub fn can_resume(run: &SwarmRun) -> bool {
    matches!(
        run.status,
        SwarmTaskStatus::Interrupted | SwarmTaskStatus::Cancelled
    )
}

/// Chamadas em andamento quando a pessoa parou a execução. O resultado delas é desconhecido e
/// retomar as repete, então a tela avisa antes.
pub fn stopped_in_flight(run: &SwarmRun) -> usize {
    if !can_resume(run) {
        return 0;
    }
    run.tasks
        .iter()
        .filter(|t| {
            matches!(
                t.status,
                SwarmTaskStatus::Interrupted | SwarmTaskStatus::Cancelled
            )
        })
        .count()
}

/// A cota acabou antes desta tarefa, que já podia começar. Sem este aviso ela ficaria parada sem saída.
pub fn stopped_by_limit(run: &SwarmRun, task_id: &str) -> bool {
    run.status != SwarmTaskStatus::Running
        && !can_resume(run)
        && run.outcome == Some(promptlens_core::swarm::SwarmOutcome::Partial)
        && run.calls_spent >= run.plan.budget.max_calls
        && status_of(run, task_id) == SwarmTaskStatus::Pending
        && spec(run, task_id).is_some_and(|s| {
            s.depends_on
                .iter()
                .all(|d| status_of(run, d) == SwarmTaskStatus::Completed)
        })
}

/// Repetir vale só para o ramo que falhou, ficou incerto ou parou no limite, com o enxame parado.
pub fn can_retry(run: &SwarmRun, task_id: &str) -> bool {
    run.status != SwarmTaskStatus::Running
        && (matches!(
            status_of(run, task_id),
            SwarmTaskStatus::Failed | SwarmTaskStatus::Uncertain
        ) || stopped_by_limit(run, task_id))
}

/// Por que uma tarefa não andou. `None`: não há problema a mostrar.
pub fn problem_key(run: &SwarmRun, task_id: &str) -> Option<&'static str> {
    if stopped_by_limit(run, task_id) {
        return Some("ui.swarm_fail_limit");
    }
    let code = run.task(task_id).and_then(|t| t.last_failure.as_deref());
    match status_of(run, task_id) {
        SwarmTaskStatus::Uncertain => Some("ui.swarm_fail_uncertain"),
        SwarmTaskStatus::Blocked if code.is_none() => Some("ui.swarm_fail_dependency"),
        SwarmTaskStatus::Blocked | SwarmTaskStatus::Failed => {
            Some(failure_key(code.unwrap_or_default()))
        }
        _ => None,
    }
}

pub fn latest_artifact<'a>(run: &'a SwarmRun, task_id: &str) -> Option<&'a SwarmArtifact> {
    let id = run.task(task_id)?.latest_artifact_id.as_deref()?;
    run.latest_valid_artifact(id)
}

pub fn find_artifact<'a>(run: &'a SwarmRun, at: &ArtifactRef) -> Option<&'a SwarmArtifact> {
    run.artifacts
        .iter()
        .rfind(|a| a.id == at.artifact_id && a.version == at.version)
}

pub fn is_stale(run: &SwarmRun, artifact: &SwarmArtifact) -> bool {
    artifact.invalidated
        || run
            .artifacts
            .iter()
            .any(|a| a.id == artifact.id && a.version > artifact.version)
}

/// Texto recebido da chamada que não virou entrega.
pub fn partial_of<'a>(run: &'a SwarmRun, task_id: &str) -> Option<&'a str> {
    let text = run.task(task_id)?.partial_text.as_str();
    (!text.trim().is_empty()).then_some(text)
}

/// O que abrir ao escolher uma tarefa: o texto em andamento vem antes da entrega antiga.
pub fn output_of(run: &SwarmRun, task_id: &str) -> Option<Target> {
    if partial_of(run, task_id).is_some() {
        return Some(Target::Task(task_id.to_owned()));
    }
    latest_artifact(run, task_id).map(|a| Target::Artifact(a.reference()))
}

/// Pareceres chegam em JSON; a tela mostra o resumo, nunca o JSON.
pub fn answers_with_verdict(role: SwarmRole) -> bool {
    matches!(
        role,
        SwarmRole::Verifier | SwarmRole::Challenger | SwarmRole::Reviewer | SwarmRole::Arbiter
    )
}

/// Último parecer dado por uma tarefa. Descartado continua visível, com o texto próprio.
pub fn review_by<'a>(run: &'a SwarmRun, task_id: &str) -> Option<&'a SwarmReview> {
    if let Some(discarded) = run.discarded_review(task_id) {
        return Some(discarded);
    }
    run.reviews
        .iter()
        .rfind(|r| r.task_id == task_id && !r.invalidated)
}

/// A resposta que deu origem a um parecer.
pub fn review_artifact<'a>(run: &'a SwarmRun, review: &SwarmReview) -> Option<&'a SwarmArtifact> {
    run.artifacts
        .iter()
        .find(|a| format!("{}@{}", a.id, a.version) == review.id)
}

pub fn seconds_of(run: &SwarmRun, task_id: &str) -> Option<i64> {
    let attempt = run
        .task(task_id)?
        .attempts
        .iter()
        .rfind(|a| a.status == SwarmTaskStatus::Completed)?;
    Some((attempt.finished_at? - attempt.started_at) / 1000)
}

pub fn done_count(run: &SwarmRun) -> usize {
    run.plan
        .tasks
        .iter()
        .filter(|t| status_of(run, &t.id) == SwarmTaskStatus::Completed)
        .count()
}

pub fn milestones(run: &SwarmRun) -> Vec<&SwarmTaskSpec> {
    run.plan
        .tasks
        .iter()
        .filter(|t| matches!(t.role, SwarmRole::Executor | SwarmRole::Worker))
        .collect()
}

pub fn is_accepted(run: &SwarmRun, task_id: &str) -> bool {
    let Some(artifact) = latest_artifact(run, task_id) else {
        return false;
    };
    run.reviews.iter().any(|r| {
        !r.invalidated
            && r.verdict == Verdict::Approve
            && r.target_artifact_id == artifact.id
            && r.target_artifact_version == artifact.version
    })
}

/// Primeiro marco ainda não aceito; com todos aceitos, o último.
pub fn current_milestone(run: &SwarmRun) -> usize {
    let list = milestones(run);
    list.iter()
        .position(|t| !is_accepted(run, &t.id))
        .unwrap_or_else(|| list.len().saturating_sub(1))
}

/// Resultado revisado: só o Teamwork que terminou com todos os marcos aprovados.
pub fn is_revised(run: &SwarmRun) -> bool {
    run.plan.mode == SwarmMode::Teamwork && run_state(run) == RunState::Complete
}

/// Maior versão entregue entre os marcos.
pub fn delivered_version(run: &SwarmRun) -> i32 {
    milestones(run)
        .iter()
        .filter_map(|t| latest_artifact(run, &t.id))
        .map(|a| a.version)
        .max()
        .unwrap_or(0)
}

/// Pedidos do revisor sobre versões anteriores à aceita. A versão nova invalida o parecer antigo, então a
/// lista vem dos pareceres; o que declarou outra versão que não a recebida fica fora.
pub fn fixed_objections(run: &SwarmRun) -> Vec<String> {
    let mut seen = HashSet::new();
    run.reviews
        .iter()
        .filter(|review| {
            let accepted = run
                .latest_valid_artifact(&review.target_artifact_id)
                .filter(|_| is_accepted(run, &review.target_artifact_id));
            let target = ArtifactRef {
                artifact_id: review.target_artifact_id.clone(),
                version: review.target_artifact_version,
            };
            accepted.is_some_and(|a| target.version < a.version)
                && review.verdict != Verdict::Approve
                && review_artifact(run, review).is_some_and(|a| a.input_refs.contains(&target))
        })
        .flat_map(|r| r.objections.clone())
        .filter(|text| seen.insert(text.clone()))
        .collect()
}

/// O parecer que liberou o resultado.
pub fn last_review(run: &SwarmRun) -> Option<&SwarmReview> {
    run.reviews.iter().rfind(|r| {
        !r.invalidated && matches!(r.reviewer_role, SwarmRole::Reviewer | SwarmRole::Verifier)
    })
}

pub fn arbiter_review(run: &SwarmRun) -> Option<&SwarmReview> {
    run.reviews
        .iter()
        .rfind(|r| r.reviewer_role == SwarmRole::Arbiter && !r.invalidated)
}

// --- Resultado ---

/// Entrega final, só com o enxame parado.
pub fn final_text(run: &SwarmRun) -> Option<&str> {
    run.final_summary
        .as_deref()
        .filter(|t| !t.trim().is_empty() && run.status != SwarmTaskStatus::Running)
}

/// Ordem de leitura dos campos conhecidos de uma rotina; os demais vêm depois, em ordem alfabética.
const ROUTINE_FIELDS: [(&str, &str); 6] = [
    ("escopo", "ui.swarm_routine_field_scope"),
    ("criterios", "ui.swarm_routine_field_criteria"),
    ("plano", "ui.swarm_routine_field_plan"),
    ("etapas", "ui.swarm_routine_field_steps"),
    ("parecer", "ui.swarm_routine_field_verdict"),
    ("pendencias", "ui.swarm_routine_field_pending"),
];

/// A entrega como a pessoa lê: a etapa de rotina devolve campos em JSON; o resto já é texto.
pub fn readable_output(l: L, run: &SwarmRun, content: &str) -> String {
    run.plan
        .routine
        .as_ref()
        .and_then(|_| routine_markdown(l, content))
        .unwrap_or_else(|| content.to_owned())
}

/// Campos tipados em Markdown. `None` fora do contrato, para o texto aparecer como veio.
fn routine_markdown(l: L, content: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(content).ok()?;
    let fields = parsed.as_object().filter(|f| !f.is_empty())?;
    let known = |key: &str| ROUTINE_FIELDS.iter().find(|(name, _)| *name == key);
    let mut order: Vec<&str> = fields
        .keys()
        .map(String::as_str)
        .filter(|key| known(key).is_none())
        .collect();
    order.sort_unstable();
    let first = ROUTINE_FIELDS.iter().map(|(name, _)| *name);
    let parts: Option<Vec<String>> = first
        .filter(|name| fields.contains_key(*name))
        .chain(order)
        .map(|key| {
            let body = match &fields[key] {
                Value::Array(items) if items.is_empty() => {
                    l.t("ui.swarm_routine_field_none").to_string()
                }
                Value::Array(items) => items
                    .iter()
                    .map(|item| item.as_str().map(|text| format!("- {text}")))
                    .collect::<Option<Vec<_>>>()?
                    .join("\n"),
                value => match value.as_str()? {
                    "approve" => l.t(verdict_label(Verdict::Approve)).to_string(),
                    "reject" => l.t(verdict_label(Verdict::Reject)).to_string(),
                    "tie" => l.t(verdict_label(Verdict::Tie)).to_string(),
                    "needs_input" => l.t(verdict_label(Verdict::NeedsInput)).to_string(),
                    text => text.to_owned(),
                },
            };
            let label =
                known(key).map_or_else(|| key.to_owned(), |(_, label)| l.t(label).to_string());
            Some(format!("**{label}**\n\n{body}"))
        })
        .collect();
    Some(parts?.join("\n\n"))
}

/// O artefato é um parecer do enxame. A revisão de uma rotina responde com os campos da etapa.
pub fn is_verdict(run: &SwarmRun, artifact: &SwarmArtifact) -> bool {
    run.plan.routine.is_none() && answers_with_verdict(artifact.author_role)
}

/// O texto que segue para o editor ou a Biblioteca: a entrega e, no Debate, a minoria.
pub fn usable_text(l: L, run: &SwarmRun) -> Option<String> {
    let mut text = readable_output(l, run, final_text(run)?)
        .trim_end()
        .to_owned();
    if !run.minority_arguments.is_empty() {
        text.push_str(&format!("\n\n{}:", l.t("ui.swarm_minority")));
        for line in &run.minority_arguments {
            text.push_str(&format!("\n- {line}"));
        }
    }
    Some(text)
}

/// Tarefas cujo texto entrou no resultado final.
pub fn final_authors(run: &SwarmRun) -> Vec<&SwarmTaskSpec> {
    let Some(summary) = run.final_summary.as_deref() else {
        return Vec::new();
    };
    let mut ids: Vec<&str> = if run.plan.mode == SwarmMode::Debate {
        arbiter_review(run)
            .into_iter()
            .map(|r| r.task_id.as_str())
            .collect()
    } else {
        run.artifacts
            .iter()
            .filter(|a| {
                !a.invalidated && !a.content.trim().is_empty() && summary.contains(&a.content)
            })
            .map(|a| a.task_id.as_str())
            .collect()
    };
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(*id));
    ids.into_iter().filter_map(|id| spec(run, id)).collect()
}

/// Relatório da execução para um arquivo escolhido pela pessoa.
pub fn markdown(l: L, run: &SwarmRun) -> Option<String> {
    let text = usable_text(l, run)?;
    let mut out = format!(
        "# {}\n\n{} · {}\n\n## {}\n\n{text}\n\n## {}\n",
        run.plan
            .goal
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        l.t(plan_label(&run.plan)),
        l.t(run_state(run).label()),
        l.t("ui.swarm_final"),
        l.t("ui.swarm_team"),
    );
    for task in &run.plan.tasks {
        out.push_str(&format!(
            "\n- {} ({}, {}): {}",
            task.title,
            l.t(role_label(task.role)),
            model_of(l, task),
            l.t(status_label(status_of(run, &task.id))),
        ));
        if let Some(review) = review_by(run, &task.id) {
            out.push_str(&format!(" · {}", l.t(review_label(review))));
            for objection in &review.objections {
                out.push_str(&format!("\n  - {objection}"));
            }
        }
    }
    if !run.plan.context.is_empty() {
        let names: Vec<&str> = run.plan.context.iter().map(|c| c.name.as_str()).collect();
        out.push_str(&format!(
            "\n\n{}",
            l.f("ui.swarm_sources", &[("names", &names.join(", "))])
        ));
    }
    out.push('\n');
    Some(out)
}

/// Ação principal de uma execução, a mesma do botão de baixo e de `Ctrl+Enter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Primary {
    Answer,
    AddRound,
    Continue,
    Resume,
}

pub fn primary(run: &SwarmRun) -> Option<Primary> {
    if run_state(run) == RunState::NeedsInput {
        Some(Primary::Answer)
    } else if can_add_round(run) {
        Some(Primary::AddRound)
    } else if final_text(run).is_some() {
        Some(Primary::Continue)
    } else {
        can_resume(run).then_some(Primary::Resume)
    }
}

// --- Plano ---

/// Contas ligadas com o modelo configurado e os que a conta devolveu nesta sessão.
pub fn seat_options(
    profiles: &[Profile],
    catalog: impl Fn(&Profile) -> Vec<ModelInfo>,
) -> Vec<SwarmSeat> {
    let mut seats = Vec::new();
    for profile in profiles.iter().filter(|p| p.enabled) {
        let account = account_of(profile);
        let account_name = if profile.label.trim().is_empty() {
            profile.preset.clone()
        } else {
            profile.label.clone()
        };
        let mut seen = HashSet::new();
        let own = effective_model(profile);
        let own = ModelInfo {
            id: own.clone(),
            name: own,
        };
        for model in std::iter::once(own).chain(catalog(profile)) {
            // Só um CLI sabe escolher o modelo quando nenhum é pedido.
            if (model.id.is_empty() && profile.provider != ProviderKind::Cli)
                || !seen.insert(model.id.clone())
            {
                continue;
            }
            let model_name = if model.name.is_empty() {
                model.id.clone()
            } else {
                model.name
            };
            seats.push(SwarmSeat {
                account: account.clone(),
                model_id: model.id,
                account_name: account_name.clone(),
                model_name,
            });
        }
    }
    seats
}

pub fn has_seat(task: &SwarmTaskSpec, seats: &[SwarmSeat]) -> bool {
    seats
        .iter()
        .any(|s| s.account == task.account && s.model_id == task.model_id)
}

pub fn missing_seats<'a>(plan: &'a SwarmPlan, seats: &[SwarmSeat]) -> Vec<&'a SwarmTaskSpec> {
    plan.tasks.iter().filter(|t| !has_seat(t, seats)).collect()
}

/// O plano pode receber o objetivo de fora: ainda vazio ou já com o mesmo pedido.
pub fn accepts_goal(plan: &SwarmPlan, goal: &str) -> bool {
    plan.goal.trim() == goal.trim() || (plan.goal.trim().is_empty() && plan.context.is_empty())
}

pub fn can_start(draft: &SwarmDraft, seats: &[SwarmSeat], starting: bool) -> bool {
    !starting
        && !draft.needs_consent()
        && validate_plan(&draft.plan).is_empty()
        && !seats.is_empty()
        && missing_seats(&draft.plan, seats).is_empty()
}

fn plan_error_key(error: &PlanValidationError) -> &'static str {
    use PlanValidationError as E;
    match error {
        E::EmptyGoal => "ui.swarm_err_goal",
        E::EmptyTasks => "ui.swarm_err_tasks",
        E::InvalidBudgetLimit { .. } => "ui.swarm_err_limits",
        E::DependencyCycle { .. } | E::SelfDependency { .. } => "ui.swarm_err_cycle",
        E::TeamworkSameRole { .. } | E::TeamworkMissingReviewer { .. } => "ui.swarm_err_reviewer",
        E::EmptyId
        | E::InvalidVersion
        | E::EmptyTaskId { .. }
        | E::DuplicateTaskId { .. }
        | E::MissingDependency { .. } => "ui.swarm_err_plan",
        E::RoutineInvalid(err) => match err {
            RoutineValidationError::RoutineCycle { .. }
            | RoutineValidationError::StepCycle { .. } => "ui.swarm_routine_err_cycle",
            RoutineValidationError::TypeMismatch { .. } => "ui.swarm_routine_err_type",
            RoutineValidationError::UnknownSkill { .. } => "ui.swarm_routine_err_unknown_skill",
            RoutineValidationError::MissingRequiredInput { .. } => {
                "ui.swarm_routine_err_required_input"
            }
            RoutineValidationError::MissingIsolatedInput { .. } => {
                "ui.swarm_routine_err_isolated_input"
            }
            RoutineValidationError::VariantConflict => "ui.swarm_routine_err_variant_conflict",
            RoutineValidationError::MissingRoutine { .. }
            | RoutineValidationError::MissingStepDependency { .. }
            | RoutineValidationError::MissingInputReference { .. }
            | RoutineValidationError::MissingIsolatedStep { .. } => "ui.swarm_routine_err_ref",
            RoutineValidationError::MaxDepthExceeded { .. } => "ui.swarm_routine_err_depth",
            RoutineValidationError::BudgetExceeded { .. } => "ui.swarm_routine_err_budget",
            _ => "ui.swarm_routine_err_invalid",
        },
    }
}

/// O que impede o início, em frases e sem repetição.
pub fn plan_problems(l: L, plan: &SwarmPlan, seats: &[SwarmSeat]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for error in validate_plan(plan) {
        let text = l.t(plan_error_key(&error)).to_string();
        if !out.contains(&text) {
            out.push(text);
        }
    }
    if !seats.is_empty() {
        for task in missing_seats(plan, seats) {
            out.push(l.f("ui.swarm_err_seat", &[("name", &task.title)]));
        }
    }
    out
}

pub fn refusal_key(reason: SwarmStart) -> &'static str {
    match reason {
        SwarmStart::InvalidPlan => "ui.swarm_refused_plan",
        SwarmStart::NeedsConsent => "ui.swarm_refused_consent",
        SwarmStart::AccountUnavailable => "ui.swarm_refused_account",
        SwarmStart::SourceBlocked => "ui.swarm_refused_source",
        SwarmStart::MaskFailed => "ui.swarm_refused_mask",
        SwarmStart::VariantConflict => "ui.swarm_refused_variant_conflict",
        SwarmStart::VariantOutdated => "ui.swarm_refused_variant_outdated",
    }
}

/// Cada conta que vai receber o material e os papéis dela: `(nome, papéis)`.
pub fn receivers(l: L, draft: &SwarmDraft) -> Vec<(String, String)> {
    draft
        .transfers()
        .into_iter()
        .map(|account: AccountRef| {
            let tasks: Vec<&SwarmTaskSpec> = draft
                .plan
                .tasks
                .iter()
                .filter(|t| t.account == account)
                .collect();
            let name = tasks
                .iter()
                .find(|t| !t.account_name.is_empty())
                .map_or_else(|| account.account.clone(), |t| t.account_name.clone());
            let mut roles: Vec<String> = Vec::new();
            for task in tasks {
                let role = l.t(role_label(task.role)).to_string();
                if !roles.contains(&role) {
                    roles.push(role);
                }
            }
            (name, roles.join(", "))
        })
        .collect()
}

pub fn reestimated(mut plan: SwarmPlan) -> SwarmPlan {
    plan.budget.max_calls = estimate_calls(&plan);
    plan
}

/// Entrega nova com o primeiro número de nome que ainda não está em uso.
pub fn add_delivery(l: L, plan: SwarmPlan, id: &str) -> SwarmPlan {
    let Some(role) = plan.producers().last().map(|t| t.role) else {
        return plan;
    };
    let number = (1..=plan.tasks.len() + 1)
        .find(|n| {
            let name = task_name(l, role, *n);
            plan.tasks.iter().all(|t| t.title != name)
        })
        .unwrap_or(plan.tasks.len() + 1);
    let before = plan.tasks.len();
    let added = plan.with_delivery(id, &task_name(l, role, number));
    if added.tasks.len() == before {
        added
    } else {
        reestimated(added)
    }
}

pub fn remove_delivery(plan: SwarmPlan, id: &str) -> SwarmPlan {
    let before = plan.tasks.len();
    let removed = plan.without_delivery(id);
    if removed.tasks.len() == before {
        removed
    } else {
        reestimated(removed)
    }
}

pub fn removable(plan: &SwarmPlan, task: &SwarmTaskSpec) -> bool {
    plan.routine.is_none()
        && task.role.produces()
        && plan.producers().count() > *plan.mode.deliveries().start()
}

/// Formata um valor de `input_values` para edição no campo da etapa isolada.
pub fn format_routine_input(value: Option<&Value>, value_type: RoutineValueType) -> String {
    match (value_type, value) {
        (RoutineValueType::Lista, Some(Value::Array(items))) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n"),
        (RoutineValueType::Texto | RoutineValueType::Veredito, Some(Value::String(s))) => s.clone(),
        _ => String::new(),
    }
}

/// Converte o texto digitado em valor tipado para `input_values` (lista = um item por linha).
pub fn parse_routine_input_draft(text: &str, value_type: RoutineValueType) -> Option<Value> {
    match value_type {
        RoutineValueType::Lista => {
            let items: Vec<Value> = text
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(|line| Value::String(line.to_string()))
                .collect();
            (!items.is_empty()).then_some(Value::Array(items))
        }
        RoutineValueType::Texto => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| Value::String(trimmed.to_string()))
        }
        RoutineValueType::Veredito => {
            let trimmed = text.trim().to_lowercase();
            (!trimmed.is_empty()).then_some(Value::String(trimmed))
        }
    }
}

pub fn can_add_delivery(plan: &SwarmPlan) -> bool {
    let n = plan.producers().count();
    plan.routine.is_none() && n > 0 && n < *plan.mode.deliveries().end()
}

fn seat_task(task: &mut SwarmTaskSpec, seat: &SwarmSeat) {
    task.account = seat.account.clone();
    task.account_name.clone_from(&seat.account_name);
    task.model_id.clone_from(&seat.model_id);
    task.model_name.clone_from(&seat.model_name);
    task.effort = None;
}

pub fn seated(plan: SwarmPlan, id: &str, seat: &SwarmSeat) -> SwarmPlan {
    plan.edit(id, |task| seat_task(task, seat))
}

/// A conta e o modelo de uma tarefa para todas.
pub fn seat_all(mut plan: SwarmPlan, from: &str) -> SwarmPlan {
    let Some(seat) = plan.tasks.iter().find(|t| t.id == from).map(seat_of) else {
        return plan;
    };
    for task in &mut plan.tasks {
        seat_task(task, &seat);
    }
    plan
}

pub fn seat_of(task: &SwarmTaskSpec) -> SwarmSeat {
    SwarmSeat {
        account: task.account.clone(),
        model_id: task.model_id.clone(),
        account_name: task.account_name.clone(),
        model_name: task.model_name.clone(),
    }
}

/// Linhas vazias ficam durante a digitação; o envio já as descarta.
pub fn criteria_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.split('\n').map(str::to_owned).collect()
    }
}

/// A resposta da entrevista é o critério que começa com `prefix`.
pub fn answer_of(criteria: &[String], prefix: &str) -> String {
    criteria
        .iter()
        .find_map(|c| c.strip_prefix(prefix))
        .unwrap_or_default()
        .to_owned()
}

pub fn with_answer(mut criteria: Vec<String>, prefix: &str, answer: &str) -> Vec<String> {
    let index = criteria.iter().position(|c| c.starts_with(prefix));
    let line = format!("{prefix}{}", answer.replace('\n', " "));
    match (index, answer.trim().is_empty()) {
        (Some(i), true) => {
            criteria.remove(i);
        }
        (Some(i), false) => criteria[i] = line,
        (None, false) => {
            criteria.retain(|c| !c.trim().is_empty());
            criteria.push(line);
        }
        (None, true) => {}
    }
    criteria
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use promptlens_core::swarm::{
        SwarmAttempt, SwarmBudget, SwarmOutcome, SwarmRoutine, SwarmTaskState, crew_plan,
        pilot_routine,
    };

    const L_PT: L = L(Lang::PtBr);

    #[test]
    fn delegated_goal_never_replaces_a_plan_in_progress() {
        let mut plan = plan(SwarmMode::Parallel);
        assert!(!accepts_goal(&plan, "Corrigir o resumo"));
        assert!(accepts_goal(&plan, " Planejar a busca "));
        plan.goal = " ".into();
        assert!(accepts_goal(&plan, "Corrigir o resumo"));
        plan.context.push(promptlens_core::swarm::SwarmContext {
            id: "a".into(),
            name: "a.md".into(),
            text: "x".into(),
        });
        assert!(!accepts_goal(&plan, "Corrigir o resumo"));
    }

    fn seat(account: &str) -> SwarmSeat {
        SwarmSeat {
            account: AccountRef::new("openai", account),
            model_id: "m1".into(),
            account_name: format!("Conta {account}"),
            model_name: "Modelo 1".into(),
        }
    }

    fn plan(mode: SwarmMode) -> SwarmPlan {
        let base = SwarmPlan {
            id: "p".into(),
            version: 1,
            mode,
            goal: "Planejar a busca".into(),
            criteria: Vec::new(),
            budget: SwarmBudget {
                max_calls: 1,
                max_concurrency: 2,
                max_iterations: 2,
            },
            tasks: Vec::new(),
            context: Vec::new(),
            project_name: None,
            project_id: None,
            routine: None,
        };
        let mut n = 0;
        crew_plan(
            &base,
            mode,
            &seat("a"),
            || {
                n += 1;
                format!("t{n}")
            },
            |role, number| task_name(L_PT, role, number),
        )
    }

    fn run(mode: SwarmMode) -> SwarmRun {
        let plan = plan(mode);
        SwarmRun {
            id: "r".into(),
            status: SwarmTaskStatus::Completed,
            outcome: Some(SwarmOutcome::Partial),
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
            created_at: 0,
            updated_at: 0,
            plan,
        }
    }

    fn set(run: &mut SwarmRun, index: usize, status: SwarmTaskStatus, failure: Option<&str>) {
        run.tasks[index].status = status;
        run.tasks[index].last_failure = failure.map(str::to_owned);
    }

    #[test]
    fn esc_walks_back_one_step() {
        assert_eq!(back_of(&Screen::Runs), None);
        assert_eq!(back_of(&Screen::Roles), Some(Screen::Mode));
        assert_eq!(back_of(&Screen::Mode), Some(Screen::Scope));
        assert_eq!(back_of(&Screen::Scope), Some(Screen::Runs));
        let output = Screen::Output {
            run: "r".into(),
            target: Target::Task("t1".into()),
        };
        assert_eq!(back_of(&output), Some(Screen::Run("r".into())));
    }

    #[test]
    fn state_follows_pause_outcome_and_refusal() {
        let mut r = run(SwarmMode::Debate);
        assert_eq!(run_state(&r), RunState::Partial);
        r.outcome = Some(SwarmOutcome::NeedsInput);
        assert_eq!(run_state(&r), RunState::NeedsInput);
        assert_eq!(primary(&r), Some(Primary::Answer));
        r.outcome = None;
        r.status = SwarmTaskStatus::Interrupted;
        r.paused = true;
        assert_eq!(run_state(&r), RunState::Paused);
        assert_eq!(primary(&r), Some(Primary::Resume));
        r.paused = false;
        r.status = SwarmTaskStatus::Failed;
        assert_eq!(run_state(&r), RunState::Failed);
        set(&mut r, 0, SwarmTaskStatus::Failed, Some("refused"));
        assert_eq!(run_state(&r), RunState::Refused);
    }

    #[test]
    fn stopped_run_counts_the_calls_that_were_in_flight() {
        let mut r = run(SwarmMode::Debate);
        set(&mut r, 0, SwarmTaskStatus::Interrupted, None);
        r.status = SwarmTaskStatus::Interrupted;
        assert_eq!(stopped_in_flight(&r), 1);
        r.status = SwarmTaskStatus::Cancelled;
        assert_eq!(stopped_in_flight(&r), 1);
        r.status = SwarmTaskStatus::Running;
        assert_eq!(stopped_in_flight(&r), 0);
        r.status = SwarmTaskStatus::Interrupted;
        set(&mut r, 0, SwarmTaskStatus::Completed, None);
        assert_eq!(stopped_in_flight(&r), 0);
    }

    #[test]
    fn uncertain_and_failed_tasks_explain_and_only_then_offer_retry() {
        let mut r = run(SwarmMode::Parallel);
        set(
            &mut r,
            0,
            SwarmTaskStatus::Uncertain,
            Some("outcome_unknown"),
        );
        set(&mut r, 1, SwarmTaskStatus::Failed, Some("usage_limit"));
        set(&mut r, 2, SwarmTaskStatus::Blocked, None);
        assert_eq!(problem_key(&r, "t1"), Some("ui.swarm_fail_uncertain"));
        assert_eq!(problem_key(&r, "t2"), Some("ui.swarm_fail_usage_limit"));
        assert_eq!(problem_key(&r, "t3"), Some("ui.swarm_fail_dependency"));
        assert!(can_retry(&r, "t1") && can_retry(&r, "t2"));
        assert!(!can_retry(&r, "t3"));
        r.status = SwarmTaskStatus::Running;
        assert!(!can_retry(&r, "t1"), "com o enxame andando não repete");
    }

    #[test]
    fn a_task_stopped_by_the_call_limit_can_be_retried() {
        let mut r = run(SwarmMode::Parallel);
        r.calls_spent = r.plan.budget.max_calls;
        assert!(stopped_by_limit(&r, "t1"));
        assert_eq!(problem_key(&r, "t1"), Some("ui.swarm_fail_limit"));
        assert!(!stopped_by_limit(&r, "t3"), "o integrador ainda espera");
    }

    #[test]
    fn final_text_waits_for_the_run_to_stop() {
        let mut r = run(SwarmMode::Debate);
        r.final_summary = Some("Entrega".into());
        r.minority_arguments = vec!["Outro caminho".into()];
        r.status = SwarmTaskStatus::Running;
        assert_eq!(final_text(&r), None);
        assert_eq!(markdown(L_PT, &r), None);
        r.status = SwarmTaskStatus::Completed;
        r.outcome = Some(SwarmOutcome::Complete);
        assert_eq!(primary(&r), Some(Primary::Continue));
        let usable = usable_text(L_PT, &r).unwrap();
        assert!(usable.starts_with("Entrega\n\n") && usable.ends_with("- Outro caminho"));
        let report = markdown(L_PT, &r).unwrap();
        assert!(report.starts_with("# Planejar a busca\n"));
        assert!(report.contains("Debate") && report.contains("Outro caminho"));
    }

    #[test]
    fn routine_output_is_read_as_text() {
        let mut r = run(SwarmMode::Parallel);
        let json = r#"{"pendencias":[],"parecer":"approve","extra":"x"}"#;
        assert_eq!(readable_output(L_PT, &r, json), json, "só em rotina");
        r.plan.routine = Some(SwarmRoutine {
            spec: pilot_routine(),
            subroutines: Default::default(),
            input_values: Default::default(),
            isolated_step_id: None,
            variant_conflict: false,
        });
        r.final_summary = Some(json.into());
        assert_eq!(
            usable_text(L_PT, &r).unwrap(),
            "**Parecer**\n\nAprovado\n\n**Pendências**\n\nNenhum item.\n\n**extra**\n\nx"
        );
        let plan = r#"{"etapas":["a","b"],"plano":"Fazer"}"#;
        assert_eq!(
            readable_output(L_PT, &r, plan),
            "**Plano**\n\nFazer\n\n**Etapas**\n\n- a\n- b"
        );
        for odd in ["texto livre", "{}", r#"{"n":1}"#, r#"{"lista":[1]}"#] {
            assert_eq!(readable_output(L_PT, &r, odd), odd);
        }
    }

    #[test]
    fn partial_text_is_opened_before_an_older_delivery() {
        let mut r = run(SwarmMode::Parallel);
        assert_eq!(output_of(&r, "t1"), None);
        r.tasks[0].partial_text = "meio texto".into();
        assert_eq!(output_of(&r, "t1"), Some(Target::Task("t1".into())));
    }

    #[test]
    fn seconds_come_from_the_completed_attempt() {
        let mut r = run(SwarmMode::Parallel);
        r.tasks[0].attempts.push(SwarmAttempt {
            attempt_id: "a".into(),
            request_id: "q".into(),
            task_id: "t1".into(),
            number: 1,
            status: SwarmTaskStatus::Completed,
            started_at: 1_000,
            finished_at: Some(13_500),
            failure: None,
            artifact_id: None,
            artifact_version: None,
        });
        assert_eq!(seconds_of(&r, "t1"), Some(12));
    }

    fn profile(id: &str, preset: &str, model: &str, enabled: bool) -> Profile {
        let mut p = Profile::from_preset(id, preset);
        p.model = model.into();
        p.enabled = enabled;
        p
    }

    #[test]
    fn seats_join_the_configured_model_and_the_catalog_without_repeats() {
        let profiles = [
            profile("a", "openai", "m1", true),
            profile("b", "openai", "m2", false),
        ];
        let seats = seat_options(&profiles, |_| {
            ["m1", "m3"]
                .map(|id| ModelInfo {
                    id: id.into(),
                    name: String::new(),
                })
                .to_vec()
        });
        let ids: Vec<&str> = seats.iter().map(|s| s.model_id.as_str()).collect();
        assert_eq!(ids, ["m1", "m3"]);
        assert_eq!(seats[1].model_name, "m3");
    }

    #[test]
    fn start_needs_seats_consent_and_a_valid_plan() {
        let mut draft = SwarmDraft::new(plan(SwarmMode::Parallel));
        let seats = [seat("a"), seat("b")];
        assert!(can_start(&draft, &seats, false));
        assert!(!can_start(&draft, &seats, true));
        assert!(!can_start(&draft, &[], false));

        draft.plan = seated(draft.plan, "t2", &seats[1]);
        assert!(draft.needs_consent() && !can_start(&draft, &seats, false));
        let who = receivers(L_PT, &draft);
        assert_eq!(who.len(), 2);
        assert_eq!(who[1].0, "Conta b");
        draft.consented = draft.transfers();
        assert!(can_start(&draft, &seats, false));

        assert!(!can_start(&draft, &seats[..1], false));
        assert_eq!(plan_problems(L_PT, &draft.plan, &seats[..1]).len(), 1);
        draft.plan.goal.clear();
        assert_eq!(
            plan_problems(L_PT, &draft.plan, &seats),
            ["Escreva o objetivo."]
        );
    }

    #[test]
    fn deliveries_keep_the_limits_of_the_mode_and_the_estimate() {
        let start = plan(SwarmMode::Parallel);
        assert!(can_add_delivery(&start));
        assert!(!removable(&start, &start.tasks[0]));
        let added = add_delivery(L_PT, start, "n1");
        assert_eq!(added.producers().count(), 3);
        assert!(added.tasks.iter().any(|t| t.title == "Entrega 3"));
        assert_eq!(added.budget.max_calls, estimate_calls(&added));
        assert!(removable(&added, &added.tasks[0]));
        assert_eq!(remove_delivery(added, "n1").producers().count(), 2);
    }

    #[test]
    fn one_seat_can_be_copied_to_every_role() {
        let mixed = seated(plan(SwarmMode::Boost), "t1", &seat("b"));
        let same = seat_all(mixed, "t1");
        assert_eq!(same.accounts().len(), 1);
    }

    #[test]
    fn interview_answers_live_in_the_criteria() {
        let prefix = "Como conferir: ";
        let criteria = with_answer(
            vec!["Rápido".into(), String::new()],
            prefix,
            "rodar o teste",
        );
        assert_eq!(criteria, ["Rápido", "Como conferir: rodar o teste"]);
        assert_eq!(answer_of(&criteria, prefix), "rodar o teste");
        assert_eq!(with_answer(criteria, prefix, " "), ["Rápido"]);
        assert!(criteria_lines("").is_empty());
        assert_eq!(criteria_lines("a\n\nb"), ["a", "", "b"]);
    }

    #[test]
    fn every_engine_failure_code_has_its_own_sentence() {
        for code in [
            "reauth",
            "forbidden",
            "usage_limit",
            "offline",
            "service_unavailable",
            "account_unavailable",
            "model_unavailable",
            "refused",
            "output_limit",
            "request_too_large",
            "outcome_unknown",
            "source_blocked",
            "source_unconfirmed",
            "storage_unavailable",
            "mask_failed",
            ROUTINE_INVALID_OUTPUT,
            ROUTINE_REVIEW_REJECTED,
        ] {
            assert_ne!(failure_key(code), "ui.swarm_fail_unexpected", "{code}");
        }
        assert_eq!(failure_key("unexpected"), "ui.swarm_fail_unexpected");
    }

    #[test]
    fn routine_plan_errors_and_isolated_estimate_are_clear() {
        use promptlens_core::swarm::{
            RoutineBudget, RoutineSpec, RoutineStep, RoutineValueType, pilot_routine, routine_plan,
        };
        use std::collections::BTreeMap;

        let base = plan(SwarmMode::Parallel);
        let full = routine_plan(
            &base,
            pilot_routine(),
            &seat("a"),
            BTreeMap::new(),
            BTreeMap::new(),
            None,
        );
        assert_eq!(estimate_calls(&full), 3);
        assert_eq!(plan_label(&base), "ui.swarm_mode_parallel");
        assert_eq!(plan_label(&full), "ui.swarm_routine_pilot_title");
        let titles: Vec<_> = full.tasks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["esclarecer", "planejar", "revisar"]);
        assert!(!can_add_delivery(&full));
        let isolated = full
            .clone()
            .with_isolated_routine_step(Some("esclarecer-planejar-revisar/planejar".into()));
        assert_eq!(estimate_calls(&isolated), 1);
        let iso_problems = plan_problems(L_PT, &isolated, &[seat("a")]);
        assert!(
            iso_problems.iter().any(|p| p.contains("etapa isolada")),
            "deveria exigir entradas da etapa isolada: {iso_problems:?}"
        );
        let parsed_list = parse_routine_input_draft("A\n\n B ", RoutineValueType::Lista).unwrap();
        assert_eq!(
            format_routine_input(Some(&parsed_list), RoutineValueType::Lista),
            "A\nB"
        );

        let over_budget = RoutineSpec {
            id: "curto".into(),
            version: 1,
            inputs: BTreeMap::from([("pedido".into(), RoutineValueType::Texto)]),
            budget: RoutineBudget {
                max_calls: 1,
                max_depth: 3,
            },
            steps: vec![
                RoutineStep {
                    id: "a".into(),
                    skill: Some("esclarecer".into()),
                    routine: None,
                    inputs: BTreeMap::from([("pedido".into(), "input.pedido".into())]),
                    outputs: BTreeMap::from([("escopo".into(), RoutineValueType::Texto)]),
                    depends_on: Vec::new(),
                },
                RoutineStep {
                    id: "b".into(),
                    skill: Some("revisar".into()),
                    routine: None,
                    inputs: BTreeMap::from([("escopo".into(), "a.escopo".into())]),
                    outputs: BTreeMap::from([("parecer".into(), RoutineValueType::Veredito)]),
                    depends_on: vec!["a".into()],
                },
            ],
        };
        let invalid_plan = routine_plan(
            &base,
            over_budget,
            &seat("a"),
            BTreeMap::new(),
            BTreeMap::new(),
            None,
        );
        let problems = plan_problems(L_PT, &invalid_plan, &[seat("a")]);
        assert!(
            problems.iter().any(|p| p.contains("orçamento")),
            "deveria explicar orçamento insuficiente: {problems:?}"
        );

        let mut conflicted = full;
        conflicted.routine.as_mut().unwrap().variant_conflict = true;
        let conflict_problems = plan_problems(L_PT, &conflicted, &[seat("a")]);
        assert!(
            conflict_problems.iter().any(|p| p.contains("conflito")),
            "deveria explicar conflito da variante: {conflict_problems:?}"
        );
        // Etapa isolada continua permitida mesmo quando a variante está em conflito.
        let iso_conflicted = conflicted
            .with_isolated_routine_step(Some("esclarecer-planejar-revisar/esclarecer".into()));
        assert!(
            plan_problems(L_PT, &iso_conflicted, &[seat("a")]).is_empty(),
            "etapa isolada não deveria ser bloqueada pelo conflito"
        );
        assert_eq!(
            refusal_key(SwarmStart::VariantConflict),
            "ui.swarm_refused_variant_conflict"
        );
        assert_eq!(
            refusal_key(SwarmStart::VariantOutdated),
            "ui.swarm_refused_variant_outdated"
        );
    }
}
