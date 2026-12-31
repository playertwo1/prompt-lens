//! S23 — Processo em rotina editável.
//!
//! Converte um processo descrito em linguagem natural ou estruturada numa prévia de rotina
//! editável (etapas, responsáveis, campos de entrada, saídas, verificações, regras fixas e
//! parâmetros por execução). Permite reordenar e revisar dependências antes de salvar, detectando
//! ciclos e campos sem produtor (entrada ausente). Gera instruções individuais ou para enxame
//! apenas como texto, sem disparar agentes (`agents_dispatched = 0`) e sem salvar ao cancelar.
//! Preserva o contrato de S17 e a condição de S18 para variantes por projeto.

use crate::swarm::contracts::{RoleStepContract, StepSkillBinding};
use crate::swarm::routine::{RoutineBudget, RoutineSpec, RoutineStep, RoutineValueType};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Destino das instruções geradas a partir da prévia de rotina (S23.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstructionTarget {
    Individual,
    Swarm,
}

/// Parâmetro que varia a cada execução da rotina (separado de regras fixas).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineParameter {
    pub name: String,
    pub description: String,
    pub value_type: RoutineValueType,
    #[serde(default = "default_true")]
    pub required: bool,
}

fn default_true() -> bool {
    true
}

/// Campo de entrada exigido por uma etapa da rotina.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepFieldRef {
    pub name: String,
    pub value_type: RoutineValueType,
}

/// Etapa editável na prévia da rotina (S23.1).
///
/// C4.1: nomes internos (`esclarecer`, `planejar`, `revisar`) não equivalem automaticamente
/// a IDs do catálogo de skills. O vínculo a `SkillRef` é sempre explícito e opcional em
/// `skill_binding`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EditableRoutineStep {
    pub id: String,
    pub title: String,
    pub owner: String,
    #[serde(default)]
    pub inputs: Vec<StepFieldRef>,
    #[serde(default)]
    pub outputs: Vec<StepFieldRef>,
    #[serde(default)]
    pub checks: Vec<String>,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_binding: Option<StepSkillBinding>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub acceptance_evidence: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stop_condition: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub write_paths: Vec<String>,
}

/// Prévia editável de uma rotina antes de salvar (S23.1 / S23.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutinePreview {
    pub id: String,
    pub title: String,
    pub version: i32,
    #[serde(default)]
    pub fixed_rules: Vec<String>,
    #[serde(default)]
    pub run_parameters: Vec<RoutineParameter>,
    pub steps: Vec<EditableRoutineStep>,
    /// Condição de S18: variante exclusiva por projeto bloqueada até piloto comprovado.
    #[serde(default)]
    pub project_variant_allowed: bool,
}

/// Entrada estruturada para montar uma prévia de rotina diretamente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineDraftInput {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub fixed_rules: Vec<String>,
    #[serde(default)]
    pub run_parameters: Vec<RoutineParameter>,
    pub steps: Vec<EditableRoutineStep>,
}

/// Problema detectado ao validar ordem e dependências da prévia (S23.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DependencyIssue {
    EmptySteps,
    EmptyStepId {
        index: usize,
    },
    DuplicateStepId {
        step_id: String,
    },
    UnknownDependency {
        step_id: String,
        missing_step_id: String,
    },
    /// Campo exigido por uma etapa não está disponível antes dela (ou nunca é produzido).
    MissingInput {
        step_id: String,
        field: String,
        /// Produtor encontrado mais adiante na ordem atual, quando houver.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        produced_later_by: Option<String>,
    },
    /// Dependência explícita aparece depois da etapa consumidora na ordem atual.
    DependencyOutOfOrder {
        step_id: String,
        depends_on: String,
    },
    /// Ciclo detectado no grafo de dependências entre etapas.
    Cycle {
        steps: Vec<String>,
    },
}

/// Relatório de validação da prévia antes de salvar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineDependencyReport {
    pub valid: bool,
    pub issues: Vec<DependencyIssue>,
}

impl RoutineDependencyReport {
    pub fn is_valid(&self) -> bool {
        self.valid && self.issues.is_empty()
    }
}

/// Instrução textual gerada para uma etapa ou para o fluxo consolidado (S23.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedInstruction {
    pub step_id: String,
    pub owner: String,
    pub body: String,
}

