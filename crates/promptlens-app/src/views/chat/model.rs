//! Decisões da tela de Agentes em funções puras: o que mostrar, o que habilitar e com que rótulo.

use promptlens_core::agent_chat::{ChatError, Summary, TurnFailure, TurnState};
use promptlens_core::agent_hub::SendError;
use promptlens_core::remote::SourceState;
use promptlens_core::skills::catalog::{BRAINSTORM, GRILL_ME};
use promptlens_core::skills::interview::{
    AssessmentVerdict, Decision, DecisionOption, FindingKind, FindingStatus, Interview,
    InterviewCycle, InterviewStatus,
};
use promptlens_core::skills::sections::{
    SectionConflictReason, SectionRejection, SectionSaveOutcome, SkillSectionStoreStatus,
};
use promptlens_core::skills::session::{SkillError, SkillState};

/// Total de texto anexado a um envio, em caracteres.
pub const MAX_ATTACHED_CHARS: usize = 200_000;
/// Pausa a partir da qual a conversa volta a mostrar a data.
const HEADER_GAP_MS: i64 = 30 * 60_000;
/// Prazos oferecidos, em dias. 0 guarda até a pessoa apagar.
pub const RETENTION_DAYS: [u32; 4] = [0, 7, 30, 90];

/// O que ocupa a coluna quando a conversa tem um registro de decisões.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InterviewView {
    #[default]
    Interview,
    Decisions,
    Messages,
}

/// Passo da entrevista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterviewStep {
    Decisions,
    Working,
    Paused,
    Question,
    Proposal,
    Next,
}

/// Conversas sem skill ativa abrem nas mensagens; com entrevista, na entrevista.
pub fn default_view(state: &SkillState) -> InterviewView {
    if state.interview.is_some() && interview_active(state) {
        InterviewView::Interview
    } else {
        InterviewView::Messages
    }
}

/// A skill em uso é a da entrevista; uma orientação ou a saída a deixam de lado.
fn interview_active(state: &SkillState) -> bool {
    matches!(
        (&state.skill, &state.interview),
        (Some(skill), Some(interview)) if skill.id == interview.skill.id
    )
}

pub fn interview_step(
    view: InterviewView,
    state: &SkillState,
    busy: bool,
    shows_proposal: bool,
) -> InterviewStep {
    let Some(interview) = &state.interview else {
        return InterviewStep::Next;
    };
    if view == InterviewView::Decisions {
        InterviewStep::Decisions
    } else if busy {
        InterviewStep::Working
    } else if interview.status == InterviewStatus::Paused || !interview_active(state) {
        InterviewStep::Paused
    } else if interview.current().is_some() {
        InterviewStep::Question
    } else if shows_proposal {
        InterviewStep::Proposal
    } else {
        InterviewStep::Next
    }
}

/// A sugestão que não é uma das opções vira a primeira delas.
pub fn options_of(decision: &Decision) -> Vec<DecisionOption> {
    let mut options = decision.options.clone();
    if let Some(recommendation) = &decision.recommendation
        && !options.iter().any(|o| o.title == *recommendation)
    {
        options.insert(
            0,
            DecisionOption {
                title: recommendation.clone(),
                detail: String::new(),
            },
        );
    }
    options
}

/// Opção marcada ao abrir a pergunta; `None` é "Outra resposta".
pub fn initial_choice(decision: &Decision, options: &[DecisionOption]) -> Option<usize> {
    let wanted = decision
        .answer
        .as_ref()
        .or(decision.recommendation.as_ref())?;
    options.iter().position(|o| o.title == *wanted)
}

/// Muda quando a pergunta muda, para os campos recomeçarem.
pub fn choice_key(conversation: &str, decision: &Decision) -> String {
    format!(
        "{conversation}/{}/{}/{}",
        decision.id, decision.revision, decision.question
    )
}

/// Rótulo do botão que grava a resposta. O número só vale para o Brainstorm.
pub fn confirm_label(
    skill_id: &str,
    decision: &Decision,
    picked: Option<usize>,
    answer: &str,
) -> (&'static str, usize) {
    let unchanged = decision
        .answer
        .as_ref()
        .is_some_and(|a| a.as_str() == answer.trim());
    let n = picked.map_or(0, |i| i + 1);
    let key = if unchanged {
        "ui.chat_decision_keep"
    } else if skill_id == BRAINSTORM && picked.is_some() {
        "ui.chat_brainstorm_choose"
    } else if skill_id == GRILL_ME {
        "ui.chat_grill_register"
    } else if decision.recommendation.as_deref() == Some(answer) {
        "ui.chat_confirm_recommended"
    } else {
        "ui.chat_confirm_answer"
    };
    (key, n)
}

