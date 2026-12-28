//! S20 — Validade do conhecimento.
//!
//! Classifica itens de contexto por escopo (`Global`, `Project`, `Feature`, `Execution`,
//! `Temporary`), origem, timestamp, projeto, expiração/retenção e reutilização; resolve conflitos
//! pelo escopo aplicável sem promover ordens de sessão/execução a regra permanente; e permite
//! revisar, desativar e remover registros recalculando o contexto a cada ação.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Escopo de validade de um item de conhecimento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KnowledgeScope {
    Global,
    Project,
    Feature,
    Execution,
    Temporary,
}

impl KnowledgeScope {
    /// Precedência normativa para resolução de conflitos entre regras aplicáveis.
    ///
    /// `Execution` prevalece somente na execução corrente (sem promoção permanente);
    /// `Temporary` é material transitório e não sobrescreve regras permanentes.
    #[must_use]
    pub const fn precedence(self) -> u8 {
        match self {
            Self::Temporary => 0,
            Self::Global => 1,
            Self::Project => 2,
            Self::Feature => 3,
            Self::Execution => 4,
        }
    }

    /// Indica se o escopo representa regra permanente (não restrita a uma sessão/execução).
    #[must_use]
    pub const fn is_permanent(self) -> bool {
        matches!(self, Self::Global | Self::Project | Self::Feature)
    }
}

/// Estado editorial do registro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecordStatus {
    Active,
    Disabled,
}

/// Registro classificado de conhecimento ou contexto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeItem {
    pub id: String,
    /// Tópico lógico usado para agrupar e detectar conflitos (ex.: `"indent-style"`).
    pub topic: String,
    pub content: String,
    pub scope: KnowledgeScope,
    pub origin: String,
    /// Timestamp de criação/registro em segundos epoch.
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<String>,
    /// Timestamp de expiração (exclusivo: `now >= expires_at` significa expirado).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// Indica se o registro pode ser reutilizado fora da execução de origem.
    pub reusable: bool,
    pub status: RecordStatus,
}

impl KnowledgeItem {
    /// Verifica se o item já expirou no instante `now`.
    #[must_use]
    pub fn is_expired(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|exp| now >= exp)
    }
}

/// Parâmetros de consulta para calcular o contexto válido em um momento específico.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidityQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<String>,
    pub now: i64,
}

/// Motivo pelo qual um registro ficou de fora do contexto recalculado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ValidityExclusionReason {
    Disabled,
    Expired,
    DifferentProject,
    DifferentFeature,
    DifferentExecution,
    NotReusableAcrossExecutions,
}

/// Registro excluído do contexto efetivo com justificativa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedKnowledge {
    pub id: String,
    pub topic: String,
    pub scope: KnowledgeScope,
    pub reason: ValidityExclusionReason,
}

/// Divergência registrada entre itens aplicáveis do mesmo tópico.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeDivergence {
    pub topic: String,
    pub winning_id: String,
    pub winning_scope: KnowledgeScope,
    pub shadowed_ids: Vec<String>,
    /// Garantia explícita de S20.2: ordem de execução nunca é promovida a regra permanente.
    pub promoted_to_permanent: bool,
    pub detail: String,
}

/// Visão de revisão de um registro no catálogo (S20.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeReviewEntry {
    pub id: String,
    pub topic: String,
    pub scope: KnowledgeScope,
    pub origin: String,
    pub created_at: i64,
    pub project_id: Option<String>,
    pub expires_at: Option<i64>,
    pub reusable: bool,
    pub status: RecordStatus,
    pub expired: bool,
}

/// Resultado da resolução de validade e conflitos por escopo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidityResolution {
    /// Itens vencedores ativos no contexto efetivo (um por tópico normativo + temporários ativos).
    pub effective_items: Vec<KnowledgeItem>,
    /// Itens ativos que foram ofuscados por outro escopo no mesmo tópico.
    pub shadowed_items: Vec<KnowledgeItem>,
    /// Itens excluídos por status, expiração ou isolamento de escopo.
    pub excluded_items: Vec<ExcludedKnowledge>,
    /// Divergências explícitas encontradas durante a resolução.
    pub divergences: Vec<ScopeDivergence>,
}

/// Catálogo local de conhecimento com isolamento por escopo, retenção e revisão.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnowledgeRegistry {
    items: BTreeMap<String, KnowledgeItem>,
}

