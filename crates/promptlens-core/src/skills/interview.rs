//! Registro das decisões de uma conversa com skill. Não chama a rede: a IA só acrescenta perguntas,
//! nunca muda uma resposta da pessoa. O JSON é o mesmo contrato do Android.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::catalog::SkillRef;
use super::protocol::SkillReply;
use super::{DecodeError, versioned};

/// Versão do JSON da entrevista.
pub const INTERVIEW_SCHEMA_VERSION: u32 = 1;
/// Limite de decisões por entrevista.
pub const MAX_DECISIONS: usize = 40;
/// Quantidade padrão de perguntas novas por ciclo (S12).
pub const DEFAULT_CYCLE_LIMIT: u32 = 5;

/// Dimensão avaliada no pedido (S12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DimensionId {
    Objetivo,
    Atores,
    Dados,
    Permissoes,
    Falhas,
    Sucesso,
}

impl DimensionId {
    pub const ALL: [Self; 6] = [
        Self::Objetivo,
        Self::Atores,
        Self::Dados,
        Self::Permissoes,
        Self::Falhas,
        Self::Sucesso,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            Self::Objetivo => "objetivo",
            Self::Atores => "atores",
            Self::Dados => "dados",
            Self::Permissoes => "permissoes",
            Self::Falhas => "falhas",
            Self::Sucesso => "sucesso",
        }
    }

    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "objetivo" => Some(Self::Objetivo),
            "atores" => Some(Self::Atores),
            "dados" => Some(Self::Dados),
            "permissoes" => Some(Self::Permissoes),
            "falhas" => Some(Self::Falhas),
            "sucesso" => Some(Self::Sucesso),
            _ => None,
        }
    }
}

/// Classificação de uma dimensão do pedido (S12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DimensionState {
    Clara,
    Parcial,
    Ausente,
}

impl DimensionState {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Clara => "clara",
            Self::Parcial => "parcial",
            Self::Ausente => "ausente",
        }
    }

    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "clara" => Some(Self::Clara),
            "parcial" => Some(Self::Parcial),
            "ausente" => Some(Self::Ausente),
            _ => None,
        }
    }
}

/// Avaliação de uma dimensão do pedido. Citação só vale se existir literalmente no pedido ou em uma resposta.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DimensionAssessment {
    pub id: DimensionId,
    pub state: DimensionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
}

impl fmt::Debug for DimensionAssessment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DimensionAssessment")
            .field("id", &self.id)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// Controle de ciclo de perguntas novas (S12). Ao atingir `limit`, só uma nova rodada explícita continua.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterviewCycle {
    pub asked: u32,
    pub limit: u32,
}

impl Default for InterviewCycle {
    fn default() -> Self {
        Self {
            asked: 0,
            limit: DEFAULT_CYCLE_LIMIT,
        }
    }
}

impl InterviewCycle {
    pub fn reached_limit(self) -> bool {
        self.limit > 0 && self.asked >= self.limit
    }
}

/// Parecer sobre uma ideia (S11). `recommendation` é do modelo; `verdict` é sempre escolha da pessoa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssessmentVerdict {
    Avancar,
    Experimentar,
    Adiar,
    Encerrar,
}

impl AssessmentVerdict {
    pub const ALL: [Self; 4] = [
        Self::Avancar,
        Self::Experimentar,
        Self::Adiar,
        Self::Encerrar,
    ];

    pub fn wire(self) -> &'static str {
        match self {
            Self::Avancar => "avancar",
            Self::Experimentar => "experimentar",
            Self::Adiar => "adiar",
            Self::Encerrar => "encerrar",
        }
    }

    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "avancar" => Some(Self::Avancar),
            "experimentar" => Some(Self::Experimentar),
            "adiar" => Some(Self::Adiar),
            "encerrar" => Some(Self::Encerrar),
            _ => None,
        }
    }
}

/// Fato com fonte autorizada na avaliação de ideia (S11).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssessmentFact {
    pub text: String,
    pub source: String,
}

impl fmt::Debug for AssessmentFact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AssessmentFact(..)")
    }
}

/// Experimento pequeno sugerido quando falta evidência de demanda (S11).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssessmentExperiment {
    pub action: String,
    pub abandon: String,
}

impl fmt::Debug for AssessmentExperiment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AssessmentExperiment(..)")
    }
}

/// Avaliação de uma ideia antes de gerar um plano (S11).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdeaAssessment {
    #[serde(default)]
    pub facts: Vec<AssessmentFact>,
    #[serde(default)]
    pub assumptions: Vec<String>,
    #[serde(default)]
    pub gaps: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub experiment: Option<AssessmentExperiment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommendation: Option<AssessmentVerdict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<AssessmentVerdict>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub based_on: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec_session_id: Option<String>,
}

impl fmt::Debug for IdeaAssessment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IdeaAssessment")
            .field("facts", &self.facts.len())
            .field("assumptions", &self.assumptions.len())
            .field("gaps", &self.gaps.len())
            .field("recommendation", &self.recommendation)
            .field("verdict", &self.verdict)
            .field("based_on", &self.based_on)
            .finish_non_exhaustive()
    }
}

fn dedup_vec<T: PartialEq>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for item in items {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn clean_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

impl IdeaAssessment {
    /// Todo fato sem fonte autorizada vira suposição.
    pub fn normalized(&self) -> Self {
        let mut valid_facts = Vec::new();
        let mut extra_assumptions = Vec::new();
        for f in &self.facts {
            let text = f.text.trim();
            let source = f.source.trim();
            if text.is_empty() {
                continue;
            }
            if source.is_empty() {
                extra_assumptions.push(text.to_string());
            } else {
                valid_facts.push(AssessmentFact {
                    text: text.to_string(),
                    source: source.to_string(),
                });
            }
        }
        let clean_assumptions = dedup_vec(
            self.assumptions
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .chain(extra_assumptions),
        );
        let clean_gaps = dedup_vec(
            self.gaps
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        );
        let clean_experiment = self.experiment.as_ref().and_then(|e| {
            let action = e.action.trim();
            let abandon = e.abandon.trim();
            if action.is_empty() && abandon.is_empty() {
                None
            } else {
                Some(AssessmentExperiment {
                    action: action.to_string(),
                    abandon: abandon.to_string(),
                })
            }
        });
        Self {
            facts: dedup_vec(valid_facts),
            assumptions: clean_assumptions,
            gaps: clean_gaps,
            experiment: clean_experiment,
            recommendation: self.recommendation,
            verdict: self.verdict,
            reason: clean_opt(self.reason.as_deref()),
            based_on: self.based_on,
            spec_session_id: clean_opt(self.spec_session_id.as_deref()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.facts.is_empty()
            && self.assumptions.is_empty()
            && self.gaps.is_empty()
            && self.experiment.is_none()
            && self.recommendation.is_none()
            && self.verdict.is_none()
            && self.reason.is_none()
            && self.spec_session_id.is_none()
    }
}

/// Tipo de achado na revisão de qualidade do pedido (S13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingKind {
    Ausencia,
    Ambiguidade,
    Contradicao,
}

impl FindingKind {
    pub const ALL: [Self; 3] = [Self::Ausencia, Self::Ambiguidade, Self::Contradicao];

    pub fn wire(self) -> &'static str {
        match self {
            Self::Ausencia => "ausencia",
            Self::Ambiguidade => "ambiguidade",
            Self::Contradicao => "contradicao",
        }
    }

    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "ausencia" => Some(Self::Ausencia),
            "ambiguidade" => Some(Self::Ambiguidade),
            "contradicao" => Some(Self::Contradicao),
            _ => None,
        }
    }
}

/// Estado de um achado de qualidade (S13). `Inaplicavel` exige justificativa em `note`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingStatus {
    #[default]
    Pendente,
    Corrigido,
    Inaplicavel,
}

impl FindingStatus {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Pendente => "pendente",
            Self::Corrigido => "corrigido",
            Self::Inaplicavel => "inaplicavel",
        }
    }

    pub fn from_wire(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "pendente" => Some(Self::Pendente),
            "corrigido" => Some(Self::Corrigido),
            "inaplicavel" => Some(Self::Inaplicavel),
            _ => None,
        }
    }
}

/// Um achado da revisão de qualidade do pedido (S13).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityFinding {
    pub id: String,
    pub kind: FindingKind,
    #[serde(default)]
    pub domain: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub status: FindingStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl fmt::Debug for QualityFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QualityFinding")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// Diagnóstico de um bug (S14): separa evidências, hipótese, hipótese rival e instruções de coleta.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BugDiagnosis {
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hypothesis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rival: Option<String>,
    #[serde(default)]
    pub certain: bool,
    #[serde(default)]
    pub collect: Vec<String>,
}

impl fmt::Debug for BugDiagnosis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BugDiagnosis")
            .field("evidence", &self.evidence.len())
            .field("certain", &self.certain)
            .field("collect", &self.collect.len())
            .finish_non_exhaustive()
    }
}

