//! Contratos de papel e entregas encadeadas com vínculo opcional de `SkillRef` (C4).
//!
//! Os nomes internos de etapa (`esclarecer`, `planejar`, `revisar`) **não** equivalem
//! automaticamente a IDs do catálogo de skills. Qualquer vínculo com [`SkillRef`] é sempre
//! explícito e opcional.
//!
//! Tudo aqui é puro e textual: apenas valida contratos localmente e renderiza instruções em
//! Markdown, sem iniciar agentes e sem prometer fiscalização do destino externo.

use super::templates::{SwarmTarget, WorkerSlice};
use crate::skills::catalog::SkillRef;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Aviso explícito de C4.1 (PT): nomes internos não equivalem a IDs do catálogo.
pub const INTERNAL_STEP_NAMES_DISCLAIMER_PT: &str = "Nomes internos de etapa (esclarecer, planejar, revisar) não equivalem automaticamente a IDs do catálogo de skills; o vínculo a SkillRef é sempre explícito e opcional.";
/// Aviso explícito de C4.1 (EN): nomes internos não equivalem a IDs do catálogo.
pub const INTERNAL_STEP_NAMES_DISCLAIMER_EN: &str = "Internal step names (esclarecer, planejar, revisar) do not automatically match skill catalog IDs; linking a SkillRef is always explicit and optional.";

/// Aviso explícito de CPC4 (PT): prévia local não fiscaliza destino externo.
pub const PREVIEW_NO_ENFORCEMENT_PT: &str =
    "Prévia local: este texto não fiscaliza a execução no destino externo nem inicia agentes.";
/// Aviso explícito de CPC4 (EN): prévia local não fiscaliza destino externo.
pub const PREVIEW_NO_ENFORCEMENT_EN: &str = "Local preview: this text does not enforce execution in the external target and does not start agents.";

/// Modo de uso de uma skill vinculada explicitamente a uma etapa (C4.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillUseMode {
    /// Referenciada explicitamente no prompt da etapa.
    #[default]
    ExplicitReference,
    /// Marcada para pré-carga explícita no destino (não executa automaticamente).
    AgentPreload,
    /// Apenas orientação consultiva, sem exigir invocação dedicada.
    AdvisoryOnly,
}

impl SkillUseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ExplicitReference => "explicit_reference",
            Self::AgentPreload => "agent_preload",
            Self::AdvisoryOnly => "advisory_only",
        }
    }
}

/// Vínculo explícito e opcional de uma [`SkillRef`] a uma etapa/papel (C4.1 / C4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepSkillBinding {
    pub skill: SkillRef,
    pub mode: SkillUseMode,
    /// Origem/proveniência da skill (ex.: `catalogo-local`, `builtin`, `projeto`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub provenance: String,
}

impl Default for StepSkillBinding {
    fn default() -> Self {
        Self {
            skill: SkillRef {
                id: String::new(),
                version: 1,
                digest: None,
            },
            mode: SkillUseMode::ExplicitReference,
            provenance: String::new(),
        }
    }
}

/// Contrato de entrega de uma etapa/papel em um fluxo encadeado (C4.1 / C4.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoleStepContract {
    pub step_id: String,
    /// Papel ou responsável pela entrega.
    pub role: String,
    /// Método de execução descrito em texto livre (independente do ID de catálogo).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub method: String,
    /// Vínculo explícito e opcional a uma skill do catálogo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_binding: Option<StepSkillBinding>,
    /// Etapa produtora principal esperada antes desta etapa.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub producer: Option<String>,
    /// Etapas consumidoras desta entrega.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub consumers: Vec<String>,
    /// Campos obrigatórios que precisam estar disponíveis antes da etapa.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub required_inputs: Vec<String>,
    /// Campos produzidos por esta etapa.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<String>,
    /// Prova objetiva exigida para aceitar a entrega.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub acceptance_evidence: String,
    /// Condição explícita de parada ou escalonamento.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stop_condition: String,
    /// Caminhos ou padrões de escrita atribuídos a este papel (usado para detectar conflitos paralelos).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub write_paths: Vec<String>,
    /// Etapas das quais esta etapa depende explicitamente.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
}

impl RoleStepContract {
    /// Cria um contrato base a partir de um [`WorkerSlice`] existente (C4.1).
    pub fn from_worker_slice(slice: &WorkerSlice, index: usize) -> Self {
        let step_id = if slice.name.trim().is_empty() {
            format!("step-{}", index + 1)
        } else {
            slice.name.trim().to_string()
        };
        let depends_on: Vec<String> = slice
            .depends_on
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let write_paths = if slice.owns.trim().is_empty() {
            Vec::new()
        } else {
            vec![slice.owns.trim().to_string()]
        };
        Self {
            step_id: step_id.clone(),
            role: step_id,
            method: String::new(),
            skill_binding: None,
            producer: depends_on.first().cloned(),
            consumers: Vec::new(),
            required_inputs: Vec::new(),
            outputs: if slice.returns.trim().is_empty() {
                Vec::new()
            } else {
                vec![slice.returns.trim().to_string()]
            },
            acceptance_evidence: slice.done_when.trim().to_string(),
            stop_condition: String::new(),
            write_paths,
            depends_on,
        }
    }
}