impl KnowledgeRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registra ou atualiza um item de conhecimento.
    pub fn upsert(&mut self, item: KnowledgeItem) {
        self.items.insert(item.id.clone(), item);
    }

    /// Consulta um item por ID.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&KnowledgeItem> {
        self.items.get(id)
    }

    /// Lista todos os itens para revisão com indicação de expiração em `now`.
    #[must_use]
    pub fn review(&self, now: i64) -> Vec<KnowledgeReviewEntry> {
        self.items
            .values()
            .map(|item| KnowledgeReviewEntry {
                id: item.id.clone(),
                topic: item.topic.clone(),
                scope: item.scope,
                origin: item.origin.clone(),
                created_at: item.created_at,
                project_id: item.project_id.clone(),
                expires_at: item.expires_at,
                reusable: item.reusable,
                status: item.status,
                expired: item.is_expired(now),
            })
            .collect()
    }

    /// Desativa um registro sem apagá-lo e devolve o contexto recalculado para `query`.
    pub fn disable_and_recalculate(
        &mut self,
        id: &str,
        query: &ValidityQuery,
    ) -> Option<ValidityResolution> {
        let item = self.items.get_mut(id)?;
        item.status = RecordStatus::Disabled;
        Some(self.resolve(query))
    }

    /// Reativa um registro desativado e devolve o contexto recalculado para `query`.
    pub fn enable_and_recalculate(
        &mut self,
        id: &str,
        query: &ValidityQuery,
    ) -> Option<ValidityResolution> {
        let item = self.items.get_mut(id)?;
        item.status = RecordStatus::Active;
        Some(self.resolve(query))
    }

    /// Remove um registro definitivamente e devolve o contexto recalculado para `query`.
    pub fn remove_and_recalculate(
        &mut self,
        id: &str,
        query: &ValidityQuery,
    ) -> Option<ValidityResolution> {
        self.items.remove(id)?;
        Some(self.resolve(query))
    }

    /// Calcula o contexto efetivo para `query`, isolando projetos, expiração e escopos,
    /// e resolvendo conflitos sem promover ordens de execução a regras permanentes.
    #[must_use]
    pub fn resolve(&self, query: &ValidityQuery) -> ValidityResolution {
        let mut applicable_by_topic: BTreeMap<String, Vec<&KnowledgeItem>> = BTreeMap::new();
        let mut active_temporary: Vec<KnowledgeItem> = Vec::new();
        let mut excluded_items = Vec::new();

        for item in self.items.values() {
            if let Some(reason) = check_exclusion(item, query) {
                excluded_items.push(ExcludedKnowledge {
                    id: item.id.clone(),
                    topic: item.topic.clone(),
                    scope: item.scope,
                    reason,
                });
                continue;
            }

            if item.scope == KnowledgeScope::Temporary {
                active_temporary.push(item.clone());
            } else {
                applicable_by_topic
                    .entry(item.topic.clone())
                    .or_default()
                    .push(item);
            }
        }

        let mut effective_items = Vec::new();
        let mut shadowed_items = Vec::new();
        let mut divergences = Vec::new();

        for (topic, mut candidates) in applicable_by_topic {
            candidates.sort_by(|a, b| {
                b.scope
                    .precedence()
                    .cmp(&a.scope.precedence())
                    .then_with(|| b.created_at.cmp(&a.created_at))
                    .then_with(|| a.id.cmp(&b.id))
            });

            let winner = candidates[0];
            effective_items.push(winner.clone());

            if candidates.len() > 1 {
                let mut shadowed_ids = Vec::new();
                for &loser in &candidates[1..] {
                    shadowed_ids.push(loser.id.clone());
                    shadowed_items.push(loser.clone());
                }
                let detail = if winner.scope == KnowledgeScope::Execution {
                    format!(
                        "Ordem de execução '{}' prevalece apenas nesta execução sobre [{}]; não promovida a regra permanente.",
                        winner.id,
                        shadowed_ids.join(", ")
                    )
                } else {
                    format!(
                        "Escopo {:?} ('{}') prevalece no tópico '{}' sobre [{}].",
                        winner.scope,
                        winner.id,
                        topic,
                        shadowed_ids.join(", ")
                    )
                };
                divergences.push(ScopeDivergence {
                    topic,
                    winning_id: winner.id.clone(),
                    winning_scope: winner.scope,
                    shadowed_ids,
                    promoted_to_permanent: false,
                    detail,
                });
            }
        }

        // Material temporário ativo do mesmo projeto entra sem sobrescrever regras permanentes.
        effective_items.extend(active_temporary);

        ValidityResolution {
            effective_items,
            shadowed_items,
            excluded_items,
            divergences,
        }
    }
}

