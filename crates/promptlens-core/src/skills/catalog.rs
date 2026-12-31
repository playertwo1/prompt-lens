//! Skills do aplicativo e importadas. Importar guarda só o texto: scripts e ferramentas citados nunca
//! são baixados nem executados, e a skill que depende deles fica inativa.

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::LazyLock;

use globset::{Glob, GlobSet, GlobSetBuilder};
use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::{DecodeError, dashed, versioned};
use crate::i18n::Lang;
use crate::remote::sha256;
use crate::storage::{backup_corrupt_file, write_text_atomic};

/// Id do roteiro Questionário.
pub const QUESTIONNAIRE: &str = "questionario";
/// Id do roteiro Grill Me.
pub const GRILL_ME: &str = "grill-me";
/// Id do roteiro Brainstorm.
pub const BRAINSTORM: &str = "brainstorm";
/// Id do roteiro Avaliar ideia (S11).
pub const ASSESS: &str = "avaliar-ideia";
/// Id do roteiro Investigar bug (S14).
pub const INVESTIGATE_BUG: &str = "investigar-bug";
/// Id do roteiro Planejar.
pub const PLAN: &str = "planejar";
/// Id do roteiro Revisar prompt.
pub const REVIEW: &str = "revisar-prompt";
/// Id do roteiro Revisar qualidade (S13).
pub const QUALITY_REVIEW: &str = "revisar-qualidade";
/// Nome do arquivo de skills importadas.
pub const FILE_NAME: &str = "skills.json";
/// Limite máximo de armazenamento das instruções de uma skill importada.
/// Skills acima da janela segura do modelo são divididas/condensadas no envio em vez de recusadas.
pub const MAX_CHARS: usize = 1_000_000;

const FILE_SCHEMA: u32 = 1;

/// Grupo da skill no catálogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillGroup {
    Discovery,
    Production,
    Imported,
}

/// De onde a skill veio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillOrigin {
    BuiltIn,
    Imported,
}

/// O que a skill recebe e devolve. Nenhuma dá acesso a ferramentas, arquivos ou rede.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillCapability {
    AsksQuestions,
    WritesDocument,
    GuidesChat,
}

/// Motivo para uma skill importada ficar inativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillBlock {
    NeedsTools,
    HasScripts,
    TooLarge,
}

/// 16 primeiros hex do SHA-256 do texto das instruções em UTF-8 com quebras LF.
pub fn skill_digest(instructions: &str) -> String {
    let text = instructions.replace("\r\n", "\n").replace('\r', "\n");
    let mut hex = sha256::hex(&sha256::digest(text.as_bytes()));
    hex.truncate(16);
    hex
}

/// Identificador, versão e resumo do conteúdo de uma skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillRef {
    pub id: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

/// Aviso explícito: metadados de ferramentas e disponibilidade nunca concedem permissões.
pub const TOOL_METADATA_DISCLAIMER_PT: &str = "Metadados de ferramentas e disponibilidade são apenas informativos e nunca concedem permissões.";
/// Aviso explícito (EN): metadados de ferramentas e disponibilidade nunca concedem permissões.
pub const TOOL_METADATA_DISCLAIMER_EN: &str =
    "Tool and availability metadata are informational only and never grant permissions.";

fn default_true() -> bool {
    true
}

/// Controle de disponibilidade e forma de ativação de uma skill (C3.2).
/// Metadados de ferramentas e disponibilidade **nunca** concedem permissões.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillAvailability {
    /// Visível no menu de seleção manual para a pessoa.
    #[serde(default = "default_true")]
    pub user_invocable: bool,
    /// Elegível para seleção automática/assistida pelo modelo.
    #[serde(default = "default_true")]
    pub model_selectable: bool,
    /// Marcada para pré-carga explícita por um agente (não executa automaticamente).
    #[serde(default)]
    pub agent_preload: bool,
    /// Escopos permitidos (vazio = qualquer escopo).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// Destinos permitidos, ex.: `claude-code`, `codex`, `antigravity`, `android` (vazio = qualquer).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<String>,
    /// Padrões glob de caminho; reaproveita `globset` como `context::instructions`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path_patterns: Vec<String>,
}

impl Default for SkillAvailability {
    fn default() -> Self {
        Self {
            user_invocable: true,
            model_selectable: true,
            agent_preload: false,
            scopes: Vec::new(),
            targets: Vec::new(),
            path_patterns: Vec::new(),
        }
    }
}

/// Forma de uso exigida antes de selecionar uma skill (C3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillInvocationKind {
    UserMenu,
    ModelAuto,
    AgentPreload,
}

/// Filtro contextual aplicado antes da seleção/ranqueamento (C3.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillContextFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invocation: Option<SkillInvocationKind>,
}

/// Motivo explícito de exclusão na etapa de filtro contextual (C3.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextExclusionReason {
    TooLarge,
    NotUserInvocable,
    NotModelSelectable,
    NotAgentPreload,
    ScopeMismatch { expected: Vec<String> },
    TargetMismatch { expected: Vec<String> },
    PathMismatch { expected: Vec<String> },
}

impl ContextExclusionReason {
    pub fn describe(&self, lang: Lang) -> String {
        let pt = lang == Lang::PtBr;
        match self {
            Self::TooLarge => {
                if pt {
                    "skill excede o limite de tamanho".into()
                } else {
                    "skill exceeds size limit".into()
                }
            }
            Self::NotUserInvocable => {
                if pt {
                    "não está disponível no menu do usuário".into()
                } else {
                    "not available in the user menu".into()
                }
            }
            Self::NotModelSelectable => {
                if pt {
                    "não está habilitada para seleção automática pelo modelo".into()
                } else {
                    "not enabled for automatic model selection".into()
                }
            }
            Self::NotAgentPreload => {
                if pt {
                    "não está marcada para pré-carga por agente".into()
                } else {
                    "not marked for agent preload".into()
                }
            }
            Self::ScopeMismatch { expected } => {
                if pt {
                    format!("escopo incompatível (esperado: {})", expected.join(", "))
                } else {
                    format!("scope mismatch (expected: {})", expected.join(", "))
                }
            }
            Self::TargetMismatch { expected } => {
                if pt {
                    format!("destino incompatível (esperado: {})", expected.join(", "))
                } else {
                    format!("target mismatch (expected: {})", expected.join(", "))
                }
            }
            Self::PathMismatch { expected } => {
                if pt {
                    format!(
                        "nenhum caminho ativo corresponde a: {}",
                        expected.join(", ")
                    )
                } else {
                    format!("no active path matches: {}", expected.join(", "))
                }
            }
        }
    }
}

/// Referência ou exemplo textual opcional incluído sob demanda dentro do orçamento (C3.5).
/// Apenas texto local: nunca busca links externos, nunca segue caminhos fora da raiz e nunca executa scripts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillReference {
    pub id: String,
    pub label: String,
    pub content: String,
    #[serde(default)]
    pub is_example: bool,
}

/// Resultado da seleção de referências/exemplos sob demanda dentro do orçamento (C3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceSelection<'a> {
    pub included: Vec<&'a SkillReference>,
    pub omitted_for_budget: Vec<String>,
    pub missing_ids: Vec<String>,
    pub used_chars: usize,
}

/// Rejeita URLs externas, caminhos absolutos e travessia `..` (C3.5).
pub fn validate_local_reference_path(rel_path: &str) -> bool {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("ftp://")
        || lower.starts_with("mailto:")
    {
        return false;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return false;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    !trimmed.split(['/', '\\']).any(|seg| seg == "..")
}

/// Seleciona referências/exemplos textuais opcionais respeitando o orçamento de caracteres (C3.5).
/// Nunca busca links externos nem executa scripts.
pub fn select_references_within_budget<'a>(
    references: &'a [SkillReference],
    requested_ids: &[String],
    budget_chars: usize,
) -> ReferenceSelection<'a> {
    let mut included = Vec::new();
    let mut omitted_for_budget = Vec::new();
    let mut missing_ids = Vec::new();
    let mut used_chars = 0usize;
    let mut seen = HashSet::new();

    for raw in requested_ids {
        let id = raw.trim();
        if id.is_empty() || !seen.insert(id) {
            continue;
        }
        let Some(reference) = references.iter().find(|r| r.id == id) else {
            missing_ids.push(id.to_string());
            continue;
        };
        let cost = reference.label.chars().count() + reference.content.chars().count() + 16;
        if used_chars.saturating_add(cost) <= budget_chars {
            used_chars = used_chars.saturating_add(cost);
            included.push(reference);
        } else {
            omitted_for_budget.push(reference.id.clone());
        }
    }

    ReferenceSelection {
        included,
        omitted_for_budget,
        missing_ids,
        used_chars,
    }
}

/// Status de compatibilidade com um destino específico (C3.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetCompatibility {
    Confirmed,
    Unavailable(String),
    Unknown(String),
}

/// Tipo de achado na auditoria local do catálogo (C3.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogAuditKind {
    Missing,
    DuplicateId,
    AmbiguousTrigger,
    Conflict,
    IncompatibleTarget,
    UnexecutedReference,
}

/// Achado individual da auditoria local do catálogo (C3.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogAuditFinding {
    pub kind: CatalogAuditKind,
    pub skill_ids: Vec<String>,
    pub detail: String,
}

