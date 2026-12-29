//! Regras puras do Criador de Prompts de Enxame e leitura do histórico salvo (sem janela e sem serviço).

use crate::i18n::L;
use gpui::SharedString;
use promptlens_core::i18n::Lang;
use promptlens_core::swarm::advisor::{SliceWarning, slice_warnings as compute_slice_warnings};
use promptlens_core::swarm::templates::WorkerSlice;
use promptlens_core::swarm::{
    ArtifactRef, SwarmArtifact, SwarmContextNote, SwarmMode, SwarmPlan, SwarmPromptDraft,
    SwarmReview, SwarmRole, SwarmRun, SwarmTarget, SwarmTaskSpec, SwarmTaskStatus,
    SwarmTemplateGroup, SwarmTemplateId, TeamworkPath, Verdict, WorkspaceIsolation,
    render_swarm_prompt,
};
use serde_json::Value;
use std::collections::HashSet;

/// Tela aberta dentro da área Enxame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Screen {
    /// Criador de prompts reutilizáveis (padrão).
    #[default]
    Builder,
    /// Lista somente leitura de execuções já salvas em disco.
    Runs,
    /// Detalhe somente leitura de uma execução salva.
    Run(String),
    /// Leitura de uma versão entregue ou texto parcial de uma tarefa.
    Output { run: String, target: Target },
}

/// O que a tela de saída mostra: uma versão entregue ou o texto parcial de uma tarefa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Artifact(ArtifactRef),
    Task(String),
}

/// Para onde `Esc` leva dentro da área. `None`: a janela segue o comportamento padrão.
pub fn back_of(screen: &Screen) -> Option<Screen> {
    match screen {
        Screen::Builder => None,
        Screen::Runs => Some(Screen::Builder),
        Screen::Run(_) => Some(Screen::Runs),
        Screen::Output { run, .. } => Some(Screen::Run(run.clone())),
    }
}

// --- Criador de Prompts ---

pub fn lang_code(lang: Lang) -> &'static str {
    match lang {
        Lang::PtBr => "pt-BR",
        Lang::En => "en",
    }
}

pub fn template_title_key(id: SwarmTemplateId) -> &'static str {
    match id {
        SwarmTemplateId::SwarmParallelImpl => "ui.swarm_tpl_parallel_title",
        SwarmTemplateId::SwarmCrossModel => "ui.swarm_tpl_cross_model_title",
        SwarmTemplateId::SwarmInvestigation => "ui.swarm_tpl_investigation_title",
        SwarmTemplateId::SwarmTestRepair => "ui.swarm_tpl_test_repair_title",
        SwarmTemplateId::Boost => "ui.swarm_tpl_boost_title",
        SwarmTemplateId::Teamwork => "ui.swarm_tpl_teamwork_title",
        SwarmTemplateId::Subagents => "ui.swarm_tpl_subagents_title",
    }
}

pub fn template_short_desc_key(id: SwarmTemplateId) -> &'static str {
    match id {
        SwarmTemplateId::SwarmParallelImpl => "ui.swarm_tpl_parallel_desc",
        SwarmTemplateId::SwarmCrossModel => "ui.swarm_tpl_cross_model_desc",
        SwarmTemplateId::SwarmInvestigation => "ui.swarm_tpl_investigation_desc",
        SwarmTemplateId::SwarmTestRepair => "ui.swarm_tpl_test_repair_desc",
        SwarmTemplateId::Boost => "ui.swarm_tpl_boost_desc",
        SwarmTemplateId::Teamwork => "ui.swarm_tpl_teamwork_desc",
        SwarmTemplateId::Subagents => "ui.swarm_tpl_subagents_desc",
    }
}

pub fn template_when_key(id: SwarmTemplateId) -> &'static str {
    match id {
        SwarmTemplateId::SwarmParallelImpl => "ui.swarm_tpl_parallel_when",
        SwarmTemplateId::SwarmCrossModel => "ui.swarm_tpl_cross_model_when",
        SwarmTemplateId::SwarmInvestigation => "ui.swarm_tpl_investigation_when",
        SwarmTemplateId::SwarmTestRepair => "ui.swarm_tpl_test_repair_when",
        SwarmTemplateId::Boost => "ui.swarm_tpl_boost_when",
        SwarmTemplateId::Teamwork => "ui.swarm_tpl_teamwork_when",
        SwarmTemplateId::Subagents => "ui.swarm_tpl_subagents_when",
    }
}

