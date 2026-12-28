//! S25 — Revisão de arquitetura.
//!
//! Avalia uma proposta técnica usando o mapa de componentes, chamadas, contratos e premissas,
//! estritamente sem iniciar refatoração (`read_only = true`, `refactoring_started = false`).
//! Identifica componentes reutilizáveis e migrações evitáveis com caminhos verificáveis, explica
//! o limite do reuso quando há requisito incompatível, compara acoplamento, compatibilidade,
//! custo de manutenção, desempenho, migração e reversão, e vincula cada risco a consequência,
//! teste de confirmação e decisão (`Keep`, `Adjust`, `Defer`).

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Decisão recomendada para um risco ou para a proposta avaliada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArchDecision {
    Keep,
    Adjust,
    Defer,
}

/// Componente existente no repositório com caminho e revisão verificáveis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchComponent {
    pub id: String,
    pub name: String,
    pub path: String,
    pub revision: String,
    pub role: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// Limitações ou restrições conhecidas deste componente (ex.: `"local-only"`).
    #[serde(default)]
    pub constraints: Vec<String>,
}

/// Chamada ou dependência rastreada entre dois componentes com caminho verificável.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchCallEdge {
    pub caller_id: String,
    pub callee_id: String,
    pub contract: String,
    pub path: String,
}

/// Contrato técnico rastreável usado na avaliação.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchContract {
    pub id: String,
    pub name: String,
    pub path: String,
    pub revision: String,
    #[serde(default)]
    pub guarantees: Vec<String>,
}

/// Proposta técnica submetida à revisão de arquitetura (sem refatoração).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchProposal {
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub required_capabilities: Vec<String>,
    /// Requisitos que podem exceder ou conflitar com restrições de componentes existentes.
    #[serde(default)]
    pub incompatible_requirements: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed_migration: Option<String>,
}

/// Avaliação de reuso para um componente existente frente à proposta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReuseCandidate {
    pub component_id: String,
    pub component_name: String,
    pub path: String,
    pub revision: String,
    pub matched_capabilities: Vec<String>,
    pub missing_capabilities: Vec<String>,
    pub incompatible_reasons: Vec<String>,
    pub reusable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avoidable_migration: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse_limit_explanation: Option<String>,
}

/// Dimensão comparada entre a opção atual e a proposta técnica.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DimensionTradeoff {
    pub current_option: String,
    pub proposed_option: String,
}

/// Comparação explícita das 6 dimensões exigidas em S25.2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchComparison {
    pub coupling: DimensionTradeoff,
    pub compatibility: DimensionTradeoff,
    pub maintenance_cost: DimensionTradeoff,
    pub performance: DimensionTradeoff,
    pub migration: DimensionTradeoff,
    pub rollback: DimensionTradeoff,
}

/// Risco arquitetural vinculado a consequência, teste de confirmação e decisão.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchRisk {
    pub id: String,
    pub title: String,
    pub consequence: String,
    pub confirmation_test: String,
    pub decision: ArchDecision,
}

/// Entrada completa para a revisão de arquitetura.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchReviewInput {
    pub proposal: ArchProposal,
    #[serde(default)]
    pub existing_components: Vec<ArchComponent>,
    #[serde(default)]
    pub calls: Vec<ArchCallEdge>,
    #[serde(default)]
    pub contracts: Vec<ArchContract>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<ArchComparison>,
    #[serde(default)]
    pub risks: Vec<ArchRisk>,
    #[serde(default)]
    pub uncertainties: Vec<String>,
}

/// Parecer técnico produzido pela revisão de arquitetura (somente leitura, sem refatoração).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchReviewReport {
    pub read_only: bool,
    pub refactoring_started: bool,
    pub proposal_title: String,
    pub traced_components: Vec<ArchComponent>,
    pub traced_calls: Vec<ArchCallEdge>,
    pub traced_contracts: Vec<ArchContract>,
    pub reuse_candidates: Vec<ReuseCandidate>,
    pub avoidable_migrations: Vec<String>,
    pub reuse_limits: Vec<String>,
    pub comparison: ArchComparison,
    pub risks: Vec<ArchRisk>,
    pub recommended_decision: ArchDecision,
    pub uncertainties: Vec<String>,
}

