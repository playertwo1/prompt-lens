//! S22 — Auditoria da documentação e memória.
//!
//! Executa auditoria estritamente somente leitura sobre documentação e registros de memória:
//! resolve caminhos e versões citadas, compara instruções vigentes com código e decisões
//! posteriores, agrupa duplicatas, aponta conflitos com duas origens, impacto e confiança,
//! propõe correção por item preservando registros históricos identificados e distingue falta de
//! acesso (`PermissionDenied`) de arquivo removido (`Missing`).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Estado de acesso de um caminho referenciado durante a auditoria.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PathAccessState {
    Available,
    PermissionDenied,
    Missing,
}

/// Nível de impacto de um achado de auditoria.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditImpact {
    High,
    Medium,
    Low,
}

/// Nível de confiança na detecção do achado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AuditConfidence {
    High,
    Medium,
    Low,
}

/// Origem rastreável de um documento, decisão ou fato de código.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FindingOrigin {
    pub id: String,
    pub path: String,
    pub revision: String,
}

/// Documento ou registro de memória submetido à auditoria somente leitura.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditDocument {
    pub id: String,
    pub path: String,
    pub revision: String,
    pub content: String,
    /// Caminhos citados dentro do documento.
    #[serde(default)]
    pub referenced_paths: Vec<String>,
    /// Versão citada pelo documento (ex.: `"0.3.0"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cited_version: Option<String>,
    /// Tópico lógico da instrução/decisão, quando aplicável.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    /// Timestamp da instrução/decisão para detectar superação por decisão posterior.
    #[serde(default)]
    pub timestamp: i64,
    /// Indica que o documento é um registro histórico identificado e deve ser preservado.
    #[serde(default)]
    pub is_historical: bool,
}

/// Fato vigente observado no código ou em uma decisão posterior canônica.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanonicalFact {
    pub id: String,
    pub path: String,
    pub revision: String,
    pub topic: String,
    pub expected_statement: String,
    pub timestamp: i64,
}

/// Fotografia somente leitura do conjunto a auditar.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditSnapshot {
    pub current_version: String,
    pub documents: Vec<AuditDocument>,
    pub path_states: BTreeMap<String, PathAccessState>,
    pub canonical_facts: Vec<CanonicalFact>,
}

/// Classificação detalhada de um achado de auditoria.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FindingKind {
    BrokenReference {
        referenced_path: String,
        access_state: PathAccessState,
    },
    VersionMismatch {
        cited_version: String,
        current_version: String,
    },
    DuplicateGroup {
        duplicate_ids: Vec<String>,
    },
    ObsoleteInstruction {
        topic: String,
        superseded_by_id: String,
    },
    Conflict {
        topic: String,
    },
}

/// Achado priorizado, rastreável e com proposta de correção não aplicada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditFinding {
    pub kind: FindingKind,
    pub origins: Vec<FindingOrigin>,
    pub impact: AuditImpact,
    pub confidence: AuditConfidence,
    pub summary: String,
    pub proposed_fix: String,
    /// Garantia de modo somente leitura: a auditoria nunca aplica alterações.
    pub applied: bool,
}

/// Relatório final da auditoria somente leitura.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditReport {
    pub read_only: bool,
    pub findings: Vec<AuditFinding>,
    /// IDs de documentos históricos identificados e preservados intactos.
    pub preserved_historical_ids: Vec<String>,
}

