//! Perfis experimentais de colaboração, comparação estruturada e matriz de destinos (C5.2–C5.5).
//!
//! Tudo aqui é puro e determinístico: modela contratos e comparações locais sem executar agentes
//! externos e sem editar configurações do usuário. Perfis sem execução real observada no destino
//! permanecem como opt-in / `NOT_RUN` para promoção (CPC5).

use super::advisor::{Mode, TargetSupportStatus};
use super::templates::SwarmTarget;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Estado de evidência exigido por CPC5 (separa prova local, execução no destino e NOT_RUN).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExecutionEvidenceState {
    LocalSyntheticOnly,
    ObservedInTarget,
    NotRun { reason: String },
}

/// Erro de validação estrutural de um piloto C5.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PilotIssue {
    InvalidBaseMode {
        expected: String,
        got: String,
    },
    EmptyField {
        field: String,
    },
    DuplicateRole {
        role: String,
    },
    ContractNotFrozen,
    AuthorMatchesVerifier {
        role: String,
    },
    MissingVerifiers,
    R12ScopeViolated,
    ObjectionMissingMetadata {
        objection_id: String,
        field: String,
    },
    ObjectionVersionMismatch {
        objection_id: String,
        expected: String,
        got: String,
    },
}

// ============================================================================
// C5.2 — Piloto 1: Acordo de interface (InterfaceAgreementPilot)
// ============================================================================

/// Contrato congelado de entrada e saída entre produtor e consumidor (C5.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceContract {
    pub contract_id: String,
    pub version: String,
    pub producer_role: String,
    pub consumer_role: String,
    /// Exemplo JSON congelado da entrada esperada.
    pub input_schema_example: String,
    /// Exemplo JSON congelado da saída esperada.
    pub output_schema_example: String,
    /// Campos obrigatórios acordados na saída.
    pub required_fields: Vec<String>,
    /// Deve estar congelado (`true`) antes de dividir a implementação entre os pares.
    pub frozen: bool,
}

/// Piloto experimental de Acordo de Interface (C5.2): líder + 2 pares + verificador identificado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterfaceAgreementPilot {
    pub base_mode: ModeWire,
    pub leader_role: String,
    pub peer_roles: [String; 2],
    pub verifier_role: String,
    /// Lista compartilhada usada apenas quando o destino suportar.
    pub shared_task_list_available: bool,
    pub contract: InterfaceContract,
    pub experimental_opt_in: bool,
}

/// Representação serializável de `Mode` para os pilotos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeWire {
    SingleAgent,
    Subagent,
    Boost,
    SwarmParallelImpl,
    SwarmInvestigation,
    SwarmTestRepair,
    Teamwork,
}

impl From<Mode> for ModeWire {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::SingleAgent => Self::SingleAgent,
            Mode::Subagent => Self::Subagent,
            Mode::Boost => Self::Boost,
            Mode::SwarmParallelImpl => Self::SwarmParallelImpl,
            Mode::SwarmInvestigation => Self::SwarmInvestigation,
            Mode::SwarmTestRepair => Self::SwarmTestRepair,
            Mode::Teamwork => Self::Teamwork,
        }
    }
}

impl ModeWire {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SingleAgent => "single_agent",
            Self::Subagent => "subagent",
            Self::Boost => "boost",
            Self::SwarmParallelImpl => "swarm_parallel_impl",
            Self::SwarmInvestigation => "swarm_investigation",
            Self::SwarmTestRepair => "swarm_test_repair",
            Self::Teamwork => "teamwork",
        }
    }
}

impl InterfaceAgreementPilot {
    /// Exemplo de contrato de importação CSV descrito em `EVIDENCIAS.md#7`.
    pub fn csv_import_example(base_mode: Mode, shared_task_list_available: bool) -> Self {
        Self {
            base_mode: base_mode.into(),
            leader_role: "lider".into(),
            peer_roles: ["validador".into(), "autor-previa".into()],
            verifier_role: "verificador".into(),
            shared_task_list_available,
            contract: InterfaceContract {
                contract_id: "csv-import-v1".into(),
                version: "1.0.0".into(),
                producer_role: "validador".into(),
                consumer_role: "autor-previa".into(),
                input_schema_example: r#"{"file_version":"1.0.0","rows":[{"line":1,"name":"ok"}]}"#
                    .into(),
                output_schema_example:
                    r#"{"file_version":"1.0.0","status":"valid","invalid_lines":[]}"#.into(),
                required_fields: vec![
                    "file_version".into(),
                    "status".into(),
                    "invalid_lines".into(),
                ],
                frozen: true,
            },
            experimental_opt_in: true,
        }
    }

