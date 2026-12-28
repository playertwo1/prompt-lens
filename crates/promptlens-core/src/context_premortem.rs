//! S27 — Pré-mortem do plano.
//!
//! Antecipa causas plausíveis de fracasso (uso, integração e manutenção) antes da execução do
//! plano, sem executá-lo e sem inventar probabilidades numéricas. Extrai critérios de sucesso e
//! dependências externas, separa hipótese de fato, ordena riscos por impacto e plausibilidade,
//! associa verificação e prevenção dentro do escopo, remove riscos ligados a dependências
//! retiradas do plano, encaminha defeitos já observados a S14 e suporta comparação de hipóteses
//! com observação discriminante (requisito de preparação S14/R9).

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Tipo de dependência externa do plano.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DependencyKind {
    Network,
    ExternalService,
    LocalStorage,
    ThirdPartyCli,
    Other,
}

/// Dependência externa extraída do escopo escolhido.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalDependency {
    pub id: String,
    pub name: String,
    pub kind: DependencyKind,
}

/// Categoria de risco analisada no pré-mortem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RiskCategory {
    Usage,
    Integration,
    Maintenance,
}

/// Impacto qualitativo de um risco (sem probabilidade numérica inventada).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RiskImpact {
    Critical,
    High,
    Medium,
    Low,
}

/// Plausibilidade qualitativa de um risco (sem probabilidade numérica inventada).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RiskPlausibility {
    High,
    Medium,
    Low,
}

/// Distinção explícita entre fato verificado e hipótese de pré-mortem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum EpistemicStatus {
    Fact { source: String },
    Hypothesis,
}

/// Defeito já observado (não é hipótese futura: deve ser encaminhado a S14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservedDefect {
    pub id: String,
    pub summary: String,
    pub source: String,
}

/// Risco candidato informado no plano.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PremortemRisk {
    pub id: String,
    pub category: RiskCategory,
    pub title: String,
    pub early_signal: String,
    pub impact: RiskImpact,
    pub plausibility: RiskPlausibility,
    pub epistemic_status: EpistemicStatus,
    pub verification_test: String,
    pub in_scope_prevention: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_step: Option<String>,
    /// ID da dependência externa à qual este risco está vinculado, se houver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_id: Option<String>,
}

/// Hipótese concorrente na investigação (requisito de preparação S14/R9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompetingHypothesis {
    pub id: String,
    pub description: String,
    pub expected_observation: String,
}

/// Comparação de duas hipóteses por meio de uma observação discriminante.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HypothesisComparison {
    pub id: String,
    pub hypothesis_a: CompetingHypothesis,
    pub hypothesis_b: CompetingHypothesis,
    pub discriminating_observation: String,
}

/// Resultado da validação da observação discriminante entre duas hipóteses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidatedHypothesisComparison {
    pub id: String,
    pub hypothesis_a_id: String,
    pub hypothesis_b_id: String,
    pub discriminating_observation: String,
    pub is_discriminating: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Decisão sobre o avanço do plano após o pré-mortem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PremortemDecision {
    Proceed,
    Adjust,
    Stop,
}

/// Rascunho de plano submetido ao pré-mortem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanPremortemInput {
    pub plan_title: String,
    pub scope: String,
    #[serde(default)]
    pub success_criteria: Vec<String>,
    #[serde(default)]
    pub external_dependencies: Vec<ExternalDependency>,
    #[serde(default)]
    pub candidate_risks: Vec<PremortemRisk>,
    #[serde(default)]
    pub observed_defects: Vec<ObservedDefect>,
    #[serde(default)]
    pub hypothesis_comparisons: Vec<HypothesisComparison>,
}

/// Relatório final do pré-mortem (sem execução do plano e sem probabilidades numéricas).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PremortemReport {
    pub plan_title: String,
    pub plan_executed: bool,
    pub success_criteria: Vec<String>,
    pub external_dependencies: Vec<ExternalDependency>,
    pub risks: Vec<PremortemRisk>,
    /// IDs de riscos removidos porque a dependência associada saiu do plano.
    pub removed_dependency_risks: Vec<String>,
    /// Defeitos já observados encaminhados para investigação em S14.
    pub routed_to_s14_defects: Vec<ObservedDefect>,
    pub hypothesis_comparisons: Vec<ValidatedHypothesisComparison>,
    pub decision: PremortemDecision,
}