/// Executa a auditoria somente leitura sobre `snapshot`, retornando achados priorizados
/// e preservando documentos históricos identificados.
#[must_use]
pub fn audit_documentation(snapshot: &AuditSnapshot) -> AuditReport {
    let mut findings = Vec::new();
    let mut preserved_historical_ids = Vec::new();

    let mut active_docs: Vec<&AuditDocument> = Vec::new();
    for doc in &snapshot.documents {
        if doc.is_historical {
            preserved_historical_ids.push(doc.id.clone());
        } else {
            active_docs.push(doc);
        }
    }

    // 1. Resolução de caminhos citados (distinguindo Missing de PermissionDenied) e versões.
    for doc in &active_docs {
        let origin = FindingOrigin {
            id: doc.id.clone(),
            path: doc.path.clone(),
            revision: doc.revision.clone(),
        };

        for ref_path in &doc.referenced_paths {
            let state = snapshot
                .path_states
                .get(ref_path)
                .copied()
                .unwrap_or(PathAccessState::Missing);
            match state {
                PathAccessState::Available => {}
                PathAccessState::Missing => {
                    findings.push(AuditFinding {
                        kind: FindingKind::BrokenReference {
                            referenced_path: ref_path.clone(),
                            access_state: PathAccessState::Missing,
                        },
                        origins: vec![origin.clone()],
                        impact: AuditImpact::High,
                        confidence: AuditConfidence::High,
                        summary: format!(
                            "Referência quebrada em '{}': caminho '{}' não existe (arquivo removido).",
                            doc.path, ref_path
                        ),
                        proposed_fix: format!(
                            "Atualizar ou remover a referência para '{}' em '{}'.",
                            ref_path, doc.path
                        ),
                        applied: false,
                    });
                }
                PathAccessState::PermissionDenied => {
                    findings.push(AuditFinding {
                        kind: FindingKind::BrokenReference {
                            referenced_path: ref_path.clone(),
                            access_state: PathAccessState::PermissionDenied,
                        },
                        origins: vec![origin.clone()],
                        impact: AuditImpact::Medium,
                        confidence: AuditConfidence::High,
                        summary: format!(
                            "Acesso negado ao conferir referência '{}' citada em '{}' (não confundir com arquivo removido).",
                            ref_path, doc.path
                        ),
                        proposed_fix: format!(
                            "Conceder permissão de leitura para '{}' antes de decidir se a referência em '{}' está obsoleta.",
                            ref_path, doc.path
                        ),
                        applied: false,
                    });
                }
            }
        }

        if let Some(cited) = &doc.cited_version
            && cited != &snapshot.current_version
        {
            findings.push(AuditFinding {
                kind: FindingKind::VersionMismatch {
                    cited_version: cited.clone(),
                    current_version: snapshot.current_version.clone(),
                },
                origins: vec![origin],
                impact: AuditImpact::Medium,
                confidence: AuditConfidence::High,
                summary: format!(
                    "Versão divergente em '{}': cita '{}', mas a versão vigente é '{}'.",
                    doc.path, cited, snapshot.current_version
                ),
                proposed_fix: format!(
                    "Atualizar a versão citada em '{}' de '{}' para '{}' ou marcar o registro como histórico.",
                    doc.path, cited, snapshot.current_version
                ),
                applied: false,
            });
        }
    }

    // 2. Agrupamento de duplicatas entre documentos ativos.
    let mut by_normalized_content: BTreeMap<String, Vec<&AuditDocument>> = BTreeMap::new();
    for doc in &active_docs {
        let norm = normalize_content(&doc.content);
        if !norm.is_empty() {
            by_normalized_content.entry(norm).or_default().push(doc);
        }
    }
    for group in by_normalized_content.into_values() {
        if group.len() >= 2 {
            let duplicate_ids: Vec<String> = group.iter().map(|d| d.id.clone()).collect();
            let origins: Vec<FindingOrigin> = group
                .iter()
                .map(|d| FindingOrigin {
                    id: d.id.clone(),
                    path: d.path.clone(),
                    revision: d.revision.clone(),
                })
                .collect();
            let canonical_path = &group[0].path;
            findings.push(AuditFinding {
                kind: FindingKind::DuplicateGroup {
                    duplicate_ids: duplicate_ids.clone(),
                },
                origins,
                impact: AuditImpact::Low,
                confidence: AuditConfidence::High,
                summary: format!(
                    "Conteúdo duplicado encontrado em {} documentos: {}.",
                    duplicate_ids.len(),
                    duplicate_ids.join(", ")
                ),
                proposed_fix: format!(
                    "Consolidar o texto canônico em '{}' e substituir as cópias por referência explícita.",
                    canonical_path
                ),
                applied: false,
            });
        }
    }

    // 3. Comparação de instruções vigentes contra código/decisões canônicas posteriores.
    let facts_by_topic: HashMap<&str, &CanonicalFact> = snapshot
        .canonical_facts
        .iter()
        .map(|f| (f.topic.as_str(), f))
        .collect();

    for doc in &active_docs {
        let Some(topic) = doc.topic.as_deref() else {
            continue;
        };
        let Some(fact) = facts_by_topic.get(topic) else {
            continue;
        };
        if normalize_content(&doc.content) != normalize_content(&fact.expected_statement) {
            let doc_origin = FindingOrigin {
                id: doc.id.clone(),
                path: doc.path.clone(),
                revision: doc.revision.clone(),
            };
            let fact_origin = FindingOrigin {
                id: fact.id.clone(),
                path: fact.path.clone(),
                revision: fact.revision.clone(),
            };
            if fact.timestamp >= doc.timestamp {
                findings.push(AuditFinding {
                    kind: FindingKind::ObsoleteInstruction {
                        topic: topic.to_string(),
                        superseded_by_id: fact.id.clone(),
                    },
                    origins: vec![doc_origin, fact_origin],
                    impact: AuditImpact::High,
                    confidence: AuditConfidence::High,
                    summary: format!(
                        "Instrução em '{}' (tópico '{topic}') foi superada por '{}'.",
                        doc.path, fact.path
                    ),
                    proposed_fix: format!(
                        "Alinhar '{}' ao comportamento vigente em '{}': \"{}\".",
                        doc.path, fact.path, fact.expected_statement
                    ),
                    applied: false,
                });
            } else {
                findings.push(AuditFinding {
                    kind: FindingKind::Conflict {
                        topic: topic.to_string(),
                    },
                    origins: vec![doc_origin, fact_origin],
                    impact: AuditImpact::High,
                    confidence: AuditConfidence::Medium,
                    summary: format!(
                        "Conflito no tópico '{topic}' entre '{}' e '{}'.",
                        doc.path, fact.path
                    ),
                    proposed_fix: format!(
                        "Definir qual das duas origens ('{}' ou '{}') é a fonte de verdade para '{topic}'.",
                        doc.path, fact.path
                    ),
                    applied: false,
                });
            }
        }
    }

    // 4. Conflitos entre dois documentos ativos do mesmo tópico com instruções divergentes.
    let mut docs_by_topic: BTreeMap<&str, Vec<&AuditDocument>> = BTreeMap::new();
    for doc in &active_docs {
        if let Some(topic) = doc.topic.as_deref() {
            docs_by_topic.entry(topic).or_default().push(doc);
        }
    }
    for (topic, mut group) in docs_by_topic {
        if group.len() < 2 {
            continue;
        }
        group.sort_by(|a, b| a.timestamp.cmp(&b.timestamp).then_with(|| a.id.cmp(&b.id)));
        let oldest = group[0];
        let newest = group[group.len() - 1];
        if normalize_content(&oldest.content) != normalize_content(&newest.content) {
            findings.push(AuditFinding {
                kind: FindingKind::Conflict {
                    topic: topic.to_string(),
                },
                origins: vec![
                    FindingOrigin {
                        id: oldest.id.clone(),
                        path: oldest.path.clone(),
                        revision: oldest.revision.clone(),
                    },
                    FindingOrigin {
                        id: newest.id.clone(),
                        path: newest.path.clone(),
                        revision: newest.revision.clone(),
                    },
                ],
                impact: AuditImpact::High,
                confidence: AuditConfidence::High,
                summary: format!(
                    "Conflito no tópico '{topic}' entre '{}' e '{}'.",
                    oldest.path, newest.path
                ),
                proposed_fix: format!(
                    "Marcar '{}' como histórico ou atualizar seu conteúdo para refletir '{}'.",
                    oldest.path, newest.path
                ),
                applied: false,
            });
        }
    }

    // Ordenação por prioridade: maior impacto -> maior confiança -> resumo determinístico.
    findings.sort_by(|a, b| {
        a.impact
            .cmp(&b.impact)
            .then_with(|| a.confidence.cmp(&b.confidence))
            .then_with(|| a.summary.cmp(&b.summary))
    });

    AuditReport {
        read_only: true,
        findings,
        preserved_historical_ids,
    }
}