pub fn template_coord_key(id: SwarmTemplateId) -> &'static str {
    match id {
        SwarmTemplateId::SwarmParallelImpl => "ui.swarm_tpl_parallel_coord",
        SwarmTemplateId::SwarmCrossModel => "ui.swarm_tpl_cross_model_coord",
        SwarmTemplateId::SwarmInvestigation => "ui.swarm_tpl_investigation_coord",
        SwarmTemplateId::SwarmTestRepair => "ui.swarm_tpl_test_repair_coord",
        SwarmTemplateId::Boost => "ui.swarm_tpl_boost_coord",
        SwarmTemplateId::Teamwork => "ui.swarm_tpl_teamwork_coord",
        SwarmTemplateId::Subagents => "ui.swarm_tpl_subagents_coord",
    }
}

pub fn template_verify_key(id: SwarmTemplateId) -> &'static str {
    match id {
        SwarmTemplateId::SwarmParallelImpl => "ui.swarm_tpl_parallel_verify",
        SwarmTemplateId::SwarmCrossModel => "ui.swarm_tpl_cross_model_verify",
        SwarmTemplateId::SwarmInvestigation => "ui.swarm_tpl_investigation_verify",
        SwarmTemplateId::SwarmTestRepair => "ui.swarm_tpl_test_repair_verify",
        SwarmTemplateId::Boost => "ui.swarm_tpl_boost_verify",
        SwarmTemplateId::Teamwork => "ui.swarm_tpl_teamwork_verify",
        SwarmTemplateId::Subagents => "ui.swarm_tpl_subagents_verify",
    }
}

pub fn slices_label_key(id: SwarmTemplateId, teamwork_path: TeamworkPath) -> &'static str {
    match id {
        SwarmTemplateId::SwarmParallelImpl => "ui.swarm_slices_files",
        SwarmTemplateId::SwarmCrossModel => "ui.swarm_slices_modules",
        SwarmTemplateId::SwarmInvestigation => "ui.swarm_slices_hypotheses",
        SwarmTemplateId::SwarmTestRepair => "ui.swarm_slices_packages",
        SwarmTemplateId::Boost => "ui.swarm_slices_focus",
        SwarmTemplateId::Teamwork if teamwork_path == TeamworkPath::IterativeCoding => {
            "ui.swarm_slices_iterative_steps"
        }
        SwarmTemplateId::Teamwork => "ui.swarm_slices_milestones",
        SwarmTemplateId::Subagents => "ui.swarm_slices_scope",
    }
}

pub fn slices_hint_key(id: SwarmTemplateId, teamwork_path: TeamworkPath) -> &'static str {
    match id {
        SwarmTemplateId::SwarmParallelImpl => "ui.swarm_slices_files_hint",
        SwarmTemplateId::SwarmCrossModel => "ui.swarm_slices_modules_hint",
        SwarmTemplateId::SwarmInvestigation => "ui.swarm_slices_hypotheses_hint",
        SwarmTemplateId::SwarmTestRepair => "ui.swarm_slices_packages_hint",
        SwarmTemplateId::Boost => "ui.swarm_slices_focus_hint",
        SwarmTemplateId::Teamwork if teamwork_path == TeamworkPath::IterativeCoding => {
            "ui.swarm_slices_iterative_steps_hint"
        }
        SwarmTemplateId::Teamwork => "ui.swarm_slices_milestones_hint",
        SwarmTemplateId::Subagents => "ui.swarm_slices_scope_hint",
    }
}

/// Verdadeiro quando há algum campo preenchido, nota de contexto ou opção diferente do padrão.
pub fn has_clearable_content(draft: &SwarmPromptDraft) -> bool {
    let default = SwarmPromptDraft::for_template(draft.template);
    !draft.goal.trim().is_empty()
        || !draft.slices.is_empty()
        || !draft.constraints.is_empty()
        || !draft.verification.trim().is_empty()
        || !draft.verifier_model.trim().is_empty()
        || !draft.teamwork_done.trim().is_empty()
        || !draft.teamwork_keep.trim().is_empty()
        || !draft.teamwork_check.trim().is_empty()
        || (!draft.subagent_target.trim().is_empty()
            && draft.subagent_target.trim() != default.subagent_target)
        || !draft.context_notes.is_empty()
        || draft.target != default.target
        || draft.workspace_isolation != default.workspace_isolation
        || draft.teamwork_path != default.teamwork_path
        || draft.lean_mode != default.lean_mode
}