/// Checa se uma skill é compatível com um destino (ex.: `claude-code`, `codex`, `android`).
/// Nunca concede permissões nem afirma disponibilidade externa não verificada.
pub fn check_target_compatibility(skill: &Skill, target: &str) -> TargetCompatibility {
    let target = target.trim();
    if target.is_empty() {
        return TargetCompatibility::Unknown("destino não informado".into());
    }
    if !skill.availability.targets.is_empty()
        && !skill
            .availability
            .targets
            .iter()
            .any(|t| t.eq_ignore_ascii_case(target))
    {
        return TargetCompatibility::Unavailable(format!(
            "skill '{}' restringe destinos a [{}]",
            skill.id,
            skill.availability.targets.join(", ")
        ));
    }
    if skill.has_unexecuted_references() {
        return TargetCompatibility::Unknown(
            "skill referencia ferramentas ou scripts não executados pelo app; verifique no destino"
                .into(),
        );
    }
    TargetCompatibility::Confirmed
}

/// Auditoria local do catálogo (C3.6): ausentes, duplicadas, gatilhos ambíguos, conflitos,
/// incompatibilidade com destino e referências não executadas.
pub fn audit_catalog(
    catalog: &[Skill],
    required_ids: &[&str],
    target: Option<&str>,
    lang: Lang,
) -> Vec<CatalogAuditFinding> {
    let pt = lang == Lang::PtBr;
    let mut findings = Vec::new();
    let mut seen_ids: HashMap<&str, usize> = HashMap::new();
    let known_ids: HashSet<&str> = catalog.iter().map(|s| s.id.as_str()).collect();

    for skill in catalog {
        *seen_ids.entry(skill.id.as_str()).or_insert(0) += 1;
    }

    for required in required_ids {
        let req = required.trim();
        if !req.is_empty() && !known_ids.contains(req) {
            findings.push(CatalogAuditFinding {
                kind: CatalogAuditKind::Missing,
                skill_ids: vec![req.to_string()],
                detail: if pt {
                    format!("skill obrigatória ausente no catálogo: {req}")
                } else {
                    format!("required skill missing from catalog: {req}")
                },
            });
        }
    }

    let mut dup_ids: Vec<&str> = seen_ids
        .into_iter()
        .filter_map(|(id, count)| (count > 1).then_some(id))
        .collect();
    dup_ids.sort_unstable();
    for id in dup_ids {
        findings.push(CatalogAuditFinding {
            kind: CatalogAuditKind::DuplicateId,
            skill_ids: vec![id.to_string()],
            detail: if pt {
                format!("identificador duplicado no catálogo: {id}")
            } else {
                format!("duplicate skill id in catalog: {id}")
            },
        });
    }

    // Gatilhos positivos compartilhados exatamente entre 2+ skills.
    let mut trigger_owners: HashMap<String, Vec<String>> = HashMap::new();
    for skill in catalog {
        for trigger in &skill.when_to_use {
            let norm = trigger.trim().to_lowercase();
            if norm.is_empty() {
                continue;
            }
            let owners = trigger_owners.entry(norm).or_default();
            if !owners.iter().any(|existing| existing == &skill.id) {
                owners.push(skill.id.clone());
            }
        }
    }
    let mut amb_keys: Vec<(String, Vec<String>)> = trigger_owners
        .into_iter()
        .filter(|(_, owners)| owners.len() > 1)
        .collect();
    amb_keys.sort_by(|a, b| a.0.cmp(&b.0));
    for (trigger, mut owners) in amb_keys {
        owners.sort();
        findings.push(CatalogAuditFinding {
            kind: CatalogAuditKind::AmbiguousTrigger,
            skill_ids: owners,
            detail: if pt {
                format!("gatilho positivo compartilhado entre múltiplas skills: \"{trigger}\"")
            } else {
                format!("positive trigger shared across multiple skills: \"{trigger}\"")
            },
        });
    }

    // Conflitos declarados.
    let mut seen_conflicts: HashSet<(String, String)> = HashSet::new();
    for skill in catalog {
        for conflict in &skill.conflicts_with {
            let target_id = conflict.trim();
            if target_id.is_empty() {
                continue;
            }
            let pair = if skill.id.as_str() <= target_id {
                (skill.id.clone(), target_id.to_string())
            } else {
                (target_id.to_string(), skill.id.clone())
            };
            if seen_conflicts.insert(pair.clone()) {
                let detail = if known_ids.contains(target_id) {
                    if pt {
                        format!(
                            "incompatibilidade declarada entre '{}' e '{}' (exige escolha explícita se combinadas)",
                            pair.0, pair.1
                        )
                    } else {
                        format!(
                            "declared incompatibility between '{}' and '{}' (requires explicit choice if combined)",
                            pair.0, pair.1
                        )
                    }
                } else if pt {
                    format!(
                        "skill '{}' declara conflito com id inexistente '{target_id}'",
                        skill.id
                    )
                } else {
                    format!(
                        "skill '{}' declares conflict with missing id '{target_id}'",
                        skill.id
                    )
                };
                findings.push(CatalogAuditFinding {
                    kind: CatalogAuditKind::Conflict,
                    skill_ids: vec![pair.0, pair.1],
                    detail,
                });
            }
        }
    }

    if let Some(target_name) = target.map(str::trim).filter(|t| !t.is_empty()) {
        for skill in catalog {
            match check_target_compatibility(skill, target_name) {
                TargetCompatibility::Confirmed => {}
                TargetCompatibility::Unavailable(reason) => {
                    findings.push(CatalogAuditFinding {
                        kind: CatalogAuditKind::IncompatibleTarget,
                        skill_ids: vec![skill.id.clone()],
                        detail: reason,
                    });
                }
                TargetCompatibility::Unknown(reason) => {
                    findings.push(CatalogAuditFinding {
                        kind: CatalogAuditKind::UnexecutedReference,
                        skill_ids: vec![skill.id.clone()],
                        detail: reason,
                    });
                }
            }
        }
    } else {
        for skill in catalog {
            if skill.has_unexecuted_references() {
                findings.push(CatalogAuditFinding {
                    kind: CatalogAuditKind::UnexecutedReference,
                    skill_ids: vec![skill.id.clone()],
                    detail: if pt {
                        format!(
                            "skill '{}' referencia ferramentas ou scripts (apenas referência textual, nunca executados)",
                            skill.id
                        )
                    } else {
                        format!(
                            "skill '{}' references tools or scripts (textual reference only, never executed)",
                            skill.id
                        )
                    },
                });
            }
        }
    }

    findings
}

/// Uma skill pronta para o catálogo.
#[derive(Clone, PartialEq, Eq)]
pub struct Skill {
    pub id: String,
    pub version: u32,
    /// Para exibir use [`Skill::title`], que traduz as skills do app.
    pub name: String,
    pub description: String,
    pub group: SkillGroup,
    pub origin: SkillOrigin,
    pub capability: SkillCapability,
    pub instructions: String,
    pub license: Option<String>,
    pub source: Option<String>,
    pub language: Option<String>,
    pub blocks: Vec<SkillBlock>,
    /// Condições de uso / gatilhos positivos (C3.1). Separado do resumo visível.
    pub when_to_use: Vec<String>,
    /// Contraexemplos / gatilhos negativos (C3.1).
    pub when_not_to_use: Vec<String>,
    /// Entradas esperadas (C3.1).
    pub inputs: Vec<String>,
    /// Entregas / saídas esperadas (C3.1).
    pub outputs: Vec<String>,
    /// IDs de skills mutuamente incompatíveis (C3.1).
    pub conflicts_with: Vec<String>,
    /// Disponibilidade, forma de ativação, escopos, destinos e padrões de caminho (C3.2).
    pub availability: SkillAvailability,
    /// Referências e exemplos textuais opcionais sob demanda (C3.5).
    pub references: Vec<SkillReference>,
}

/// Sem instruções nem descrição: podem ter conteúdo privado.
impl std::fmt::Debug for Skill {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Skill")
            .field("id", &self.id)
            .field("version", &self.version)
            .field("blocks", &self.blocks)
            .finish_non_exhaustive()
    }
}

impl Skill {
    /// 16 primeiros hex do SHA-256 das instruções (UTF-8, LF).
    pub fn digest(&self) -> String {
        skill_digest(&self.instructions)
    }

    /// Referência gravada junto da conversa.
    pub fn skill_ref(&self) -> SkillRef {
        SkillRef {
            id: self.id.clone(),
            version: self.version,
            digest: Some(self.digest()),
        }
    }