/// Rótulo traduzido para o impacto de uma pergunta (S12).
pub fn impact_key(impact: u8) -> &'static str {
    match impact {
        3 => "ui.chat_impact_high",
        2 => "ui.chat_impact_medium",
        _ => "ui.chat_impact_low",
    }
}

/// Rótulo traduzido para um veredito de avaliação de ideia (S11).
pub fn verdict_key(verdict: AssessmentVerdict) -> &'static str {
    match verdict {
        AssessmentVerdict::Avancar => "ui.chat_assess_verdict_avancar",
        AssessmentVerdict::Experimentar => "ui.chat_assess_verdict_experimentar",
        AssessmentVerdict::Adiar => "ui.chat_assess_verdict_adiar",
        AssessmentVerdict::Encerrar => "ui.chat_assess_verdict_encerrar",
    }
}

/// Rótulo traduzido para o tipo de achado de qualidade (S13).
pub fn finding_kind_key(kind: FindingKind) -> &'static str {
    match kind {
        FindingKind::Ausencia => "ui.chat_quality_kind_ausencia",
        FindingKind::Ambiguidade => "ui.chat_quality_kind_ambiguidade",
        FindingKind::Contradicao => "ui.chat_quality_kind_contradicao",
    }
}

/// Rótulo traduzido para o estado de um achado de qualidade (S13).
pub fn finding_status_key(status: FindingStatus) -> &'static str {
    match status {
        FindingStatus::Pendente => "ui.chat_quality_status_pendente",
        FindingStatus::Corrigido => "ui.chat_quality_status_corrigido",
        FindingStatus::Inaplicavel => "ui.chat_quality_status_inaplicavel",
    }
}

/// Verdadeiro quando a entrevista atingiu o limite do ciclo e aguarda Nova rodada (S12).
pub fn at_cycle_limit(interview: &Interview) -> bool {
    interview.cycle.is_some_and(InterviewCycle::reached_limit) && !interview.exhausted
}

/// Parte já decidida, de 0 a 100.
pub fn percent(decided: usize, total: usize) -> usize {
    (decided * 100).checked_div(total).unwrap_or(0)
}

/// Conversas do projeto atual e das demais, fixadas primeiro, na ordem recebida.
pub fn group_list<'a>(
    list: &'a [Summary],
    project: Option<&str>,
    archived: bool,
    hits: Option<&std::collections::HashSet<String>>,
) -> (Vec<&'a Summary>, Vec<&'a Summary>) {
    let (mut here, mut other): (Vec<_>, Vec<_>) = list
        .iter()
        .filter(|c| c.archived == archived)
        .filter(|c| hits.is_none_or(|h| h.contains(&c.id)))
        .partition(|c| c.project_key.as_deref() == project);
    here.sort_by_key(|c| !c.pinned);
    other.sort_by_key(|c| !c.pinned);
    (here, other)
}

/// Busca sem diferenciar maiúsculas, no título e no texto das mensagens.
pub fn matches_query<'a>(
    needle: &str,
    title: &str,
    mut texts: impl Iterator<Item = &'a str>,
) -> bool {
    let needle = needle.trim().to_lowercase();
    needle.is_empty()
        || title.to_lowercase().contains(&needle)
        || texts.any(|t| t.to_lowercase().contains(&needle))
}

/// Estado do último pedido na lista.
pub fn row_state_key(state: Option<TurnState>) -> &'static str {
    match state {
        None => "ui.chat_row_empty",
        Some(TurnState::Sending | TurnState::Streaming) => "ui.chat_row_running",
        Some(TurnState::Completed) => "ui.chat_row_done",
        Some(TurnState::Failed(_)) => "ui.chat_row_failed",
        Some(TurnState::Cancelled { .. }) => "ui.chat_row_cancelled",
        Some(TurnState::Uncertain) => "ui.chat_row_uncertain",
        Some(TurnState::Interrupted) => "ui.chat_row_interrupted",
    }
}

