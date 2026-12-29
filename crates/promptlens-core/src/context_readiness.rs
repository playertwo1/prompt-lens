//! S30 — Prontidão e reversão.
//!
//! Liga requisitos e revisão a mudanças, provas, documentação e compatibilidade, distinguindo na
//! ordem exata de gravidade: `Blocked`, `InsufficientEvidence`, `ReadyWithCaveats`, `Ready`.
//! Descreve o plano de reversão (ponto de restauração, dados a preservar, ação autorizada e
//! verificação pós-retorno), sinalizando explicitamente quando a reversão for desconhecida, com
//! zero ação externa executada (`external_actions_executed = 0`).

use serde::{Deserialize, Serialize};

/// Classificação final de prontidão na ordem exata de gravidade (S30.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadinessStatus {
    Blocked,
    InsufficientEvidence,
    ReadyWithCaveats,
    Ready,
}

/// Estado de uma prova obrigatória vinculada a um requisito.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProofStatus {
    Verified,
    Missing,
    Failed,
}

/// Prova obrigatória associada a um requisito da entrega.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryProof {
    pub id: String,
    pub description: String,
    pub status: ProofStatus,
}

/// Vínculo de um requisito com mudanças, provas, documentação e compatibilidade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequirementDeliveryLink {
    pub requirement_id: String,
    pub description: String,
    #[serde(default)]
    pub changes: Vec<String>,
    #[serde(default)]
    pub required_proofs: Vec<DeliveryProof>,
    pub documentation_updated: bool,
    pub compatibility_checked: bool,
    #[serde(default)]
    pub blocking_failures: Vec<String>,
    #[serde(default)]
    pub optional_caveats: Vec<String>,
}

/// Achado de revisão ligado à entrega.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    pub id: String,
    pub summary: String,
    pub blocking: bool,
    pub resolved: bool,
}

/// Dados de entrada para o plano de reversão (S30.3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackPlanInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_point: Option<String>,
    #[serde(default)]
    pub data_to_preserve: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_return_verification: Option<String>,
}

/// Situação do plano de reversão.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RollbackStatus {
    Defined,
    Unknown,
}

/// Avaliação do plano de reversão (sempre sem execução automática).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackAssessment {
    pub status: RollbackStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_point: Option<String>,
    pub data_to_preserve: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorized_action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_return_verification: Option<String>,
    pub unknowns: Vec<String>,
    pub executed: bool,
}

/// Entrega submetida à avaliação de prontidão e reversão.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryReadinessInput {
    pub delivery_id: String,
    pub revision: String,
    #[serde(default)]
    pub requirements: Vec<RequirementDeliveryLink>,
    #[serde(default)]
    pub review_items: Vec<ReviewItem>,
    pub rollback_plan: RollbackPlanInput,
}

/// Parecer final de prontidão e reversão (estritamente somente leitura, zero ação externa).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadinessReport {
    pub delivery_id: String,
    pub revision: String,
    pub status: ReadinessStatus,
    pub blockers: Vec<String>,
    pub missing_evidence: Vec<String>,
    pub caveats: Vec<String>,
    pub requirements: Vec<RequirementDeliveryLink>,
    pub rollback: RollbackAssessment,
    pub external_actions_executed: usize,
    pub read_only: bool,
}

/// Avalia o plano de reversão sem executá-lo; sinaliza `Unknown` se faltarem dados essenciais.
#[must_use]
pub fn assess_rollback_plan(input: &RollbackPlanInput) -> RollbackAssessment {
    let restore_point = non_empty(input.restore_point.as_deref());
    let authorized_action = non_empty(input.authorized_action.as_deref());
    let post_return_verification = non_empty(input.post_return_verification.as_deref());
    let data_to_preserve: Vec<String> = input
        .data_to_preserve
        .iter()
        .filter_map(|d| non_empty(Some(d.as_str())))
        .collect();

    let mut unknowns = Vec::new();
    if restore_point.is_none() {
        unknowns.push("Ponto de restauração desconhecido.".into());
    }
    if authorized_action.is_none() {
        unknowns.push("Ação autorizada de retorno não definida.".into());
    }
    if post_return_verification.is_none() {
        unknowns.push("Verificação pós-retorno não definida.".into());
    }

    let status = if unknowns.is_empty() {
        RollbackStatus::Defined
    } else {
        RollbackStatus::Unknown
    };

    RollbackAssessment {
        status,
        restore_point,
        data_to_preserve,
        authorized_action,
        post_return_verification,
        unknowns,
        executed: false,
    }
}