/// Pacote de instruções gerado sem disparar agentes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineInstructionBundle {
    pub routine_id: String,
    pub target: InstructionTarget,
    pub instructions: Vec<GeneratedInstruction>,
    pub text_only: bool,
    pub agents_dispatched: usize,
}

/// Rotina validada e pronta para serialização/reabertura.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedRoutine {
    pub id: String,
    pub title: String,
    pub version: i32,
    pub fixed_rules: Vec<String>,
    pub run_parameters: Vec<RoutineParameter>,
    pub steps: Vec<EditableRoutineStep>,
    pub project_variant_allowed: bool,
}

/// Ação explícita da pessoa ao concluir a revisão da prévia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoutineSaveAction {
    Save,
    Cancel,
}

/// Resultado de salvar ou cancelar uma prévia de rotina.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum RoutineSaveOutcome {
    Saved {
        routine: SavedRoutine,
        serialized_json: String,
        saved: bool,
        agents_dispatched: usize,
    },
    Cancelled {
        saved: bool,
        agents_dispatched: usize,
    },
    Rejected {
        issues: Vec<DependencyIssue>,
        saved: bool,
        agents_dispatched: usize,
    },
}

/// Cria uma prévia editável a partir de uma definição estruturada.
#[must_use]
pub fn preview_from_structured(input: RoutineDraftInput) -> RoutinePreview {
    RoutinePreview {
        id: slugify(&input.id),
        title: input.title.trim().to_string(),
        version: 1,
        fixed_rules: input
            .fixed_rules
            .into_iter()
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
            .collect(),
        run_parameters: input.run_parameters,
        steps: input.steps,
        project_variant_allowed: false,
    }
}

/// Converte um processo descrito em linguagem natural (ex.: `"pesquisar -> planejar -> revisar"`
/// ou linhas com `regra fixa:`, `parâmetro:`, `etapa:`) numa prévia editável.
///
/// Regras de extração determinística:
/// - Linhas iniciadas por `regra:` / `regra fixa:` / `rule:` vão para `fixed_rules`.
/// - Linhas iniciadas por `parametro:` / `parâmetro:` / `param:` vão para `run_parameters`.
/// - Sequências separadas por `->` ou `→` criam etapas encadeadas, onde cada etapa consome a
///   saída da etapa anterior e a primeira etapa consome o parâmetro inicial `objetivo`.
#[must_use]
pub fn preview_from_process_text(id: &str, title: &str, process_text: &str) -> RoutinePreview {
    let mut fixed_rules = Vec::new();
    let mut run_parameters = Vec::new();
    let mut raw_step_names: Vec<String> = Vec::new();

    for line in process_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if let Some(rest) = strip_any_prefix(trimmed, &lower, &["regra fixa:", "regra:", "rule:"]) {
            if !rest.is_empty() {
                fixed_rules.push(rest.to_string());
            }
            continue;
        }
        if let Some(rest) = strip_any_prefix(
            trimmed,
            &lower,
            &["parâmetro:", "parametro:", "param:", "parameter:"],
        ) {
            let param_name = slugify(rest);
            if !param_name.is_empty() {
                run_parameters.push(RoutineParameter {
                    name: param_name,
                    description: rest.to_string(),
                    value_type: RoutineValueType::Texto,
                    required: true,
                });
            }
            continue;
        }

        if trimmed.contains("->") || trimmed.contains('→') {
            for part in trimmed.replace('→', "->").split("->") {
                let name = part.trim().trim_matches(|c| matches!(c, '-' | '*' | '.'));
                if !name.is_empty() {
                    raw_step_names.push(name.to_string());
                }
            }
        } else {
            let cleaned = trimmed
                .trim_start_matches(|c: char| {
                    c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*')
                })
                .trim();
            if !cleaned.is_empty() {
                raw_step_names.push(cleaned.to_string());
            }
        }
    }

    if run_parameters.is_empty() {
        run_parameters.push(RoutineParameter {
            name: "objetivo".into(),
            description: "Objetivo específico desta execução".into(),
            value_type: RoutineValueType::Texto,
            required: true,
        });
    }

    let first_param = run_parameters[0].name.clone();
    let mut steps = Vec::with_capacity(raw_step_names.len());
    let mut prev_output_field: Option<String> = None;
    let mut prev_step_id: Option<String> = None;

    for (idx, raw_name) in raw_step_names.into_iter().enumerate() {
        let step_id = slugify(&raw_name);
        let output_field = default_output_field(&step_id);
        let owner = default_owner_for_step(&step_id, idx);
        let check = default_check_for_step(&step_id);

        let inputs = match &prev_output_field {
            Some(prev_field) => vec![StepFieldRef {
                name: prev_field.clone(),
                value_type: RoutineValueType::Texto,
            }],
            None => vec![StepFieldRef {
                name: first_param.clone(),
                value_type: RoutineValueType::Texto,
            }],
        };

        let depends_on = prev_step_id.iter().cloned().collect();

        steps.push(EditableRoutineStep {
            id: step_id.clone(),
            title: raw_name,
            owner,
            inputs,
            outputs: vec![StepFieldRef {
                name: output_field.clone(),
                value_type: if step_id.contains("revis") {
                    RoutineValueType::Veredito
                } else {
                    RoutineValueType::Texto
                },
            }],
            checks: vec![check],
            depends_on,
            ..Default::default()
        });

        prev_output_field = Some(output_field);
        prev_step_id = Some(step_id);
    }

    RoutinePreview {
        id: slugify(id),
        title: title.trim().to_string(),
        version: 1,
        fixed_rules,
        run_parameters,
        steps,
        project_variant_allowed: false,
    }
}