/// Entrada leve do catálogo atual usada para checar versão e digest de [`SkillRef`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogSkillSnapshot {
    pub id: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
}

impl From<&SkillRef> for CatalogSkillSnapshot {
    fn from(r: &SkillRef) -> Self {
        Self {
            id: r.id.clone(),
            version: r.version,
            digest: r.digest.clone(),
        }
    }
}

/// Suporte declarado do destino para delegação multiagente (C4.3 / C4.5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TargetDelegationSupport {
    #[default]
    Supported,
    Unavailable {
        reason: String,
    },
    Unknown {
        reason: String,
    },
}

/// Estado de confirmação de invocação de skill/etapa (C4.2).
/// Qualquer status confirmado exige evidência do destino.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InvocationStatus {
    UnconfirmedPreview,
    Confirmed {
        target: String,
        evidence_ref: String,
    },
}

impl InvocationStatus {
    pub fn is_valid(&self) -> bool {
        match self {
            Self::UnconfirmedPreview => true,
            Self::Confirmed {
                target,
                evidence_ref,
            } => !target.trim().is_empty() && !evidence_ref.trim().is_empty(),
        }
    }
}

/// Problema detectado ao validar contratos de papel/handoff (C4.2 / C4.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContractValidationIssue {
    EmptyStepId {
        index: usize,
    },
    DuplicateStepId {
        step_id: String,
    },
    MissingRequiredInput {
        step_id: String,
        field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        produced_later_by: Option<String>,
    },
    UnknownDependency {
        step_id: String,
        dependency_id: String,
    },
    OrderInversion {
        step_id: String,
        depends_on: String,
    },
    DependencyCycle {
        cycle: Vec<String>,
    },
    ParallelWriteConflict {
        step_a: String,
        step_b: String,
        path: String,
    },
    SkillNotFoundInCatalog {
        step_id: String,
        skill_id: String,
    },
    SkillVersionMismatch {
        step_id: String,
        skill_id: String,
        expected_version: u32,
        catalog_version: u32,
    },
    SkillDigestMismatch {
        step_id: String,
        skill_id: String,
        expected_digest: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        catalog_digest: Option<String>,
    },
    DelegationUnavailable {
        target: SwarmTarget,
        reason: String,
        single_agent_fallback_allowed: bool,
    },
    InvocationMissingEvidence {
        step_id: String,
    },
}

/// Opções de validação dos contratos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractValidationOptions {
    /// Entradas iniciais disponíveis antes da primeira etapa (ex.: `pedido`, `escopo`).
    pub initial_inputs: Vec<String>,
    /// Catálogo atual para conferir versão/digest. `None` pula checagem de catálogo.
    pub catalog: Option<Vec<CatalogSkillSnapshot>>,
    /// Destino alvo para o qual o prompt será renderizado.
    pub target: SwarmTarget,
    /// Suporte de delegação do destino.
    pub delegation_support: TargetDelegationSupport,
    /// Permite sugerir fluxo individual quando o destino não suporta delegação.
    pub allow_single_agent_fallback: bool,
    /// Status de invocação por `step_id`, para exigir evidência em confirmações.
    pub invocation_statuses: BTreeMap<String, InvocationStatus>,
}

/// Resultado da validação local dos contratos (C4.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractValidationReport {
    pub valid: bool,
    pub issues: Vec<ContractValidationIssue>,
    /// Indica se o fallback individual pode ser oferecido neste destino.
    pub single_agent_fallback_offered: bool,
    /// Aviso explícito de que a prévia local não fiscaliza o destino externo.
    pub local_preview_only: bool,
    pub agents_dispatched: usize,
}

impl ContractValidationReport {
    pub fn is_valid(&self) -> bool {
        self.valid && self.issues.is_empty()
    }
}

