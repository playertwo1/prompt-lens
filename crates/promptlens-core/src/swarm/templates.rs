//! Modelos reutilizáveis de prompts para enxames e padrões multiagente.
//!
//! Os 7 tipos oficiais cobrem `/swarm`, `/boost`, `/teamwork` e `@subagent`
//! (sem `Debate`). Tudo aqui é puro: apenas monta texto pronto para colar/usar,
//! sem executar agentes nem chamar modelos.

use crate::remote::SourceAttachmentId;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Agrupamento exibido na lista lateral de modelos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwarmTemplateGroup {
    /// Fluxos nativos de `/swarm`.
    Swarm,
    /// Outros padrões multiagente (`/boost`, `/teamwork`, `@subagent`).
    MultiAgent,
}

/// Os 7 tipos oficiais de prompt multiagente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SwarmTemplateId {
    SwarmParallelImpl,
    SwarmCrossModel,
    SwarmInvestigation,
    SwarmTestRepair,
    Boost,
    Teamwork,
    Subagents,
}

impl SwarmTemplateId {
    pub const ALL: [SwarmTemplateId; 7] = [
        SwarmTemplateId::SwarmParallelImpl,
        SwarmTemplateId::SwarmCrossModel,
        SwarmTemplateId::SwarmInvestigation,
        SwarmTemplateId::SwarmTestRepair,
        SwarmTemplateId::Boost,
        SwarmTemplateId::Teamwork,
        SwarmTemplateId::Subagents,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SwarmTemplateId::SwarmParallelImpl => "swarm_parallel_impl",
            SwarmTemplateId::SwarmCrossModel => "swarm_cross_model",
            SwarmTemplateId::SwarmInvestigation => "swarm_investigation",
            SwarmTemplateId::SwarmTestRepair => "swarm_test_repair",
            SwarmTemplateId::Boost => "boost",
            SwarmTemplateId::Teamwork => "teamwork",
            SwarmTemplateId::Subagents => "subagents",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.as_str() == id)
    }

    pub fn command(self) -> &'static str {
        match self {
            SwarmTemplateId::SwarmParallelImpl
            | SwarmTemplateId::SwarmCrossModel
            | SwarmTemplateId::SwarmInvestigation
            | SwarmTemplateId::SwarmTestRepair => "/swarm",
            SwarmTemplateId::Boost => "/boost",
            SwarmTemplateId::Teamwork => "/teamwork",
            SwarmTemplateId::Subagents => "@subagent",
        }
    }

    pub fn group(self) -> SwarmTemplateGroup {
        match self {
            SwarmTemplateId::SwarmParallelImpl
            | SwarmTemplateId::SwarmCrossModel
            | SwarmTemplateId::SwarmInvestigation
            | SwarmTemplateId::SwarmTestRepair => SwarmTemplateGroup::Swarm,
            SwarmTemplateId::Boost | SwarmTemplateId::Teamwork | SwarmTemplateId::Subagents => {
                SwarmTemplateGroup::MultiAgent
            }
        }
    }
}

/// Destino oficial para o qual o prompt multiagente é gerado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SwarmTarget {
    #[default]
    Antigravity,
    CodexSubagents,
    ClaudeSubagents,
    ClaudeAgentTeams,
}

impl SwarmTarget {
    pub const ALL: [SwarmTarget; 4] = [
        SwarmTarget::Antigravity,
        SwarmTarget::CodexSubagents,
        SwarmTarget::ClaudeSubagents,
        SwarmTarget::ClaudeAgentTeams,
    ];

    pub fn wire_name(self) -> &'static str {
        match self {
            SwarmTarget::Antigravity => "antigravity",
            SwarmTarget::CodexSubagents => "codex_subagents",
            SwarmTarget::ClaudeSubagents => "claude_subagents",
            SwarmTarget::ClaudeAgentTeams => "claude_agent_teams",
        }
    }

    pub fn as_str(self) -> &'static str {
        self.wire_name()
    }

    pub fn from_wire_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|item| item.wire_name() == name)
    }
}

/// Caminho de execução oficial do `/teamwork`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TeamworkPath {
    #[default]
    DistributedCoding,
    IterativeCoding,
    DocumentReview,
    MathProof,
}

impl TeamworkPath {
    pub const ALL: [TeamworkPath; 4] = [
        TeamworkPath::DistributedCoding,
        TeamworkPath::IterativeCoding,
        TeamworkPath::DocumentReview,
        TeamworkPath::MathProof,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            TeamworkPath::DistributedCoding => "distributed_coding",
            TeamworkPath::IterativeCoding => "iterative_coding",
            TeamworkPath::DocumentReview => "document_review",
            TeamworkPath::MathProof => "math_proof",
        }
    }
}

/// Isolamento de workspace para workers que editam código.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum WorkspaceIsolation {
    #[default]
    Shared,
    PerWorkerCopy,
}

/// Especificação estática de um modelo de prompt multiagente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwarmPromptSpec {
    pub id: SwarmTemplateId,
    pub group: SwarmTemplateGroup,
    pub command: &'static str,
    pub supports_workspace_isolation: bool,
    pub supports_verifier_model: bool,
    pub supports_teamwork_path: bool,
    pub supports_subagent_target: bool,
    pub read_only: bool,
    pub structure_sections: &'static [&'static str],
}

const SPECS: [SwarmPromptSpec; 7] = [
    SwarmPromptSpec {
        id: SwarmTemplateId::SwarmParallelImpl,
        group: SwarmTemplateGroup::Swarm,
        command: "/swarm",
        supports_workspace_isolation: true,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Named workers",
            "Workspace",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::SwarmCrossModel,
        group: SwarmTemplateGroup::Swarm,
        command: "/swarm",
        supports_workspace_isolation: true,
        supports_verifier_model: true,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Modules",
            "Cross-model verifier",
            "Workspace",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::SwarmInvestigation,
        group: SwarmTemplateGroup::Swarm,
        command: "/swarm",
        supports_workspace_isolation: false,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: true,
        structure_sections: &[
            "Goal",
            "Hypotheses",
            "Shared board",
            "Constraints",
            "Output",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::SwarmTestRepair,
        group: SwarmTemplateGroup::Swarm,
        command: "/swarm",
        supports_workspace_isolation: true,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Failing packages",
            "Workspace",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::Boost,
        group: SwarmTemplateGroup::MultiAgent,
        command: "/boost",
        supports_workspace_isolation: false,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Focus areas",
            "Iterative pipeline",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::Teamwork,
        group: SwarmTemplateGroup::MultiAgent,
        command: "/teamwork",
        supports_workspace_isolation: false,
        supports_verifier_model: false,
        supports_teamwork_path: true,
        supports_subagent_target: false,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Teamwork path",
            "Roles and gates",
            "Scope (what, not how)",
            "Milestones",
            "Constraints",
            "Verification",
        ],
    },
    SwarmPromptSpec {
        id: SwarmTemplateId::Subagents,
        group: SwarmTemplateGroup::MultiAgent,
        command: "@subagent",
        supports_workspace_isolation: false,
        supports_verifier_model: false,
        supports_teamwork_path: false,
        supports_subagent_target: true,
        read_only: false,
        structure_sections: &[
            "Goal",
            "Scope",
            "Constraints",
            "Return format",
            "Verification",
        ],
    },
];

pub fn swarm_template_spec(id: SwarmTemplateId) -> &'static SwarmPromptSpec {
    SPECS
        .iter()
        .find(|spec| spec.id == id)
        .expect("every SwarmTemplateId has a spec")
}

pub fn all_swarm_template_specs() -> &'static [SwarmPromptSpec] {
    &SPECS
}

/// Contrato de uma fatia de trabalho. Só `owns` é obrigatório.
///
/// C4.1: os campos continuam estáveis para manter rascunhos antigos legíveis.
/// Nomes internos de etapa (`esclarecer`, `planejar`, `revisar`) **não** equivalem
/// automaticamente a IDs do catálogo de skills; use [`super::contracts::RoleStepContract`]
/// em [`SwarmPromptDraft::role_contracts`] para vincular um `SkillRef` explícito.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkerSlice {
    pub name: String,
    pub owns: String,
    pub avoid: String,
    pub depends_on: String,
    pub done_when: String,
    pub returns: String,
}

impl From<String> for WorkerSlice {
    fn from(owns: String) -> Self {
        Self {
            owns,
            ..Default::default()
        }
    }
}