/// Verdadeiro quando o compositor de Melhorar já tem texto diferente e precisa de confirmação.
pub fn needs_improve_overwrite_confirm(composer_text: &str, incoming: &str) -> bool {
    !composer_text.trim().is_empty() && composer_text != incoming
}

/// Prepara um rascunho limpo para delegação, limpando campos de sessões anteriores.
pub fn delegated_draft(
    current: &SwarmPromptDraft,
    goal: &str,
    context_notes: Vec<SwarmContextNote>,
) -> SwarmPromptDraft {
    let mut next = SwarmPromptDraft::for_template(current.template);
    next.target = current.target;
    next.goal = goal.to_string();
    next.context_notes = context_notes;
    next
}

pub fn template_glyph(id: SwarmTemplateId) -> &'static str {
    match id {
        SwarmTemplateId::SwarmParallelImpl => "▦",
        SwarmTemplateId::SwarmCrossModel => "◈",
        SwarmTemplateId::SwarmInvestigation => "⌕",
        SwarmTemplateId::SwarmTestRepair => "✓",
        SwarmTemplateId::Boost => "⚡",
        SwarmTemplateId::Teamwork => "◎",
        SwarmTemplateId::Subagents => "↳",
    }
}

pub fn group_label_key(group: SwarmTemplateGroup) -> &'static str {
    match group {
        SwarmTemplateGroup::Swarm => "ui.swarm_group_swarm",
        SwarmTemplateGroup::MultiAgent => "ui.swarm_group_multi_agent",
    }
}

pub fn target_label_key(target: SwarmTarget) -> &'static str {
    match target {
        SwarmTarget::Antigravity => "ui.swarm_target_antigravity",
        SwarmTarget::CodexSubagents => "ui.swarm_target_codex_subagents",
        SwarmTarget::ClaudeSubagents => "ui.swarm_target_claude_subagents",
        SwarmTarget::ClaudeAgentTeams => "ui.swarm_target_claude_agent_teams",
    }
}

pub fn workspace_label_key(ws: WorkspaceIsolation) -> &'static str {
    match ws {
        WorkspaceIsolation::Shared => "ui.swarm_ws_shared",
        WorkspaceIsolation::PerWorkerCopy => "ui.swarm_ws_isolated",
    }
}

pub fn teamwork_path_label_key(path: TeamworkPath) -> &'static str {
    match path {
        TeamworkPath::DistributedCoding => "ui.swarm_tw_distributed",
        TeamworkPath::IterativeCoding => "ui.swarm_tw_iterative",
        TeamworkPath::DocumentReview => "ui.swarm_tw_document",
        TeamworkPath::MathProof => "ui.swarm_tw_math",
    }
}

pub fn parse_lines(raw: &str) -> Vec<String> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Refaz as fatias a partir das linhas do campo sem perder o contrato já preenchido.
pub fn merge_slices(old: &[WorkerSlice], lines: &[String]) -> Vec<WorkerSlice> {
    let mut used = vec![false; old.len()];
    let mut paired: Vec<Option<usize>> = lines
        .iter()
        .map(|line| {
            let found = (0..old.len()).find(|&i| !used[i] && old[i].owns == *line)?;
            used[found] = true;
            Some(found)
        })
        .collect();
    if old.len() == lines.len() {
        for (i, pair) in paired.iter_mut().enumerate() {
            if pair.is_none() && !used[i] {
                used[i] = true;
                *pair = Some(i);
            }
        }
    }
    lines
        .iter()
        .zip(paired)
        .map(|(line, pair)| {
            let mut slice = pair.map(|i| old[i].clone()).unwrap_or_default();
            slice.owns.clone_from(line);
            slice
        })
        .collect()
}

pub fn preview_prompt(draft: &SwarmPromptDraft, lang: Lang) -> String {
    render_swarm_prompt(draft, lang_code(lang))
}