/// Move a etapa `step_id` para a posição `new_index` na prévia, retornando `true` se moveu.
pub fn reorder_step(preview: &mut RoutinePreview, step_id: &str, new_index: usize) -> bool {
    let Some(current_idx) = preview.steps.iter().position(|s| s.id == step_id) else {
        return false;
    };
    if new_index >= preview.steps.len() {
        return false;
    }
    let step = preview.steps.remove(current_idx);
    preview.steps.insert(new_index, step);
    true
}

/// Valida ordem, entradas sem produtor, dependências fora de ordem e ciclos na prévia (S23.2).
#[must_use]
pub fn validate_routine_preview(preview: &RoutinePreview) -> RoutineDependencyReport {
    let mut issues = Vec::new();

    if preview.steps.is_empty() {
        issues.push(DependencyIssue::EmptySteps);
        return RoutineDependencyReport {
            valid: false,
            issues,
        };
    }

    let mut seen_ids = HashSet::new();
    let mut step_positions: HashMap<&str, usize> = HashMap::new();
    let mut field_producers: HashMap<&str, Vec<(&str, usize)>> = HashMap::new();

    for (idx, step) in preview.steps.iter().enumerate() {
        if step.id.trim().is_empty() {
            issues.push(DependencyIssue::EmptyStepId { index: idx });
            continue;
        }
        if !seen_ids.insert(step.id.as_str()) {
            issues.push(DependencyIssue::DuplicateStepId {
                step_id: step.id.clone(),
            });
        } else {
            step_positions.insert(step.id.as_str(), idx);
        }
        for out in &step.outputs {
            field_producers
                .entry(out.name.as_str())
                .or_default()
                .push((step.id.as_str(), idx));
        }
    }

    let root_params: HashSet<&str> = preview
        .run_parameters
        .iter()
        .map(|p| p.name.as_str())
        .collect();

    // 1. Verificar campos de entrada sem produtor anterior (ou ausentes) e dependências explícitas.
    let mut available_fields: HashSet<&str> = root_params.clone();
    let mut adjacency: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();

    for (idx, step) in preview.steps.iter().enumerate() {
        adjacency.entry(step.id.as_str()).or_default();

        for dep in &step.depends_on {
            match step_positions.get(dep.as_str()) {
                None => {
                    issues.push(DependencyIssue::UnknownDependency {
                        step_id: step.id.clone(),
                        missing_step_id: dep.clone(),
                    });
                }
                Some(&dep_idx) => {
                    adjacency
                        .entry(step.id.as_str())
                        .or_default()
                        .insert(dep.as_str());
                    if dep_idx >= idx && dep != &step.id {
                        issues.push(DependencyIssue::DependencyOutOfOrder {
                            step_id: step.id.clone(),
                            depends_on: dep.clone(),
                        });
                    }
                }
            }
        }

        for input in &step.inputs {
            if !available_fields.contains(input.name.as_str()) {
                let produced_later_by = field_producers
                    .get(input.name.as_str())
                    .and_then(|list| list.iter().find(|&&(_, p_idx)| p_idx >= idx))
                    .map(|&(producer_id, _)| producer_id.to_string());
                issues.push(DependencyIssue::MissingInput {
                    step_id: step.id.clone(),
                    field: input.name.clone(),
                    produced_later_by,
                });
            }
            if let Some(producers) = field_producers.get(input.name.as_str()) {
                for &(producer_id, _) in producers {
                    adjacency
                        .entry(step.id.as_str())
                        .or_default()
                        .insert(producer_id);
                }
            }
        }

        for out in &step.outputs {
            available_fields.insert(out.name.as_str());
        }
    }

    // 2. Detectar ciclos no grafo de dependências (explícitas + inferidas por campo).
    if let Some(cycle) = find_cycle(&adjacency) {
        issues.push(DependencyIssue::Cycle { steps: cycle });
    }

    RoutineDependencyReport {
        valid: issues.is_empty(),
        issues,
    }
}

