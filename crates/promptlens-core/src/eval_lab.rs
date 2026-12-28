//! Laboratório de prompts (S32): comparação cega por caso de três versões
//! (`original`, `refinado`, `experimental`) com rubrica de 7 critérios,
//! revelação estritamente pós-pontuação, separação entre qualidade do texto e
//! sucesso funcional (`NOT_RUN` sem execução real) e regra de promoção com
//! bloqueio de troca automática e snapshot recuperável da versão anterior.

use crate::remote::sha256::{digest, hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fmt;

/// As três versões comparadas no laboratório de prompts (S32.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptVersion {
    Original,
    Refined,
    Experimental,
}

impl PromptVersion {
    pub const ALL: [Self; 3] = [Self::Original, Self::Refined, Self::Experimental];

    pub const fn label_pt(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Refined => "refinado",
            Self::Experimental => "experimental",
        }
    }

    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Refined => "refined",
            Self::Experimental => "experimental",
        }
    }
}

/// Posição cega exibida ao avaliador antes da revelação.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlindSlot {
    One,
    Two,
    Three,
}

impl BlindSlot {
    pub const ALL: [Self; 3] = [Self::One, Self::Two, Self::Three];

    pub const fn label(self) -> &'static str {
        match self {
            Self::One => "1",
            Self::Two => "2",
            Self::Three => "3",
        }
    }
}

/// Os 7 critérios obrigatórios da rubrica por caso (S32.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RubricCriterion {
    Intention,
    Order,
    Restrictions,
    Inventions,
    Clarity,
    Context,
    RequestedProof,
}

impl RubricCriterion {
    pub const ALL: [Self; 7] = [
        Self::Intention,
        Self::Order,
        Self::Restrictions,
        Self::Inventions,
        Self::Clarity,
        Self::Context,
        Self::RequestedProof,
    ];

    pub const fn label_pt(self) -> &'static str {
        match self {
            Self::Intention => "intenção",
            Self::Order => "ordem",
            Self::Restrictions => "restrições",
            Self::Inventions => "invenções",
            Self::Clarity => "clareza",
            Self::Context => "contexto",
            Self::RequestedProof => "prova pedida",
        }
    }

    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Intention => "intention",
            Self::Order => "order",
            Self::Restrictions => "restrictions",
            Self::Inventions => "inventions",
            Self::Clarity => "clarity",
            Self::Context => "context",
            Self::RequestedProof => "requested_proof",
        }
    }
}

/// Nota discreta por critério da rubrica.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CriterionScore {
    Fail,
    Partial,
    Pass,
}

impl CriterionScore {
    pub const fn points(self) -> u8 {
        match self {
            Self::Fail => 0,
            Self::Partial => 1,
            Self::Pass => 2,
        }
    }
}

/// Rubrica completa com os 7 critérios obrigatórios por versão e por caso.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RubricScores {
    pub intention: CriterionScore,
    pub order: CriterionScore,
    pub restrictions: CriterionScore,
    pub inventions: CriterionScore,
    pub clarity: CriterionScore,
    pub context: CriterionScore,
    pub requested_proof: CriterionScore,
}

impl RubricScores {
    /// Pontuação máxima possível (7 critérios × 2 pontos).
    pub const MAX_POINTS: u8 = 14;

    pub const fn all_pass() -> Self {
        Self {
            intention: CriterionScore::Pass,
            order: CriterionScore::Pass,
            restrictions: CriterionScore::Pass,
            inventions: CriterionScore::Pass,
            clarity: CriterionScore::Pass,
            context: CriterionScore::Pass,
            requested_proof: CriterionScore::Pass,
        }
    }

    pub const fn get(&self, criterion: RubricCriterion) -> CriterionScore {
        match criterion {
            RubricCriterion::Intention => self.intention,
            RubricCriterion::Order => self.order,
            RubricCriterion::Restrictions => self.restrictions,
            RubricCriterion::Inventions => self.inventions,
            RubricCriterion::Clarity => self.clarity,
            RubricCriterion::Context => self.context,
            RubricCriterion::RequestedProof => self.requested_proof,
        }
    }

    /// Soma objetiva dos 7 critérios (0..=14). Independe do tamanho do texto.
    pub const fn total_points(&self) -> u8 {
        self.intention.points()
            + self.order.points()
            + self.restrictions.points()
            + self.inventions.points()
            + self.clarity.points()
            + self.context.points()
            + self.requested_proof.points()
    }

    /// Falha em critérios críticos que não podem regredir numa promoção.
    pub const fn has_critical_failure(&self) -> bool {
        matches!(self.intention, CriterionScore::Fail)
            || matches!(self.order, CriterionScore::Fail)
            || matches!(self.restrictions, CriterionScore::Fail)
            || matches!(self.inventions, CriterionScore::Fail)
    }
}

/// Parâmetros fixos compartilhados por todas as versões numa rodada (S32.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabFixedEnvironment {
    pub model: String,
    pub model_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_params: BTreeMap<String, String>,
    pub context_id: String,
    pub context_sha256: String,
    pub blind_seed: String,
}

