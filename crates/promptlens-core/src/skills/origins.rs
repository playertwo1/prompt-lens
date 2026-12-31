//! Registro único de origem de cada instrução (S15) para editor e conversa.
//!
//! A mesma função monta o prompt de sistema efetivamente enviado e o registro `origins`,
//! mantendo exatamente a precedência de [`crate::rules::applicable_rules`] e
//! [`SkillCatalog::resolve`]. Nunca grava nem expõe caminho absoluto, credencial ou corpo.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::context::secrets::redact_secrets;
use crate::i18n::Lang;
use crate::prompts::{SKILLS_WITH_SWARM_GUIDANCE, Style, SystemPromptInput, build_system_prompt};
use crate::rules::{Rule, Structure, rule_applies};
use crate::swarm::{SwarmSelectionMode, try_build_swarm_system_directive};

use super::catalog::{Skill, SkillCatalog, SkillFile, SkillOrigin, SkillResolution, skill_digest};
use super::enhance::{SkillSelectionMode, try_build_skill_system_directive};
use super::protocol::system_prompt;
use super::sections::{self, SectionApplyResult, SkillSectionOverride};
use super::session::SkillState;

/// Tipo da instrução resolvida (contrato S15, compartilhado com Android).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginKind {
    InstrucaoInterna,
    Skill,
    RegraProjeto,
    AlteracaoUsuario,
}

impl OriginKind {
    /// Nome estável usado no JSON e no `Debug`.
    pub const fn wire(self) -> &'static str {
        match self {
            Self::InstrucaoInterna => "instrucao_interna",
            Self::Skill => "skill",
            Self::RegraProjeto => "regra_projeto",
            Self::AlteracaoUsuario => "alteracao_usuario",
        }
    }
}

/// Origem da instrução resolvida (contrato S15, compartilhado com Android).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriginSource {
    Embutida,
    Importada,
    Projeto,
    Usuario,
    Indisponivel,
}

impl OriginSource {
    /// Nome estável usado no JSON e no `Debug`.
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Embutida => "embutida",
            Self::Importada => "importada",
            Self::Projeto => "projeto",
            Self::Usuario => "usuario",
            Self::Indisponivel => "indisponivel",
        }
    }
}

/// Códigos curtos de motivo de escolha ou descarte, traduzidos na interface.
pub mod reason {
    pub const PADRAO_EMBUTIDO: &str = "padrao_embutido";
    pub const ESTRUTURA_SELECIONADA: &str = "estrutura_selecionada";
    pub const SKILL_ATIVA: &str = "skill_ativa";
    pub const ENXAME_ATIVO: &str = "enxame_ativo";
    pub const DIRETIVAS_HARMONIA: &str = "diretivas_harmonia";
    pub const VERSAO_FIXADA: &str = "versao_fixada";
    pub const REGRA_PROJETO: &str = "regra_projeto";
    pub const REGRA_GLOBAL: &str = "regra_global";
    pub const ALTERACAO_USUARIO: &str = "alteracao_usuario";
    pub const FONTE_INDISPONIVEL: &str = "fonte_indisponivel";
    pub const ARQUIVO_REMOVIDO: &str = "arquivo_removido";
    pub const VERSAO_ANTERIOR: &str = "versao_anterior";
    pub const VERSAO_MAIS_NOVA_IGNORADA: &str = "versao_mais_nova_ignorada";
    pub const DESATIVADA: &str = "desativada";
    pub const OUTRO_PROJETO: &str = "outro_projeto";
    pub const INCOMPATIVEL: &str = "incompativel";
    pub const SECAO_CONFLITO: &str = "secao_conflito";
}

/// Alternativa descartada durante a resolução de uma instrução.
/// Nunca guarda caminho absoluto, credencial ou corpo.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscardedOrigin {
    pub id: String,
    pub source: OriginSource,
    pub reason: String,
}

impl fmt::Debug for DiscardedOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "DiscardedOrigin(id={}, source={}, reason={})",
            sanitize_origin_id(&self.id, redact_secrets),
            self.source.wire(),
            self.reason
        )
    }
}

/// Registro de origem de uma instrução montada no envio (S15).
/// Nunca guarda caminho absoluto, credencial ou corpo.
/// Itens com `source == OriginSource::Indisponivel` ficam fora dos ativos e fora do prompt.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstructionOrigin {
    pub id: String,
    pub kind: OriginKind,
    pub source: OriginSource,
    pub revision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub reason: String,
    #[serde(default)]
    pub discarded: Vec<DiscardedOrigin>,
}

impl InstructionOrigin {
    /// Verdadeiro somente quando a fonte foi confirmada e entrou no envio.
    pub const fn is_active(&self) -> bool {
        !matches!(self.source, OriginSource::Indisponivel)
    }
}

impl fmt::Debug for InstructionOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "InstructionOrigin(id={}, kind={}, source={}, revision={}, reason={}, discarded={})",
            sanitize_origin_id(&self.id, redact_secrets),
            self.kind.wire(),
            self.source.wire(),
            self.revision,
            self.reason,
            self.discarded.len()
        )
    }
}

/// Resultado da resolução conjunta de regras aplicáveis e origens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRules {
    pub active_texts: Vec<String>,
    pub raw_active_texts: Vec<String>,
    pub origins: Vec<InstructionOrigin>,
}

/// Resultado da resolução conjunta de prompt de sistema e origens para uma conversa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPrompt {
    pub system: Option<String>,
    pub origins: Vec<InstructionOrigin>,
}

/// Entradas para montar prompt de sistema e origens do editor na mesma função.
pub struct EditorResolutionInput<'a> {
    pub rules: &'a [Rule],
    pub workspace: &'a str,
    pub project_key: Option<&'a str>,
    pub project_name: Option<&'a str>,
    pub project_accessible: bool,
    pub mode_id: &'a str,
    pub style: Style,
    pub structure: Option<&'a Structure>,
    pub agent: Option<&'a str>,
    pub output_language: &'a str,
    pub request_for_lang: &'a str,
    pub custom_instructions: &'a str,
    pub mask_rule_texts: bool,
    pub skill_mode: &'a SkillSelectionMode,
    pub skill_catalog: &'a [Skill],
    pub swarm_mode: &'a SwarmSelectionMode,
    pub lang: Lang,
}

/// Resultado da resolução conjunta de prompt de sistema, regras ativas e origens do editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedEditor {
    pub system: String,
    pub active_rules: Vec<String>,
    pub raw_active_rules: Vec<String>,
    pub origins: Vec<InstructionOrigin>,
}

/// Origens que vêm de fora das escolhas de rascunho (modo e estrutura) do editor.
pub fn external_origins(origins: &[InstructionOrigin]) -> Vec<&InstructionOrigin> {
    origins
        .iter()
        .filter(|o| o.kind != OriginKind::InstrucaoInterna)
        .collect()
}

