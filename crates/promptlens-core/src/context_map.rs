//! S19 — Mapa de contexto por tarefa.
//!
//! Indexa fontes lógicas de um projeto (regras, decisões, código, testes, roadmap e evidências)
//! com caminho, revisão e disponibilidade, selecionando o subconjunto mínimo por tarefa e
//! dependência sem mover arquivos nem expor conteúdo em cache quando falta permissão.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// Categoria lógica de uma fonte no mapa de contexto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    Rule,
    Decision,
    Code,
    Test,
    Roadmap,
    Evidence,
}

/// Estado de disponibilidade de uma fonte indexada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceAvailability {
    Available,
    PermissionDenied,
    Missing,
}

/// Registro lógico de uma fonte no mapa de contexto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSource {
    pub id: String,
    pub kind: SourceKind,
    pub path: String,
    pub revision: String,
    pub availability: SourceAvailability,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// IDs das fontes das quais esta fonte depende ou que ela cobre/verifica.
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// Tamanho lógico em bytes (usado para comparar seleção vs. contexto integral).
    #[serde(default)]
    pub size_bytes: usize,
    /// Grupo de conflito opcional (ex.: mesmo tópico de regra/decisão com diretrizes opostas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_group: Option<String>,
    /// Conteúdo em cache opcional. Nunca deve ser exposto quando `availability != Available`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_content: Option<String>,
}

impl ContextSource {
    /// Cria uma fonte disponível com os campos mínimos obrigatórios.
    #[must_use]
    pub fn available(
        id: impl Into<String>,
        kind: SourceKind,
        path: impl Into<String>,
        revision: impl Into<String>,
        size_bytes: usize,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            path: path.into(),
            revision: revision.into(),
            availability: SourceAvailability::Available,
            summary: String::new(),
            tags: Vec::new(),
            dependencies: Vec::new(),
            size_bytes,
            conflict_group: None,
            cached_content: None,
        }
    }
}

/// Motivo explícito pelo qual uma fonte entrou na seleção.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum InclusionReason {
    DirectTaskMatch { matched_term: String },
    ExplicitTarget,
    DependencyOf { source_id: String },
    CoversSelectedSource { source_id: String },
    ManualInclude,
}

/// Motivo explícito pelo qual uma fonte ficou de fora da seleção.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ExclusionReason {
    UnrelatedToTask,
    ManualExclude,
    Unavailable { availability: SourceAvailability },
}

/// Fonte incluída na seleção final (sempre com `availability == Available`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedSource {
    pub id: String,
    pub kind: SourceKind,
    pub path: String,
    pub revision: String,
    pub size_bytes: usize,
    pub reasons: Vec<InclusionReason>,
    /// Conteúdo seguro: somente preenchido quando a fonte está `Available`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// Fonte excluída da seleção, com justificativa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedSource {
    pub id: String,
    pub path: String,
    pub reason: ExclusionReason,
}

/// Lacuna de acesso detectada para uma fonte relevante sem permissão ou ausente.
///
/// Nunca contém `cached_content`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessGap {
    pub source_id: String,
    pub path: String,
    pub revision: String,
    pub availability: SourceAvailability,
    pub reasons: Vec<InclusionReason>,
    pub message: String,
}

/// Conflito sinalizado entre duas ou mais fontes selecionadas do mesmo grupo lógico.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceConflict {
    pub conflict_group: String,
    pub source_ids: Vec<String>,
    pub paths: Vec<String>,
    pub detail: String,
}

/// Medição de tamanho da seleção frente ao contexto integral indexado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSizeMetrics {
    pub selected_count: usize,
    pub total_indexed_count: usize,
    pub selected_bytes: usize,
    pub full_context_bytes: usize,
    pub saved_bytes: usize,
    /// Fração economizada em `[0.0, 1.0]`.
    pub reduction_ratio: f64,
}

/// Comparação da seleção automática com uma referência manual (S19.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualReferenceComparison {
    pub matched_ids: Vec<String>,
    pub missing_ids: Vec<String>,
    pub extra_ids: Vec<String>,
    pub precision: f64,
    pub recall: f64,
    pub exact_match: bool,
}