impl BugDiagnosis {
    pub fn is_empty(&self) -> bool {
        self.evidence.is_empty()
            && self
                .hypothesis
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
            && self.rival.as_deref().is_none_or(|s| s.trim().is_empty())
            && self.collect.is_empty()
    }
}

/// Prova de teste antes ou depois da correção (S14).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegressionProof {
    pub config: String,
    pub result: String,
}

impl fmt::Debug for RegressionProof {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RegressionProof(..)")
    }
}

impl RegressionProof {
    pub fn is_fail(&self) -> bool {
        matches!(
            self.result.trim().to_lowercase().as_str(),
            "fail" | "failed" | "falhou" | "falha"
        )
    }

    pub fn is_pass(&self) -> bool {
        matches!(
            self.result.trim().to_lowercase().as_str(),
            "pass" | "passed" | "passou" | "ok"
        )
    }
}

/// Campos editáveis do relato de bug informados pela pessoa (S14).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct BugReport {
    pub version: Option<String>,
    pub environment: Option<String>,
    pub steps: Option<String>,
    pub expected: Option<String>,
    pub observed: Option<String>,
    pub frequency: Option<String>,
}

/// Investigação de bug (S14). Sem passos e observado, só coleta e causa incerta; correção exige `approved`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BugInvestigation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequency: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnosis: Option<BugDiagnosis>,
    #[serde(default)]
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<RegressionProof>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<RegressionProof>,
}

impl fmt::Debug for BugInvestigation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BugInvestigation")
            .field("has_reproduction", &self.has_reproduction())
            .field("approved", &self.approved)
            .field("regression_proven", &self.regression_proven())
            .finish_non_exhaustive()
    }
}

impl BugInvestigation {
    pub fn has_reproduction(&self) -> bool {
        self.steps.as_deref().is_some_and(|s| !s.trim().is_empty())
            && self
                .observed
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }

    /// Só há o que aprovar com reprodução e um diagnóstico na tela.
    pub fn can_approve(&self) -> bool {
        self.has_reproduction() && self.diagnosis.is_some()
    }

    /// Regressão comprovada só com antes e depois na mesma configuração, falhou antes e passou depois.
    pub fn regression_proven(&self) -> bool {
        let (Some(before), Some(after)) = (&self.before, &self.after) else {
            return false;
        };
        let b_cfg = before.config.trim();
        let a_cfg = after.config.trim();
        !b_cfg.is_empty()
            && b_cfg.to_lowercase() == a_cfg.to_lowercase()
            && before.is_fail()
            && after.is_pass()
    }

    pub fn normalized(&self) -> Self {
        let clean_steps = clean_opt(self.steps.as_deref());
        let clean_observed = clean_opt(self.observed.as_deref());
        let repro = clean_steps.is_some() && clean_observed.is_some();
        let clean_diagnosis = self
            .diagnosis
            .as_ref()
            .map(|d| {
                let ev = dedup_vec(
                    d.evidence
                        .iter()
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                );
                let col = dedup_vec(
                    d.collect
                        .iter()
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                );
                if !repro {
                    BugDiagnosis {
                        evidence: ev,
                        hypothesis: None,
                        rival: None,
                        certain: false,
                        collect: col,
                    }
                } else {
                    BugDiagnosis {
                        certain: d.certain && !ev.is_empty(),
                        evidence: ev,
                        hypothesis: clean_opt(d.hypothesis.as_deref()),
                        rival: clean_opt(d.rival.as_deref()),
                        collect: col,
                    }
                }
            })
            .filter(|d| !d.is_empty());
        let clean_proof = |p: Option<&RegressionProof>| {
            p.and_then(|p| {
                let config = p.config.trim();
                let result = p.result.trim();
                if config.is_empty() && result.is_empty() {
                    None
                } else {
                    Some(RegressionProof {
                        config: config.to_string(),
                        result: result.to_string(),
                    })
                }
            })
        };
        let has_diag = clean_diagnosis.is_some();
        Self {
            version: clean_opt(self.version.as_deref()),
            environment: clean_opt(self.environment.as_deref()),
            steps: clean_steps,
            expected: clean_opt(self.expected.as_deref()),
            observed: clean_observed,
            frequency: clean_opt(self.frequency.as_deref()),
            diagnosis: clean_diagnosis,
            approved: self.approved && repro && has_diag,
            before: clean_proof(self.before.as_ref()),
            after: clean_proof(self.after.as_ref()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.version.is_none()
            && self.environment.is_none()
            && self.steps.is_none()
            && self.expected.is_none()
            && self.observed.is_none()
            && self.frequency.is_none()
            && self.diagnosis.is_none()
            && !self.approved
            && self.before.is_none()
            && self.after.is_none()
    }
}

/// Situação da entrevista.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterviewStatus {
    Active,
    Paused,
    Done,
}

/// `Review`: já tem resposta, mas uma decisão da qual depende mudou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DecisionStatus {
    #[default]
    Pending,
    Decided,
    Review,
}

/// Uma alternativa oferecida.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct DecisionOption {
    pub title: String,
    pub detail: String,
}

impl fmt::Debug for DecisionOption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DecisionOption(..)")
    }
}

/// Uma pergunta e o que a pessoa decidiu sobre ela.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "WireDecision", into = "WireDecision")]
pub struct Decision {
    pub id: String,
    pub question: String,
    /// Por que a pergunta importa ou, no Grill Me, o contraexemplo.
    pub context: String,
    pub recommendation: Option<String>,
    pub why: Option<String>,
    pub options: Vec<DecisionOption>,
    pub answer: Option<String>,
    pub reason: Option<String>,
    pub status: DecisionStatus,
    /// A pessoa escolheu deixar em aberto.
    pub skipped: bool,
    pub revision: u32,
    pub depends_on: Vec<String>,
    /// Skill que levantou a decisão.
    pub skill_id: Option<String>,
    /// Impacto da lacuna na solução, de 1 (menor) a 3 (maior).
    pub impact: Option<u8>,
}

/// Sem os textos: são conteúdo da conversa.
impl fmt::Debug for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Decision")
            .field("id", &self.id)
            .field("status", &self.status)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl Decision {
    /// Alternativas que a pessoa não escolheu. Continuam no registro.
    pub fn discarded(&self) -> impl Iterator<Item = &DecisionOption> {
        self.options
            .iter()
            .filter(|o| self.answer.as_ref().is_some_and(|a| *a != o.title))
    }
}

/// Texto produzido por Planejar ou Revisar. `based_on` é a revisão das decisões usadas nele.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub message_id: String,
    pub skill_id: String,
    pub based_on: u32,
    /// Edição da pessoa; vence o texto da IA.
    pub edited: Option<String>,
}

impl fmt::Debug for Proposal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proposal")
            .field("based_on", &self.based_on)
            .finish_non_exhaustive()
    }
}

/// Estado completo da entrevista, guardado junto da conversa.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WireInterview", into = "WireInterview")]
pub struct Interview {
    pub skill: SkillRef,
    pub goal: String,
    pub status: InterviewStatus,
    pub decisions: Vec<Decision>,
    /// Pergunta na tela. `None` enquanto a próxima não chega.
    pub current_id: Option<String>,
    /// A IA avisou que não há lacuna crítica sem resposta.
    pub exhausted: bool,
    /// Cresce a cada resposta da pessoa.
    pub revision: u32,
    /// Cresce quando a pessoa troca a versão do roteiro, independente de `revision`.
    pub script_revision: u32,
    pub proposal: Option<Proposal>,
    pub dimensions: Vec<DimensionAssessment>,
    pub cycle: Option<InterviewCycle>,
    pub assessment: Option<IdeaAssessment>,
    pub findings: Vec<QualityFinding>,
    pub bug: Option<BugInvestigation>,
    /// Ids selecionados para a próxima reavaliação seletiva (S13). Não é gravado em disco.
    pub reevaluate_ids: Vec<String>,
}

impl fmt::Debug for Interview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Interview")
            .field("skill", &self.skill)
            .field("status", &self.status)
            .field("decisions", &self.decisions)
            .field("current_id", &self.current_id)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

impl Interview {
    /// Entrevista vazia.
    pub fn new(skill: SkillRef, goal: impl Into<String>) -> Self {
        Self {
            skill,
            goal: goal.into(),
            status: InterviewStatus::Active,
            decisions: Vec::new(),
            current_id: None,
            exhausted: false,
            revision: 0,
            script_revision: 0,
            proposal: None,
            dimensions: Vec::new(),
            cycle: None,
            assessment: None,
            findings: Vec::new(),
            bug: None,
            reevaluate_ids: Vec::new(),
        }
    }

    /// Lê o JSON guardado. Versão futura é recusada: não grave por cima do original.
    pub fn from_json(text: &str) -> Result<Self, DecodeError> {
        serde_json::from_value(versioned(text, INTERVIEW_SCHEMA_VERSION)?)
            .map_err(|_| DecodeError::Invalid)
    }

    /// JSON versionado.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    /// Decisão com este id.
    pub fn decision(&self, id: &str) -> Option<&Decision> {
        self.decisions.iter().find(|d| d.id == id)
    }

