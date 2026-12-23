//! Variantes locais de rotina por projeto com prévia, conflito e desfazer (S18).

use super::routine::{
    RoutineSpec, RoutineStep, RoutineValidationError, RoutineValueType, compile_routine,
};
use crate::remote::sha256;
use crate::storage::{StorageError, write_json_atomic};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::Path;

/// Versão do contrato JSON do arquivo de variantes de rotina (S18).
pub const ROUTINE_VARIANTS_SCHEMA_VERSION: u32 = 1;

/// ID padrão da revisão de privacidade oferecida antes da entrega.
pub const PRIVACY_REVIEW_STEP_ID: &str = "revisao-privacidade";

/// Código de bloqueio quando uma revisão anterior reprovou a etapa.
pub const ROUTINE_REVIEW_REJECTED: &str = "review_rejected";

/// Inserção de uma revisão antes de uma etapa identificada da rotina base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineVariantInsertion {
    pub before: String,
    pub step: RoutineStep,
}

/// Variante local por projeto, guardada separada da rotina base (S18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineVariant {
    pub routine: String,
    pub version: i32,
    pub digest: String,
    pub project: String,
    pub insert: Vec<RoutineVariantInsertion>,
    /// Última versão válida composta, guardada só para consulta em caso de conflito.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_valid: Option<RoutineSpec>,
}

/// Erros de validação ou conflito ao aplicar uma variante (tudo ou nada).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutineVariantError {
    EmptyProject,
    RoutineMismatch { expected: String, actual: String },
    EmptyInsertions,
    MissingAnchor { before: String },
    DuplicateAnchor { before: String },
    AnchorChanged { before: String },
    OnlyReviewAllowed { step_id: String },
    MissingVerdictOutput { step_id: String },
    DuplicateStepId { step_id: String },
    RoutineInvalid(RoutineValidationError),
    StorageFailed,
    VariantsUnreadable,
}

/// Resultado da aplicação tudo-ou-nada de uma variante sobre a rotina base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutineVariantApplication {
    Applied { spec: RoutineSpec, total_calls: i32 },
    Rejected(Vec<RoutineVariantError>),
}

/// Resolução de uma variante salva frente à rotina base atual e ao projeto aberto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutineVariantResolution {
    NotForProject,
    Applied {
        spec: RoutineSpec,
        updated_variant: RoutineVariant,
    },
    Reapplied {
        spec: RoutineSpec,
        updated_variant: RoutineVariant,
    },
    Conflict {
        variant: RoutineVariant,
        last_valid: Option<RoutineSpec>,
        errors: Vec<RoutineVariantError>,
    },
}

/// Decisão única no núcleo: dada a rotina base, as variantes salvas e o `project_id`,
/// devolve a rotina a usar (base ou com variante) ou o conflito que bloqueia disparos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedProjectRoutine {
    Base {
        spec: RoutineSpec,
    },
    WithVariant {
        spec: RoutineSpec,
        variant: RoutineVariant,
        reapplied: bool,
    },
    Conflict {
        base: RoutineSpec,
        variant: RoutineVariant,
        last_valid: Option<RoutineSpec>,
        errors: Vec<RoutineVariantError>,
    },
}

/// Estado visível da seção de variante para o plano atual (inclui modo privado e erro de leitura).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutineVariantUiState {
    Unavailable,
    Unreadable,
    Conflict { last_valid: Option<RoutineSpec> },
    Active { is_private_only: bool },
    Outdated { spec: RoutineSpec },
    Offer,
}

