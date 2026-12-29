//! S31 — Retrospectiva e aprendizagem.
//!
//! Relaciona decisões revistas, retrabalho, custos disponíveis e falhas detectadas a eventos
//! documentados de uma execução encerrada. Separa circunstâncias locais/temporárias (ex.:
//! indisponibilidade passageira) de sugestões reutilizáveis, preparando a diferença do prompt ou
//! procedimento e um caso de regressão compatível com S32. Exige decisão explícita (`Accept` /
//! `Reject`) antes de incorporar qualquer mudança, nunca altera preferências automaticamente e
//! conserva memória, preferências e prompts originais intactos em caso de rejeição.

use crate::eval_lab::RubricCriterion;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Tipo de evento documentado na execução encerrada (S31.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    RevisedDecision,
    Rework,
    Failure,
    CostObservation,
    AmbiguousInstruction,
    TransientOutage,
}

/// Evento documentado de uma execução encerrada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentedEvent {
    pub id: String,
    pub timestamp: i64,
    pub kind: EventKind,
    pub summary: String,
    /// Referência verificável ao registro da execução (log, commit, parecer).
    pub source_ref: String,
    /// Marca explícita quando o evento decorre de circunstância local ou temporária.
    #[serde(default)]
    pub is_transient_local: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affected_prompt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affected_procedure: Option<String>,
    /// Esclarecimento ou ajuste candidato extraído do evento, quando aplicável.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_clarification: Option<String>,
    /// Custo disponível em USD (opcional; nunca inventado quando ausente).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

/// Estado atual de prompts, memória e preferências (usado para comparação antes/depois).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreferenceSnapshot {
    #[serde(default)]
    pub prompts: BTreeMap<String, String>,
    #[serde(default)]
    pub memory_rules: Vec<String>,
    #[serde(default)]
    pub preferences: BTreeMap<String, String>,
}

/// Entrada completa para a análise de retrospectiva (S31).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrospectiveInput {
    pub run_id: String,
    pub goal: String,
    #[serde(default)]
    pub events: Vec<DocumentedEvent>,
    pub current_state: PreferenceSnapshot,
}

/// Vínculo rastreável de uma decisão revista, retrabalho, custo ou falha a um evento documentado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventTrace {
    pub event_id: String,
    pub kind: EventKind,
    pub summary: String,
    pub source_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

/// Circunstância local ou temporária separada explicitamente para NÃO virar regra (S31.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalCircumstance {
    pub event_id: String,
    pub source_ref: String,
    pub summary: String,
    pub reason: String,
}

/// Alvo de uma sugestão reutilizável.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SuggestionTarget {
    Prompt,
    Procedure,
}

/// Diferença explícita proposta para prompt ou procedimento (S31.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextDiff {
    pub before: String,
    pub after: String,
    pub added_lines: Vec<String>,
    pub removed_lines: Vec<String>,
}

/// Caso de regressão preparado para avaliação cega em S32 (S31.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct S32RegressionCase {
    pub case_id: String,
    pub title: String,
    pub prompt_input: String,
    pub expected_behavior: String,
    pub forbidden_behavior: String,
    pub rubric_focus: Vec<RubricCriterion>,
    pub source_event_id: String,
}

/// Sugestão reutilizável proposta pela retrospectiva, pendente de decisão explícita.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReusableSuggestion {
    pub id: String,
    pub source_event_id: String,
    pub source_ref: String,
    pub target_kind: SuggestionTarget,
    pub target_id: String,
    pub title: String,
    pub rationale: String,
    pub diff: TextDiff,
    pub regression_case: S32RegressionCase,
}

/// Relatório rastreável de retrospectiva (nunca aplica mudanças automaticamente).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrospectiveReport {
    pub run_id: String,
    pub goal: String,
    pub revised_decisions: Vec<EventTrace>,
    pub rework_items: Vec<EventTrace>,
    pub detected_failures: Vec<EventTrace>,
    pub available_costs: Vec<EventTrace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_available_cost_usd: Option<f64>,
    pub local_circumstances: Vec<LocalCircumstance>,
    pub reusable_suggestions: Vec<ReusableSuggestion>,
    pub auto_applied: bool,
    pub requires_explicit_decision: bool,
}