    /// Pergunta na tela.
    pub fn current(&self) -> Option<&Decision> {
        self.decision(self.current_id.as_deref()?)
    }

    /// Decisões fechadas.
    pub fn decided(&self) -> impl Iterator<Item = &Decision> {
        self.decisions
            .iter()
            .filter(|d| d.status == DecisionStatus::Decided)
    }

    /// Pendentes e em revisão.
    pub fn open(&self) -> impl Iterator<Item = &Decision> {
        self.decisions
            .iter()
            .filter(|d| d.status != DecisionStatus::Decided)
    }

    /// Achados de qualidade pendentes (S13).
    pub fn pending_findings(&self) -> impl Iterator<Item = &QualityFinding> {
        self.findings
            .iter()
            .filter(|f| f.status == FindingStatus::Pendente)
    }

    /// Registra o parecer escolhido pela pessoa (S11). Decisão vazia mantém a revisão intacta.
    pub fn record_verdict(&mut self, verdict: Option<AssessmentVerdict>, reason: Option<&str>) {
        let mut current = self.assessment.clone().unwrap_or(IdeaAssessment {
            based_on: self.revision,
            ..IdeaAssessment::default()
        });
        let clean_reason = clean_opt(reason);
        match verdict {
            None => {
                current.verdict = None;
                if clean_reason.is_some() {
                    current.reason = clean_reason;
                }
                self.assessment = Some(current.normalized());
            }
            Some(v) => {
                current.verdict = Some(v);
                current.reason = clean_reason;
                current.based_on = self.revision;
                self.assessment = Some(current.normalized());
                self.revision += 1;
            }
        }
    }

    /// Vincula a sessão de especificação aberta a partir de um parecer `avancar` (S11).
    pub fn link_spec_session(&mut self, spec_session_id: &str) -> bool {
        let Some(assessment) = &mut self.assessment else {
            return false;
        };
        if assessment.verdict != Some(AssessmentVerdict::Avancar) {
            return false;
        }
        let Some(clean_id) = clean_opt(Some(spec_session_id)) else {
            return false;
        };
        assessment.spec_session_id = Some(clean_id);
        true
    }

    /// Aplica uma correção aceita pela pessoa após ver a diferença e marca o achado como corrigido (S13).
    pub fn fix_finding(
        &mut self,
        finding_id: &str,
        updated_goal: &str,
        note: Option<&str>,
    ) -> bool {
        let Some(clean_goal) = clean_opt(Some(updated_goal)) else {
            return false;
        };
        let Some(finding) = self.findings.iter_mut().find(|f| f.id == finding_id) else {
            return false;
        };
        let clean_note = clean_opt(note);
        finding.status = FindingStatus::Corrigido;
        if clean_note.is_some() {
            finding.note = clean_note;
        }
        self.goal = clean_goal;
        self.revision += 1;
        true
    }

    /// Marca um achado como inaplicável (S13). Exige motivo não vazio.
    pub fn mark_finding_inapplicable(&mut self, finding_id: &str, note: &str) -> bool {
        let Some(clean_note) = clean_opt(Some(note)) else {
            return false;
        };
        let Some(finding) = self.findings.iter_mut().find(|f| f.id == finding_id) else {
            return false;
        };
        finding.status = FindingStatus::Inaplicavel;
        finding.note = Some(clean_note);
        self.revision += 1;
        true
    }

    /// Mantém um achado explicitamente pendente (S13).
    pub fn keep_finding_pending(&mut self, finding_id: &str) -> bool {
        let Some(finding) = self.findings.iter_mut().find(|f| f.id == finding_id) else {
            return false;
        };
        finding.status = FindingStatus::Pendente;
        finding.note = None;
        self.revision += 1;
        true
    }

    /// Achados afetados para reavaliação seletiva (S13).
    pub fn affected_findings(&self, ids: Option<&[String]>) -> Vec<&QualityFinding> {
        if let Some(ids) = ids.filter(|slice| !slice.is_empty()) {
            self.findings
                .iter()
                .filter(|f| ids.iter().any(|id| id == &f.id))
                .collect()
        } else {
            self.pending_findings().collect()
        }
    }

    /// Prepara o conjunto exato de achados que será enviado na próxima reavaliação (S13).
    pub fn prepare_reevaluation(&mut self, ids: Option<&[String]>) {
        self.reevaluate_ids = self
            .affected_findings(ids)
            .into_iter()
            .map(|f| f.id.clone())
            .collect();
    }

    /// Atualiza os campos do relato de bug informados pela pessoa (S14).
    /// Mudar o relato derruba a aprovação anterior.
    pub fn update_bug_report(&mut self, report: BugReport) -> bool {
        let current = self.bug.clone().unwrap_or_default().normalized();
        let updated = BugInvestigation {
            version: report.version,
            environment: report.environment,
            steps: report.steps,
            expected: report.expected,
            observed: report.observed,
            frequency: report.frequency,
            ..current.clone()
        }
        .normalized();
        if updated == current {
            return false;
        }
        // A aprovação valia para o relato anterior: mudou o relato, a pessoa decide de novo.
        let mut next = updated;
        next.approved = false;
        self.bug = (!next.is_empty()).then_some(next);
        self.revision += 1;
        true
    }

    /// Aprova ou recusa explicitamente o diagnóstico antes da proposta de correção (S14).
    pub fn approve_bug_diagnosis(&mut self, approved: bool) -> bool {
        let Some(current) = self.bug.clone() else {
            return false;
        };
        if approved && !current.normalized().can_approve() {
            return false;
        }
        let mut next = current;
        next.approved = approved;
        let next = next.normalized();
        self.bug = (!next.is_empty()).then_some(next);
        if !approved {
            self.status = InterviewStatus::Done;
        }
        self.revision += 1;
        true
    }

    /// Registra prova de teste anterior ou posterior (S14). Regressão só é comprovada com ambas na mesma config.
    pub fn record_bug_proof(
        &mut self,
        before: Option<RegressionProof>,
        after: Option<RegressionProof>,
    ) {
        let mut current = self.bug.clone().unwrap_or_default();
        current.before = before;
        current.after = after;
        let next = current.normalized();
        self.bug = (!next.is_empty()).then_some(next);
        self.revision += 1;
    }

    /// Perguntas pendentes ordenadas do maior impacto para o menor (S12).
    pub fn pending_by_impact(&self) -> Vec<&Decision> {
        let mut pending: Vec<&Decision> = self
            .decisions
            .iter()
            .filter(|d| d.status == DecisionStatus::Pending)
            .collect();
        pending.sort_by_key(|a| std::cmp::Reverse(a.impact.unwrap_or(0)));
        pending
    }

    /// Atualiza a referência do roteiro (S8) e soma 1 na revisão do roteiro, sem mexer na revisão das respostas.
    pub fn use_skill(&mut self, skill: SkillRef) {
        self.skill = skill;
        self.script_revision = self.script_revision.saturating_add(1);
    }

    /// Inicia uma nova rodada de perguntas por toque explícito da pessoa (S12).
    pub fn start_new_round(&mut self) {
        let limit = self.cycle.map_or(DEFAULT_CYCLE_LIMIT, |c| c.limit);
        self.cycle = Some(InterviewCycle { asked: 0, limit });
        self.exhausted = false;
    }

    /// A proposta foi escrita antes da última mudança.
    pub fn proposal_stale(&self) -> bool {
        self.proposal
            .as_ref()
            .is_some_and(|p| p.based_on != self.revision)
    }

    /// Registra a resposta. Se ela mudou, o que dependia da anterior volta para revisão.
    /// Falso se o id não existe ou a resposta é vazia.
    pub fn answer(&mut self, id: &str, answer: &str, reason: Option<&str>) -> bool {
        let text = answer.trim();
        let Some(old) = self.decision(id) else {
            return false;
        };
        if text.is_empty() {
            return false;
        }
        let affected = match &old.answer {
            Some(previous) if previous != text => self.dependents_of(id),
            _ => HashSet::new(),
        };
        for d in &mut self.decisions {
            if d.id == id {
                d.answer = Some(text.to_string());
                d.reason = reason
                    .map(str::trim)
                    .filter(|r| !r.is_empty())
                    .map(str::to_string);
                d.status = DecisionStatus::Decided;
                d.skipped = false;
                d.revision += 1;
            } else if affected.contains(&d.id) && d.status == DecisionStatus::Decided {
                d.status = DecisionStatus::Review;
            }
        }
        if self.current_id.as_deref() == Some(id) {
            self.current_id = None;
        }
        self.revision += 1;
        self.exhausted &= affected.is_empty();
        true
    }

    /// Confirma, sem mudar, uma resposta que estava em revisão.
    pub fn keep(&mut self, id: &str) -> bool {
        let Some(d) = self
            .decision(id)
            .filter(|d| d.status == DecisionStatus::Review)
        else {
            return false;
        };
        let (answer, reason) = (d.answer.clone().unwrap_or_default(), d.reason.clone());
        self.answer(id, &answer, reason.as_deref())
    }