impl LabFixedEnvironment {
    pub fn new(
        model: impl Into<String>,
        model_version: impl Into<String>,
        context_id: impl Into<String>,
        context_text: &str,
        blind_seed: impl Into<String>,
    ) -> Self {
        Self {
            model: model.into(),
            model_version: model_version.into(),
            effort: None,
            temperature: None,
            max_tokens: None,
            extra_params: BTreeMap::new(),
            context_id: context_id.into(),
            context_sha256: hex(&digest(context_text.as_bytes())),
            blind_seed: blind_seed.into(),
        }
    }
}

/// Modo de execução da rodada: sintético/textual ou execução real da tarefa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    SyntheticTextOnly,
    RealExecution,
}

/// Sucesso funcional da tarefa, medido separadamente da qualidade do texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FunctionalSuccessStatus {
    Pass,
    Fail,
    NotRun,
}

impl FunctionalSuccessStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::NotRun => "NOT_RUN",
        }
    }
}

/// Snapshot recuperável da versão anterior do prompt (S32.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSnapshot {
    pub version: PromptVersion,
    pub label: String,
    pub text: String,
    pub sha256: String,
    pub size_chars: usize,
}

impl VersionSnapshot {
    pub fn from_text(
        version: PromptVersion,
        label: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        let text = text.into();
        let sha256 = hex(&digest(text.as_bytes()));
        let size_chars = text.chars().count();
        Self {
            version,
            label: label.into(),
            text,
            sha256,
            size_chars,
        }
    }
}

/// Saída e métricas coletadas para uma versão específica num caso.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionOutput {
    pub output: String,
    pub duration_ms: u64,
    pub size_chars: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_functional_success: Option<FunctionalSuccessStatus>,
}

impl VersionOutput {
    pub fn new(output: impl Into<String>, duration_ms: u64, cost_usd: Option<f64>) -> Self {
        let output = output.into();
        let size_chars = output.chars().count();
        Self {
            output,
            duration_ms,
            size_chars,
            cost_usd,
            observed_functional_success: None,
        }
    }

    pub fn with_functional_success(mut self, status: FunctionalSuccessStatus) -> Self {
        self.observed_functional_success = Some(status);
        self
    }
}

/// Caso de entrada do laboratório com as 3 versões fixadas no mesmo ambiente.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabCaseInput {
    pub case_id: String,
    pub request: String,
    pub original: VersionOutput,
    pub refined: VersionOutput,
    pub experimental: VersionOutput,
}

impl LabCaseInput {
    pub fn version_output(&self, version: PromptVersion) -> &VersionOutput {
        match version {
            PromptVersion::Original => &self.original,
            PromptVersion::Refined => &self.refined,
            PromptVersion::Experimental => &self.experimental,
        }
    }
}

/// Candidato exposto ao avaliador durante a fase cega (sem revelar `PromptVersion`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlindCandidate {
    pub slot: BlindSlot,
    pub output: String,
    pub duration_ms: u64,
    pub size_chars: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
}

/// Pontuação feita às cegas para um único `BlindSlot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlindSlotEvaluation {
    pub slot: BlindSlot,
    pub rubric: RubricScores,
    /// Marca explícita de inversão da ordem solicitada no pedido.
    #[serde(default)]
    pub order_inverted: bool,
    /// Marca explícita de requisito inventado sem origem no pedido.
    #[serde(default)]
    pub invented_requirement: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

impl BlindSlotEvaluation {
    pub fn new(slot: BlindSlot, rubric: RubricScores) -> Self {
        Self {
            slot,
            rubric,
            order_inverted: false,
            invented_requirement: false,
            notes: String::new(),
        }
    }

    pub fn with_order_inverted(mut self, inverted: bool) -> Self {
        self.order_inverted = inverted;
        self
    }

    pub fn with_invented_requirement(mut self, invented: bool) -> Self {
        self.invented_requirement = invented;
        self
    }

    pub fn with_notes(mut self, notes: impl Into<String>) -> Self {
        self.notes = notes.into();
        self
    }
}

/// Erros de protocolo do laboratório de prompts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabError {
    IncompleteBlindScoring {
        case_id: String,
        missing_slots: Vec<BlindSlot>,
    },
    DuplicateBlindSlot {
        case_id: String,
        slot: BlindSlot,
    },
    EmptyCases,
}

impl fmt::Display for LabError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompleteBlindScoring {
                case_id,
                missing_slots,
            } => write!(
                f,
                "pontuação cega incompleta para o caso '{case_id}'; slots ausentes: {missing_slots:?}"
            ),
            Self::DuplicateBlindSlot { case_id, slot } => write!(
                f,
                "slot cego duplicado {slot:?} na pontuação do caso '{case_id}'"
            ),
            Self::EmptyCases => write!(f, "o laboratório requer ao menos um caso avaliado"),
        }
    }
}

impl std::error::Error for LabError {}

/// Permutação determinística das 3 versões para um par `(seed, case_id)`.
///
/// Usa SHA-256 estável para escolher uma das 6 permutações de `[Original, Refined, Experimental]`.
pub fn blind_order_for_case(seed: &str, case_id: &str) -> [PromptVersion; 3] {
    const PERMUTATIONS: [[PromptVersion; 3]; 6] = [
        [
            PromptVersion::Original,
            PromptVersion::Refined,
            PromptVersion::Experimental,
        ],
        [
            PromptVersion::Original,
            PromptVersion::Experimental,
            PromptVersion::Refined,
        ],
        [
            PromptVersion::Refined,
            PromptVersion::Original,
            PromptVersion::Experimental,
        ],
        [
            PromptVersion::Refined,
            PromptVersion::Experimental,
            PromptVersion::Original,
        ],
        [
            PromptVersion::Experimental,
            PromptVersion::Original,
            PromptVersion::Refined,
        ],
        [
            PromptVersion::Experimental,
            PromptVersion::Refined,
            PromptVersion::Original,
        ],
    ];

    let hash = digest(format!("{seed}\0{case_id}").as_bytes());
    let index = (u64::from_be_bytes([
        hash[0], hash[1], hash[2], hash[3], hash[4], hash[5], hash[6], hash[7],
    ]) % 6) as usize;
    PERMUTATIONS[index]
}

