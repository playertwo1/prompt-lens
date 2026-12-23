//! Contrato das fontes vinculadas, compartilhado com o Android por `docs/qa/evolucao-v1/fixtures`.

pub use crate::agent_chat::AccountRef;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Versão do contrato JSON de fonte vinculada.
pub const SOURCE_SCHEMA_VERSION: i64 = 1;

/// Tipo de origem remota vinculada a um projeto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    GitHub,
    Drive,
}

/// Fonte vinculada a um projeto, sem tokens nem conteúdo.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRef {
    pub id: String,
    /// Chave do projeto. Não depende da pasta local.
    #[serde(rename = "projectId")]
    pub project_key: String,
    pub kind: SourceKind,
    pub account: AccountRef,
    /// Arquivo do Drive ou repositório do GitHub, pelo id.
    pub item_id: String,
    pub name: String,
    #[serde(default)]
    pub path: Option<String>,
    pub revision: String,
    pub mime_type: String,
    pub linked_at: i64,
    #[serde(default)]
    pub read_at: Option<i64>,
    /// Repositório como aparece hoje para a pessoa. O vínculo usa `item_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    /// Branch em que a revisão foi escolhida.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

/// Nomes e caminhos são da pessoa: não vão para o diagnóstico.
impl fmt::Debug for SourceRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceRef")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

/// Resultado de ler um contrato versionado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded<T> {
    Ok(T),
    /// Gravado por uma versão mais nova: não interpretar nem sobrescrever.
    Future(i64),
    Invalid,
}

impl<T> From<Option<T>> for Decoded<T> {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Invalid, Self::Ok)
    }
}

impl<T> Decoded<T> {
    /// O valor, se foi possível ler.
    pub fn ok(self) -> Option<T> {
        match self {
            Self::Ok(value) => Some(value),
            Self::Future(_) | Self::Invalid => None,
        }
    }
}

/// Lê um objeto com `schema`. Versão maior que `supported` não é interpretada.
pub(crate) fn versioned<T>(
    root: &Value,
    supported: i64,
    read: impl FnOnce(&Value) -> Decoded<T>,
) -> Decoded<T> {
    match root.get("schema").and_then(Value::as_i64) {
        Some(version) if version > supported => Decoded::Future(version),
        Some(version) if version >= 1 => read(root),
        _ => Decoded::Invalid,
    }
}

impl SourceRef {
    /// Contrato JSON com a versão.
    pub fn encode(&self) -> Result<Value, serde_json::Error> {
        let mut value = serde_json::to_value(self)?;
        if let Some(object) = value.as_object_mut() {
            object.insert("schema".to_string(), SOURCE_SCHEMA_VERSION.into());
        }
        Ok(value)
    }

    /// Aceita campos extras e não interpreta versões futuras.
    pub fn decode(root: &Value) -> Decoded<Self> {
        versioned(root, SOURCE_SCHEMA_VERSION, |value| {
            Self::deserialize(value).map_or(Decoded::Invalid, Decoded::Ok)
        })
    }

    /// No GitHub o item é o repositório: o caminho separa os arquivos dele.
    pub(super) fn same_item(&self, other: &Self) -> bool {
        self.account == other.account && self.item_id == other.item_id && self.path == other.path
    }
}

/// Estado da leitura ou verificação de uma fonte. Vazio com sucesso é [`SourceState::Ok`], nunca erro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceState {
    Ok,
    /// Sem rede. `copy_from` é a data da cópia guardada da mesma revisão, se houver.
    Offline {
        copy_from: Option<i64>,
    },
    Revoked,
    Removed,
    NoAccess,
    Unsupported,
    TooLarge,
    RateLimited {
        retry_after_secs: Option<u64>,
    },
    ReauthRequired,
    /// `reason` é uma chave estável, nunca texto vindo da origem.
    Failed {
        code: Option<u16>,
        reason: Option<&'static str>,
    },
}

impl SourceState {
    /// A resposta não chegou inteira, mas não há prova de falta de rede.
    pub(super) const NETWORK: &'static str = "network";
    /// O GitHub responde 409 quando o repositório ainda não tem commit.
    pub(super) const EMPTY_REPOSITORY: &'static str = "empty_repository";
    pub(super) const OFFLINE: Self = Self::Offline { copy_from: None };

    pub(super) const fn failed(reason: &'static str) -> Self {
        Self::Failed {
            code: None,
            reason: Some(reason),
        }
    }

    /// A origem negou o uso: nada desta fonte pode sair do computador.
    pub fn ends_access(self) -> bool {
        matches!(
            self,
            Self::Revoked | Self::Removed | Self::NoAccess | Self::ReauthRequired
        )
    }

    /// A resposta não chegou, com ou sem falta de rede confirmada.
    pub fn is_connection(self) -> bool {
        matches!(self, Self::Offline { .. })
            || matches!(self, Self::Failed { reason: Some(reason), .. } if reason == Self::NETWORK)
    }
}
