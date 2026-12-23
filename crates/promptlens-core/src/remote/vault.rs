//! Contas e tokens das origens no cofre do sistema.

use super::models::AccountRef;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

/// Texto secreto: nunca aparece em `Debug` nem em erro.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretText(String);

impl SecretText {
    /// Guarda o valor sem espaços nas pontas.
    pub fn new(value: &str) -> Self {
        Self(value.trim().to_string())
    }

    /// Valor em claro, só para o cabeçalho, o corpo da troca de token e o cofre.
    pub(super) fn expose(&self) -> &str {
        &self.0
    }

    /// Só ASCII visível pode ir em um cabeçalho.
    pub(super) fn is_sendable(&self) -> bool {
        !self.0.is_empty() && self.0.bytes().all(|byte| byte.is_ascii_graphic())
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// O cofre não respondeu. Sem detalhe, para não vazar nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultError;

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("remote.vault_unavailable")
    }
}

impl std::error::Error for VaultError {}

/// Cofre de segredos. A interface adapta o `SecretStore` da plataforma.
pub trait TokenVault: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, VaultError>;
    fn set(&self, key: &str, value: &str) -> Result<(), VaultError>;
    /// Remove o segredo. Inexistente não é erro.
    fn delete(&self, key: &str) -> Result<(), VaultError>;
}

/// Conta Google que autorizou documentos. O e-mail só sai do cofre para sugerir a conta no login.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriveAccount {
    pub id: String,
    pub name: String,
    pub email: String,
}

impl fmt::Debug for DriveAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DriveAccount(***)")
    }
}

/// Conta do GitHub usada como fonte. O login pode mudar de dono; o id não.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubAccount {
    pub id: String,
    pub login: String,
    #[serde(default)]
    pub scopes: Vec<String>,
}

impl fmt::Debug for GitHubAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GitHubAccount(***)")
    }
}

impl GitHubAccount {
    /// O OAuth clássico só lê repositórios privados com `repo`, que também escreve. A interface avisa.
    pub fn can_write(&self) -> bool {
        self.scopes
            .iter()
            .any(|scope| scope == "repo" || scope == "public_repo")
    }
}

/// Conta que o cofre sabe guardar.
pub(super) trait VaultAccount: Clone + Serialize + DeserializeOwned {
    const PROVIDER: &'static str;
    fn id(&self) -> &str;
    fn account_ref(&self) -> AccountRef {
        AccountRef::new(Self::PROVIDER, self.id())
    }
}

impl VaultAccount for DriveAccount {
    const PROVIDER: &'static str = "google-drive";
    fn id(&self) -> &str {
        &self.id
    }
}

impl VaultAccount for GitHubAccount {
    const PROVIDER: &'static str = "github";
    fn id(&self) -> &str {
        &self.id
    }
}

impl DriveAccount {
    /// Referência usada nos vínculos.
    pub fn reference(&self) -> AccountRef {
        self.account_ref()
    }
}

impl GitHubAccount {
    /// Referência usada nos vínculos.
    pub fn reference(&self) -> AccountRef {
        self.account_ref()
    }
}

/// Contas por origem. Cada conta ocupa entradas próprias, porque o cofre do Windows limita o tamanho de cada uma.
#[derive(Clone)]
pub(super) struct Accounts(pub Arc<dyn TokenVault>);

impl Accounts {
    fn key(provider: &str, part: &str, id: &str) -> String {
        format!("remote.{provider}.{part}.{id}")
    }

    fn ids(&self, provider: &str) -> Result<Vec<String>, VaultError> {
        match self.0.get(&format!("remote.{provider}.ids"))? {
            Some(text) => serde_json::from_str(&text).map_err(|_| VaultError),
            None => Ok(Vec::new()),
        }
    }

    fn set_ids(&self, provider: &str, ids: &[String]) -> Result<(), VaultError> {
        let key = format!("remote.{provider}.ids");
        if ids.is_empty() {
            return self.0.delete(&key);
        }
        let text = serde_json::to_string(ids).map_err(|_| VaultError)?;
        self.0.set(&key, &text)
    }

    /// Contas conectadas. A última usada fica no fim.
    pub fn all<A: VaultAccount>(&self) -> Result<Vec<A>, VaultError> {
        let mut out = Vec::new();
        for id in self.ids(A::PROVIDER)? {
            if let Some(text) = self.0.get(&Self::key(A::PROVIDER, "info", &id))? {
                out.push(serde_json::from_str(&text).map_err(|_| VaultError)?);
            }
        }
        Ok(out)
    }

    /// Conta conectada com este id.
    pub fn find<A: VaultAccount>(&self, account: &AccountRef) -> Result<Option<A>, VaultError> {
        if account.provider != A::PROVIDER {
            return Ok(None);
        }
        Ok(self
            .all::<A>()?
            .into_iter()
            .find(|saved| saved.account_ref() == *account))
    }

    /// Token guardado da conta: o de atualização no Google, o de acesso no GitHub.
    pub fn token(&self, account: &AccountRef) -> Result<Option<SecretText>, VaultError> {
        let known = self.ids(&account.provider)?.contains(&account.account);
        if !known {
            return Ok(None);
        }
        let key = Self::key(&account.provider, "token", &account.account);
        Ok(self.0.get(&key)?.map(|token| SecretText::new(&token)))
    }

    /// Troca só o token de uma conta já guardada.
    pub fn set_token(&self, account: &AccountRef, token: &SecretText) -> Result<(), VaultError> {
        let key = Self::key(&account.provider, "token", &account.account);
        self.0.set(&key, token.expose())
    }

    /// Guarda a conta e o token. Uma falha no meio não deixa token órfão.
    pub fn save<A: VaultAccount>(&self, account: &A, token: &SecretText) -> Result<(), VaultError> {
        let reference = account.account_ref();
        let info = serde_json::to_string(account).map_err(|_| VaultError)?;
        let known = self.ids(A::PROVIDER)?.iter().any(|id| id == account.id());
        let saved = self
            .set_token(&reference, token)
            .and_then(|()| {
                self.0
                    .set(&Self::key(A::PROVIDER, "info", account.id()), &info)
            })
            .and_then(|()| self.touch::<A>(account.id()));
        if saved.is_err() && !known {
            // O erro que importa já está em `saved`.
            let _ = self.remove(&reference);
        }
        saved
    }

    /// Marca a conta como a última usada.
    pub fn touch<A: VaultAccount>(&self, id: &str) -> Result<(), VaultError> {
        let mut ids = self.ids(A::PROVIDER)?;
        ids.retain(|saved| saved != id);
        ids.push(id.to_string());
        self.set_ids(A::PROVIDER, &ids)
    }

    /// Apaga token e conta. Tenta tudo antes de relatar falha.
    pub fn remove(&self, account: &AccountRef) -> Result<(), VaultError> {
        let (provider, id) = (&account.provider, &account.account);
        let token = self.0.delete(&Self::key(provider, "token", id));
        let info = self.0.delete(&Self::key(provider, "info", id));
        let ids = self.ids(provider).and_then(|mut ids| {
            ids.retain(|saved| saved != id);
            self.set_ids(provider, &ids)
        });
        token.and(info).and(ids)
    }
}