/// Gera instruções individuais ou para enxame apenas em texto, sem disparar agentes (S23.3).
#[must_use]
pub fn generate_instructions(
    preview: &RoutinePreview,
    target: InstructionTarget,
) -> RoutineInstructionBundle {
    let rules_block = if preview.fixed_rules.is_empty() {
        String::new()
    } else {
        format!(
            "Regras fixas:\n{}\n\n",
            preview
                .fixed_rules
                .iter()
                .map(|r| format!("- {r}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    };

    let params_block = if preview.run_parameters.is_empty() {
        String::new()
    } else {
        format!(
            "Parâmetros por execução:\n{}\n\n",
            preview
                .run_parameters
                .iter()
                .map(|p| format!(
                    "- {} ({}): {}",
                    p.name,
                    p.value_type.as_str(),
                    p.description
                ))
                .collect::<Vec<_>>()
                .join("\n")
        )
    };

    let instructions = match target {
        InstructionTarget::Individual => {
            let steps_text = preview
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    format!(
                        "{}. [{}] {} (responsável: {}) | entradas: {} | saídas: {} | verificações: {}",
                        i + 1,
                        s.id,
                        s.title,
                        s.owner,
                        join_fields(&s.inputs),
                        join_fields(&s.outputs),
                        if s.checks.is_empty() {
                            "nenhuma".to_string()
                        } else {
                            s.checks.join("; ")
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            vec![GeneratedInstruction {
                step_id: preview.id.clone(),
                owner: "individual".into(),
                body: format!(
                    "Rotina individual: {}\n\n{}{}Etapas em ordem:\n{}\n\nNão executar automaticamente.",
                    preview.title, rules_block, params_block, steps_text
                ),
            }]
        }
        InstructionTarget::Swarm => preview
            .steps
            .iter()
            .map(|s| {
                let deps = if s.depends_on.is_empty() {
                    "nenhuma".to_string()
                } else {
                    s.depends_on.join(", ")
                };
                GeneratedInstruction {
                    step_id: s.id.clone(),
                    owner: s.owner.clone(),
                    body: format!(
                        "Fatia de enxame [{}] — {} (responsável: {})\n{}{}Dependências: {}\nEntradas: {}\nSaídas: {}\nVerificações: {}\n\nSomente instrução textual; não disparar agentes automaticamente.",
                        s.id,
                        s.title,
                        s.owner,
                        rules_block,
                        params_block,
                        deps,
                        join_fields(&s.inputs),
                        join_fields(&s.outputs),
                        if s.checks.is_empty() {
                            "nenhuma".to_string()
                        } else {
                            s.checks.join("; ")
                        }
                    ),
                }
            })
            .collect(),
    };

    RoutineInstructionBundle {
        routine_id: preview.id.clone(),
        target,
        instructions,
        text_only: true,
        agents_dispatched: 0,
    }
}

/// Salva ou cancela a prévia de rotina. Cancelar nunca grava e nunca dispara agentes (S23.3).
#[must_use]
pub fn commit_or_cancel(preview: &RoutinePreview, action: RoutineSaveAction) -> RoutineSaveOutcome {
    match action {
        RoutineSaveAction::Cancel => RoutineSaveOutcome::Cancelled {
            saved: false,
            agents_dispatched: 0,
        },
        RoutineSaveAction::Save => {
            let report = validate_routine_preview(preview);
            if !report.is_valid() {
                return RoutineSaveOutcome::Rejected {
                    issues: report.issues,
                    saved: false,
                    agents_dispatched: 0,
                };
            }
            let saved = SavedRoutine {
                id: preview.id.clone(),
                title: preview.title.clone(),
                version: preview.version,
                fixed_rules: preview.fixed_rules.clone(),
                run_parameters: preview.run_parameters.clone(),
                steps: preview.steps.clone(),
                project_variant_allowed: preview.project_variant_allowed,
            };
            let serialized_json =
                serialize_saved_routine(&saved).expect("SavedRoutine serialization is infallible");
            RoutineSaveOutcome::Saved {
                routine: saved,
                serialized_json,
                saved: true,
                agents_dispatched: 0,
            }
        }
    }
}

/// Serializa uma rotina salva em JSON preservando etapas, campos e responsáveis.
pub fn serialize_saved_routine(routine: &SavedRoutine) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(routine)
}

/// Reabre uma rotina previamente serializada preservando campos e responsáveis.
pub fn reopen_saved_routine(json: &str) -> Result<SavedRoutine, serde_json::Error> {
    serde_json::from_str(json)
}

/// Converte uma prévia de rotina S23 em contratos de papel/handoff C4,
/// mantendo `skill_binding` exatamente como declarado (nunca inferindo IDs do catálogo).
#[must_use]
pub fn to_role_step_contracts(preview: &RoutinePreview) -> Vec<RoleStepContract> {
    let mut consumers_by_step: HashMap<String, Vec<String>> = HashMap::new();
    for step in &preview.steps {
        for dep in &step.depends_on {
            consumers_by_step
                .entry(dep.clone())
                .or_default()
                .push(step.id.clone());
        }
    }
    preview
        .steps
        .iter()
        .map(|s| RoleStepContract {
            step_id: s.id.clone(),
            role: s.owner.clone(),
            method: s.title.clone(),
            skill_binding: s.skill_binding.clone(),
            producer: s.depends_on.first().cloned(),
            consumers: consumers_by_step.remove(&s.id).unwrap_or_default(),
            required_inputs: s.inputs.iter().map(|i| i.name.clone()).collect(),
            outputs: s.outputs.iter().map(|o| o.name.clone()).collect(),
            acceptance_evidence: if s.acceptance_evidence.trim().is_empty() {
                s.checks.join("; ")
            } else {
                s.acceptance_evidence.clone()
            },
            stop_condition: s.stop_condition.clone(),
            write_paths: s.write_paths.clone(),
            depends_on: s.depends_on.clone(),
        })
        .collect()
}

/// Converte uma rotina validada para o contrato [`RoutineSpec`] de S17.
pub fn to_s17_routine_spec(
    preview: &RoutinePreview,
    max_calls: i32,
) -> Result<RoutineSpec, Vec<DependencyIssue>> {
    let report = validate_routine_preview(preview);
    if !report.is_valid() {
        return Err(report.issues);
    }

    let root_inputs: BTreeMap<String, RoutineValueType> = preview
        .run_parameters
        .iter()
        .map(|p| (p.name.clone(), p.value_type))
        .collect();

    let mut produced_by: HashMap<&str, &str> = HashMap::new();
    let mut s17_steps = Vec::with_capacity(preview.steps.len());

    for step in &preview.steps {
        let mut step_inputs = BTreeMap::new();
        for input in &step.inputs {
            if let Some(&producer_id) = produced_by.get(input.name.as_str()) {
                step_inputs.insert(
                    input.name.clone(),
                    format!("steps.{producer_id}.{}", input.name),
                );
            } else {
                step_inputs.insert(input.name.clone(), format!("inputs.{}", input.name));
            }
        }

        let step_outputs: BTreeMap<String, RoutineValueType> = step
            .outputs
            .iter()
            .map(|o| (o.name.clone(), o.value_type))
            .collect();

        for out in &step.outputs {
            produced_by.insert(out.name.as_str(), step.id.as_str());
        }

        s17_steps.push(RoutineStep {
            id: step.id.clone(),
            skill: Some(step.id.clone()),
            routine: None,
            inputs: step_inputs,
            outputs: step_outputs,
            depends_on: step.depends_on.clone(),
        });
    }

    Ok(RoutineSpec {
        id: preview.id.clone(),
        version: preview.version.max(1),
        steps: s17_steps,
        inputs: root_inputs,
        budget: RoutineBudget {
            max_calls: max_calls.max(preview.steps.len() as i32),
            max_depth: crate::swarm::routine::MAX_ROUTINE_DEPTH,
        },
    })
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

fn strip_any_prefix<'a>(raw: &'a str, lower: &str, prefixes: &[&str]) -> Option<&'a str> {
    for prefix in prefixes {
        if lower.starts_with(prefix) {
            return Some(raw[prefix.len()..].trim());
        }
    }
    None
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.trim().chars().flat_map(char::to_lowercase) {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if mapped == '-' {
            if !out.is_empty() && !last_dash {
                out.push('-');
                last_dash = true;
            }
        } else {
            out.push(mapped);
            last_dash = false;
        }
    }
    out.trim_matches('-').to_string()
}

fn default_output_field(step_id: &str) -> String {
    if step_id.contains("pesquis") {
        "achados".into()
    } else if step_id.contains("planej") {
        "plano".into()
    } else if step_id.contains("revis") {
        "parecer".into()
    } else {
        format!("saida_{}", step_id.replace('-', "_"))
    }
}

fn default_owner_for_step(step_id: &str, index: usize) -> String {
    if step_id.contains("pesquis") {
        "pesquisador".into()
    } else if step_id.contains("planej") {
        "planejador".into()
    } else if step_id.contains("revis") {
        "revisor".into()
    } else {
        format!("responsavel-{}", index + 1)
    }
}

fn default_check_for_step(step_id: &str) -> String {
    if step_id.contains("pesquis") {
        "Fontes verificáveis e sem suposição marcada como fato".into()
    } else if step_id.contains("planej") {
        "Plano cobre todas as entradas e mantém escopo explícito".into()
    } else if step_id.contains("revis") {
        "Revisão aponta riscos e veredito sem alterar arquivos".into()
    } else {
        format!("Saída de {step_id} completa e conferida")
    }
}

fn join_fields(fields: &[StepFieldRef]) -> String {
    if fields.is_empty() {
        "nenhum".into()
    } else {
        fields
            .iter()
            .map(|f| format!("{} ({})", f.name, f.value_type.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cps23_convert_reorder_missing_input_restore_save_reopen_and_cancel() {
        // Converter processo natural "pesquisar -> planejar -> revisar" com regra fixa e parâmetro.
        let process = "\
Regra fixa: não disparar agentes automaticamente
Parâmetro: escopo_tarefa
pesquisar -> planejar -> revisar";
        let mut preview =
            preview_from_process_text("fluxo-entrega", "Pesquisar, planejar e revisar", process);

        assert_eq!(
            preview.fixed_rules,
            vec!["não disparar agentes automaticamente"]
        );
        assert_eq!(preview.run_parameters.len(), 1);
        assert_eq!(preview.run_parameters[0].name, "escopo-tarefa");
        assert!(!preview.project_variant_allowed);

        let ids: Vec<&str> = preview.steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["pesquisar", "planejar", "revisar"]);
        assert_eq!(preview.steps[0].owner, "pesquisador");
        assert_eq!(preview.steps[1].owner, "planejador");
        assert_eq!(preview.steps[2].owner, "revisor");
        assert_eq!(preview.steps[1].outputs[0].name, "plano");
        assert_eq!(preview.steps[2].inputs[0].name, "plano");

        // Ordem original é válida.
        let initial_report = validate_routine_preview(&preview);
        assert!(
            initial_report.is_valid(),
            "expected valid: {initial_report:?}"
        );

        // Mover "revisar" para antes de "planejar" (índice 1) deve apontar entrada ausente "plano".
        assert!(reorder_step(&mut preview, "revisar", 1));
        let reordered_ids: Vec<&str> = preview.steps.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(reordered_ids, vec!["pesquisar", "revisar", "planejar"]);

        let broken_report = validate_routine_preview(&preview);
        assert!(!broken_report.is_valid());
        assert!(
            broken_report.issues.iter().any(|issue| matches!(
                issue,
                DependencyIssue::MissingInput {
                    step_id,
                    field,
                    produced_later_by: Some(producer),
                } if step_id == "revisar" && field == "plano" && producer == "planejar"
            )),
            "expected MissingInput for revisar/plano produced later by planejar, got {:?}",
            broken_report.issues
        );

        // Tentar salvar com entrada ausente é rejeitado e não dispara agentes.
        let rejected = commit_or_cancel(&preview, RoutineSaveAction::Save);
        assert!(matches!(
            rejected,
            RoutineSaveOutcome::Rejected {
                saved: false,
                agents_dispatched: 0,
                ..
            }
        ));

        // Cancelar nunca salva e nunca dispara agentes.
        let cancelled = commit_or_cancel(&preview, RoutineSaveAction::Cancel);
        assert_eq!(
            cancelled,
            RoutineSaveOutcome::Cancelled {
                saved: false,
                agents_dispatched: 0,
            }
        );

        // Restaurar ordem original ("revisar" de volta ao índice 2), salvar e reabrir.
        assert!(reorder_step(&mut preview, "revisar", 2));
        let restored_report = validate_routine_preview(&preview);
        assert!(restored_report.is_valid());

        let saved_outcome = commit_or_cancel(&preview, RoutineSaveAction::Save);
        let (saved_routine, json) = match saved_outcome {
            RoutineSaveOutcome::Saved {
                routine,
                serialized_json,
                saved,
                agents_dispatched,
            } => {
                assert!(saved);
                assert_eq!(agents_dispatched, 0);
                (routine, serialized_json)
            }
            other => panic!("expected Saved outcome, got {other:?}"),
        };

        let reopened = reopen_saved_routine(&json).expect("reopen saved routine");
        assert_eq!(reopened, saved_routine);
        assert_eq!(reopened.steps[0].owner, "pesquisador");
        assert_eq!(reopened.steps[1].owner, "planejador");
        assert_eq!(reopened.steps[2].owner, "revisor");
        assert_eq!(reopened.steps[2].inputs[0].name, "plano");
        assert_eq!(reopened.steps[2].outputs[0].name, "parecer");
        assert_eq!(
            reopened.fixed_rules,
            vec!["não disparar agentes automaticamente"]
        );
        assert_eq!(reopened.run_parameters[0].name, "escopo-tarefa");

        // Contrato S17 também compila sem erro.
        let s17 = to_s17_routine_spec(&preview, 6).expect("valid S17 spec");
        assert_eq!(s17.steps.len(), 3);
        assert_eq!(
            s17.steps[2].inputs.get("plano").map(String::as_str),
            Some("steps.planejar.plano")
        );
    }

    #[test]
    fn s23_detects_cycles_and_generates_individual_and_swarm_instructions_without_dispatch() {
        let cyclic = preview_from_structured(RoutineDraftInput {
            id: "ciclo-teste".into(),
            title: "Rotina com ciclo".into(),
            fixed_rules: vec!["Manter modo leitura".into()],
            run_parameters: vec![RoutineParameter {
                name: "alvo".into(),
                description: "Módulo alvo".into(),
                value_type: RoutineValueType::Texto,
                required: true,
            }],
            steps: vec![
                EditableRoutineStep {
                    id: "etapa-a".into(),
                    title: "Etapa A".into(),
                    owner: "agente-a".into(),
                    inputs: vec![StepFieldRef {
                        name: "campo_b".into(),
                        value_type: RoutineValueType::Texto,
                    }],
                    outputs: vec![StepFieldRef {
                        name: "campo_a".into(),
                        value_type: RoutineValueType::Texto,
                    }],
                    checks: vec!["Checar A".into()],
                    depends_on: vec!["etapa-b".into()],
                    ..Default::default()
                },
                EditableRoutineStep {
                    id: "etapa-b".into(),
                    title: "Etapa B".into(),
                    owner: "agente-b".into(),
                    inputs: vec![StepFieldRef {
                        name: "campo_a".into(),
                        value_type: RoutineValueType::Texto,
                    }],
                    outputs: vec![StepFieldRef {
                        name: "campo_b".into(),
                        value_type: RoutineValueType::Texto,
                    }],
                    checks: vec!["Checar B".into()],
                    depends_on: vec!["etapa-a".into()],
                    ..Default::default()
                },
            ],
        });

        let report = validate_routine_preview(&cyclic);
        assert!(!report.is_valid());
        assert!(
            report
                .issues
                .iter()
                .any(|i| matches!(i, DependencyIssue::Cycle { steps } if steps.len() >= 3)),
            "expected Cycle issue, got {:?}",
            report.issues
        );

        // Instruções individuais e para enxame nunca disparam agentes.
        let valid_preview = preview_from_process_text(
            "entrega",
            "Entrega",
            "Regra fixa: preservar restrições\npesquisar -> planejar -> revisar",
        );
        let indiv = generate_instructions(&valid_preview, InstructionTarget::Individual);
        assert_eq!(indiv.target, InstructionTarget::Individual);
        assert_eq!(indiv.instructions.len(), 1);
        assert!(indiv.text_only);
        assert_eq!(indiv.agents_dispatched, 0);
        assert!(indiv.instructions[0].body.contains("pesquisador"));
        assert!(indiv.instructions[0].body.contains("planejador"));
        assert!(indiv.instructions[0].body.contains("revisor"));

        let swarm = generate_instructions(&valid_preview, InstructionTarget::Swarm);
        assert_eq!(swarm.target, InstructionTarget::Swarm);
        assert_eq!(swarm.instructions.len(), 3);
        assert!(swarm.text_only);
        assert_eq!(swarm.agents_dispatched, 0);
        assert_eq!(swarm.instructions[0].owner, "pesquisador");
        assert_eq!(swarm.instructions[1].owner, "planejador");
        assert_eq!(swarm.instructions[2].owner, "revisor");
    }

    #[test]
    fn c4_6_legacy_json_reopens_and_new_fields_preserve_s23_constraint() {
        // Rascunho legado sem skillBinding / acceptanceEvidence / stopCondition / writePaths.
        let legacy_json = r#"{
            "id": "legado",
            "title": "Rotina legada",
            "version": 1,
            "fixedRules": [],
            "runParameters": [],
            "steps": [
                {
                    "id": "esclarecer",
                    "title": "Esclarecer",
                    "owner": "analista",
                    "inputs": [],
                    "outputs": [],
                    "checks": [],
                    "dependsOn": []
                }
            ],
            "projectVariantAllowed": false
        }"#;
        let legacy =
            reopen_saved_routine(legacy_json).expect("legacy routine must remain readable");
        assert!(!legacy.project_variant_allowed);
        assert!(legacy.steps[0].skill_binding.is_none());
        assert!(legacy.steps[0].acceptance_evidence.is_empty());
        assert!(legacy.steps[0].stop_condition.is_empty());
        assert!(legacy.steps[0].write_paths.is_empty());

        // Novo fluxo com contrato explícito de skill, reabertura e cancelamento.
        let mut preview = preview_from_process_text(
            "c4-fluxo",
            "Esclarecer -> Planejar -> Revisar",
            "esclarecer -> planejar -> revisar",
        );
        preview.steps[1].skill_binding = Some(StepSkillBinding {
            skill: crate::skills::catalog::SkillRef {
                id: "skill-plano".into(),
                version: 1,
                digest: Some("0123456789abcdef".into()),
            },
            mode: crate::swarm::contracts::SkillUseMode::ExplicitReference,
            provenance: "catalogo-local".into(),
        });
        preview.steps[1].acceptance_evidence = "plano aprovado".into();
        preview.steps[1].stop_condition = "parar se faltar escopo".into();
        preview.steps[1].write_paths = vec!["docs/plano.md".into()];

        let cancelled = commit_or_cancel(&preview, RoutineSaveAction::Cancel);
        assert_eq!(
            cancelled,
            RoutineSaveOutcome::Cancelled {
                saved: false,
                agents_dispatched: 0,
            }
        );

        let saved_json = match commit_or_cancel(&preview, RoutineSaveAction::Save) {
            RoutineSaveOutcome::Saved {
                serialized_json,
                agents_dispatched,
                ..
            } => {
                assert_eq!(agents_dispatched, 0);
                serialized_json
            }
            other => panic!("expected Saved, got {other:?}"),
        };
        let reopened = reopen_saved_routine(&saved_json).expect("reopen C4 routine");
        assert!(!reopened.project_variant_allowed);
        assert!(reopened.steps[0].skill_binding.is_none());
        assert_eq!(
            reopened.steps[1]
                .skill_binding
                .as_ref()
                .map(|b| b.skill.id.as_str()),
            Some("skill-plano")
        );
        assert_eq!(reopened.steps[1].acceptance_evidence, "plano aprovado");
        assert_eq!(reopened.steps[1].stop_condition, "parar se faltar escopo");
        assert_eq!(reopened.steps[1].write_paths, vec!["docs/plano.md"]);

        // Ponte S23 -> C4 não inventa SkillRef para nomes internos.
        let contracts = to_role_step_contracts(&preview);
        assert_eq!(contracts.len(), 3);
        assert!(contracts[0].skill_binding.is_none());
        assert!(contracts[2].skill_binding.is_none());
        assert_eq!(
            contracts[1]
                .skill_binding
                .as_ref()
                .map(|b| b.skill.id.as_str()),
            Some("skill-plano")
        );
    }
}