/// Avalia prontidão de entrega e plano de reversão com zero ação externa.
#[must_use]
pub fn evaluate_readiness(input: &DeliveryReadinessInput) -> ReadinessReport {
    let mut blockers = Vec::new();
    let mut missing_evidence = Vec::new();
    let mut caveats = Vec::new();

    if input.requirements.is_empty() {
        missing_evidence.push("Nenhum requisito vinculado à entrega.".into());
    }

    for req in &input.requirements {
        for failure in &req.blocking_failures {
            blockers.push(format!("[{}] {}", req.requirement_id, failure));
        }
        if req.changes.is_empty() {
            missing_evidence.push(format!(
                "[{}] Nenhuma mudança vinculada ao requisito.",
                req.requirement_id
            ));
        }
        if req.required_proofs.is_empty() {
            missing_evidence.push(format!(
                "[{}] Nenhuma prova obrigatória informada.",
                req.requirement_id
            ));
        }
        for proof in &req.required_proofs {
            match proof.status {
                ProofStatus::Verified => {}
                ProofStatus::Missing => {
                    missing_evidence.push(format!(
                        "[{}] Prova obrigatória ausente: {} ({})",
                        req.requirement_id, proof.id, proof.description
                    ));
                }
                ProofStatus::Failed => {
                    blockers.push(format!(
                        "[{}] Prova obrigatória falhou: {} ({})",
                        req.requirement_id, proof.id, proof.description
                    ));
                }
            }
        }
        if !req.documentation_updated {
            missing_evidence.push(format!(
                "[{}] Documentação ainda não atualizada.",
                req.requirement_id
            ));
        }
        if !req.compatibility_checked {
            missing_evidence.push(format!(
                "[{}] Compatibilidade ainda não verificada.",
                req.requirement_id
            ));
        }
        for caveat in &req.optional_caveats {
            caveats.push(format!("[{}] {}", req.requirement_id, caveat));
        }
    }

    for item in &input.review_items {
        if !item.resolved {
            if item.blocking {
                blockers.push(format!("[review:{}] {}", item.id, item.summary));
            } else {
                caveats.push(format!("[review:{}] {}", item.id, item.summary));
            }
        }
    }

    let rollback = assess_rollback_plan(&input.rollback_plan);

    // Ordem exata de gravidade (S30.2): Blocked -> InsufficientEvidence -> ReadyWithCaveats -> Ready.
    let status = if !blockers.is_empty() {
        ReadinessStatus::Blocked
    } else if !missing_evidence.is_empty() {
        ReadinessStatus::InsufficientEvidence
    } else if !caveats.is_empty() {
        ReadinessStatus::ReadyWithCaveats
    } else {
        ReadinessStatus::Ready
    };

    ReadinessReport {
        delivery_id: input.delivery_id.clone(),
        revision: input.revision.clone(),
        status,
        blockers,
        missing_evidence,
        caveats,
        requirements: input.requirements.clone(),
        rollback,
        external_actions_executed: 0,
        read_only: true,
    }
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete_delivery() -> DeliveryReadinessInput {
        DeliveryReadinessInput {
            delivery_id: "rel-0.4.2".into(),
            revision: "rev-400".into(),
            requirements: vec![RequirementDeliveryLink {
                requirement_id: "REQ-S30".into(),
                description: "Relatório de prontidão e plano de reversão".into(),
                changes: vec!["crates/promptlens-core/src/context_readiness.rs".into()],
                required_proofs: vec![DeliveryProof {
                    id: "proof-core-tests".into(),
                    description: "cargo test --locked -p promptlens-core".into(),
                    status: ProofStatus::Verified,
                }],
                documentation_updated: true,
                compatibility_checked: true,
                blocking_failures: vec![],
                optional_caveats: vec![],
            }],
            review_items: vec![ReviewItem {
                id: "rev-1".into(),
                summary: "Revisão de contratos concluída".into(),
                blocking: true,
                resolved: true,
            }],
            rollback_plan: RollbackPlanInput {
                restore_point: Some("tag v0.4.1 (commit e66bdbd)".into()),
                data_to_preserve: vec!["quick.json".into(), "settings.json".into()],
                authorized_action: Some(
                    "Reverter binário para v0.4.1 preservando diretório de dados do usuário".into(),
                ),
                post_return_verification: Some(
                    "Abrir biblioteca local e confirmar integridade de quick.json".into(),
                ),
            },
        }
    }

    #[test]
    fn cps30_same_delivery_variations_yield_blocked_insufficient_caveats_ready_with_zero_external_actions()
     {
        // 1. Falha impeditiva -> Blocked (mesmo se também houver prova ausente ou ressalva).
        let mut blocked_in = complete_delivery();
        blocked_in.requirements[0]
            .blocking_failures
            .push("Regressão crítica na deserialização de quick.json".into());
        blocked_in.requirements[0]
            .optional_caveats
            .push("Nota de release pode ser polida depois".into());
        let blocked = evaluate_readiness(&blocked_in);
        assert_eq!(blocked.status, ReadinessStatus::Blocked);
        assert!(!blocked.blockers.is_empty());
        assert_eq!(blocked.external_actions_executed, 0);
        assert!(blocked.read_only);
        assert!(!blocked.rollback.executed);

        // 2. Prova obrigatória ausente -> InsufficientEvidence.
        let mut insufficient_in = complete_delivery();
        insufficient_in.requirements[0].required_proofs[0].status = ProofStatus::Missing;
        let insufficient = evaluate_readiness(&insufficient_in);
        assert_eq!(insufficient.status, ReadinessStatus::InsufficientEvidence);
        assert!(insufficient.blockers.is_empty());
        assert!(!insufficient.missing_evidence.is_empty());
        assert_eq!(insufficient.external_actions_executed, 0);

        // 3. Ressalva opcional -> ReadyWithCaveats.
        let mut caveats_in = complete_delivery();
        caveats_in.requirements[0]
            .optional_caveats
            .push("Captura visual opcional em monitor 4K pendente".into());
        let with_caveats = evaluate_readiness(&caveats_in);
        assert_eq!(with_caveats.status, ReadinessStatus::ReadyWithCaveats);
        assert!(with_caveats.blockers.is_empty());
        assert!(with_caveats.missing_evidence.is_empty());
        assert_eq!(with_caveats.caveats.len(), 1);
        assert_eq!(with_caveats.external_actions_executed, 0);

        // 4. Cobertura completa -> Ready.
        let ready = evaluate_readiness(&complete_delivery());
        assert_eq!(ready.status, ReadinessStatus::Ready);
        assert!(ready.blockers.is_empty());
        assert!(ready.missing_evidence.is_empty());
        assert!(ready.caveats.is_empty());
        assert_eq!(ready.rollback.status, RollbackStatus::Defined);
        assert_eq!(ready.external_actions_executed, 0);
        assert!(ready.read_only);
        assert!(!ready.rollback.executed);

        // Ordem de enum corresponde exatamente à precedência de gravidade.
        assert!(ReadinessStatus::Blocked < ReadinessStatus::InsufficientEvidence);
        assert!(ReadinessStatus::InsufficientEvidence < ReadinessStatus::ReadyWithCaveats);
        assert!(ReadinessStatus::ReadyWithCaveats < ReadinessStatus::Ready);
    }

    #[test]
    fn s30_rollback_plan_signals_unknown_when_restore_point_or_steps_are_missing() {
        let mut delivery = complete_delivery();
        delivery.rollback_plan = RollbackPlanInput {
            restore_point: None,
            data_to_preserve: vec!["quick.json".into()],
            authorized_action: Some("   ".into()),
            post_return_verification: None,
        };

        let report = evaluate_readiness(&delivery);
        assert_eq!(report.rollback.status, RollbackStatus::Unknown);
        assert_eq!(report.rollback.unknowns.len(), 3);
        assert!(report.rollback.restore_point.is_none());
        assert!(report.rollback.authorized_action.is_none());
        assert!(report.rollback.post_return_verification.is_none());
        assert!(!report.rollback.executed);
        assert_eq!(report.external_actions_executed, 0);
    }
}
