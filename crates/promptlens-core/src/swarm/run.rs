//! Estado de uma execução, artefatos, pareceres e leitura do JSON dos pareceres.

use super::models::*;
use super::private_debug;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

/// Estado de uma tarefa, tentativa ou execução.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmTaskStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Blocked,
    Cancelled,
    Interrupted,
    /// Enviada sem resposta confirmada: pode ter sido cobrada e só repete a pedido.
    Uncertain,
}

/// Resultado consolidado da execução.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmOutcome {
    Complete,
    Partial,
    Refused,
    Interrupted,
    NeedsInput,
}

/// Veredito de verificador, desafiante, revisor ou árbitro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Approve,
    Reject,
    Tie,
    NeedsInput,
    Invalid,
}

/// Versão exata de um artefato usado como entrada.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRef {
    pub artifact_id: String,
    pub version: i32,
}

/// Texto produzido por um agente, com autoria e origem.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmArtifact {
    pub id: String,
    pub version: i32,
    pub task_id: String,
    pub author_role: SwarmRole,
    pub account: AccountRef,
    pub model_id: String,
    pub content: String,
    #[serde(default)]
    pub input_refs: Vec<ArtifactRef>,
    pub created_at: i64,
    #[serde(default)]
    pub invalidated: bool,
    /// Posição no roteiro do modo; permite retomar sem repetir a chamada.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub step: String,
}
private_debug!(SwarmArtifact {
    id,
    version,
    task_id,
    invalidated,
    step
});

impl SwarmArtifact {
    /// Referência a esta versão.
    pub fn reference(&self) -> ArtifactRef {
        ArtifactRef {
            artifact_id: self.id.clone(),
            version: self.version,
        }
    }

    /// `id@versão`, usado como id do parecer extraído deste texto.
    pub(super) fn key(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }
}

/// Parecer sobre uma versão específica de artefato.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmReview {
    pub id: String,
    pub task_id: String,
    pub reviewer_role: SwarmRole,
    pub account: AccountRef,
    pub model_id: String,
    pub target_artifact_id: String,
    pub target_artifact_version: i32,
    pub verdict: Verdict,
    #[serde(default)]
    pub objections: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    #[serde(default)]
    pub minority: Vec<String>,
    #[serde(default)]
    pub raw_text: String,
    pub created_at: i64,
    #[serde(default)]
    pub invalidated: bool,
}
private_debug!(SwarmReview {
    id,
    task_id,
    verdict,
    target_artifact_version,
    invalidated
});

/// Objeção contra uma versão de artefato.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmObjection {
    pub id: String,
    pub task_id: String,
    pub reviewer_role: SwarmRole,
    pub target_artifact_id: String,
    pub target_artifact_version: i32,
    pub message: String,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub invalidated: bool,
}
private_debug!(SwarmObjection {
    id,
    task_id,
    target_artifact_version,
    resolved,
    invalidated
});

/// Uma tentativa de execução de tarefa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmAttempt {
    pub attempt_id: String,
    pub request_id: String,
    pub task_id: String,
    pub number: i32,
    pub status: SwarmTaskStatus,
    pub started_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<i64>,
    /// Chave estável do motivo; veja [`super::SwarmCallError::key`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_version: Option<i32>,
}

/// Estado e tentativas de uma tarefa do plano.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmTaskState {
    pub task_id: String,
    pub status: SwarmTaskStatus,
    #[serde(default)]
    pub attempts: Vec<SwarmAttempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_artifact_id: Option<String>,
    #[serde(default)]
    pub latest_artifact_version: i32,
    /// Texto já recebido da chamada em curso, mascarado.
    #[serde(default, serialize_with = "settled")]
    pub partial_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<String>,
}
private_debug!(SwarmTaskState {
    task_id,
    status,
    attempts,
    last_failure
});