    /// Indica se o piloto pode usar lista compartilhada no destino atual.
    pub fn uses_shared_task_list(&self) -> bool {
        self.shared_task_list_available
    }
}

/// Valida os invariantes do piloto de Acordo de Interface (C5.2).
pub fn validate_interface_agreement_pilot(
    pilot: &InterfaceAgreementPilot,
) -> Result<(), Vec<PilotIssue>> {
    let mut issues = Vec::new();
    if !matches!(
        pilot.base_mode,
        ModeWire::SwarmParallelImpl | ModeWire::Teamwork
    ) {
        issues.push(PilotIssue::InvalidBaseMode {
            expected: "swarm_parallel_impl | teamwork".into(),
            got: pilot.base_mode.as_str().into(),
        });
    }
    if pilot.leader_role.trim().is_empty() {
        issues.push(PilotIssue::EmptyField {
            field: "leader_role".into(),
        });
    }
    if pilot.verifier_role.trim().is_empty() {
        issues.push(PilotIssue::EmptyField {
            field: "verifier_role".into(),
        });
    }
    for (idx, peer) in pilot.peer_roles.iter().enumerate() {
        if peer.trim().is_empty() {
            issues.push(PilotIssue::EmptyField {
                field: format!("peer_roles[{idx}]"),
            });
        }
    }
    let mut seen = BTreeSet::new();
    for role in [
        pilot.leader_role.trim(),
        pilot.peer_roles[0].trim(),
        pilot.peer_roles[1].trim(),
        pilot.verifier_role.trim(),
    ] {
        if !role.is_empty() && !seen.insert(role) {
            issues.push(PilotIssue::DuplicateRole {
                role: role.to_string(),
            });
        }
    }
    if !pilot.contract.frozen {
        issues.push(PilotIssue::ContractNotFrozen);
    }
    if pilot.contract.version.trim().is_empty() {
        issues.push(PilotIssue::EmptyField {
            field: "contract.version".into(),
        });
    }
    if pilot.contract.input_schema_example.trim().is_empty() {
        issues.push(PilotIssue::EmptyField {
            field: "contract.input_schema_example".into(),
        });
    }
    if pilot.contract.output_schema_example.trim().is_empty() {
        issues.push(PilotIssue::EmptyField {
            field: "contract.output_schema_example".into(),
        });
    }
    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

/// Resultado da verificação de compatibilidade entre contrato congelado e proposta candidata (C5.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractCompatibilityReport {
    pub compatible: bool,
    pub blocked_before_consolidation: bool,
    pub breaking_changes: Vec<String>,
}