fn check_exclusion(item: &KnowledgeItem, query: &ValidityQuery) -> Option<ValidityExclusionReason> {
    if item.status == RecordStatus::Disabled {
        return Some(ValidityExclusionReason::Disabled);
    }
    if item.is_expired(query.now) {
        return Some(ValidityExclusionReason::Expired);
    }

    match item.scope {
        KnowledgeScope::Global => None,
        KnowledgeScope::Project => {
            if item.project_id.as_deref() != query.project_id.as_deref()
                || item.project_id.is_none()
            {
                Some(ValidityExclusionReason::DifferentProject)
            } else {
                None
            }
        }
        KnowledgeScope::Feature => {
            if item.project_id.as_deref() != query.project_id.as_deref()
                || item.project_id.is_none()
            {
                return Some(ValidityExclusionReason::DifferentProject);
            }
            if item.feature_id.as_deref() != query.feature_id.as_deref()
                || item.feature_id.is_none()
            {
                return Some(ValidityExclusionReason::DifferentFeature);
            }
            None
        }
        KnowledgeScope::Execution => {
            if let Some(proj) = item.project_id.as_deref()
                && query.project_id.as_deref() != Some(proj)
            {
                return Some(ValidityExclusionReason::DifferentProject);
            }
            if item.execution_id.as_deref() != query.execution_id.as_deref()
                || item.execution_id.is_none()
            {
                return Some(ValidityExclusionReason::DifferentExecution);
            }
            None
        }
        KnowledgeScope::Temporary => {
            if item.project_id.as_deref() != query.project_id.as_deref()
                || item.project_id.is_none()
            {
                return Some(ValidityExclusionReason::DifferentProject);
            }
            if !item.reusable
                && item.execution_id.is_some()
                && item.execution_id.as_deref() != query.execution_id.as_deref()
            {
                return Some(ValidityExclusionReason::NotReusableAcrossExecutions);
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_two_projects_registry() -> KnowledgeRegistry {
        let mut reg = KnowledgeRegistry::new();

        reg.upsert(KnowledgeItem {
            id: "global-lang".into(),
            topic: "response-lang".into(),
            content: "Responder em PT-BR".into(),
            scope: KnowledgeScope::Global,
            origin: "user-settings".into(),
            created_at: 100,
            project_id: None,
            feature_id: None,
            execution_id: None,
            expires_at: None,
            reusable: true,
            status: RecordStatus::Active,
        });

        reg.upsert(KnowledgeItem {
            id: "proj-a-style".into(),
            topic: "code-style".into(),
            content: "Projeto A usa snake_case e REST".into(),
            scope: KnowledgeScope::Project,
            origin: "project-a/CONVENTIONS.md".into(),
            created_at: 200,
            project_id: Some("project-a".into()),
            feature_id: None,
            execution_id: None,
            expires_at: None,
            reusable: true,
            status: RecordStatus::Active,
        });

        reg.upsert(KnowledgeItem {
            id: "proj-b-style".into(),
            topic: "code-style".into(),
            content: "Projeto B usa camelCase e GraphQL".into(),
            scope: KnowledgeScope::Project,
            origin: "project-b/CONVENTIONS.md".into(),
            created_at: 200,
            project_id: Some("project-b".into()),
            feature_id: None,
            execution_id: None,
            expires_at: None,
            reusable: true,
            status: RecordStatus::Active,
        });

        reg.upsert(KnowledgeItem {
            id: "proj-a-temp-log".into(),
            topic: "debug-log".into(),
            content: "Log temporário de erro 502 no projeto A".into(),
            scope: KnowledgeScope::Temporary,
            origin: "runtime-capture".into(),
            created_at: 500,
            project_id: Some("project-a".into()),
            feature_id: None,
            execution_id: None,
            expires_at: Some(1_000),
            reusable: false,
            status: RecordStatus::Active,
        });

        reg
    }

    #[test]
    fn cps20_isolates_projects_and_expires_temporary_logs() {
        let reg = fixture_two_projects_registry();

        // Em Projeto A antes de expirar: vê regra global, convenção de A e log temporário de A; não vê B.
        let res_a_before = reg.resolve(&ValidityQuery {
            project_id: Some("project-a".into()),
            now: 700,
            ..Default::default()
        });
        let ids_a_before: Vec<&str> = res_a_before
            .effective_items
            .iter()
            .map(|i| i.id.as_str())
            .collect();
        assert!(ids_a_before.contains(&"global-lang"));
        assert!(ids_a_before.contains(&"proj-a-style"));
        assert!(ids_a_before.contains(&"proj-a-temp-log"));
        assert!(!ids_a_before.contains(&"proj-b-style"));

        // Em Projeto B antes de expirar: convenção oposta de B, e log temporário de A NÃO aparece.
        let res_b = reg.resolve(&ValidityQuery {
            project_id: Some("project-b".into()),
            now: 700,
            ..Default::default()
        });
        let ids_b: Vec<&str> = res_b
            .effective_items
            .iter()
            .map(|i| i.id.as_str())
            .collect();
        assert!(ids_b.contains(&"global-lang"));
        assert!(ids_b.contains(&"proj-b-style"));
        assert!(!ids_b.contains(&"proj-a-style"));
        assert!(!ids_b.contains(&"proj-a-temp-log"));

        // Em Projeto A após expirar (now >= 1000): log temporário de A não aparece mais.
        let res_a_after = reg.resolve(&ValidityQuery {
            project_id: Some("project-a".into()),
            now: 1_000,
            ..Default::default()
        });
        assert!(
            !res_a_after
                .effective_items
                .iter()
                .any(|i| i.id == "proj-a-temp-log")
        );
        assert!(res_a_after.excluded_items.iter().any(|e| {
            e.id == "proj-a-temp-log" && e.reason == ValidityExclusionReason::Expired
        }));
    }

    #[test]
    fn cps20_disabling_or_removing_decision_recalculates_next_preview() {
        let mut reg = fixture_two_projects_registry();
        let query_a = ValidityQuery {
            project_id: Some("project-a".into()),
            now: 700,
            ..Default::default()
        };

        // Desativar decisão do projeto A retira imediatamente sua influência na próxima prévia.
        let after_disable = reg
            .disable_and_recalculate("proj-a-style", &query_a)
            .expect("record exists");
        assert!(
            !after_disable
                .effective_items
                .iter()
                .any(|i| i.id == "proj-a-style")
        );
        assert!(
            after_disable.excluded_items.iter().any(|e| {
                e.id == "proj-a-style" && e.reason == ValidityExclusionReason::Disabled
            })
        );

        // Revisão ainda mostra o item como desativado.
        let review = reg.review(700);
        assert!(
            review
                .iter()
                .any(|r| r.id == "proj-a-style" && r.status == RecordStatus::Disabled)
        );

        // Remover retira definitivamente do catálogo e recalcula.
        let after_remove = reg
            .remove_and_recalculate("proj-a-style", &query_a)
            .expect("record existed");
        assert!(reg.get("proj-a-style").is_none());
        assert!(
            !after_remove
                .effective_items
                .iter()
                .any(|i| i.id == "proj-a-style")
        );
    }

    #[test]
    fn execution_order_shows_divergence_without_promoting_to_permanent_rule() {
        let mut reg = fixture_two_projects_registry();
        reg.upsert(KnowledgeItem {
            id: "exec-1-override".into(),
            topic: "code-style".into(),
            content: "Nesta execução pontual, usar kebab-case no script temporário".into(),
            scope: KnowledgeScope::Execution,
            origin: "session-prompt".into(),
            created_at: 800,
            project_id: Some("project-a".into()),
            feature_id: None,
            execution_id: Some("exec-1".into()),
            expires_at: None,
            reusable: false,
            status: RecordStatus::Active,
        });

        // Na execução exec-1: ordem de execução vence com divergência explícita e sem promoção.
        let res_exec_1 = reg.resolve(&ValidityQuery {
            project_id: Some("project-a".into()),
            execution_id: Some("exec-1".into()),
            now: 850,
            ..Default::default()
        });
        assert!(
            res_exec_1
                .effective_items
                .iter()
                .any(|i| i.id == "exec-1-override")
        );
        assert_eq!(res_exec_1.divergences.len(), 1);
        assert!(!res_exec_1.divergences[0].promoted_to_permanent);
        assert_eq!(
            res_exec_1.divergences[0].winning_scope,
            KnowledgeScope::Execution
        );
        assert_eq!(
            res_exec_1.divergences[0].shadowed_ids,
            vec!["proj-a-style".to_string()]
        );

        // Na execução seguinte (exec-2): regra permanente do projeto A continua intacta.
        let res_exec_2 = reg.resolve(&ValidityQuery {
            project_id: Some("project-a".into()),
            execution_id: Some("exec-2".into()),
            now: 900,
            ..Default::default()
        });
        assert!(
            res_exec_2
                .effective_items
                .iter()
                .any(|i| i.id == "proj-a-style")
        );
        assert!(
            !res_exec_2
                .effective_items
                .iter()
                .any(|i| i.id == "exec-1-override")
        );
        assert!(!reg.get("exec-1-override").unwrap().scope.is_permanent());
    }
}