/// Valida contratos de papel/handoff reutilizando detecção de ordem, entradas ausentes e ciclos,
/// e adicionando conflitos de escrita paralela, divergência de versão/digest de `SkillRef`,
/// disponibilidade de delegação e exigência de evidência para invocação confirmada.
#[must_use]
pub fn validate_role_contracts(
    contracts: &[RoleStepContract],
    opts: &ContractValidationOptions,
) -> ContractValidationReport {
    let mut issues = Vec::new();
    let mut step_positions: HashMap<&str, usize> = HashMap::new();
    let mut field_producers: HashMap<&str, Vec<(&str, usize)>> = HashMap::new();

    for (idx, contract) in contracts.iter().enumerate() {
        let id = contract.step_id.trim();
        if id.is_empty() {
            issues.push(ContractValidationIssue::EmptyStepId { index: idx });
            continue;
        }
        if step_positions.insert(id, idx).is_some() {
            issues.push(ContractValidationIssue::DuplicateStepId {
                step_id: id.to_string(),
            });
            continue;
        }
        for out in &contract.outputs {
            let trimmed = out.trim();
            if !trimmed.is_empty() {
                field_producers.entry(trimmed).or_default().push((id, idx));
            }
        }
    }

    let mut available_fields: HashSet<&str> = opts
        .initial_inputs
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let mut adjacency: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();

    for (idx, contract) in contracts.iter().enumerate() {
        let step_id = contract.step_id.trim();
        if step_id.is_empty() {
            continue;
        }
        adjacency.entry(step_id).or_default();

        // Dependências explícitas e produtor principal.
        let mut upstream: Vec<&str> = contract
            .depends_on
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(prod) = contract.producer.as_deref().map(str::trim)
            && !prod.is_empty()
            && !upstream.contains(&prod)
        {
            upstream.push(prod);
        }

        for dep in upstream {
            match step_positions.get(dep) {
                None => issues.push(ContractValidationIssue::UnknownDependency {
                    step_id: step_id.to_string(),
                    dependency_id: dep.to_string(),
                }),
                Some(&dep_idx) => {
                    adjacency.entry(step_id).or_default().insert(dep);
                    if dep_idx >= idx && dep != step_id {
                        issues.push(ContractValidationIssue::OrderInversion {
                            step_id: step_id.to_string(),
                            depends_on: dep.to_string(),
                        });
                    }
                }
            }
        }

        // Consumidores declarados: `consumer` depende de `step_id`.
        for consumer in &contract.consumers {
            let cons = consumer.trim();
            if cons.is_empty() {
                continue;
            }
            if let Some(&cons_idx) = step_positions.get(cons) {
                adjacency.entry(cons).or_default().insert(step_id);
                if cons_idx <= idx && cons != step_id {
                    issues.push(ContractValidationIssue::OrderInversion {
                        step_id: cons.to_string(),
                        depends_on: step_id.to_string(),
                    });
                }
            }
        }

        // Entradas obrigatórias.
        for input in &contract.required_inputs {
            let field = input.trim();
            if field.is_empty() {
                continue;
            }
            if !available_fields.contains(field) {
                let produced_later_by = field_producers
                    .get(field)
                    .and_then(|list| list.iter().find(|&&(_, p_idx)| p_idx >= idx))
                    .map(|&(producer_id, _)| producer_id.to_string());
                issues.push(ContractValidationIssue::MissingRequiredInput {
                    step_id: step_id.to_string(),
                    field: field.to_string(),
                    produced_later_by,
                });
            }
            if let Some(producers) = field_producers.get(field) {
                for &(producer_id, _) in producers {
                    adjacency.entry(step_id).or_default().insert(producer_id);
                }
            }
        }

        for out in &contract.outputs {
            let trimmed = out.trim();
            if !trimmed.is_empty() {
                available_fields.insert(trimmed);
            }
        }

        // Versão e digest da skill vinculada, se houver catálogo fornecido.
        if let (Some(binding), Some(catalog)) = (&contract.skill_binding, &opts.catalog) {
            let skill_id = binding.skill.id.trim();
            if !skill_id.is_empty() {
                match catalog.iter().find(|entry| entry.id == skill_id) {
                    None => issues.push(ContractValidationIssue::SkillNotFoundInCatalog {
                        step_id: step_id.to_string(),
                        skill_id: skill_id.to_string(),
                    }),
                    Some(entry) => {
                        if entry.version != binding.skill.version {
                            issues.push(ContractValidationIssue::SkillVersionMismatch {
                                step_id: step_id.to_string(),
                                skill_id: skill_id.to_string(),
                                expected_version: binding.skill.version,
                                catalog_version: entry.version,
                            });
                        }
                        if let Some(expected_digest) = binding.skill.digest.as_deref()
                            && entry.digest.as_deref() != Some(expected_digest)
                        {
                            issues.push(ContractValidationIssue::SkillDigestMismatch {
                                step_id: step_id.to_string(),
                                skill_id: skill_id.to_string(),
                                expected_digest: expected_digest.to_string(),
                                catalog_digest: entry.digest.clone(),
                            });
                        }
                    }
                }
            }
        }

        // Status de invocação confirmada exige evidência do destino.
        if let Some(status) = opts.invocation_statuses.get(step_id)
            && !status.is_valid()
        {
            issues.push(ContractValidationIssue::InvocationMissingEvidence {
                step_id: step_id.to_string(),
            });
        }
    }

    // Ciclos no grafo de dependências.
    if let Some(cycle) = find_cycle(&adjacency) {
        issues.push(ContractValidationIssue::DependencyCycle { cycle });
    }

    // Conflito de escrita entre etapas potencialmente paralelas (sem caminho de dependência).
    for i in 0..contracts.len() {
        for j in (i + 1)..contracts.len() {
            let a = &contracts[i];
            let b = &contracts[j];
            let a_id = a.step_id.trim();
            let b_id = b.step_id.trim();
            if a_id.is_empty() || b_id.is_empty() {
                continue;
            }
            if is_reachable(a_id, b_id, &adjacency) || is_reachable(b_id, a_id, &adjacency) {
                continue;
            }
            for path_a in &a.write_paths {
                for path_b in &b.write_paths {
                    if write_paths_overlap(path_a, path_b) {
                        issues.push(ContractValidationIssue::ParallelWriteConflict {
                            step_a: a_id.to_string(),
                            step_b: b_id.to_string(),
                            path: path_a.trim().to_string(),
                        });
                    }
                }
            }
        }
    }

    let mut single_agent_fallback_offered = false;
    if let TargetDelegationSupport::Unavailable { reason } = &opts.delegation_support {
        single_agent_fallback_offered = opts.allow_single_agent_fallback;
        issues.push(ContractValidationIssue::DelegationUnavailable {
            target: opts.target,
            reason: reason.clone(),
            single_agent_fallback_allowed: opts.allow_single_agent_fallback,
        });
    }

    ContractValidationReport {
        valid: issues.is_empty(),
        issues,
        single_agent_fallback_offered,
        local_preview_only: true,
        agents_dispatched: 0,
    }
}