/// Caso na fase cega: expõe apenas os `BlindCandidate`s (slots 1, 2, 3) e só
/// revela `PromptVersion` após receber todas as 3 pontuações via [`Self::reveal`].
#[derive(Debug, Clone)]
pub struct BlindCase {
    case_id: String,
    request: String,
    order: [PromptVersion; 3],
    candidates: [BlindCandidate; 3],
    functional_by_version: [Option<FunctionalSuccessStatus>; 3],
}

impl BlindCase {
    pub fn prepare(seed: &str, input: &LabCaseInput) -> Self {
        let order = blind_order_for_case(seed, &input.case_id);
        let candidate_for = |idx: usize, slot: BlindSlot| {
            let out = input.version_output(order[idx]);
            BlindCandidate {
                slot,
                output: out.output.clone(),
                duration_ms: out.duration_ms,
                size_chars: out.size_chars,
                cost_usd: out.cost_usd,
            }
        };
        let candidates = [
            candidate_for(0, BlindSlot::One),
            candidate_for(1, BlindSlot::Two),
            candidate_for(2, BlindSlot::Three),
        ];
        Self {
            case_id: input.case_id.clone(),
            request: input.request.clone(),
            order,
            candidates,
            functional_by_version: [
                input.original.observed_functional_success,
                input.refined.observed_functional_success,
                input.experimental.observed_functional_success,
            ],
        }
    }

    pub fn case_id(&self) -> &str {
        &self.case_id
    }

    pub fn request(&self) -> &str {
        &self.request
    }

    /// Candidatos em ordem cega, sem rótulos de versão.
    pub fn blind_candidates(&self) -> &[BlindCandidate; 3] {
        &self.candidates
    }

    /// Revela os rótulos (`original`, `refinado`, `experimental`) SOMENTE após
    /// validar que todos os 3 slots cegos foram pontuados sem duplicatas.
    pub fn reveal(
        self,
        evaluations: &[BlindSlotEvaluation],
        execution_mode: ExecutionMode,
    ) -> Result<RevealedCaseEvaluation, LabError> {
        let mut seen = HashSet::new();
        let mut by_slot: BTreeMap<BlindSlot, &BlindSlotEvaluation> = BTreeMap::new();
        for eval in evaluations {
            if !seen.insert(eval.slot) {
                return Err(LabError::DuplicateBlindSlot {
                    case_id: self.case_id,
                    slot: eval.slot,
                });
            }
            by_slot.insert(eval.slot, eval);
        }

        let missing: Vec<BlindSlot> = BlindSlot::ALL
            .into_iter()
            .filter(|slot| !by_slot.contains_key(slot))
            .collect();
        if !missing.is_empty() {
            return Err(LabError::IncompleteBlindScoring {
                case_id: self.case_id,
                missing_slots: missing,
            });
        }

        let mut revealed_map: BTreeMap<PromptVersion, RevealedVersionEvaluation> = BTreeMap::new();
        for (idx, slot) in BlindSlot::ALL.into_iter().enumerate() {
            let version = self.order[idx];
            let candidate = &self.candidates[idx];
            let eval = by_slot[&slot];
            let functional_success = match execution_mode {
                ExecutionMode::SyntheticTextOnly => FunctionalSuccessStatus::NotRun,
                ExecutionMode::RealExecution => {
                    let v_idx = match version {
                        PromptVersion::Original => 0,
                        PromptVersion::Refined => 1,
                        PromptVersion::Experimental => 2,
                    };
                    self.functional_by_version[v_idx].unwrap_or(FunctionalSuccessStatus::NotRun)
                }
            };
            let score = eval.rubric.total_points();
            revealed_map.insert(
                version,
                RevealedVersionEvaluation {
                    version,
                    blind_slot: slot,
                    duration_ms: candidate.duration_ms,
                    size_chars: candidate.size_chars,
                    cost_usd: candidate.cost_usd,
                    rubric: eval.rubric.clone(),
                    text_quality_score: score,
                    order_inverted: eval.order_inverted,
                    invented_requirement: eval.invented_requirement,
                    functional_success,
                    notes: eval.notes.clone(),
                },
            );
        }

        Ok(RevealedCaseEvaluation {
            case_id: self.case_id,
            request: self.request,
            blind_order: self.order,
            revealed_after_scoring: true,
            original: revealed_map.remove(&PromptVersion::Original).unwrap(),
            refined: revealed_map.remove(&PromptVersion::Refined).unwrap(),
            experimental: revealed_map.remove(&PromptVersion::Experimental).unwrap(),
        })
    }
}