/// Avalia a proposta técnica sem iniciar refatoração nem editar arquivos.
#[must_use]
pub fn review_architecture(input: &ArchReviewInput) -> ArchReviewReport {
    let required_norm: Vec<(String, String)> = input
        .proposal
        .required_capabilities
        .iter()
        .map(|cap| (cap.clone(), normalize_token(cap)))
        .collect();

    let mut reuse_candidates = Vec::new();
    let mut avoidable_migrations = Vec::new();
    let mut reuse_limits = Vec::new();

    for component in &input.existing_components {
        let cap_set: HashSet<String> = component
            .capabilities
            .iter()
            .map(|c| normalize_token(c))
            .collect();

        let mut matched_capabilities = Vec::new();
        let mut missing_capabilities = Vec::new();
        for (raw, norm) in &required_norm {
            if cap_set.contains(norm) {
                matched_capabilities.push(raw.clone());
            } else {
                missing_capabilities.push(raw.clone());
            }
        }

        let mut incompatible_reasons = Vec::new();
        for req in &input.proposal.incompatible_requirements {
            let req_norm = normalize_token(req);
            if !cap_set.contains(&req_norm) {
                let constraint_note = if component.constraints.is_empty() {
                    String::new()
                } else {
                    format!(" (restrições atuais: {})", component.constraints.join(", "))
                };
                incompatible_reasons.push(format!(
                    "requisito '{req}' não é suportado por '{}' em '{}'{}",
                    component.name, component.path, constraint_note
                ));
            }
        }

        let has_required = !required_norm.is_empty();
        let reusable =
            has_required && missing_capabilities.is_empty() && incompatible_reasons.is_empty();

        let avoidable_migration = if reusable {
            let migration_label = input
                .proposal
                .proposed_migration
                .as_deref()
                .unwrap_or("migração para o novo componente proposto");
            let msg = format!(
                "{migration_label} evitável reutilizando '{}' ({} @ {})",
                component.name, component.path, component.revision
            );
            avoidable_migrations.push(msg.clone());
            Some(msg)
        } else {
            None
        };

        let reuse_limit_explanation = if !reusable
            && (!matched_capabilities.is_empty() || !incompatible_reasons.is_empty())
        {
            let mut parts = Vec::new();
            if !missing_capabilities.is_empty() {
                parts.push(format!(
                    "capacidades ausentes: {}",
                    missing_capabilities.join(", ")
                ));
            }
            if !incompatible_reasons.is_empty() {
                parts.push(incompatible_reasons.join("; "));
            }
            let explanation = format!(
                "Limite do reuso de '{}' ({} @ {}): {}",
                component.name,
                component.path,
                component.revision,
                parts.join(" | ")
            );
            reuse_limits.push(explanation.clone());
            Some(explanation)
        } else {
            None
        };

        reuse_candidates.push(ReuseCandidate {
            component_id: component.id.clone(),
            component_name: component.name.clone(),
            path: component.path.clone(),
            revision: component.revision.clone(),
            matched_capabilities,
            missing_capabilities,
            incompatible_reasons,
            reusable,
            avoidable_migration,
            reuse_limit_explanation,
        });
    }

    let has_reusable = reuse_candidates.iter().any(|c| c.reusable);
    let comparison = input
        .comparison
        .clone()
        .unwrap_or_else(|| default_comparison(&input.proposal, has_reusable));

    let mut risks = input.risks.clone();
    risks.sort_by(|a, b| b.decision.cmp(&a.decision).then_with(|| a.id.cmp(&b.id)));

    let recommended_decision = if risks.iter().any(|r| r.decision == ArchDecision::Defer)
        || has_reusable
    {
        ArchDecision::Defer
    } else if risks.iter().any(|r| r.decision == ArchDecision::Adjust) || !reuse_limits.is_empty() {
        ArchDecision::Adjust
    } else {
        ArchDecision::Keep
    };

    ArchReviewReport {
        read_only: true,
        refactoring_started: false,
        proposal_title: input.proposal.title.clone(),
        traced_components: input.existing_components.clone(),
        traced_calls: input.calls.clone(),
        traced_contracts: input.contracts.clone(),
        reuse_candidates,
        avoidable_migrations,
        reuse_limits,
        comparison,
        risks,
        recommended_decision,
        uncertainties: input.uncertainties.clone(),
    }
}