/// Cache derivado do rascunho atual do Criador de Prompts, indexado por revisão e idioma.
#[derive(Debug, Default)]
pub struct BuilderCache {
    preview: Option<(u64, Lang, SharedString)>,
    warnings: Option<(u64, Vec<SliceWarning>)>,
    runs: Option<(u64, std::sync::Arc<[std::sync::Arc<SwarmRun>]>)>,
}

impl BuilderCache {
    pub fn preview_prompt(
        &mut self,
        revision: u64,
        draft: &SwarmPromptDraft,
        lang: Lang,
    ) -> SharedString {
        self.preview_prompt_with(revision, lang, || preview_prompt(draft, lang))
    }

    pub fn slice_warnings(&mut self, revision: u64, slices: &[WorkerSlice]) -> Vec<SliceWarning> {
        self.slice_warnings_with(revision, || {
            let owners: Vec<String> = slices.iter().map(|s| s.owns.clone()).collect();
            compute_slice_warnings(&owners)
        })
    }

    pub fn cached_runs(
        &mut self,
        revision: u64,
        compute: impl FnOnce() -> Vec<std::sync::Arc<SwarmRun>>,
    ) -> std::sync::Arc<[std::sync::Arc<SwarmRun>]> {
        if let Some((cached_rev, cached)) = &self.runs
            && *cached_rev == revision
        {
            return std::sync::Arc::clone(cached);
        }
        let runs: std::sync::Arc<[std::sync::Arc<SwarmRun>]> = compute().into();
        self.runs = Some((revision, std::sync::Arc::clone(&runs)));
        runs
    }
    fn preview_prompt_with(
        &mut self,
        revision: u64,
        lang: Lang,
        compute: impl FnOnce() -> String,
    ) -> SharedString {
        if let Some((cached_rev, cached_lang, cached)) = &self.preview
            && *cached_rev == revision
            && *cached_lang == lang
        {
            return cached.clone();
        }
        let rendered: SharedString = compute().into();
        self.preview = Some((revision, lang, rendered.clone()));
        rendered
    }

    fn slice_warnings_with(
        &mut self,
        revision: u64,
        compute: impl FnOnce() -> Vec<SliceWarning>,
    ) -> Vec<SliceWarning> {
        if let Some((cached_rev, cached)) = &self.warnings
            && *cached_rev == revision
        {
            return cached.clone();
        }
        let warnings = compute();
        self.warnings = Some((revision, warnings.clone()));
        warnings
    }
}

pub fn quick_prompt_title(l: L, draft: &SwarmPromptDraft) -> String {
    let base = l.t(template_title_key(draft.template));
    let goal = draft.goal.trim();
    if goal.is_empty() {
        return base.to_string();
    }
    let first = goal.lines().next().unwrap_or(goal).trim();
    let short: String = first.chars().take(48).collect();
    if first.chars().count() > 48 {
        format!("{base}: {short}…")
    } else {
        format!("{base}: {short}")
    }
}

// --- Histórico somente leitura ---

pub fn mode_label(mode: SwarmMode) -> &'static str {
    match mode {
        SwarmMode::Parallel => "ui.swarm_mode_parallel",
        SwarmMode::Boost => "ui.swarm_mode_boost",
        SwarmMode::Teamwork => "ui.swarm_mode_teamwork",
        SwarmMode::Debate => "ui.swarm_mode_debate",
    }
}

pub fn plan_label(plan: &SwarmPlan) -> &'static str {
    if plan.routine.is_some() {
        "ui.swarm_routine_pilot_title"
    } else {
        mode_label(plan.mode)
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

/// Estado geral que a pessoa lê de uma execução salva.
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

pub fn failure_key(code: &str) -> &'static str {
    use promptlens_core::swarm::engine::{BLOCK_ACCOUNT, BLOCK_SOURCE, BLOCK_UNCONFIRMED};
    use promptlens_core::swarm::{ROUTINE_INVALID_OUTPUT, ROUTINE_REVIEW_REJECTED};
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

pub fn status_of(run: &SwarmRun, task_id: &str) -> SwarmTaskStatus {
    run.task(task_id)
        .map_or(SwarmTaskStatus::Pending, |t| t.status)
}

pub fn spec<'a>(run: &'a SwarmRun, task_id: &str) -> Option<&'a SwarmTaskSpec> {
    run.plan.tasks.iter().find(|t| t.id == task_id)
}