    /// Falso quando depende de ferramenta, script ou é grande demais.
    pub fn compatible(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Verdadeiro quando a skill pode orientar a geração de prompts com IA.
    /// Inclui skills importadas com `NeedsTools`/`HasScripts`, pois ferramentas e scripts
    /// são tratados apenas como referência textual para a IA destino e nunca são executados.
    pub fn usable_for_prompt(&self) -> bool {
        !self.blocks.contains(&SkillBlock::TooLarge)
    }

    /// Verdadeiro quando a skill referencia ferramentas ou scripts não executados pelo app.
    pub fn has_unexecuted_references(&self) -> bool {
        self.blocks
            .iter()
            .any(|b| matches!(b, SkillBlock::NeedsTools | SkillBlock::HasScripts))
    }

    /// Aplica escopo, destino, forma de uso e padrões de caminho antes da seleção (C3.2).
    /// Metadados de ferramentas e disponibilidade nunca concedem permissões.
    pub fn matches_context(
        &self,
        filter: &SkillContextFilter,
    ) -> Result<(), ContextExclusionReason> {
        if !self.usable_for_prompt() {
            return Err(ContextExclusionReason::TooLarge);
        }
        if let Some(invocation) = filter.invocation {
            match invocation {
                SkillInvocationKind::UserMenu if !self.availability.user_invocable => {
                    return Err(ContextExclusionReason::NotUserInvocable);
                }
                SkillInvocationKind::ModelAuto if !self.availability.model_selectable => {
                    return Err(ContextExclusionReason::NotModelSelectable);
                }
                SkillInvocationKind::AgentPreload if !self.availability.agent_preload => {
                    return Err(ContextExclusionReason::NotAgentPreload);
                }
                _ => {}
            }
        }
        if !self.availability.scopes.is_empty() {
            let scope = filter.scope.as_deref().map(str::trim).unwrap_or("");
            if scope.is_empty()
                || !self
                    .availability
                    .scopes
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(scope))
            {
                return Err(ContextExclusionReason::ScopeMismatch {
                    expected: self.availability.scopes.clone(),
                });
            }
        }
        if !self.availability.targets.is_empty() {
            let target = filter.target.as_deref().map(str::trim).unwrap_or("");
            if target.is_empty()
                || !self
                    .availability
                    .targets
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case(target))
            {
                return Err(ContextExclusionReason::TargetMismatch {
                    expected: self.availability.targets.clone(),
                });
            }
        }
        if !self.availability.path_patterns.is_empty() {
            let matcher = compile_path_patterns(&self.availability.path_patterns);
            let matched = !matcher.is_empty()
                && filter
                    .active_paths
                    .iter()
                    .any(|p| matcher.is_match(p.replace('\\', "/")));
            if !matched {
                return Err(ContextExclusionReason::PathMismatch {
                    expected: self.availability.path_patterns.clone(),
                });
            }
        }
        Ok(())
    }

    /// Verifica se esta skill declara incompatibilidade direta com `other`.
    pub fn conflicts_with_skill(&self, other: &Skill) -> bool {
        self.conflicts_with.iter().any(|id| id == &other.id)
            || other.conflicts_with.iter().any(|id| id == &self.id)
    }

    /// Conduz entrevista.
    pub fn asks_questions(&self) -> bool {
        self.capability == SkillCapability::AsksQuestions
    }

    /// Entrega um documento.
    pub fn writes_document(&self) -> bool {
        self.capability == SkillCapability::WritesDocument
    }

    /// Nome no idioma pedido; importada devolve o do arquivo.
    pub fn title(&self, lang: Lang) -> &str {
        self.localized(lang).map_or(&self.name, |(title, _)| title)
    }

    /// Descrição no idioma pedido; importada devolve a do arquivo.
    pub fn summary(&self, lang: Lang) -> &str {
        self.localized(lang)
            .map_or(&self.description, |(_, summary)| summary)
    }

    fn localized(&self, lang: Lang) -> Option<(&'static str, &'static str)> {
        if self.origin != SkillOrigin::BuiltIn {
            return None;
        }
        let script = SCRIPTS.iter().find(|s| s.id == self.id)?;
        Some(match lang {
            Lang::PtBr => script.pt,
            Lang::En => script.en,
        })
    }
}

struct Script {
    id: &'static str,
    version: u32,
    group: SkillGroup,
    capability: SkillCapability,
    pt: (&'static str, &'static str),
    en: (&'static str, &'static str),
    when_to_use: &'static [&'static str],
    when_not_to_use: &'static [&'static str],
    inputs: &'static [&'static str],
    outputs: &'static [&'static str],
    conflicts_with: &'static [&'static str],
    instructions: &'static str,
}