/// A última palavra ainda pode ser metade de um segredo que a máscara não reconhece: não vai ao disco.
fn settled<S: Serializer>(text: &str, serializer: S) -> Result<S::Ok, S::Error> {
    let end = text
        .char_indices()
        .rfind(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    serializer.serialize_str(&text[..end])
}

impl SwarmTaskState {
    /// Tarefa ainda não iniciada.
    pub fn new(task_id: &str) -> Self {
        Self {
            task_id: task_id.into(),
            status: SwarmTaskStatus::Pending,
            attempts: Vec::new(),
            latest_artifact_id: None,
            latest_artifact_version: 0,
            partial_text: String::new(),
            last_failure: None,
        }
    }
}

/// Estado completo de uma execução.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmRun {
    pub id: String,
    pub plan: SwarmPlan,
    pub status: SwarmTaskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<SwarmOutcome>,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub calls_spent: i32,
    #[serde(default)]
    pub iterations_used: i32,
    /// Uma entrada por tarefa, na ordem do plano.
    #[serde(default)]
    pub tasks: Vec<SwarmTaskState>,
    #[serde(default)]
    pub artifacts: Vec<SwarmArtifact>,
    #[serde(default)]
    pub reviews: Vec<SwarmReview>,
    #[serde(default)]
    pub objections: Vec<SwarmObjection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_summary: Option<String>,
    /// Pergunta do árbitro. Vazia: a tela pede o critério de desempate com texto próprio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_question: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minority_arguments: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owner_answers: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}
private_debug!(SwarmRun {
    id,
    status,
    outcome,
    paused,
    calls_spent,
    tasks
});

impl SwarmRun {
    /// Estado de uma tarefa.
    pub fn task(&self, id: &str) -> Option<&SwarmTaskState> {
        self.tasks.iter().find(|t| t.task_id == id)
    }

    pub(super) fn task_mut(&mut self, id: &str) -> Option<&mut SwarmTaskState> {
        self.tasks.iter_mut().find(|t| t.task_id == id)
    }

    /// Versão mais recente e válida de um artefato.
    pub fn latest_valid_artifact(&self, artifact_id: &str) -> Option<&SwarmArtifact> {
        self.artifacts
            .iter()
            .rfind(|a| a.id == artifact_id && !a.invalidated)
    }

    /// Objeções abertas e não invalidadas.
    pub fn open_objections(&self) -> impl Iterator<Item = &SwarmObjection> {
        self.objections
            .iter()
            .filter(|o| !o.resolved && !o.invalidated)
    }

    /// Último parecer de uma tarefa quando ele avaliou outra versão: não aprova nem reprova.
    pub fn discarded_review(&self, task_id: &str) -> Option<&SwarmReview> {
        self.reviews
            .iter()
            .rfind(|r| r.task_id == task_id)
            .filter(|r| {
                r.invalidated
                    && self
                        .artifacts
                        .iter()
                        .any(|a| !a.invalidated && a.key() == r.id)
            })
    }

    pub(super) fn any_task(&self, status: SwarmTaskStatus) -> bool {
        self.tasks.iter().any(|t| t.status == status)
    }
}

/// Parecer já interpretado.
#[derive(Clone, PartialEq, Eq)]
pub struct ParsedVerdict {
    pub verdict: Verdict,
    pub objections: Vec<String>,
    pub question: Option<String>,
    pub minority: Vec<String>,
    pub declared_artifact_version: Option<i32>,
    pub summary: Option<String>,
}
private_debug!(ParsedVerdict {
    verdict,
    declared_artifact_version
});

/// Interpreta um parecer em JSON curto, com ou sem cerca Markdown. Ilegível nunca vale aprovação.
pub fn parse_verdict(raw: &str) -> ParsedVerdict {
    extract_json(raw)
        .and_then(read_verdict)
        .unwrap_or_else(|| ParsedVerdict {
            verdict: Verdict::Invalid,
            objections: vec!["Parecer ilegível ou fora do formato esperado.".into()],
            question: None,
            minority: Vec::new(),
            declared_artifact_version: None,
            summary: None,
        })
}

fn read_verdict(json: &str) -> Option<ParsedVerdict> {
    let value: Value = serde_json::from_str(json).ok()?;
    let object = value.as_object()?;
    let verdict = match object
        .get("verdict")?
        .as_str()?
        .trim()
        .to_lowercase()
        .as_str()
    {
        "approve" => Verdict::Approve,
        "reject" => Verdict::Reject,
        "tie" => Verdict::Tie,
        "needs_input" => Verdict::NeedsInput,
        _ => return None,
    };
    let filled = |v: &Value| {
        v.as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    };
    let text = |key: &str| object.get(key).and_then(filled);
    let list = |key: &str| -> Vec<String> {
        let items = object.get(key).and_then(Value::as_array);
        items.into_iter().flatten().filter_map(filled).collect()
    };
    // Número fora da faixa continua sendo outra versão, não a ausência de versão.
    let version = |key: &str| {
        let number = object.get(key)?.as_i64()?;
        Some(i32::try_from(number).unwrap_or(i32::MAX))
    };
    Some(ParsedVerdict {
        verdict,
        objections: list("objections"),
        question: text("question"),
        minority: list("minority"),
        declared_artifact_version: version("artifactVersion").or_else(|| version("version")),
        summary: text("summary"),
    })
}

fn extract_json(raw: &str) -> Option<&str> {
    let text = raw.trim();
    if text.starts_with('{') && text.ends_with('}') {
        return Some(text);
    }
    let fenced = text.split("```").skip(1).step_by(2).find_map(|block| {
        let (language, body) = block.split_once('\n')?;
        let body = body.trim();
        (matches!(language.trim(), "" | "json" | "JSON") && !body.is_empty()).then_some(body)
    });
    fenced.or_else(|| text.get(text.find('{')?..=text.rfind('}')?))
}