/// Normaliza um caminho de escrita para comparação de sobreposição.
fn normalize_write_path(raw: &str) -> String {
    let mut path = raw.trim().replace('\\', "/");
    while path.starts_with("./") {
        path = path[2..].to_string();
    }
    while let Some(stripped) = path.strip_suffix("/**") {
        path = stripped.to_string();
    }
    while let Some(stripped) = path.strip_suffix("/*") {
        path = stripped.to_string();
    }
    path.trim_end_matches('/').to_lowercase()
}

fn write_paths_overlap(a: &str, b: &str) -> bool {
    let na = normalize_write_path(a);
    let nb = normalize_write_path(b);
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    na.starts_with(&format!("{nb}/")) || nb.starts_with(&format!("{na}/"))
}

fn is_reachable<'a>(
    start: &'a str,
    target: &str,
    adjacency: &BTreeMap<&'a str, BTreeSet<&'a str>>,
) -> bool {
    let mut visited = HashSet::new();
    let mut stack = vec![start];
    while let Some(node) = stack.pop() {
        if node == target {
            return true;
        }
        if !visited.insert(node) {
            continue;
        }
        if let Some(deps) = adjacency.get(node) {
            for &next in deps {
                stack.push(next);
            }
        }
    }
    false
}

fn find_cycle(adjacency: &BTreeMap<&str, BTreeSet<&str>>) -> Option<Vec<String>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Color {
        White,
        Gray,
        Black,
    }

    fn dfs<'a>(
        node: &'a str,
        adjacency: &BTreeMap<&'a str, BTreeSet<&'a str>>,
        colors: &mut HashMap<&'a str, Color>,
        stack: &mut Vec<&'a str>,
    ) -> Option<Vec<String>> {
        colors.insert(node, Color::Gray);
        stack.push(node);
        if let Some(neighbors) = adjacency.get(node) {
            for &next in neighbors {
                match colors.get(next).copied().unwrap_or(Color::White) {
                    Color::Gray => {
                        let start = stack.iter().position(|&n| n == next).unwrap_or(0);
                        let mut cycle: Vec<String> =
                            stack[start..].iter().map(|s| (*s).to_string()).collect();
                        cycle.push(next.to_string());
                        return Some(cycle);
                    }
                    Color::White => {
                        if let Some(cycle) = dfs(next, adjacency, colors, stack) {
                            return Some(cycle);
                        }
                    }
                    Color::Black => {}
                }
            }
        }
        stack.pop();
        colors.insert(node, Color::Black);
        None
    }

    let mut colors = HashMap::new();
    let mut stack = Vec::new();
    for &node in adjacency.keys() {
        if colors.get(node).copied().unwrap_or(Color::White) == Color::White
            && let Some(cycle) = dfs(node, adjacency, &mut colors, &mut stack)
        {
            return Some(cycle);
        }
    }
    None
}

/// Metadados de renderização por destino (C4.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetRenderInfo {
    pub target: SwarmTarget,
    pub label: String,
    pub rendering_mode: String,
    pub estimated_cost_note: String,
    pub support_note: String,
    pub unavailability_text: Option<String>,
    pub single_agent_fallback_offered: bool,
    pub enforces_external_target: bool,
}