pub fn model_of(l: L, spec: &SwarmTaskSpec) -> String {
    if !spec.model_name.is_empty() {
        spec.model_name.clone()
    } else if !spec.model_id.is_empty() {
        spec.model_id.clone()
    } else {
        l.t("ui.model_default").to_string()
    }
}

fn stopped_by_limit(run: &SwarmRun, task_id: &str) -> bool {
    run.status != SwarmTaskStatus::Running
        && !matches!(
            run.status,
            SwarmTaskStatus::Interrupted | SwarmTaskStatus::Cancelled
        )
        && run.outcome == Some(promptlens_core::swarm::SwarmOutcome::Partial)
        && run.calls_spent >= run.plan.budget.max_calls
        && status_of(run, task_id) == SwarmTaskStatus::Pending
        && spec(run, task_id).is_some_and(|s| {
            s.depends_on
                .iter()
                .all(|d| status_of(run, d) == SwarmTaskStatus::Completed)
        })
}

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

pub fn partial_of<'a>(run: &'a SwarmRun, task_id: &str) -> Option<&'a str> {
    let text = run.task(task_id)?.partial_text.as_str();
    (!text.trim().is_empty()).then_some(text)
}

pub fn output_of(run: &SwarmRun, task_id: &str) -> Option<Target> {
    if partial_of(run, task_id).is_some() {
        return Some(Target::Task(task_id.to_owned()));
    }
    latest_artifact(run, task_id).map(|a| Target::Artifact(a.reference()))
}

fn answers_with_verdict(role: SwarmRole) -> bool {
    matches!(
        role,
        SwarmRole::Verifier | SwarmRole::Challenger | SwarmRole::Reviewer | SwarmRole::Arbiter
    )
}

pub fn review_by<'a>(run: &'a SwarmRun, task_id: &str) -> Option<&'a SwarmReview> {
    if let Some(discarded) = run.discarded_review(task_id) {
        return Some(discarded);
    }
    run.reviews
        .iter()
        .rfind(|r| r.task_id == task_id && !r.invalidated)
}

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

pub fn current_milestone(run: &SwarmRun) -> usize {
    let list = milestones(run);
    list.iter()
        .position(|t| !is_accepted(run, &t.id))
        .unwrap_or_else(|| list.len().saturating_sub(1))
}

pub fn is_revised(run: &SwarmRun) -> bool {
    run.plan.mode == SwarmMode::Teamwork && run_state(run) == RunState::Complete
}

pub fn delivered_version(run: &SwarmRun) -> i32 {
    milestones(run)
        .iter()
        .filter_map(|t| latest_artifact(run, &t.id))
        .map(|a| a.version)
        .max()
        .unwrap_or(0)
}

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

pub fn final_text(run: &SwarmRun) -> Option<&str> {
    run.final_summary
        .as_deref()
        .filter(|t| !t.trim().is_empty() && run.status != SwarmTaskStatus::Running)
}

const ROUTINE_FIELDS: [(&str, &str); 6] = [
    ("escopo", "ui.swarm_routine_field_scope"),
    ("criterios", "ui.swarm_routine_field_criteria"),
    ("plano", "ui.swarm_routine_field_plan"),
    ("etapas", "ui.swarm_routine_field_steps"),
    ("parecer", "ui.swarm_routine_field_verdict"),
    ("pendencias", "ui.swarm_routine_field_pending"),
];

pub fn readable_output(l: L, run: &SwarmRun, content: &str) -> String {
    run.plan
        .routine
        .as_ref()
        .and_then(|_| routine_markdown(l, content))
        .unwrap_or_else(|| content.to_owned())
}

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