impl From<&str> for WorkerSlice {
    fn from(owns: &str) -> Self {
        owns.to_string().into()
    }
}

/// Nota de contexto anexada ao rascunho do Criador de Prompts de Enxame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmContextNote {
    pub label: String,
    pub text: String,
    pub source: Option<SourceAttachmentId>,
}

/// Rascunho editável do Criador de Prompts de Enxame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SwarmPromptDraft {
    pub template: SwarmTemplateId,
    pub target: SwarmTarget,
    pub goal: String,
    pub slices: Vec<WorkerSlice>,
    pub constraints: Vec<String>,
    pub verification: String,
    pub workspace_isolation: WorkspaceIsolation,
    pub verifier_model: String,
    pub teamwork_path: TeamworkPath,
    pub teamwork_done: String,
    pub teamwork_keep: String,
    pub teamwork_check: String,
    pub subagent_target: String,
    #[serde(skip)]
    pub context_notes: Vec<SwarmContextNote>,
    pub lean_mode: bool,
    /// Contratos opcionais de papel e entregas encadeadas (C4).
    /// Mantido separado de `WorkerSlice` para compatibilidade total com rascunhos legados.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub role_contracts: Vec<super::contracts::RoleStepContract>,
}

impl SwarmPromptDraft {
    /// Cópia segura para persistência local, sem notas de contexto nem anexos privados.
    pub fn without_context_notes(&self) -> Self {
        let mut copy = self.clone();
        copy.context_notes.clear();
        copy
    }

    /// Verdadeiro quando o rascunho não difere do estado padrão vazio (ignorando `context_notes`).
    pub fn is_effectively_empty(&self) -> bool {
        self.without_context_notes() == Self::default()
    }
}

/// Modo de renderização do Criador de Prompts de Enxame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SwarmRenderMode {
    /// Texto pronto para copiar ou abrir no editor (placeholders estáticos).
    #[default]
    PlainCopy,
    /// Template reutilizável para Quick Prompts com placeholders interativos (`{{textarea:...}}`, `{{input?:...}}`).
    QuickTemplate,
}

impl Default for SwarmPromptDraft {
    fn default() -> Self {
        Self {
            template: SwarmTemplateId::SwarmParallelImpl,
            target: SwarmTarget::Antigravity,
            goal: String::new(),
            slices: Vec::new(),
            constraints: Vec::new(),
            verification: String::new(),
            workspace_isolation: WorkspaceIsolation::Shared,
            verifier_model: String::new(),
            teamwork_path: TeamworkPath::DistributedCoding,
            teamwork_done: String::new(),
            teamwork_keep: String::new(),
            teamwork_check: String::new(),
            subagent_target: "research".to_string(),
            context_notes: Vec::new(),
            lean_mode: false,
            role_contracts: Vec::new(),
        }
    }
}

impl SwarmPromptDraft {
    pub fn for_template(template: SwarmTemplateId) -> Self {
        Self {
            template,
            ..Default::default()
        }
    }

    /// Remove notas de contexto vinculadas às fontes revogadas. Retorna `true` se alguma saiu.
    pub fn drop_sources(&mut self, source_ids: &HashSet<String>) -> bool {
        if source_ids.is_empty() {
            return false;
        }
        let before = self.context_notes.len();
        self.context_notes.retain(|note| {
            !note
                .source
                .as_ref()
                .is_some_and(|src| source_ids.contains(&src.source_id))
        });
        self.context_notes.len() != before
    }
}

fn is_pt(lang: &str) -> bool {
    let lower = lang.trim().to_ascii_lowercase();
    lower.is_empty() || lower.starts_with("pt")
}

/// Sanitiza o identificador do subagente: remove `@` duplicados, converte espaços em `-` e descarta caracteres inválidos.
pub fn sanitize_subagent_target(raw: &str) -> String {
    let stripped = raw.trim().trim_start_matches('@');
    let mut out = String::with_capacity(stripped.len());
    let mut pending_dash = false;
    for ch in stripped.chars() {
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_dash = true;
            }
        } else if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            if pending_dash && !out.ends_with('-') && ch != '-' {
                out.push('-');
            }
            pending_dash = false;
            out.push(ch);
        }
    }
    let cleaned = out.trim_matches('-');
    if cleaned.is_empty() {
        "research".to_string()
    } else {
        cleaned.to_string()
    }
}

fn non_empty_lines(items: &[String]) -> Vec<&str> {
    items
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .collect()
}

const NAME_MAX: usize = 32;

/// Reduz um texto a `[a-z0-9-]`, sem acento, com no máximo [`NAME_MAX`] caracteres.
fn slug(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.to_lowercase().chars() {
        let ch = match ch {
            // Acentos decompostos somem sem virar separador.
            '\u{300}'..='\u{36f}' => continue,
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ý' | 'ÿ' => 'y',
            other => other,
        };
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            out.push(ch);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(NAME_MAX);
    out.trim_end_matches('-').to_string()
}

/// `notes.md` -> `notes`; `.env` e `v1.2` ficam como estão.
fn file_stem(segment: &str) -> Option<&str> {
    let (stem, ext) = segment.rsplit_once('.')?;
    let is_ext = (1..=8).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && ext.chars().any(|c| c.is_ascii_alphabetic());
    (!stem.is_empty() && is_ext).then_some(stem)
}

fn name_from_owns(owns: &str) -> String {
    let words: Vec<&str> = owns.split_whitespace().collect();
    if let [only] = words[..]
        && (only.contains(['/', '\\']) || file_stem(only).is_some())
    {
        // Ignora curingas finais como `src/auth/**`.
        let last = only
            .split(['/', '\\'])
            .rfind(|part| !part.chars().all(|c| c == '*' || c == '.'))
            .unwrap_or("");
        return slug(file_stem(last).unwrap_or(last));
    }
    slug(&words.into_iter().take(3).collect::<Vec<_>>().join(" "))
}

/// `verifier` e `verifier-N` são reservados aos verificadores.
fn is_reserved_name(name: &str) -> bool {
    name.strip_prefix("verifier").is_some_and(|rest| {
        rest.is_empty()
            || rest
                .strip_prefix('-')
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    })
}

/// Um nome único por fatia, na ordem recebida.
fn worker_names(slices: &[WorkerSlice], prefix: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(slices.len());
    for (i, slice) in slices.iter().enumerate() {
        let mut base = slug(&slice.name);
        if base.is_empty() {
            base = name_from_owns(&slice.owns);
        }
        if base.is_empty() || is_reserved_name(&base) {
            base = format!("{prefix}-{}", i + 1);
        }
        let mut name = base.clone();
        let mut n = 2;
        while names.contains(&name) {
            let suffix = format!("-{n}");
            let head = &base[..base.len().min(NAME_MAX - suffix.len())];
            name = format!("{}{suffix}", head.trim_end_matches('-'));
            n += 1;
        }
        names.push(name);
    }
    names
}

/// Linha do dono mais um subitem por campo preenchido.
fn worker_lines(
    slices: &[WorkerSlice],
    names: &[String],
    id: SwarmTemplateId,
    pt: bool,
) -> Vec<String> {
    slices
        .iter()
        .zip(names)
        .map(|(slice, name)| {
            let owns = &slice.owns;
            let mut line = match (id, pt) {
                (SwarmTemplateId::SwarmCrossModel, true) => {
                    format!("- `@{name}`: responsável por {owns}.")
                }
                (SwarmTemplateId::SwarmCrossModel, false) => format!("- `@{name}`: owns {owns}."),
                (SwarmTemplateId::SwarmTestRepair, true) => {
                    format!("- `@{name}`: corrige falhas em {owns}.")
                }
                (SwarmTemplateId::SwarmTestRepair, false) => {
                    format!("- `@{name}`: repairs failures in {owns}.")
                }
                (_, true) => {
                    format!(
                        "- `@{name}`: dono exclusivo de {owns} (implementação + testes locais)."
                    )
                }
                (_, false) => {
                    format!(
                        "- `@{name}`: exclusive owner of {owns} (implementation + local tests)."
                    )
                }
            };
            for (value, label_pt, label_en) in [
                (&slice.avoid, "Não tocar", "Do not touch"),
                (&slice.depends_on, "Depende de", "Depends on"),
                (&slice.done_when, "Pronto quando", "Done when"),
                (&slice.returns, "Entrega", "Returns"),
            ] {
                if !value.is_empty() {
                    let label = if pt { label_pt } else { label_en };
                    line.push_str(&format!("\n  - {label}: {value}"));
                }
            }
            line
        })
        .collect()
}

/// Frase para o coordenador, omitida quando todo contrato já veio completo.
fn brief_gap_note(slices: &[WorkerSlice], pt: bool) -> Option<&'static str> {
    let complete = !slices.is_empty()
        && slices
            .iter()
            .all(|s| !s.avoid.is_empty() && !s.done_when.is_empty() && !s.returns.is_empty());
    if complete {
        None
    } else if pt {
        Some(
            "No brief de cada worker, complete o que faltar (o que possui, o que não toca, pronto quando e o que devolver) e dê um só dono a cada interface compartilhada.",
        )
    } else {
        Some(
            "In each worker's brief, fill in whatever is missing (what it owns, what it must not touch, done when, and what to return) and give every shared interface a single owner.",
        )
    }
}