/// Verdadeiro se projeto ou regras externas mudaram em relação à última prévia vista no editor.
/// Modo e estrutura são escolhas do rascunho e não pedem revisão.
pub fn editor_origins_changed(
    previewed_project: Option<&str>,
    previewed: &[InstructionOrigin],
    current_project: Option<&str>,
    current: &[InstructionOrigin],
) -> bool {
    previewed_project != current_project || external_origins(previewed) != external_origins(current)
}

/// Sanitiza um identificador para nunca expor caminho absoluto, URI ou credencial.
/// Extrai apenas o segmento final quando houver separador de caminho.
pub fn sanitize_origin_id(raw: &str, mask: impl Fn(&str) -> String) -> String {
    let masked = mask(raw);
    let stripped = strip_path_and_scheme(masked.trim());
    let clean: String = collapse_controls(&stripped, '-')
        .trim()
        .chars()
        .take(80)
        .collect();
    if clean.is_empty() {
        "origem".to_string()
    } else {
        clean
    }
}

/// Sanitiza o rótulo de projeto para exibição e JSON: no Windows a chave é um caminho,
/// então grava apenas o nome da pasta, nunca caminho absoluto, URI ou credencial.
pub fn sanitize_project_label(raw: Option<&str>, mask: impl Fn(&str) -> String) -> Option<String> {
    let input = raw?.trim();
    if input.is_empty() {
        return None;
    }
    let masked = mask(input);
    let masked = masked.trim();
    let without_local = masked.strip_prefix("local:").unwrap_or(masked);
    let stripped = if looks_like_path_or_uri(without_local) {
        strip_path_and_scheme(without_local)
    } else {
        without_local.to_string()
    };
    let clean: String = collapse_controls(&stripped, ' ')
        .trim()
        .chars()
        .take(60)
        .collect();
    (!clean.is_empty()).then_some(clean)
}

fn has_windows_drive_prefix(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b.len() == 2 || b[2] == b'\\' || b[2] == b'/')
}

fn uri_scheme_end(s: &str) -> Option<usize> {
    let idx = s.find("://")?;
    let scheme = &s[..idx];
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
    {
        Some(idx + 3)
    } else {
        None
    }
}

fn looks_like_path_or_uri(value: &str) -> bool {
    has_windows_drive_prefix(value)
        || uri_scheme_end(value).is_some()
        || value.starts_with('/')
        || value.starts_with("\\\\")
        || value.contains('/')
        || value.contains('\\')
}

fn strip_path_and_scheme(value: &str) -> String {
    let mut s = value;
    if let Some(after) = uri_scheme_end(s) {
        s = &s[after..];
    }
    s = s.trim_start_matches(['\\', '/']);
    if has_windows_drive_prefix(s) {
        s = &s[2..];
    }
    s = s.trim_start_matches(['\\', '/']);
    if s.contains('/') || s.contains('\\') {
        s = s
            .split(['/', '\\'])
            .rfind(|part| !part.is_empty())
            .unwrap_or("");
    }
    if s.contains(':')
        && !s.starts_with("editor:")
        && !s.starts_with("structure:")
        && !s.starts_with("skill:")
        && !s.starts_with("swarm:")
        && !s.starts_with("directives:")
    {
        let tail = s.rsplit_once(':').map_or("", |(_, right)| right);
        s = tail;
    }
    s.to_string()
}

fn collapse_controls(value: &str, replacement: char) -> String {
    let mut out = String::with_capacity(value.len());
    let mut in_ctrl = false;
    for ch in value.chars() {
        if ch.is_control() {
            if !in_ctrl {
                out.push(replacement);
                in_ctrl = true;
            }
        } else {
            in_ctrl = false;
            out.push(ch);
        }
    }
    out
}

/// Resolve regras aplicáveis e monta suas origens no mesmo passo.
/// `active_texts` mantém exatamente a ordem e precedência de `applicable_rules(rules, workspace, project_key)`.
/// Arquivos em `unavailable_files` entram como [`OriginSource::Indisponivel`], fora de `active_texts`.
pub fn resolve_rules(
    rules: &[Rule],
    workspace: &str,
    project_key: Option<&str>,
    project_name: Option<&str>,
    unavailable_files: &[String],
    mask: impl Fn(&str) -> String,
) -> ResolvedRules {
    let safe_project =
        project_key.and_then(|key| sanitize_project_label(project_name.or(Some(key)), &mask));
    let mut active_texts = Vec::new();
    let mut raw_active_texts = Vec::new();
    let mut active_origins = Vec::new();
    let mut discarded_project = Vec::new();
    let mut discarded_global = Vec::new();

    for rule in rules {
        let trimmed = rule.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let is_project_rule = !rule.scope.is_empty();
        let applies = rule_applies(rule, workspace, project_key);
        let safe_id = sanitize_origin_id(&rule.id, &mask);
        if !rule.enabled {
            if is_project_rule && applies {
                discarded_project.push(DiscardedOrigin {
                    id: safe_id,
                    source: OriginSource::Projeto,
                    reason: reason::DESATIVADA.to_string(),
                });
            } else if !is_project_rule && applies {
                discarded_global.push(DiscardedOrigin {
                    id: safe_id,
                    source: OriginSource::Usuario,
                    reason: reason::DESATIVADA.to_string(),
                });
            }
        } else if !applies {
            if is_project_rule {
                discarded_project.push(DiscardedOrigin {
                    id: safe_id,
                    source: OriginSource::Projeto,
                    reason: reason::OUTRO_PROJETO.to_string(),
                });
            }
        } else {
            let masked_text = mask(trimmed);
            let digest = skill_digest(&masked_text);
            active_texts.push(masked_text);
            raw_active_texts.push(trimmed.to_string());
            if is_project_rule {
                active_origins.push(InstructionOrigin {
                    id: safe_id,
                    kind: OriginKind::RegraProjeto,
                    source: OriginSource::Projeto,
                    revision: digest,
                    project: safe_project.clone(),
                    reason: reason::REGRA_PROJETO.to_string(),
                    discarded: Vec::new(),
                });
            } else {
                active_origins.push(InstructionOrigin {
                    id: safe_id,
                    kind: OriginKind::AlteracaoUsuario,
                    source: OriginSource::Usuario,
                    revision: digest,
                    project: None,
                    reason: reason::REGRA_GLOBAL.to_string(),
                    discarded: Vec::new(),
                });
            }
        }
    }

    attach_discarded(&mut active_origins, discarded_project, discarded_global);

    let mut seen_unavailable = HashSet::new();
    for file_id in unavailable_files {
        if !seen_unavailable.insert(file_id.as_str()) {
            continue;
        }
        active_origins.push(InstructionOrigin {
            id: sanitize_origin_id(file_id, &mask),
            kind: OriginKind::RegraProjeto,
            source: OriginSource::Indisponivel,
            revision: String::new(),
            project: safe_project.clone(),
            reason: reason::ARQUIVO_REMOVIDO.to_string(),
            discarded: Vec::new(),
        });
    }

    ResolvedRules {
        active_texts,
        raw_active_texts,
        origins: active_origins,
    }
}