/// Decisão explícita do usuário sobre uma sugestão da retrospectiva (S31.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DecisionChoice {
    Accept,
    Reject,
}

/// Registro de decisão para uma sugestão específica.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionDecision {
    pub suggestion_id: String,
    pub choice: DecisionChoice,
    pub decided_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Resultado da aplicação de decisões explícitas sobre o estado de preferências/memória/prompts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrospectiveApplyResult {
    pub before: PreferenceSnapshot,
    pub after: PreferenceSnapshot,
    pub applied_ids: Vec<String>,
    pub rejected_ids: Vec<String>,
    pub pending_ids: Vec<String>,
    pub unchanged: bool,
}

/// Analisa eventos documentados de uma execução encerrada sem alterar preferências (S31.1 / S31.2).
#[must_use]
pub fn analyze_retrospective(input: &RetrospectiveInput) -> RetrospectiveReport {
    let mut revised_decisions = Vec::new();
    let mut rework_items = Vec::new();
    let mut detected_failures = Vec::new();
    let mut available_costs = Vec::new();
    let mut total_cost = 0.0f64;
    let mut has_cost = false;
    let mut local_circumstances = Vec::new();
    let mut reusable_suggestions = Vec::new();

    for event in &input.events {
        let trace = EventTrace {
            event_id: event.id.clone(),
            kind: event.kind,
            summary: event.summary.clone(),
            source_ref: event.source_ref.clone(),
            cost_usd: event.cost_usd,
            duration_ms: event.duration_ms,
        };

        if let Some(cost) = event.cost_usd {
            has_cost = true;
            total_cost += cost;
            available_costs.push(trace.clone());
        }

        match event.kind {
            EventKind::RevisedDecision => revised_decisions.push(trace),
            EventKind::Rework => rework_items.push(trace),
            EventKind::Failure | EventKind::TransientOutage => detected_failures.push(trace),
            EventKind::CostObservation => {
                if event.cost_usd.is_none() {
                    available_costs.push(trace);
                }
            }
            EventKind::AmbiguousInstruction => rework_items.push(trace),
        }

        if event.kind == EventKind::TransientOutage || event.is_transient_local {
            local_circumstances.push(LocalCircumstance {
                event_id: event.id.clone(),
                source_ref: event.source_ref.clone(),
                summary: event.summary.clone(),
                reason: "Circunstância local ou indisponibilidade temporária; não deve virar regra permanente.".into(),
            });
            continue;
        }

        if let Some(suggestion) = build_reusable_suggestion(event, &input.current_state) {
            reusable_suggestions.push(suggestion);
        }
    }

    RetrospectiveReport {
        run_id: input.run_id.clone(),
        goal: input.goal.clone(),
        revised_decisions,
        rework_items,
        detected_failures,
        available_costs,
        total_available_cost_usd: has_cost.then_some(total_cost),
        local_circumstances,
        reusable_suggestions,
        auto_applied: false,
        requires_explicit_decision: true,
    }
}