/// `ceil(N/4)` verificadores, cada um com seus workers, equilibrados e em ordem.
fn verifier_groups(names: &[String]) -> Vec<(String, String)> {
    let count = names.len().div_ceil(4).max(1);
    let mut rest = names;
    (0..count)
        .map(|i| {
            let (group, tail) = rest.split_at(rest.len().div_ceil(count - i));
            rest = tail;
            let handle = if count == 1 {
                "@verifier".to_string()
            } else {
                format!("@verifier-{}", i + 1)
            };
            let workers = group
                .iter()
                .map(|name| format!("`@{name}`"))
                .collect::<Vec<_>>()
                .join(", ");
            (handle, workers)
        })
        .collect()
}

fn verifier_lines(names: &[String], duty: &str, pt: bool) -> Vec<String> {
    let groups = verifier_groups(names);
    if let [(handle, _)] = &groups[..] {
        return vec![format!("- `{handle}`: {duty}")];
    }
    let checks = if pt { "confere" } else { "checks" };
    groups
        .iter()
        .map(|(handle, workers)| format!("- `{handle}` ({checks} {workers}): {duty}"))
        .collect()
}

fn push_section(out: &mut String, heading: &str, body: &str) {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str("## ");
    out.push_str(heading);
    out.push('\n');
    out.push_str(trimmed);
}