fn normalize_content(text: &str) -> String {
    text.split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn snapshot_tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(base: &Path, current: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in fs::read_dir(current).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    let rel = path
                        .strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.insert(rel, fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    #[test]
    fn cps22_flags_broken_ref_version_mismatch_duplicate_preserves_history_and_keeps_tree_untouched()
     {
        // Semeia árvore real temporária para comprovar que nada é alterado antes/depois.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("docs/historico")).unwrap();
        fs::write(
            root.join("docs/guia.md"),
            "Consulte src/removido.rs e versão 0.3.0.",
        )
        .unwrap();
        fs::write(root.join("docs/dup-a.md"), "Sempre validar payload JSON.").unwrap();
        fs::write(
            root.join("docs/dup-b.md"),
            "Sempre  validar   payload json.",
        )
        .unwrap();
        fs::write(
            root.join("docs/historico/adr-001.md"),
            "Decisão histórica da versão 0.1.0 referenciando src/legado.rs.",
        )
        .unwrap();

        let tree_before = snapshot_tree(root);

        let snapshot = AuditSnapshot {
            current_version: "0.4.1".into(),
            documents: vec![
                AuditDocument {
                    id: "doc-guia".into(),
                    path: "docs/guia.md".into(),
                    revision: "rev-200".into(),
                    content: fs::read_to_string(root.join("docs/guia.md")).unwrap(),
                    referenced_paths: vec!["src/removido.rs".into(), "secrets/restrito.md".into()],
                    cited_version: Some("0.3.0".into()),
                    topic: None,
                    timestamp: 100,
                    is_historical: false,
                },
                AuditDocument {
                    id: "doc-dup-a".into(),
                    path: "docs/dup-a.md".into(),
                    revision: "rev-200".into(),
                    content: fs::read_to_string(root.join("docs/dup-a.md")).unwrap(),
                    referenced_paths: vec![],
                    cited_version: None,
                    topic: None,
                    timestamp: 110,
                    is_historical: false,
                },
                AuditDocument {
                    id: "doc-dup-b".into(),
                    path: "docs/dup-b.md".into(),
                    revision: "rev-200".into(),
                    content: fs::read_to_string(root.join("docs/dup-b.md")).unwrap(),
                    referenced_paths: vec![],
                    cited_version: None,
                    topic: None,
                    timestamp: 120,
                    is_historical: false,
                },
                AuditDocument {
                    id: "doc-hist-001".into(),
                    path: "docs/historico/adr-001.md".into(),
                    revision: "rev-010".into(),
                    content: fs::read_to_string(root.join("docs/historico/adr-001.md")).unwrap(),
                    referenced_paths: vec!["src/legado.rs".into()],
                    cited_version: Some("0.1.0".into()),
                    topic: None,
                    timestamp: 10,
                    is_historical: true,
                },
            ],
            path_states: BTreeMap::from([
                ("src/removido.rs".to_string(), PathAccessState::Missing),
                (
                    "secrets/restrito.md".to_string(),
                    PathAccessState::PermissionDenied,
                ),
                ("src/legado.rs".to_string(), PathAccessState::Missing),
            ]),
            canonical_facts: vec![],
        };

        let report = audit_documentation(&snapshot);
        assert!(report.read_only);
        assert!(report.findings.iter().all(|f| !f.applied));

        // 1. Referência quebrada (Missing) apontada e distinta de PermissionDenied.
        assert!(report.findings.iter().any(|f| matches!(
            &f.kind,
            FindingKind::BrokenReference {
                referenced_path,
                access_state: PathAccessState::Missing
            } if referenced_path == "src/removido.rs"
        )));
        assert!(report.findings.iter().any(|f| matches!(
            &f.kind,
            FindingKind::BrokenReference {
                referenced_path,
                access_state: PathAccessState::PermissionDenied
            } if referenced_path == "secrets/restrito.md"
        )));

        // 2. Versão divergente apontada.
        assert!(report.findings.iter().any(|f| matches!(
            &f.kind,
            FindingKind::VersionMismatch {
                cited_version,
                current_version
            } if cited_version == "0.3.0" && current_version == "0.4.1"
        )));

        // 3. Duplicata agrupada.
        assert!(report.findings.iter().any(|f| matches!(
            &f.kind,
            FindingKind::DuplicateGroup { duplicate_ids }
                if duplicate_ids == &vec!["doc-dup-a".to_string(), "doc-dup-b".to_string()]
        )));

        // 4. Documento histórico preservado e não sinalizado como erro.
        assert_eq!(
            report.preserved_historical_ids,
            vec!["doc-hist-001".to_string()]
        );
        assert!(
            !report
                .findings
                .iter()
                .any(|f| f.origins.iter().any(|o| o.id == "doc-hist-001"))
        );

        // 5. Árvore em disco idêntica antes e depois.
        let tree_after = snapshot_tree(root);
        assert_eq!(tree_before, tree_after);
    }

    #[test]
    fn detects_obsolete_instruction_and_two_origin_conflict_with_impact_and_confidence() {
        let snapshot = AuditSnapshot {
            current_version: "0.4.1".into(),
            documents: vec![
                AuditDocument {
                    id: "instr-old".into(),
                    path: "docs/deploy.md".into(),
                    revision: "rev-100".into(),
                    content: "Usar porta 8080".into(),
                    referenced_paths: vec![],
                    cited_version: None,
                    topic: Some("server-port".into()),
                    timestamp: 100,
                    is_historical: false,
                },
                AuditDocument {
                    id: "instr-new".into(),
                    path: "docs/ops.md".into(),
                    revision: "rev-150".into(),
                    content: "Usar porta 9090".into(),
                    referenced_paths: vec![],
                    cited_version: None,
                    topic: Some("server-port".into()),
                    timestamp: 200,
                    is_historical: false,
                },
            ],
            path_states: BTreeMap::new(),
            canonical_facts: vec![CanonicalFact {
                id: "code-port".into(),
                path: "src/server.rs".into(),
                revision: "rev-200".into(),
                topic: "server-port".into(),
                expected_statement: "Usar porta 9090".into(),
                timestamp: 300,
            }],
        };

        let report = audit_documentation(&snapshot);

        // Instrução antiga superada pelo código com duas origens.
        let obsolete = report
            .findings
            .iter()
            .find(|f| matches!(&f.kind, FindingKind::ObsoleteInstruction { topic, .. } if topic == "server-port"))
            .expect("obsolete instruction finding");
        assert_eq!(obsolete.origins.len(), 2);
        assert_eq!(obsolete.impact, AuditImpact::High);
        assert_eq!(obsolete.confidence, AuditConfidence::High);
        assert!(!obsolete.proposed_fix.is_empty());

        // Conflito entre os dois documentos com duas origens.
        let conflict = report
            .findings
            .iter()
            .find(|f| matches!(&f.kind, FindingKind::Conflict { topic } if topic == "server-port"))
            .expect("conflict finding");
        assert_eq!(conflict.origins.len(), 2);
        assert_eq!(conflict.impact, AuditImpact::High);
    }
}