pub fn is_verdict(run: &SwarmRun, artifact: &SwarmArtifact) -> bool {
    run.plan.routine.is_none() && answers_with_verdict(artifact.author_role)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lines_trims_and_skips_empty() {
        assert_eq!(
            parse_lines("  a.rs \n\n  b.rs  \n   \nc.rs"),
            vec!["a.rs", "b.rs", "c.rs"]
        );
    }

    fn filled(owns: &str, name: &str) -> WorkerSlice {
        WorkerSlice {
            name: name.into(),
            owns: owns.into(),
            ..Default::default()
        }
    }

    fn merged(old: &[WorkerSlice], lines: &[&str]) -> Vec<(String, String)> {
        let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        merge_slices(old, &lines)
            .into_iter()
            .map(|s| (s.owns, s.name))
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected
            .iter()
            .map(|(o, n)| (o.to_string(), n.to_string()))
            .collect()
    }

    #[test]
    fn merge_slices_keeps_contracts() {
        let old = [filled("a", "1"), filled("b", "2"), filled("c", "3")];
        // editar uma linha
        assert_eq!(
            merged(&old, &["a", "b2", "c"]),
            pairs(&[("a", "1"), ("b2", "2"), ("c", "3")])
        );
        // inserir no meio
        assert_eq!(
            merged(&old, &["a", "x", "b", "c"]),
            pairs(&[("a", "1"), ("x", ""), ("b", "2"), ("c", "3")])
        );
        // remover no meio
        assert_eq!(merged(&old, &["a", "c"]), pairs(&[("a", "1"), ("c", "3")]));
        // reordenar
        assert_eq!(
            merged(&old, &["c", "a", "b"]),
            pairs(&[("c", "3"), ("a", "1"), ("b", "2")])
        );
        // duas linhas iguais
        let twins = [filled("a", "1"), filled("a", "2")];
        assert_eq!(
            merged(&twins, &["a", "a"]),
            pairs(&[("a", "1"), ("a", "2")])
        );
        assert_eq!(merged(&twins, &["a"]), pairs(&[("a", "1")]));
    }

    #[test]
    fn preview_renders_selected_template_in_app_language() {
        let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::SwarmCrossModel);
        draft.goal = "Audit cache invalidation".to_string();
        draft.verifier_model = "gemini-pro".to_string();
        let pt = preview_prompt(&draft, Lang::PtBr);
        let en = preview_prompt(&draft, Lang::En);
        assert!(pt.starts_with("/swarm Audit cache invalidation"));
        assert!(pt.contains("gemini-pro"));
        assert!(en.starts_with("/swarm Audit cache invalidation"));
        assert!(en.contains("Cross-model verification"));
    }

    #[test]
    fn quick_prompt_title_uses_template_and_goal_summary() {
        let l = L(Lang::PtBr);
        let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::Boost);
        assert_eq!(quick_prompt_title(l, &draft), "Boost");
        draft.goal = "Corrigir deadlock no scheduler".to_string();
        assert_eq!(
            quick_prompt_title(l, &draft),
            "Boost: Corrigir deadlock no scheduler"
        );
    }

    #[test]
    fn back_navigation_returns_through_read_only_history() {
        let target = Target::Task("t1".to_string());
        assert_eq!(back_of(&Screen::Builder), None);
        assert_eq!(back_of(&Screen::Runs), Some(Screen::Builder));
        assert_eq!(back_of(&Screen::Run("r1".into())), Some(Screen::Runs));
        assert_eq!(
            back_of(&Screen::Output {
                run: "r1".into(),
                target
            }),
            Some(Screen::Run("r1".into()))
        );
    }

    #[test]
    fn routine_markdown_formats_known_fields_and_verdict() {
        let l = L(Lang::En);
        let raw = r#"{"escopo":"Auth","parecer":"approve","pendencias":[]}"#;
        let out = routine_markdown(l, raw).unwrap();
        assert!(out.contains("**Scope**\n\nAuth"));
        assert!(out.contains("**Verdict**\n\nApproved"));
        assert!(out.contains("**Open points**\n\nNone."));
    }

    #[test]
    fn builder_cache_reuses_preview_and_warnings_until_revision_or_lang_changes() {
        let mut cache = BuilderCache::default();
        let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::SwarmParallelImpl);
        draft.goal = "Refactor cache".to_string();
        draft.slices = vec![filled("src/a.rs", "A"), filled("src/a.rs", "B")];

        let mut preview_calls = 0usize;
        let first_pt = cache.preview_prompt_with(0, Lang::PtBr, || {
            preview_calls += 1;
            preview_prompt(&draft, Lang::PtBr)
        });
        let second_pt = cache.preview_prompt_with(0, Lang::PtBr, || {
            preview_calls += 1;
            preview_prompt(&draft, Lang::PtBr)
        });
        assert_eq!(preview_calls, 1);
        assert_eq!(first_pt, second_pt);

        // Changing language invalidates preview even when draft_revision is unchanged.
        let first_en = cache.preview_prompt_with(0, Lang::En, || {
            preview_calls += 1;
            preview_prompt(&draft, Lang::En)
        });
        assert_eq!(preview_calls, 2);
        assert_ne!(first_pt, first_en);

        let mut warning_calls = 0usize;
        let w1 = cache.slice_warnings_with(0, || {
            warning_calls += 1;
            let owners: Vec<String> = draft.slices.iter().map(|s| s.owns.clone()).collect();
            compute_slice_warnings(&owners)
        });
        let w2 = cache.slice_warnings_with(0, || {
            warning_calls += 1;
            let owners: Vec<String> = draft.slices.iter().map(|s| s.owns.clone()).collect();
            compute_slice_warnings(&owners)
        });
        assert_eq!(warning_calls, 1);
        assert_eq!(w1, w2);
        assert!(!w1.is_empty());

        // Bumping draft_revision invalidates both preview and warnings.
        draft.goal = "Updated goal".to_string();
        let updated_en = cache.preview_prompt_with(1, Lang::En, || {
            preview_calls += 1;
            preview_prompt(&draft, Lang::En)
        });
        let w3 = cache.slice_warnings_with(1, || {
            warning_calls += 1;
            let owners: Vec<String> = draft.slices.iter().map(|s| s.owns.clone()).collect();
            compute_slice_warnings(&owners)
        });
        assert_eq!(preview_calls, 3);
        assert_eq!(warning_calls, 2);
        assert_ne!(first_en, updated_en);
        assert_eq!(w1, w3);
        let mut runs_calls = 0usize;
        let r1 = cache.cached_runs(10, || {
            runs_calls += 1;
            Vec::new()
        });
        let r2 = cache.cached_runs(10, || {
            runs_calls += 1;
            Vec::new()
        });
        assert_eq!(runs_calls, 1);
        assert!(std::sync::Arc::ptr_eq(&r1, &r2));
        let r3 = cache.cached_runs(11, || {
            runs_calls += 1;
            Vec::new()
        });
        assert_eq!(runs_calls, 2);
        assert!(!std::sync::Arc::ptr_eq(&r1, &r3));
    }

    #[test]
    fn slices_keys_switch_to_iterative_steps_for_teamwork_iterative_coding() {
        assert_eq!(
            slices_label_key(SwarmTemplateId::Teamwork, TeamworkPath::IterativeCoding),
            "ui.swarm_slices_iterative_steps"
        );
        assert_eq!(
            slices_hint_key(SwarmTemplateId::Teamwork, TeamworkPath::IterativeCoding),
            "ui.swarm_slices_iterative_steps_hint"
        );
        for lang in [Lang::PtBr, Lang::En] {
            let l = L(lang);
            let label = l.t(slices_label_key(
                SwarmTemplateId::Teamwork,
                TeamworkPath::IterativeCoding,
            ));
            let hint = l.t(slices_hint_key(
                SwarmTemplateId::Teamwork,
                TeamworkPath::IterativeCoding,
            ));
            assert_ne!(label.as_ref(), "ui.swarm_slices_iterative_steps");
            assert_ne!(hint.as_ref(), "ui.swarm_slices_iterative_steps_hint");
        }
        for path in [
            TeamworkPath::DistributedCoding,
            TeamworkPath::DocumentReview,
            TeamworkPath::MathProof,
        ] {
            assert_eq!(
                slices_label_key(SwarmTemplateId::Teamwork, path),
                "ui.swarm_slices_milestones"
            );
            assert_eq!(
                slices_hint_key(SwarmTemplateId::Teamwork, path),
                "ui.swarm_slices_milestones_hint"
            );
        }
        // Non-Teamwork templates ignore TeamworkPath.
        assert_eq!(
            slices_label_key(
                SwarmTemplateId::SwarmParallelImpl,
                TeamworkPath::IterativeCoding
            ),
            "ui.swarm_slices_files"
        );
        assert_eq!(
            slices_hint_key(
                SwarmTemplateId::SwarmParallelImpl,
                TeamworkPath::IterativeCoding
            ),
            "ui.swarm_slices_files_hint"
        );
    }

    #[test]
    fn clearable_content_skips_confirmation_only_when_empty() {
        let empty = SwarmPromptDraft::for_template(SwarmTemplateId::Teamwork);
        assert!(!has_clearable_content(&empty));

        let mut with_whitespace_goal = empty.clone();
        with_whitespace_goal.goal = "   \n ".to_string();
        assert!(!has_clearable_content(&with_whitespace_goal));

        let mut with_goal = empty.clone();
        with_goal.goal = "Ship fix".to_string();
        assert!(has_clearable_content(&with_goal));

        let mut with_note = empty.clone();
        with_note.context_notes.push(SwarmContextNote {
            label: "Chat".to_string(),
            text: "User: hi".to_string(),
            source: None,
        });
        assert!(has_clearable_content(&with_note));

        let mut with_teamwork_path = empty.clone();
        with_teamwork_path.teamwork_path = TeamworkPath::IterativeCoding;
        assert!(has_clearable_content(&with_teamwork_path));

        let mut with_custom_subagent = empty;
        with_custom_subagent.subagent_target = "browser".to_string();
        assert!(has_clearable_content(&with_custom_subagent));
    }

    #[test]
    fn improve_overwrite_guard_only_triggers_for_different_non_empty_composer() {
        assert!(!needs_improve_overwrite_confirm("", "/swarm build"));
        assert!(!needs_improve_overwrite_confirm("   \n\t ", "/swarm build"));
        assert!(!needs_improve_overwrite_confirm(
            "/swarm build",
            "/swarm build"
        ));
        assert!(needs_improve_overwrite_confirm(
            "existing draft",
            "/swarm build"
        ));
    }

    #[test]
    fn delegated_draft_clears_stale_fields_and_preserves_template_and_target() {
        let stale = SwarmPromptDraft {
            template: SwarmTemplateId::Teamwork,
            target: SwarmTarget::CodexSubagents,
            goal: "Old goal".to_string(),
            slices: vec![filled("src/old.rs", "old")],
            constraints: vec!["No deps".to_string()],
            verification: "cargo test".to_string(),
            workspace_isolation: WorkspaceIsolation::PerWorkerCopy,
            verifier_model: "claude-opus".to_string(),
            teamwork_path: TeamworkPath::IterativeCoding,
            teamwork_done: "old done".to_string(),
            teamwork_keep: "old keep".to_string(),
            teamwork_check: "old check".to_string(),
            subagent_target: "browser".to_string(),
            context_notes: vec![SwarmContextNote {
                label: "Old note".to_string(),
                text: "old".to_string(),
                source: None,
            }],
            lean_mode: true,
        };
        let new_notes = vec![SwarmContextNote {
            label: "New chat".to_string(),
            text: "You: investigate crash".to_string(),
            source: None,
        }];
        let next = delegated_draft(&stale, "Investigate crash", new_notes.clone());
        assert_eq!(next.template, SwarmTemplateId::Teamwork);
        assert_eq!(next.target, SwarmTarget::CodexSubagents);
        assert_eq!(next.goal, "Investigate crash");
        assert_eq!(next.context_notes, new_notes);
        assert!(next.slices.is_empty());
        assert!(next.constraints.is_empty());
        assert!(next.verification.is_empty());
        assert!(next.verifier_model.is_empty());
        assert_eq!(next.workspace_isolation, WorkspaceIsolation::Shared);
        assert_eq!(next.teamwork_path, TeamworkPath::DistributedCoding);
        assert!(next.teamwork_done.is_empty());
        assert!(next.teamwork_keep.is_empty());
        assert!(next.teamwork_check.is_empty());
        assert_eq!(next.subagent_target, "research");
        assert!(!next.lean_mode);
    }

    #[test]
    fn save_to_quick_calls_edit_quick_before_switching_tab() {
        let swarm_src = include_str!("../swarm.rs");
        let start = swarm_src
            .find("pub(super) fn save_to_quick(")
            .expect("save_to_quick should exist");
        let end = swarm_src[start..]
            .find("pub(super) fn clear_fields(")
            .expect("clear_fields should follow save_to_quick");
        let fn_body = &swarm_src[start..start + end];
        let edit_pos = fn_body
            .find("this.edit_quick(")
            .expect("save_to_quick should call edit_quick");
        let tab_pos = fn_body
            .find("this.set_tab(Tab::Quick")
            .expect("save_to_quick should switch to Tab::Quick when edit_quick succeeds");
        assert!(
            edit_pos < tab_pos,
            "edit_quick must be called before set_tab(Tab::Quick, ...)"
        );
    }
}