/// Chave de projeto válida para variantes: usa exclusivamente `project_id` (nunca `project_name`).
pub fn routine_variant_project_id(plan: &super::models::SwarmPlan) -> Option<&str> {
    plan.project_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

/// Decisão única usada pela seleção do piloto, pela troca de projeto e pelo `start` do hub.
pub fn resolve_project_routine(
    base: &RoutineSpec,
    variants: &[RoutineVariant],
    project_id: Option<&str>,
    subroutines: &std::collections::BTreeMap<String, RoutineSpec>,
    max_calls_budget: Option<i32>,
) -> ResolvedProjectRoutine {
    let Some(pid) = project_id.map(str::trim).filter(|p| !p.is_empty()) else {
        return ResolvedProjectRoutine::Base { spec: base.clone() };
    };
    let Some(saved) = variants
        .iter()
        .find(|v| v.routine == base.id && v.project == pid)
    else {
        return ResolvedProjectRoutine::Base { spec: base.clone() };
    };
    match resolve_routine_variant(base, saved, Some(pid), subroutines, max_calls_budget) {
        RoutineVariantResolution::NotForProject => {
            ResolvedProjectRoutine::Base { spec: base.clone() }
        }
        RoutineVariantResolution::Applied {
            spec,
            updated_variant,
        } => ResolvedProjectRoutine::WithVariant {
            spec,
            variant: updated_variant,
            reapplied: false,
        },
        RoutineVariantResolution::Reapplied {
            spec,
            updated_variant,
        } => ResolvedProjectRoutine::WithVariant {
            spec,
            variant: updated_variant,
            reapplied: true,
        },
        RoutineVariantResolution::Conflict {
            variant,
            last_valid,
            errors,
        } => ResolvedProjectRoutine::Conflict {
            base: base.clone(),
            variant,
            last_valid,
            errors,
        },
    }
}

/// Confere se o plano já contém exatamente a rotina resolvida com a variante do projeto.
pub fn plan_matches_resolved_variant(
    plan: &super::models::SwarmPlan,
    resolved_spec: &RoutineSpec,
    subroutines: &std::collections::BTreeMap<String, RoutineSpec>,
) -> bool {
    let Some(routine) = plan.routine.as_ref() else {
        return false;
    };
    if routine.spec.id != resolved_spec.id
        || routine.spec.version != resolved_spec.version
        || routine.spec.steps != resolved_spec.steps
        || routine.spec.inputs != resolved_spec.inputs
    {
        return false;
    }
    let compiled = compile_routine(resolved_spec, subroutines, None, None);
    let expected_ids: Vec<&str> = compiled
        .steps
        .iter()
        .map(|s| s.qualified_id.as_str())
        .collect();
    let actual_ids: Vec<&str> = plan.tasks.iter().map(|t| t.id.as_str()).collect();
    actual_ids == expected_ids
}

/// Indica se o plano atual contém etapas extras inseridas em relação à rotina base (ex.: modo privado).
pub fn plan_has_variant_steps(plan: &super::models::SwarmPlan, base: &RoutineSpec) -> bool {
    let Some(routine) = plan.routine.as_ref() else {
        return false;
    };
    routine.spec.id == base.id
        && routine.spec.steps.len() > base.steps.len()
        && routine.spec.steps != base.steps
}

/// Calcula o estado da seção de variante para a tela, refletindo o plano atual (inclusive no modo privado).
pub fn routine_variant_ui_state(
    plan: &super::models::SwarmPlan,
    base: &RoutineSpec,
    variants: &[RoutineVariant],
    variants_unreadable: bool,
) -> RoutineVariantUiState {
    let Some(routine) = plan.routine.as_ref() else {
        return RoutineVariantUiState::Unavailable;
    };
    if variants_unreadable {
        return RoutineVariantUiState::Unreadable;
    }
    let Some(pid) = routine_variant_project_id(plan) else {
        return RoutineVariantUiState::Unavailable;
    };
    match resolve_project_routine(base, variants, Some(pid), &routine.subroutines, None) {
        ResolvedProjectRoutine::Conflict { last_valid, .. } => {
            RoutineVariantUiState::Conflict { last_valid }
        }
        ResolvedProjectRoutine::WithVariant { spec, .. } => {
            if routine.variant_conflict {
                RoutineVariantUiState::Conflict { last_valid: None }
            } else if plan_matches_resolved_variant(plan, &spec, &routine.subroutines)
                || (routine.isolated_step_id.is_some() && routine.spec.steps == spec.steps)
            {
                RoutineVariantUiState::Active {
                    is_private_only: false,
                }
            } else {
                RoutineVariantUiState::Outdated { spec }
            }
        }
        ResolvedProjectRoutine::Base { .. } => {
            if routine.variant_conflict {
                RoutineVariantUiState::Conflict { last_valid: None }
            } else if plan_has_variant_steps(plan, base) {
                RoutineVariantUiState::Active {
                    is_private_only: true,
                }
            } else {
                RoutineVariantUiState::Offer
            }
        }
    }
}

/// Prévia comparativa de ordem, custo e responsáveis, antes e depois da variante.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineVariantPreview {
    pub before_order: Vec<String>,
    pub after_order: Vec<String>,
    pub before_calls: i32,
    pub after_calls: i32,
    pub before_owners: Vec<(String, String)>,
    pub after_owners: Vec<(String, String)>,
}