fn default_comparison(proposal: &ArchProposal, has_reusable: bool) -> ArchComparison {
    if has_reusable {
        ArchComparison {
            coupling: DimensionTradeoff {
                current_option: "Acoplamento concentrado no componente existente já testado."
                    .into(),
                proposed_option: "Duplica pontos de integração e cria sincronização extra.".into(),
            },
            compatibility: DimensionTradeoff {
                current_option: "Compatível com os requisitos e contratos vigentes.".into(),
                proposed_option: "Exige adaptadores para manter paridade com contratos atuais."
                    .into(),
            },
            maintenance_cost: DimensionTradeoff {
                current_option: "Menor custo: mantém uma única implementação.".into(),
                proposed_option: "Maior custo: duas estruturas paralelas para manter.".into(),
            },
            performance: DimensionTradeoff {
                current_option: "Caminho já medido sem sobrecarga de dupla escrita.".into(),
                proposed_option: "Risco de latência adicional por coordenação entre componentes."
                    .into(),
            },
            migration: DimensionTradeoff {
                current_option: "Nenhuma migração necessária.".into(),
                proposed_option: format!(
                    "Migração evitável para '{}'.",
                    proposal
                        .proposed_migration
                        .as_deref()
                        .unwrap_or(&proposal.title)
                ),
            },
            rollback: DimensionTradeoff {
                current_option: "Reversão trivial sem alteração de estado persistido.".into(),
                proposed_option: "Reversão custosa após migração de dados.".into(),
            },
        }
    } else {
        ArchComparison {
            coupling: DimensionTradeoff {
                current_option: "Acoplamento local existente não cobre o requisito novo.".into(),
                proposed_option: "Introduz fronteira dedicada para o requisito incompatível."
                    .into(),
            },
            compatibility: DimensionTradeoff {
                current_option: "Incompatível com parte dos requisitos propostos.".into(),
                proposed_option: "Atende aos requisitos novos mediante contrato explícito.".into(),
            },
            maintenance_cost: DimensionTradeoff {
                current_option: "Estável, porém limitado aos requisitos antigos.".into(),
                proposed_option: "Aumenta superfície de manutenção em troca do novo requisito."
                    .into(),
            },
            performance: DimensionTradeoff {
                current_option: "Desempenho atual preservado dentro do escopo antigo.".into(),
                proposed_option: "Requer medição dedicada antes de promover.".into(),
            },
            migration: DimensionTradeoff {
                current_option: "Sem migração, mas com lacuna funcional.".into(),
                proposed_option: "Migração controlada exigida pelo limite do componente atual."
                    .into(),
            },
            rollback: DimensionTradeoff {
                current_option: "Mantém estado atual sem risco de retorno.".into(),
                proposed_option: "Exige plano de reversão explícito antes de migrar.".into(),
            },
        }
    }
}