/// Aplica apenas sugestões com decisão explícita `Accept`; `Reject` (ou ausência de decisão)
/// conserva memória, preferências e prompts originais idênticos (S31.3).
#[must_use]
pub fn apply_retrospective_decisions(
    current: &PreferenceSnapshot,
    report: &RetrospectiveReport,
    decisions: &[SuggestionDecision],
) -> RetrospectiveApplyResult {
    let before = current.clone();
    let mut after = current.clone();

    let decision_map: HashMap<&str, DecisionChoice> = decisions
        .iter()
        .map(|d| (d.suggestion_id.as_str(), d.choice))
        .collect();

    let mut applied_ids = Vec::new();
    let mut rejected_ids = Vec::new();
    let mut pending_ids = Vec::new();

    for suggestion in &report.reusable_suggestions {
        match decision_map.get(suggestion.id.as_str()).copied() {
            Some(DecisionChoice::Accept) => {
                match suggestion.target_kind {
                    SuggestionTarget::Prompt => {
                        after
                            .prompts
                            .insert(suggestion.target_id.clone(), suggestion.diff.after.clone());
                    }
                    SuggestionTarget::Procedure => {
                        if !after.memory_rules.contains(&suggestion.diff.after) {
                            after.memory_rules.push(suggestion.diff.after.clone());
                        }
                    }
                }
                applied_ids.push(suggestion.id.clone());
            }
            Some(DecisionChoice::Reject) => {
                rejected_ids.push(suggestion.id.clone());
            }
            None => {
                pending_ids.push(suggestion.id.clone());
            }
        }
    }

    let unchanged = before == after;
    RetrospectiveApplyResult {
        before,
        after,
        applied_ids,
        rejected_ids,
        pending_ids,
        unchanged,
    }
}

fn build_reusable_suggestion(
    event: &DocumentedEvent,
    state: &PreferenceSnapshot,
) -> Option<ReusableSuggestion> {
    let is_actionable = matches!(
        event.kind,
        EventKind::AmbiguousInstruction
            | EventKind::RevisedDecision
            | EventKind::Rework
            | EventKind::Failure
    );
    if !is_actionable {
        return None;
    }

    let (target_kind, target_id, before_text) = if let Some(prompt_id) = &event.affected_prompt_id {
        let existing = state.prompts.get(prompt_id).cloned().unwrap_or_default();
        (SuggestionTarget::Prompt, prompt_id.clone(), existing)
    } else if let Some(proc_id) = &event.affected_procedure {
        (SuggestionTarget::Procedure, proc_id.clone(), String::new())
    } else {
        return None;
    };

    let addition = event
        .proposed_clarification
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            format!(
                "Esclarecimento explícito: evitar ambiguidade registrada em {} ({}).",
                event.id, event.summary
            )
        });

    let after_text = if before_text.trim().is_empty() {
        addition.clone()
    } else {
        format!("{}\n{}", before_text.trim_end(), addition)
    };

    let diff = compute_line_diff(&before_text, &after_text);

    let rubric_focus = match event.kind {
        EventKind::AmbiguousInstruction => vec![
            RubricCriterion::Clarity,
            RubricCriterion::Intention,
            RubricCriterion::Restrictions,
        ],
        EventKind::RevisedDecision => vec![RubricCriterion::Order, RubricCriterion::Restrictions],
        EventKind::Rework => vec![RubricCriterion::Clarity, RubricCriterion::Context],
        EventKind::Failure => vec![
            RubricCriterion::RequestedProof,
            RubricCriterion::Restrictions,
        ],
        EventKind::CostObservation | EventKind::TransientOutage => Vec::new(),
    };

    let regression_case = S32RegressionCase {
        case_id: format!("reg-{}", event.id),
        title: format!("Regressão para {}: {}", target_id, event.summary),
        prompt_input: format!(
            "Reproduzir cenário de {} ({}) com o prompt/procedimento '{}'.",
            event.id, event.source_ref, target_id
        ),
        expected_behavior: addition.clone(),
        forbidden_behavior: format!(
            "Repetir falha/retrabalho de {}: {}",
            event.id, event.summary
        ),
        rubric_focus,
        source_event_id: event.id.clone(),
    };

    Some(ReusableSuggestion {
        id: format!("sug-{}", event.id),
        source_event_id: event.id.clone(),
        source_ref: event.source_ref.clone(),
        target_kind,
        target_id,
        title: format!("Esclarecer a partir de {}", event.id),
        rationale: format!(
            "Evento reutilizável ({}): {}",
            event.source_ref, event.summary
        ),
        diff,
        regression_case,
    })
}