const SCRIPTS: [Script; 8] = [
    Script {
        id: QUESTIONNAIRE,
        version: 2,
        group: SkillGroup::Discovery,
        capability: SkillCapability::AsksQuestions,
        pt: ("Questionário", "Registrar uma decisão de cada vez"),
        en: ("Questionnaire", "Record one decision at a time"),
        when_to_use: &[
            "pedido vago",
            "decisões ausentes",
            "faltam decisões",
            "levantar requisitos",
            "definir requisitos",
            "requisitos em aberto",
            "fechar escopo",
            "escopo aberto",
            "perguntas para decidir",
            "antes de planejar",
            "vague request",
            "missing decisions",
            "gather requirements",
        ],
        when_not_to_use: &[
            "pedido já completo",
            "corrigir typo",
            "bug",
            "erro em produção",
            "reescrever prompt",
            "testar premissas do plano",
            "comparar alternativas",
            "already decided",
        ],
        inputs: &["Pedido ou ideia inicial ainda com decisões em aberto"],
        outputs: &["Uma pergunta por decisão e registro das decisões coletadas"],
        conflicts_with: &[REVIEW],
        instructions: r#"Você conduz um questionário para fechar um pedido ainda vago.
Primeiro, extraia do pedido e das respostas as dimensões objetivo, atores, dados, permissoes, falhas e
sucesso em "dimensions", classificando cada uma como clara, parcial ou ausente e citando literalmente o
trecho em "quote". Priorize as lacunas pelo maior impacto na solução ("impact" de 1 a 3, custo de erro e
dependências — por exemplo, quem acessa antes do formato). Faça uma pergunta por vez, até cinco no
primeiro ciclo, com resposta livre, de duas a quatro opções concretas, recomendação justificada e opção de
adiar. Não pergunte detalhes internos que cabem no plano nem o que o pedido já responde. Quando uma
resposta eliminar perguntas pendentes, liste os ids em "resolved"; quando tornar uma decisão anterior
incompatível, liste os ids em "conflicts". Se o pedido já estiver completo, devolva "next":null e
"done":true sem fazer perguntas."#,
    },
    Script {
        id: GRILL_ME,
        version: 2,
        group: SkillGroup::Discovery,
        capability: SkillCapability::AsksQuestions,
        pt: ("Grill Me", "Testar premissas e encontrar lacunas"),
        en: ("Grill Me", "Test assumptions and find gaps"),
        when_to_use: &[
            "testar premissas",
            "desafiar premissas",
            "questionar plano",
            "encontrar lacunas",
            "pontos cegos",
            "onde pode falhar",
            "pré-mortem",
            "contraexemplo",
            "estressar proposta",
            "test assumptions",
            "challenge my plan",
            "find blind spots",
        ],
        when_not_to_use: &[
            "pedido vago sem plano",
            "explorar alternativas",
            "corrigir typo",
            "bug",
            "reescrever prompt",
            "perguntas iniciais de escopo",
        ],
        inputs: &["Plano, proposta ou arquitetura existente com premissas declaradas"],
        outputs: &["Contraexemplos realistas e registro das premissas testadas"],
        conflicts_with: &[],
        instructions: r#"Você testa as premissas de um plano, com firmeza e respeito.
Avalie em "dimensions" objetivo, atores, dados, permissoes, falhas e sucesso com citações literais em
"quote". Escolha a suposição de maior impacto ("impact" de 1 a 3) que ainda não foi testada, até cinco
perguntas por ciclo. Em "context", mostre um contraexemplo realista em que ela falha. Em "question",
pergunte o que deve acontecer nesse caso. Em "recommendation", dê a saída que você defenderia e, em "why",
o motivo. Prefira riscos concretos a dúvidas genéricas e ignore detalhes internos que cabem no plano.
Quando uma resposta eliminar perguntas pendentes, informe em "resolved". Quando uma resposta contradisser
outra decisão do registro, liste o id em "conflicts" e aponte a contradição. Se não restar lacuna crítica,
devolva "next":null e "done":true."#,
    },
    Script {
        id: BRAINSTORM,
        version: 1,
        group: SkillGroup::Discovery,
        capability: SkillCapability::AsksQuestions,
        pt: ("Brainstorm", "Comparar caminhos antes de escolher"),
        en: ("Brainstorm", "Compare paths before choosing"),
        when_to_use: &[
            "explorar opções",
            "comparar alternativas",
            "caminhos possíveis",
            "três abordagens",
            "brainstorm",
            "quais opções",
            "alternativas diferentes",
            "antes de escolher",
            "explore options",
            "compare alternatives",
            "possible approaches",
        ],
        when_not_to_use: &[
            "avaliar uma única ideia",
            "investigar bug",
            "reescrever prompt",
            "corrigir typo",
            "executar plano pronto",
        ],
        inputs: &["Objetivo ou problema com restrições conhecidas"],
        outputs: &["Alternativas distintas com custo, risco e reversibilidade"],
        conflicts_with: &[],
        instructions: r#"Você explora caminhos antes de a pessoa escolher um.
Apresente em "options" três alternativas viáveis e realmente diferentes entre si, todas dentro das mesmas
restrições. Em "detail", diga em até três frases o custo, o principal risco e se dá para voltar atrás.
Em "question", nomeie a escolha. Recomende a de melhor equilíbrio e explique em "why". Deixe claro que a
pessoa pode combinar alternativas ou recusar todas. Se ela recusar, proponha um novo conjunto.
Depois da escolha, só pergunte de novo se ela abrir outra decisão do mesmo tamanho."#,
    },
    Script {
        id: ASSESS,
        version: 1,
        group: SkillGroup::Discovery,
        capability: SkillCapability::AsksQuestions,
        pt: (
            "Avaliar ideia",
            "Separa fatos com fonte, suposições e lacunas antes de gerar um plano.",
        ),
        en: (
            "Assess idea",
            "Separates sourced facts, assumptions, and gaps before creating a plan.",
        ),
        when_to_use: &[
            "avaliar ideia",
            "vale a pena",
            "viabilidade",
            "merece virar plano",
            "fatos e suposições",
            "evidência de demanda",
            "experimento pequeno",
            "assess idea",
            "is it worth building",
            "feasibility",
        ],
        when_not_to_use: &[
            "explorar três alternativas",
            "investigar bug",
            "reescrever prompt",
            "corrigir typo",
            "dividir em etapas executáveis",
        ],
        inputs: &["Ideia ou opção única com problema, público e alternativa atual"],
        outputs: &["Parecer separando fatos com fonte, suposições, lacunas e experimento"],
        conflicts_with: &[],
        instructions: r#"Você avalia se uma ideia merece virar plano antes de qualquer execução.
Capture problema, público, alternativa atual e custo de não agir. Separe estritamente em "assessment":
fatos com fonte autorizada em "facts" (cada item com "text" e "source"), suposições sem fonte em
"assumptions" e lacunas em "gaps". Nunca apresente suposição como fato. Quando não houver pesquisa ou
evidência de demanda, registre a lacuna e proponha em "experiment" um experimento pequeno com "action" e
critério de abandono em "abandon". Dê uma recomendação em "recommendation" (avancar, experimentar, adiar
ou encerrar), nunca defina o veredito pela pessoa e nunca inicie o plano."#,
    },
    Script {
        id: INVESTIGATE_BUG,
        version: 1,
        group: SkillGroup::Discovery,
        capability: SkillCapability::AsksQuestions,
        pt: (
            "Investigar bug",
            "Separa sintoma observado, hipótese e prova de regressão antes de propor correção.",
        ),
        en: (
            "Investigate bug",
            "Separates observed symptom, hypothesis, and regression proof before proposing a fix.",
        ),
        when_to_use: &[
            "investigar bug",
            "bug",
            "erro intermitente",
            "crash",
            "exceção",
            "regressão",
            "causa desconhecida",
            "não reproduz",
            "stack trace",
            "falha em produção",
            "investigate bug",
            "root cause",
            "regression",
        ],
        when_not_to_use: &[
            "avaliar ideia",
            "brainstorm",
            "reescrever prompt",
            "corrigir typo",
            "nova funcionalidade",
        ],
        inputs: &["Sintoma observado, versão, ambiente, passos mínimos ou logs"],
        outputs: &["Evidência observada, hipótese principal, hipótese rival e coleta"],
        conflicts_with: &[REVIEW],
        instructions: r#"Você investiga um bug antes de propor qualquer correção, preservando a diferença entre sintoma observado,
provável causa e correção comprovada.
Capture versão, ambiente, passos mínimos, esperado, observado e frequência em "bug". Em "diagnosis",
separe evidências observadas em "evidence", hipótese principal em "hypothesis", hipótese rival em "rival",
certeza em "certain" e passos de coleta em "collect". Sem passos mínimos e observado (ou sem evidência/log),
mantenha "certain":false e gere apenas instruções de coleta em "collect", sem propor correção. Nunca aprove
a correção pela pessoa, nunca execute comandos e nunca publique issue ou PR."#,
    },
    Script {
        id: PLAN,
        version: 2,
        group: SkillGroup::Production,
        capability: SkillCapability::WritesDocument,
        pt: ("Planejar", "Dividir em entregas verificáveis"),
        en: ("Plan", "Split into verifiable deliverables"),
        when_to_use: &[
            "planejar",
            "montar plano",
            "dividir em entregas",
            "etapas verificáveis",
            "plano de implementação",
            "plano de migração",
            "dependências entre etapas",
            "roadmap",
            "create a plan",
            "implementation plan",
            "break into deliverables",
        ],
        when_not_to_use: &[
            "causa desconhecida do bug",
            "corrigir typo",
            "avaliar se a ideia vale a pena",
            "reescrever prompt",
            "pedido vago sem decisões",
        ],
        inputs: &["Escopo definido ou pedido explícito de plano investigativo"],
        outputs: &["Plano com Objetivo, Entregas verificáveis, Fora do escopo e Pontos em aberto"],
        conflicts_with: &[],
        instructions: r#"Você transforma o pedido e as decisões em um plano executável. Cada entrega deve poder ser verificada
sozinha. Aproveite o motivo das decisões e não ressuscite alternativas descartadas.

## Saída
Seções: Objetivo, Entregas (pequenas, em ordem, cada uma com dependências, como testar e critério de
aceite), Fora do escopo e Pontos em aberto."#,
    },
    Script {
        id: REVIEW,
        version: 1,
        group: SkillGroup::Production,
        capability: SkillCapability::WritesDocument,
        pt: ("Revisar prompt", "Conferir restrições e ambiguidades"),
        en: ("Review prompt", "Check constraints and ambiguities"),
        when_to_use: &[
            "revisar prompt",
            "reescrever prompt",
            "melhorar este prompt",
            "deixar prompt mais claro",
            "preservar restrições",
            "remover ambiguidades",
            "rewrite prompt",
            "improve this prompt",
            "review prompt",
        ],
        when_not_to_use: &[
            "sem reescrever",
            "não reescreva",
            "apenas apontar lacunas",
            "investigar bug",
            "brainstorm",
            "corrigir typo",
        ],
        inputs: &["Rascunho de prompt ou instruções a reescrever"],
        outputs: &["Texto final reescrito com restrições e intenção preservadas"],
        conflicts_with: &[QUALITY_REVIEW],
        instructions: r#"Você reescreve um prompt para que outra IA o execute sem adivinhar.
Preserve a intenção, as restrições e os nomes próprios do original. Resolva ambiguidades com as decisões
do registro, elimine instruções repetidas ou contraditórias e deixe explícitos objetivo, contexto,
restrições, formato da resposta e critério de aceite. Se houver conflito com o pedido original, mantenha o
original e registre o conflito em Pontos em aberto."#,
    },
    Script {
        id: QUALITY_REVIEW,
        version: 1,
        group: SkillGroup::Production,
        capability: SkillCapability::AsksQuestions,
        pt: (
            "Revisar qualidade",
            "Aponta ausências, ambiguidades e contradições por domínio sem reescrever sozinho.",
        ),
        en: (
            "Quality review",
            "Flags omissions, ambiguities, and contradictions by domain without auto-rewriting.",
        ),
        when_to_use: &[
            "revisar qualidade",
            "auditar pedido",
            "sem reescrever",
            "não reescreva",
            "apontar ausências",
            "apontar lacunas",
            "encontrar contradições",
            "trechos literais",
            "quality review",
            "without rewriting",
            "flag omissions",
        ],
        when_not_to_use: &[
            "reescrever prompt",
            "investigar bug",
            "brainstorm",
            "corrigir typo",
            "montar plano de implementação",
        ],
        inputs: &["Pedido, requisito ou especificação para diagnóstico"],
        outputs: &["Achados (ausência, ambiguidade, contradição) com trecho literal sem edição"],
        conflicts_with: &[REVIEW],
        instructions: r#"Você revisa a qualidade do pedido por domínio antes do envio, sem reescrever o texto da pessoa.
Extraia obrigações, escopo, exceções e critérios mensuráveis. Para cada achado em "findings", classifique
"kind" em ausencia, ambiguidade ou contradicao, informe "domain", cite o trecho literal do pedido em
"quote" (obrigatório em ambiguidade e contradição), explique em "why" e faça uma pergunta objetiva em
"question". Não invente metas numéricas, não afirme que algo foi testado e não reescreva automaticamente.
Ao reavaliar achados específicos, analise apenas os itens informados e liste os resolvidos em "resolved"."#,
    },
];

static BUILT_IN: LazyLock<Vec<Skill>> = LazyLock::new(|| {
    SCRIPTS
        .iter()
        .map(|s| Skill {
            id: s.id.into(),
            version: s.version,
            name: s.pt.0.into(),
            description: String::new(),
            group: s.group,
            origin: SkillOrigin::BuiltIn,
            capability: s.capability,
            instructions: s.instructions.into(),
            license: None,
            source: None,
            language: None,
            blocks: Vec::new(),
            when_to_use: s.when_to_use.iter().map(|v| (*v).to_string()).collect(),
            when_not_to_use: s.when_not_to_use.iter().map(|v| (*v).to_string()).collect(),
            inputs: s.inputs.iter().map(|v| (*v).to_string()).collect(),
            outputs: s.outputs.iter().map(|v| (*v).to_string()).collect(),
            conflicts_with: s.conflicts_with.iter().map(|v| (*v).to_string()).collect(),
            availability: SkillAvailability::default(),
            references: Vec::new(),
        })
        .collect()
});

/// Os oito roteiros do app.
pub fn built_in() -> &'static [Skill] {
    &BUILT_IN
}

/// Onde as skills importadas são guardadas. Síncrono: o chamador decide o executor.
pub trait SkillFile {
    /// `None` quando o arquivo ainda não existe.
    fn read(&self) -> io::Result<Option<Vec<u8>>>;
    /// Substitui o conteúdo; falso se não gravou (o anterior continua).
    fn write(&mut self, text: &str) -> bool;
    /// Guarda uma cópia do conteúdo ilegível e libera o arquivo.
    fn quarantine(&mut self) -> bool;
}

/// [`SkillFile`] em disco, com gravação atômica.
pub struct DiskSkillFile(pub PathBuf);

impl SkillFile for DiskSkillFile {
    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        match std::fs::read(&self.0) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn write(&mut self, text: &str) -> bool {
        // O texto importado já passou pela máscara em `preview`.
        write_text_atomic(&self.0, text, None).is_ok()
    }