/// Pedido de seleção de contexto por tarefa, com ajustes manuais opcionais.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskSelectionRequest {
    /// Termos livres da tarefa (ex.: `["login", "auth"]`).
    #[serde(default)]
    pub task_terms: Vec<String>,
    /// IDs explícitos de fontes iniciais da tarefa.
    #[serde(default)]
    pub target_ids: Vec<String>,
    /// Fontes adicionadas manualmente pelo usuário.
    #[serde(default)]
    pub manual_includes: Vec<String>,
    /// Fontes removidas manualmente pelo usuário.
    #[serde(default)]
    pub manual_excludes: Vec<String>,
}

/// Resultado completo da seleção de contexto por tarefa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextSelection {
    pub selected: Vec<SelectedSource>,
    pub excluded: Vec<ExcludedSource>,
    pub access_gaps: Vec<AccessGap>,
    pub conflicts: Vec<SourceConflict>,
    pub metrics: ContextSizeMetrics,
}

/// Mapa lógico de fontes do projeto, editável sem mover arquivos em disco.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextMap {
    sources: BTreeMap<String, ContextSource>,
}

impl ContextMap {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Indexa ou atualiza uma fonte no mapa lógico.
    pub fn upsert(&mut self, source: ContextSource) {
        self.sources.insert(source.id.clone(), source);
    }

    /// Remove uma fonte do índice lógico.
    pub fn remove(&mut self, id: &str) -> Option<ContextSource> {
        self.sources.remove(id)
    }