fn attach_discarded(
    origins: &mut [InstructionOrigin],
    discarded_project: Vec<DiscardedOrigin>,
    discarded_global: Vec<DiscardedOrigin>,
) {
    let mut project_pending = Some(discarded_project).filter(|v| !v.is_empty());
    let mut global_pending = Some(discarded_global).filter(|v| !v.is_empty());
    for item in origins {
        if item.kind == OriginKind::RegraProjeto
            && let Some(list) = project_pending.take()
        {
            item.discarded.extend(list);
        } else if item.kind == OriginKind::AlteracaoUsuario
            && let Some(list) = global_pending.take()
        {
            item.discarded.extend(list);
        }
        if project_pending.is_none() && global_pending.is_none() {
            break;
        }
    }
}

/// Resolve o prompt de sistema da conversa e o registro `origins` na mesma função.
/// Vinculado diretamente a [`SkillCatalog::resolve`] (S8), [`sections::apply`] (S16) e [`resolve_rules`].
#[expect(
    clippy::too_many_arguments,
    reason = "conversation prompt, section override, and origins share a single resolution path"
)]
pub fn resolve_conversation<F: SkillFile>(
    skill_state: &SkillState,
    catalog: &SkillCatalog<F>,
    rules: &[Rule],
    project_key: Option<&str>,
    project_name: Option<&str>,
    unavailable_files: &[String],
    mark: &str,
    section_override: Option<&SkillSectionOverride>,
) -> ResolvedPrompt {
    let mask = |text: &str| catalog.mask(text);
    let safe_project =
        project_key.and_then(|key| sanitize_project_label(project_name.or(Some(key)), mask));
    let mut origins = Vec::new();
    let mut skill_prompt = None;

    if let Some(skill_ref) = &skill_state.skill {
        match catalog.resolve(skill_ref, skill_state.skill_pinned) {
            SkillResolution::Matched {
                skill,
                using_previous,
            } => {
                let mut script = skill.clone();
                if script.origin == SkillOrigin::Imported {
                    script.instructions = catalog.mask(&script.instructions);
                }
                let section_result = sections::apply(
                    &script.id,
                    &script.instructions,
                    project_key,
                    section_override,
                );
                let effective_instructions = match &section_result {
                    SectionApplyResult::Applied { text, .. } => text.clone(),
                    SectionApplyResult::Conflict { base_text, .. } => base_text.clone(),
                    SectionApplyResult::Unchanged { text } => text.clone(),
                };
                script.instructions = effective_instructions;
                skill_prompt = Some(system_prompt(&script, skill_state.interview.as_ref(), mark));
                let source = match skill.origin {
                    SkillOrigin::BuiltIn => OriginSource::Embutida,
                    SkillOrigin::Imported => OriginSource::Importada,
                };
                let mut discarded = Vec::new();
                if using_previous {
                    if let Some(newer) = catalog.find(&skill.id) {
                        discarded.push(DiscardedOrigin {
                            id: sanitize_origin_id(&newer.id, mask),
                            source: match newer.origin {
                                SkillOrigin::BuiltIn => OriginSource::Embutida,
                                SkillOrigin::Imported => OriginSource::Importada,
                            },
                            reason: reason::VERSAO_MAIS_NOVA_IGNORADA.to_string(),
                        });
                    }
                } else if let Some(prev) = catalog.find_previous(&skill.id) {
                    discarded.push(DiscardedOrigin {
                        id: sanitize_origin_id(&prev.id, mask),
                        source: match prev.origin {
                            SkillOrigin::BuiltIn => OriginSource::Embutida,
                            SkillOrigin::Imported => OriginSource::Importada,
                        },
                        reason: reason::VERSAO_ANTERIOR.to_string(),
                    });
                }
                if matches!(section_result, SectionApplyResult::Conflict { .. }) {
                    discarded.push(DiscardedOrigin {
                        id: sanitize_origin_id(sections::ORIGIN_ID, mask),
                        source: OriginSource::Usuario,
                        reason: reason::SECAO_CONFLITO.to_string(),
                    });
                }
                origins.push(InstructionOrigin {
                    id: sanitize_origin_id(&skill.id, mask),
                    kind: OriginKind::Skill,
                    source,
                    revision: skill.digest(),
                    project: safe_project.clone(),
                    reason: if using_previous {
                        reason::VERSAO_FIXADA
                    } else {
                        reason::SKILL_ATIVA
                    }
                    .to_string(),
                    discarded,
                });
                if let SectionApplyResult::Applied {
                    replacement_digest, ..
                } = section_result
                {
                    origins.push(InstructionOrigin {
                        id: sanitize_origin_id(sections::ORIGIN_ID, mask),
                        kind: OriginKind::AlteracaoUsuario,
                        source: OriginSource::Usuario,
                        revision: replacement_digest,
                        project: safe_project.clone(),
                        reason: reason::ALTERACAO_USUARIO.to_string(),
                        discarded: Vec::new(),
                    });
                }
            }
            SkillResolution::Unavailable => {
                let incompatible = catalog.find(&skill_ref.id).is_some_and(|s| !s.compatible());
                origins.push(InstructionOrigin {
                    id: sanitize_origin_id(&skill_ref.id, mask),
                    kind: OriginKind::Skill,
                    source: OriginSource::Indisponivel,
                    revision: String::new(),
                    project: safe_project.clone(),
                    reason: if incompatible {
                        reason::INCOMPATIVEL
                    } else {
                        reason::FONTE_INDISPONIVEL
                    }
                    .to_string(),
                    discarded: Vec::new(),
                });
            }
            SkillResolution::Changed { .. } | SkillResolution::UnknownVersion { .. } => {
                origins.push(InstructionOrigin {
                    id: sanitize_origin_id(&skill_ref.id, mask),
                    kind: OriginKind::Skill,
                    source: OriginSource::Indisponivel,
                    revision: skill_ref.digest.clone().unwrap_or_default(),
                    project: safe_project.clone(),
                    reason: reason::FONTE_INDISPONIVEL.to_string(),
                    discarded: Vec::new(),
                });
            }
        }
    }

    // Regras antigas usam o nome do projeto como escopo, igual ao editor.
    let resolved_rules = resolve_rules(
        rules,
        project_name.unwrap_or_default(),
        project_key,
        project_name,
        unavailable_files,
        mask,
    );
    origins.extend(resolved_rules.origins);

    let rules_block = (!resolved_rules.active_texts.is_empty()).then(|| {
        let mut out = String::from("Regras aplicáveis:\n");
        for text in &resolved_rules.active_texts {
            out.push_str("- ");
            out.push_str(text);
            out.push('\n');
        }
        out.trim_end().to_string()
    });

    let system = match (skill_prompt, rules_block) {
        (Some(sp), Some(rb)) => Some(format!("{sp}\n\n{rb}")),
        (Some(sp), None) => Some(sp),
        (None, Some(rb)) => Some(rb),
        (None, None) => None,
    };

    ResolvedPrompt { system, origins }
}