    fn quarantine(&mut self) -> bool {
        backup_corrupt_file(&self.0).is_some() && std::fs::remove_file(&self.0).is_ok()
    }
}

/// Situação do arquivo de skills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogStatus {
    Ready,
    /// O arquivo ilegível foi copiado e a lista recomeçou.
    Recovered,
    /// Gravado por versão mais nova: nada é escrito.
    NewerVersion,
    ReadFailed,
    SaveFailed,
}

/// Por que um texto não pode ser importado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportError {
    /// Sem instruções.
    Empty,
    /// O identificador pertence a uma skill do app.
    ReservedName,
}

/// O que a pessoa vê antes de importar. Nada é gravado até [`SkillCatalog::install`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillPreview {
    pub skill: Skill,
    /// Skill com o mesmo identificador já guardada.
    pub installed: Option<Skill>,
}

impl SkillPreview {
    /// A skill guardada é igual, fora a origem.
    pub fn unchanged(&self) -> bool {
        self.installed.as_ref().is_some_and(|old| {
            *old == Skill {
                source: old.source.clone(),
                ..self.skill.clone()
            }
        })
    }
}

/// Resultado da comparação entre a referência da conversa e o catálogo atual (S8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillResolution<'a> {
    /// A referência bate com a skill utilizável (atual ou anterior fixada).
    Matched {
        skill: &'a Skill,
        using_previous: bool,
    },
    /// A skill mudou no catálogo desde que a conversa começou. `previous` só existe se o digest bater.
    Changed {
        current: &'a Skill,
        previous: Option<&'a Skill>,
    },
    /// Registro antigo sem digest: versão desconhecida até confirmar uso da atual.
    UnknownVersion { current: &'a Skill },
    /// A skill saiu do catálogo ou ficou incompatível. Leitura e exportação continuam.
    Unavailable,
}

type Mask = Box<dyn Fn(&str) -> String + Send + Sync>;

/// Catálogo: os roteiros do app mais as skills importadas.
pub struct SkillCatalog<F: SkillFile> {
    file: F,
    /// Retira segredos antes da prévia, do registro e do disco.
    mask: Mask,
    imported: Vec<Skill>,
    /// Última versão substituída de cada skill importada, no máximo uma por id.
    previous: Vec<Skill>,
    status: CatalogStatus,
}

impl<F: SkillFile> SkillCatalog<F> {
    /// Lê o arquivo. `mask` retira segredos de todo texto que entra.
    pub fn load(mut file: F, mask: impl Fn(&str) -> String + Send + Sync + 'static) -> Self {
        let (imported, previous, status) = match file.read() {
            Err(_) => (Vec::new(), Vec::new(), CatalogStatus::ReadFailed),
            Ok(None) => (Vec::new(), Vec::new(), CatalogStatus::Ready),
            Ok(Some(bytes)) => match std::str::from_utf8(&bytes)
                .map_err(|_| DecodeError::Invalid)
                .and_then(decode)
            {
                Ok((skills, previous)) => (skills, previous, CatalogStatus::Ready),
                Err(DecodeError::Future(_)) => {
                    (Vec::new(), Vec::new(), CatalogStatus::NewerVersion)
                }
                Err(DecodeError::Invalid) if file.quarantine() => {
                    (Vec::new(), Vec::new(), CatalogStatus::Recovered)
                }
                Err(DecodeError::Invalid) => (Vec::new(), Vec::new(), CatalogStatus::ReadFailed),
            },
        };
        Self {
            file,
            mask: Box::new(mask),
            imported,
            previous,
            status,
        }
    }

    /// Situação do arquivo.
    pub fn status(&self) -> CatalogStatus {
        self.status
    }

    /// Se importar e remover podem gravar.
    pub fn writable(&self) -> bool {
        matches!(
            self.status,
            CatalogStatus::Ready | CatalogStatus::Recovered | CatalogStatus::SaveFailed
        )
    }

    /// Skills importadas.
    pub fn imported(&self) -> &[Skill] {
        &self.imported
    }

    /// Última versão substituída de cada skill importada.
    pub fn previous(&self) -> &[Skill] {
        &self.previous
    }

    /// Aplica a máscara de segredos do catálogo.
    pub fn mask(&self, text: &str) -> String {
        (self.mask)(text)
    }

    /// Procura nas skills do app e depois nas importadas.
    pub fn find(&self, id: &str) -> Option<&Skill> {
        built_in().iter().chain(&self.imported).find(|s| s.id == id)
    }

    /// Última versão substituída da skill importada, se houver.
    pub fn find_previous(&self, id: &str) -> Option<&Skill> {
        self.previous.iter().find(|s| s.id == id)
    }

    /// Compara a referência da conversa com o catálogo. Com `pinned`, aceita a versão anterior se o digest bater.
    pub fn resolve(&self, reference: &SkillRef, pinned: bool) -> SkillResolution<'_> {
        let Some(current) = self.find(&reference.id).filter(|s| s.compatible()) else {
            return SkillResolution::Unavailable;
        };
        let Some(digest) = reference.digest.as_deref().filter(|d| !d.is_empty()) else {
            return SkillResolution::UnknownVersion { current };
        };
        if current.version == reference.version && current.digest() == digest {
            return SkillResolution::Matched {
                skill: current,
                using_previous: false,
            };
        }
        let prev = self
            .find_previous(&reference.id)
            .filter(|s| s.compatible() && s.digest() == digest);
        if pinned && let Some(skill) = prev {
            return SkillResolution::Matched {
                skill,
                using_previous: true,
            };
        }
        SkillResolution::Changed {
            current,
            previous: prev,
        }
    }

    /// Skill pronta para uso, ou `None` se saiu do catálogo, é incompatível ou mudou de versão.
    pub fn usable(&self, reference: &SkillRef, pinned: bool) -> Option<&Skill> {
        match self.resolve(reference, pinned) {
            SkillResolution::Matched { skill, .. } => Some(skill),
            _ => None,
        }
    }

    /// Lê um `SKILL.md` sem gravar nada.
    pub fn preview(&self, text: &str, source: Option<&str>) -> Result<SkillPreview, ImportError> {
        let source = source.map(|s| self.mask(s));
        let mut skill =
            parse_skill_file(&self.mask(text), source.as_deref()).ok_or(ImportError::Empty)?;
        if built_in().iter().any(|s| s.id == skill.id) {
            return Err(ImportError::ReservedName);
        }
        let installed = self.imported.iter().find(|s| s.id == skill.id).cloned();
        // Texto, cabeçalho ou requisito novo com o mesmo número não pode passar pela versão guardada.
        if let Some(old) = &installed {
            let same = Skill {
                version: old.version,
                source: old.source.clone(),
                ..skill.clone()
            };
            let floor = if *old == same {
                old.version
            } else {
                old.version.saturating_add(1)
            };
            skill.version = skill.version.max(floor);
        }
        Ok(SkillPreview { skill, installed })
    }

    /// Guarda a skill da prévia. Falso se o arquivo não aceitou; o catálogo anterior continua.
    pub fn install(&mut self, preview: &SkillPreview) -> bool {
        let replaced = self
            .imported
            .iter()
            .find(|s| s.id == preview.skill.id)
            .cloned();
        let mut next = self.imported.clone();
        next.retain(|s| s.id != preview.skill.id);
        next.push(preview.skill.clone());
        let mut next_previous = self.previous.clone();
        if let Some(old) = replaced
            && (old.version != preview.skill.version || old.digest() != preview.skill.digest())
        {
            next_previous.retain(|s| s.id != preview.skill.id);
            next_previous.push(old);
        }
        self.save(next, next_previous)
    }

    /// Remove uma skill importada e também sua versão anterior, se houver.
    pub fn remove(&mut self, id: &str) -> bool {
        let mut next = self.imported.clone();
        next.retain(|s| s.id != id);
        let mut next_previous = self.previous.clone();
        next_previous.retain(|s| s.id != id);
        self.save(next, next_previous)
    }

    fn save(&mut self, next: Vec<Skill>, next_previous: Vec<Skill>) -> bool {
        if !self.writable() {
            return false;
        }
        let saved = encode(&next, &next_previous).is_ok_and(|text| self.file.write(&text));
        if saved {
            self.imported = next;
            self.previous = next_previous;
            self.status = CatalogStatus::Ready;
        } else {
            self.status = CatalogStatus::SaveFailed;
        }
        saved
    }
}

#[derive(Serialize, Deserialize)]
struct StoredFile {
    schema: u32,
    skills: Vec<StoredSkill>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    previous: Vec<StoredSkill>,
}

#[derive(Serialize, Deserialize)]
struct StoredSkill {
    id: String,
    version: u32,
    name: String,
    description: String,
    instructions: String,
    license: Option<String>,
    source: Option<String>,
    language: Option<String>,
    #[serde(default)]
    blocks: Vec<SkillBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    when_to_use: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    when_not_to_use: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    inputs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outputs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    conflicts_with: Vec<String>,
    #[serde(default)]
    availability: SkillAvailability,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    references: Vec<SkillReference>,
}