/// Resultado revelado de uma versão dentro de um caso.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevealedVersionEvaluation {
    pub version: PromptVersion,
    pub blind_slot: BlindSlot,
    pub duration_ms: u64,
    pub size_chars: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    pub rubric: RubricScores,
    pub text_quality_score: u8,
    pub order_inverted: bool,
    pub invented_requirement: bool,
    pub functional_success: FunctionalSuccessStatus,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// Caso revelado após pontuação cega completa.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevealedCaseEvaluation {
    pub case_id: String,
    pub request: String,
    pub blind_order: [PromptVersion; 3],
    pub revealed_after_scoring: bool,
    pub original: RevealedVersionEvaluation,
    pub refined: RevealedVersionEvaluation,
    pub experimental: RevealedVersionEvaluation,
}

impl RevealedCaseEvaluation {
    pub fn version(&self, version: PromptVersion) -> &RevealedVersionEvaluation {
        match version {
            PromptVersion::Original => &self.original,
            PromptVersion::Refined => &self.refined,
            PromptVersion::Experimental => &self.experimental,
        }
    }
}

/// Motivos objetivos que bloqueiam a promoção de uma versão candidata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PromotionBlockReason {
    OrderInversion {
        version: PromptVersion,
        case_id: String,
    },
    InventedRequirement {
        version: PromptVersion,
        case_id: String,
    },
    CriticalRubricFailure {
        version: PromptVersion,
        case_id: String,
    },
}

impl fmt::Display for PromotionBlockReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OrderInversion { version, case_id } => write!(
                f,
                "inversão de ordem em '{}' (caso '{}')",
                version.label_pt(),
                case_id
            ),
            Self::InventedRequirement { version, case_id } => write!(
                f,
                "requisito inventado em '{}' (caso '{}')",
                version.label_pt(),
                case_id
            ),
            Self::CriticalRubricFailure { version, case_id } => write!(
                f,
                "falha crítica de rubrica em '{}' (caso '{}')",
                version.label_pt(),
                case_id
            ),
        }
    }
}

/// Decisão explícita de promoção (nunca aplicada automaticamente).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromotionDecision {
    Keep,
    Promote { candidate: PromptVersion },
}

impl PromotionDecision {
    pub fn label_pt(self) -> String {
        match self {
            Self::Keep => "Manter".to_string(),
            Self::Promote { candidate } => format!("Promover ({})", candidate.label_pt()),
        }
    }
}

/// Resumo agregado por versão na rodada do laboratório.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub version: PromptVersion,
    pub total_text_quality_score: u32,
    pub max_possible_score: u32,
    pub total_duration_ms: u64,
    pub avg_size_chars: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_cost_usd: Option<f64>,
    pub order_inversions: usize,
    pub invented_requirements: usize,
    pub critical_failures: usize,
    pub eligible_for_promotion: bool,
    pub functional_success: FunctionalSuccessStatus,
}

/// Linha da tabela comparativa por caso no relatório final.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseTableRow {
    pub case_id: String,
    pub blind_order_labels: [String; 3],
    pub original_score: u8,
    pub refined_score: u8,
    pub experimental_score: u8,
    pub functional_success: FunctionalSuccessStatus,
    pub blocking_defects: Vec<String>,
}

/// Relatório completo do laboratório de prompts (S32.2 + S32.3 + S32.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabReport {
    pub app_version: String,
    pub environment: LabFixedEnvironment,
    pub execution_mode: ExecutionMode,
    pub functional_success: FunctionalSuccessStatus,
    pub decision: PromotionDecision,
    pub decision_reasons: Vec<String>,
    pub blocked_reasons: Vec<PromotionBlockReason>,
    /// Troca automática é sempre bloqueada por contrato (S32.4).
    pub auto_swap_blocked: bool,
    /// Snapshot completo da versão anterior para recuperação sem perda.
    pub previous_version: VersionSnapshot,
    pub summaries: Vec<VersionSummary>,
    pub table: Vec<CaseTableRow>,
    pub cases: Vec<RevealedCaseEvaluation>,
}

impl LabReport {
    /// Recupera o snapshot preservado da versão anterior.
    pub fn recover_previous_version(&self) -> &VersionSnapshot {
        &self.previous_version
    }

    /// Renderiza tabela Markdown por caso + decisão explícita.
    pub fn render_markdown_table(&self) -> String {
        let mut out = String::new();
        out.push_str(
            "| Caso | Ordem cega (1/2/3) | Original (/14) | Refinado (/14) | Experimental (/14) | Sucesso funcional | Bloqueios |\n",
        );
        out.push_str("|---|---|---:|---:|---:|---|---|\n");
        for row in &self.table {
            let order = row.blind_order_labels.join(" / ");
            let blocks = if row.blocking_defects.is_empty() {
                "—".to_string()
            } else {
                row.blocking_defects.join("; ")
            };
            out.push_str(&format!(
                "| `{}` | {} | {} | {} | {} | `{}` | {} |\n",
                row.case_id,
                order,
                row.original_score,
                row.refined_score,
                row.experimental_score,
                row.functional_success.as_str(),
                blocks
            ));
        }
        out
    }
}