    /// Consulta uma fonte indexada pelo ID.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&ContextSource> {
        self.sources.get(id)
    }

    /// Atualiza a disponibilidade de uma fonte existente (ex.: revogação de permissão).
    pub fn set_availability(&mut self, id: &str, availability: SourceAvailability) -> bool {
        if let Some(src) = self.sources.get_mut(id) {
            src.availability = availability;
            true
        } else {
            false
        }
    }

    /// Lista todas as fontes indexadas em ordem determinística por ID.
    #[must_use]
    pub fn sources(&self) -> Vec<&ContextSource> {
        self.sources.values().collect()
    }

    /// Seleciona fontes por tarefa e dependências (diretas e de cobertura de testes/regras),
    /// aplicando inclusões/exclusões manuais, sinalizando lacunas de acesso sem expor cache
    /// e detectando conflitos entre fontes selecionadas.
    #[must_use]
    pub fn select(&self, req: &TaskSelectionRequest) -> ContextSelection {
        let manual_excludes: HashSet<&str> =
            req.manual_excludes.iter().map(String::as_str).collect();
        let manual_includes: HashSet<&str> =
            req.manual_includes.iter().map(String::as_str).collect();
        let target_ids: HashSet<&str> = req.target_ids.iter().map(String::as_str).collect();
        let normalized_terms: Vec<String> = req
            .task_terms
            .iter()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();

        // Índice reverso: alvo -> fontes de teste/regra/decisão/evidência que dependem desse alvo.
        let mut reverse_dependents: HashMap<&str, Vec<&str>> = HashMap::new();
        for src in self.sources.values() {
            for dep in &src.dependencies {
                reverse_dependents
                    .entry(dep.as_str())
                    .or_default()
                    .push(src.id.as_str());
            }
        }

        let mut reasons_by_id: BTreeMap<String, Vec<InclusionReason>> = BTreeMap::new();
        let mut queue: VecDeque<String> = VecDeque::new();

        // 1. Sementes iniciais: alvos explícitos, inclusões manuais e casamento por termos da tarefa.
        for src in self.sources.values() {
            if manual_excludes.contains(src.id.as_str()) {
                continue;
            }
            if manual_includes.contains(src.id.as_str()) {
                push_reason(&mut reasons_by_id, &src.id, InclusionReason::ManualInclude);
                queue.push_back(src.id.clone());
            }
            if target_ids.contains(src.id.as_str()) {
                push_reason(&mut reasons_by_id, &src.id, InclusionReason::ExplicitTarget);
                queue.push_back(src.id.clone());
            }
            for term in &normalized_terms {
                if source_matches_term(src, term) {
                    push_reason(
                        &mut reasons_by_id,
                        &src.id,
                        InclusionReason::DirectTaskMatch {
                            matched_term: term.clone(),
                        },
                    );
                    queue.push_back(src.id.clone());
                    break;
                }
            }
        }

        // 2. Expansão transitiva por dependências diretas e testes/regras que cobrem as fontes selecionadas.
        let mut visited: HashSet<String> = HashSet::new();
        while let Some(current_id) = queue.pop_front() {
            if !visited.insert(current_id.clone()) {
                continue;
            }
            let Some(current) = self.sources.get(&current_id) else {
                continue;
            };

            // Dependências declaradas pela fonte atual.
            for dep_id in &current.dependencies {
                if manual_excludes.contains(dep_id.as_str()) || !self.sources.contains_key(dep_id) {
                    continue;
                }
                push_reason(
                    &mut reasons_by_id,
                    dep_id,
                    InclusionReason::DependencyOf {
                        source_id: current_id.clone(),
                    },
                );
                if !visited.contains(dep_id) {
                    queue.push_back(dep_id.clone());
                }
            }

            // Fontes de teste/regra/decisão/evidência que declaram dependência na fonte atual.
            if let Some(dependents) = reverse_dependents.get(current_id.as_str()) {
                for &dep_id in dependents {
                    if manual_excludes.contains(dep_id) {
                        continue;
                    }
                    let Some(dep_src) = self.sources.get(dep_id) else {
                        continue;
                    };
                    if matches!(
                        dep_src.kind,
                        SourceKind::Test
                            | SourceKind::Rule
                            | SourceKind::Decision
                            | SourceKind::Evidence
                    ) {
                        push_reason(
                            &mut reasons_by_id,
                            dep_id,
                            InclusionReason::CoversSelectedSource {
                                source_id: current_id.clone(),
                            },
                        );
                        if !visited.contains(dep_id) {
                            queue.push_back(dep_id.to_string());
                        }
                    }
                }
            }
        }

        let mut selected = Vec::new();
        let mut excluded = Vec::new();
        let mut access_gaps = Vec::new();

        for src in self.sources.values() {
            if manual_excludes.contains(src.id.as_str()) {
                excluded.push(ExcludedSource {
                    id: src.id.clone(),
                    path: src.path.clone(),
                    reason: ExclusionReason::ManualExclude,
                });
                continue;
            }

            let Some(reasons) = reasons_by_id.remove(&src.id) else {
                excluded.push(ExcludedSource {
                    id: src.id.clone(),
                    path: src.path.clone(),
                    reason: ExclusionReason::UnrelatedToTask,
                });
                continue;
            };

            match src.availability {
                SourceAvailability::Available => {
                    selected.push(SelectedSource {
                        id: src.id.clone(),
                        kind: src.kind,
                        path: src.path.clone(),
                        revision: src.revision.clone(),
                        size_bytes: src.size_bytes,
                        reasons,
                        content: src.cached_content.clone(),
                    });
                }
                unavailable @ (SourceAvailability::PermissionDenied
                | SourceAvailability::Missing) => {
                    let message = match unavailable {
                        SourceAvailability::PermissionDenied => format!(
                            "Sem permissão para ler '{}' (revisão {}); conteúdo em cache omitido.",
                            src.path, src.revision
                        ),
                        SourceAvailability::Missing => format!(
                            "Fonte '{}' (revisão {}) ausente; conteúdo em cache omitido.",
                            src.path, src.revision
                        ),
                        SourceAvailability::Available => unreachable!(),
                    };
                    access_gaps.push(AccessGap {
                        source_id: src.id.clone(),
                        path: src.path.clone(),
                        revision: src.revision.clone(),
                        availability: unavailable,
                        reasons,
                        message,
                    });
                    excluded.push(ExcludedSource {
                        id: src.id.clone(),
                        path: src.path.clone(),
                        reason: ExclusionReason::Unavailable {
                            availability: unavailable,
                        },
                    });
                }
            }
        }

        // 3. Sinalização de conflitos entre fontes selecionadas no mesmo conflict_group.
        let mut by_group: BTreeMap<String, Vec<&ContextSource>> = BTreeMap::new();
        for item in &selected {
            if let Some(src) = self.sources.get(&item.id)
                && let Some(group) = &src.conflict_group
                && !group.trim().is_empty()
            {
                by_group.entry(group.clone()).or_default().push(src);
            }
        }

        let mut conflicts = Vec::new();
        for (group, group_sources) in by_group {
            if group_sources.len() >= 2 {
                let source_ids: Vec<String> = group_sources.iter().map(|s| s.id.clone()).collect();
                let paths: Vec<String> = group_sources.iter().map(|s| s.path.clone()).collect();
                conflicts.push(SourceConflict {
                    conflict_group: group.clone(),
                    source_ids: source_ids.clone(),
                    paths,
                    detail: format!(
                        "Conflito no grupo '{group}' entre {} fontes: {}",
                        source_ids.len(),
                        source_ids.join(", ")
                    ),
                });
            }
        }

        // 4. Medição de tamanho frente ao contexto integral.
        let full_context_bytes: usize = self.sources.values().map(|s| s.size_bytes).sum();
        let selected_bytes: usize = selected.iter().map(|s| s.size_bytes).sum();
        let saved_bytes = full_context_bytes.saturating_sub(selected_bytes);
        let reduction_ratio = if full_context_bytes == 0 {
            0.0
        } else {
            saved_bytes as f64 / full_context_bytes as f64
        };

        let metrics = ContextSizeMetrics {
            selected_count: selected.len(),
            total_indexed_count: self.sources.len(),
            selected_bytes,
            full_context_bytes,
            saved_bytes,
            reduction_ratio,
        };

        ContextSelection {
            selected,
            excluded,
            access_gaps,
            conflicts,
            metrics,
        }
    }
}