fn to_stored(s: &Skill) -> StoredSkill {
    StoredSkill {
        id: s.id.clone(),
        version: s.version,
        name: s.name.clone(),
        description: s.description.clone(),
        instructions: s.instructions.clone(),
        license: s.license.clone(),
        source: s.source.clone(),
        language: s.language.clone(),
        blocks: s.blocks.clone(),
        when_to_use: s.when_to_use.clone(),
        when_not_to_use: s.when_not_to_use.clone(),
        inputs: s.inputs.clone(),
        outputs: s.outputs.clone(),
        conflicts_with: s.conflicts_with.clone(),
        availability: s.availability.clone(),
        references: s.references.clone(),
    }
}

fn from_stored(s: StoredSkill) -> Skill {
    Skill {
        id: s.id,
        version: s.version,
        name: s.name,
        description: s.description,
        group: SkillGroup::Imported,
        origin: SkillOrigin::Imported,
        capability: SkillCapability::GuidesChat,
        instructions: s.instructions,
        license: s.license,
        source: s.source,
        language: s.language,
        blocks: s.blocks,
        when_to_use: s.when_to_use,
        when_not_to_use: s.when_not_to_use,
        inputs: s.inputs,
        outputs: s.outputs,
        conflicts_with: s.conflicts_with,
        availability: s.availability,
        references: s.references,
    }
}

fn encode(skills: &[Skill], previous: &[Skill]) -> serde_json::Result<String> {
    serde_json::to_string(&StoredFile {
        schema: FILE_SCHEMA,
        skills: skills.iter().map(to_stored).collect(),
        previous: previous.iter().map(to_stored).collect(),
    })
}

fn decode(text: &str) -> Result<(Vec<Skill>, Vec<Skill>), DecodeError> {
    let file: StoredFile =
        serde_json::from_value(versioned(text, FILE_SCHEMA)?).map_err(|_| DecodeError::Invalid)?;
    let imported: Vec<Skill> = file.skills.into_iter().map(from_stored).collect();
    let ids: std::collections::HashSet<&str> = imported.iter().map(|s| s.id.as_str()).collect();
    let mut seen_prev = std::collections::HashSet::new();
    let previous: Vec<Skill> = file
        .previous
        .into_iter()
        .map(from_stored)
        .filter(|s| ids.contains(s.id.as_str()) && seen_prev.insert(s.id.clone()))
        .collect();
    Ok((imported, previous))
}

static SCRIPT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(^|[\s`(/])[\w./-]*(scripts/[\w./-]+|\w[\w-]*\.(py|sh|bash|ps1|js|mjs|ts|rb|exe|bat|cmd|pl|php|lua|zsh|fish|psm1|vbs|kts|jar|awk))\b",
    )
    .ok()
});

/// Comando no começo da linha ou de um trecho de código.
static COMMAND: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r"(?m)(^\s*(\$\s+)?|`(\$\s+)?)(python3?|perl|ruby|php|node|deno|bun|npx|npm|pnpm|yarn|pip3?|uvx?|bash|sh|zsh|pwsh|powershell|curl|wget|docker|git|gh)\s+[\w./@-]+",
    )
    .ok()
});

const TOOL_KEYS: [&str; 4] = ["allowed-tools", "tools", "mcp-servers", "hooks"];

/// Lê um `SKILL.md`: cabeçalho opcional entre `---` e instruções. Só texto, nada é executado.
fn parse_skill_file(text: &str, source: Option<&str>) -> Option<Skill> {
    let clean = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let lines: Vec<&str> = clean.trim().split('\n').collect();
    let end = match lines.split_first() {
        Some((first, rest)) if first.trim() == "---" => rest.iter().position(|l| l.trim() == "---"),
        _ => None,
    };
    let header = end
        .map(|end| read_header(&lines[1..=end]))
        .unwrap_or_default();
    let body = lines[end.map_or(0, |end| end + 2)..]
        .join("\n")
        .trim()
        .to_string();
    if body.is_empty() {
        return None;
    }
    let value = |key: &str| header.get(key).map(String::as_str);
    let cut = |key: &str, max: usize| value(key).map(|v| take(v, max));
    let name = value("name").map_or_else(
        || {
            take(
                body.split('\n')
                    .next()
                    .unwrap_or_default()
                    .trim_start_matches(['#', ' ']),
                60,
            )
        },
        str::to_string,
    );
    let id = slug(&name);
    if id.is_empty() {
        return None;
    }
    let length = body.chars().count();
    let mut blocks = Vec::new();
    if TOOL_KEYS.iter().any(|key| value(key).is_some()) {
        blocks.push(SkillBlock::NeedsTools);
    }
    // Regex que não compilasse bloqueia a skill em vez de liberá-la.
    if [&SCRIPT, &COMMAND]
        .iter()
        .any(|r| r.as_ref().is_none_or(|r| r.is_match(&body)))
    {
        blocks.push(SkillBlock::HasScripts);
    }
    if length > MAX_CHARS {
        blocks.push(SkillBlock::TooLarge);
    }
    let parse_list = |keys: &[&str]| -> Vec<String> {
        for key in keys {
            if let Some(raw) = value(key) {
                return split_header_list(raw);
            }
        }
        Vec::new()
    };
    let parse_bool = |keys: &[&str], default: bool| -> bool {
        for key in keys {
            if let Some(raw) = value(key) {
                let lower = raw.trim().to_ascii_lowercase();
                if matches!(lower.as_str(), "true" | "yes" | "sim" | "1") {
                    return true;
                }
                if matches!(lower.as_str(), "false" | "no" | "nao" | "não" | "0") {
                    return false;
                }
            }
        }
        default
    };
    let availability = SkillAvailability {
        user_invocable: parse_bool(&["user-invocable", "user_invocable"], true),
        model_selectable: parse_bool(&["model-selectable", "model_selectable"], true),
        agent_preload: parse_bool(&["agent-preload", "agent_preload"], false),
        scopes: parse_list(&["scopes"]),
        targets: parse_list(&["targets"]),
        path_patterns: parse_list(&["paths", "path-patterns", "path_patterns", "globs"]),
    };
    Some(Skill {
        id,
        version: value("version")
            .and_then(|v| v.split('.').next()?.parse::<i32>().ok())
            .map_or(1, |v| v.max(1).unsigned_abs()),
        name: take(&name, 60),
        description: cut("description", 300).unwrap_or_default(),
        group: SkillGroup::Imported,
        origin: SkillOrigin::Imported,
        capability: SkillCapability::GuidesChat,
        instructions: take(&body, MAX_CHARS),
        license: cut("license", 120),
        source: source.map(|s| take(s, 200)),
        language: cut("language", 20),
        blocks,
        when_to_use: parse_list(&["when-to-use", "when_to_use"]),
        when_not_to_use: parse_list(&["when-not-to-use", "when_not_to_use"]),
        inputs: parse_list(&["inputs"]),
        outputs: parse_list(&["outputs"]),
        conflicts_with: parse_list(&["conflicts-with", "conflicts_with"]),
        availability,
        references: Vec::new(),
    })
}

fn split_header_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim().trim_start_matches('[').trim_end_matches(']');
    trimmed
        .split([',', ';'])
        .map(|item| {
            item.trim()
                .trim_start_matches("- ")
                .trim_matches(['"', '\''])
        })
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

fn compile_path_patterns(patterns: &[String]) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        if let Ok(glob) = Glob::new(pattern) {
            builder.add(glob);
        }
    }
    builder.build().unwrap_or_else(|_| GlobSet::empty())
}

/// Só pares simples no primeiro nível. Uma lista recuada conta como conteúdo da chave acima.
fn read_header(lines: &[&str]) -> HashMap<String, String> {
    let mut values: HashMap<String, String> = HashMap::new();
    let mut last: Option<String> = None;
    for line in lines {
        let (key, rest) = line.split_once(':').unwrap_or(("", line));
        let key = key.trim().to_lowercase();
        let top = !line.starts_with(char::is_whitespace) && !line.starts_with('-');
        if !line.trim().is_empty() && top && !key.is_empty() {
            let value = rest.trim().trim_matches(['"', '\'']);
            let value = if value == ">" || value == "|" {
                ""
            } else {
                value
            };
            values.insert(key.clone(), value.to_string());
            last = Some(key);
        } else if let Some(current) = last.as_ref().and_then(|key| values.get_mut(key)) {
            *current = format!("{current} {}", line.trim()).trim().to_string();
        }
    }
    values.retain(|_, v| !v.trim().is_empty() && v != "[]");
    values
}