    /// Deixa em aberto por escolha da pessoa.
    pub fn skip(&mut self, id: &str) -> bool {
        let Some(d) = self.decisions.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        if d.status == DecisionStatus::Pending {
            d.skipped = true;
        }
        if self.current_id.as_deref() == Some(id) {
            self.current_id = None;
        }
        self.revision += 1;
        true
    }

    /// Volta a uma decisão anterior para corrigir.
    pub fn revisit(&mut self, id: &str) -> bool {
        let found = self.decision(id).is_some();
        if found {
            self.current_id = Some(id.to_string());
        }
        found
    }

    /// Põe na tela a primeira decisão em revisão, se houver.
    pub fn show_review(&mut self) -> bool {
        let review = self
            .decisions
            .iter()
            .find(|d| d.status == DecisionStatus::Review);
        let Some(id) = review.map(|d| d.id.clone()) else {
            return false;
        };
        self.current_id = Some(id);
        true
    }

    /// Troca a skill levando as decisões já tomadas.
    pub fn switch_skill(&mut self, skill: SkillRef) {
        self.skill = skill;
        self.status = InterviewStatus::Active;
        self.current_id = None;
        self.exhausted = false;
        self.cycle = None;
    }

    /// Volta ao estado anterior à última resposta. A revisão continua crescendo.
    pub(super) fn restore(&mut self, previous: Interview) {
        let revision = self.revision + 1;
        self.decisions = previous.decisions;
        self.current_id = previous.current_id;
        self.exhausted = previous.exhausted;
        // Proposta feita com as decisões restauradas volta a valer.
        if let Some(p) = &mut self.proposal
            && p.based_on == previous.revision
        {
            p.based_on = revision;
        }
        self.revision = revision;
    }

    /// Todas as decisões que dependem de `id`, direta ou indiretamente.
    pub fn dependents_of(&self, id: &str) -> HashSet<String> {
        let mut found: HashSet<String> = HashSet::new();
        let mut frontier = HashSet::from([id.to_string()]);
        while !frontier.is_empty() {
            frontier = self
                .decisions
                .iter()
                .filter(|d| d.id != id && !found.contains(&d.id))
                .filter(|d| d.depends_on.iter().any(|t| frontier.contains(t)))
                .map(|d| d.id.clone())
                .collect();
            found.extend(frontier.iter().cloned());
        }
        found
    }

    /// Acrescenta o que a IA perguntou. Decisões já respondidas ficam como a pessoa deixou.
    pub fn merge(&mut self, reply: &SkillReply) {
        // resolved só retira pergunta pendente, nunca respondida nem adiada pela pessoa.
        let mut removed_ids: HashSet<String> = HashSet::new();
        for id in &reply.resolved {
            if self.decision(id).is_some_and(|d| {
                d.status == DecisionStatus::Pending && d.answer.is_none() && !d.skipped
            }) {
                removed_ids.insert(id.clone());
            }
        }
        if !removed_ids.is_empty() {
            self.decisions.retain(|d| !removed_ids.contains(&d.id));
            for d in &mut self.decisions {
                d.depends_on.retain(|dep| !removed_ids.contains(dep));
            }
        }

        let round: Vec<&Decision> = reply
            .gaps
            .iter()
            .chain(reply.next.as_ref())
            .filter(|d| {
                !removed_ids.contains(&d.id)
                    && self
                        .decision(&d.id)
                        .is_none_or(|k| k.status != DecisionStatus::Decided)
            })
            .collect();
        for incoming in &round {
            if let Some(known) = self.decisions.iter_mut().find(|d| d.id == incoming.id) {
                known.question.clone_from(&incoming.question);
                if !incoming.context.is_empty() {
                    known.context.clone_from(&incoming.context);
                }
                if incoming.recommendation.is_some() {
                    known.recommendation.clone_from(&incoming.recommendation);
                }
                if incoming.why.is_some() {
                    known.why.clone_from(&incoming.why);
                }
                if !incoming.options.is_empty() {
                    known.options.clone_from(&incoming.options);
                }
                if incoming.impact.is_some() {
                    known.impact = incoming.impact;
                }
            } else if self.decisions.len() < MAX_DECISIONS {
                self.decisions.push(Decision {
                    depends_on: Vec::new(),
                    skill_id: Some(self.skill.id.clone()),
                    ..(*incoming).clone()
                });
            }
        }
        // As ligações entram depois de todas as perguntas da rodada: a ordem do JSON não importa.
        for incoming in &round {
            for target in &incoming.depends_on {
                if *target == incoming.id
                    || self.decision(target).is_none()
                    || self.depends_on(target, &incoming.id)
                {
                    continue;
                }
                if let Some(d) = self.decisions.iter_mut().find(|d| d.id == incoming.id)
                    && !d.depends_on.contains(target)
                {
                    d.depends_on.push(target.clone());
                }
            }
        }

        // conflicts leva decisão respondida para revisão, sem nunca alterar a resposta da pessoa.
        let mut first_conflict: Option<String> = None;
        for id in &reply.conflicts {
            if let Some(d) = self
                .decisions
                .iter_mut()
                .find(|d| d.id == *id && d.status == DecisionStatus::Decided)
            {
                d.status = DecisionStatus::Review;
                if first_conflict.is_none() {
                    first_conflict = Some(id.clone());
                }
            }
        }

        self.merge_dimensions(&reply.dimensions);
        self.merge_assessment(reply.assessment.as_ref());
        self.merge_findings(&reply.findings, &reply.resolved);
        self.merge_bug(reply.bug.as_ref());
        self.reevaluate_ids.clear();

        let current_cycle = self.cycle.unwrap_or_default();
        let candidate_next = reply
            .next
            .as_ref()
            .map(|n| n.id.as_str())
            .filter(|id| {
                !removed_ids.contains(*id)
                    && self
                        .decision(id)
                        .is_some_and(|d| d.status != DecisionStatus::Decided)
            })
            .map(str::to_string);

        if let Some(conflict) = first_conflict {
            self.current_id = Some(conflict);
            self.exhausted = false;
        } else if candidate_next.is_some() && current_cycle.reached_limit() {
            // A última resposta da rodada ainda é avaliada, mas a pergunta nova espera Nova rodada.
            self.current_id = None;
            self.cycle = Some(current_cycle);
            self.exhausted = false;
        } else if let Some(next_id) = candidate_next {
            let is_new_in_cycle = self.current_id.as_deref() != Some(next_id.as_str());
            self.cycle = Some(if is_new_in_cycle {
                InterviewCycle {
                    asked: current_cycle.asked.saturating_add(1),
                    limit: current_cycle.limit,
                }
            } else {
                current_cycle
            });
            self.current_id = Some(next_id);
            self.exhausted = false;
        } else {
            self.current_id = None;
            self.exhausted = reply.done
                && !self
                    .decisions
                    .iter()
                    .any(|d| d.status == DecisionStatus::Review);
        }
    }

    fn merge_dimensions(&mut self, incoming: &[DimensionAssessment]) {
        if incoming.is_empty() {
            return;
        }
        let mut sources: Vec<&str> = Vec::with_capacity(1 + self.decisions.len());
        sources.push(&self.goal);
        for d in &self.decisions {
            if let Some(answer) = &d.answer {
                sources.push(answer);
            }
        }
        let mut by_id: std::collections::HashMap<DimensionId, DimensionAssessment> =
            self.dimensions.iter().cloned().map(|d| (d.id, d)).collect();
        for item in incoming {
            let quote = item
                .quote
                .as_deref()
                .map(str::trim)
                .filter(|q| !q.is_empty() && sources.iter().any(|src| src.contains(q)))
                .map(str::to_string);
            let state = if quote.is_none() && item.state == DimensionState::Clara {
                DimensionState::Parcial
            } else {
                item.state
            };
            by_id.insert(
                item.id,
                DimensionAssessment {
                    id: item.id,
                    state,
                    quote,
                },
            );
        }
        self.dimensions = DimensionId::ALL
            .into_iter()
            .filter_map(|id| by_id.remove(&id))
            .collect();
    }

    /// Mescla avaliação vinda do modelo (S11): recomendação nunca vira veredito e escolha da pessoa é preservada.
    fn merge_assessment(&mut self, incoming: Option<&IdeaAssessment>) {
        let Some(incoming) = incoming else {
            return;
        };
        let clean = incoming.normalized();
        if clean.is_empty() {
            return;
        }
        let prev = self.assessment.as_ref();
        let merged = IdeaAssessment {
            facts: if clean.facts.is_empty() {
                prev.map(|p| p.facts.clone()).unwrap_or_default()
            } else {
                clean.facts
            },
            assumptions: if clean.assumptions.is_empty() {
                prev.map(|p| p.assumptions.clone()).unwrap_or_default()
            } else {
                clean.assumptions
            },
            gaps: if clean.gaps.is_empty() {
                prev.map(|p| p.gaps.clone()).unwrap_or_default()
            } else {
                clean.gaps
            },
            experiment: clean
                .experiment
                .or_else(|| prev.and_then(|p| p.experiment.clone())),
            recommendation: clean
                .recommendation
                .or_else(|| prev.and_then(|p| p.recommendation)),
            verdict: prev.and_then(|p| p.verdict),
            reason: prev.and_then(|p| p.reason.clone()),
            based_on: self.revision,
            spec_session_id: prev.and_then(|p| p.spec_session_id.clone()),
        }
        .normalized();
        self.assessment = (!merged.is_empty()).then_some(merged);
    }