/// Simula e detecta alteração incompatível de contrato antes da consolidação (C5.2).
pub fn simulate_contract_incompatibility(
    frozen: &InterfaceContract,
    candidate: &InterfaceContract,
) -> ContractCompatibilityReport {
    let mut breaking_changes = Vec::new();

    if !frozen.frozen {
        breaking_changes.push("O contrato de referência não está congelado.".into());
    }

    // 1. Campos obrigatórios removidos ou renomeados.
    let candidate_fields: BTreeSet<&str> = candidate
        .required_fields
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    for req in &frozen.required_fields {
        let field = req.trim();
        if !field.is_empty() && !candidate_fields.contains(field) {
            breaking_changes.push(format!("Campo obrigatório removido/renomeado: `{field}`."));
        }
    }

    // 2. Compatibilidade estrutural dos exemplos JSON de saída.
    match (
        serde_json::from_str::<Value>(&frozen.output_schema_example),
        serde_json::from_str::<Value>(&candidate.output_schema_example),
    ) {
        (Ok(Value::Object(base_map)), Ok(Value::Object(cand_map))) => {
            for (key, base_val) in &base_map {
                match cand_map.get(key) {
                    None => {
                        breaking_changes
                            .push(format!("Chave `{key}` ausente no exemplo JSON de saída."));
                    }
                    Some(cand_val) if json_type_name(base_val) != json_type_name(cand_val) => {
                        breaking_changes.push(format!(
                            "Tipo incompatível na chave `{key}`: esperado {}, recebido {}.",
                            json_type_name(base_val),
                            json_type_name(cand_val)
                        ));
                    }
                    _ => {}
                }
            }
        }
        (Err(e), _) => breaking_changes.push(format!("JSON congelado inválido: {e}")),
        (_, Err(e)) => breaking_changes.push(format!("JSON candidato inválido: {e}")),
        _ => {}
    }

    // 3. Mudança de versão sem compatibilidade declarada.
    if frozen.version.trim() != candidate.version.trim() && !breaking_changes.is_empty() {
        breaking_changes.push(format!(
            "Divergência de versão do contrato: {} -> {}.",
            frozen.version, candidate.version
        ));
    }

    let compatible = breaking_changes.is_empty();
    ContractCompatibilityReport {
        compatible,
        blocked_before_consolidation: !compatible,
        breaking_changes,
    }
}

fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

// ============================================================================
// C5.3 — Piloto 2: Reconciliação sobre versão fixa (VersionReconciliationPilot)
// ============================================================================

/// Parecer do verificador sobre uma objeção. Ausência de retorno é sempre `NotRun`, nunca aprovação.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReviewerVerdict {
    Confirmed,
    Refuted,
    Inconclusive,
    NotRun { reason: String },
}

/// Objeção versionada ligada a critério, evidência e versão fixa (C5.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionedObjection {
    pub id: String,
    pub conclusion_id: String,
    pub author_role: String,
    pub verifier_role: String,
    pub criterion: String,
    pub evidence: String,
    pub pinned_version: String,
    pub verdict: ReviewerVerdict,
}

/// Estado individual de uma conclusão para permitir reabertura seletiva (C5.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConclusionStatus {
    ClosedConfirmed,
    Reopened,
    Disputed,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConclusionState {
    pub id: String,
    pub pinned_version: String,
    pub status: ConclusionStatus,
    pub reopened: bool,
}

/// Piloto experimental de Reconciliação sobre Versão Fixa (C5.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionReconciliationPilot {
    pub base_mode: ModeWire,
    pub author_role: String,
    pub verifier_roles: Vec<String>,
    pub pinned_version: String,
    pub conclusions: Vec<ConclusionState>,
    pub objections: Vec<VersionedObjection>,
    /// Deve permanecer `true`: não estende o estilo genérico `Revisão` (resultado R12).
    pub preserves_r12_scope: bool,
    pub experimental_opt_in: bool,
}

/// Resumo determinístico da reconciliação de objeções sobre versão fixa (C5.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconciliationSummary {
    pub pinned_version: String,
    pub confirmed: usize,
    pub refuted: usize,
    pub inconclusive: usize,
    pub not_run: usize,
    pub reopened_conclusions: Vec<String>,
    pub untouched_conclusions: Vec<String>,
    /// Nunca `true` quando há revisor sem retorno (`NotRun`) ou conclusão disputada/reaberta.
    pub approved: bool,
}

