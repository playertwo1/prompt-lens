//! Plano do enxame: modos, papéis, contas, limites e tarefas.

use super::private_debug;
use super::routine::SwarmRoutine;
pub use crate::agent_chat::AccountRef;
use serde::{Deserialize, Serialize};

/// Modo de orquestração. Cada um define uma sequência distinta de chamadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmMode {
    Parallel,
    Boost,
    Teamwork,
    Debate,
}

impl SwarmMode {
    pub const ALL: [Self; 4] = [Self::Parallel, Self::Boost, Self::Teamwork, Self::Debate];
}

/// Papel de uma tarefa dentro do enxame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmRole {
    Worker,
    Integrator,
    Verifier,
    Candidate,
    Challenger,
    Executor,
    Reviewer,
    Debater,
    Critic,
    Arbiter,
}

impl SwarmRole {
    /// Nome usado no JSON e nos delimitadores enviados ao modelo.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Worker => "worker",
            Self::Integrator => "integrator",
            Self::Verifier => "verifier",
            Self::Candidate => "candidate",
            Self::Challenger => "challenger",
            Self::Executor => "executor",
            Self::Reviewer => "reviewer",
            Self::Debater => "debater",
            Self::Critic => "critic",
            Self::Arbiter => "arbiter",
        }
    }

    /// Papéis que entregam trabalho; os demais conferem, contestam ou decidem.
    pub fn produces(self) -> bool {
        matches!(
            self,
            Self::Worker | Self::Executor | Self::Debater | Self::Candidate
        )
    }

    /// Revisor ou verificador, que libera um marco do Teamwork.
    pub(super) fn reviews(self) -> bool {
        matches!(self, Self::Reviewer | Self::Verifier)
    }

    /// Executa marcos no Teamwork.
    pub(super) fn executes(self) -> bool {
        matches!(self, Self::Executor | Self::Worker)
    }
}

/// Limites de chamadas, concorrência e rodadas de um plano.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmBudget {
    pub max_calls: i32,
    pub max_concurrency: i32,
    pub max_iterations: i32,
}

/// Uma tarefa do plano. No envio valem só `account` e `model_id`; os nomes são para a tela.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmTaskSpec {
    pub id: String,
    pub title: String,
    pub role: SwarmRole,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instructions: String,
    pub account: AccountRef,
    pub model_id: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub account_name: String,
}
private_debug!(SwarmTaskSpec {
    id,
    role,
    model_id,
    depends_on
});

/// Material que acompanha todas as chamadas. Texto vazio é material retirado depois da revogação.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwarmContext {
    /// Id do anexo; se nasceu de fonte remota, o acesso é conferido antes de cada chamada.
    pub id: String,
    pub name: String,
    pub text: String,
}
private_debug!(SwarmContext { id });

/// Plano versionado e editável.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwarmPlan {
    pub id: String,
    pub version: i32,
    pub mode: SwarmMode,
    pub goal: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub criteria: Vec<String>,
    pub budget: SwarmBudget,
    pub tasks: Vec<SwarmTaskSpec>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<SwarmContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// Identidade do projeto de origem; execução guardada antes dele só tem o nome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Rotina compilada neste plano (S17); omitida no JSON quando ausente.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routine: Option<SwarmRoutine>,
}

/// Projeto aberto agora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmProject {
    pub id: String,
    pub name: String,
}

impl SwarmPlan {
    /// A execução só continua no projeto em que nasceu. Plano sem projeto continua em qualquer um.
    pub fn belongs_to(&self, open: Option<&SwarmProject>) -> bool {
        match (&self.project_id, &self.project_name) {
            (Some(id), _) => open.is_some_and(|p| p.id == *id),
            (None, Some(name)) => open.is_some_and(|p| p.name == *name),
            (None, None) => true,
        }
    }
}
private_debug!(SwarmPlan {
    id,
    version,
    mode,
    budget,
    tasks
});

/// Conta e modelo escolhidos para um papel, com os nomes que a tela mostra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmSeat {
    pub account: AccountRef,
    pub model_id: String,
    pub account_name: String,
    pub model_name: String,
}