/// JSON canônico da rotina com chaves de mapas ordenadas (`BTreeMap`), idêntico ao Kotlin.
pub fn canonical_routine_json(spec: &RoutineSpec) -> String {
    serde_json::to_string(spec).unwrap_or_default()
}

/// 16 primeiros hex do SHA-256 do JSON canônico da rotina, reutilizando `crate::remote::sha256`.
pub fn routine_digest(spec: &RoutineSpec) -> String {
    let json = canonical_routine_json(spec);
    let hash = sha256::digest(json.as_bytes());
    sha256::hex(&hash[..8])
}

/// Oferta principal: insere "revisão de privacidade" antes da entrega (ou da etapa escolhida).
pub fn privacy_review_variant(
    base: &RoutineSpec,
    project: impl Into<String>,
    before_step_id: Option<&str>,
) -> RoutineVariant {
    let before = before_step_id
        .map(str::to_string)
        .or_else(|| base.steps.last().map(|s| s.id.clone()))
        .unwrap_or_default();
    let anchor_index = base.steps.iter().position(|s| s.id == before);
    let prior = anchor_index.map(|i| &base.steps[..i]).unwrap_or(&[]);
    let anchor = anchor_index.and_then(|i| base.steps.get(i));

    let mut inputs = std::collections::BTreeMap::new();
    if let Some(s) = prior.iter().rfind(|s| s.outputs.contains_key("escopo")) {
        inputs.insert("escopo".into(), format!("{}.escopo", s.id));
    }
    if let Some(s) = prior.iter().rfind(|s| s.outputs.contains_key("plano")) {
        inputs.insert("plano".into(), format!("{}.plano", s.id));
    }
    if !inputs.contains_key("escopo") && base.inputs.contains_key("pedido") {
        inputs.insert("escopo".into(), "input.pedido".into());
    }
    let depends_on = anchor.map(|a| a.depends_on.clone()).unwrap_or_default();
    let step = RoutineStep {
        id: PRIVACY_REVIEW_STEP_ID.into(),
        skill: Some("revisar".into()),
        routine: None,
        inputs,
        outputs: std::collections::BTreeMap::from([
            ("parecer".into(), RoutineValueType::Veredito),
            ("pendencias".into(), RoutineValueType::Lista),
        ]),
        depends_on,
    };
    RoutineVariant {
        routine: base.id.clone(),
        version: base.version,
        digest: routine_digest(base),
        project: project.into(),
        insert: vec![RoutineVariantInsertion { before, step }],
        last_valid: None,
    }
}