/// Valida os invariantes do piloto de Reconciliação sobre Versão Fixa (C5.3).
pub fn validate_reconciliation_pilot(
    pilot: &VersionReconciliationPilot,
) -> Result<(), Vec<PilotIssue>> {
    let mut issues = Vec::new();
    if pilot.author_role.trim().is_empty() {
        issues.push(PilotIssue::EmptyField {
            field: "author_role".into(),
        });
    }
    if pilot.verifier_roles.is_empty() {
        issues.push(PilotIssue::MissingVerifiers);
    }
    for verifier in &pilot.verifier_roles {
        if verifier.trim() == pilot.author_role.trim() && !verifier.trim().is_empty() {
            issues.push(PilotIssue::AuthorMatchesVerifier {
                role: verifier.trim().to_string(),
            });
        }
    }
    if pilot.pinned_version.trim().is_empty() {
        issues.push(PilotIssue::EmptyField {
            field: "pinned_version".into(),
        });
    }
    if !pilot.preserves_r12_scope {
        issues.push(PilotIssue::R12ScopeViolated);
    }
    for obj in &pilot.objections {
        if obj.criterion.trim().is_empty() {
            issues.push(PilotIssue::ObjectionMissingMetadata {
                objection_id: obj.id.clone(),
                field: "criterion".into(),
            });
        }
        if obj.evidence.trim().is_empty() {
            issues.push(PilotIssue::ObjectionMissingMetadata {
                objection_id: obj.id.clone(),
                field: "evidence".into(),
            });
        }
        if obj.pinned_version.trim().is_empty() {
            issues.push(PilotIssue::ObjectionMissingMetadata {
                objection_id: obj.id.clone(),
                field: "pinned_version".into(),
            });
        } else if obj.pinned_version.trim() != pilot.pinned_version.trim() {
            issues.push(PilotIssue::ObjectionVersionMismatch {
                objection_id: obj.id.clone(),
                expected: pilot.pinned_version.clone(),
                got: obj.pinned_version.clone(),
            });
        }
    }
    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

/// Reabre apenas as conclusões afetadas por mudança de versão e registra revisores ausentes
/// como `NotRun` (nunca como aprovação) (C5.3).
pub fn reconcile_version_objections(
    pilot: &mut VersionReconciliationPilot,
    changed_conclusion_ids: &[&str],
    new_version: &str,
) -> ReconciliationSummary {
    let changed: BTreeSet<&str> = changed_conclusion_ids.iter().copied().collect();
    let mut reopened_conclusions = Vec::new();
    let mut untouched_conclusions = Vec::new();

    for conclusion in &mut pilot.conclusions {
        if changed.contains(conclusion.id.as_str()) {
            conclusion.reopened = true;
            conclusion.status = ConclusionStatus::Reopened;
            conclusion.pinned_version = new_version.to_string();
            reopened_conclusions.push(conclusion.id.clone());
        } else {
            untouched_conclusions.push(conclusion.id.clone());
        }
    }

    let mut confirmed = 0usize;
    let mut refuted = 0usize;
    let mut inconclusive = 0usize;
    let mut not_run = 0usize;

    // Marca conclusões afetadas por objeções em aberto / NotRun.
    let mut status_by_conclusion: BTreeMap<String, ConclusionStatus> = BTreeMap::new();
    for obj in &pilot.objections {
        match &obj.verdict {
            ReviewerVerdict::Confirmed => confirmed += 1,
            ReviewerVerdict::Refuted => refuted += 1,
            ReviewerVerdict::Inconclusive => {
                inconclusive += 1;
                status_by_conclusion.insert(obj.conclusion_id.clone(), ConclusionStatus::Disputed);
            }
            ReviewerVerdict::NotRun { .. } => {
                not_run += 1;
                status_by_conclusion
                    .entry(obj.conclusion_id.clone())
                    .or_insert(ConclusionStatus::NotRun);
            }
        }
    }

    for conclusion in &mut pilot.conclusions {
        if !conclusion.reopened
            && let Some(status) = status_by_conclusion.get(&conclusion.id)
        {
            conclusion.status = *status;
        }
    }

    pilot.pinned_version = new_version.to_string();

    let approved = not_run == 0
        && inconclusive == 0
        && reopened_conclusions.is_empty()
        && pilot
            .conclusions
            .iter()
            .all(|c| c.status == ConclusionStatus::ClosedConfirmed);

    ReconciliationSummary {
        pinned_version: new_version.to_string(),
        confirmed,
        refuted,
        inconclusive,
        not_run,
        reopened_conclusions,
        untouched_conclusions,
        approved,
    }
}

// ============================================================================
// C5.4 — Comparação estruturada entre perfis e decisão CPC5
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonProfile {
    SingleAgent,
    SimpleDelegation,
    InterfaceAgreementPilot,
    VersionReconciliationPilot,
}

impl ComparisonProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SingleAgent => "single_agent",
            Self::SimpleDelegation => "simple_delegation",
            Self::InterfaceAgreementPilot => "interface_agreement_pilot",
            Self::VersionReconciliationPilot => "version_reconciliation_pilot",
        }
    }
}