/// Descreve como a renderização local se comporta para cada destino oficial (C4.5).
#[must_use]
pub fn describe_target_rendering(
    target: SwarmTarget,
    delegation: &TargetDelegationSupport,
    allow_single_agent_fallback: bool,
    lang: &str,
) -> TargetRenderInfo {
    let pt = is_pt(lang);
    let label = match target {
        SwarmTarget::Antigravity => "Antigravity".to_string(),
        SwarmTarget::CodexSubagents => "Codex Subagents".to_string(),
        SwarmTarget::ClaudeSubagents => "Claude Subagents".to_string(),
        SwarmTarget::ClaudeAgentTeams => "Claude Agent Teams".to_string(),
    };
    let rendering_mode = if pt {
        "renderização local (estática; diferente da geração dinâmica por IA)".to_string()
    } else {
        "local rendering (static; distinct from dynamic AI generation)".to_string()
    };
    let estimated_cost_note = match (target, pt) {
        (SwarmTarget::Antigravity, true) => {
            "Custo estimado: proporcional ao número de workers e rodadas de verificação."
        }
        (SwarmTarget::Antigravity, false) => {
            "Estimated cost: scales with worker count and verification rounds."
        }
        (SwarmTarget::CodexSubagents, true) => {
            "Custo estimado: 1 chamada por subagente além do agente principal."
        }
        (SwarmTarget::CodexSubagents, false) => {
            "Estimated cost: 1 session per subagent plus the main agent."
        }
        (SwarmTarget::ClaudeSubagents, true) => {
            "Custo estimado: contexto isolado por subagente além da sessão principal."
        }
        (SwarmTarget::ClaudeSubagents, false) => {
            "Estimated cost: isolated context per subagent plus the main session."
        }
        (SwarmTarget::ClaudeAgentTeams, true) => {
            "Custo estimado: alto em times experimentais com coordenação contínua."
        }
        (SwarmTarget::ClaudeAgentTeams, false) => {
            "Estimated cost: higher for experimental teams with ongoing coordination."
        }
    }
    .to_string();

    let (support_note, unavailability_text, single_agent_fallback_offered) = match (delegation, pt)
    {
        (TargetDelegationSupport::Supported, true) => (
            format!("Suporte declarado para {label} (não fiscalizado pela prévia local)."),
            None,
            false,
        ),
        (TargetDelegationSupport::Supported, false) => (
            format!("Declared support for {label} (not enforced by local preview)."),
            None,
            false,
        ),
        (TargetDelegationSupport::Unknown { reason }, true) => (
            format!("Suporte desconhecido para {label}: {reason}"),
            None,
            false,
        ),
        (TargetDelegationSupport::Unknown { reason }, false) => (
            format!("Unknown support for {label}: {reason}"),
            None,
            false,
        ),
        (TargetDelegationSupport::Unavailable { reason }, true) => {
            let fallback = if allow_single_agent_fallback {
                " Fluxo individual permitido como alternativa."
            } else {
                " Fluxo individual não autorizado para este contrato."
            };
            (
                format!("Delegação indisponível em {label}: {reason}"),
                Some(format!(
                    "Impedimento: {label} está sem delegação ({reason}).{fallback}"
                )),
                allow_single_agent_fallback,
            )
        }
        (TargetDelegationSupport::Unavailable { reason }, false) => {
            let fallback = if allow_single_agent_fallback {
                " Single-agent flow is allowed as a fallback."
            } else {
                " Single-agent fallback is not allowed for this contract."
            };
            (
                format!("Delegation unavailable in {label}: {reason}"),
                Some(format!(
                    "Blocked: {label} lacks delegation ({reason}).{fallback}"
                )),
                allow_single_agent_fallback,
            )
        }
    };

    TargetRenderInfo {
        target,
        label,
        rendering_mode,
        estimated_cost_note,
        support_note,
        unavailability_text,
        single_agent_fallback_offered,
        enforces_external_target: false,
    }
}

/// Renderiza os contratos de papel/handoff em Markdown com regras explícitas de não-suposição,
/// proveniência opcional de `SkillRef`, aviso de prévia local e informações do destino (C4.2–C4.5).
#[must_use]
pub fn render_role_contracts_markdown(
    contracts: &[RoleStepContract],
    opts: &ContractValidationOptions,
    lang: &str,
) -> String {
    if contracts.is_empty() {
        return String::new();
    }
    let pt = is_pt(lang);
    let info = describe_target_rendering(
        opts.target,
        &opts.delegation_support,
        opts.allow_single_agent_fallback,
        lang,
    );

    let mut lines = Vec::new();
    if pt {
        lines.push(format!(
            "### Destino: {} ({})",
            info.label, info.rendering_mode
        ));
        lines.push(format!("- {}", info.support_note));
        lines.push(format!("- {}", info.estimated_cost_note));
        lines.push(format!("- {PREVIEW_NO_ENFORCEMENT_PT}"));
        lines.push(format!("- {INTERNAL_STEP_NAMES_DISCLAIMER_PT}"));
    } else {
        lines.push(format!(
            "### Target: {} ({})",
            info.label, info.rendering_mode
        ));
        lines.push(format!("- {}", info.support_note));
        lines.push(format!("- {}", info.estimated_cost_note));
        lines.push(format!("- {PREVIEW_NO_ENFORCEMENT_EN}"));
        lines.push(format!("- {INTERNAL_STEP_NAMES_DISCLAIMER_EN}"));
    }

    if let Some(unavail) = &info.unavailability_text {
        lines.push(format!("- {unavail}"));
    }

    lines.push(String::new());
    for contract in contracts {
        let role = if contract.role.trim().is_empty() {
            contract.step_id.trim()
        } else {
            contract.role.trim()
        };
        let mut entry = if pt {
            format!(
                "- **{}** (responsável: `{}`)",
                contract.step_id.trim(),
                role
            )
        } else {
            format!("- **{}** (owner: `{}`)", contract.step_id.trim(), role)
        };
        if !contract.method.trim().is_empty() {
            entry.push_str(&format!(
                "\n  - {}: {}",
                if pt { "Método" } else { "Method" },
                contract.method.trim()
            ));
        }
        if let Some(binding) = &contract.skill_binding {
            let digest = binding
                .skill
                .digest
                .as_deref()
                .map(|d| format!(" digest={d}"))
                .unwrap_or_default();
            let prov = if binding.provenance.trim().is_empty() {
                String::new()
            } else {
                format!(" ({})", binding.provenance.trim())
            };
            entry.push_str(&format!(
                "\n  - SkillRef: `{}@{}`{digest} [{}]{prov}",
                binding.skill.id.trim(),
                binding.skill.version,
                binding.mode.as_str()
            ));
        }
        if !contract.required_inputs.is_empty() {
            entry.push_str(&format!(
                "\n  - {}: {}",
                if pt {
                    "Entradas obrigatórias"
                } else {
                    "Required inputs"
                },
                contract.required_inputs.join(", ")
            ));
        }
        if !contract.outputs.is_empty() {
            entry.push_str(&format!(
                "\n  - {}: {}",
                if pt { "Saídas" } else { "Outputs" },
                contract.outputs.join(", ")
            ));
        }
        if !contract.depends_on.is_empty() {
            entry.push_str(&format!(
                "\n  - {}: {}",
                if pt { "Depende de" } else { "Depends on" },
                contract.depends_on.join(", ")
            ));
        }
        if !contract.acceptance_evidence.trim().is_empty() {
            entry.push_str(&format!(
                "\n  - {}: {}",
                if pt {
                    "Prova de aceite"
                } else {
                    "Acceptance evidence"
                },
                contract.acceptance_evidence.trim()
            ));
        }
        if !contract.stop_condition.trim().is_empty() {
            entry.push_str(&format!(
                "\n  - {}: {}",
                if pt {
                    "Condição de parada"
                } else {
                    "Stop condition"
                },
                contract.stop_condition.trim()
            ));
        }
        if !contract.write_paths.is_empty() {
            entry.push_str(&format!(
                "\n  - {}: {}",
                if pt {
                    "Escopo de escrita"
                } else {
                    "Write paths"
                },
                contract.write_paths.join(", ")
            ));
        }
        if !contract.depends_on.is_empty() || !contract.required_inputs.is_empty() {
            entry.push_str(&format!(
                "\n  - {}",
                if pt {
                    "Regra de handoff: não presuma sucesso da etapa anterior sem receber a saída e a prova de aceite."
                } else {
                    "Handoff rule: do not assume the upstream step succeeded without receiving its output and acceptance evidence."
                }
            ));
        }
        lines.push(entry);
    }

    lines.join("\n")
}