    /// Mescla achados de qualidade (S13):
    /// - `quote` precisa existir literalmente no pedido ou em uma resposta (exceto em `ausencia`);
    /// - achados marcados como `inaplicavel` ou `corrigido` pela pessoa nunca são reabertos pelo modelo;
    /// - em reavaliação seletiva, o que não foi enviado não muda, mesmo que a IA responda sobre ele.
    fn merge_findings(&mut self, incoming: &[QualityFinding], resolved: &[String]) {
        if incoming.is_empty() && resolved.is_empty() {
            return;
        }
        let mut sources: Vec<&str> = Vec::with_capacity(1 + self.decisions.len());
        sources.push(&self.goal);
        for d in &self.decisions {
            if let Some(answer) = &d.answer {
                sources.push(answer);
            }
        }
        let in_scope = |id: &str| {
            self.reevaluate_ids.is_empty() || self.reevaluate_ids.iter().any(|x| x == id)
        };
        let resolved_set: HashSet<&str> = resolved
            .iter()
            .map(String::as_str)
            .filter(|id| in_scope(id))
            .collect();
        for f in &mut self.findings {
            if resolved_set.contains(f.id.as_str()) && f.status == FindingStatus::Pendente {
                f.status = FindingStatus::Corrigido;
            }
        }
        for item in incoming.iter().filter(|f| in_scope(&f.id)) {
            let raw_quote = item
                .quote
                .as_deref()
                .map(str::trim)
                .filter(|q| !q.is_empty());
            let literal_quote = raw_quote
                .filter(|q| sources.iter().any(|src| src.contains(q)))
                .map(str::to_string);
            if item.kind != FindingKind::Ausencia && literal_quote.is_none() {
                continue;
            }
            if resolved_set.contains(item.id.as_str()) {
                continue;
            }
            if let Some(existing) = self.findings.iter_mut().find(|f| f.id == item.id) {
                if existing.status != FindingStatus::Pendente {
                    continue;
                }
                existing.kind = item.kind;
                existing.domain.clone_from(&item.domain);
                existing.quote = literal_quote;
                existing.why.clone_from(&item.why);
                existing.question.clone_from(&item.question);
            } else {
                self.findings.push(QualityFinding {
                    id: item.id.clone(),
                    kind: item.kind,
                    domain: item.domain.clone(),
                    quote: literal_quote,
                    why: item.why.clone(),
                    question: item.question.clone(),
                    status: FindingStatus::Pendente,
                    note: None,
                });
            }
        }
    }

    /// Mescla investigação de bug vinda do modelo (S14):
    /// - nunca sobrescreve campos já preenchidos pela pessoa, nem `approved`, `before` ou `after`;
    /// - sem passos e observado, mantém apenas instruções de coleta e causa incerta;
    /// - relato ou diagnóstico diferente do aprovado exige nova aprovação.
    fn merge_bug(&mut self, incoming: Option<&BugInvestigation>) {
        let Some(incoming) = incoming else {
            return;
        };
        let prev = self.bug.as_ref();
        let merged = BugInvestigation {
            version: prev
                .and_then(|p| p.version.clone())
                .or_else(|| incoming.version.clone()),
            environment: prev
                .and_then(|p| p.environment.clone())
                .or_else(|| incoming.environment.clone()),
            steps: prev
                .and_then(|p| p.steps.clone())
                .or_else(|| incoming.steps.clone()),
            expected: prev
                .and_then(|p| p.expected.clone())
                .or_else(|| incoming.expected.clone()),
            observed: prev
                .and_then(|p| p.observed.clone())
                .or_else(|| incoming.observed.clone()),
            frequency: prev
                .and_then(|p| p.frequency.clone())
                .or_else(|| incoming.frequency.clone()),
            diagnosis: incoming
                .diagnosis
                .clone()
                .or_else(|| prev.and_then(|p| p.diagnosis.clone())),
            approved: prev.is_some_and(|p| p.approved),
            before: prev.and_then(|p| p.before.clone()),
            after: prev.and_then(|p| p.after.clone()),
        }
        .normalized();
        let unchanged = prev.is_some_and(|p| merged == p.normalized());
        let mut final_bug = merged;
        final_bug.approved = final_bug.approved && unchanged;
        self.bug = (!final_bug.is_empty()).then_some(final_bug);
    }

    /// Se `from` já depende de `target`: aceitar a ligação inversa criaria um ciclo.
    fn depends_on(&self, from: &str, target: &str) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![from];
        while let Some(id) = stack.pop() {
            if id == target {
                return true;
            }
            if seen.insert(id)
                && let Some(d) = self.decision(id)
            {
                stack.extend(d.depends_on.iter().map(String::as_str));
            }
        }
        false
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireDecision {
    id: String,
    question: String,
    context: Option<String>,
    recommendation: Option<String>,
    why: Option<String>,
    #[serde(default)]
    options: Vec<String>,
    #[serde(default)]
    option_details: Vec<String>,
    answer: Option<String>,
    reason: Option<String>,
    status: DecisionStatus,
    #[serde(default)]
    skipped: bool,
    revision: u32,
    #[serde(default)]
    depends_on: Vec<String>,
    skill_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    impact: Option<u8>,
}

impl From<WireDecision> for Decision {
    fn from(w: WireDecision) -> Self {
        let mut details = w.option_details.into_iter();
        Self {
            id: w.id,
            question: w.question,
            context: w.context.unwrap_or_default(),
            recommendation: w.recommendation,
            why: w.why,
            options: w
                .options
                .into_iter()
                .map(|title| DecisionOption {
                    title,
                    detail: details.next().unwrap_or_default(),
                })
                .collect(),
            answer: w.answer,
            reason: w.reason,
            status: w.status,
            skipped: w.skipped,
            revision: w.revision,
            depends_on: w.depends_on,
            skill_id: w.skill_id,
            impact: w.impact.filter(|&v| (1..=3).contains(&v)),
        }
    }
}

impl From<Decision> for WireDecision {
    fn from(d: Decision) -> Self {
        let (options, option_details) = d.options.into_iter().map(|o| (o.title, o.detail)).unzip();
        Self {
            id: d.id,
            question: d.question,
            context: Some(d.context),
            recommendation: d.recommendation,
            why: d.why,
            options,
            option_details,
            answer: d.answer,
            reason: d.reason,
            status: d.status,
            skipped: d.skipped,
            revision: d.revision,
            depends_on: d.depends_on,
            skill_id: d.skill_id,
            impact: d.impact.filter(|&v| (1..=3).contains(&v)),
        }
    }
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WireInterview {
    schema: u32,
    skill: SkillRef,
    status: InterviewStatus,
    goal: String,
    current_id: Option<String>,
    #[serde(default)]
    exhausted: bool,
    revision: Option<u32>,
    #[serde(default, skip_serializing_if = "is_zero")]
    script_revision: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    proposal: Option<Proposal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dimensions: Vec<DimensionAssessment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cycle: Option<InterviewCycle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assessment: Option<IdeaAssessment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    findings: Vec<QualityFinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bug: Option<BugInvestigation>,
    decisions: Vec<Decision>,
}

impl TryFrom<WireInterview> for Interview {
    type Error = &'static str;