/// Linha de comparação estruturada sobre o mesmo pedido e versão (C5.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileComparisonRow {
    pub profile: ComparisonProfile,
    pub request_id: String,
    pub pinned_version: String,
    pub coverage_pct: u8,
    pub critical_failures: usize,
    pub conflicts: usize,
    pub calls: usize,
    pub repeated_context_tokens_est: usize,
    pub attempts: usize,
    /// `None` quando não executado no destino real.
    pub duration_ms: Option<u64>,
    /// `None` quando indisponível ou não executado no destino real.
    pub cost_usd_observed: Option<f64>,
    pub target_execution_status: ExecutionEvidenceState,
}

/// Decisão CPC5 para promoção de um perfil piloto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum PromotionDecision {
    Promote { reason: String },
    KeepAsOptInPilotNotRun { reason: String },
    RejectKeepSimple { reason: String },
}

/// Aplica estritamente a regra de CPC5:
/// - Sem execução real observada no destino → manter como piloto opt-in / `NOT_RUN`.
/// - Falha crítica maior ou empate frente à opção mais simples → rejeitar / manter simples.
/// - Promover apenas com ganho observável de qualidade ou redução de esforço dentro do orçamento.
pub fn evaluate_promotion_decision(
    baseline: &ProfileComparisonRow,
    candidate: &ProfileComparisonRow,
) -> PromotionDecision {
    if candidate.target_execution_status != ExecutionEvidenceState::ObservedInTarget {
        return PromotionDecision::KeepAsOptInPilotNotRun {
            reason: "Sem execução real observada no destino: manter como perfil piloto opt-in (NOT_RUN para promoção).".into(),
        };
    }
    if candidate.critical_failures > baseline.critical_failures {
        return PromotionDecision::RejectKeepSimple {
            reason: "Mais falhas críticas que a alternativa simples; manter opção simples.".into(),
        };
    }
    let quality_gain = candidate.coverage_pct > baseline.coverage_pct
        || candidate.critical_failures < baseline.critical_failures
        || candidate.conflicts < baseline.conflicts;
    let effort_reduction = candidate.calls < baseline.calls
        || candidate.attempts < baseline.attempts
        || match (candidate.cost_usd_observed, baseline.cost_usd_observed) {
            (Some(c), Some(b)) => c < b,
            _ => false,
        };
    if quality_gain || effort_reduction {
        PromotionDecision::Promote {
            reason: "Ganho observável de qualidade ou redução de esforço comprovado no destino."
                .into(),
        }
    } else {
        PromotionDecision::RejectKeepSimple {
            reason:
                "Empate ou ausência de ganho frente à opção mais simples: manter opção simples."
                    .into(),
        }
    }
}