/// Bloco conciso de contratos para o prompt de sistema do **Melhorar** (C4.4).
/// Não impõe contratos longos para tarefas simples.
#[must_use]
pub fn format_contracts_for_enhance(contracts: &[RoleStepContract], pt: bool) -> String {
    if contracts.is_empty() {
        return String::new();
    }
    let mut lines = Vec::with_capacity(contracts.len() + 2);
    if pt {
        lines.push("Contratos de papel e entrega (use apenas se a tarefa exigir coordenação; não imponha contratos longos para tarefas simples):".to_string());
    } else {
        lines.push("Role and handoff contracts (apply only when the task warrants coordination; do not impose long contracts on simple tasks):".to_string());
    }
    for c in contracts {
        let skill_note = c
            .skill_binding
            .as_ref()
            .map(|b| format!(", skill={}@{}", b.skill.id.trim(), b.skill.version))
            .unwrap_or_default();
        let deps = if c.depends_on.is_empty() {
            String::new()
        } else {
            format!(", depends_on={}", c.depends_on.join("+"))
        };
        let evidence = if c.acceptance_evidence.trim().is_empty() {
            String::new()
        } else {
            format!(", evidence={}", c.acceptance_evidence.trim())
        };
        lines.push(format!(
            "- {} (role={}{skill_note}{deps}{evidence})",
            c.step_id.trim(),
            if c.role.trim().is_empty() {
                c.step_id.trim()
            } else {
                c.role.trim()
            }
        ));
    }
    if pt {
        lines.push("Preserve um comando inicial, um prompt final, no máximo uma seção de conflitos (só quando houver) e nenhuma verificação repetida. Não presuma sucesso de etapa dependente.".to_string());
    } else {
        lines.push("Keep one leading command, one final prompt, at most one conflicts section (only when needed), and no repeated verification. Do not assume upstream step success.".to_string());
    }
    lines.join("\n")
}

/// Fluxo piloto `esclarecer → planejar → revisar` (C4.3).
/// Note que `skill_binding` inicia como `None`: nomes internos não são IDs de catálogo.
#[must_use]
pub fn pilot_esclarecer_planejar_revisar_contracts() -> Vec<RoleStepContract> {
    vec![
        RoleStepContract {
            step_id: "esclarecer".into(),
            role: "analista".into(),
            method: "levantar requisitos, dúvidas bloqueantes e critérios".into(),
            skill_binding: None,
            producer: None,
            consumers: vec!["planejar".into(), "revisar".into()],
            required_inputs: vec!["pedido".into()],
            outputs: vec!["escopo".into(), "criterios".into()],
            acceptance_evidence: "escopo delimitado sem decisões bloqueantes em aberto".into(),
            stop_condition: "parar e perguntar se o objetivo tiver ambiguidade bloqueante".into(),
            write_paths: Vec::new(),
            depends_on: Vec::new(),
        },
        RoleStepContract {
            step_id: "planejar".into(),
            role: "arquiteto".into(),
            method: "decompor entregas com donos e ordem".into(),
            skill_binding: None,
            producer: Some("esclarecer".into()),
            consumers: vec!["revisar".into()],
            required_inputs: vec!["escopo".into(), "criterios".into()],
            outputs: vec!["plano".into()],
            acceptance_evidence: "plano cobre critérios e não tem conflito de escrita".into(),
            stop_condition: "parar se faltar escopo aprovado".into(),
            write_paths: vec!["docs/plan.md".into()],
            depends_on: vec!["esclarecer".into()],
        },
        RoleStepContract {
            step_id: "revisar".into(),
            role: "revisor".into(),
            method: "auditoria somente leitura contra escopo e critérios".into(),
            skill_binding: None,
            producer: Some("planejar".into()),
            consumers: Vec::new(),
            required_inputs: vec!["escopo".into(), "plano".into()],
            outputs: vec!["parecer".into()],
            acceptance_evidence: "parecer com riscos e provas sem editar arquivos".into(),
            stop_condition: "parar se faltar plano ou escopo".into(),
            write_paths: Vec::new(),
            depends_on: vec!["planejar".into()],
        },
    ]
}