/// Resolve o prompt de sistema, as regras ativas e o registro `origins` do editor na mesma função.
pub fn resolve_editor(input: &EditorResolutionInput<'_>) -> ResolvedEditor {
    let unavailable_files = if input.project_key.is_some() && !input.project_accessible {
        vec!["project-folder".to_string()]
    } else {
        Vec::new()
    };

    let resolved_rules = resolve_rules(
        input.rules,
        input.workspace,
        input.project_key,
        input.project_name,
        &unavailable_files,
        redact_secrets,
    );

    let raw_active_rules = resolved_rules.raw_active_texts;
    let active_rules = if input.mask_rule_texts {
        resolved_rules.active_texts
    } else {
        raw_active_rules.clone()
    };

    let safe_project = input
        .project_key
        .and_then(|key| sanitize_project_label(input.project_name.or(Some(key)), redact_secrets));

    let skill_directive = if input.skill_mode.is_off() {
        None
    } else {
        try_build_skill_system_directive(input.skill_mode, input.skill_catalog, input.lang)
            .ok()
            .flatten()
    };
    let swarm_directive = try_build_swarm_system_directive(input.swarm_mode, input.lang)
        .ok()
        .flatten();

    let system = build_system_prompt(&SystemPromptInput {
        target: crate::prompts::OptimizationTarget::UserPrompt,
        style: input.style,
        structure: input.structure,
        agent: input.agent,
        active_command: None,
        has_skills_catalog: false,
        language: input.output_language,
        request_for_lang: input.request_for_lang,
        custom: input.custom_instructions,
        rules: &active_rules,
        skill_directive: skill_directive.as_deref(),
        swarm_directive: swarm_directive.as_deref(),
    });

    let mut origins = Vec::with_capacity(4 + resolved_rules.origins.len());
    origins.push(InstructionOrigin {
        id: format!(
            "editor:{}",
            sanitize_origin_id(input.mode_id, redact_secrets)
        ),
        kind: OriginKind::InstrucaoInterna,
        source: OriginSource::Embutida,
        revision: skill_digest(&system),
        project: safe_project.clone(),
        reason: reason::PADRAO_EMBUTIDO.to_string(),
        discarded: Vec::new(),
    });
    if let Some(st) = input.structure {
        origins.push(InstructionOrigin {
            id: format!("structure:{}", sanitize_origin_id(&st.id, redact_secrets)),
            kind: OriginKind::InstrucaoInterna,
            source: OriginSource::Embutida,
            revision: skill_digest(&st.sections.join("\n")),
            project: safe_project.clone(),
            reason: reason::ESTRUTURA_SELECIONADA.to_string(),
            discarded: Vec::new(),
        });
    }
    append_editor_skill_origins(
        &mut origins,
        input.skill_mode,
        input.skill_catalog,
        skill_directive.as_deref(),
        safe_project.as_deref(),
    );
    append_editor_swarm_origins(
        &mut origins,
        input.swarm_mode,
        swarm_directive.as_deref(),
        safe_project.as_deref(),
    );
    if skill_directive.is_some() && swarm_directive.is_some() {
        origins.push(InstructionOrigin {
            id: "directives:harmony".to_string(),
            kind: OriginKind::InstrucaoInterna,
            source: OriginSource::Embutida,
            revision: skill_digest(SKILLS_WITH_SWARM_GUIDANCE),
            project: safe_project,
            reason: reason::DIRETIVAS_HARMONIA.to_string(),
            discarded: Vec::new(),
        });
    }
    origins.extend(resolved_rules.origins);

    ResolvedEditor {
        system,
        active_rules,
        raw_active_rules,
        origins,
    }
}

fn append_editor_skill_origins(
    origins: &mut Vec<InstructionOrigin>,
    mode: &SkillSelectionMode,
    catalog: &[Skill],
    directive: Option<&str>,
    safe_project: Option<&str>,
) {
    let project = safe_project.map(str::to_string);
    match mode {
        SkillSelectionMode::Off => {}
        SkillSelectionMode::Auto => {
            if let Some(text) = directive {
                origins.push(InstructionOrigin {
                    id: "skill:auto".to_string(),
                    kind: OriginKind::Skill,
                    source: OriginSource::Embutida,
                    revision: skill_digest(text),
                    project,
                    reason: reason::SKILL_ATIVA.to_string(),
                    discarded: Vec::new(),
                });
            }
        }
        SkillSelectionMode::Manual(raw_id) => {
            push_selected_skill_origin(origins, raw_id, catalog, project.as_deref());
        }
        SkillSelectionMode::Combined(raw_ids) => {
            let mut seen = HashSet::new();
            let mut count = 0usize;
            for raw_id in raw_ids {
                let trimmed = raw_id.trim();
                if trimmed.is_empty() || !seen.insert(trimmed) {
                    continue;
                }
                count += 1;
                push_selected_skill_origin(origins, trimmed, catalog, project.as_deref());
            }
            if count == 0 {
                origins.push(InstructionOrigin {
                    id: "skill:combined".to_string(),
                    kind: OriginKind::Skill,
                    source: OriginSource::Indisponivel,
                    revision: String::new(),
                    project,
                    reason: reason::FONTE_INDISPONIVEL.to_string(),
                    discarded: Vec::new(),
                });
            }
        }
    }
}