/// Texto do turno que não terminou bem; `None` quando não há o que avisar.
pub fn turn_state_key(state: TurnState) -> Option<&'static str> {
    Some(match state {
        TurnState::Sending => "ui.chat_sending",
        TurnState::Streaming => "ui.chat_streaming",
        TurnState::Completed => return None,
        TurnState::Failed(failure) => failure_key(failure),
        TurnState::Cancelled {
            by_disconnect: false,
        } => "ui.chat_cancelled",
        TurnState::Cancelled {
            by_disconnect: true,
        } => "ui.chat_cancelled_disconnect",
        TurnState::Uncertain => "ui.chat_uncertain",
        TurnState::Interrupted => "ui.chat_interrupted",
    })
}

fn failure_key(failure: TurnFailure) -> &'static str {
    match failure {
        TurnFailure::Reauth => "ui.chat_failed_reauth",
        TurnFailure::Forbidden => "ui.chat_failed_forbidden",
        TurnFailure::UsageLimit => "ui.chat_failed_usage",
        TurnFailure::Offline => "ui.chat_failed_offline",
        TurnFailure::Service => "ui.chat_failed_service",
        TurnFailure::Storage => "ui.chat_failed_storage",
        TurnFailure::Model => "ui.chat_failed_model",
        TurnFailure::Refused => "ui.chat_failed_refused",
        TurnFailure::OutputLimit => "ui.chat_failed_output",
        TurnFailure::TooLarge => "ui.chat_failed_too_large",
        TurnFailure::Unexpected => "ui.chat_failed_unexpected",
    }
}

pub fn send_error_key(error: SendError) -> &'static str {
    match error {
        SendError::Chat(chat) => chat_error_key(chat),
        SendError::Skill(skill) => match skill {
            SkillError::SkillUnavailable => "ui.chat_skill_unavailable",
            SkillError::SkillVersionChanged => "ui.chat_skill_version_changed",
            SkillError::ReviewPending => "ui.chat_review_pending",
            SkillError::EmptyText => "ui.chat_need_goal",
            SkillError::DecisionMissing => "ui.chat_decision_missing",
            SkillError::NoInterview => "ui.chat_no_interview",
        },
        SendError::SkillLocked => "ui.chat_skill_locked",
        SendError::AccountUnavailable => "ui.chat_account_unavailable",
        SendError::ModelMissing => "ui.chat_model_missing",
        SendError::SourceBlocked => "ui.chat_source_blocked",
        SendError::SourceUnconfirmed => "ui.chat_source_unconfirmed",
        SendError::SaveFailed => "ui.chat_failed_storage",
        SendError::OriginsChanged => "ui.origins_changed_review",
    }
}

pub fn chat_error_key(error: ChatError) -> &'static str {
    match error {
        ChatError::Missing => "ui.chat_missing",
        ChatError::Busy => "ui.chat_busy",
        ChatError::EmptyText => "ui.chat_empty_text",
        ChatError::TooLarge => "ui.chat_too_large",
        ChatError::NothingToResend => "ui.chat_nothing_to_resend",
        ChatError::AttachmentsNeedReattach => "ui.chat_reattach",
    }
}

/// Por que a fonte não pôde ser lida.
pub fn source_state_key(state: SourceState) -> &'static str {
    match state {
        SourceState::Ok => "ui.chat_source_empty",
        SourceState::Offline { .. } => "ui.chat_source_offline_none",
        SourceState::Revoked | SourceState::ReauthRequired => "ui.chat_source_reauth",
        SourceState::Removed => "ui.chat_source_removed",
        SourceState::NoAccess => "ui.chat_source_no_access",
        SourceState::Unsupported => "ui.chat_source_unsupported",
        SourceState::TooLarge => "ui.chat_source_too_large",
        SourceState::RateLimited { .. } => "ui.chat_source_rate",
        SourceState::Failed { .. } => "ui.chat_source_failed",
    }
}

/// A data aparece no começo e depois de uma pausa longa.
pub fn needs_time_header(previous_ms: Option<i64>, ms: i64) -> bool {
    ms > 0 && previous_ms.is_none_or(|p| ms - p >= HEADER_GAP_MS)
}