/// Valida e aplica uma variante de forma tudo-ou-nada sobre `base`.
pub fn apply_routine_variant(
    base: &RoutineSpec,
    variant: &RoutineVariant,
    subroutines: &std::collections::BTreeMap<String, RoutineSpec>,
    max_calls_budget: Option<i32>,
) -> RoutineVariantApplication {
    use RoutineVariantError as E;
    let mut errors = Vec::new();
    if variant.project.trim().is_empty() {
        errors.push(E::EmptyProject);
    }
    if variant.routine != base.id {
        errors.push(E::RoutineMismatch {
            expected: base.id.clone(),
            actual: variant.routine.clone(),
        });
    }
    if variant.insert.is_empty() {
        errors.push(E::EmptyInsertions);
    }

    let base_ids: HashSet<&str> = base.steps.iter().map(|s| s.id.as_str()).collect();
    let mut seen_anchors: HashSet<&str> = HashSet::new();
    let mut seen_new_ids: HashSet<&str> = HashSet::new();
    let mut by_anchor: HashMap<&str, &RoutineStep> = HashMap::new();

    for ins in &variant.insert {
        if !base_ids.contains(ins.before.as_str()) {
            errors.push(E::MissingAnchor {
                before: ins.before.clone(),
            });
        } else if !seen_anchors.insert(ins.before.as_str()) {
            errors.push(E::DuplicateAnchor {
                before: ins.before.clone(),
            });
        }
        let step = &ins.step;
        let is_review = step.skill.as_deref().map(str::trim) == Some("revisar")
            && step
                .routine
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty);
        if !is_review {
            errors.push(E::OnlyReviewAllowed {
                step_id: step.id.clone(),
            });
        }
        if !step
            .outputs
            .values()
            .any(|&t| t == RoutineValueType::Veredito)
        {
            errors.push(E::MissingVerdictOutput {
                step_id: step.id.clone(),
            });
        }
        if step.id.trim().is_empty()
            || base_ids.contains(step.id.as_str())
            || !seen_new_ids.insert(step.id.as_str())
        {
            errors.push(E::DuplicateStepId {
                step_id: step.id.clone(),
            });
        }
        if base_ids.contains(ins.before.as_str()) {
            by_anchor.entry(ins.before.as_str()).or_insert(step);
        }
    }

    if !errors.is_empty() {
        return RoutineVariantApplication::Rejected(errors);
    }

    // Preserva todas as etapas e aprovações obrigatórias da base; a âncora passa a esperar a revisão inserida.
    let mut new_steps = Vec::with_capacity(base.steps.len() + by_anchor.len());
    for step in &base.steps {
        if let Some(&inserted) = by_anchor.get(step.id.as_str()) {
            new_steps.push(inserted.clone());
            let mut next = step.clone();
            if !next.depends_on.contains(&inserted.id) {
                next.depends_on.push(inserted.id.clone());
            }
            new_steps.push(next);
        } else {
            new_steps.push(step.clone());
        }
    }

    let extra = i32::try_from(variant.insert.len()).unwrap_or(i32::MAX);
    let target_max_calls =
        max_calls_budget.unwrap_or_else(|| base.budget.max_calls.saturating_add(extra));
    let mut composed = base.clone();
    composed.steps = new_steps;
    composed.budget.max_calls = target_max_calls;

    let compiled = compile_routine(&composed, subroutines, Some(target_max_calls), None);
    if !compiled.is_valid() {
        return RoutineVariantApplication::Rejected(
            compiled
                .errors
                .into_iter()
                .map(RoutineVariantError::RoutineInvalid)
                .collect(),
        );
    }

    RoutineVariantApplication::Applied {
        spec: composed,
        total_calls: compiled.total_calls,
    }
}

/// Recalcula uma variante salva frente à rotina base atual; conflito nunca move a revisão para o fim.
pub fn resolve_routine_variant(
    base: &RoutineSpec,
    variant: &RoutineVariant,
    current_project: Option<&str>,
    subroutines: &std::collections::BTreeMap<String, RoutineSpec>,
    max_calls_budget: Option<i32>,
) -> RoutineVariantResolution {
    let Some(project) = current_project.filter(|p| !p.trim().is_empty()) else {
        return RoutineVariantResolution::NotForProject;
    };
    if project != variant.project {
        return RoutineVariantResolution::NotForProject;
    }

    let current_digest = routine_digest(base);
    let base_changed = current_digest != variant.digest;

    if base_changed {
        let mut anchor_errors = Vec::new();
        let base_by_id: HashMap<&str, &RoutineStep> =
            base.steps.iter().map(|s| (s.id.as_str(), s)).collect();
        let last_by_id: HashMap<&str, &RoutineStep> = variant
            .last_valid
            .as_ref()
            .map(|spec| spec.steps.iter().map(|s| (s.id.as_str(), s)).collect())
            .unwrap_or_default();

        for ins in &variant.insert {
            match base_by_id.get(ins.before.as_str()) {
                None => anchor_errors.push(RoutineVariantError::MissingAnchor {
                    before: ins.before.clone(),
                }),
                Some(&current_anchor) => {
                    if let Some(&prev_anchor) = last_by_id.get(ins.before.as_str()) {
                        let mut normalized = prev_anchor.clone();
                        normalized.depends_on.retain(|d| d != &ins.step.id);
                        if &normalized != current_anchor {
                            anchor_errors.push(RoutineVariantError::AnchorChanged {
                                before: ins.before.clone(),
                            });
                        }
                    }
                }
            }
        }
        if !anchor_errors.is_empty() {
            return RoutineVariantResolution::Conflict {
                variant: variant.clone(),
                last_valid: variant.last_valid.clone(),
                errors: anchor_errors,
            };
        }
    }

    match apply_routine_variant(base, variant, subroutines, max_calls_budget) {
        RoutineVariantApplication::Applied { spec, .. } => {
            let mut updated = variant.clone();
            updated.version = base.version;
            updated.digest = current_digest;
            updated.last_valid = Some(spec.clone());
            if base_changed {
                RoutineVariantResolution::Reapplied {
                    spec,
                    updated_variant: updated,
                }
            } else {
                RoutineVariantResolution::Applied {
                    spec,
                    updated_variant: updated,
                }
            }
        }
        RoutineVariantApplication::Rejected(errors) => RoutineVariantResolution::Conflict {
            variant: variant.clone(),
            last_valid: variant.last_valid.clone(),
            errors,
        },
    }
}