fn push_selected_skill_origin(
    origins: &mut Vec<InstructionOrigin>,
    raw_id: &str,
    catalog: &[Skill],
    safe_project: Option<&str>,
) {
    let trimmed = raw_id.trim();
    let safe_id = format!("skill:{}", sanitize_origin_id(trimmed, redact_secrets));
    let project = safe_project.map(str::to_string);
    if let Some(skill) = catalog
        .iter()
        .find(|s| s.id == trimmed && s.usable_for_prompt())
    {
        let source = match skill.origin {
            SkillOrigin::BuiltIn => OriginSource::Embutida,
            SkillOrigin::Imported => OriginSource::Importada,
        };
        origins.push(InstructionOrigin {
            id: format!("skill:{}", sanitize_origin_id(&skill.id, redact_secrets)),
            kind: OriginKind::Skill,
            source,
            revision: skill.digest(),
            project,
            reason: reason::SKILL_ATIVA.to_string(),
            discarded: Vec::new(),
        });
    } else {
        let incompatible = catalog
            .iter()
            .find(|s| s.id == trimmed)
            .is_some_and(|s| !s.compatible());
        origins.push(InstructionOrigin {
            id: safe_id,
            kind: OriginKind::Skill,
            source: OriginSource::Indisponivel,
            revision: String::new(),
            project,
            reason: if incompatible {
                reason::INCOMPATIVEL
            } else {
                reason::FONTE_INDISPONIVEL
            }
            .to_string(),
            discarded: Vec::new(),
        });
    }
}