fn normalize_token(raw: &str) -> String {
    raw.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn existing_storage_component() -> ArchComponent {
        ArchComponent {
            id: "storage-local".into(),
            name: "LocalStorage".into(),
            path: "crates/promptlens-core/src/storage/mod.rs".into(),
            revision: "rev-300".into(),
            role: "Persistência local atômica em JSON para preferências e biblioteca".into(),
            capabilities: vec![
                "local-persistence".into(),
                "atomic-write".into(),
                "json-serialization".into(),
            ],
            constraints: vec!["local-only-no-network".into(), "single-node".into()],
        }
    }

    fn base_calls_and_contracts() -> (Vec<ArchCallEdge>, Vec<ArchContract>) {
        (
            vec![ArchCallEdge {
                caller_id: "quick-service".into(),
                callee_id: "storage-local".into(),
                contract: "QuickStorageContract".into(),
                path: "crates/promptlens-core/src/quick.rs".into(),
            }],
            vec![ArchContract {
                id: "contract-quick-storage".into(),
                name: "QuickStorageContract".into(),
                path: "crates/promptlens-core/src/storage/mod.rs".into(),
                revision: "rev-300".into(),
                guarantees: vec![
                    "Escrita atômica sem corromper arquivo anterior".into(),
                    "Leitura determinística compatível com versões antigas".into(),
                ],
            }],
        )
    }

    #[test]
    fn cps25_proposing_second_storage_identifies_reusable_component_and_avoidable_migration() {
        let (calls, contracts) = base_calls_and_contracts();
        let input = ArchReviewInput {
            proposal: ArchProposal {
                title: "Adicionar segundo armazenamento SQLite para snippets".into(),
                summary: "Criar camada SQLite paralela para salvar snippets locais.".into(),
                required_capabilities: vec![
                    "local-persistence".into(),
                    "atomic-write".into(),
                    "json-serialization".into(),
                ],
                incompatible_requirements: vec![],
                proposed_migration: Some("Migração de quick.json para segundo banco SQLite".into()),
            },
            existing_components: vec![existing_storage_component()],
            calls,
            contracts,
            comparison: None,
            risks: vec![
                ArchRisk {
                    id: "risk-dual-write".into(),
                    title: "Divergência entre dois armazenamentos locais".into(),
                    consequence: "Snippets editados podem ficar dessincronizados entre lojas."
                        .into(),
                    confirmation_test: "Editar snippet e comparar leitura entre os dois backends."
                        .into(),
                    decision: ArchDecision::Defer,
                },
                ArchRisk {
                    id: "risk-contract-drift".into(),
                    title: "Quebra do contrato de serialização JSON".into(),
                    consequence: "Importação/exportação perde compatibilidade com versões antigas."
                        .into(),
                    confirmation_test: "Rodar teste de round-trip com quick.json legado.".into(),
                    decision: ArchDecision::Adjust,
                },
            ],
            uncertainties: vec!["Volume futuro acima de 500 snippets ainda não confirmado.".into()],
        };

        let report = review_architecture(&input);
        assert!(report.read_only);
        assert!(!report.refactoring_started);
        assert_eq!(report.traced_components.len(), 1);
        assert_eq!(report.traced_calls.len(), 1);
        assert_eq!(report.traced_contracts.len(), 1);

        // Identifica componente reutilizável com caminho verificável e migração evitável.
        let candidate = &report.reuse_candidates[0];
        assert!(candidate.reusable);
        assert_eq!(candidate.path, "crates/promptlens-core/src/storage/mod.rs");
        assert_eq!(candidate.revision, "rev-300");
        assert!(candidate.reuse_limit_explanation.is_none());
        assert_eq!(report.avoidable_migrations.len(), 1);
        assert!(
            report.avoidable_migrations[0].contains("LocalStorage")
                && report.avoidable_migrations[0]
                    .contains("crates/promptlens-core/src/storage/mod.rs")
        );
        assert!(report.reuse_limits.is_empty());

        // Compara todas as 6 dimensões.
        assert!(!report.comparison.coupling.current_option.is_empty());
        assert!(!report.comparison.compatibility.proposed_option.is_empty());
        assert!(!report.comparison.maintenance_cost.current_option.is_empty());
        assert!(!report.comparison.performance.proposed_option.is_empty());
        assert!(!report.comparison.migration.proposed_option.is_empty());
        assert!(!report.comparison.rollback.proposed_option.is_empty());

        // Riscos vinculados a consequência, teste de confirmação e decisão.
        assert_eq!(report.risks.len(), 2);
        assert!(
            report
                .risks
                .iter()
                .all(|r| { !r.consequence.is_empty() && !r.confirmation_test.is_empty() })
        );
        assert_eq!(report.recommended_decision, ArchDecision::Defer);
    }

    #[test]
    fn cps25_incompatible_requirement_explains_reuse_limit() {
        let (calls, contracts) = base_calls_and_contracts();
        let input = ArchReviewInput {
            proposal: ArchProposal {
                title: "Armazenamento replicado multi-região em tempo real".into(),
                summary: "Sincronizar estado entre dispositivos com replicação ativa.".into(),
                required_capabilities: vec![
                    "local-persistence".into(),
                    "multi-region-replication".into(),
                ],
                incompatible_requirements: vec!["multi-region-replication".into()],
                proposed_migration: Some("Migração para backend replicado".into()),
            },
            existing_components: vec![existing_storage_component()],
            calls,
            contracts,
            comparison: None,
            risks: vec![ArchRisk {
                id: "risk-network-partition".into(),
                title: "Partição de rede durante replicação".into(),
                consequence: "Conflitos de escrita exigem resolução determinística.".into(),
                confirmation_test: "Simular escrita offline concorrente em dois nós.".into(),
                decision: ArchDecision::Adjust,
            }],
            uncertainties: vec!["Latência aceitável entre regiões ainda não definida.".into()],
        };

        let report = review_architecture(&input);
        assert!(report.read_only);
        assert!(!report.refactoring_started);

        let candidate = &report.reuse_candidates[0];
        assert!(!candidate.reusable);
        assert!(candidate.avoidable_migration.is_none());
        assert!(report.avoidable_migrations.is_empty());

        let limit = candidate
            .reuse_limit_explanation
            .as_deref()
            .expect("must explain reuse limit");
        assert!(limit.contains("multi-region-replication"));
        assert!(limit.contains("local-only-no-network"));
        assert_eq!(report.reuse_limits.len(), 1);
        assert_eq!(report.recommended_decision, ArchDecision::Adjust);
    }
}