/// Compara a seleção obtida com uma lista de IDs de referência manual (S19.3).
#[must_use]
pub fn compare_with_manual_reference(
    selection: &ContextSelection,
    expected_ids: &[&str],
) -> ManualReferenceComparison {
    let selected_set: BTreeSet<&str> = selection.selected.iter().map(|s| s.id.as_str()).collect();
    let expected_set: BTreeSet<&str> = expected_ids.iter().copied().collect();

    let matched_ids: Vec<String> = selected_set
        .intersection(&expected_set)
        .map(|s| (*s).to_string())
        .collect();
    let missing_ids: Vec<String> = expected_set
        .difference(&selected_set)
        .map(|s| (*s).to_string())
        .collect();
    let extra_ids: Vec<String> = selected_set
        .difference(&expected_set)
        .map(|s| (*s).to_string())
        .collect();

    let precision = if selected_set.is_empty() {
        if expected_set.is_empty() { 1.0 } else { 0.0 }
    } else {
        matched_ids.len() as f64 / selected_set.len() as f64
    };
    let recall = if expected_set.is_empty() {
        1.0
    } else {
        matched_ids.len() as f64 / expected_set.len() as f64
    };
    let exact_match = missing_ids.is_empty() && extra_ids.is_empty();

    ManualReferenceComparison {
        matched_ids,
        missing_ids,
        extra_ids,
        precision,
        recall,
        exact_match,
    }
}

fn push_reason(
    map: &mut BTreeMap<String, Vec<InclusionReason>>,
    id: &str,
    reason: InclusionReason,
) {
    let entry = map.entry(id.to_string()).or_default();
    if !entry.contains(&reason) {
        entry.push(reason);
    }
}