fn format_bullets(items: &[&str]) -> String {
    items
        .iter()
        .map(|item| format!("- {item}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn external_target_coordination(target: SwarmTarget, pt: bool) -> &'static str {
    match (target, pt) {
        (SwarmTarget::CodexSubagents, true) => {
            "Destino: OpenAI Codex CLI (subagentes via `spawn_agent` e `wait`). Se a ferramenta de subagentes não estiver disponível neste ambiente, avise e não simule. Divida em fatias independentes sem sobreposição de arquivos, aguarde todos os subagentes concluírem com `wait` antes de consolidar e peça em cada resumo: o que foi lido/alterado, evidências, verificação e o que faltou."
        }
        (SwarmTarget::CodexSubagents, false) => {
            "Target: OpenAI Codex CLI (subagents via `spawn_agent` and `wait`). If subagent tools are unavailable in this environment, report it and do not simulate them. Split into independent slices with no file overlap, wait for all subagents with `wait` before consolidating, and require each summary to report: what was read/changed, evidence, verification, and what was left out."
        }
        (SwarmTarget::ClaudeSubagents, true) => {
            "Destino: Claude Code (subagentes via ferramenta `Agent`). Se a ferramenta `Agent` não estiver disponível neste ambiente, avise e não simule. Delegue fatias independentes em contexto isolado sem sobreposição de arquivos, aguarde o retorno de todos antes de consolidar e peça em cada resumo: o que foi lido/alterado, evidências, verificação e o que faltou."
        }
        (SwarmTarget::ClaudeSubagents, false) => {
            "Target: Claude Code (subagents via the `Agent` tool). If the `Agent` tool is unavailable in this environment, report it and do not simulate it. Delegate independent slices in isolated context with no file overlap, wait for all subagents to return before consolidating, and require each summary to report: what was read/changed, evidence, verification, and what was left out."
        }
        (SwarmTarget::ClaudeAgentTeams, true) => {
            "Destino: Claude Code — Agent Teams [Experimental]. Se Agent Teams não estiver habilitado neste ambiente, avise e não simule. Atribua donos exclusivos por arquivo sem sobreposição, coordene os colegas aguardando todos concluírem antes de consolidar e peça em cada resumo: o que foi lido/alterado, evidências, verificação e o que faltou."
        }
        (SwarmTarget::ClaudeAgentTeams, false) => {
            "Target: Claude Code — Agent Teams [Experimental]. If Agent Teams is not enabled in this environment, report it and do not simulate it. Assign exclusive file owners with no overlap, coordinate teammates waiting for all to finish before consolidating, and require each summary to report: what was read/changed, evidence, verification, and what was left out."
        }
        (SwarmTarget::Antigravity, _) => "",
    }
}

fn external_slice_lines(slices: &[WorkerSlice], pt: bool) -> Vec<String> {
    slices
        .iter()
        .enumerate()
        .map(|(i, slice)| {
            let label = if slice.name.is_empty() {
                format!("{}", i + 1)
            } else {
                slice.name.clone()
            };
            let mut line = format!("- **{label}**: {}", slice.owns);
            for (value, label_pt, label_en) in [
                (&slice.avoid, "Não tocar", "Do not touch"),
                (&slice.depends_on, "Depende de", "Depends on"),
                (&slice.done_when, "Pronto quando", "Done when"),
                (&slice.returns, "Entrega", "Returns"),
            ] {
                if !value.is_empty() {
                    let field_label = if pt { label_pt } else { label_en };
                    line.push_str(&format!("\n  - {field_label}: {value}"));
                }
            }
            line
        })
        .collect()
}

fn subagent_return_body(subagent_target: &str, pt: bool) -> &'static str {
    match (
        sanitize_subagent_target(subagent_target)
            .to_ascii_lowercase()
            .as_str(),
        pt,
    ) {
        ("research", true) => {
            "Execute esta pesquisa em contexto isolado (somente leitura) e retorne: o que foi lido (arquivos/fontes), evidências com caminhos e linhas, conclusões objetivas e o que faltou investigar."
        }
        ("research", false) => {
            "Run this research in isolated read-only context and return: what was read (files/sources), evidence with paths and lines, concise conclusions, and what could not be checked."
        }
        ("browser", true) => {
            "Execute esta tarefa de navegador em contexto isolado e retorne: URLs/telas visitadas, passos executados, estado observado (e capturas, se houver), problemas encontrados e o que faltou verificar."
        }
        ("browser", false) => {
            "Run this browser task in isolated context and return: URLs/screens visited, steps taken, observed state (and screenshots if any), issues found, and what could not be verified."
        }
        ("review", true) => {
            "Faça esta revisão em contexto isolado (somente leitura) e retorne: achados agrupados por severidade com arquivo:linha e prova, o que foi lido e o que ficou fora da revisão."
        }
        ("review", false) => {
            "Run this review in isolated read-only context and return: findings grouped by severity with file:line and evidence, what was read, and what was left out of the review."
        }
        ("test", true) => {
            "Execute os testes em contexto isolado e retorne: comandos rodados, contagem de passou/falhou/não executado, causa raiz das falhas e o que não pôde ser executado."
        }
        ("test", false) => {
            "Run the tests in isolated context and return: commands run, passed/failed/not-run counts, root cause of failures, and what could not be run."
        }
        (_, true) => {
            "Execute esta tarefa autocontida em segundo plano com contexto isolado e retorne um relatório objetivo com evidências (caminhos, trechos relevantes, conclusões e próximos passos) ao agente principal."
        }
        (_, false) => {
            "Execute this self-contained task in the background with isolated context and return a concise report with evidence (paths, relevant excerpts, conclusions, and next steps) to the main agent."
        }
    }
}

/// Renderiza um prompt reutilizável pronto para colar/usar. Nunca executa tarefas nem agentes.
pub fn render_swarm_prompt(draft: &SwarmPromptDraft, lang: &str) -> String {
    render_swarm_prompt_with_mode(draft, lang, SwarmRenderMode::PlainCopy)
}

/// Renderiza um prompt do Criador de Enxame no modo escolhido (`PlainCopy` ou `QuickTemplate`).
pub fn render_swarm_prompt_with_mode(
    draft: &SwarmPromptDraft,
    lang: &str,
    mode: SwarmRenderMode,
) -> String {
    let pt = is_pt(lang);
    let spec = swarm_template_spec(draft.template);

    let goal_text = draft.goal.trim();
    let goal = if goal_text.is_empty() {
        match (mode, pt) {
            (SwarmRenderMode::QuickTemplate, true) => "{{textarea:objetivo}}",
            (SwarmRenderMode::QuickTemplate, false) => "{{textarea:goal}}",
            (SwarmRenderMode::PlainCopy, true) => "[Descreva o objetivo...]",
            (SwarmRenderMode::PlainCopy, false) => "[Describe the goal...]",
        }
    } else {
        goal_text
    };

    let mut out = if draft.target == SwarmTarget::Antigravity {
        let lead = match draft.template {
            SwarmTemplateId::Subagents => {
                format!("@{}", sanitize_subagent_target(&draft.subagent_target))
            }
            _ => spec.command.to_string(),
        };
        format!("{lead} {goal}")
    } else {
        goal.to_string()
    };

    let contracts: Vec<WorkerSlice> = draft
        .slices
        .iter()
        .map(|s| WorkerSlice {
            name: s.name.trim().to_string(),
            owns: s.owns.trim().to_string(),
            avoid: s.avoid.trim().to_string(),
            depends_on: s.depends_on.trim().to_string(),
            done_when: s.done_when.trim().to_string(),
            returns: s.returns.trim().to_string(),
        })
        .filter(|s| !s.owns.is_empty())
        .collect();
    let slices: Vec<&str> = contracts.iter().map(|s| s.owns.as_str()).collect();
    let prefix = if draft.template == SwarmTemplateId::SwarmTestRepair {
        "fix"
    } else {
        "worker"
    };
    let names = worker_names(&contracts, prefix);
    let constraints = non_empty_lines(&draft.constraints);
    let verification = draft.verification.trim();

    if draft.target != SwarmTarget::Antigravity {
        push_section(
            &mut out,
            if pt {
                "Destino e coordenação"
            } else {
                "Target and coordination"
            },
            external_target_coordination(draft.target, pt),
        );
        if !contracts.is_empty() {
            push_section(
                &mut out,
                if pt { "Fatias" } else { "Slices" },
                &external_slice_lines(&contracts, pt).join("\n"),
            );
        }
    } else {
        match draft.template {
            SwarmTemplateId::SwarmParallelImpl => {
                let mut workers_body = if slices.is_empty() {
                    if pt {
                    "Crie 1 worker nomeado por arquivo/módulo independente, sem edições concorrentes no mesmo arquivo. Cada worker escreve os testes ao lado do próprio código e avisa o verificador ao concluir. Use um verificador para cada 2 a 4 workers."
                } else {
                    "Spawn 1 named worker per independent file/module with no concurrent edits to the same file. Each worker adds tests alongside its code and pings the verifier when done. Use one verifier for every 2 to 4 workers."
                }
                .to_string()
                } else {
                    let mut lines = worker_lines(&contracts, &names, draft.template, pt);
                    lines.extend(verifier_lines(
                        &names,
                        if pt {
                            "revisa diffs, confere regressões e executa os testes integrados."
                        } else {
                            "reviews diffs, checks for regressions, and runs the integrated tests."
                        },
                        pt,
                    ));
                    lines.join("\n")
                };
                if let Some(note) = brief_gap_note(&contracts, pt) {
                    workers_body.push_str("\n\n");
                    workers_body.push_str(note);
                }
                push_section(
                    &mut out,
                    if pt {
                        "Workers e donos"
                    } else {
                        "Workers and ownership"
                    },
                    &workers_body,
                );
            }
            SwarmTemplateId::SwarmCrossModel => {
                let mut modules_body = if slices.is_empty() {
                    if pt {
                    "Divida o trabalho em módulos separados com um worker nomeado por módulo, sem edições concorrentes no mesmo arquivo."
                } else {
                    "Split the work into separate modules with one named worker per module and no concurrent edits to the same file."
                }
                .to_string()
                } else {
                    worker_lines(&contracts, &names, draft.template, pt).join("\n")
                };
                if let Some(note) = brief_gap_note(&contracts, pt) {
                    modules_body.push_str("\n\n");
                    modules_body.push_str(note);
                }
                push_section(
                    &mut out,
                    if pt { "Módulos" } else { "Modules" },
                    &modules_body,
                );

                let groups = verifier_groups(&names);
                let handles = groups
                    .iter()
                    .map(|(handle, _)| format!("`{handle}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let model = draft.verifier_model.trim();
                let who = match (slices.is_empty(), model.is_empty(), pt) {
                (true, true, true) => "Use um verificador para cada 2 a 4 workers, em um modelo diferente dos workers,".to_string(),
                (true, true, false) => "Use one verifier for every 2 to 4 workers, on a different model than the workers,".to_string(),
                (true, false, true) => format!("Use um verificador para cada 2 a 4 workers, no modelo `{model}`,"),
                (true, false, false) => format!("Use one verifier for every 2 to 4 workers, on model `{model}`,"),
                (false, true, true) => format!("Use {handles} em um modelo diferente dos workers"),
                (false, true, false) => format!("Run {handles} on a different model than the workers"),
                (false, false, true) => format!("Use {handles} no modelo `{model}`"),
                (false, false, false) => format!("Run {handles} on model `{model}`"),
            };
                let mut verifier_body = if pt {
                    format!(
                        "{who} para auditar diffs, race conditions, regressões e integridade dos testes antes de concluir."
                    )
                } else {
                    format!(
                        "{who} to audit diffs, race conditions, regressions, and test integrity before finishing."
                    )
                };
                if groups.len() > 1 {
                    let checks = if pt { "confere" } else { "checks" };
                    for (handle, workers) in &groups {
                        verifier_body.push_str(&format!("\n- `{handle}`: {checks} {workers}."));
                    }
                }
                push_section(
                    &mut out,
                    if pt {
                        "Verificação entre modelos"
                    } else {
                        "Cross-model verification"
                    },
                    &verifier_body,
                );
            }
            SwarmTemplateId::SwarmInvestigation => {
                let mut hyp_body = if pt {
                "Crie workers somente leitura investigando hipóteses ou áreas separadas em paralelo. Cada worker posta evidências (arquivo:linha, logs, reproduções) no board compartilhado.\nPor hipótese, entregue evidência a favor, evidência contra, o teste que a refutaria e confiança (alta/média/baixa); separe fato de inferência."
            } else {
                "Spawn read-only workers investigating separate hypotheses or areas in parallel. Each worker posts evidence (file:line, logs, reproductions) to the shared board.\nFor each hypothesis, give evidence for, evidence against, the test that would refute it, and confidence (high/medium/low); separate fact from inference."
            }
            .to_string();
                if !slices.is_empty() {
                    hyp_body.push_str("\n\n");
                    hyp_body.push_str(&format_bullets(&slices));
                }
                push_section(
                    &mut out,
                    if pt {
                        "Hipóteses e áreas"
                    } else {
                        "Hypotheses and areas"
                    },
                    &hyp_body,
                );
                push_section(
                    &mut out,
                    if pt {
                        "Board compartilhado e síntese"
                    } else {
                        "Shared board and synthesis"
                    },
                    if pt {
                        "Cruze as descobertas no board compartilhado, descarte hipóteses refutadas e consolide um ranking de causas raiz com evidências e correções recomendadas."
                    } else {
                        "Cross-check findings on the shared board, eliminate disproven hypotheses, and consolidate a ranked list of root causes with evidence and recommended fixes."
                    },
                );
            }
            SwarmTemplateId::SwarmTestRepair => {
                let mut pkg_body = if slices.is_empty() {
                    if pt {
                    "Execute a suíte completa, agrupe as falhas por pacote e atribua 1 worker nomeado por pacote quebrado. Use um verificador para cada 2 a 4 workers; ao terminar, acorde os verificadores para reexecutar a suíte inteira."
                } else {
                    "Run the full test suite, group failures by package, and assign 1 named worker per failing package. Use one verifier for every 2 to 4 workers; once done, wake the verifiers to re-run the entire suite."
                }
                .to_string()
                } else {
                    let mut lines = worker_lines(&contracts, &names, draft.template, pt);
                    lines.extend(verifier_lines(
                    &names,
                    if pt {
                        "reexecuta a suíte completa e confirma que nenhuma asserção foi enfraquecida."
                    } else {
                        "re-runs the full suite and confirms no assertions were weakened."
                    },
                    pt,
                ));
                    lines.join("\n")
                };
                if let Some(note) = brief_gap_note(&contracts, pt) {
                    pkg_body.push_str("\n\n");
                    pkg_body.push_str(note);
                }
                push_section(
                    &mut out,
                    if pt {
                        "Pacotes com falha"
                    } else {
                        "Failing packages"
                    },
                    &pkg_body,
                );
            }
            SwarmTemplateId::Boost => {
                if !slices.is_empty() {
                    push_section(
                        &mut out,
                        if pt {
                            "Áreas críticas / hipóteses"
                        } else {
                            "Focus areas / hypotheses"
                        },
                        &format_bullets(&slices),
                    );
                }
                if !draft.lean_mode {
                    push_section(
                        &mut out,
                        if pt {
                            "Pipeline iterativo"
                        } else {
                            "Iterative pipeline"
                        },
                        if pt {
                            "1. Implementação ou investigação inicial com análise de causa raiz.\n2. Rodadas de desafio e melhoria tentando quebrar a tentativa anterior (casos de borda, race conditions, invariantes).\n3. Verificação independente pelo orquestrador antes de encerrar."
                        } else {
                            "1. Initial implementation or investigation grounded in root-cause analysis.\n2. Challenge and refinement rounds actively trying to break the prior attempt (edge cases, race conditions, invariants).\n3. Independent verification by the orchestrator before finishing."
                        },
                    );
                }
            }
            SwarmTemplateId::Teamwork => {
                let path_desc = match draft.teamwork_path {
                    TeamworkPath::DistributedCoding => {
                        if pt {
                            "Distributed coding — projeto multi-marco com workers paralelos coordenados."
                        } else {
                            "Distributed coding — multi-milestone project with coordinated parallel workers."
                        }
                    }
                    TeamworkPath::IterativeCoding => {
                        if pt {
                            "Iterative coding (\"keep it small\") — entregas curtas e iterativas em escopo enxuto."
                        } else {
                            "Iterative coding (\"keep it small\") — short iterative deliveries within a tight scope."
                        }
                    }
                    TeamworkPath::DocumentReview => {
                        if pt {
                            "Document review — revisão estruturada de documentos/especificações com auditoria."
                        } else {
                            "Document review — structured document/spec review with independent auditing."
                        }
                    }
                    TeamworkPath::MathProof => {
                        if pt {
                            "Math proof — desenvolvimento e verificação rigorosa de prova matemática."
                        } else {
                            "Math proof — rigorous derivation and verification of a mathematical proof."
                        }
                    }
                };
                push_section(
                    &mut out,
                    if pt {
                        "Caminho do Teamwork"
                    } else {
                        "Teamwork path"
                    },
                    path_desc,
                );
                if !draft.lean_mode {
                    let roles_body = match draft.teamwork_path {
                        TeamworkPath::IterativeCoding => {
                            if pt {
                                "Sem decomposição em múltiplos marcos: avance em ciclos curtos e iterativos mantendo o escopo enxuto, com revisão adversarial antes de encerrar."
                            } else {
                                "No upfront multi-milestone decomposition: work in short iterative cycles within a tight scope, with adversarial review before finishing."
                            }
                        }
                        TeamworkPath::DocumentReview => {
                            if pt {
                                "Sentinel, Explorers e revisores analisam o documento/especificação; Critic, Challenger, Auditor e Success Auditor validam rigor, lacunas e consistência antes da aprovação."
                            } else {
                                "Sentinel, Explorers, and reviewers analyze the document/spec; Critic, Challenger, Auditor, and Success Auditor validate rigor, gaps, and consistency before approval."
                            }
                        }
                        TeamworkPath::MathProof => {
                            if pt {
                                "Sentinel e provadores desenvolvem os lemas e passos da demonstração; Critic, Challenger, Auditor e Success Auditor verificam cada passo de forma adversarial."
                            } else {
                                "Sentinel and provers develop the lemmas and proof steps; Critic, Challenger, Auditor, and Success Auditor verify each step adversarially."
                            }
                        }
                        TeamworkPath::DistributedCoding => {
                            if pt {
                                "Sentinel, Project Orchestrator, Explorers e Workers executam os marcos; Critic, Challenger, Auditor e Success Auditor revisam de forma adversarial antes de cada avanço."
                            } else {
                                "Sentinel, Project Orchestrator, Explorers, and Workers execute milestones; Critic, Challenger, Auditor, and Success Auditor run adversarial gates before each advance."
                            }
                        }
                    };
                    push_section(
                        &mut out,
                        if pt {
                            "Papéis e portões adversariais"
                        } else {
                            "Roles and adversarial gates"
                        },
                        roles_body,
                    );
                }

                let done = draft.teamwork_done.trim();
                let keep = draft.teamwork_keep.trim();
                let check = draft.teamwork_check.trim();
                let mut scope_lines = Vec::new();
                if !done.is_empty() {
                    scope_lines.push(if pt {
                        format!("- Pronto quando: {done}")
                    } else {
                        format!("- Done when: {done}")
                    });
                }
                if !keep.is_empty() {
                    scope_lines.push(if pt {
                        format!("- Manter / não mudar: {keep}")
                    } else {
                        format!("- Keep / do not change: {keep}")
                    });
                }
                if !check.is_empty() {
                    scope_lines.push(if pt {
                        format!("- Como verificar: {check}")
                    } else {
                        format!("- How to check: {check}")
                    });
                }
                if scope_lines.is_empty() {
                    match (mode, pt) {
                        (SwarmRenderMode::QuickTemplate, true) => {
                            scope_lines
                                .push("- Pronto quando: {{input?:pronto_quando}}".to_string());
                            scope_lines.push("- Manter / não mudar: {{input?:manter}}".to_string());
                            scope_lines
                                .push("- Como verificar: {{input?:como_verificar}}".to_string());
                        }
                        (SwarmRenderMode::QuickTemplate, false) => {
                            scope_lines.push("- Done when: {{input?:done_when}}".to_string());
                            scope_lines.push("- Keep / do not change: {{input?:keep}}".to_string());
                            scope_lines.push("- How to check: {{input?:how_to_check}}".to_string());
                        }
                        (SwarmRenderMode::PlainCopy, true) => {
                            scope_lines.push(
                                "Defina o quê entregar (não prescreva o como): pergunte apenas decisões bloqueantes antes de iniciar os marcos."
                                    .to_string(),
                            );
                        }
                        (SwarmRenderMode::PlainCopy, false) => {
                            scope_lines.push(
                                "Specify what to deliver (not how to implement it): interview only for blocking decisions before starting milestones."
                                    .to_string(),
                            );
                        }
                    }
                }
                push_section(
                    &mut out,
                    if pt {
                        "Escopo (o quê, não o como)"
                    } else {
                        "Scope (what, not how)"
                    },
                    &scope_lines.join("\n"),
                );
                if !slices.is_empty() {
                    let slices_heading = if draft.teamwork_path == TeamworkPath::IterativeCoding {
                        if pt {
                            "Passos iterativos"
                        } else {
                            "Iterative steps"
                        }
                    } else if pt {
                        "Marcos"
                    } else {
                        "Milestones"
                    };
                    push_section(&mut out, slices_heading, &format_bullets(&slices));
                }
            }
            SwarmTemplateId::Subagents => {
                if !slices.is_empty() {
                    push_section(
                        &mut out,
                        if pt {
                            "Escopo da delegação"
                        } else {
                            "Delegation scope"
                        },
                        &format_bullets(&slices),
                    );
                }
                push_section(
                    &mut out,
                    if pt {
                        "Contexto isolado e retorno"
                    } else {
                        "Isolated context and return format"
                    },
                    subagent_return_body(&draft.subagent_target, pt),
                );
            }
        }

        if spec.supports_workspace_isolation {
            let ws = match draft.workspace_isolation {
                WorkspaceIsolation::Shared => {
                    if pt {
                        "Workspace compartilhado (padrão do `/swarm`): cada worker edita apenas os arquivos atribuídos, sem sobreposição."
                    } else {
                        "Shared workspace (default for `/swarm`): each worker edits only its assigned files with no overlap."
                    }
                }
                WorkspaceIsolation::PerWorkerCopy => {
                    if pt {
                        "Cópias de trabalho isoladas por worker (worktree/branch separada). Integre os diffs apenas após verificação."
                    } else {
                        "Isolated per-worker working copies (separate worktree/branch). Integrate diffs only after verification."
                    }
                }
            };
            push_section(&mut out, "Workspace", ws);
        }
    }

    let mut constraint_lines: Vec<String> = constraints.iter().map(|s| format!("- {s}")).collect();
    if spec.read_only {
        constraint_lines.insert(
            0,
            if pt {
                "- Somente leitura: não modifique nenhum arquivo do repositório.".to_string()
            } else {
                "- Read-only: do not modify any repository files.".to_string()
            },
        );
    }
    if draft.template == SwarmTemplateId::SwarmTestRepair {
        constraint_lines.insert(
            0,
            if pt {
                "- Não remova, ignore nem enfraqueça asserções para fazer testes passarem."
                    .to_string()
            } else {
                "- Do not delete, skip, or weaken assertions to make tests pass.".to_string()
            },
        );
    }
    if !constraint_lines.is_empty() {
        push_section(
            &mut out,
            if pt { "Restrições" } else { "Constraints" },
            &constraint_lines.join("\n"),
        );
    }

    let checked_swarm = matches!(
        draft.template,
        SwarmTemplateId::SwarmParallelImpl
            | SwarmTemplateId::SwarmCrossModel
            | SwarmTemplateId::SwarmTestRepair
    );
    let default_verify = match draft.template {
        SwarmTemplateId::SwarmInvestigation => {
            if pt {
                "Confirme que cada causa raiz apontada tem evidência direta (arquivo:linha ou reprodução) e que nenhum arquivo foi alterado."
            } else {
                "Confirm each reported root cause cites direct evidence (file:line or reproduction) and that no files were modified."
            }
        }
        SwarmTemplateId::SwarmTestRepair => {
            if pt {
                "Reexecute a suíte completa de testes e reporte o resultado final de todos os pacotes."
            } else {
                "Re-run the full test suite and report the final outcome across all packages."
            }
        }
        SwarmTemplateId::SwarmParallelImpl | SwarmTemplateId::SwarmCrossModel => {
            if pt {
                "Execute os testes e validações relevantes."
            } else {
                "Run the relevant tests and checks."
            }
        }
        _ => {
            if pt {
                "Execute os testes e validações relevantes e reporte exatamente os comandos rodados e seus resultados."
            } else {
                "Run the relevant tests and checks and report the exact commands executed and their results."
            }
        }
    };
    let mut verify_body = if verification.is_empty() {
        match (mode, pt) {
            (SwarmRenderMode::QuickTemplate, true) => "{{input?:verificacao}}",
            (SwarmRenderMode::QuickTemplate, false) => "{{input?:verification}}",
            (SwarmRenderMode::PlainCopy, _) => default_verify,
        }
    } else {
        verification
    }
    .to_string();
    if checked_swarm {
        verify_body.push('\n');
        verify_body.push_str(if pt {
            "Cada critério volta como passou, falhou ou não executado, com comando e saída; falha volta ao autor; no máximo 3 rodadas de correção, depois relate o que resta. O verificador confere ao menos um caso além dos testes existentes e não conserta o código. Ele recebe o pedido, os critérios, as decisões tomadas e a mudança, sem a justificativa do autor. Só reprova citando o critério violado e a prova (arquivo:linha ou saída); dúvida sem prova vira pergunta no relatório, não defeito. Não reabre decisão registrada no pedido. Worker ou verificador que falhou ou não respondeu conta como não executado, nunca como aprovado."
        } else {
            "Report each criterion as passed, failed, or not run, with command and output; failures go back to the author; at most 3 fix rounds, then report what remains. The verifier checks at least one case beyond the existing tests and does not fix the code. It receives the request, the criteria, the decisions made, and the change, without the author's justification. It fails a criterion only by citing it with proof (file:line or output); a doubt without proof becomes a question in the report, not a defect. It does not reopen decisions recorded in the request. A worker or verifier that failed or did not respond counts as not run, never as passed."
        });
    }
    if draft.template == SwarmTemplateId::Teamwork && draft.lean_mode {
        verify_body.push('\n');
        verify_body.push_str(if pt {
            "Inclua uma verificação objetiva (comando, teste ou critério observável) para cada requisito."
        } else {
            "Include an objective check (command, test, or observable criterion) for each requirement."
        });
    }
    push_section(
        &mut out,
        if pt { "Verificação" } else { "Verification" },
        &verify_body,
    );

    if !draft.role_contracts.is_empty() {
        let contract_opts = super::contracts::ContractValidationOptions {
            target: draft.target,
            ..Default::default()
        };
        let rendered = super::contracts::render_role_contracts_markdown(
            &draft.role_contracts,
            &contract_opts,
            lang,
        );
        push_section(
            &mut out,
            if pt {
                "Contratos de papel e entrega"
            } else {
                "Role and handoff contracts"
            },
            &rendered,
        );
    }

    if !draft.context_notes.is_empty() {
        let notes = draft
            .context_notes
            .iter()
            .filter_map(|note| {
                let b = note.text.trim();
                if b.is_empty() {
                    return None;
                }
                let l = note.label.trim();
                if l.is_empty() {
                    Some(format!("- {b}"))
                } else {
                    Some(format!("### {l}\n{b}"))
                }
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        if !notes.is_empty() {
            push_section(
                &mut out,
                if pt {
                    "Contexto de referência"
                } else {
                    "Reference context"
                },
                &notes,
            );
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monta o rascunho de um caso de `enxame-casos.json`.
    pub(super) fn fixture_draft(case: &serde_json::Value) -> SwarmPromptDraft {
        let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
        let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
        let target = case["target"]
            .as_str()
            .and_then(SwarmTarget::from_wire_name)
            .unwrap_or(SwarmTarget::Antigravity);
        let subagent_target = case["subagent_target"]
            .as_str()
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| "research".to_string());
        SwarmPromptDraft {
            template: SwarmTemplateId::parse(&text(&case["template"])).expect("template"),
            target,
            goal: text(&case["goal"]),
            slices: list(&case["slices"])
                .iter()
                .map(|s| WorkerSlice {
                    name: text(&s["name"]),
                    owns: text(&s["owns"]),
                    avoid: text(&s["avoid"]),
                    depends_on: text(&s["depends_on"]),
                    done_when: text(&s["done_when"]),
                    returns: text(&s["returns"]),
                })
                .collect(),
            constraints: list(&case["constraints"]).iter().map(text).collect(),
            verification: text(&case["verification"]),
            verifier_model: text(&case["verifier_model"]),
            subagent_target,
            lean_mode: case["leanMode"].as_bool().unwrap_or(false),
            ..Default::default()
        }
    }

    #[test]
    fn matches_shared_fixture_byte_for_byte() {
        let root: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../docs/qa/refinamento/enxame-casos.json"
        ))
        .expect("enxame-casos.json");
        let cases = root["casos"].as_array().expect("casos");
        assert!(!cases.is_empty());
        for case in cases {
            let draft = fixture_draft(case);
            for (key, lang) in [("pt", "pt-BR"), ("en", "en")] {
                assert_eq!(
                    render_swarm_prompt(&draft, lang),
                    case[key].as_str().expect("saída esperada"),
                    "{} ({lang})",
                    case["nome"]
                );
            }
        }
    }

    #[test]
    fn specs_cover_exactly_seven_official_templates_without_debate() {
        let specs = all_swarm_template_specs();
        assert_eq!(specs.len(), 7);
        assert_eq!(SwarmTemplateId::ALL.len(), 7);
        for id in SwarmTemplateId::ALL {
            assert_ne!(id.as_str(), "debate");
            let spec = swarm_template_spec(id);
            assert_eq!(spec.id, id);
            assert_eq!(spec.command, id.command());
            assert_eq!(spec.group, id.group());
            assert_eq!(SwarmTemplateId::parse(id.as_str()), Some(id));
            assert!(!spec.structure_sections.is_empty());
        }
        assert!(
            swarm_template_spec(SwarmTemplateId::SwarmParallelImpl).supports_workspace_isolation
        );
        assert!(swarm_template_spec(SwarmTemplateId::SwarmCrossModel).supports_workspace_isolation);
        assert!(swarm_template_spec(SwarmTemplateId::SwarmTestRepair).supports_workspace_isolation);
        assert!(
            !swarm_template_spec(SwarmTemplateId::SwarmInvestigation).supports_workspace_isolation
        );
        assert!(swarm_template_spec(SwarmTemplateId::SwarmCrossModel).supports_verifier_model);
        assert!(swarm_template_spec(SwarmTemplateId::Teamwork).supports_teamwork_path);
        assert!(swarm_template_spec(SwarmTemplateId::Subagents).supports_subagent_target);
        assert!(swarm_template_spec(SwarmTemplateId::SwarmInvestigation).read_only);
    }

    #[test]
    fn renders_all_templates_in_pt_and_en() {
        for id in SwarmTemplateId::ALL {
            let mut draft = SwarmPromptDraft::for_template(id);
            draft.goal = "Refactor auth flow".to_string();
            draft.slices = vec!["src/auth.rs".into(), "src/session.rs".into()];
            draft.constraints = vec!["No new deps".to_string()];

            let pt = render_swarm_prompt(&draft, "pt-BR");
            let en = render_swarm_prompt(&draft, "en");
            let expected_lead = if id == SwarmTemplateId::Subagents {
                "@research"
            } else {
                id.command()
            };
            assert!(pt.starts_with(expected_lead), "pt {id:?}: {pt}");
            assert!(en.starts_with(expected_lead), "en {id:?}: {en}");
            assert!(pt.contains("Refactor auth flow"));
            assert!(en.contains("Refactor auth flow"));
            assert!(pt.contains("Restrições"));
            assert!(en.contains("Constraints"));
            assert!(pt.contains("Verificação"));
            assert!(en.contains("Verification"));
        }
    }

    #[test]
    fn empty_goal_uses_localized_placeholder() {
        let draft = SwarmPromptDraft::for_template(SwarmTemplateId::Boost);
        let pt = render_swarm_prompt(&draft, "pt-BR");
        let en = render_swarm_prompt(&draft, "en");
        assert!(pt.starts_with("/boost [Descreva o objetivo...]"));
        assert!(en.starts_with("/boost [Describe the goal...]"));
    }

    #[test]
    fn sanitizes_subagent_target() {
        assert_eq!(
            sanitize_subagent_target("  @@browser agent!  "),
            "browser-agent"
        );
        assert_eq!(sanitize_subagent_target("   "), "research");
        assert_eq!(sanitize_subagent_target("custom-qa_1.0"), "custom-qa_1.0");

        let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::Subagents);
        draft.subagent_target = "@@browser".to_string();
        draft.goal = "Check login flow".to_string();
        assert!(render_swarm_prompt(&draft, "en").starts_with("@browser Check login flow"));
    }

    #[test]
    fn supports_per_worker_copy_and_verifier_model() {
        let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::SwarmCrossModel);
        draft.goal = "Add cache layer".to_string();
        draft.workspace_isolation = WorkspaceIsolation::PerWorkerCopy;
        draft.verifier_model = "claude-opus".to_string();
        let pt = render_swarm_prompt(&draft, "pt-BR");
        let en = render_swarm_prompt(&draft, "en");
        assert!(pt.contains("Cópias de trabalho isoladas"));
        assert!(en.contains("Isolated per-worker working copies"));
        assert!(pt.contains("claude-opus"));
        assert!(en.contains("claude-opus"));
    }

    #[test]
    fn renders_all_teamwork_paths_and_scope() {
        let expected_en = [
            (TeamworkPath::DistributedCoding, "Distributed coding"),
            (TeamworkPath::IterativeCoding, "keep it small"),
            (TeamworkPath::DocumentReview, "Document review"),
            (TeamworkPath::MathProof, "Math proof"),
        ];
        for (path, marker) in expected_en {
            let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::Teamwork);
            draft.goal = "Deliver milestone set".to_string();
            draft.teamwork_path = path;
            draft.teamwork_done = "All gates approved".to_string();
            draft.teamwork_keep = "Public API unchanged".to_string();
            draft.teamwork_check = "cargo test --workspace".to_string();
            let rendered = render_swarm_prompt(&draft, "en");
            assert!(rendered.starts_with("/teamwork "));
            assert!(rendered.contains(marker), "missing {marker} in {rendered}");
            if path == TeamworkPath::IterativeCoding {
                assert!(rendered.contains("No upfront multi-milestone decomposition"));
            } else {
                assert!(rendered.contains("Sentinel"));
                assert!(rendered.contains("Success Auditor"));
            }
            assert!(rendered.contains("All gates approved"));
            assert!(rendered.contains("Public API unchanged"));
            assert!(rendered.contains("cargo test --workspace"));
        }
    }

    #[test]
    fn drop_sources_purges_revoked_remote_notes_and_preserves_local_edits() {
        let remote_revoked = SourceAttachmentId {
            source_id: "fonte-drive".to_string(),
            stale_accepted: false,
            nonce: "n1".to_string(),
        };
        let remote_other = SourceAttachmentId {
            source_id: "fonte-notion".to_string(),
            stale_accepted: true,
            nonce: "n2".to_string(),
        };
        let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::SwarmCrossModel);
        draft.goal = "Objetivo editado".to_string();
        draft.slices = vec![WorkerSlice::from("modulo-a")];
        draft.context_notes = vec![
            SwarmContextNote {
                label: "spec.md".to_string(),
                text: "texto secreto do drive".to_string(),
                source: Some(remote_revoked),
            },
            SwarmContextNote {
                label: "notes.md".to_string(),
                text: "texto de outra fonte".to_string(),
                source: Some(remote_other.clone()),
            },
            SwarmContextNote {
                label: "spec.md".to_string(),
                text: "texto local permitido".to_string(),
                source: None,
            },
        ];

        let before = render_swarm_prompt(&draft, "pt-BR");
        assert!(before.contains("texto secreto do drive"));
        assert!(before.contains("texto de outra fonte"));
        assert!(before.contains("texto local permitido"));

        assert!(!draft.drop_sources(&HashSet::new()));
        assert!(draft.drop_sources(&HashSet::from(["fonte-drive".to_string()])));
        assert!(!draft.drop_sources(&HashSet::from(["fonte-drive".to_string()])));

        assert_eq!(draft.template, SwarmTemplateId::SwarmCrossModel);
        assert_eq!(draft.goal, "Objetivo editado");
        assert_eq!(draft.slices, vec![WorkerSlice::from("modulo-a")]);
        assert_eq!(
            draft.context_notes,
            vec![
                SwarmContextNote {
                    label: "notes.md".to_string(),
                    text: "texto de outra fonte".to_string(),
                    source: Some(remote_other),
                },
                SwarmContextNote {
                    label: "spec.md".to_string(),
                    text: "texto local permitido".to_string(),
                    source: None,
                },
            ]
        );

        let after = render_swarm_prompt(&draft, "pt-BR");
        assert!(!after.contains("texto secreto do drive"));
        assert!(after.contains("texto de outra fonte"));
        assert!(after.contains("texto local permitido"));
    }

    #[test]
    fn lean_mode_for_boost_and_teamwork_and_leaves_others_unchanged() {
        let mut boost = SwarmPromptDraft::for_template(SwarmTemplateId::Boost);
        boost.goal = "Resolver deadlock".to_string();
        boost.slices = vec!["pool.rs".into()];
        boost.constraints = vec!["Sem deps".to_string()];
        boost.lean_mode = true;
        let boost_pt = render_swarm_prompt(&boost, "pt-BR");
        let boost_en = render_swarm_prompt(&boost, "en");
        assert!(boost_pt.starts_with("/boost Resolver deadlock"));
        assert!(boost_pt.contains("## Áreas críticas / hipóteses\n- pool.rs"));
        assert!(boost_pt.contains("## Restrições\n- Sem deps"));
        assert!(boost_pt.contains("## Verificação"));
        assert!(!boost_pt.contains("## Pipeline iterativo"));
        assert!(!boost_en.contains("## Iterative pipeline"));

        let mut tw = SwarmPromptDraft::for_template(SwarmTemplateId::Teamwork);
        tw.goal = "Entregar migração".to_string();
        tw.teamwork_done = "Testes verdes".to_string();
        tw.teamwork_keep = "API pública".to_string();
        tw.teamwork_check = "cargo test".to_string();
        tw.slices = vec!["M1".into()];
        tw.lean_mode = true;
        let tw_pt = render_swarm_prompt(&tw, "pt-BR");
        let tw_en = render_swarm_prompt(&tw, "en");
        assert!(!tw_pt.contains("Papéis e portões adversariais"));
        assert!(!tw_en.contains("Roles and adversarial gates"));
        for role in [
            "Sentinel",
            "Project Orchestrator",
            "Explorers",
            "Critic",
            "Challenger",
            "Auditor",
            "Success Auditor",
        ] {
            assert!(!tw_pt.contains(role), "pt leaked role {role}: {tw_pt}");
            assert!(!tw_en.contains(role), "en leaked role {role}: {tw_en}");
        }
        assert!(tw_pt.contains("## Caminho do Teamwork"));
        assert!(tw_pt.contains("## Escopo (o quê, não o como)"));
        assert!(tw_pt.contains("## Marcos\n- M1"));
        assert!(tw_pt.contains(
            "Inclua uma verificação objetiva (comando, teste ou critério observável) para cada requisito."
        ));
        assert!(tw_en.contains(
            "Include an objective check (command, test, or observable criterion) for each requirement."
        ));

        for id in [
            SwarmTemplateId::SwarmParallelImpl,
            SwarmTemplateId::SwarmCrossModel,
            SwarmTemplateId::SwarmInvestigation,
            SwarmTemplateId::SwarmTestRepair,
            SwarmTemplateId::Subagents,
        ] {
            let mut normal = SwarmPromptDraft::for_template(id);
            normal.goal = "Obj".to_string();
            let mut lean = normal.clone();
            lean.lean_mode = true;
            assert_eq!(
                render_swarm_prompt(&normal, "pt-BR"),
                render_swarm_prompt(&lean, "pt-BR")
            );
            assert_eq!(
                render_swarm_prompt(&normal, "en"),
                render_swarm_prompt(&lean, "en")
            );
        }
    }

    #[test]
    fn adapts_antigravity_subagent_returns_and_external_targets() {
        for (target, needle_pt, needle_en) in [
            (
                "research",
                "o que foi lido (arquivos/fontes)",
                "what was read (files/sources)",
            ),
            ("browser", "URLs/telas visitadas", "URLs/screens visited"),
            (
                "REVIEW",
                "achados agrupados por severidade",
                "findings grouped by severity",
            ),
            (
                "@@test",
                "contagem de passou/falhou/não executado",
                "passed/failed/not-run counts",
            ),
            (
                "subagent",
                "Execute esta tarefa autocontida em segundo plano",
                "Execute this self-contained task in the background",
            ),
            (
                "custom-agent",
                "Execute esta tarefa autocontida em segundo plano",
                "Execute this self-contained task in the background",
            ),
        ] {
            let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::Subagents);
            draft.goal = "Tarefa".to_string();
            draft.subagent_target = target.to_string();
            assert!(
                render_swarm_prompt(&draft, "pt-BR").contains(needle_pt),
                "pt {target}"
            );
            assert!(
                render_swarm_prompt(&draft, "en").contains(needle_en),
                "en {target}"
            );
        }

        for target in [
            SwarmTarget::CodexSubagents,
            SwarmTarget::ClaudeSubagents,
            SwarmTarget::ClaudeAgentTeams,
        ] {
            assert_eq!(
                SwarmTarget::from_wire_name(target.wire_name()),
                Some(target)
            );
            let mut draft = SwarmPromptDraft::for_template(SwarmTemplateId::SwarmParallelImpl);
            draft.target = target;
            draft.goal = "Entregar feature".to_string();
            let pt = render_swarm_prompt(&draft, "pt-BR");
            let en = render_swarm_prompt(&draft, "en");
            assert!(pt.starts_with("Entregar feature\n\n## Destino e coordenação"));
            assert!(en.starts_with("Entregar feature\n\n## Target and coordination"));
            assert!(!pt.contains("/swarm"));
            assert!(!pt.contains("/boost"));
            assert!(!pt.contains("/teamwork"));
            assert!(!pt.contains("@subagent"));
        }
    }

    #[test]
    fn quick_template_mode_emits_interactive_placeholders_across_all_templates_and_targets() {
        let targets = [
            SwarmTarget::Antigravity,
            SwarmTarget::CodexSubagents,
            SwarmTarget::ClaudeSubagents,
            SwarmTarget::ClaudeAgentTeams,
        ];
        for id in SwarmTemplateId::ALL {
            for target in targets {
                let mut draft = SwarmPromptDraft::for_template(id);
                draft.target = target;

                let plain_pt =
                    render_swarm_prompt_with_mode(&draft, "pt-BR", SwarmRenderMode::PlainCopy);
                let plain_en =
                    render_swarm_prompt_with_mode(&draft, "en", SwarmRenderMode::PlainCopy);
                assert!(plain_pt.contains("[Descreva o objetivo...]"));
                assert!(plain_en.contains("[Describe the goal...]"));
                assert!(!plain_pt.contains("{{textarea:objetivo}}"));
                assert!(!plain_en.contains("{{textarea:goal}}"));

                let quick_pt =
                    render_swarm_prompt_with_mode(&draft, "pt-BR", SwarmRenderMode::QuickTemplate);
                let quick_en =
                    render_swarm_prompt_with_mode(&draft, "en", SwarmRenderMode::QuickTemplate);
                assert!(
                    quick_pt.contains("{{textarea:objetivo}}"),
                    "missing pt goal placeholder for {id:?}/{target:?}: {quick_pt}"
                );
                assert!(
                    quick_en.contains("{{textarea:goal}}"),
                    "missing en goal placeholder for {id:?}/{target:?}: {quick_en}"
                );
                assert!(
                    quick_pt.contains("{{input?:verificacao}}"),
                    "missing pt verification placeholder for {id:?}/{target:?}: {quick_pt}"
                );
                assert!(
                    quick_en.contains("{{input?:verification}}"),
                    "missing en verification placeholder for {id:?}/{target:?}: {quick_en}"
                );
                assert!(!quick_pt.contains("[Descreva o objetivo...]"));
                assert!(!quick_en.contains("[Describe the goal...]"));

                if id == SwarmTemplateId::Teamwork && target == SwarmTarget::Antigravity {
                    assert!(quick_pt.contains("- Pronto quando: {{input?:pronto_quando}}"));
                    assert!(quick_pt.contains("- Manter / não mudar: {{input?:manter}}"));
                    assert!(quick_pt.contains("- Como verificar: {{input?:como_verificar}}"));
                    assert!(quick_en.contains("- Done when: {{input?:done_when}}"));
                    assert!(quick_en.contains("- Keep / do not change: {{input?:keep}}"));
                    assert!(quick_en.contains("- How to check: {{input?:how_to_check}}"));
                }
            }
        }

        // Filled fields are preserved verbatim even in QuickTemplate mode.
        let mut filled = SwarmPromptDraft::for_template(SwarmTemplateId::Teamwork);
        filled.goal = "Ship v2".into();
        filled.verification = "cargo test".into();
        filled.teamwork_done = "All green".into();
        let quick = render_swarm_prompt_with_mode(&filled, "en", SwarmRenderMode::QuickTemplate);
        assert!(quick.contains("/teamwork Ship v2"));
        assert!(quick.contains("cargo test"));
        assert!(quick.contains("- Done when: All green"));
        assert!(!quick.contains("{{textarea:goal}}"));
        assert!(!quick.contains("{{input?:verification}}"));
        assert!(!quick.contains("{{input?:done_when}}"));
    }

    #[test]
    fn quick_template_swarm_prompt_exports_valid_espanso_form_with_multiline() {
        let draft = SwarmPromptDraft::for_template(SwarmTemplateId::SwarmParallelImpl);
        let body = render_swarm_prompt_with_mode(&draft, "en", SwarmRenderMode::QuickTemplate);
        let prompt = crate::quick::QuickPrompt::new("swarm-1", "Swarm Parallel", body, 100);
        let lib = crate::quick::QuickLibrary {
            folders: vec![],
            prompts: vec![prompt],
        };
        let exported = crate::quick::export_espanso_yaml(&lib);
        assert_eq!(exported.exported, 1);
        assert_eq!(exported.skipped_secrets, 0);
        assert!(
            exported.content.contains("form: |-"),
            "expected Espanso form output:\n{}",
            exported.content
        );
        assert!(
            exported.content.contains("form_fields:"),
            "expected form_fields block:\n{}",
            exported.content
        );
        assert!(
            exported.content.contains("multiline: true"),
            "expected multiline: true for textarea goal:\n{}",
            exported.content
        );
        assert!(exported.content.contains("[[goal]]"));
        assert!(exported.content.contains("[[verification]]"));
    }
}