    fn try_from(w: WireInterview) -> Result<Self, Self::Error> {
        if w.schema != INTERVIEW_SCHEMA_VERSION {
            return Err("versão não suportada");
        }
        let ids: HashSet<String> = w.decisions.iter().map(|d| d.id.clone()).collect();
        if ids.len() != w.decisions.len() {
            return Err("decisão repetida");
        }
        let revision = w
            .revision
            .unwrap_or_else(|| w.decisions.iter().map(|d| d.revision).sum());
        let mut decisions = w.decisions;
        for d in &mut decisions {
            d.depends_on.retain(|id| ids.contains(id));
        }
        let dimensions = w
            .dimensions
            .into_iter()
            .map(|mut d| {
                d.quote = d.quote.filter(|q| !q.is_empty());
                d
            })
            .collect();
        let cycle = w.cycle.map(|c| InterviewCycle {
            asked: c.asked,
            limit: c.limit.max(1),
        });
        let assessment = w
            .assessment
            .map(|a| a.normalized())
            .filter(|a| !a.is_empty());
        let mut seen_findings = HashSet::new();
        let findings = w
            .findings
            .into_iter()
            .filter_map(|f| {
                let id = f.id.trim().to_string();
                if id.is_empty() || !seen_findings.insert(id.clone()) {
                    return None;
                }
                let why = f.why.trim().to_string();
                let question = f.question.trim().to_string();
                if why.is_empty() && question.is_empty() {
                    return None;
                }
                let note = clean_opt(f.note.as_deref());
                let status = if f.status == FindingStatus::Inaplicavel && note.is_none() {
                    FindingStatus::Pendente
                } else {
                    f.status
                };
                Some(QualityFinding {
                    id,
                    kind: f.kind,
                    domain: f.domain.trim().to_string(),
                    quote: clean_opt(f.quote.as_deref()),
                    why,
                    question,
                    status,
                    note,
                })
            })
            .collect();
        let bug = w.bug.map(|b| b.normalized()).filter(|b| !b.is_empty());
        Ok(Self {
            skill: w.skill,
            goal: w.goal,
            status: w.status,
            decisions,
            current_id: w.current_id.filter(|id| ids.contains(id)),
            exhausted: w.exhausted,
            revision,
            script_revision: w.script_revision,
            proposal: w.proposal,
            dimensions,
            cycle,
            assessment,
            findings,
            bug,
            reevaluate_ids: Vec::new(),
        })
    }
}

impl From<Interview> for WireInterview {
    fn from(i: Interview) -> Self {
        Self {
            schema: INTERVIEW_SCHEMA_VERSION,
            skill: i.skill,
            status: i.status,
            goal: i.goal,
            current_id: i.current_id,
            exhausted: i.exhausted,
            revision: Some(i.revision),
            script_revision: i.script_revision,
            proposal: i.proposal,
            dimensions: i.dimensions,
            cycle: i.cycle,
            assessment: i
                .assessment
                .map(|a| a.normalized())
                .filter(|a| !a.is_empty()),
            findings: i.findings,
            bug: i.bug.map(|b| b.normalized()).filter(|b| !b.is_empty()),
            decisions: i.decisions,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use serde_json::Value;

    pub(crate) fn q(id: &str, depends: &[&str]) -> Decision {
        Decision {
            id: id.into(),
            question: format!("{id}?"),
            depends_on: depends.iter().map(|d| d.to_string()).collect(),
            ..Decision::default()
        }
    }

    pub(crate) fn reply(next: Option<Decision>, gaps: Vec<Decision>, done: bool) -> SkillReply {
        SkillReply {
            gaps,
            next,
            done,
            summary: String::new(),
            dimensions: Vec::new(),
            resolved: Vec::new(),
            conflicts: Vec::new(),
            assessment: None,
            findings: Vec::new(),
            bug: None,
        }
    }

    pub(crate) fn empty() -> Interview {
        let skill = SkillRef {
            id: "questionario".into(),
            version: 1,
            digest: None,
        };
        Interview::new(skill, "Reduzir o tempo de atendimento")
    }

    fn ask(i: &mut Interview, decision: Decision) {
        i.merge(&reply(Some(decision), vec![], false));
    }

    fn open_ids(i: &Interview) -> Vec<&str> {
        i.open().map(|d| d.id.as_str()).collect()
    }

    #[test]
    fn changing_an_answer_sends_everything_that_depends_on_it_to_review() {
        let mut i = empty();
        for (id, deps, answer) in [
            ("a", vec![], "Triagem"),
            ("b", vec!["a"], "Humano"),
            ("c", vec!["b"], "Piloto"),
            ("d", vec![], "Outra"),
        ] {
            ask(&mut i, q(id, &deps));
            assert!(i.answer(id, answer, None));
        }
        assert!(i.answer("a", "Busca", Some("mais simples")));
        assert_eq!(open_ids(&i), ["b", "c"]);
        assert_eq!(i.decisions[1].answer.as_deref(), Some("Humano"));
        assert_eq!(i.decisions[3].status, DecisionStatus::Decided);
        assert!(i.keep("b"));
        assert_eq!(i.decisions[1].status, DecisionStatus::Decided);
        assert!(!i.keep("b"));
    }

    #[test]
    fn repeating_the_same_answer_invalidates_nothing() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "x", None);
        ask(&mut i, q("b", &["a"]));
        i.answer("b", "y", None);
        i.answer("a", " x ", None);
        assert_eq!(i.open().count(), 0);
        assert!(!i.answer("a", "  ", None) && !i.answer("zzz", "x", None));
    }

    #[test]
    fn the_model_cannot_rewrite_an_answer() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "minha resposta", None);
        let changed = Decision {
            question: "trocada?".into(),
            recommendation: Some("outra".into()),
            ..q("a", &[])
        };
        ask(&mut i, changed);
        assert_eq!(i.decisions.len(), 1);
        assert_eq!(i.decisions[0].question, "a?");
        assert_eq!(i.decisions[0].answer.as_deref(), Some("minha resposta"));
        assert!(i.current_id.is_none() && !i.exhausted);
    }

    #[test]
    fn a_gap_may_depend_on_the_question_of_the_same_round() {
        let mut i = empty();
        i.merge(&reply(Some(q("a", &[])), vec![q("b", &["a"])], false));
        assert_eq!(i.dependents_of("a"), HashSet::from(["b".to_string()]));
    }