fn source_matches_term(src: &ContextSource, term: &str) -> bool {
    src.id.to_lowercase().contains(term)
        || src.path.to_lowercase().contains(term)
        || src.summary.to_lowercase().contains(term)
        || src.tags.iter().any(|tag| tag.to_lowercase().contains(term))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_login_project_map() -> ContextMap {
        let mut map = ContextMap::new();

        let mut login = ContextSource::available(
            "auth-login",
            SourceKind::Code,
            "src/auth/login.rs",
            "rev-101",
            1_200,
        );
        login.summary = "Fluxo de login e validação de credenciais".into();
        login.tags = vec!["login".into(), "auth".into()];
        login.cached_content = Some("pub fn login() -> bool { true }".into());
        map.upsert(login);

        let mut shared_test = ContextSource::available(
            "shared-auth-test",
            SourceKind::Test,
            "tests/shared/auth_login_test.rs",
            "rev-101",
            800,
        );
        shared_test.summary = "Teste compartilhado de autenticação".into();
        shared_test.dependencies = vec!["auth-login".into()];
        shared_test.cached_content = Some("SECRET_CACHED_TEST_BODY_MUST_NOT_LEAK".into());
        map.upsert(shared_test);

        let mut payment = ContextSource::available(
            "billing-payment",
            SourceKind::Code,
            "src/billing/payment.rs",
            "rev-101",
            4_000,
        );
        payment.summary = "Processamento de cobrança e cartão".into();
        payment.tags = vec!["payment".into(), "billing".into()];
        payment.cached_content = Some("pub fn charge() {}".into());
        map.upsert(payment);

        map
    }

    #[test]
    fn cps19_login_includes_login_and_shared_test_and_excludes_unrelated_payment() {
        let map = fixture_login_project_map();
        let selection = map.select(&TaskSelectionRequest {
            task_terms: vec!["login".into()],
            ..Default::default()
        });

        let selected_ids: Vec<&str> = selection.selected.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(selected_ids, vec!["auth-login", "shared-auth-test"]);
        assert!(selection.access_gaps.is_empty());

        assert!(selection.excluded.iter().any(|e| {
            e.id == "billing-payment" && e.reason == ExclusionReason::UnrelatedToTask
        }));

        let test_entry = selection
            .selected
            .iter()
            .find(|s| s.id == "shared-auth-test")
            .unwrap();
        assert!(
            test_entry
                .reasons
                .contains(&InclusionReason::CoversSelectedSource {
                    source_id: "auth-login".into(),
                })
        );

        // Tamanho reduzido frente ao contexto integral (2000 / 6000 bytes).
        assert_eq!(selection.metrics.selected_bytes, 2_000);
        assert_eq!(selection.metrics.full_context_bytes, 6_000);
        assert_eq!(selection.metrics.saved_bytes, 4_000);
        assert!((selection.metrics.reduction_ratio - (4_000.0 / 6_000.0)).abs() < 1e-6);

        // Comparação exata com referência manual (S19.3).
        let cmp = compare_with_manual_reference(&selection, &["auth-login", "shared-auth-test"]);
        assert!(cmp.exact_match);
        assert_eq!(cmp.precision, 1.0);
        assert_eq!(cmp.recall, 1.0);
    }

    #[test]
    fn cps19_revoking_test_permission_signals_gap_without_exposing_cached_content() {
        let mut map = fixture_login_project_map();
        assert!(map.set_availability("shared-auth-test", SourceAvailability::PermissionDenied));

        let selection = map.select(&TaskSelectionRequest {
            task_terms: vec!["login".into()],
            ..Default::default()
        });

        let selected_ids: Vec<&str> = selection.selected.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(selected_ids, vec!["auth-login"]);

        assert_eq!(selection.access_gaps.len(), 1);
        let gap = &selection.access_gaps[0];
        assert_eq!(gap.source_id, "shared-auth-test");
        assert_eq!(gap.path, "tests/shared/auth_login_test.rs");
        assert_eq!(gap.availability, SourceAvailability::PermissionDenied);

        // Nenhuma saída serializada da seleção pode vazar o conteúdo em cache da fonte sem permissão.
        let serialized = serde_json::to_string(&selection).unwrap();
        assert!(!serialized.contains("SECRET_CACHED_TEST_BODY_MUST_NOT_LEAK"));
    }

    #[test]
    fn manual_overrides_and_conflict_signaling_work_deterministically() {
        let mut map = fixture_login_project_map();

        let mut rule_old = ContextSource::available(
            "rule-auth-v1",
            SourceKind::Rule,
            "docs/rules/auth-v1.md",
            "rev-050",
            300,
        );
        rule_old.dependencies = vec!["auth-login".into()];
        rule_old.conflict_group = Some("auth-token-policy".into());
        map.upsert(rule_old);

        let mut rule_new = ContextSource::available(
            "decision-auth-v2",
            SourceKind::Decision,
            "docs/adr/002-auth.md",
            "rev-101",
            350,
        );
        rule_new.dependencies = vec!["auth-login".into()];
        rule_new.conflict_group = Some("auth-token-policy".into());
        map.upsert(rule_new);

        let selection = map.select(&TaskSelectionRequest {
            task_terms: vec!["login".into()],
            manual_includes: vec!["billing-payment".into()],
            manual_excludes: vec!["shared-auth-test".into()],
            ..Default::default()
        });

        let selected_ids: Vec<&str> = selection.selected.iter().map(|s| s.id.as_str()).collect();
        assert!(selected_ids.contains(&"billing-payment"));
        assert!(!selected_ids.contains(&"shared-auth-test"));
        assert!(
            selection.excluded.iter().any(|e| {
                e.id == "shared-auth-test" && e.reason == ExclusionReason::ManualExclude
            })
        );

        assert_eq!(selection.conflicts.len(), 1);
        assert_eq!(selection.conflicts[0].conflict_group, "auth-token-policy");
        assert_eq!(
            selection.conflicts[0].source_ids,
            vec!["decision-auth-v2".to_string(), "rule-auth-v1".to_string()]
        );
    }
}