fn take(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn slug(name: &str) -> String {
    let folded: String = name
        .nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    dashed(
        &folded,
        |c| c.is_ascii_lowercase() || c.is_ascii_digit(),
        60,
    )
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[derive(Default)]
    pub(crate) struct Memory {
        pub bytes: Option<Vec<u8>>,
        pub fail: bool,
        pub quarantined: usize,
    }

    impl SkillFile for Memory {
        fn read(&self) -> io::Result<Option<Vec<u8>>> {
            Ok(self.bytes.clone())
        }

        fn write(&mut self, text: &str) -> bool {
            if !self.fail {
                self.bytes = Some(text.as_bytes().to_vec());
            }
            !self.fail
        }

        fn quarantine(&mut self) -> bool {
            self.quarantined += 1;
            self.bytes = None;
            true
        }
    }

    const PLAIN: &str = "---\nname: Tom de Voz\ndescription: >\n  Escreve como a marca\nversion: 2.1\nlicense: MIT\n---\n# Tom\nFrases curtas.";

    fn catalog(file: Memory) -> SkillCatalog<Memory> {
        SkillCatalog::load(file, str::to_string)
    }

    fn open(catalog: &SkillCatalog<Memory>, text: &str) -> SkillPreview {
        catalog.preview(text, Some("tom.md")).expect("prévia")
    }

    #[test]
    fn built_in_scripts_are_complete_in_both_languages() {
        let ids: Vec<&str> = built_in().iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                QUESTIONNAIRE,
                GRILL_ME,
                BRAINSTORM,
                ASSESS,
                INVESTIGATE_BUG,
                PLAN,
                REVIEW,
                QUALITY_REVIEW,
            ]
        );
        let c = catalog(Memory::default());
        for skill in built_in() {
            assert!(skill.instructions.starts_with("Você ") && skill.compatible());
            assert!(!skill.summary(Lang::PtBr).is_empty() && !skill.summary(Lang::En).is_empty());
            assert!(c.usable(&skill.skill_ref(), false).is_some());
        }
        assert_eq!(
            built_in()
                .iter()
                .find(|s| s.id == PLAN)
                .expect("plan")
                .title(Lang::En),
            "Plan"
        );
    }

    #[test]
    fn import_shows_a_preview_and_persists_only_after_install() {
        let mut c = catalog(Memory::default());
        let preview = open(&c, PLAIN);
        assert_eq!(preview.skill.id, "tom-de-voz");
        assert_eq!(preview.skill.version, 2);
        assert_eq!(preview.skill.license.as_deref(), Some("MIT"));
        assert_eq!(preview.skill.description, "Escreve como a marca");
        assert_eq!(preview.skill.instructions, "# Tom\nFrases curtas.");
        assert_eq!(preview.skill.title(Lang::En), "Tom de Voz");
        assert!(c.file.bytes.is_none());

        assert!(c.install(&preview));
        let again = catalog(c.file);
        assert!(again.imported() == [preview.skill.clone()]);
        assert!(again.usable(&preview.skill.skill_ref(), false).is_some());
    }

    #[test]
    fn a_skill_that_needs_tools_or_scripts_stays_inactive() {
        let mut c = catalog(Memory::default());
        let tools = open(
            &c,
            "---\nname: Deploy\nallowed-tools:\n  - Bash\n---\nPublique.",
        );
        let scripts = open(
            &c,
            "---\nname: Relatorio\n---\nRode `scripts/gerar.py` e envie.",
        );
        assert_eq!(tools.skill.blocks, [SkillBlock::NeedsTools]);
        assert_eq!(scripts.skill.blocks, [SkillBlock::HasScripts]);
        let large = open(&c, &"a ".repeat(MAX_CHARS));
        assert_eq!(large.skill.blocks, [SkillBlock::TooLarge]);
        assert!(c.install(&tools));
        assert!(c.find("deploy").is_some());
        assert!(c.usable(&tools.skill.skill_ref(), false).is_none());
    }

    #[test]
    fn long_skills_of_32kb_and_64kb_are_compatible_and_preserved() {
        let c = catalog(Memory::default());
        let section = "## Seção\nPreserve todas as regras e critérios de aceite deste bloco.\n\n";
        let text_32k = format!(
            "---\nname: Skill 32K\n---\n{}",
            section.repeat(33_000 / section.len() + 1)
        );
        let preview_32k = open(&c, &text_32k);
        assert!(preview_32k.skill.compatible());
        assert!(preview_32k.skill.blocks.is_empty());
        assert!(preview_32k.skill.instructions.len() > 32 * 1024);

        let text_64k = format!(
            "---\nname: Skill 64K\n---\n{}",
            section.repeat(66_000 / section.len() + 1)
        );
        let preview_64k = open(&c, &text_64k);
        assert!(preview_64k.skill.compatible());
        assert!(preview_64k.skill.blocks.is_empty());
        assert!(preview_64k.skill.instructions.len() > 64 * 1024);
    }

    #[test]
    fn changed_content_never_reuses_the_installed_version() {
        let mut c = catalog(Memory::default());
        let first = open(&c, PLAIN);
        c.install(&first);
        let conflict = open(&c, &PLAIN.replace("curtas", "longas"));
        assert_eq!(conflict.installed.as_ref().map(|s| s.version), Some(2));
        assert_eq!(conflict.skill.version, 3);
        assert!(!conflict.unchanged());
        assert!(open(&c, PLAIN).unchanged());
    }

    #[test]
    fn a_built_in_name_is_reserved_and_empty_text_is_refused() {
        let c = catalog(Memory::default());
        let reserved = c.preview("---\nname: Grill Me\n---\nx", None);
        assert_eq!(reserved, Err(ImportError::ReservedName));
        assert_eq!(c.preview("  \n", None), Err(ImportError::Empty));
        assert_eq!(
            c.preview("---\nname: X\n---\n", None),
            Err(ImportError::Empty)
        );
    }

    #[test]
    fn bad_files_are_kept_and_newer_ones_are_not_overwritten() {
        let broken = Memory {
            bytes: Some("não é json".as_bytes().to_vec()),
            ..Default::default()
        };
        let recovered = catalog(broken);
        assert_eq!(recovered.status(), CatalogStatus::Recovered);
        assert_eq!(recovered.file.quarantined, 1);

        let bytes = b"{\"schema\":9,\"skills\":[]}".to_vec();
        let mut c = catalog(Memory {
            bytes: Some(bytes.clone()),
            ..Default::default()
        });
        assert_eq!(c.status(), CatalogStatus::NewerVersion);
        let preview = open(&c, PLAIN);
        assert!(!c.install(&preview));
        assert_eq!(c.file.bytes, Some(bytes));
    }

    #[test]
    fn a_failed_save_keeps_the_previous_catalog() {
        let mut c = catalog(Memory::default());
        let preview = open(&c, PLAIN);
        c.file.fail = true;
        assert!(!c.install(&preview));
        assert!(c.imported().is_empty());
        assert_eq!(c.status(), CatalogStatus::SaveFailed);
        c.file.fail = false;
        assert!(c.install(&preview));
    }

    #[test]
    fn new_requirements_in_the_header_are_a_change_and_secrets_never_reach_the_file() {
        let mut c = SkillCatalog::load(Memory::default(), |t: &str| t.replace("SEGREDO", "***"));
        let plain = "---\nname: Tom\n---\nFale pouco. SEGREDO";
        let first = open(&c, plain);
        assert!(c.install(&first));
        let disk = String::from_utf8(c.file.bytes.clone().expect("gravado")).expect("utf-8");
        assert!(!disk.contains("SEGREDO"));
        assert!(open(&c, plain).unchanged());
        let tools = open(
            &c,
            "---\nname: Tom\nallowed-tools: Bash\n---\nFale pouco. SEGREDO",
        );
        assert!(!tools.unchanged());
        assert_eq!(tools.skill.version, 2);
        assert!(
            !open(&c, "Rode assim:\n\n    perl helper\n")
                .skill
                .compatible()
        );
        assert!(!open(&c, "Use `python3 -m x` antes.").skill.compatible());
        let prose = "Escreva em português. Node é um ambiente; git é outro.";
        assert!(open(&c, prose).skill.compatible());
    }

    #[test]
    fn the_disk_file_round_trips_and_keeps_a_copy_of_unreadable_content() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, "lixo").expect("escreve");
        let mut c = SkillCatalog::load(DiskSkillFile(path.clone()), str::to_string);
        assert_eq!(c.status(), CatalogStatus::Recovered);
        assert_eq!(std::fs::read_dir(dir.path()).expect("lista").count(), 1);
        let preview = c.preview(PLAIN, None).expect("prévia");
        assert!(c.install(&preview));
        let again = SkillCatalog::load(DiskSkillFile(path), str::to_string);
        assert!(again.imported() == [preview.skill]);
    }

    #[test]
    fn built_in_v2_digests_match_fixed_cross_platform_values() {
        let q = built_in()
            .iter()
            .find(|s| s.id == QUESTIONNAIRE)
            .expect("questionario");
        let g = built_in()
            .iter()
            .find(|s| s.id == GRILL_ME)
            .expect("grill-me");
        let p = built_in().iter().find(|s| s.id == PLAN).expect("planejar");
        assert_eq!(q.version, 2);
        assert_eq!(g.version, 2);
        assert_eq!(p.version, 2);
        assert_eq!(q.digest(), "8b1a9fdfbb62a2f6");
        assert_eq!(g.digest(), "2267c45438736f05");
        assert_eq!(p.digest(), "a8694456c61613e3");
        assert_eq!(
            skill_digest(&q.instructions.replace('\n', "\r\n")),
            "8b1a9fdfbb62a2f6"
        );
        assert_eq!(
            skill_digest(&p.instructions.replace('\n', "\r\n")),
            "a8694456c61613e3"
        );
    }

    #[test]
    fn s11_s13_s14_built_in_digests_match_fixed_cross_platform_values() {
        let assess = built_in()
            .iter()
            .find(|s| s.id == ASSESS)
            .expect("avaliar-ideia");
        let bug = built_in()
            .iter()
            .find(|s| s.id == INVESTIGATE_BUG)
            .expect("investigar-bug");
        let quality = built_in()
            .iter()
            .find(|s| s.id == QUALITY_REVIEW)
            .expect("revisar-qualidade");
        assert_eq!(assess.version, 1);
        assert_eq!(bug.version, 1);
        assert_eq!(quality.version, 1);
        assert_eq!(assess.digest(), "273c8c31811598ff");
        assert_eq!(bug.digest(), "92e03513a8b901b4");
        assert_eq!(quality.digest(), "4aee46e9dd52295c");
        assert_eq!(
            skill_digest(&assess.instructions.replace('\n', "\r\n")),
            "273c8c31811598ff"
        );
        assert_eq!(
            skill_digest(&bug.instructions.replace('\n', "\r\n")),
            "92e03513a8b901b4"
        );
        assert_eq!(
            skill_digest(&quality.instructions.replace('\n', "\r\n")),
            "4aee46e9dd52295c"
        );
    }

    #[test]
    fn previous_keeps_only_last_replaced_version_and_is_removed_with_skill() {
        let mut c = catalog(Memory::default());
        let v1 = open(&c, "---\nname: Tom\nversion: 1\n---\nTexto v1.");
        assert!(c.install(&v1));
        assert!(c.previous().is_empty());

        let v2 = open(&c, "---\nname: Tom\nversion: 2\n---\nTexto v2.");
        assert!(c.install(&v2));
        assert_eq!(c.previous().len(), 1);
        assert_eq!(c.find_previous("tom").map(|s| s.version), Some(1));

        let v3 = open(&c, "---\nname: Tom\nversion: 3\n---\nTexto v3.");
        assert!(c.install(&v3));
        assert_eq!(c.previous().len(), 1);
        assert_eq!(c.find_previous("tom").map(|s| s.version), Some(2));

        let reloaded = catalog(c.file);
        assert_eq!(reloaded.find_previous("tom").map(|s| s.version), Some(2));
        let mut reloaded = reloaded;
        assert!(reloaded.remove("tom"));
        assert!(reloaded.imported().is_empty());
        assert!(reloaded.previous().is_empty());
    }

    #[test]
    fn resolve_distinguishes_matched_changed_unknown_version_and_unavailable() {
        let mut c = catalog(Memory::default());
        let v1 = open(&c, "---\nname: Tom\nversion: 1\n---\nTexto v1.");
        assert!(c.install(&v1));
        let v1_ref = v1.skill.skill_ref();
        assert!(matches!(
            c.resolve(&v1_ref, false),
            SkillResolution::Matched {
                using_previous: false,
                ..
            }
        ));

        let legacy_ref = SkillRef {
            id: "tom".into(),
            version: 1,
            digest: None,
        };
        assert!(matches!(
            c.resolve(&legacy_ref, false),
            SkillResolution::UnknownVersion { .. }
        ));

        let v2 = open(&c, "---\nname: Tom\nversion: 2\n---\nTexto v2.");
        assert!(c.install(&v2));
        assert!(matches!(
            c.resolve(&v1_ref, false),
            SkillResolution::Changed {
                previous: Some(prev),
                ..
            } if prev.instructions == "Texto v1."
        ));
        assert!(matches!(
            c.resolve(&v1_ref, true),
            SkillResolution::Matched {
                skill,
                using_previous: true
            } if skill.instructions == "Texto v1."
        ));

        assert!(c.remove("tom"));
        assert_eq!(c.resolve(&v1_ref, true), SkillResolution::Unavailable);
    }

    #[test]
    fn c3_1_legacy_catalog_json_without_new_fields_decodes_and_preserves_ref() {
        let legacy_json = r#"{
            "schema": 1,
            "skills": [{
                "id": "legada",
                "version": 3,
                "name": "Legada",
                "description": "Resumo antigo",
                "instructions": "Faça X.",
                "license": "MIT",
                "source": "legada.md",
                "language": "pt-BR",
                "blocks": []
            }]
        }"#;
        let c = catalog(Memory {
            bytes: Some(legacy_json.as_bytes().to_vec()),
            ..Default::default()
        });
        assert_eq!(c.status(), CatalogStatus::Ready);
        let s = c.find("legada").expect("skill legada");
        assert_eq!(s.version, 3);
        assert_eq!(s.license.as_deref(), Some("MIT"));
        assert_eq!(s.source.as_deref(), Some("legada.md"));
        assert!(s.when_to_use.is_empty());
        assert!(s.when_not_to_use.is_empty());
        assert!(s.inputs.is_empty());
        assert!(s.outputs.is_empty());
        assert!(s.conflicts_with.is_empty());
        assert!(s.availability.user_invocable);
        assert!(s.availability.model_selectable);
        assert!(!s.availability.agent_preload);
        assert!(c.usable(&s.skill_ref(), false).is_some());
    }

    #[test]
    fn c3_2_context_filter_applies_invocation_scope_target_and_paths() {
        let c = catalog(Memory::default());
        let md = "---\nname: Docs Polisher\nuser-invocable: false\nmodel-selectable: true\nagent-preload: true\nscopes: docs, cli\ntargets: claude-code, codex\npaths: docs/**/*.md\n---\nMelhore documentação Markdown.";
        let preview = open(&c, md);
        let s = &preview.skill;
        assert!(!s.availability.user_invocable);
        assert!(s.availability.model_selectable);
        assert!(s.availability.agent_preload);

        assert_eq!(
            s.matches_context(&SkillContextFilter {
                invocation: Some(SkillInvocationKind::UserMenu),
                ..Default::default()
            }),
            Err(ContextExclusionReason::NotUserInvocable)
        );
        assert!(matches!(
            s.matches_context(&SkillContextFilter {
                invocation: Some(SkillInvocationKind::ModelAuto),
                scope: Some("docs".into()),
                target: Some("claude-code".into()),
                active_paths: vec!["docs/guide/intro.md".into()],
            }),
            Ok(())
        ));
        assert!(matches!(
            s.matches_context(&SkillContextFilter {
                invocation: Some(SkillInvocationKind::ModelAuto),
                scope: Some("backend".into()),
                target: Some("claude-code".into()),
                active_paths: vec!["docs/guide/intro.md".into()],
            }),
            Err(ContextExclusionReason::ScopeMismatch { .. })
        ));
        assert!(matches!(
            s.matches_context(&SkillContextFilter {
                invocation: Some(SkillInvocationKind::ModelAuto),
                scope: Some("docs".into()),
                target: Some("android".into()),
                active_paths: vec!["docs/guide/intro.md".into()],
            }),
            Err(ContextExclusionReason::TargetMismatch { .. })
        ));
        assert!(matches!(
            s.matches_context(&SkillContextFilter {
                invocation: Some(SkillInvocationKind::ModelAuto),
                scope: Some("docs".into()),
                target: Some("codex".into()),
                active_paths: vec!["src/main.rs".into()],
            }),
            Err(ContextExclusionReason::PathMismatch { .. })
        ));
    }

    #[test]
    fn c3_4_built_in_skills_have_structured_metadata_and_conflicts() {
        for skill in built_in() {
            assert!(
                !skill.when_to_use.is_empty(),
                "when_to_use vazio em {}",
                skill.id
            );
            assert!(
                !skill.when_not_to_use.is_empty(),
                "when_not_to_use vazio em {}",
                skill.id
            );
            assert!(!skill.inputs.is_empty(), "inputs vazio em {}", skill.id);
            assert!(!skill.outputs.is_empty(), "outputs vazio em {}", skill.id);
        }
        let rev = built_in().iter().find(|s| s.id == REVIEW).unwrap();
        let qual = built_in().iter().find(|s| s.id == QUALITY_REVIEW).unwrap();
        assert!(rev.conflicts_with_skill(qual));
        assert!(qual.conflicts_with_skill(rev));
    }

    #[test]
    fn c3_5_local_references_reject_external_or_parent_paths_and_respect_budget() {
        assert!(validate_local_reference_path("examples/good.md"));
        assert!(!validate_local_reference_path("https://example.com/a.md"));
        assert!(!validate_local_reference_path("http://example.com/a.md"));
        assert!(!validate_local_reference_path("file:///etc/passwd"));
        assert!(!validate_local_reference_path("../secret.md"));
        assert!(!validate_local_reference_path("a/../b.md"));
        assert!(!validate_local_reference_path("/etc/passwd"));
        assert!(!validate_local_reference_path("C:\\Windows\\system32"));

        let refs = vec![
            SkillReference {
                id: "ex1".into(),
                label: "Curto".into(),
                content: "A".repeat(40),
                is_example: true,
            },
            SkillReference {
                id: "ex2".into(),
                label: "Grande".into(),
                content: "B".repeat(200),
                is_example: false,
            },
        ];
        let sel = select_references_within_budget(
            &refs,
            &["ex1".into(), "ex2".into(), "missing".into()],
            100,
        );
        assert_eq!(sel.included.len(), 1);
        assert_eq!(sel.included[0].id, "ex1");
        assert_eq!(sel.omitted_for_budget, vec!["ex2"]);
        assert_eq!(sel.missing_ids, vec!["missing"]);
    }

    #[test]
    fn c3_6_audit_catalog_detects_missing_duplicates_conflicts_and_targets() {
        let mut list = built_in().to_vec();
        // Duplicata intencional para testar diagnóstico.
        let mut dup = list[0].clone();
        dup.availability.targets = vec!["claude-code".into()];
        list.push(dup);

        let findings = audit_catalog(
            &list,
            &[QUESTIONNAIRE, "skill-ausente"],
            Some("android"),
            Lang::PtBr,
        );
        assert!(findings.iter().any(|f| f.kind == CatalogAuditKind::Missing));
        assert!(
            findings
                .iter()
                .any(|f| f.kind == CatalogAuditKind::DuplicateId)
        );
        assert!(
            findings
                .iter()
                .any(|f| f.kind == CatalogAuditKind::Conflict)
        );
        assert!(
            findings
                .iter()
                .any(|f| f.kind == CatalogAuditKind::IncompatibleTarget)
        );
    }
}