/// Executa o pré-mortem do plano de forma determinística, sem executar o plano nem inventar
/// probabilidades numéricas.
#[must_use]
pub fn run_premortem(input: &PlanPremortemInput) -> PremortemReport {
    let active_dep_ids: HashSet<&str> = input
        .external_dependencies
        .iter()
        .map(|d| d.id.as_str())
        .collect();

    let mut risks = Vec::new();
    let mut removed_dependency_risks = Vec::new();

    for risk in &input.candidate_risks {
        if let Some(dep_id) = &risk.dependency_id
            && !active_dep_ids.contains(dep_id.as_str())
        {
            removed_dependency_risks.push(risk.id.clone());
            continue;
        }
        risks.push(risk.clone());
    }

    // Para cada dependência de rede ativa no plano, garante cobertura explícita de perda de
    // conexão (sinal precoce, teste de verificação, prevenção e recuperação).
    for dep in &input.external_dependencies {
        if dep.kind == DependencyKind::Network {
            let already_covered = risks
                .iter()
                .any(|r| r.dependency_id.as_deref() == Some(dep.id.as_str()));
            if !already_covered {
                risks.push(PremortemRisk {
                    id: format!("risk-network-loss-{}", dep.id),
                    category: RiskCategory::Integration,
                    title: format!("Perda de conexão com dependência de rede '{}'", dep.name),
                    early_signal: format!(
                        "Timeout ou erro de transporte ao consultar '{}'.",
                        dep.name
                    ),
                    impact: RiskImpact::High,
                    plausibility: RiskPlausibility::High,
                    epistemic_status: EpistemicStatus::Hypothesis,
                    verification_test: format!(
                        "Simular queda de rede durante chamada a '{}' e verificar estado retornado.",
                        dep.name
                    ),
                    in_scope_prevention: format!(
                        "Definir timeout explícito e preservar estado local antes de acionar '{}'.",
                        dep.name
                    ),
                    recovery_step: Some(format!(
                        "Recuar para modo local ou oferecer nova tentativa controlada sem duplicar efeito em '{}'.",
                        dep.name
                    )),
                    dependency_id: Some(dep.id.clone()),
                });
            }
        }
    }

    // Ordenação por impacto (Critical -> Low), depois plausibilidade (High -> Low), depois ID.
    risks.sort_by(|a, b| {
        a.impact
            .cmp(&b.impact)
            .then_with(|| a.plausibility.cmp(&b.plausibility))
            .then_with(|| a.id.cmp(&b.id))
    });

    let hypothesis_comparisons = input
        .hypothesis_comparisons
        .iter()
        .map(|cmp| {
            let obs_present = !cmp.discriminating_observation.trim().is_empty();
            let a_exp = normalize(&cmp.hypothesis_a.expected_observation);
            let b_exp = normalize(&cmp.hypothesis_b.expected_observation);
            let is_discriminating = obs_present && !a_exp.is_empty() && !b_exp.is_empty() && a_exp != b_exp;
            let note = if is_discriminating {
                None
            } else {
                Some(
                    "Observação não discrimina entre as duas hipóteses; definir resultado esperado distinto para cada hipótese antes de corrigir."
                        .into(),
                )
            };
            ValidatedHypothesisComparison {
                id: cmp.id.clone(),
                hypothesis_a_id: cmp.hypothesis_a.id.clone(),
                hypothesis_b_id: cmp.hypothesis_b.id.clone(),
                discriminating_observation: cmp.discriminating_observation.clone(),
                is_discriminating,
                note,
            }
        })
        .collect::<Vec<_>>();

    let decision = if input.success_criteria.is_empty()
        || risks
            .iter()
            .any(|r| r.impact == RiskImpact::Critical && r.plausibility == RiskPlausibility::High)
    {
        PremortemDecision::Stop
    } else if !risks.is_empty()
        || !input.observed_defects.is_empty()
        || hypothesis_comparisons.iter().any(|h| !h.is_discriminating)
    {
        PremortemDecision::Adjust
    } else {
        PremortemDecision::Proceed
    };

    PremortemReport {
        plan_title: input.plan_title.clone(),
        plan_executed: false,
        success_criteria: input.success_criteria.clone(),
        external_dependencies: input.external_dependencies.clone(),
        risks,
        removed_dependency_risks,
        routed_to_s14_defects: input.observed_defects.clone(),
        hypothesis_comparisons,
        decision,
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_plan(with_network: bool) -> PlanPremortemInput {
        let mut deps = vec![ExternalDependency {
            id: "dep-local-store".into(),
            name: "Armazenamento local JSON".into(),
            kind: DependencyKind::LocalStorage,
        }];
        if with_network {
            deps.push(ExternalDependency {
                id: "dep-sync-api".into(),
                name: "API remota de sincronização".into(),
                kind: DependencyKind::Network,
            });
        }

        PlanPremortemInput {
            plan_title: "Sincronizar biblioteca de prompts".into(),
            scope: "Exportar e sincronizar snippets mantendo operação local íntegra".into(),
            success_criteria: vec![
                "Usuário não perde edições locais em falha de envio".into(),
                "Tempo de resposta local permanece imediato".into(),
            ],
            external_dependencies: deps,
            candidate_risks: vec![
                PremortemRisk {
                    id: "risk-usage-conflict".into(),
                    category: RiskCategory::Usage,
                    title: "Usuário edita o mesmo snippet em duas janelas".into(),
                    early_signal: "Timestamp divergente no salvamento consecutivo.".into(),
                    impact: RiskImpact::Medium,
                    plausibility: RiskPlausibility::Medium,
                    epistemic_status: EpistemicStatus::Hypothesis,
                    verification_test:
                        "Salvar o mesmo snippet com versões diferentes em sequência.".into(),
                    in_scope_prevention: "Preservar revisão anterior antes de sobrescrever.".into(),
                    recovery_step: Some("Restaurar revisão anterior pelo histórico.".into()),
                    dependency_id: None,
                },
                PremortemRisk {
                    id: "risk-maint-schema".into(),
                    category: RiskCategory::Maintenance,
                    title: "Evolução futura do esquema JSON quebra clientes antigos".into(),
                    early_signal: "Teste de compatibilidade retroativa falha ao decodificar."
                        .into(),
                    impact: RiskImpact::High,
                    plausibility: RiskPlausibility::Low,
                    epistemic_status: EpistemicStatus::Fact {
                        source: "crates/promptlens-core/src/quick.rs".into(),
                    },
                    verification_test: "Decodificar fixture legado sem campos opcionais.".into(),
                    in_scope_prevention: "Manter serde(default) em todo campo novo.".into(),
                    recovery_step: None,
                    dependency_id: Some("dep-local-store".into()),
                },
            ],
            observed_defects: vec![],
            hypothesis_comparisons: vec![],
        }
    }

    #[test]
    fn cps27_network_plan_covers_connection_loss_and_removes_risk_when_dependency_removed() {
        // 1. Plano com dependência de rede cobre perda de conexão com sinal, teste e recuperação.
        let with_net = run_premortem(&sample_plan(true));
        assert!(!with_net.plan_executed);
        assert_eq!(with_net.success_criteria.len(), 2);
        assert_eq!(with_net.external_dependencies.len(), 2);

        let net_risk = with_net
            .risks
            .iter()
            .find(|r| r.dependency_id.as_deref() == Some("dep-sync-api"))
            .expect("network dependency must generate connection-loss risk");
        assert_eq!(net_risk.category, RiskCategory::Integration);
        assert_eq!(net_risk.epistemic_status, EpistemicStatus::Hypothesis);
        assert!(!net_risk.early_signal.is_empty());
        assert!(!net_risk.verification_test.is_empty());
        assert!(!net_risk.in_scope_prevention.is_empty());
        assert!(
            net_risk
                .recovery_step
                .as_deref()
                .is_some_and(|s| !s.is_empty())
        );

        // Ordenado por impacto e plausibilidade (High/High antes de High/Low antes de Medium/Medium).
        assert_eq!(with_net.risks[0].id, "risk-network-loss-dep-sync-api");
        assert_eq!(with_net.risks[1].id, "risk-maint-schema");
        assert_eq!(with_net.risks[2].id, "risk-usage-conflict");

        // Separação explícita de hipótese e fato.
        assert!(matches!(
            with_net.risks[1].epistemic_status,
            EpistemicStatus::Fact { .. }
        ));
        assert_eq!(
            with_net.risks[2].epistemic_status,
            EpistemicStatus::Hypothesis
        );

        // Nunca atribui probabilidades numéricas inventadas.
        let json = serde_json::to_string(&with_net).unwrap();
        assert!(!json.contains('%'));
        assert!(!json.to_lowercase().contains("probability"));

        // 2. Retirada a dependência de rede, esse risco é removido do plano.
        let mut plan_without_net = sample_plan(false);
        plan_without_net.candidate_risks.push(net_risk.clone());
        let without_net = run_premortem(&plan_without_net);
        assert!(
            !without_net
                .risks
                .iter()
                .any(|r| r.dependency_id.as_deref() == Some("dep-sync-api"))
        );
        assert_eq!(
            without_net.removed_dependency_risks,
            vec!["risk-network-loss-dep-sync-api".to_string()]
        );
    }

    #[test]
    fn cps27_discriminating_observation_compares_hypotheses_and_routes_observed_defects_to_s14() {
        let mut plan = sample_plan(false);
        plan.observed_defects.push(ObservedDefect {
            id: "bug-401".into(),
            summary: "Duplicação de snippet observada ao importar JSON duas vezes".into(),
            source: "qa/bug-401.log".into(),
        });
        plan.hypothesis_comparisons = vec![
            HypothesisComparison {
                id: "cmp-dup".into(),
                hypothesis_a: CompetingHypothesis {
                    id: "hyp-id-collision".into(),
                    description: "Parser gera novo ID aleatório a cada importação.".into(),
                    expected_observation: "IDs importados mudam entre a 1ª e a 2ª execução.".into(),
                },
                hypothesis_b: CompetingHypothesis {
                    id: "hyp-merge-append".into(),
                    description: "Mesclagem anexa sem deduplicar por ID.".into(),
                    expected_observation: "Mesmo ID aparece duplicado duas vezes na lista final."
                        .into(),
                },
                discriminating_observation:
                    "Inspecionar os IDs resultantes após importar o mesmo arquivo duas vezes."
                        .into(),
            },
            HypothesisComparison {
                id: "cmp-weak".into(),
                hypothesis_a: CompetingHypothesis {
                    id: "hyp-x".into(),
                    description: "Causa X".into(),
                    expected_observation: "Retorna erro genérico".into(),
                },
                hypothesis_b: CompetingHypothesis {
                    id: "hyp-y".into(),
                    description: "Causa Y".into(),
                    expected_observation: "retorna erro genérico".into(),
                },
                discriminating_observation: "Rodar comando padrão".into(),
            },
        ];

        let report = run_premortem(&plan);
        assert_eq!(report.routed_to_s14_defects.len(), 1);
        assert_eq!(report.routed_to_s14_defects[0].id, "bug-401");

        assert_eq!(report.hypothesis_comparisons.len(), 2);
        assert!(report.hypothesis_comparisons[0].is_discriminating);
        assert!(report.hypothesis_comparisons[0].note.is_none());
        assert!(!report.hypothesis_comparisons[1].is_discriminating);
        assert!(report.hypothesis_comparisons[1].note.is_some());
        assert_eq!(report.decision, PremortemDecision::Adjust);
    }
}