// ============================================================================
// C5.5 — Matriz de destinos baseada nas fontes versionadas do repositório
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetMatrixEntry {
    pub target: SwarmTarget,
    pub support_status: TargetSupportStatusWire,
    pub direct_peer_dialogue: bool,
    pub shared_task_list: bool,
    pub cross_model_verifier: bool,
    pub source_reference: String,
    pub external_pilot_status: ExecutionEvidenceState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetSupportStatusWire {
    Supported,
    Experimental,
    Unavailable,
    Unknown,
}

impl From<TargetSupportStatus> for TargetSupportStatusWire {
    fn from(status: TargetSupportStatus) -> Self {
        match status {
            TargetSupportStatus::Supported => Self::Supported,
            TargetSupportStatus::Experimental => Self::Experimental,
            TargetSupportStatus::Unavailable => Self::Unavailable,
            TargetSupportStatus::Unknown => Self::Unknown,
        }
    }
}

/// Matriz de destinos comparada com fontes versionadas no repositório (C5.5).
/// Não edita configurações externas; todos os pilotos externos permanecem `NOT_RUN`.
pub fn versioned_target_matrix() -> Vec<TargetMatrixEntry> {
    let not_run = |reason: &str| ExecutionEvidenceState::NotRun {
        reason: reason.to_string(),
    };
    vec![
        TargetMatrixEntry {
            target: SwarmTarget::Antigravity,
            support_status: TargetSupportStatus::Supported.into(),
            direct_peer_dialogue: false,
            shared_task_list: false,
            cross_model_verifier: true,
            source_reference: "crates/promptlens-core/src/swarm/templates.rs + docs/roadmap/composicao/EVIDENCIAS.md#7".into(),
            external_pilot_status: not_run(
                "Sem execução real observada no destino durante o trabalho local C5.",
            ),
        },
        TargetMatrixEntry {
            target: SwarmTarget::CodexSubagents,
            support_status: TargetSupportStatus::Supported.into(),
            direct_peer_dialogue: false,
            shared_task_list: false,
            cross_model_verifier: false,
            source_reference: "crates/promptlens-core/src/swarm/templates.rs + docs/roadmap/composicao/C5-COLABORACAO.md".into(),
            external_pilot_status: not_run(
                "Sem acesso/orçamento autorizado para piloto externo no Codex neste ciclo.",
            ),
        },
        TargetMatrixEntry {
            target: SwarmTarget::ClaudeSubagents,
            support_status: TargetSupportStatus::Supported.into(),
            direct_peer_dialogue: false,
            shared_task_list: false,
            cross_model_verifier: false,
            source_reference: "crates/promptlens-core/src/swarm/templates.rs + docs/roadmap/composicao/EVIDENCIAS.md#7".into(),
            external_pilot_status: not_run(
                "Sem execução real observada em Claude Subagents neste ciclo.",
            ),
        },
        TargetMatrixEntry {
            target: SwarmTarget::ClaudeAgentTeams,
            support_status: TargetSupportStatus::Experimental.into(),
            direct_peer_dialogue: true,
            shared_task_list: true,
            cross_model_verifier: false,
            source_reference: "crates/promptlens-core/src/swarm/contracts.rs + docs/roadmap/composicao/EVIDENCIAS.md#7".into(),
            external_pilot_status: not_run(
                "Agent Teams é experimental; piloto externo pendente de acesso e orçamento autorizado.",
            ),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::super::advisor::{
        Answers, BudgetTier, DeliveryDependency, ExtendedAdvisorInput, GoalKind, Horizon, Nature,
        Reason, Split, recommend_mode_extended,
    };
    use super::*;

    fn broad_independent_build() -> Answers {
        Answers {
            split: Split::Independent,
            nature: Nature::Broad,
            horizon: Horizon::Hours,
            goal_kind: GoalKind::Build,
        }
    }

    // --- C5.1 ---

    #[test]
    fn c5_1_manual_override_is_never_overwritten() {
        let mut input = ExtendedAdvisorInput::from_answers(Answers {
            split: Split::Coupled,
            nature: Nature::Routine,
            horizon: Horizon::Minutes,
            goal_kind: GoalKind::Build,
        });
        input.manual_mode_override = Some(Mode::Teamwork);
        input.target_support = TargetSupportStatus::Unavailable;
        input.prefer_low_cost = true;

        let advice = recommend_mode_extended(input);
        assert_eq!(advice.mode, Mode::Teamwork);
        assert!(advice.manual_override_preserved);
        assert!(!advice.fell_back_to_single_agent);
        assert!(advice.notes.len() >= 2);
    }

    #[test]
    fn c5_1_low_budget_and_unavailable_target_favor_single_agent() {
        let mut low_budget = ExtendedAdvisorInput::from_answers(broad_independent_build());
        low_budget.budget_tier = BudgetTier::Low;
        let advice = recommend_mode_extended(low_budget);
        assert_eq!(advice.mode, Mode::SingleAgent);
        assert_eq!(advice.reason, Reason::NoClearGain);
        assert!(advice.fell_back_to_single_agent);

        let mut unavailable = ExtendedAdvisorInput::from_answers(broad_independent_build());
        unavailable.target_support = TargetSupportStatus::Unavailable;
        let advice2 = recommend_mode_extended(unavailable);
        assert_eq!(advice2.mode, Mode::SingleAgent);
        assert!(advice2.fell_back_to_single_agent);
    }

    #[test]
    fn c5_1_shared_interface_suggests_pilot_and_peer_relay_when_needed() {
        let mut input = ExtendedAdvisorInput::from_answers(broad_independent_build());
        input.delivery_dependencies = DeliveryDependency::SharedInterface;
        input.needs_direct_peer_dialogue = true;
        input.target_support = TargetSupportStatus::Experimental;

        let advice = recommend_mode_extended(input);
        assert_eq!(advice.mode, Mode::SwarmParallelImpl);
        assert_eq!(
            advice.experimental_profile,
            super::super::advisor::ExperimentalProfile::InterfaceAgreementPilot
        );
        assert!(advice.requires_coordinator_relay);
    }

    #[test]
    fn c5_1_mutually_coupled_broad_task_avoids_parallel_swarm() {
        let mut input = ExtendedAdvisorInput::from_answers(broad_independent_build());
        input.delivery_dependencies = DeliveryDependency::MutuallyCoupled;
        let advice = recommend_mode_extended(input);
        assert_eq!(advice.mode, Mode::SingleAgent);
        assert!(advice.fell_back_to_single_agent);
    }

    // --- C5.2 ---

    #[test]
    fn c5_2_interface_agreement_pilot_validates_and_detects_breaking_contract_change() {
        let pilot = InterfaceAgreementPilot::csv_import_example(Mode::SwarmParallelImpl, false);
        assert!(validate_interface_agreement_pilot(&pilot).is_ok());
        assert!(!pilot.uses_shared_task_list());

        let mut compatible = pilot.contract.clone();
        compatible.version = "1.0.0".into();
        let ok_report = simulate_contract_incompatibility(&pilot.contract, &compatible);
        assert!(ok_report.compatible);
        assert!(!ok_report.blocked_before_consolidation);

        // Simula alteração incompatível: renomeia `invalid_lines` e muda tipo de `status`.
        let mut breaking = pilot.contract.clone();
        breaking.version = "2.0.0".into();
        breaking.required_fields = vec!["file_version".into(), "status".into(), "errors".into()];
        breaking.output_schema_example =
            r#"{"file_version":"2.0.0","status":200,"errors":[]}"#.into();
        let broken_report = simulate_contract_incompatibility(&pilot.contract, &breaking);
        assert!(!broken_report.compatible);
        assert!(broken_report.blocked_before_consolidation);
        assert!(
            broken_report
                .breaking_changes
                .iter()
                .any(|c| c.contains("invalid_lines"))
        );
        assert!(
            broken_report
                .breaking_changes
                .iter()
                .any(|c| c.contains("status"))
        );
    }

    // --- C5.3 ---

    #[test]
    fn c5_3_reconciliation_pilot_reopens_only_affected_and_never_approves_not_run() {
        let mut pilot = VersionReconciliationPilot {
            base_mode: Mode::SwarmInvestigation.into(),
            author_role: "autor".into(),
            verifier_roles: vec!["verificador-a".into(), "verificador-b".into()],
            pinned_version: "v1".into(),
            conclusions: vec![
                ConclusionState {
                    id: "c1".into(),
                    pinned_version: "v1".into(),
                    status: ConclusionStatus::ClosedConfirmed,
                    reopened: false,
                },
                ConclusionState {
                    id: "c2".into(),
                    pinned_version: "v1".into(),
                    status: ConclusionStatus::ClosedConfirmed,
                    reopened: false,
                },
            ],
            objections: vec![
                VersionedObjection {
                    id: "o1".into(),
                    conclusion_id: "c1".into(),
                    author_role: "autor".into(),
                    verifier_role: "verificador-a".into(),
                    criterion: "preservação de restrições".into(),
                    evidence: "diff linha 42".into(),
                    pinned_version: "v1".into(),
                    verdict: ReviewerVerdict::Confirmed,
                },
                VersionedObjection {
                    id: "o2".into(),
                    conclusion_id: "c2".into(),
                    author_role: "autor".into(),
                    verifier_role: "verificador-b".into(),
                    criterion: "ausência de regressão".into(),
                    evidence: "sem resposta do revisor".into(),
                    pinned_version: "v1".into(),
                    verdict: ReviewerVerdict::NotRun {
                        reason: "revisor não respondeu".into(),
                    },
                },
            ],
            preserves_r12_scope: true,
            experimental_opt_in: true,
        };

        assert!(validate_reconciliation_pilot(&pilot).is_ok());

        let summary = reconcile_version_objections(&mut pilot, &["c1"], "v2");
        assert_eq!(summary.reopened_conclusions, vec!["c1"]);
        assert_eq!(summary.untouched_conclusions, vec!["c2"]);
        assert_eq!(summary.confirmed, 1);
        assert_eq!(summary.not_run, 1);
        // Nunca aprova com conclusão reaberta ou revisor em NOT_RUN.
        assert!(!summary.approved);
        assert_eq!(pilot.conclusions[1].status, ConclusionStatus::NotRun);
    }

    #[test]
    fn c5_3_rejects_same_author_and_verifier_and_r12_violation() {
        let pilot = VersionReconciliationPilot {
            base_mode: Mode::SwarmInvestigation.into(),
            author_role: "agente-1".into(),
            verifier_roles: vec!["agente-1".into()],
            pinned_version: "v1".into(),
            conclusions: Vec::new(),
            objections: Vec::new(),
            preserves_r12_scope: false,
            experimental_opt_in: true,
        };
        let issues = validate_reconciliation_pilot(&pilot).unwrap_err();
        assert!(
            issues
                .iter()
                .any(|i| matches!(i, PilotIssue::AuthorMatchesVerifier { .. }))
        );
        assert!(
            issues
                .iter()
                .any(|i| matches!(i, PilotIssue::R12ScopeViolated))
        );
    }

    // --- C5.4 & CPC5 ---

    #[test]
    fn c5_4_comparison_and_cpc5_keep_simple_on_tie_or_not_run() {
        let baseline = ProfileComparisonRow {
            profile: ComparisonProfile::SingleAgent,
            request_id: "csv-import".into(),
            pinned_version: "v1".into(),
            coverage_pct: 90,
            critical_failures: 0,
            conflicts: 0,
            calls: 1,
            repeated_context_tokens_est: 0,
            attempts: 1,
            duration_ms: None,
            cost_usd_observed: None,
            target_execution_status: ExecutionEvidenceState::LocalSyntheticOnly,
        };

        let pilot_local = ProfileComparisonRow {
            profile: ComparisonProfile::InterfaceAgreementPilot,
            request_id: "csv-import".into(),
            pinned_version: "v1".into(),
            coverage_pct: 95,
            critical_failures: 0,
            conflicts: 0,
            calls: 4,
            repeated_context_tokens_est: 1800,
            attempts: 1,
            duration_ms: None,
            cost_usd_observed: None,
            target_execution_status: ExecutionEvidenceState::LocalSyntheticOnly,
        };

        // Sem execução real no destino -> NOT_RUN para promoção.
        assert!(matches!(
            evaluate_promotion_decision(&baseline, &pilot_local),
            PromotionDecision::KeepAsOptInPilotNotRun { .. }
        ));

        // Mesmo com execução observada, empate favorece a opção simples.
        let mut baseline_obs = baseline.clone();
        baseline_obs.target_execution_status = ExecutionEvidenceState::ObservedInTarget;
        let mut tied_obs = pilot_local.clone();
        tied_obs.coverage_pct = 90;
        tied_obs.target_execution_status = ExecutionEvidenceState::ObservedInTarget;
        assert!(matches!(
            evaluate_promotion_decision(&baseline_obs, &tied_obs),
            PromotionDecision::RejectKeepSimple { .. }
        ));
    }

    // --- C5.5 ---

    #[test]
    fn c5_5_versioned_target_matrix_covers_four_targets_and_keeps_external_pilots_not_run() {
        let matrix = versioned_target_matrix();
        assert_eq!(matrix.len(), 4);
        assert!(matrix.iter().all(|e| matches!(
            e.external_pilot_status,
            ExecutionEvidenceState::NotRun { .. }
        )));
        let teams = matrix
            .iter()
            .find(|e| e.target == SwarmTarget::ClaudeAgentTeams)
            .expect("ClaudeAgentTeams presente");
        assert_eq!(teams.support_status, TargetSupportStatusWire::Experimental);
        assert!(teams.direct_peer_dialogue);
        assert!(teams.shared_task_list);
    }
}