fn compute_line_diff(before: &str, after: &str) -> TextDiff {
    let before_lines: Vec<&str> = before.lines().collect();
    let after_lines: Vec<&str> = after.lines().collect();

    let added_lines = after_lines
        .iter()
        .filter(|line| !before_lines.contains(line))
        .map(|s| (*s).to_string())
        .collect();
    let removed_lines = before_lines
        .iter()
        .filter(|line| !after_lines.contains(line))
        .map(|s| (*s).to_string())
        .collect();

    TextDiff {
        before: before.to_string(),
        after: after.to_string(),
        added_lines,
        removed_lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state() -> PreferenceSnapshot {
        let mut prompts = BTreeMap::new();
        prompts.insert(
            "ctx-revisar".into(),
            "Revise a mudança abaixo e liste problemas.".into(),
        );
        let mut preferences = BTreeMap::new();
        preferences.insert("lang".into(), "pt-BR".into());
        preferences.insert("read_only_default".into(), "true".into());
        PreferenceSnapshot {
            prompts,
            memory_rules: vec!["Preservar idioma do pedido".into()],
            preferences,
        }
    }

    #[test]
    fn cps31_ambiguous_instruction_vs_transient_outage_and_reject_keeps_state_identical() {
        let initial_state = sample_state();
        let input = RetrospectiveInput {
            run_id: "run-2026-12-28-01".into(),
            goal: "Revisar entrega da onda sem alterar arquivos".into(),
            events: vec![
                DocumentedEvent {
                    id: "evt-ambig-1".into(),
                    timestamp: 1_700_000_010,
                    kind: EventKind::AmbiguousInstruction,
                    summary:
                        "Instrução 'revise a mudança' não deixava claro se podia editar arquivos"
                            .into(),
                    source_ref: "log:run-01#L14".into(),
                    is_transient_local: false,
                    affected_prompt_id: Some("ctx-revisar".into()),
                    affected_procedure: None,
                    proposed_clarification: Some(
                        "Trabalhe somente em leitura: não altere arquivos nem publique.".into(),
                    ),
                    cost_usd: Some(0.04),
                    duration_ms: Some(1_800),
                },
                DocumentedEvent {
                    id: "evt-outage-2".into(),
                    timestamp: 1_700_000_040,
                    kind: EventKind::TransientOutage,
                    summary: "HTTP 503 temporário no provedor durante 12s".into(),
                    source_ref: "log:run-01#L29".into(),
                    is_transient_local: true,
                    affected_prompt_id: Some("ctx-revisar".into()),
                    affected_procedure: Some("fluxo-revisao".into()),
                    proposed_clarification: Some("Trocar provedor permanentemente".into()),
                    cost_usd: None,
                    duration_ms: Some(12_000),
                },
                DocumentedEvent {
                    id: "evt-rev-3".into(),
                    timestamp: 1_700_000_090,
                    kind: EventKind::RevisedDecision,
                    summary: "Decisão revista: separar leitura cega antes de ler parecer do autor"
                        .into(),
                    source_ref: "doc:review-note#L8".into(),
                    is_transient_local: false,
                    affected_prompt_id: None,
                    affected_procedure: None,
                    proposed_clarification: None,
                    cost_usd: Some(0.02),
                    duration_ms: Some(900),
                },
            ],
            current_state: initial_state.clone(),
        };

        let report = analyze_retrospective(&input);

        // Nunca aplica automaticamente e exige decisão explícita.
        assert!(!report.auto_applied);
        assert!(report.requires_explicit_decision);

        // Rastreabilidade de decisões revistas, retrabalho, falhas e custos disponíveis.
        assert_eq!(report.revised_decisions.len(), 1);
        assert_eq!(report.revised_decisions[0].event_id, "evt-rev-3");
        assert_eq!(report.rework_items.len(), 1);
        assert_eq!(report.rework_items[0].event_id, "evt-ambig-1");
        assert_eq!(report.detected_failures.len(), 1);
        assert_eq!(report.detected_failures[0].event_id, "evt-outage-2");
        assert_eq!(report.available_costs.len(), 2);
        assert!((report.total_available_cost_usd.unwrap() - 0.06).abs() < 1e-9);

        // Indisponibilidade temporária fica em circunstância local e NÃO vira sugestão/regra.
        assert_eq!(report.local_circumstances.len(), 1);
        assert_eq!(report.local_circumstances[0].event_id, "evt-outage-2");

        // Apenas a instrução ambígua gera sugestão reutilizável com diff e caso de regressão S32.
        assert_eq!(report.reusable_suggestions.len(), 1);
        let sug = &report.reusable_suggestions[0];
        assert_eq!(sug.id, "sug-evt-ambig-1");
        assert_eq!(sug.source_event_id, "evt-ambig-1");
        assert_eq!(sug.target_kind, SuggestionTarget::Prompt);
        assert_eq!(sug.target_id, "ctx-revisar");
        assert_eq!(
            sug.diff.added_lines,
            vec!["Trabalhe somente em leitura: não altere arquivos nem publique."]
        );
        assert_eq!(sug.regression_case.case_id, "reg-evt-ambig-1");
        assert!(
            sug.regression_case
                .rubric_focus
                .contains(&RubricCriterion::Clarity)
        );

        // Rejeitar conserva prompts, memória e preferências idênticos antes e depois.
        let rejected = apply_retrospective_decisions(
            &initial_state,
            &report,
            &[SuggestionDecision {
                suggestion_id: sug.id.clone(),
                choice: DecisionChoice::Reject,
                decided_by: "usuario".into(),
                reason: Some("Manter texto atual por enquanto".into()),
            }],
        );
        assert!(rejected.unchanged);
        assert_eq!(rejected.before, initial_state);
        assert_eq!(rejected.after, initial_state);
        assert_eq!(rejected.rejected_ids, vec!["sug-evt-ambig-1"]);
        assert!(rejected.applied_ids.is_empty());
        assert!(rejected.pending_ids.is_empty());
    }

    #[test]
    fn s31_explicit_accept_updates_only_target_and_preserves_before_snapshot_for_undo() {
        let initial_state = sample_state();
        let input = RetrospectiveInput {
            run_id: "run-2026-12-28-02".into(),
            goal: "Ajustar prompt após retrabalho".into(),
            events: vec![DocumentedEvent {
                id: "evt-rework-1".into(),
                timestamp: 1_700_000_200,
                kind: EventKind::AmbiguousInstruction,
                summary: "Faltou pedir citação de commit e base".into(),
                source_ref: "log:run-02#L5".into(),
                is_transient_local: false,
                affected_prompt_id: Some("ctx-revisar".into()),
                affected_procedure: None,
                proposed_clarification: Some("Cite commit e base lidos.".into()),
                cost_usd: None,
                duration_ms: None,
            }],
            current_state: initial_state.clone(),
        };

        let report = analyze_retrospective(&input);
        assert_eq!(report.total_available_cost_usd, None);

        // Sem decisão explícita, nada muda.
        let no_decision = apply_retrospective_decisions(&initial_state, &report, &[]);
        assert!(no_decision.unchanged);
        assert_eq!(no_decision.after, initial_state);
        assert_eq!(no_decision.pending_ids, vec!["sug-evt-rework-1"]);

        // Com Accept explícito, apenas o prompt alvo é atualizado; preferências e memória ficam intactas.
        let accepted = apply_retrospective_decisions(
            &initial_state,
            &report,
            &[SuggestionDecision {
                suggestion_id: "sug-evt-rework-1".into(),
                choice: DecisionChoice::Accept,
                decided_by: "usuario".into(),
                reason: None,
            }],
        );
        assert!(!accepted.unchanged);
        assert_eq!(accepted.before, initial_state);
        assert_eq!(accepted.after.preferences, initial_state.preferences);
        assert_eq!(accepted.after.memory_rules, initial_state.memory_rules);
        assert_eq!(
            accepted
                .after
                .prompts
                .get("ctx-revisar")
                .map(String::as_str),
            Some("Revise a mudança abaixo e liste problemas.\nCite commit e base lidos.")
        );
        assert_eq!(accepted.applied_ids, vec!["sug-evt-rework-1"]);
    }
}