    #[test]
    fn a_circular_dependency_is_dropped() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "1", None);
        ask(&mut i, q("b", &["a"]));
        i.merge(&reply(None, vec![q("b", &["a"])], true));
        assert_eq!(i.decisions[1].depends_on, ["a"]);
        assert_eq!(i.dependents_of("a"), HashSet::from(["b".to_string()]));

        let mut pending = empty();
        pending.merge(&reply(Some(q("x", &[])), vec![q("y", &[])], false));
        ask(&mut pending, q("y", &["x"]));
        ask(&mut pending, q("x", &["y"]));
        assert!(!pending.dependents_of("x").contains("x"));
        assert!(pending.dependents_of("y").is_empty());
    }

    #[test]
    fn skipping_keeps_the_question_open_and_discarded_options_stay() {
        let options = ["A", "B", "C"]
            .map(|t| DecisionOption {
                title: t.into(),
                detail: String::new(),
            })
            .to_vec();
        let mut i = empty();
        let first = Decision {
            options,
            ..q("a", &[])
        };
        i.merge(&reply(Some(first), vec![q("prazo", &[])], false));
        i.answer("a", "B", None);
        assert!(i.skip("prazo"));
        let discarded: Vec<&str> = i
            .decisions
            .iter()
            .find(|d| d.id == "a")
            .expect("a")
            .discarded()
            .map(|o| o.title.as_str())
            .collect();
        assert_eq!(discarded, ["A", "C"]);
        assert_eq!(open_ids(&i), ["prazo"]);
        assert!(i.decision("prazo").is_some_and(|d| d.skipped));
    }

    #[test]
    fn a_proposal_is_stale_after_another_answer() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "x", None);
        i.proposal = Some(Proposal {
            message_id: "m".into(),
            skill_id: "planejar".into(),
            based_on: i.revision,
            edited: None,
        });
        assert!(!i.proposal_stale());
        i.answer("a", "y", None);
        assert!(i.proposal_stale());
    }

    #[test]
    fn the_record_never_grows_past_the_limit() {
        let mut i = empty();
        for n in 0..MAX_DECISIONS + 5 {
            ask(&mut i, q(&format!("d{n}"), &[]));
        }
        assert_eq!(i.decisions.len(), MAX_DECISIONS);
        assert!(i.current_id.is_none());
    }

    fn contracts() -> Vec<(String, String, String)> {
        let text = include_str!("../../../../docs/qa/evolucao-v1/fixtures/contratos.json");
        let root: Value = serde_json::from_str(text).expect("fixtures");
        root["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .filter(|c| c["contract"] == "interview")
            .map(|c| {
                let field = |k: &str| c[k].as_str().expect("texto").to_string();
                (field("name"), field("expect"), c["value"].to_string())
            })
            .collect()
    }

    #[test]
    fn interview_contracts_decode_as_declared_and_survive_a_round_trip() {
        let cases = contracts();
        assert_eq!(cases.len(), 4);
        for (name, expect, value) in cases {
            let original = value.clone();
            match (expect.as_str(), Interview::from_json(&value)) {
                ("ok", Ok(i)) => {
                    let again = Interview::from_json(&i.to_json().expect("json"));
                    assert_eq!(again, Ok(i), "{name}");
                }
                ("future", Err(DecodeError::Future(99))) => {
                    assert!(serde_json::from_str::<Interview>(&value).is_err(), "{name}");
                }
                ("invalid", Err(DecodeError::Invalid)) => {}
                (_, other) => panic!("{name}: {other:?}"),
            }
            assert_eq!(value, original);
        }
    }

    #[test]
    fn the_json_keeps_every_field_and_the_android_layout() {
        let mut i = empty();
        let option = DecisionOption {
            title: "A".into(),
            detail: "barato".into(),
        };
        ask(
            &mut i,
            Decision {
                options: vec![option],
                ..q("a", &[])
            },
        );
        i.answer("a", "A", Some("motivo"));
        i.proposal = Some(Proposal {
            message_id: "m".into(),
            skill_id: "planejar".into(),
            based_on: 1,
            edited: Some("texto".into()),
        });
        let text = i.to_json().expect("json");
        let value: Value = serde_json::from_str(&text).expect("valor");
        assert_eq!(value["schema"], 1);
        assert_eq!(value["decisions"][0]["options"][0], "A");
        assert_eq!(value["decisions"][0]["optionDetails"][0], "barato");
        assert_eq!(value["proposal"]["basedOn"], 1);
        assert_eq!(Interview::from_json(&text), Ok(i));
    }

    #[test]
    fn repeated_ids_are_invalid_and_dangling_links_are_dropped() {
        let base = r#"{"schema":1,"skill":{"id":"s","version":1},"status":"active","goal":"g","currentId":"x","decisions":["#;
        let d = r#"{"id":"a","question":"a?","status":"decided","revision":2,"dependsOn":["x"]}"#;
        let twice = format!("{base}{d},{d}]}}");
        assert_eq!(Interview::from_json(&twice), Err(DecodeError::Invalid));
        let one = Interview::from_json(&format!("{base}{d}]}}")).expect("ok");
        assert!(one.current_id.is_none() && one.decisions[0].depends_on.is_empty());
        assert_eq!(one.revision, 2);
    }

    #[test]
    fn debug_never_shows_conversation_text() {
        let mut i = empty();
        ask(&mut i, q("a", &[]));
        i.answer("a", "resposta privada", Some("motivo privado"));
        let shown = format!("{i:?}");
        assert!(!shown.contains("privad") && !shown.contains("atendimento"));
    }

    #[test]
    fn new_fixture_entrevista_json_decodes_and_round_trips() {
        let text = include_str!("../../../../docs/qa/spec-kit/fixtures/entrevista.json");
        let root: Value = serde_json::from_str(text).expect("fixture");
        let cases: Vec<&Value> = root["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .filter(|c| c["contract"] == "interview" && c["expect"] == "ok")
            .collect();
        assert!(cases.len() >= 6);
        let mut names = Vec::new();
        for case in cases {
            let name = case["name"].as_str().expect("name");
            names.push(name);
            let value = case["value"].to_string();
            let decoded = Interview::from_json(&value).expect(name);
            let encoded = decoded.to_json().expect("json");
            let again = Interview::from_json(&encoded).expect("round-trip");
            assert_eq!(again, decoded, "{name}");
        }
        assert!(names.contains(&"s11-avaliar-ideia-experimento"));
        assert!(names.contains(&"s13-revisar-qualidade-achados"));
        assert!(names.contains(&"s14-investigar-bug-sem-regressao"));
    }

    #[test]
    fn s12_invented_quote_is_discarded_and_downgrades_clara_to_parcial() {
        let mut i = empty();
        i.merge(&SkillReply {
            gaps: vec![],
            next: None,
            done: true,
            summary: "ok".into(),
            dimensions: vec![
                DimensionAssessment {
                    id: DimensionId::Objetivo,
                    state: DimensionState::Clara,
                    quote: Some("Reduzir o tempo".into()),
                },
                DimensionAssessment {
                    id: DimensionId::Atores,
                    state: DimensionState::Clara,
                    quote: Some("texto inventado pelo modelo".into()),
                },
                DimensionAssessment {
                    id: DimensionId::Dados,
                    state: DimensionState::Ausente,
                    quote: Some("inexistente".into()),
                },
            ],
            resolved: vec![],
            conflicts: vec![],
            assessment: None,
            findings: vec![],
            bug: None,
        });
        assert_eq!(i.dimensions.len(), 3);
        assert_eq!(i.dimensions[0].state, DimensionState::Clara);
        assert_eq!(i.dimensions[0].quote.as_deref(), Some("Reduzir o tempo"));
        assert_eq!(i.dimensions[1].state, DimensionState::Parcial);
        assert_eq!(i.dimensions[1].quote, None);
        assert_eq!(i.dimensions[2].state, DimensionState::Ausente);
        assert_eq!(i.dimensions[2].quote, None);
    }

    #[test]
    fn s12_resolved_keeps_the_question_the_person_put_off() {
        let mut i = empty();
        i.merge(&reply(
            Some(q("retencao", &[])),
            vec![q("convite", &[])],
            false,
        ));
        assert!(i.skip("retencao"));
        let mut next = reply(None, vec![], true);
        next.resolved = vec!["retencao".into(), "convite".into()];
        i.merge(&next);
        assert!(i.decision("retencao").is_some_and(|d| d.skipped));
        assert!(i.decision("convite").is_none());
    }

    #[test]
    fn s12_resolved_removes_only_pending_and_conflicts_moves_decided_to_review_without_altering_answer()
     {
        let mut i = empty();
        i.merge(&reply(
            Some(q("acesso", &[])),
            vec![q("convite", &["acesso"]), q("formato", &[])],
            false,
        ));
        assert!(i.answer("acesso", "Somente eu", None));
        i.merge(&SkillReply {
            gaps: vec![],
            next: Some(q("formato", &[])),
            done: false,
            summary: String::new(),
            dimensions: vec![],
            // Tenta resolver tanto pendente (convite) quanto respondida (acesso).
            resolved: vec!["convite".into(), "acesso".into()],
            conflicts: vec!["acesso".into()],
            assessment: None,
            findings: vec![],
            bug: None,
        });
        // convite pendente foi removido; acesso respondida continuou com a resposta intacta em Review.
        assert!(i.decision("convite").is_none());
        let acesso = i.decision("acesso").expect("acesso");
        assert_eq!(acesso.answer.as_deref(), Some("Somente eu"));
        assert_eq!(acesso.status, DecisionStatus::Review);
        assert_eq!(i.current_id.as_deref(), Some("acesso"));
    }

    #[test]
    fn s12_fifth_answer_is_evaluated_and_sixth_question_waits_for_new_round() {
        // Caso 1: 5a resposta com lacuna restante -> 6a pergunta fica pendente até Nova rodada.
        let mut i = empty();
        for n in 1..=5 {
            let id = format!("q{n}");
            ask(&mut i, q(&id, &[]));
            assert_eq!(i.current_id.as_deref(), Some(id.as_str()));
            assert!(i.answer(&id, "ok", None));
        }
        assert_eq!(i.cycle, Some(InterviewCycle { asked: 5, limit: 5 }));
        // A 5a resposta é avaliada pela IA, que propõe q6.
        ask(&mut i, q("q6", &[]));
        assert!(i.decision("q6").is_some());
        assert_eq!(i.current_id, None);
        assert!(!i.exhausted);
        assert!(i.cycle.is_some_and(InterviewCycle::reached_limit));

        // Nova rodada zera contador e permite mostrar q6.
        i.start_new_round();
        assert_eq!(i.cycle, Some(InterviewCycle { asked: 0, limit: 5 }));
        ask(&mut i, q("q6", &[]));
        assert_eq!(i.current_id.as_deref(), Some("q6"));
        assert_eq!(i.cycle, Some(InterviewCycle { asked: 1, limit: 5 }));

        // Caso 2: 5a resposta sem lacunas -> termina (exhausted = true).
        let mut done_on_5 = empty();
        for n in 1..=5 {
            let id = format!("p{n}");
            ask(&mut done_on_5, q(&id, &[]));
            assert!(done_on_5.answer(&id, "ok", None));
        }
        done_on_5.merge(&reply(None, vec![], true));
        assert!(done_on_5.exhausted);
        assert_eq!(done_on_5.current_id, None);
    }

    #[test]
    fn s12_complete_request_generates_zero_questions_and_pending_sorts_by_impact() {
        let mut complete = empty();
        complete.merge(&reply(None, vec![], true));
        assert!(complete.decisions.is_empty());
        assert!(complete.exhausted);
        assert!(complete.current_id.is_none());

        let mut ranked = empty();
        let low = Decision {
            impact: Some(1),
            ..q("formato", &[])
        };
        let high = Decision {
            impact: Some(3),
            ..q("acesso", &[])
        };
        let mid = Decision {
            impact: Some(2),
            ..q("retencao", &[])
        };
        ranked.merge(&reply(Some(low), vec![mid, high], false));
        let ordered: Vec<&str> = ranked
            .pending_by_impact()
            .into_iter()
            .map(|d| d.id.as_str())
            .collect();
        assert_eq!(ordered, ["acesso", "retencao", "formato"]);
    }

    #[test]
    fn s11_recommendation_never_becomes_verdict_sourceless_fact_becomes_assumption_and_empty_verdict_keeps_revision()
     {
        let mut i = Interview::new(
            SkillRef {
                id: "avaliar-ideia".into(),
                version: 1,
                digest: None,
            },
            "Sincronizar entrevistas",
        );
        i.merge(&SkillReply {
            done: true,
            assessment: Some(IdeaAssessment {
                facts: vec![
                    AssessmentFact {
                        text: "Entrevistas salvas localmente".into(),
                        source: "Histórico do app".into(),
                    },
                    AssessmentFact {
                        text: "Usuários trocam de aparelho".into(),
                        source: "  ".into(),
                    },
                ],
                assumptions: vec![],
                gaps: vec!["Sem evidência de demanda".into()],
                experiment: Some(AssessmentExperiment {
                    action: "Medir exportações por 14 dias".into(),
                    abandon: "Menos de 20%".into(),
                }),
                recommendation: Some(AssessmentVerdict::Avancar),
                verdict: Some(AssessmentVerdict::Avancar),
                reason: Some("modelo tentando decidir".into()),
                based_on: 0,
                spec_session_id: Some("fake-spec".into()),
            }),
            ..reply(None, vec![], true)
        });
        let a = i.assessment.as_ref().expect("assessment");
        assert_eq!(a.recommendation, Some(AssessmentVerdict::Avancar));
        assert_eq!(a.verdict, None);
        assert_eq!(a.spec_session_id, None);
        assert_eq!(a.facts.len(), 1);
        assert_eq!(a.facts[0].text, "Entrevistas salvas localmente");
        assert_eq!(a.assumptions, vec!["Usuários trocam de aparelho"]);

        // Decisão vazia mantém a revisão intacta.
        let rev_before = i.revision;
        i.record_verdict(None, None);
        assert_eq!(i.revision, rev_before);
        assert_eq!(i.assessment.as_ref().and_then(|x| x.verdict), None);

        // Registrar veredito da pessoa avança revisão; link_spec_session só vale com Avancar.
        i.record_verdict(Some(AssessmentVerdict::Adiar), Some("aguardar"));
        assert_eq!(i.revision, rev_before + 1);
        assert!(!i.link_spec_session("spec-1"));

        i.record_verdict(Some(AssessmentVerdict::Avancar), Some("prioridade"));
        assert!(i.link_spec_session("spec-1"));
        assert_eq!(
            i.assessment
                .as_ref()
                .and_then(|x| x.spec_session_id.as_deref()),
            Some("spec-1")
        );
    }

    #[test]
    fn s13_quote_checked_literally_inapplicable_requires_reason_and_selective_reeval_ignores_others()
     {
        let mut i = Interview::new(
            SkillRef {
                id: "revisar-qualidade".into(),
                version: 1,
                digest: None,
            },
            "Sincronizar rapidamente mesmo offline",
        );
        i.merge(&SkillReply {
            done: true,
            findings: vec![
                QualityFinding {
                    id: "prazo".into(),
                    kind: FindingKind::Ausencia,
                    domain: "criterios".into(),
                    quote: None,
                    why: "Falta prazo".into(),
                    question: "Qual o prazo?".into(),
                    status: FindingStatus::Pendente,
                    note: None,
                },
                QualityFinding {
                    id: "reconexao".into(),
                    kind: FindingKind::Ambiguidade,
                    domain: "excecoes".into(),
                    quote: Some("mesmo offline".into()),
                    why: "Condição vaga".into(),
                    question: "Quando retoma?".into(),
                    status: FindingStatus::Pendente,
                    note: None,
                },
                QualityFinding {
                    id: "inventado".into(),
                    kind: FindingKind::Contradicao,
                    domain: "escopo".into(),
                    quote: Some("trecho que não existe".into()),
                    why: "Inventado".into(),
                    question: "?".into(),
                    status: FindingStatus::Pendente,
                    note: None,
                },
            ],
            ..reply(None, vec![], true)
        });
        assert_eq!(i.findings.len(), 2);
        assert!(i.findings.iter().all(|f| f.id != "inventado"));

        // Inaplicável exige motivo não vazio.
        assert!(!i.mark_finding_inapplicable("reconexao", "   "));
        assert_eq!(i.findings[1].status, FindingStatus::Pendente);

        // Reavaliação seletiva: envia só `prazo`, ignora resposta tentando resolver `reconexao`.
        i.prepare_reevaluation(Some(&["prazo".into()]));
        i.merge(&SkillReply {
            done: true,
            resolved: vec!["prazo".into(), "reconexao".into()],
            ..reply(None, vec![], true)
        });
        assert_eq!(i.findings[0].status, FindingStatus::Corrigido);
        assert_eq!(i.findings[1].status, FindingStatus::Pendente);
        assert!(i.reevaluate_ids.is_empty());

        // Inaplicável com motivo grava e nunca é reaberto pelo modelo.
        assert!(i.mark_finding_inapplicable("reconexao", "Fora do escopo"));
        i.merge(&SkillReply {
            done: true,
            findings: vec![QualityFinding {
                id: "reconexao".into(),
                kind: FindingKind::Ambiguidade,
                domain: "excecoes".into(),
                quote: Some("mesmo offline".into()),
                why: "Tentar reabrir".into(),
                question: "?".into(),
                status: FindingStatus::Pendente,
                note: None,
            }],
            ..reply(None, vec![], true)
        });
        assert_eq!(i.findings[1].status, FindingStatus::Inaplicavel);
        assert_eq!(i.findings[1].note.as_deref(), Some("Fora do escopo"));
    }

    #[test]
    fn s14_without_repro_only_collect_report_or_diagnosis_change_drops_approval_and_regression_needs_same_config()
     {
        let mut i = Interview::new(
            SkillRef {
                id: "investigar-bug".into(),
                version: 1,
                digest: None,
            },
            "Perda da última resposta após reiniciar",
        );
        // Sem passos e observado: só coleta, causa incerta, não pode aprovar.
        i.merge(&SkillReply {
            done: true,
            bug: Some(BugInvestigation {
                diagnosis: Some(BugDiagnosis {
                    evidence: vec!["log 1".into()],
                    hypothesis: Some("gravação perdida".into()),
                    rival: Some("modo privado".into()),
                    certain: true,
                    collect: vec!["capturar log ao fechar".into()],
                }),
                ..BugInvestigation::default()
            }),
            ..reply(None, vec![], true)
        });
        let b = i.bug.as_ref().expect("bug");
        assert!(!b.has_reproduction());
        assert!(!b.can_approve());
        let d = b.diagnosis.as_ref().expect("diag");
        assert!(!d.certain);
        assert_eq!(d.hypothesis, None);
        assert_eq!(d.rival, None);
        assert_eq!(d.collect, vec!["capturar log ao fechar"]);
        assert!(!i.approve_bug_diagnosis(true));

        // Pessoa preenche relato completo -> diagnóstico pode ser aprovado.
        assert!(i.update_bug_report(BugReport {
            version: Some("1.4.0".into()),
            environment: Some("Windows 11".into()),
            steps: Some("1. Enviar\n2. Reiniciar".into()),
            expected: Some("Resposta preservada".into()),
            observed: Some("Última resposta sumiu".into()),
            frequency: Some("sempre".into()),
        }));
        i.merge(&SkillReply {
            done: true,
            bug: Some(BugInvestigation {
                diagnosis: Some(BugDiagnosis {
                    evidence: vec![],
                    hypothesis: Some("gravação pendente perdida".into()),
                    rival: Some("modo privado".into()),
                    certain: true,
                    collect: vec!["capturar log".into()],
                }),
                ..BugInvestigation::default()
            }),
            ..reply(None, vec![], true)
        });
        // Sem evidência/log, causa continua incerta mesmo com reprodução.
        assert!(!i.bug.as_ref().unwrap().diagnosis.as_ref().unwrap().certain);
        assert!(i.approve_bug_diagnosis(true));
        assert!(i.bug.as_ref().unwrap().approved);

        // Mudar o relato derruba a aprovação.
        assert!(i.update_bug_report(BugReport {
            version: Some("1.4.1".into()),
            environment: Some("Windows 11".into()),
            steps: Some("1. Enviar\n2. Reiniciar".into()),
            expected: Some("Resposta preservada".into()),
            observed: Some("Última resposta sumiu".into()),
            frequency: Some("sempre".into()),
        }));
        assert!(!i.bug.as_ref().unwrap().approved);

        // Reaprovar e mudar diagnóstico vindo do modelo também derruba aprovação.
        assert!(i.approve_bug_diagnosis(true));
        assert!(i.bug.as_ref().unwrap().approved);
        i.merge(&SkillReply {
            done: true,
            bug: Some(BugInvestigation {
                diagnosis: Some(BugDiagnosis {
                    evidence: vec!["novo log".into()],
                    hypothesis: Some("outra causa".into()),
                    rival: None,
                    certain: true,
                    collect: vec![],
                }),
                ..BugInvestigation::default()
            }),
            ..reply(None, vec![], true)
        });
        assert!(!i.bug.as_ref().unwrap().approved);

        // Prova de regressão exige antes (falhou) e depois (passou) na mesma configuração.
        i.record_bug_proof(
            None,
            Some(RegressionProof {
                config: "Win11 · 1.4.1".into(),
                result: "pass".into(),
            }),
        );
        assert!(!i.bug.as_ref().unwrap().regression_proven());
        i.record_bug_proof(
            Some(RegressionProof {
                config: "Linux · 1.4.1".into(),
                result: "fail".into(),
            }),
            Some(RegressionProof {
                config: "Win11 · 1.4.1".into(),
                result: "pass".into(),
            }),
        );
        assert!(!i.bug.as_ref().unwrap().regression_proven());
        i.record_bug_proof(
            Some(RegressionProof {
                config: "win11 · 1.4.1".into(),
                result: "falhou".into(),
            }),
            Some(RegressionProof {
                config: "Win11 · 1.4.1".into(),
                result: "passou".into(),
            }),
        );
        assert!(i.bug.as_ref().unwrap().regression_proven());
    }
}