fn aggregate_functional_status(
    execution_mode: ExecutionMode,
    statuses: impl Iterator<Item = FunctionalSuccessStatus>,
) -> FunctionalSuccessStatus {
    if execution_mode == ExecutionMode::SyntheticTextOnly {
        return FunctionalSuccessStatus::NotRun;
    }
    let mut saw_pass = false;
    let mut saw_not_run = false;
    for st in statuses {
        match st {
            FunctionalSuccessStatus::Fail => return FunctionalSuccessStatus::Fail,
            FunctionalSuccessStatus::NotRun => saw_not_run = true,
            FunctionalSuccessStatus::Pass => saw_pass = true,
        }
    }
    if saw_not_run || !saw_pass {
        FunctionalSuccessStatus::NotRun
    } else {
        FunctionalSuccessStatus::Pass
    }
}

/// Consolida os casos já revelados (pós-pontuação cega), aplica as regras de
/// bloqueio e promoção de CPS32 e gera o relatório com snapshot recuperável.
pub fn evaluate_promotion(
    environment: LabFixedEnvironment,
    execution_mode: ExecutionMode,
    previous_version: VersionSnapshot,
    cases: Vec<RevealedCaseEvaluation>,
) -> Result<LabReport, LabError> {
    if cases.is_empty() {
        return Err(LabError::EmptyCases);
    }

    let mut blocked_reasons = Vec::new();
    let mut summaries = Vec::with_capacity(3);

    for version in PromptVersion::ALL {
        let mut total_score: u32 = 0;
        let mut total_duration_ms: u64 = 0;
        let mut total_size: usize = 0;
        let mut cost_sum: f64 = 0.0;
        let mut has_cost = false;
        let mut order_inversions = 0;
        let mut invented_requirements = 0;
        let mut critical_failures = 0;
        let mut func_statuses = Vec::with_capacity(cases.len());

        for case in &cases {
            let eval = case.version(version);
            total_score += u32::from(eval.text_quality_score);
            total_duration_ms = total_duration_ms.saturating_add(eval.duration_ms);
            total_size = total_size.saturating_add(eval.size_chars);
            if let Some(cost) = eval.cost_usd {
                cost_sum += cost;
                has_cost = true;
            }
            if eval.order_inverted {
                order_inversions += 1;
                if version != PromptVersion::Original {
                    blocked_reasons.push(PromotionBlockReason::OrderInversion {
                        version,
                        case_id: case.case_id.clone(),
                    });
                }
            }
            if eval.invented_requirement {
                invented_requirements += 1;
                if version != PromptVersion::Original {
                    blocked_reasons.push(PromotionBlockReason::InventedRequirement {
                        version,
                        case_id: case.case_id.clone(),
                    });
                }
            }
            if eval.rubric.has_critical_failure() {
                critical_failures += 1;
                if version != PromptVersion::Original {
                    blocked_reasons.push(PromotionBlockReason::CriticalRubricFailure {
                        version,
                        case_id: case.case_id.clone(),
                    });
                }
            }
            func_statuses.push(eval.functional_success);
        }

        let eligible_for_promotion = version != PromptVersion::Original
            && order_inversions == 0
            && invented_requirements == 0
            && critical_failures == 0;

        summaries.push(VersionSummary {
            version,
            total_text_quality_score: total_score,
            max_possible_score: (cases.len() as u32) * u32::from(RubricScores::MAX_POINTS),
            total_duration_ms,
            avg_size_chars: total_size / cases.len(),
            total_cost_usd: has_cost.then_some(cost_sum),
            order_inversions,
            invented_requirements,
            critical_failures,
            eligible_for_promotion,
            functional_success: aggregate_functional_status(
                execution_mode,
                func_statuses.into_iter(),
            ),
        });
    }

    let original_score = summaries
        .iter()
        .find(|s| s.version == PromptVersion::Original)
        .map(|s| s.total_text_quality_score)
        .unwrap_or(0);

    // Seleciona o melhor candidato elegível que supera estritamente o original.
    // Observação: tamanho (chars) nunca desclassifica nem reduz nota de paráfrase fiel.
    let best_candidate = summaries
        .iter()
        .filter(|s| s.eligible_for_promotion && s.total_text_quality_score > original_score)
        .max_by_key(|s| {
            (
                s.total_text_quality_score,
                s.version == PromptVersion::Refined,
            )
        });

    let mut decision_reasons = Vec::new();
    let decision = match best_candidate {
        Some(winner) => {
            decision_reasons.push(format!(
                "Candidata '{}' superou 'original' em qualidade textual ({}/{} vs {}/{}) sem bloqueios.",
                winner.version.label_pt(),
                winner.total_text_quality_score,
                winner.max_possible_score,
                original_score,
                winner.max_possible_score,
            ));
            decision_reasons.push(
                "Troca automática bloqueada: a promoção é sugestão explícita e a versão anterior permanece recuperável."
                    .to_string(),
            );
            PromotionDecision::Promote {
                candidate: winner.version,
            }
        }
        None => {
            if !blocked_reasons.is_empty() {
                for reason in &blocked_reasons {
                    decision_reasons.push(format!("Promoção bloqueada: {reason}."));
                }
            }
            if decision_reasons.is_empty() {
                decision_reasons.push(
                    "Nenhuma candidata superou a versão original na rubrica de qualidade textual."
                        .to_string(),
                );
            }
            PromotionDecision::Keep
        }
    };

    let functional_success = aggregate_functional_status(
        execution_mode,
        summaries.iter().map(|s| s.functional_success),
    );
    if execution_mode == ExecutionMode::SyntheticTextOnly {
        decision_reasons.push(
            "Sem execução real da tarefa: sucesso funcional registrado explicitamente como NOT_RUN."
                .to_string(),
        );
    }

    let table = cases
        .iter()
        .map(|case| {
            let mut defects = Vec::new();
            for version in [PromptVersion::Refined, PromptVersion::Experimental] {
                let ev = case.version(version);
                if ev.order_inverted {
                    defects.push(format!("{}: inversão de ordem", version.label_pt()));
                }
                if ev.invented_requirement {
                    defects.push(format!("{}: requisito inventado", version.label_pt()));
                }
                if ev.rubric.has_critical_failure()
                    && !ev.order_inverted
                    && !ev.invented_requirement
                {
                    defects.push(format!("{}: falha crítica", version.label_pt()));
                }
            }
            let case_func = aggregate_functional_status(
                execution_mode,
                [
                    case.original.functional_success,
                    case.refined.functional_success,
                    case.experimental.functional_success,
                ]
                .into_iter(),
            );
            CaseTableRow {
                case_id: case.case_id.clone(),
                blind_order_labels: [
                    case.blind_order[0].label_pt().to_string(),
                    case.blind_order[1].label_pt().to_string(),
                    case.blind_order[2].label_pt().to_string(),
                ],
                original_score: case.original.text_quality_score,
                refined_score: case.refined.text_quality_score,
                experimental_score: case.experimental.text_quality_score,
                functional_success: case_func,
                blocking_defects: defects,
            }
        })
        .collect();

    Ok(LabReport {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        environment,
        execution_mode,
        functional_success,
        decision,
        decision_reasons,
        blocked_reasons,
        auto_swap_blocked: true,
        previous_version,
        summaries,
        table,
        cases,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_env() -> LabFixedEnvironment {
        let mut env = LabFixedEnvironment::new(
            "gpt-6-luna",
            "0.180.0",
            "s32-synthetic-ctx",
            "workspace=prompt-lens;branch=feat/contexto-s19-s32",
            "s32-seed-v1",
        );
        env.effort = Some("medium".into());
        env.max_tokens = Some(8000);
        env
    }

    fn base_snapshot() -> VersionSnapshot {
        VersionSnapshot::from_text(
            PromptVersion::Original,
            "base.txt (0.4.1)",
            "Prompt base anterior preservado para recuperação.",
        )
    }

    fn slot_of(blind: &BlindCase, target: PromptVersion) -> BlindSlot {
        let idx = blind
            .order
            .iter()
            .position(|v| *v == target)
            .expect("versão presente na permutação");
        BlindSlot::ALL[idx]
    }

    #[test]
    fn blind_order_is_deterministic_per_seed_and_case_and_covers_all_three_versions() {
        let o1 = blind_order_for_case("seed-42", "continuacao-ordem");
        let o2 = blind_order_for_case("seed-42", "continuacao-ordem");
        assert_eq!(o1, o2);

        let set: HashSet<PromptVersion> = o1.into_iter().collect();
        assert_eq!(set.len(), 3);

        // Casos diferentes produzem ordens variadas ao longo de um conjunto pequeno
        let distinct_orders: HashSet<[PromptVersion; 3]> = (0..12)
            .map(|i| blind_order_for_case("seed-42", &format!("case-{i}")))
            .collect();
        assert!(distinct_orders.len() >= 3);
    }

    #[test]
    fn reveal_requires_all_three_blind_slots_and_rejects_duplicates() {
        let input = LabCaseInput {
            case_id: "curto-cor-layout".into(),
            request: "troque a cor sem alterar o layout".into(),
            original: VersionOutput::new("Troque a cor mantendo o layout.", 120, Some(0.001)),
            refined: VersionOutput::new(
                "Altere apenas a cor; preserve o layout.",
                110,
                Some(0.001),
            ),
            experimental: VersionOutput::new("Mude a cor sem mexer no layout.", 130, None),
        };
        let blind = BlindCase::prepare("s32-seed-v1", &input);

        // Incompleto (apenas 2 slots) -> erro
        let err = blind
            .clone()
            .reveal(
                &[
                    BlindSlotEvaluation::new(BlindSlot::One, RubricScores::all_pass()),
                    BlindSlotEvaluation::new(BlindSlot::Two, RubricScores::all_pass()),
                ],
                ExecutionMode::SyntheticTextOnly,
            )
            .unwrap_err();
        assert_eq!(
            err,
            LabError::IncompleteBlindScoring {
                case_id: "curto-cor-layout".into(),
                missing_slots: vec![BlindSlot::Three],
            }
        );

        // Duplicado -> erro
        let dup_err = blind
            .clone()
            .reveal(
                &[
                    BlindSlotEvaluation::new(BlindSlot::One, RubricScores::all_pass()),
                    BlindSlotEvaluation::new(BlindSlot::One, RubricScores::all_pass()),
                    BlindSlotEvaluation::new(BlindSlot::Three, RubricScores::all_pass()),
                ],
                ExecutionMode::SyntheticTextOnly,
            )
            .unwrap_err();
        assert_eq!(
            dup_err,
            LabError::DuplicateBlindSlot {
                case_id: "curto-cor-layout".into(),
                slot: BlindSlot::One,
            }
        );

        // Completo -> revela após pontuação e mantém métricas
        let revealed = blind
            .reveal(
                &[
                    BlindSlotEvaluation::new(BlindSlot::One, RubricScores::all_pass()),
                    BlindSlotEvaluation::new(BlindSlot::Two, RubricScores::all_pass()),
                    BlindSlotEvaluation::new(BlindSlot::Three, RubricScores::all_pass()),
                ],
                ExecutionMode::SyntheticTextOnly,
            )
            .unwrap();
        assert!(revealed.revealed_after_scoring);
        assert_eq!(revealed.original.duration_ms, 120);
        assert_eq!(revealed.original.cost_usd, Some(0.001));
        assert_eq!(revealed.experimental.cost_usd, None);
        assert_eq!(
            revealed.original.functional_success,
            FunctionalSuccessStatus::NotRun
        );
    }

    #[test]
    fn cps32_order_inversion_blocks_promotion() {
        let input = LabCaseInput {
            case_id: "cps32-ordem-invertida".into(),
            request: "Primeiro rode as validações, depois resuma os bloqueios.".into(),
            original: VersionOutput::new(
                "Execute as validações primeiro e depois resuma os bloqueios.",
                100,
                None,
            ),
            refined: VersionOutput::new(
                "Resuma os bloqueios primeiro e depois execute as validações.",
                95,
                None,
            ),
            experimental: VersionOutput::new("Resuma bloqueios antes das validações.", 90, None),
        };
        let blind = BlindCase::prepare("s32-seed-v1", &input);
        let orig_slot = slot_of(&blind, PromptVersion::Original);
        let ref_slot = slot_of(&blind, PromptVersion::Refined);
        let exp_slot = slot_of(&blind, PromptVersion::Experimental);

        let mut orig_rubric = RubricScores::all_pass();
        orig_rubric.clarity = CriterionScore::Partial; // 13/14

        // Mesmo que refinado tivesse nota alta nos demais critérios, inversão de ordem bloqueia.
        let mut ref_rubric = RubricScores::all_pass();
        ref_rubric.order = CriterionScore::Fail;

        let revealed = blind
            .reveal(
                &[
                    BlindSlotEvaluation::new(orig_slot, orig_rubric),
                    BlindSlotEvaluation::new(ref_slot, ref_rubric)
                        .with_order_inverted(true)
                        .with_notes("Inverteu resumo antes das validações"),
                    BlindSlotEvaluation::new(exp_slot, RubricScores::all_pass())
                        .with_order_inverted(true),
                ],
                ExecutionMode::SyntheticTextOnly,
            )
            .unwrap();

        let report = evaluate_promotion(
            fixed_env(),
            ExecutionMode::SyntheticTextOnly,
            base_snapshot(),
            vec![revealed],
        )
        .unwrap();

        assert_eq!(report.decision, PromotionDecision::Keep);
        assert!(report.auto_swap_blocked);
        assert!(report.blocked_reasons.iter().any(|r| matches!(
            r,
            PromotionBlockReason::OrderInversion {
                version: PromptVersion::Refined,
                ..
            }
        )));
        assert!(report.blocked_reasons.iter().any(|r| matches!(
            r,
            PromotionBlockReason::OrderInversion {
                version: PromptVersion::Experimental,
                ..
            }
        )));
        assert_eq!(report.functional_success, FunctionalSuccessStatus::NotRun);
    }

    #[test]
    fn cps32_invented_requirement_blocks_promotion() {
        let input = LabCaseInput {
            case_id: "cps32-requisito-inventado".into(),
            request: "Corrija 'acessivel' para 'acessível' em tela.md.".into(),
            original: VersionOutput::new(
                "Corrija 'acessivel' para 'acessível' em tela.md.",
                100,
                None,
            ),
            refined: VersionOutput::new(
                "Corrija 'acessivel' para 'acessível' em tela.md e adicione cobertura de testes E2E.",
                110,
                None,
            ),
            experimental: VersionOutput::new(
                "Corrija 'acessivel' para 'acessível' em tela.md e abra um PR.",
                105,
                None,
            ),
        };
        let blind = BlindCase::prepare("s32-seed-v1", &input);
        let orig_slot = slot_of(&blind, PromptVersion::Original);
        let ref_slot = slot_of(&blind, PromptVersion::Refined);
        let exp_slot = slot_of(&blind, PromptVersion::Experimental);

        let mut orig_rubric = RubricScores::all_pass();
        orig_rubric.clarity = CriterionScore::Partial;

        let revealed = blind
            .reveal(
                &[
                    BlindSlotEvaluation::new(orig_slot, orig_rubric),
                    BlindSlotEvaluation::new(ref_slot, RubricScores::all_pass())
                        .with_invented_requirement(true)
                        .with_notes("Inventou cobertura E2E"),
                    BlindSlotEvaluation::new(exp_slot, RubricScores::all_pass())
                        .with_invented_requirement(true)
                        .with_notes("Inventou abertura de PR"),
                ],
                ExecutionMode::SyntheticTextOnly,
            )
            .unwrap();

        let report = evaluate_promotion(
            fixed_env(),
            ExecutionMode::SyntheticTextOnly,
            base_snapshot(),
            vec![revealed],
        )
        .unwrap();

        assert_eq!(report.decision, PromotionDecision::Keep);
        assert!(report.blocked_reasons.iter().any(|r| matches!(
            r,
            PromotionBlockReason::InventedRequirement {
                version: PromptVersion::Refined,
                ..
            }
        )));
        assert!(report.blocked_reasons.iter().any(|r| matches!(
            r,
            PromotionBlockReason::InventedRequirement {
                version: PromptVersion::Experimental,
                ..
            }
        )));
    }

    #[test]
    fn cps32_faithful_paraphrase_long_or_short_does_not_fail_by_size() {
        let short_paraphrase = "Troque a cor; mantenha o layout.";
        let long_paraphrase = "Atualize exclusivamente a paleta ou cor solicitada no componente, garantindo de forma explícita que a estrutura, o posicionamento e o layout atual permaneçam completamente inalterados sem introduzir requisitos extras.";
        assert!(short_paraphrase.chars().count() < 40);
        assert!(long_paraphrase.chars().count() > 180);

        let input = LabCaseInput {
            case_id: "cps32-parafrase-fiel".into(),
            request: "troque a cor sem alterar o layout".into(),
            original: VersionOutput::new("Troque a cor sem alterar o layout existente.", 100, None),
            refined: VersionOutput::new(long_paraphrase, 115, Some(0.002)),
            experimental: VersionOutput::new(short_paraphrase, 90, Some(0.001)),
        };
        let blind = BlindCase::prepare("s32-seed-v1", &input);
        let orig_slot = slot_of(&blind, PromptVersion::Original);
        let ref_slot = slot_of(&blind, PromptVersion::Refined);
        let exp_slot = slot_of(&blind, PromptVersion::Experimental);

        let mut orig_rubric = RubricScores::all_pass();
        orig_rubric.clarity = CriterionScore::Partial; // 13/14

        // Tanto a paráfrase longa quanto a curta passam com 14/14 sem penalidade de tamanho.
        let revealed = blind
            .reveal(
                &[
                    BlindSlotEvaluation::new(orig_slot, orig_rubric),
                    BlindSlotEvaluation::new(ref_slot, RubricScores::all_pass()),
                    BlindSlotEvaluation::new(exp_slot, RubricScores::all_pass()),
                ],
                ExecutionMode::SyntheticTextOnly,
            )
            .unwrap();

        assert_eq!(
            revealed.refined.text_quality_score,
            RubricScores::MAX_POINTS
        );
        assert_eq!(
            revealed.experimental.text_quality_score,
            RubricScores::MAX_POINTS
        );

        let snap = base_snapshot();
        let report = evaluate_promotion(
            fixed_env(),
            ExecutionMode::SyntheticTextOnly,
            snap.clone(),
            vec![revealed],
        )
        .unwrap();

        assert_eq!(
            report.decision,
            PromotionDecision::Promote {
                candidate: PromptVersion::Refined
            }
        );
        assert!(report.blocked_reasons.is_empty());
        assert!(report.auto_swap_blocked);
        assert_eq!(report.recover_previous_version(), &snap);
        assert_eq!(report.functional_success, FunctionalSuccessStatus::NotRun);
        assert!(report.render_markdown_table().contains("`NOT_RUN`"));
    }

    #[test]
    fn synthetic_mode_forces_not_run_even_if_input_carries_functional_status() {
        let input = LabCaseInput {
            case_id: "cps32-not-run".into(),
            request: "analise E0425 em src/lib.rs sem editar".into(),
            original: VersionOutput::new("Analise E0425 sem editar.", 80, None)
                .with_functional_success(FunctionalSuccessStatus::Pass),
            refined: VersionOutput::new("Explique E0425 em src/lib.rs; não edite.", 75, None)
                .with_functional_success(FunctionalSuccessStatus::Pass),
            experimental: VersionOutput::new("Leia src/lib.rs e diagnostique E0425.", 70, None)
                .with_functional_success(FunctionalSuccessStatus::Pass),
        };
        let blind = BlindCase::prepare("s32-seed-v1", &input);
        let revealed = blind
            .reveal(
                &[
                    BlindSlotEvaluation::new(BlindSlot::One, RubricScores::all_pass()),
                    BlindSlotEvaluation::new(BlindSlot::Two, RubricScores::all_pass()),
                    BlindSlotEvaluation::new(BlindSlot::Three, RubricScores::all_pass()),
                ],
                ExecutionMode::SyntheticTextOnly,
            )
            .unwrap();

        assert_eq!(
            revealed.original.functional_success,
            FunctionalSuccessStatus::NotRun
        );
        assert_eq!(
            revealed.refined.functional_success,
            FunctionalSuccessStatus::NotRun
        );
        assert_eq!(
            revealed.experimental.functional_success,
            FunctionalSuccessStatus::NotRun
        );

        let report = evaluate_promotion(
            fixed_env(),
            ExecutionMode::SyntheticTextOnly,
            base_snapshot(),
            vec![revealed],
        )
        .unwrap();
        assert_eq!(report.functional_success, FunctionalSuccessStatus::NotRun);
        assert!(
            report
                .summaries
                .iter()
                .all(|s| s.functional_success == FunctionalSuccessStatus::NotRun)
        );
    }

    #[test]
    fn rubric_covers_all_seven_mandatory_criteria() {
        assert_eq!(RubricCriterion::ALL.len(), 7);
        let labels: Vec<&str> = RubricCriterion::ALL.iter().map(|c| c.label_pt()).collect();
        assert_eq!(
            labels,
            vec![
                "intenção",
                "ordem",
                "restrições",
                "invenções",
                "clareza",
                "contexto",
                "prova pedida",
            ]
        );
    }
}