/// Os anexos ainda cabem em um envio.
pub fn fits_attachments<'a>(current: impl Iterator<Item = &'a str>, new: &str) -> bool {
    current.map(|t| t.chars().count()).sum::<usize>() + new.chars().count() <= MAX_ATTACHED_CHARS
}

/// Estimativa grosseira usada só para avisar o tamanho.
pub fn tokens_of(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

/// Rótulo localizado para uma recusa de validação da seção personalizada (S16).
pub fn section_rejection_key(rejection: SectionRejection) -> &'static str {
    match rejection {
        SectionRejection::UnauthorizedTarget => "ui.section_reject_unauthorized",
        SectionRejection::MissingProject => "ui.section_reject_missing_project",
        SectionRejection::EmptyReplacement => "ui.section_reject_empty",
        SectionRejection::HeadingNotAllowed => "ui.section_reject_heading",
        SectionRejection::PermissionsOrToolsNotAllowed => "ui.section_reject_permissions_tools",
    }
}

/// Rótulo localizado para conflito da seção personalizada (S16) e se requer `{anchor}`.
pub fn section_conflict_key(reason: &SectionConflictReason) -> (&'static str, bool) {
    match reason {
        SectionConflictReason::AnchorMissing => ("ui.section_conflict_missing", true),
        SectionConflictReason::AnchorDuplicated => ("ui.section_conflict_duplicated", true),
        SectionConflictReason::SectionModified => ("ui.section_conflict_modified", true),
        SectionConflictReason::InvalidDeclaration(_) => ("ui.section_conflict_invalid", false),
    }
}

/// Mensagem de erro de uma tentativa de salvar/restaurar seção personalizada, ou `None` em sucesso.
pub fn section_save_error(outcome: &SectionSaveOutcome) -> Option<(&'static str, bool)> {
    match outcome {
        SectionSaveOutcome::Saved(_) | SectionSaveOutcome::Removed => None,
        SectionSaveOutcome::Rejected(rejection) => Some((section_rejection_key(*rejection), false)),
        SectionSaveOutcome::BaseConflict(reason) => Some(section_conflict_key(reason)),
        SectionSaveOutcome::NewerVersion => Some(("ui.section_storage_newer", false)),
        SectionSaveOutcome::ReadFailed => Some(("ui.section_storage_read_failed", false)),
        SectionSaveOutcome::SaveFailed => Some(("ui.section_storage_save_failed", false)),
    }
}

/// Verdadeiro quando o armazenamento em disco bloqueia gravações (arquivo ilegível ou mais novo).
pub fn section_storage_blocked(is_private: bool, status: SkillSectionStoreStatus) -> bool {
    !is_private
        && matches!(
            status,
            SkillSectionStoreStatus::NewerVersion | SkillSectionStoreStatus::ReadFailed
        )
}