fn append_editor_swarm_origins(
    origins: &mut Vec<InstructionOrigin>,
    mode: &SwarmSelectionMode,
    directive: Option<&str>,
    safe_project: Option<&str>,
) {
    let project = safe_project.map(str::to_string);
    match mode {
        SwarmSelectionMode::Off => {}
        SwarmSelectionMode::Auto => {
            if let Some(text) = directive {
                origins.push(InstructionOrigin {
                    id: "swarm:auto".to_string(),
                    kind: OriginKind::InstrucaoInterna,
                    source: OriginSource::Embutida,
                    revision: skill_digest(text),
                    project,
                    reason: reason::ENXAME_ATIVO.to_string(),
                    discarded: Vec::new(),
                });
            }
        }
        SwarmSelectionMode::Manual(template_id) => {
            if let Some(text) = directive {
                origins.push(InstructionOrigin {
                    id: format!(
                        "swarm:{}",
                        sanitize_origin_id(template_id.as_str(), redact_secrets)
                    ),
                    kind: OriginKind::InstrucaoInterna,
                    source: OriginSource::Embutida,
                    revision: skill_digest(text),
                    project,
                    reason: reason::ENXAME_ATIVO.to_string(),
                    discarded: Vec::new(),
                });
            }
        }
        SwarmSelectionMode::Combined(ids) => {
            let mut seen = HashSet::new();
            let unique: Vec<_> = ids.iter().copied().filter(|id| seen.insert(*id)).collect();
            if unique.is_empty() {
                origins.push(InstructionOrigin {
                    id: "swarm:combined".to_string(),
                    kind: OriginKind::InstrucaoInterna,
                    source: OriginSource::Indisponivel,
                    revision: String::new(),
                    project,
                    reason: reason::FONTE_INDISPONIVEL.to_string(),
                    discarded: Vec::new(),
                });
                return;
            }
            if let Some(text) = directive {
                let rev = skill_digest(text);
                for template_id in unique {
                    origins.push(InstructionOrigin {
                        id: format!(
                            "swarm:{}",
                            sanitize_origin_id(template_id.as_str(), redact_secrets)
                        ),
                        kind: OriginKind::InstrucaoInterna,
                        source: OriginSource::Embutida,
                        revision: rev.clone(),
                        project: project.clone(),
                        reason: reason::ENXAME_ATIVO.to_string(),
                        discarded: Vec::new(),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{applicable_rules, project_scope};
    use crate::skills::catalog::tests::Memory;
    use crate::skills::catalog::{ImportError, PLAN, QUESTIONNAIRE, built_in};
    use serde_json::Value;

    fn catalog() -> SkillCatalog<Memory> {
        SkillCatalog::load(Memory::default(), redact_secrets)
    }

    #[test]
    fn shared_fixture_origens_json_decodes_and_round_trips() {
        let raw = include_str!("../../../../docs/qa/spec-kit/fixtures/origens.json");
        let root: Value = serde_json::from_str(raw).expect("origens.json válido");
        let cases = root["cases"].as_array().expect("cases");
        assert_eq!(cases.len(), 3);

        let mut origins_cases = 0;
        for case in cases {
            if case["contract"] == "origins" {
                origins_cases += 1;
                let value = &case["value"];
                let decoded: Vec<InstructionOrigin> =
                    serde_json::from_value(value.clone()).expect("decodifica origins");
                assert_eq!(decoded.len(), 2);
                assert!(decoded[0].is_active());
                assert!(!decoded[1].is_active());
                assert_eq!(decoded[1].source, OriginSource::Indisponivel);
                let reencoded = serde_json::to_value(&decoded).expect("re-codifica origins");
                assert_eq!(&reencoded, value);
            } else if case["contract"] == "session_meta"
                && let Some(orig_val) = case["value"].get("origins")
            {
                let decoded: Vec<InstructionOrigin> =
                    serde_json::from_value(orig_val.clone()).expect("decodifica origins da sessão");
                assert_eq!(decoded.len(), 3);
                let reencoded = serde_json::to_value(&decoded).expect("re-codifica");
                assert_eq!(&reencoded, orig_val);
            }
        }
        assert_eq!(origins_cases, 1);
    }

    #[test]
    fn two_projects_same_skill_different_rules_keep_reserved_name_and_precedence() {
        let cat = catalog();
        // CPS15: importar nome reservado mantém a recusa.
        assert_eq!(
            cat.preview("---\nname: questionario\n---\nSobrescrever", None),
            Err(ImportError::ReservedName)
        );
        assert_eq!(
            cat.preview("---\nname: planejar\n---\nSobrescrever", None),
            Err(ImportError::ReservedName)
        );

        let shared_skill = built_in()
            .iter()
            .find(|s| s.id == QUESTIONNAIRE)
            .expect("questionario");
        let mut state = SkillState::default();
        state.skill = Some(shared_skill.skill_ref());

        let key_alpha = "c:/work/alpha";
        let key_beta = "c:/work/beta";
        let rules = vec![
            Rule {
                id: "r-global".into(),
                text: "Responda em português".into(),
                scope: String::new(),
                enabled: true,
            },
            Rule {
                id: "r-alpha".into(),
                text: "No Alpha, retenção máxima de 7 dias".into(),
                scope: project_scope(key_alpha),
                enabled: true,
            },
            Rule {
                id: "r-beta".into(),
                text: "No Beta, exportar em CSV simples".into(),
                scope: project_scope(key_beta),
                enabled: true,
            },
        ];

        let alpha = resolve_conversation(
            &state,
            &cat,
            &rules,
            Some(key_alpha),
            Some("Alpha"),
            &[],
            "m1",
            None,
        );
        let beta = resolve_conversation(
            &state,
            &cat,
            &rules,
            Some(key_beta),
            Some("Beta"),
            &[],
            "m1",
            None,
        );

        assert_ne!(alpha.origins, beta.origins);
        assert_ne!(alpha.system, beta.system);

        let alpha_rule = alpha
            .origins
            .iter()
            .find(|o| o.kind == OriginKind::RegraProjeto)
            .expect("regra alpha");
        let beta_rule = beta
            .origins
            .iter()
            .find(|o| o.kind == OriginKind::RegraProjeto)
            .expect("regra beta");
        assert_eq!(alpha_rule.id, "r-alpha");
        assert_eq!(alpha_rule.project.as_deref(), Some("Alpha"));
        assert_eq!(beta_rule.id, "r-beta");
        assert_eq!(beta_rule.project.as_deref(), Some("Beta"));
        assert_ne!(alpha_rule.revision, beta_rule.revision);
        assert!(
            alpha_rule
                .discarded
                .iter()
                .any(|d| d.id == "r-beta" && d.reason == reason::OUTRO_PROJETO)
        );
        assert!(
            beta_rule
                .discarded
                .iter()
                .any(|d| d.id == "r-alpha" && d.reason == reason::OUTRO_PROJETO)
        );

        // Precedência e ordem de `applicable_rules` não mudam.
        assert_eq!(
            applicable_rules(&rules, "", Some(key_alpha)),
            resolve_rules(
                &rules,
                "",
                Some(key_alpha),
                Some("Alpha"),
                &[],
                redact_secrets
            )
            .active_texts
        );
        assert_eq!(
            applicable_rules(&rules, "", Some(key_beta)),
            resolve_rules(
                &rules,
                "",
                Some(key_beta),
                Some("Beta"),
                &[],
                redact_secrets
            )
            .active_texts
        );
    }

    #[test]
    fn removed_file_and_removed_skill_are_unavailable_and_outside_prompt() {
        let mut cat = catalog();
        let preview = cat
            .preview(
                "---\nname: Skill Temporaria\n---\nTexto secreto da skill removida",
                Some("local"),
            )
            .expect("preview");
        assert!(cat.install(&preview));
        assert!(cat.remove(&preview.skill.id));

        let mut state = SkillState::default();
        state.skill = Some(preview.skill.skill_ref());

        let resolved = resolve_conversation(
            &state,
            &cat,
            &[],
            Some("c:/work/proj-x"),
            Some("Projeto X"),
            &["regras.md".into()],
            "m1",
            None,
        );

        assert!(resolved.origins.iter().all(|o| !o.is_active()));
        assert_eq!(resolved.origins.len(), 2);
        assert!(resolved.origins.iter().any(|o| {
            o.id == preview.skill.id
                && o.kind == OriginKind::Skill
                && o.source == OriginSource::Indisponivel
        }));
        assert!(resolved.origins.iter().any(|o| {
            o.id == "regras.md"
                && o.kind == OriginKind::RegraProjeto
                && o.source == OriginSource::Indisponivel
                && o.reason == reason::ARQUIVO_REMOVIDO
        }));
        assert_eq!(resolved.system, None);
    }

    #[test]
    fn never_exposes_windows_path_unix_path_uri_credential_or_body_in_json_or_debug() {
        let secret_token = "sk-proj-1234567890abcdef1234567890abcdef";
        let secret_body = "CORPO_SENSIVEL_NAO_DEVE_VAZAR_12345";
        let win_path = r"C:\Users\pessoa\segredos\meu-projeto";
        let unix_path = "/home/pessoa/privado/regras.md";

        let rules = vec![Rule {
            id: format!("{unix_path}-{secret_token}"),
            text: format!("{secret_body} {secret_token}"),
            scope: project_scope(win_path),
            enabled: true,
        }];

        let resolved = resolve_rules(
            &rules,
            "",
            Some(win_path),
            Some(win_path),
            &[],
            redact_secrets,
        );
        let origin = &resolved.origins[0];
        let json = serde_json::to_string(&resolved.origins).expect("json");
        let debug = format!("{origin:?}");

        for text in [
            json.as_str(),
            debug.as_str(),
            origin.id.as_str(),
            origin.project.as_deref().unwrap_or(""),
        ] {
            assert!(
                !text.to_ascii_lowercase().contains(r"c:\users"),
                "vazou caminho Windows em: {text}"
            );
            assert!(
                !text.contains("/home/pessoa"),
                "vazou caminho Unix em: {text}"
            );
            assert!(!text.contains(secret_token), "vazou credencial em: {text}");
            assert!(!text.contains(secret_body), "vazou corpo em: {text}");
        }
        assert_eq!(origin.project.as_deref(), Some("meu-projeto"));

        // Chave Windows com barras normais e URI também viram só o nome da pasta.
        assert_eq!(
            sanitize_project_label(
                Some("c:/users/notefael/projetos/prompt-lens"),
                redact_secrets
            )
            .as_deref(),
            Some("prompt-lens")
        );
        assert_eq!(
            sanitize_project_label(Some("file:///C:/Users/pessoa/app"), redact_secrets).as_deref(),
            Some("app")
        );
        // Sem chave de projeto, não cai para o nome.
        let no_key = resolve_rules(&rules, "", None, Some("Alpha"), &[], redact_secrets);
        assert!(no_key.active_texts.is_empty());
        assert!(no_key.origins.is_empty());
    }

    #[test]
    fn editor_resolution_handles_inaccessible_folder_and_mode_vs_external_changes() {
        let key_a = "c:/work/alpha";
        let key_b = "c:/work/beta";
        let rules = vec![
            Rule {
                id: "r-alpha".into(),
                text: "Use Rust idiomático".into(),
                scope: project_scope(key_a),
                enabled: true,
            },
            Rule {
                id: "r-beta".into(),
                text: "Use testes de integração".into(),
                scope: project_scope(key_b),
                enabled: true,
            },
        ];

        let base = resolve_editor(&EditorResolutionInput {
            rules: &rules,
            workspace: "Alpha",
            project_key: Some(key_a),
            project_name: Some("Alpha"),
            project_accessible: true,
            mode_id: "auto",
            style: Style::Balanced,
            structure: None,
            agent: None,
            output_language: "auto",
            request_for_lang: "pedido",
            custom_instructions: "",
            mask_rule_texts: true,
            skill_mode: &SkillSelectionMode::Off,
            skill_catalog: &[],
            swarm_mode: &SwarmSelectionMode::Off,
            lang: Lang::PtBr,
        });
        assert!(base.system.contains("Use Rust idiomático"));
        assert!(!base.system.contains("Use testes de integração"));

        // Trocar modo e estrutura não conta como mudança externa.
        let spec = crate::rules::find_structure("spec", &[]).expect("spec");
        let mode_changed = resolve_editor(&EditorResolutionInput {
            rules: &rules,
            workspace: "Alpha",
            project_key: Some(key_a),
            project_name: Some("Alpha"),
            project_accessible: true,
            mode_id: "bugfix",
            style: Style::Bugfix,
            structure: Some(&spec),
            agent: None,
            output_language: "auto",
            request_for_lang: "pedido",
            custom_instructions: "",
            mask_rule_texts: true,
            skill_mode: &SkillSelectionMode::Off,
            skill_catalog: &[],
            swarm_mode: &SwarmSelectionMode::Off,
            lang: Lang::PtBr,
        });
        assert!(!editor_origins_changed(
            Some(key_a),
            &base.origins,
            Some(key_a),
            &mode_changed.origins
        ));

        // Trocar projeto conta como mudança externa.
        let project_changed = resolve_editor(&EditorResolutionInput {
            rules: &rules,
            workspace: "Beta",
            project_key: Some(key_b),
            project_name: Some("Beta"),
            project_accessible: true,
            mode_id: "auto",
            style: Style::Balanced,
            structure: None,
            agent: None,
            output_language: "auto",
            request_for_lang: "pedido",
            custom_instructions: "",
            mask_rule_texts: true,
            skill_mode: &SkillSelectionMode::Off,
            skill_catalog: &[],
            swarm_mode: &SwarmSelectionMode::Off,
            lang: Lang::PtBr,
        });
        assert!(editor_origins_changed(
            Some(key_a),
            &base.origins,
            Some(key_b),
            &project_changed.origins
        ));

        // Pasta do projeto inacessível aparece como indisponível e fica fora do prompt.
        let blocked = resolve_editor(&EditorResolutionInput {
            rules: &[],
            workspace: "Alpha",
            project_key: Some(key_a),
            project_name: Some("Alpha"),
            project_accessible: false,
            mode_id: "auto",
            style: Style::Balanced,
            structure: None,
            agent: None,
            output_language: "auto",
            request_for_lang: "pedido",
            custom_instructions: "",
            mask_rule_texts: true,
            skill_mode: &SkillSelectionMode::Off,
            skill_catalog: &[],
            swarm_mode: &SwarmSelectionMode::Off,
            lang: Lang::PtBr,
        });
        let folder = blocked
            .origins
            .iter()
            .find(|o| o.id == "project-folder")
            .expect("project-folder");
        assert_eq!(folder.source, OriginSource::Indisponivel);
        assert!(!folder.is_active());
        assert!(!blocked.system.contains("project-folder"));
    }

    #[test]
    fn resolve_editor_records_active_skill_swarm_harmony_and_unavailable_skill_origins() {
        use crate::skills::catalog::REVIEW;
        use crate::swarm::SwarmTemplateId;

        let skills = built_in();
        let both = resolve_editor(&EditorResolutionInput {
            rules: &[],
            workspace: "Alpha",
            project_key: Some("c:/work/alpha"),
            project_name: Some("Alpha"),
            project_accessible: true,
            mode_id: "auto",
            style: Style::Balanced,
            structure: None,
            agent: None,
            output_language: "auto",
            request_for_lang: "refactor middleware",
            custom_instructions: "",
            mask_rule_texts: true,
            skill_mode: &SkillSelectionMode::Manual(PLAN.to_string()),
            skill_catalog: skills,
            swarm_mode: &SwarmSelectionMode::Auto,
            lang: Lang::En,
        });

        let skill_origin = both
            .origins
            .iter()
            .find(|o| o.id == format!("skill:{PLAN}"))
            .expect("skill:plan origin");
        assert_eq!(skill_origin.kind, OriginKind::Skill);
        assert_eq!(skill_origin.source, OriginSource::Embutida);
        assert_eq!(skill_origin.reason, reason::SKILL_ATIVA);
        assert!(!skill_origin.revision.is_empty());

        let swarm_origin = both
            .origins
            .iter()
            .find(|o| o.id == "swarm:auto")
            .expect("swarm:auto origin");
        assert_eq!(swarm_origin.kind, OriginKind::InstrucaoInterna);
        assert_eq!(swarm_origin.source, OriginSource::Embutida);
        assert_eq!(swarm_origin.reason, reason::ENXAME_ATIVO);
        assert!(!swarm_origin.revision.is_empty());

        let harmony = both
            .origins
            .iter()
            .find(|o| o.id == "directives:harmony")
            .expect("directives:harmony origin");
        assert_eq!(harmony.kind, OriginKind::InstrucaoInterna);
        assert_eq!(harmony.source, OriginSource::Embutida);
        assert_eq!(harmony.reason, reason::DIRETIVAS_HARMONIA);
        assert!(!harmony.revision.is_empty());
        assert!(both.system.contains(SKILLS_WITH_SWARM_GUIDANCE));

        // Combined skill + manual swarm
        let combined = resolve_editor(&EditorResolutionInput {
            rules: &[],
            workspace: "",
            project_key: None,
            project_name: None,
            project_accessible: true,
            mode_id: "auto",
            style: Style::Balanced,
            structure: None,
            agent: None,
            output_language: "auto",
            request_for_lang: "pedido",
            custom_instructions: "",
            mask_rule_texts: true,
            skill_mode: &SkillSelectionMode::Combined(vec![PLAN.into(), REVIEW.into()]),
            skill_catalog: skills,
            swarm_mode: &SwarmSelectionMode::Manual(SwarmTemplateId::Boost),
            lang: Lang::PtBr,
        });
        assert!(
            combined
                .origins
                .iter()
                .any(|o| o.id == format!("skill:{PLAN}") && o.is_active())
        );
        assert!(
            combined
                .origins
                .iter()
                .any(|o| o.id == format!("skill:{REVIEW}") && o.is_active())
        );
        assert!(
            combined
                .origins
                .iter()
                .any(|o| o.id == "swarm:boost" && o.is_active())
        );
        assert!(
            combined
                .origins
                .iter()
                .any(|o| o.id == "directives:harmony" && o.is_active())
        );

        // Unavailable skill is marked with OriginSource::Indisponivel and never hidden.
        let missing = resolve_editor(&EditorResolutionInput {
            rules: &[],
            workspace: "",
            project_key: None,
            project_name: None,
            project_accessible: true,
            mode_id: "auto",
            style: Style::Balanced,
            structure: None,
            agent: None,
            output_language: "auto",
            request_for_lang: "pedido",
            custom_instructions: "",
            mask_rule_texts: true,
            skill_mode: &SkillSelectionMode::Manual("removed-skill".to_string()),
            skill_catalog: skills,
            swarm_mode: &SwarmSelectionMode::Off,
            lang: Lang::En,
        });
        let unavail = missing
            .origins
            .iter()
            .find(|o| o.id == "skill:removed-skill")
            .expect("unavailable skill origin");
        assert_eq!(unavail.kind, OriginKind::Skill);
        assert_eq!(unavail.source, OriginSource::Indisponivel);
        assert_eq!(unavail.reason, reason::FONTE_INDISPONIVEL);
        assert!(!unavail.is_active());
        assert!(!missing.origins.iter().any(|o| o.id == "directives:harmony"));

        // Sanitizer preserves directive prefixes while stripping paths.
        assert_eq!(
            sanitize_origin_id("skill:plan", redact_secrets),
            "skill:plan"
        );
        assert_eq!(
            sanitize_origin_id("swarm:auto", redact_secrets),
            "swarm:auto"
        );
        assert_eq!(
            sanitize_origin_id("directives:harmony", redact_secrets),
            "directives:harmony"
        );
    }

    #[test]
    fn conversation_records_discarded_previous_or_newer_skill_versions() {
        let mut cat = catalog();
        let v1 = cat
            .preview("---\nname: Guia\nversion: 1\n---\nTexto V1.", Some("local"))
            .expect("v1");
        assert!(cat.install(&v1));
        let v2 = cat
            .preview("---\nname: Guia\nversion: 2\n---\nTexto V2.", Some("local"))
            .expect("v2");
        assert!(cat.install(&v2));

        let mut state_v2 = SkillState::default();
        state_v2.skill = Some(v2.skill.skill_ref());
        let res_v2 = resolve_conversation(&state_v2, &cat, &[], None, None, &[], "m", None);
        assert_eq!(res_v2.system.as_deref(), Some("Texto V2."));
        assert_eq!(res_v2.origins[0].reason, reason::SKILL_ATIVA);
        assert_eq!(res_v2.origins[0].discarded.len(), 1);
        assert_eq!(
            res_v2.origins[0].discarded[0].reason,
            reason::VERSAO_ANTERIOR
        );

        let mut state_pinned = SkillState::default();
        state_pinned.skill = Some(v1.skill.skill_ref());
        state_pinned.skill_pinned = true;
        let res_pinned = resolve_conversation(&state_pinned, &cat, &[], None, None, &[], "m", None);
        assert_eq!(res_pinned.system.as_deref(), Some("Texto V1."));
        assert_eq!(res_pinned.origins[0].reason, reason::VERSAO_FIXADA);
        assert_eq!(res_pinned.origins[0].discarded.len(), 1);
        assert_eq!(
            res_pinned.origins[0].discarded[0].reason,
            reason::VERSAO_MAIS_NOVA_IGNORADA
        );
    }

    #[test]
    fn plan_reserved_skill_resolves_as_builtin_source() {
        let cat = catalog();
        let plan = built_in().iter().find(|s| s.id == PLAN).expect("plan");
        let mut state = SkillState::default();
        state.skill = Some(plan.skill_ref());
        let res = resolve_conversation(&state, &cat, &[], None, None, &[], "m", None);
        assert_eq!(res.origins.len(), 1);
        assert_eq!(res.origins[0].kind, OriginKind::Skill);
        assert_eq!(res.origins[0].source, OriginSource::Embutida);
        assert_eq!(res.origins[0].revision, plan.digest());
    }

    #[test]
    fn s16_section_override_applies_adds_origin_and_conflict_records_discarded() {
        use crate::skills::sections::{
            ALLOWED_ANCHOR, ORIGIN_ID, SectionExtraction, extract_section,
        };

        let cat = catalog();
        let plan = built_in().iter().find(|s| s.id == PLAN).expect("plan");
        let mut state = SkillState::default();
        state.skill = Some(plan.skill_ref());

        let SectionExtraction::Found { body, .. } =
            extract_section(&plan.instructions, ALLOWED_ANCHOR)
        else {
            panic!("esperava seção ## Saída em planejar v2");
        };
        let win_alpha = r"C:\Users\pessoa\projetos\alpha";
        let custom_text = "Seções: Resumo curto, Entregas numeradas e Pendências.";
        let valid_override = SkillSectionOverride {
            base: PLAN.into(),
            digest: plan.digest(),
            anchor: ALLOWED_ANCHOR.into(),
            original: body,
            replacement: custom_text.into(),
            project: win_alpha.into(),
        };

        let applied = resolve_conversation(
            &state,
            &cat,
            &[],
            Some(win_alpha),
            Some(win_alpha),
            &[],
            "m1",
            Some(&valid_override),
        );
        let system = applied.system.as_deref().expect("system");
        assert!(system.contains(custom_text));
        assert!(!system.contains("Fora do escopo"));
        assert_eq!(applied.origins.len(), 2);
        let custom_origin = applied
            .origins
            .iter()
            .find(|o| o.kind == OriginKind::AlteracaoUsuario)
            .expect("origem alteracao_usuario");
        assert_eq!(custom_origin.id, ORIGIN_ID);
        assert_eq!(custom_origin.source, OriginSource::Usuario);
        assert_eq!(custom_origin.revision, skill_digest(custom_text));
        assert_eq!(custom_origin.project.as_deref(), Some("alpha"));
        assert_eq!(custom_origin.reason, reason::ALTERACAO_USUARIO);

        let json = serde_json::to_string(&applied.origins).expect("json");
        assert!(!json.to_ascii_lowercase().contains(r"c:\users"));
        assert!(!json.contains("Resumo curto"));

        // Sem project_key, nunca cai para project_name.
        let no_key = resolve_conversation(
            &state,
            &cat,
            &[],
            None,
            Some("alpha"),
            &[],
            "m1",
            Some(&valid_override),
        );
        assert!(
            no_key
                .system
                .as_deref()
                .expect("system")
                .contains("Fora do escopo")
        );
        assert!(
            no_key
                .origins
                .iter()
                .all(|o| o.kind != OriginKind::AlteracaoUsuario)
        );

        // Conflito usa base pura e registra descarte secao_conflito.
        let stale = SkillSectionOverride {
            original: "Corpo antigo diferente.".into(),
            ..valid_override
        };
        let conflicted = resolve_conversation(
            &state,
            &cat,
            &[],
            Some(win_alpha),
            Some("Alpha"),
            &[],
            "m1",
            Some(&stale),
        );
        let conflict_sys = conflicted.system.as_deref().expect("system");
        assert!(conflict_sys.contains("Fora do escopo"));
        assert!(!conflict_sys.contains(custom_text));
        assert!(
            conflicted
                .origins
                .iter()
                .all(|o| o.kind != OriginKind::AlteracaoUsuario)
        );
        let skill_origin = conflicted
            .origins
            .iter()
            .find(|o| o.kind == OriginKind::Skill)
            .expect("skill origin");
        assert!(skill_origin.discarded.iter().any(|d| {
            d.id == ORIGIN_ID
                && d.source == OriginSource::Usuario
                && d.reason == reason::SECAO_CONFLITO
        }));
    }
}