/// Monta a prévia comparativa (ordem, custo e responsáveis) antes e depois da variante.
pub fn preview_routine_variant(
    base: &RoutineSpec,
    variant: &RoutineVariant,
    owner_of: impl Fn(&str) -> String,
    subroutines: &std::collections::BTreeMap<String, RoutineSpec>,
    max_calls_budget: Option<i32>,
) -> Option<RoutineVariantPreview> {
    let before_compiled = compile_routine(base, subroutines, None, None);
    if !before_compiled.is_valid() {
        return None;
    }
    let RoutineVariantApplication::Applied { spec, .. } =
        apply_routine_variant(base, variant, subroutines, max_calls_budget)
    else {
        return None;
    };
    let after_compiled = compile_routine(&spec, subroutines, Some(spec.budget.max_calls), None);
    if !after_compiled.is_valid() {
        return None;
    }
    let before_order: Vec<String> = before_compiled
        .steps
        .into_iter()
        .map(|s| s.step_id)
        .collect();
    let after_order: Vec<String> = after_compiled
        .steps
        .into_iter()
        .map(|s| s.step_id)
        .collect();
    let before_owners = before_order
        .iter()
        .map(|id| (id.clone(), owner_of(id)))
        .collect();
    let after_owners = after_order
        .iter()
        .map(|id| (id.clone(), owner_of(id)))
        .collect();
    Some(RoutineVariantPreview {
        before_order,
        after_order,
        before_calls: before_compiled.total_calls,
        after_calls: after_compiled.total_calls,
        before_owners,
        after_owners,
    })
}

/// Codifica o arquivo próprio de variantes de rotina (S18).
pub fn encode_variants_file(variants: &[RoutineVariant]) -> Result<Value, StorageError> {
    Ok(json!({
        "schema": ROUTINE_VARIANTS_SCHEMA_VERSION,
        "variants": serde_json::to_value(variants)?,
    }))
}

/// Decodifica o arquivo próprio de variantes de rotina (S18).
pub fn decode_variants_file(root: &Value) -> Option<Vec<RoutineVariant>> {
    let schema = root.get("schema")?.as_u64()?;
    if schema != u64::from(ROUTINE_VARIANTS_SCHEMA_VERSION) {
        return None;
    }
    let items = root.get("variants")?;
    serde_json::from_value(items.clone()).ok()
}

/// Lê as variantes guardadas em `path`. Arquivo ausente devolve lista vazia; ilegível ou versão nova falha.
pub fn load_variants_from_file(path: &Path) -> Result<Vec<RoutineVariant>, StorageError> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let root: Value = serde_json::from_slice(&bytes)?;
    decode_variants_file(&root).ok_or_else(|| {
        std::io::Error::new(
            ErrorKind::InvalidData,
            "arquivo de variantes ilegível ou de versão mais nova",
        )
        .into()
    })
}

/// Grava as variantes em `path` atomicamente. Recusa sobrescrever arquivo ilegível ou de versão mais nova.
pub fn save_variants_to_file(path: &Path, variants: &[RoutineVariant]) -> Result<(), StorageError> {
    if path.exists() && load_variants_from_file(path).is_err() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "arquivo de variantes ilegível ou de versão mais nova; gravação recusada",
        )
        .into());
    }
    let value = encode_variants_file(variants)?;
    write_json_atomic(path, &value, None)
}