/// Aviso de leitura/versão do arquivo `skill-sections.json` para conversas não privadas.
pub fn section_store_banner_key(
    is_private: bool,
    status: SkillSectionStoreStatus,
) -> Option<&'static str> {
    if is_private {
        return None;
    }
    match status {
        SkillSectionStoreStatus::NewerVersion => Some("ui.section_storage_newer"),
        SkillSectionStoreStatus::ReadFailed => Some("ui.section_storage_read_failed"),
        SkillSectionStoreStatus::Ready | SkillSectionStoreStatus::SaveFailed => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::skills::catalog::SkillRef;
    use promptlens_core::skills::interview::Interview;

    fn summary(id: &str, project: Option<&str>, pinned: bool, archived: bool) -> Summary {
        Summary {
            id: id.into(),
            title: id.into(),
            project_key: project.map(str::to_string),
            private: false,
            pinned,
            archived,
            updated_ms: 0,
            last_state: None,
        }
    }

    fn decision(recommendation: Option<&str>, options: &[&str], answer: Option<&str>) -> Decision {
        Decision {
            id: "a".into(),
            question: "Q?".into(),
            recommendation: recommendation.map(str::to_string),
            options: options
                .iter()
                .map(|t| DecisionOption {
                    title: (*t).into(),
                    detail: String::new(),
                })
                .collect(),
            answer: answer.map(str::to_string),
            ..Decision::default()
        }
    }

    #[test]
    fn list_splits_by_project_puts_pinned_first_and_filters() {
        let list = [
            summary("1", Some("a"), false, false),
            summary("2", Some("b"), false, false),
            summary("3", Some("a"), true, false),
            summary("4", Some("a"), false, true),
        ];
        let ids = |v: Vec<&Summary>| v.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let (here, other) = group_list(&list, Some("a"), false, None);
        assert_eq!(ids(here), ["3", "1"]);
        assert_eq!(ids(other), ["2"]);
        assert_eq!(ids(group_list(&list, Some("a"), true, None).0), ["4"]);
        let hits = std::collections::HashSet::from(["2".to_string()]);
        let (here, other) = group_list(&list, Some("a"), false, Some(&hits));
        assert!(here.is_empty());
        assert_eq!(ids(other), ["2"]);
    }

    #[test]
    fn search_looks_at_title_and_messages() {
        assert!(matches_query("  ", "x", std::iter::empty()));
        assert!(matches_query("FILT", "Filtros", std::iter::empty()));
        assert!(matches_query("preço", "x", ["o PREÇO fica"].into_iter()));
        assert!(!matches_query("zz", "x", ["y"].into_iter()));
    }

    #[test]
    fn suggestion_outside_the_options_comes_first_and_is_marked() {
        let d = decision(Some("R"), &["A", "B"], None);
        let options = options_of(&d);
        assert_eq!(
            options.iter().map(|o| o.title.as_str()).collect::<Vec<_>>(),
            ["R", "A", "B"]
        );
        assert_eq!(initial_choice(&d, &options), Some(0));
        let d = decision(Some("B"), &["A", "B"], Some("outra"));
        assert_eq!(initial_choice(&d, &options_of(&d)), None);
        let d = decision(None, &["A"], None);
        assert_eq!(initial_choice(&d, &options_of(&d)), None);
    }

    #[test]
    fn confirm_button_says_what_it_does() {
        let d = decision(Some("A"), &["A", "B"], None);
        assert_eq!(
            confirm_label("questionario", &d, Some(0), "A").0,
            "ui.chat_confirm_recommended"
        );
        assert_eq!(
            confirm_label("questionario", &d, Some(1), "B").0,
            "ui.chat_confirm_answer"
        );
        assert_eq!(
            confirm_label(BRAINSTORM, &d, Some(1), "B"),
            ("ui.chat_brainstorm_choose", 2)
        );
        assert_eq!(
            confirm_label(GRILL_ME, &d, None, "x").0,
            "ui.chat_grill_register"
        );
        let answered = decision(None, &["A"], Some("A"));
        assert_eq!(
            confirm_label(BRAINSTORM, &answered, Some(0), "A").0,
            "ui.chat_decision_keep"
        );
    }

    #[test]
    fn interview_step_follows_the_record() {
        let skill = SkillRef {
            id: "questionario".into(),
            version: 1,
            digest: None,
        };
        let mut state = SkillState::default();
        state.skill = Some(skill.clone());
        state.interview = Some(Interview::new(skill, "pedido"));
        let step = |s: &SkillState, busy, proposal| {
            interview_step(InterviewView::Interview, s, busy, proposal)
        };
        assert_eq!(default_view(&state), InterviewView::Interview);
        assert_eq!(step(&state, true, false), InterviewStep::Working);
        assert_eq!(step(&state, false, false), InterviewStep::Next);
        assert_eq!(step(&state, false, true), InterviewStep::Proposal);
        if let Some(i) = &mut state.interview {
            i.decisions.push(decision(None, &[], None));
            i.current_id = Some("a".into());
        }
        assert_eq!(step(&state, false, false), InterviewStep::Question);
        assert_eq!(
            interview_step(InterviewView::Decisions, &state, true, false),
            InterviewStep::Decisions
        );
        state.skill = Some(SkillRef {
            id: "tom".into(),
            version: 1,
            digest: None,
        });
        assert_eq!(default_view(&state), InterviewView::Messages);
        assert_eq!(step(&state, false, false), InterviewStep::Paused);
        state.leave();
        assert_eq!(default_view(&state), InterviewView::Messages);
        assert_eq!(step(&state, false, false), InterviewStep::Paused);
    }

    #[test]
    fn dates_appear_at_the_start_and_after_a_long_pause() {
        assert!(needs_time_header(None, 10));
        assert!(!needs_time_header(Some(10), 20));
        assert!(needs_time_header(Some(10), 10 + HEADER_GAP_MS));
        assert!(!needs_time_header(None, 0));
    }

    #[test]
    fn only_unfinished_turns_carry_a_notice() {
        assert_eq!(turn_state_key(TurnState::Completed), None);
        assert_eq!(
            turn_state_key(TurnState::Failed(TurnFailure::Offline)),
            Some("ui.chat_failed_offline")
        );
        assert_eq!(row_state_key(None), "ui.chat_row_empty");
    }

    #[test]
    fn attachments_stop_at_the_total_limit() {
        let big = "a".repeat(MAX_ATTACHED_CHARS - 1);
        assert!(fits_attachments([big.as_str()].into_iter(), "b"));
        assert!(!fits_attachments([big.as_str()].into_iter(), "bc"));
        assert_eq!(percent(1, 0), 0);
        assert_eq!(percent(2, 4), 50);
    }

    #[test]
    fn s8_and_s12_model_helpers_cover_version_change_impact_and_cycle_limit() {
        assert_eq!(
            send_error_key(SendError::Skill(SkillError::SkillVersionChanged)),
            "ui.chat_skill_version_changed"
        );
        assert_eq!(
            send_error_key(SendError::OriginsChanged),
            "ui.origins_changed_review"
        );
        assert_eq!(impact_key(3), "ui.chat_impact_high");
        assert_eq!(impact_key(2), "ui.chat_impact_medium");
        assert_eq!(impact_key(1), "ui.chat_impact_low");

        let mut interview = Interview::new(
            SkillRef {
                id: "questionario".into(),
                version: 2,
                digest: None,
            },
            "pedido",
        );
        assert!(!at_cycle_limit(&interview));
        interview.cycle = Some(InterviewCycle { asked: 5, limit: 5 });
        assert!(at_cycle_limit(&interview));
        interview.exhausted = true;
        assert!(!at_cycle_limit(&interview));
    }

    #[test]
    fn s11_s13_model_label_keys_cover_all_variants() {
        assert_eq!(
            verdict_key(AssessmentVerdict::Avancar),
            "ui.chat_assess_verdict_avancar"
        );
        assert_eq!(
            verdict_key(AssessmentVerdict::Experimentar),
            "ui.chat_assess_verdict_experimentar"
        );
        assert_eq!(
            verdict_key(AssessmentVerdict::Adiar),
            "ui.chat_assess_verdict_adiar"
        );
        assert_eq!(
            verdict_key(AssessmentVerdict::Encerrar),
            "ui.chat_assess_verdict_encerrar"
        );
        assert_eq!(
            finding_kind_key(FindingKind::Ausencia),
            "ui.chat_quality_kind_ausencia"
        );
        assert_eq!(
            finding_kind_key(FindingKind::Ambiguidade),
            "ui.chat_quality_kind_ambiguidade"
        );
        assert_eq!(
            finding_kind_key(FindingKind::Contradicao),
            "ui.chat_quality_kind_contradicao"
        );
        assert_eq!(
            finding_status_key(FindingStatus::Pendente),
            "ui.chat_quality_status_pendente"
        );
        assert_eq!(
            finding_status_key(FindingStatus::Corrigido),
            "ui.chat_quality_status_corrigido"
        );
        assert_eq!(
            finding_status_key(FindingStatus::Inaplicavel),
            "ui.chat_quality_status_inaplicavel"
        );
    }

    #[test]
    fn s16_section_model_keys_and_i18n_cover_all_outcomes_in_pt_and_en() {
        use crate::i18n::{L, Lang};
        use crate::views::shared::origin_reason_label;
        use promptlens_core::skills::origins::reason;
        use promptlens_core::skills::sections::ALLOWED_ANCHOR;

        assert!(section_storage_blocked(
            false,
            SkillSectionStoreStatus::NewerVersion
        ));
        assert!(section_storage_blocked(
            false,
            SkillSectionStoreStatus::ReadFailed
        ));
        assert!(!section_storage_blocked(
            false,
            SkillSectionStoreStatus::Ready
        ));
        assert!(!section_storage_blocked(
            false,
            SkillSectionStoreStatus::SaveFailed
        ));
        assert!(!section_storage_blocked(
            true,
            SkillSectionStoreStatus::NewerVersion
        ));
        assert!(!section_storage_blocked(
            true,
            SkillSectionStoreStatus::ReadFailed
        ));

        assert_eq!(
            section_store_banner_key(false, SkillSectionStoreStatus::NewerVersion),
            Some("ui.section_storage_newer")
        );
        assert_eq!(
            section_store_banner_key(false, SkillSectionStoreStatus::ReadFailed),
            Some("ui.section_storage_read_failed")
        );
        assert_eq!(
            section_store_banner_key(true, SkillSectionStoreStatus::ReadFailed),
            None
        );
        assert_eq!(
            section_store_banner_key(false, SkillSectionStoreStatus::Ready),
            None
        );

        assert_eq!(section_save_error(&SectionSaveOutcome::Removed), None);
        assert_eq!(
            section_save_error(&SectionSaveOutcome::SaveFailed),
            Some(("ui.section_storage_save_failed", false))
        );
        assert_eq!(
            section_save_error(&SectionSaveOutcome::NewerVersion),
            Some(("ui.section_storage_newer", false))
        );
        assert_eq!(
            section_save_error(&SectionSaveOutcome::ReadFailed),
            Some(("ui.section_storage_read_failed", false))
        );
        assert_eq!(
            section_save_error(&SectionSaveOutcome::BaseConflict(
                SectionConflictReason::AnchorMissing
            )),
            Some(("ui.section_conflict_missing", true))
        );

        for lang in [Lang::PtBr, Lang::En] {
            let l = L(lang);
            for rejection in [
                SectionRejection::UnauthorizedTarget,
                SectionRejection::MissingProject,
                SectionRejection::EmptyReplacement,
                SectionRejection::HeadingNotAllowed,
                SectionRejection::PermissionsOrToolsNotAllowed,
            ] {
                let key = section_rejection_key(rejection);
                let text = l.t(key);
                assert_ne!(text, key, "chave sem tradução {key} em {lang:?}");
                assert!(!text.contains('{'));
            }
            for reason_kind in [
                SectionConflictReason::AnchorMissing,
                SectionConflictReason::AnchorDuplicated,
                SectionConflictReason::SectionModified,
                SectionConflictReason::InvalidDeclaration(SectionRejection::EmptyReplacement),
            ] {
                let (key, with_anchor) = section_conflict_key(&reason_kind);
                let text = if with_anchor {
                    l.f(key, &[("anchor", ALLOWED_ANCHOR)])
                } else {
                    l.t(key).to_string()
                };
                assert_ne!(text, key, "chave sem tradução {key} em {lang:?}");
                assert!(!text.contains('{') && !text.contains('}'));
            }
            for key in [
                "ui.section_customize_action",
                "ui.section_editor_title",
                "ui.section_editor_private_note",
                "ui.section_editor_base_title",
                "ui.section_editor_local_title",
                "ui.section_editor_result_title",
                "ui.section_editor_save",
                "ui.section_editor_restore",
                "ui.section_editor_saved",
                "ui.section_editor_saved_private",
                "ui.section_editor_restored",
                "ui.section_conflict_banner",
                "ui.section_conflict_redo",
                "ui.section_conflict_discard",
                "ui.section_conflict_redo_hint",
                "ui.section_storage_newer",
                "ui.section_storage_read_failed",
                "ui.section_storage_save_failed",
                "ui.section_origin_reason_conflict",
            ] {
                let text = l.t(key);
                assert_ne!(text, key, "chave sem tradução {key} em {lang:?}");
                assert!(!text.contains('{'));
            }
            for (key, arg_name, arg_val) in [
                ("ui.section_editor_subtitle", "anchor", ALLOWED_ANCHOR),
                ("ui.section_editor_project", "project", "alpha"),
                ("ui.section_editor_local_label", "anchor", ALLOWED_ANCHOR),
                (
                    "ui.section_conflict_redo_unavailable",
                    "anchor",
                    ALLOWED_ANCHOR,
                ),
            ] {
                let text = l.f(key, &[(arg_name, arg_val)]);
                assert!(text.contains(arg_val), "{key} em {lang:?}: {text}");
                assert!(!text.contains('{') && !text.contains('}'));
            }
            let conflict_origin = origin_reason_label(l, reason::SECAO_CONFLITO);
            let fallback = l.f(
                "ui.origins_reason_outro",
                &[("code", reason::SECAO_CONFLITO)],
            );
            assert_ne!(conflict_origin, fallback);
            assert!(!conflict_origin.is_empty());
        }
    }
}