fn is_pt(lang: &str) -> bool {
    let lower = lang.trim().to_ascii_lowercase();
    lower.is_empty() || lower.starts_with("pt")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pilot_with_skill_bindings() -> Vec<RoleStepContract> {
        let mut steps = pilot_esclarecer_planejar_revisar_contracts();
        steps[1].skill_binding = Some(StepSkillBinding {
            skill: SkillRef {
                id: "skill-planejamento".into(),
                version: 2,
                digest: Some("abcd1234abcd1234".into()),
            },
            mode: SkillUseMode::ExplicitReference,
            provenance: "catalogo-local".into(),
        });
        steps
    }

    fn base_opts() -> ContractValidationOptions {
        ContractValidationOptions {
            initial_inputs: vec!["pedido".into()],
            catalog: Some(vec![CatalogSkillSnapshot {
                id: "skill-planejamento".into(),
                version: 2,
                digest: Some("abcd1234abcd1234".into()),
            }]),
            target: SwarmTarget::Antigravity,
            delegation_support: TargetDelegationSupport::Supported,
            allow_single_agent_fallback: false,
            invocation_statuses: BTreeMap::new(),
        }
    }

    #[test]
    fn c4_1_internal_names_do_not_auto_bind_to_skill_catalog() {
        let steps = pilot_esclarecer_planejar_revisar_contracts();
        for step in &steps {
            assert!(
                step.skill_binding.is_none(),
                "step {} must not auto-bind to a catalog SkillRef",
                step.step_id
            );
        }
        let slice = WorkerSlice {
            name: "esclarecer".into(),
            owns: "docs/escopo.md".into(),
            avoid: "src/".into(),
            depends_on: String::new(),
            done_when: "escopo aprovado".into(),
            returns: "escopo".into(),
        };
        let contract = RoleStepContract::from_worker_slice(&slice, 0);
        assert_eq!(contract.step_id, "esclarecer");
        assert!(contract.skill_binding.is_none());
        assert_eq!(contract.acceptance_evidence, "escopo aprovado");
    }

    #[test]
    fn c4_3_valid_flow_preserves_fields_method_owner_and_no_assumption_rule() {
        let steps = pilot_with_skill_bindings();
        let opts = base_opts();
        let report = validate_role_contracts(&steps, &opts);
        assert!(report.is_valid(), "expected valid report: {report:?}");
        assert!(report.local_preview_only);
        assert_eq!(report.agents_dispatched, 0);

        let md = render_role_contracts_markdown(&steps, &opts, "pt-BR");
        assert!(md.contains("analista"));
        assert!(md.contains("arquiteto"));
        assert!(md.contains("revisor"));
        assert!(md.contains("levantar requisitos, dúvidas bloqueantes e critérios"));
        assert!(md.contains("skill-planejamento@2"));
        assert!(md.contains("digest=abcd1234abcd1234"));
        assert!(md.contains("não presuma sucesso da etapa anterior"));
        assert!(md.contains("não fiscaliza a execução no destino externo"));
        assert!(md.contains("não equivalem automaticamente a IDs do catálogo"));
    }

    #[test]
    fn c4_3_mutation_missing_scope_input_is_blocked() {
        let mut steps = pilot_with_skill_bindings();
        // Remove a produção de `escopo` na etapa `esclarecer`.
        steps[0].outputs.retain(|f| f != "escopo");
        let report = validate_role_contracts(&steps, &base_opts());
        assert!(!report.is_valid());
        assert!(report.issues.iter().any(|i| matches!(
            i,
            ContractValidationIssue::MissingRequiredInput { step_id, field, .. }
                if step_id == "planejar" && field == "escopo"
        )));
    }

    #[test]
    fn c4_3_mutation_invert_review_and_plan_detects_order_inversion_and_missing_input() {
        let mut steps = pilot_with_skill_bindings();
        steps.swap(1, 2); // esclarecer -> revisar -> planejar
        let report = validate_role_contracts(&steps, &base_opts());
        assert!(!report.is_valid());
        assert!(report.issues.iter().any(|i| matches!(
            i,
            ContractValidationIssue::OrderInversion { step_id, depends_on }
                if step_id == "revisar" && depends_on == "planejar"
        )));
        assert!(report.issues.iter().any(|i| matches!(
            i,
            ContractValidationIssue::MissingRequiredInput {
                step_id,
                field,
                produced_later_by: Some(prod),
            } if step_id == "revisar" && field == "plano" && prod == "planejar"
        )));
    }

    #[test]
    fn c4_3_mutation_skill_version_and_digest_mismatch_are_detected() {
        let steps = pilot_with_skill_bindings();
        let mut opts = base_opts();
        opts.catalog = Some(vec![CatalogSkillSnapshot {
            id: "skill-planejamento".into(),
            version: 3,
            digest: Some("9999888877776666".into()),
        }]);
        let report = validate_role_contracts(&steps, &opts);
        assert!(!report.is_valid());
        assert!(report.issues.iter().any(|i| matches!(
            i,
            ContractValidationIssue::SkillVersionMismatch {
                step_id,
                skill_id,
                expected_version: 2,
                catalog_version: 3,
            } if step_id == "planejar" && skill_id == "skill-planejamento"
        )));
        assert!(report.issues.iter().any(|i| matches!(
            i,
            ContractValidationIssue::SkillDigestMismatch {
                step_id,
                skill_id,
                expected_digest,
                catalog_digest: Some(cat),
            } if step_id == "planejar"
                && skill_id == "skill-planejamento"
                && expected_digest == "abcd1234abcd1234"
                && cat == "9999888877776666"
        )));
    }

    #[test]
    fn c4_3_mutation_parallel_write_conflict_is_detected() {
        let steps = vec![
            RoleStepContract {
                step_id: "worker-a".into(),
                role: "autor-a".into(),
                write_paths: vec!["crates/core/src/swarm/**".into()],
                ..Default::default()
            },
            RoleStepContract {
                step_id: "worker-b".into(),
                role: "autor-b".into(),
                write_paths: vec!["crates/core/src/swarm/templates.rs".into()],
                ..Default::default()
            },
        ];
        let report = validate_role_contracts(&steps, &base_opts());
        assert!(!report.is_valid());
        assert!(report.issues.iter().any(|i| matches!(
            i,
            ContractValidationIssue::ParallelWriteConflict { step_a, step_b, .. }
                if step_a == "worker-a" && step_b == "worker-b"
        )));
    }

    #[test]
    fn c4_3_mutation_unavailable_delegation_respects_single_agent_fallback_flag() {
        let steps = pilot_with_skill_bindings();
        let mut blocked = base_opts();
        blocked.target = SwarmTarget::CodexSubagents;
        blocked.delegation_support = TargetDelegationSupport::Unavailable {
            reason: "subagentes desabilitados".into(),
        };
        blocked.allow_single_agent_fallback = false;
        let report_no_fallback = validate_role_contracts(&steps, &blocked);
        assert!(!report_no_fallback.is_valid());
        assert!(!report_no_fallback.single_agent_fallback_offered);
        let md_no_fallback = render_role_contracts_markdown(&steps, &blocked, "pt-BR");
        assert!(md_no_fallback.contains("Impedimento"));
        assert!(md_no_fallback.contains("não autorizado"));

        blocked.allow_single_agent_fallback = true;
        let report_fallback = validate_role_contracts(&steps, &blocked);
        assert!(!report_fallback.is_valid());
        assert!(report_fallback.single_agent_fallback_offered);
        let md_fallback = render_role_contracts_markdown(&steps, &blocked, "pt-BR");
        assert!(md_fallback.contains("Fluxo individual permitido"));
    }

    #[test]
    fn c4_2_confirmed_invocation_requires_target_evidence() {
        let steps = pilot_with_skill_bindings();
        let mut opts = base_opts();
        opts.invocation_statuses.insert(
            "planejar".into(),
            InvocationStatus::Confirmed {
                target: "claude_subagents".into(),
                evidence_ref: "  ".into(),
            },
        );
        let report = validate_role_contracts(&steps, &opts);
        assert!(!report.is_valid());
        assert!(report.issues.iter().any(|i| matches!(
            i,
            ContractValidationIssue::InvocationMissingEvidence { step_id } if step_id == "planejar"
        )));

        opts.invocation_statuses.insert(
            "planejar".into(),
            InvocationStatus::Confirmed {
                target: "claude_subagents".into(),
                evidence_ref: "log:run-42#line=18".into(),
            },
        );
        let valid_report = validate_role_contracts(&steps, &opts);
        assert!(valid_report.is_valid());
    }

    #[test]
    fn c4_2_detects_dependency_cycle() {
        let steps = vec![
            RoleStepContract {
                step_id: "a".into(),
                role: "role-a".into(),
                depends_on: vec!["b".into()],
                ..Default::default()
            },
            RoleStepContract {
                step_id: "b".into(),
                role: "role-b".into(),
                depends_on: vec!["a".into()],
                ..Default::default()
            },
        ];
        let report = validate_role_contracts(&steps, &base_opts());
        assert!(!report.is_valid());
        assert!(
            report
                .issues
                .iter()
                .any(|i| matches!(i, ContractValidationIssue::DependencyCycle { .. }))
        );
    }

    #[test]
    fn c4_5_target_rendering_covers_all_targets_and_unknown_support() {
        for target in SwarmTarget::ALL {
            let info = describe_target_rendering(
                target,
                &TargetDelegationSupport::Supported,
                false,
                "pt-BR",
            );
            assert!(!info.enforces_external_target);
            assert!(info.rendering_mode.contains("renderização local"));
            assert!(info.estimated_cost_note.contains("Custo estimado"));
            assert!(info.unavailability_text.is_none());
        }
        let unknown = describe_target_rendering(
            SwarmTarget::ClaudeAgentTeams,
            &TargetDelegationSupport::Unknown {
                reason: "recurso experimental sem telemetria".into(),
            },
            false,
            "pt-BR",
        );
        assert!(unknown.support_note.contains("Suporte desconhecido"));
        assert!(!unknown.enforces_external_target);
    }
}
