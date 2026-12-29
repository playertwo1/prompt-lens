//! Fontes remotas dos projetos: contas, vínculos, leitura e revogação.
//!
//! Vincular não envia nada. O conteúdo só sai do computador como trecho escolhido, e
//! [`ProjectSources::check`] confirma o acesso antes de cada envio.

use super::cache::{SourceCache, SourceCipher};
use super::device::{DeviceLogin, DevicePrompt, Pace};
use super::drive::{DriveClient, RemoteItem, is_readable};
use super::excerpts::SourceAttachmentId;
use super::github::{
    GitHubBatchCache, GitHubClient, GitHubEndpoints, GitHubFolder, GitHubPage, GitHubRepo,
    file_name, is_linkable_path, is_sha, target,
};
use super::http::{BoxFuture, RemoteResult, TokenError, TokenSource, build_client};
use super::loopback::{Answer, Loopback, ReturnPage};
use super::models::{AccountRef, SourceKind, SourceRef, SourceState};
use super::oauth::{GoogleEndpoints, GoogleOAuth, Grant, OAuthError, Pkce, RandomSource, revoke};
use super::reader::{AccessGate, RemoteReader, SourceReadResult, SourceReader};
use super::sha256::hex;
use super::store::{SourceStore, StoreError, StoreLoadState};
use super::vault::{
    Accounts, DriveAccount, GitHubAccount, SecretText, TokenVault, VaultAccount, VaultError,
};
use super::{blocking, lock};
use crate::context::secrets::redact_secrets_detailed;
use reqwest::Client;
use std::collections::{BTreeSet, HashMap};
use std::fmt;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;
use tokio::task::JoinSet;

const CONSENT_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Folga para não usar um token que vence no caminho.
const EXPIRY_MARGIN_MS: i64 = 60_000;

/// Registros dos aplicativos. Sem o id, a origem fica "não configurada".
#[derive(Debug, Clone, Default)]
pub struct RemoteConfig {
    pub google_client_id: String,
    pub google_client_secret: Option<SecretText>,
    pub github_client_id: String,
}

/// Aviso com os ids das fontes cujo acesso acabou.
pub type OnBlocked = Arc<dyn Fn(&BTreeSet<String>) + Send + Sync>;

/// O que a plataforma e a interface fornecem.
#[derive(Clone)]
pub struct RemoteDeps {
    /// Pasta dos vínculos e das cópias cifradas.
    pub data_dir: PathBuf,
    pub vault: Arc<dyn TokenVault>,
    pub cipher: Arc<dyn SourceCipher>,
    pub random: Arc<dyn RandomSource>,
    /// Fontes cujo acesso acabou: quem guarda rascunhos retira os trechos delas. Roda fora da thread da interface.
    pub on_blocked: OnBlocked,
}

/// O cliente HTTP não pôde ser criado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteInitError;

impl fmt::Display for RemoteInitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("remote.init_failed")
    }
}

impl std::error::Error for RemoteInitError {}

/// Por que a conexão com o Drive não terminou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveFailure {
    NotConfigured,
    /// A pessoa cancelou no app ou no Google.
    Cancelled,
    /// O prazo do consentimento acabou.
    TimedOut,
    BrowserFailed,
    Unavailable,
    Offline,
    NothingPicked,
    WrongAccount,
    SaveFailed,
    Unexpected,
}

/// Por que uma etapa do GitHub não terminou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHubFailure {
    NotConfigured,
    Cancelled,
    Expired,
    Denied,
    /// O GitHub recusou o token: a conta foi encerrada aqui.
    Rejected,
    Offline,
    RateLimited,
    NoAccess,
    NotFound,
    /// Repositório sem nenhum commit.
    Empty,
    SaveFailed,
    Unexpected,
}

/// Por que o vínculo não foi gravado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkFailure {
    /// A conta saiu antes de vincular.
    AccountGone,
    /// Caminho protegido, revisão que não é um SHA completo ou lista vazia.
    Invalid,
    /// O disco recusou ou o arquivo é de uma versão mais nova.
    SaveFailed,
}

/// Como terminou a desconexão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisconnectOutcome {
    Done,
    /// Apagada daqui, mas o Google não confirmou a revogação.
    Unconfirmed,
    /// O cofre recusou apagar. Nada mais é lido nesta sessão.
    NotSaved,
}

/// Documento devolvido pelo seletor oficial, ainda não vinculado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveChoice {
    pub file_id: String,
    pub item: Option<RemoteItem>,
    pub state: SourceState,
    pub selected: bool,
}

impl DriveChoice {
    /// Só o que o app consegue ler pode ser vinculado.
    pub fn is_linkable(&self) -> bool {
        self.state == SourceState::Ok && self.item.is_some()
    }
}

/// Conta conectada e o que a pessoa escolheu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveConnection {
    pub account: DriveAccount,
    /// Vazio só na reconexão sem nova escolha.
    pub choices: Vec<DriveChoice>,
}

impl DriveConnection {
    /// Marca ou desmarca um documento vinculável.
    pub fn toggle(&mut self, file_id: &str) {
        for choice in &mut self.choices {
            if choice.file_id == file_id && choice.is_linkable() {
                choice.selected = !choice.selected;
            }
        }
    }
}

/// Arquivos escolhidos em uma revisão fixa.
#[derive(Debug, Clone)]
pub struct GitHubSelection {
    pub account: AccountRef,
    pub repo: GitHubRepo,
    pub branch: String,
    pub commit: String,
    pub paths: Vec<String>,
}

/// O que foi vinculado e o que ficou como estava.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubLinked {
    pub linked: Vec<SourceRef>,
    /// Já vinculados em outra revisão: a troca exige comparar e aprovar.
    pub other_revision: Vec<String>,
}

/// Resultado de procurar uma revisão mais nova de um arquivo do GitHub.
#[derive(Clone, PartialEq, Eq)]
pub enum SourceUpdate {
    Current,
    BranchGone,
    FileGone {
        commit: String,
    },
    Failed(SourceState),
    /// `text` vem com os segredos mascarados, para comparar com o conteúdo lido.
    Available {
        commit: String,
        text: String,
        truncated: bool,
    },
}

impl fmt::Debug for SourceUpdate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Current => f.write_str("Current"),
            Self::BranchGone => f.write_str("BranchGone"),
            Self::FileGone { commit } => write!(f, "FileGone({commit})"),
            Self::Failed(state) => write!(f, "Failed({state:?})"),
            Self::Available { commit, .. } => write!(f, "Available({commit})"),
        }
    }
}

/// O que a origem respondeu sobre os trechos prestes a sair do computador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SourceCheck {
    Ok,
    /// A permissão acabou, o item sumiu ou foi desvinculado: o trecho não pode ser enviado.
    Blocked,
    /// Não deu para confirmar agora. Nada é enviado.
    Unconfirmed,
}

/// De onde veio um trecho, para mostrar e citar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceOrigin {
    pub kind: SourceKind,
    /// Login do GitHub ou nome da conta Google. Nulo quando a conta não está mais conectada.
    pub account: Option<String>,
    pub container: Option<String>,
    pub path: String,
    pub revision: String,
}

/// Uma tentativa por vez: começar outra ou cancelar invalida a anterior.
struct Attempts(watch::Sender<u64>);

struct Attempt {
    id: u64,
    changes: watch::Receiver<u64>,
}

impl Attempts {
    fn new() -> Self {
        Self(watch::Sender::new(0))
    }

    fn begin(&self) -> Attempt {
        let changes = self.0.subscribe();
        let mut id = 0;
        self.0.send_modify(|current| {
            *current += 1;
            id = *current;
        });
        Attempt { id, changes }
    }

    fn cancel(&self) {
        self.0.send_modify(|current| *current += 1);
    }

    fn is_current(&self, id: u64) -> bool {
        *self.0.borrow() == id
    }
}

impl Attempt {
    async fn superseded(&mut self) {
        while *self.changes.borrow_and_update() == self.id {
            if self.changes.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Token curto do Google, só em memória.
struct AccessToken {
    token: SecretText,
    expires_at_ms: i64,
}

/// Endereços, relógio e prazos de produção. Só os testes trocam.
#[derive(Clone)]
pub(super) struct Environment {
    pub google: GoogleEndpoints,
    pub github: GitHubEndpoints,
    pub now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
    pub pace: Pace,
    pub consent_timeout: Duration,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            google: GoogleEndpoints::default(),
            github: GitHubEndpoints::default(),
            now_ms: Arc::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |now| i64::try_from(now.as_millis()).unwrap_or(i64::MAX))
            }),
            pace: Pace::default(),
            consent_timeout: CONSENT_TIMEOUT,
        }
    }
}

/// Contas, tokens e clientes HTTP.
struct Core {
    client: Client,
    google: Option<GoogleOAuth>,
    github_client_id: Mutex<Option<String>>,
    env: Environment,
    accounts: Accounts,
    gate: Arc<AccessGate>,
    access: Mutex<HashMap<AccountRef, AccessToken>>,
    /// Uma renovação por vez: quem espera reaproveita o token novo.
    renewing: tokio::sync::Mutex<()>,
}

impl Core {
    fn drive(self: &Arc<Self>, account: &AccountRef) -> DriveClient {
        let token = Arc::new(DriveTokens {
            core: self.clone(),
            account: account.clone(),
        });
        DriveClient::new(self.client.clone(), token, &self.env.google.drive)
    }

    fn github(self: &Arc<Self>, account: &AccountRef) -> GitHubClient {
        let token = Arc::new(GitHubTokens {
            accounts: self.accounts.clone(),
            account: account.clone(),
        });
        GitHubClient::new(self.client.clone(), token, &self.env.github.api)
    }

    fn remember(&self, account: &AccountRef, grant: &Grant) {
        let token = AccessToken {
            token: grant.access.clone(),
            expires_at_ms: (self.env.now_ms)() + grant.expires_in_secs * 1000 - EXPIRY_MARGIN_MS,
        };
        lock(&self.access).insert(account.clone(), token);
    }

    /// Token ainda válido que a origem não acabou de recusar.
    fn remembered(
        &self,
        account: &AccountRef,
        rejected: Option<&SecretText>,
    ) -> Option<SecretText> {
        let now = (self.env.now_ms)();
        lock(&self.access)
            .get(account)
            .filter(|saved| saved.expires_at_ms > now && Some(&saved.token) != rejected)
            .map(|saved| saved.token.clone())
    }

    async fn renew(
        self: &Arc<Self>,
        account: &AccountRef,
        rejected: Option<&SecretText>,
    ) -> Result<Option<SecretText>, TokenError> {
        let _turn = self.renewing.lock().await;
        if let Some(token) = self.remembered(account, rejected) {
            return Ok(Some(token));
        }
        let google = self.google.as_ref().ok_or(TokenError::Unavailable)?;
        let epoch = self.gate.epoch(account);
        let (accounts, reference) = (self.accounts.clone(), account.clone());
        let refresh = blocking(move || accounts.token(&reference))
            .await
            .map_err(|_| TokenError::Unavailable)?;
        let Some(refresh) = refresh else {
            return Ok(None);
        };
        let grant = match google.refresh(&refresh).await {
            Ok(grant) => grant,
            Err(OAuthError::Rejected) => return Ok(None),
            Err(OAuthError::Offline) => return Err(TokenError::Offline),
            Err(OAuthError::NotConfigured | OAuthError::Unavailable) => {
                return Err(TokenError::Unavailable);
            }
        };
        let (core, account) = (self.clone(), account.clone());
        blocking(move || {
            core.gate.exclusive(|| {
                // A conta saiu enquanto o Google respondia: o token novo não pode voltar para ela.
                if core.gate.epoch(&account) != epoch {
                    return Err(TokenError::Unavailable);
                }
                if let Some(rotated) = &grant.refresh {
                    core.accounts
                        .set_token(&account, rotated)
                        .map_err(|_| TokenError::Unavailable)?;
                }
                core.remember(&account, &grant);
                Ok(Some(grant.access))
            })
        })
        .await
    }
}

struct DriveTokens {
    core: Arc<Core>,
    account: AccountRef,
}

impl TokenSource for DriveTokens {
    fn token<'a>(
        &'a self,
        rejected: Option<&'a SecretText>,
    ) -> BoxFuture<'a, Result<Option<SecretText>, TokenError>> {
        Box::pin(self.core.renew(&self.account, rejected))
    }
}

struct GitHubTokens {
    accounts: Accounts,
    account: AccountRef,
}

impl TokenSource for GitHubTokens {
    fn token<'a>(
        &'a self,
        rejected: Option<&'a SecretText>,
    ) -> BoxFuture<'a, Result<Option<SecretText>, TokenError>> {
        Box::pin(async move {
            // O GitHub não renova token sem a pessoa.
            if rejected.is_some() {
                return Ok(None);
            }
            let (accounts, account) = (self.accounts.clone(), self.account.clone());
            blocking(move || accounts.token(&account))
                .await
                .map_err(|_| TokenError::Unavailable)
        })
    }
}

/// Token recém-recebido, antes de a conta existir no cofre.
struct FreshToken(SecretText);

impl TokenSource for FreshToken {
    fn token<'a>(
        &'a self,
        rejected: Option<&'a SecretText>,
    ) -> BoxFuture<'a, Result<Option<SecretText>, TokenError>> {
        let token = rejected.is_none().then(|| self.0.clone());
        Box::pin(std::future::ready(Ok(token)))
    }
}

struct Inner {
    core: Arc<Core>,
    store: Arc<SourceStore>,
    cache: Arc<SourceCache>,
    reader: SourceReader,
    random: Arc<dyn RandomSource>,
    on_blocked: OnBlocked,
    health: Mutex<HashMap<String, SourceState>>,
    drive_attempts: Attempts,
    github_attempts: Attempts,
}

/// Fontes remotas dos projetos. Clonar é barato e compartilha o estado.
///
/// As funções assíncronas precisam de um runtime Tokio. As síncronas que tocam disco ou cofre dizem isso.
#[derive(Clone)]
pub struct ProjectSources {
    inner: Arc<Inner>,
}

impl ProjectSources {
    /// Abre os vínculos gravados em `deps.data_dir`. Lê o disco.
    pub fn open(config: RemoteConfig, deps: RemoteDeps) -> Result<Self, RemoteInitError> {
        Self::open_in(config, deps, Environment::default())
    }

    pub(super) fn open_in(
        config: RemoteConfig,
        deps: RemoteDeps,
        env: Environment,
    ) -> Result<Self, RemoteInitError> {
        let client = build_client().map_err(|_| RemoteInitError)?;
        let configured = |id: &str| {
            Some(id.trim().to_string())
                .filter(|id| !id.is_empty() && !id.chars().any(char::is_whitespace))
        };
        let core = Arc::new(Core {
            google: configured(&config.google_client_id).map(|client_id| GoogleOAuth {
                client: client.clone(),
                client_id,
                client_secret: config
                    .google_client_secret
                    .filter(|secret| !secret.expose().is_empty()),
                endpoints: env.google.clone(),
            }),
            github_client_id: Mutex::new(configured(&config.github_client_id)),
            client,
            env,
            accounts: Accounts(deps.vault),
            gate: Arc::default(),
            access: Mutex::default(),
            renewing: tokio::sync::Mutex::default(),
        });
        let store = Arc::new(SourceStore::open(deps.data_dir.join("sources.json")));
        let cache = Arc::new(SourceCache::new(deps.data_dir.join("cache"), deps.cipher));
        let remote_core = core.clone();
        let reader = SourceReader {
            remote: Arc::new(move |source| {
                Some(match source.kind {
                    SourceKind::Drive => RemoteReader::Drive(remote_core.drive(&source.account)),
                    SourceKind::GitHub => RemoteReader::GitHub(remote_core.github(&source.account)),
                })
            }),
            cache: cache.clone(),
            store: store.clone(),
            gate: core.gate.clone(),
            now_ms: core.env.now_ms.clone(),
        };
        Ok(Self {
            inner: Arc::new(Inner {
                core,
                store,
                cache,
                reader,
                random: deps.random,
                on_blocked: deps.on_blocked,
                health: Mutex::default(),
                drive_attempts: Attempts::new(),
                github_attempts: Attempts::new(),
            }),
        })
    }

    // --- Estado ---

    /// Há client id do Google. Sem ele, conectar devolve [`DriveFailure::NotConfigured`].
    pub fn is_drive_configured(&self) -> bool {
        self.inner.core.google.is_some()
    }

    /// Há client id do GitHub para o fluxo de dispositivo. Um token colado funciona sem ele.
    pub fn is_github_login_configured(&self) -> bool {
        lock(&self.inner.core.github_client_id).is_some()
    }

    /// Atualiza ou limpa o client id público do GitHub para o fluxo de dispositivo.
    /// Passar `None` ou string vazia desabilita o fluxo de dispositivo até que outro id seja definido.
    pub fn set_github_client_id(&self, client_id: Option<&str>) {
        let normalized = client_id
            .map(str::trim)
            .filter(|id| !id.is_empty() && !id.chars().any(char::is_whitespace))
            .map(str::to_string);
        *lock(&self.inner.core.github_client_id) = normalized;
    }

    /// Como o arquivo de vínculos foi encontrado ao abrir.
    pub fn load_state(&self) -> &StoreLoadState {
        self.inner.store.load_state()
    }

    /// Vínculos deste projeto. Outro projeto não os vê.
    pub fn sources_for(&self, project_key: &str) -> Vec<SourceRef> {
        self.inner.store.list_for(project_key)
    }

    /// Último estado conhecido da fonte, para a lista avisar sem abrir cada documento.
    pub fn health(&self, source_id: &str) -> Option<SourceState> {
        lock(&self.inner.health).get(source_id).copied()
    }

    /// Contas Google conectadas, a última usada no fim. Lê o cofre.
    pub fn drive_accounts(&self) -> Result<Vec<DriveAccount>, VaultError> {
        self.inner.core.accounts.all()
    }

    /// Contas do GitHub conectadas, a última usada no fim. Lê o cofre.
    pub fn github_accounts(&self) -> Result<Vec<GitHubAccount>, VaultError> {
        self.inner.core.accounts.all()
    }

    /// Marca a conta do GitHub como a última usada. Grava no cofre.
    pub fn select_github_account(&self, account: &GitHubAccount) -> Result<(), VaultError> {
        let core = &self.inner.core;
        core.gate.exclusive(
            || match core.accounts.find::<GitHubAccount>(&account.reference())? {
                Some(_) => core.accounts.touch::<GitHubAccount>(&account.id),
                None => Err(VaultError),
            },
        )
    }

    /// Conta, caminho e revisão de uma fonte. Lê o cofre.
    pub fn origin(&self, source: &SourceRef) -> SourceOrigin {
        let accounts = &self.inner.core.accounts;
        // Cofre fora do ar equivale a conta desconhecida: a origem continua citável.
        let account = match source.kind {
            SourceKind::Drive => accounts
                .find::<DriveAccount>(&source.account)
                .ok()
                .flatten()
                .map(|account| account.name),
            SourceKind::GitHub => accounts
                .find::<GitHubAccount>(&source.account)
                .ok()
                .flatten()
                .map(|account| account.login),
        };
        SourceOrigin {
            kind: source.kind,
            account,
            container: source.container.clone(),
            path: source.path.clone().unwrap_or_else(|| source.name.clone()),
            revision: source.revision.clone(),
        }
    }

    // --- Google Drive ---

    /// Abre o consentimento e o seletor oficial no navegador e espera a volta. `reconnect` mantém a conta e só
    /// oferece os documentos já vinculados. Começar outra conexão ou [`Self::cancel_drive`] encerra esta.
    pub async fn connect_drive(
        &self,
        reconnect: Option<AccountRef>,
        page: ReturnPage,
        open_browser: impl FnOnce(&str) -> bool + Send + 'static,
    ) -> Result<DriveConnection, DriveFailure> {
        let google = self
            .inner
            .core
            .google
            .clone()
            .ok_or(DriveFailure::NotConfigured)?;
        let mut attempt = self.inner.drive_attempts.begin();
        let id = attempt.id;
        tokio::select! {
            biased;
            () = attempt.superseded() => Err(DriveFailure::Cancelled),
            result = self.authorize_drive(google, reconnect, page, open_browser, id) => result,
        }
    }

    /// Desiste da conexão em andamento. A porta fecha e uma resposta tardia não tem quem a receba.
    pub fn cancel_drive(&self) {
        self.inner.drive_attempts.cancel();
    }

    async fn authorize_drive(
        &self,
        google: GoogleOAuth,
        reconnect: Option<AccountRef>,
        page: ReturnPage,
        open_browser: impl FnOnce(&str) -> bool + Send + 'static,
        attempt: u64,
    ) -> Result<DriveConnection, DriveFailure> {
        let pkce = Pkce::new(&*self.inner.random).map_err(|_| DriveFailure::Unavailable)?;
        let (mut email, mut linked) = (None, Vec::new());
        if let Some(account) = reconnect.clone() {
            linked = self
                .account_sources(&account)
                .into_iter()
                .map(|source| source.item_id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let accounts = self.inner.core.accounts.clone();
            // Sem a dica, a pessoa escolhe a conta na tela do Google e ela é conferida na volta.
            email = blocking(move || accounts.find::<DriveAccount>(&account))
                .await
                .ok()
                .flatten()
                .map(|account| account.email);
        }
        let loopback = Loopback::bind()
            .await
            .map_err(|_| DriveFailure::Unavailable)?;
        let redirect_uri = loopback.redirect_uri();
        let url = google
            .authorize_url(&redirect_uri, &pkce, email.as_deref(), &linked)
            .map_err(drive_failure)?;
        if !blocking(move || open_browser(&url)).await {
            return Err(DriveFailure::BrowserFailed);
        }
        let answer = tokio::time::timeout(
            self.inner.core.env.consent_timeout,
            loopback.answer(&pkce.state, &page),
        )
        .await
        .map_err(|_| DriveFailure::TimedOut)?;
        let (code, picked) = match answer {
            Answer::Code { code, picked } => (code, picked),
            Answer::Denied => return Err(DriveFailure::Cancelled),
            Answer::Failed => return Err(DriveFailure::Unavailable),
        };
        let grant = google
            .exchange(&code, &pkce.verifier, &redirect_uri)
            .await
            .map_err(drive_failure)?;
        let refresh = grant.refresh.clone().ok_or(DriveFailure::Unavailable)?;
        let client = DriveClient::new(
            self.inner.core.client.clone(),
            Arc::new(FreshToken(grant.access.clone())),
            &self.inner.core.env.google.drive,
        );
        let account = client.user().await.map_err(|state| {
            if state.is_connection() {
                DriveFailure::Offline
            } else {
                DriveFailure::Unexpected
            }
        })?;
        let wanted = reconnect.is_some();
        if reconnect.is_some_and(|wanted| wanted != account.reference()) {
            return Err(DriveFailure::WrongAccount);
        }
        let (sources, saved, reference) = (self.clone(), account.clone(), account.reference());
        blocking(move || {
            sources.commit_account(
                &sources.inner.drive_attempts,
                attempt,
                &saved,
                &refresh,
                || {
                    sources.inner.core.remember(&reference, &grant);
                },
            )
        })
        .await
        .map_err(|error| match error {
            CommitError::Superseded => DriveFailure::Cancelled,
            CommitError::Vault => DriveFailure::SaveFailed,
        })?;
        if picked.is_empty() && !wanted {
            return Err(DriveFailure::NothingPicked);
        }
        Ok(DriveConnection {
            account,
            choices: choices(&client, picked).await,
        })
    }

    /// Vincula os documentos marcados. Um documento já vinculado ao projeto mantém o mesmo vínculo.
    pub async fn link_drive(
        &self,
        project_key: &str,
        connection: &DriveConnection,
    ) -> Result<Vec<SourceRef>, LinkFailure> {
        let account = connection.account.reference();
        let known = self.sources_for(project_key);
        let now = (self.inner.core.env.now_ms)();
        let mut links = Vec::new();
        for choice in &connection.choices {
            let Some(item) = choice
                .item
                .as_ref()
                .filter(|_| choice.selected && choice.is_linkable())
            else {
                continue;
            };
            let existing = known
                .iter()
                .find(|source| source.account == account && source.item_id == choice.file_id);
            links.push(SourceRef {
                id: self.link_id(existing)?,
                project_key: project_key.to_string(),
                kind: SourceKind::Drive,
                account: account.clone(),
                item_id: choice.file_id.clone(),
                name: item.name.clone(),
                path: None,
                revision: item.revision.clone(),
                mime_type: item.mime_type.clone(),
                linked_at: existing.map_or(now, |source| source.linked_at),
                read_at: existing.and_then(|source| source.read_at),
                container: None,
                branch: None,
            });
        }
        self.link::<DriveAccount>(account, links).await
    }

    /// Desconecta a conta neste computador e pede a revogação ao Google. Sair da tela não deixa isso pela metade.
    pub async fn disconnect_drive(&self, account: &DriveAccount) -> DisconnectOutcome {
        self.cancel_drive();
        let (sources, account) = (self.clone(), account.reference());
        let work = tokio::spawn(async move {
            let (ending, reference) = (sources.clone(), account.clone());
            let (token, removed) = blocking(move || {
                let core = &ending.inner.core;
                let saved = core.accounts.token(&reference).ok().flatten();
                let token = saved.or_else(|| core.remembered(&reference, None));
                (token, ending.remove_account(&reference))
            })
            .await;
            let core = &sources.inner.core;
            let confirmed = match token {
                Some(token) => revoke(&core.client, &core.env.google.revoke, &token).await,
                None => false,
            };
            match (removed, confirmed) {
                (false, _) => DisconnectOutcome::NotSaved,
                (true, false) => DisconnectOutcome::Unconfirmed,
                (true, true) => DisconnectOutcome::Done,
            }
        });
        work.await.unwrap_or(DisconnectOutcome::NotSaved)
    }

    // --- GitHub ---

    /// Fluxo de dispositivo oficial. `on_prompt` mostra o código que a pessoa digita no GitHub.
    pub async fn sign_in_github(
        &self,
        on_prompt: impl FnOnce(DevicePrompt),
    ) -> Result<GitHubAccount, GitHubFailure> {
        let core = &self.inner.core;
        let client_id = lock(&core.github_client_id)
            .clone()
            .ok_or(GitHubFailure::NotConfigured)?;
        let login = DeviceLogin {
            client: core.client.clone(),
            base: core.env.github.login.clone(),
            client_id,
            pace: core.env.pace.clone(),
        };
        self.enter_github(async move { login.run(on_prompt).await })
            .await
    }

    /// Token refinado criado pela pessoa no GitHub. Vai direto para o cofre.
    pub async fn use_github_token(
        &self,
        token: SecretText,
    ) -> Result<GitHubAccount, GitHubFailure> {
        self.enter_github(std::future::ready(Ok(token))).await
    }

    /// Desiste do login em andamento. Quem já estava conectado continua.
    pub fn cancel_github(&self) {
        self.inner.github_attempts.cancel();
    }

    async fn enter_github(
        &self,
        token: impl Future<Output = Result<SecretText, GitHubFailure>>,
    ) -> Result<GitHubAccount, GitHubFailure> {
        let mut attempt = self.inner.github_attempts.begin();
        let id = attempt.id;
        let enter = async {
            let token = token.await?;
            if !token.is_sendable() {
                return Err(GitHubFailure::Rejected);
            }
            let core = &self.inner.core;
            let fresh = Arc::new(FreshToken(token.clone()));
            let account = GitHubClient::new(core.client.clone(), fresh, &core.env.github.api)
                .user()
                .await
                .map_err(github_failure)?;
            let (sources, saved) = (self.clone(), account.clone());
            blocking(move || {
                sources.commit_account(&sources.inner.github_attempts, id, &saved, &token, || {})
            })
            .await
            .map_err(|error| match error {
                CommitError::Superseded => GitHubFailure::Cancelled,
                CommitError::Vault => GitHubFailure::SaveFailed,
            })?;
            Ok(account)
        };
        tokio::select! {
            biased;
            () = attempt.superseded() => Err(GitHubFailure::Cancelled),
            result = enter => result,
        }
    }

    /// Repositórios ao alcance da conta, uma página por vez a partir de 1.
    pub async fn github_repositories(
        &self,
        account: &AccountRef,
        page: u32,
    ) -> Result<GitHubPage<GitHubRepo>, GitHubFailure> {
        let client = self.inner.core.github(account);
        self.browse(account, client.repositories(page)).await
    }

    /// Branches do repositório, uma página por vez a partir de 1.
    pub async fn github_branches(
        &self,
        account: &AccountRef,
        repo_id: u64,
        page: u32,
    ) -> Result<GitHubPage<String>, GitHubFailure> {
        let client = self.inner.core.github(account);
        self.browse(account, client.branches(repo_id, page)).await
    }

    /// Commit atual da branch, a revisão que fica fixada.
    pub async fn github_head(
        &self,
        account: &AccountRef,
        repo_id: u64,
        branch: &str,
    ) -> Result<String, GitHubFailure> {
        let client = self.inner.core.github(account);
        self.browse(account, client.head(repo_id, branch)).await
    }

    /// Uma pasta, um nível por vez. Na raiz, `sha` é o commit e `path` é vazio; abaixo, os da entrada.
    pub async fn github_folder(
        &self,
        account: &AccountRef,
        repo_id: u64,
        sha: &str,
        path: &str,
    ) -> Result<GitHubFolder, GitHubFailure> {
        let client = self.inner.core.github(account);
        self.browse(account, client.folder(repo_id, sha, path))
            .await
    }

    /// Vincula os arquivos na revisão escolhida. Um arquivo já vinculado em outra revisão fica como está: a troca
    /// só acontece depois da comparação, em [`Self::approve_update`].
    pub async fn link_github(
        &self,
        project_key: &str,
        selection: &GitHubSelection,
    ) -> Result<GitHubLinked, LinkFailure> {
        let paths: BTreeSet<&String> = selection.paths.iter().collect();
        if paths.is_empty()
            || !is_sha(&selection.commit)
            || !paths.iter().all(|path| is_linkable_path(path))
        {
            return Err(LinkFailure::Invalid);
        }
        let known = self.sources_for(project_key);
        let now = (self.inner.core.env.now_ms)();
        let item_id = selection.repo.id.to_string();
        let (mut links, mut other_revision) = (Vec::new(), Vec::new());
        for path in paths {
            let existing = known.iter().find(|source| {
                source.account == selection.account
                    && source.item_id == item_id
                    && source.path.as_ref() == Some(path)
            });
            if existing.is_some_and(|source| source.revision != selection.commit) {
                other_revision.push(path.clone());
                continue;
            }
            links.push(SourceRef {
                id: self.link_id(existing)?,
                project_key: project_key.to_string(),
                kind: SourceKind::GitHub,
                account: selection.account.clone(),
                item_id: item_id.clone(),
                name: file_name(path).to_string(),
                path: Some(path.clone()),
                revision: selection.commit.clone(),
                mime_type: "text/plain".to_string(),
                linked_at: existing.map_or(now, |source| source.linked_at),
                read_at: existing.and_then(|source| source.read_at),
                container: Some(selection.repo.full_name.clone()),
                branch: Some(selection.branch.clone()),
            });
        }
        let linked = self
            .link::<GitHubAccount>(selection.account.clone(), links)
            .await?;
        Ok(GitHubLinked {
            linked,
            other_revision,
        })
    }

    /// Compara a revisão vinculada com o começo atual da branch. Nada muda até [`Self::approve_update`].
    pub async fn find_update(&self, source: &SourceRef) -> SourceUpdate {
        let Some(source) = self.current(source) else {
            return SourceUpdate::Failed(SourceState::Revoked);
        };
        let epoch = self.inner.core.gate.epoch(&source.account);
        let update = self.look_for_update(&source).await;
        let failure = match update {
            Ok(update) => return update,
            Err(state) => state,
        };
        let sources = self.clone();
        blocking(move || sources.settle(&source, failure, epoch)).await;
        SourceUpdate::Failed(failure)
    }

    async fn look_for_update(&self, source: &SourceRef) -> RemoteResult<SourceUpdate> {
        let (SourceKind::GitHub, Some(branch), Ok((repo_id, path))) =
            (source.kind, source.branch.as_deref(), target(source))
        else {
            return Err(SourceState::Unsupported);
        };
        let client = self.inner.core.github(&source.account);
        // O repositório responde primeiro: só assim um 404 seguinte quer dizer "a branch não existe mais".
        if !client.repository(repo_id).await?.can_read {
            return Err(SourceState::NoAccess);
        }
        let commit = match client.head(repo_id, branch).await {
            Err(SourceState::Removed) => return Ok(SourceUpdate::BranchGone),
            head => head?,
        };
        if commit == source.revision {
            return Ok(SourceUpdate::Current);
        }
        let text = match client.file(repo_id, path, &commit).await {
            Err(SourceState::Removed) => return Ok(SourceUpdate::FileGone { commit }),
            // O arquivo novo ficar ilegível não encerra o acesso à revisão atual.
            Err(SourceState::NoAccess) => return Ok(SourceUpdate::Failed(SourceState::NoAccess)),
            text => text?,
        };
        let truncated = text.truncated;
        let text = blocking(move || redact_secrets_detailed(&text.text).text).await;
        Ok(SourceUpdate::Available {
            commit,
            text,
            truncated,
        })
    }

    /// A pessoa aprovou a revisão comparada a partir de `source`. Falso também quando o vínculo mudou depois da
    /// comparação. Trechos já no rascunho continuam com a revisão em que foram lidos.
    pub async fn approve_update(&self, source: &SourceRef, commit: &str) -> bool {
        if source.kind != SourceKind::GitHub || !is_sha(commit) {
            return false;
        }
        let inner = self.inner.clone();
        let (expected, commit) = (source.clone(), commit.to_string());
        blocking(move || {
            inner.core.gate.exclusive(|| {
                let Some(current) = inner.store.find(&expected.project_key, &expected.id) else {
                    return false;
                };
                let updated = SourceRef {
                    revision: commit,
                    read_at: None,
                    ..current
                };
                inner
                    .store
                    .replace(&updated, &expected.revision)
                    .unwrap_or(false)
            })
        })
        .await
    }

    /// Tira a conta deste computador: token, cópias e trechos em rascunho. Nada muda no GitHub, onde a pessoa
    /// revoga o acesso pelo site. Falso quando o cofre recusou apagar.
    pub async fn disconnect_github(&self, account: &GitHubAccount) -> bool {
        self.cancel_github();
        let (sources, account) = (self.clone(), account.reference());
        blocking(move || sources.remove_account(&account)).await
    }

    // --- Leitura e envio ---

    /// Lê a fonte na origem, com os segredos mascarados. Sem rede, só entrega a cópia da mesma revisão quando
    /// `allow_stale` vem de uma escolha da pessoa.
    pub async fn read(&self, source: &SourceRef, allow_stale: bool) -> SourceReadResult {
        let Some(source) = self.current(source) else {
            return SourceReadResult::empty(SourceState::Revoked, source.clone());
        };
        let epoch = self.inner.core.gate.epoch(&source.account);
        let mut result = self.inner.reader.read(&source, allow_stale).await;
        let sources = self.clone();
        blocking(move || {
            if !result.discarded {
                sources.settle(&source, result.state, epoch);
            }
            if let Some(content) = result.content.take() {
                let report = redact_secrets_detailed(&content);
                (result.content, result.masked) = (Some(report.text), report.count);
            }
            result
        })
        .await
    }

    /// Confere na origem cada fonte citada pelos anexos. Chame antes de todo envio; só [`SourceCheck::Ok`] libera.
    /// Anexos comuns são ignorados.
    pub async fn check(&self, attachment_ids: &[String]) -> SourceCheck {
        let mut used: HashMap<String, bool> = HashMap::new();
        for id in attachment_ids {
            match SourceAttachmentId::parse(id) {
                Some(id) => *used.entry(id.source_id).or_insert(true) &= id.stale_accepted,
                None if id.starts_with(SourceAttachmentId::PREFIX) => return SourceCheck::Blocked,
                None => {}
            }
        }
        let batch = Arc::new(GitHubBatchCache::default());
        let mut checks = JoinSet::new();
        for (source_id, stale_accepted) in used {
            let sources = self.clone();
            let batch = batch.clone();
            checks.spawn(async move { sources.check_one(source_id, stale_accepted, batch).await });
        }
        let mut worst = SourceCheck::Ok;
        while let Some(check) = checks.join_next().await {
            worst = worst.max(check.unwrap_or(SourceCheck::Unconfirmed));
        }
        worst
    }

    async fn check_one(
        &self,
        source_id: String,
        stale_accepted: bool,
        batch: Arc<GitHubBatchCache>,
    ) -> SourceCheck {
        let source = self
            .inner
            .store
            .all()
            .into_iter()
            .find(|source| source.id == source_id);
        let Some(source) = source else {
            let sources = self.clone();
            blocking(move || (sources.inner.on_blocked)(&BTreeSet::from([source_id]))).await;
            return SourceCheck::Blocked;
        };
        let epoch = self.inner.core.gate.epoch(&source.account);
        let state = self.inner.reader.check(&source, Some(batch)).await;
        let sources = self.clone();
        blocking(move || {
            sources.settle(&source, state, epoch);
            match state {
                SourceState::Ok => SourceCheck::Ok,
                state if state.ends_access() => SourceCheck::Blocked,
                SourceState::Offline { .. }
                    if stale_accepted && sources.inner.cache.get(&source).is_some() =>
                {
                    SourceCheck::Ok
                }
                _ => SourceCheck::Unconfirmed,
            }
        })
        .await
    }

    /// Retira o vínculo, a cópia e os trechos em rascunho. O original não é tocado e nenhuma requisição sai.
    pub async fn unlink(&self, source: &SourceRef) -> bool {
        let (sources, source) = (self.clone(), source.clone());
        blocking(move || sources.unlink_now(&source)).await
    }

    /// O projeto foi esquecido: os vínculos dele vão junto. Falso se algum não pôde ser gravado.
    pub async fn forget_project(&self, project_key: &str) -> bool {
        let (sources, project_key) = (self.clone(), project_key.to_string());
        blocking(move || {
            let mut saved = true;
            for source in sources.sources_for(&project_key) {
                saved &= sources.unlink_now(&source);
            }
            saved
        })
        .await
    }

    /// Mesmo que o disco recuse a gravação, nada desta fonte continua pronto para envio.
    fn unlink_now(&self, source: &SourceRef) -> bool {
        let inner = &self.inner;
        let removed = inner.core.gate.exclusive(|| {
            inner.cache.purge(source);
            inner.store.unlink(&source.project_key, &source.id)
        });
        if removed != Ok(false) {
            lock(&inner.health).remove(&source.id);
            (inner.on_blocked)(&BTreeSet::from([source.id.clone()]));
        }
        removed.is_ok()
    }

    /// O vínculo como está gravado agora, no projeto dele.
    fn current(&self, source: &SourceRef) -> Option<SourceRef> {
        self.inner.store.find(&source.project_key, &source.id)
    }

    fn account_sources(&self, account: &AccountRef) -> Vec<SourceRef> {
        let mut sources = self.inner.store.all();
        sources.retain(|source| source.account == *account);
        sources
    }

    /// Id do vínculo existente ou um novo.
    fn link_id(&self, existing: Option<&SourceRef>) -> Result<String, LinkFailure> {
        if let Some(existing) = existing {
            return Ok(existing.id.clone());
        }
        let mut bytes = [0; 16];
        self.inner
            .random
            .fill(&mut bytes)
            .map_err(|_| LinkFailure::SaveFailed)?;
        Ok(hex(&bytes))
    }

    async fn link<A: VaultAccount>(
        &self,
        account: AccountRef,
        links: Vec<SourceRef>,
    ) -> Result<Vec<SourceRef>, LinkFailure> {
        let inner = self.inner.clone();
        blocking(move || {
            inner.core.gate.exclusive(|| {
                match inner.core.accounts.find::<A>(&account) {
                    Ok(Some(_)) => {}
                    Ok(None) => return Err(LinkFailure::AccountGone),
                    Err(VaultError) => return Err(LinkFailure::SaveFailed),
                }
                if links.is_empty() {
                    return Ok(links);
                }
                inner
                    .store
                    .link(&links)
                    .map_err(|(StoreError::ReadOnly | StoreError::Io)| LinkFailure::SaveFailed)?;
                let mut health = lock(&inner.health);
                for source in &links {
                    inner.cache.restore(source);
                    health.insert(source.id.clone(), SourceState::Ok);
                }
                Ok(links)
            })
        })
        .await
    }

    /// Navegação no GitHub. Um token recusado encerra a conta; resposta de uma conta que saiu é ignorada.
    async fn browse<T>(
        &self,
        account: &AccountRef,
        request: impl Future<Output = RemoteResult<T>>,
    ) -> Result<T, GitHubFailure> {
        let epoch = self.inner.core.gate.epoch(account);
        let result = request.await;
        if self.inner.core.gate.epoch(account) != epoch {
            return Err(GitHubFailure::Cancelled);
        }
        if matches!(result, Err(SourceState::ReauthRequired)) {
            let (sources, account) = (self.clone(), account.clone());
            blocking(move || sources.end_account(&account, Some(epoch))).await;
        }
        result.map_err(github_failure)
    }

    /// Guarda a conta autorizada, se o pedido ainda vale. A próxima leitura confirma cada item na origem.
    fn commit_account<A: VaultAccount>(
        &self,
        attempts: &Attempts,
        attempt: u64,
        account: &A,
        token: &SecretText,
        remember: impl FnOnce(),
    ) -> Result<(), CommitError> {
        let inner = &self.inner;
        let reference = account.account_ref();
        inner.core.gate.exclusive(|| {
            if !attempts.is_current(attempt) {
                return Err(CommitError::Superseded);
            }
            inner
                .core
                .accounts
                .save(account, token)
                .map_err(|VaultError| CommitError::Vault)?;
            inner.core.gate.advance(&reference);
            inner.cache.restore_account(&reference);
            remember();
            Ok(())
        })?;
        let mut health = lock(&inner.health);
        for source in self.account_sources(&reference) {
            health.remove(&source.id);
        }
        Ok(())
    }

    fn remove_account(&self, account: &AccountRef) -> bool {
        self.end_account(account, None);
        let core = &self.inner.core;
        core.gate
            .exclusive(|| core.accounts.remove(account))
            .is_ok()
    }

    /// Nada desta conta sai mais do computador: cópias apagadas, trechos retirados e respostas em voo ignoradas.
    /// Com `epoch`, só vale se a conta ainda for a da resposta que motivou o encerramento.
    fn end_account(&self, account: &AccountRef, epoch: Option<u64>) {
        let inner = &self.inner;
        let ended = inner.core.gate.exclusive(|| {
            if epoch.is_some_and(|epoch| inner.core.gate.epoch(account) != epoch) {
                return false;
            }
            inner.core.gate.advance(account);
            inner.cache.mark_account_revoked(account);
            lock(&inner.core.access).remove(account);
            true
        });
        if ended {
            self.report(
                self.account_sources(account).into_iter(),
                SourceState::ReauthRequired,
            );
        }
    }

    /// O acesso é da conta ao item: quando acaba, vale para todos os projetos que vinculam o mesmo item. Uma
    /// credencial recusada vale para a conta inteira.
    fn settle(&self, source: &SourceRef, state: SourceState, epoch: u64) {
        let inner = &self.inner;
        if state == SourceState::ReauthRequired {
            return self.end_account(&source.account, Some(epoch));
        }
        if !state.ends_access() {
            lock(&inner.health).insert(source.id.clone(), state);
            return;
        }
        let same: Vec<SourceRef> = self
            .account_sources(&source.account)
            .into_iter()
            .filter(|known| known.same_item(source))
            .collect();
        inner
            .core
            .gate
            .exclusive(|| same.iter().for_each(|source| inner.cache.purge(source)));
        self.report(same.into_iter(), state);
    }

    /// Anota o estado e avisa quem guarda rascunhos, fora de qualquer trava.
    fn report(&self, sources: impl Iterator<Item = SourceRef>, state: SourceState) {
        let ids: BTreeSet<String> = sources.map(|source| source.id).collect();
        if ids.is_empty() {
            return;
        }
        let mut health = lock(&self.inner.health);
        for id in &ids {
            // O motivo original diz mais do que o bloqueio que veio depois dele.
            if state != SourceState::Revoked || !health.contains_key(id) {
                health.insert(id.clone(), state);
            }
        }
        drop(health);
        (self.inner.on_blocked)(&ids);
    }
}

enum CommitError {
    Superseded,
    Vault,
}

/// Metadados dos escolhidos, na ordem da escolha.
async fn choices(client: &DriveClient, picked: Vec<String>) -> Vec<DriveChoice> {
    let mut requests = JoinSet::new();
    for (index, file_id) in picked.into_iter().enumerate() {
        let client = client.clone();
        requests.spawn(async move {
            let result = client.metadata(&file_id).await;
            let state = match &result {
                Err(state) => *state,
                Ok(item) if item.trashed => SourceState::Removed,
                Ok(item) if !item.can_download => SourceState::NoAccess,
                Ok(item) if !is_readable(&item.mime_type) => SourceState::Unsupported,
                Ok(_) => SourceState::Ok,
            };
            let choice = DriveChoice {
                file_id,
                item: result.ok(),
                state,
                selected: state == SourceState::Ok,
            };
            (index, choice)
        });
    }
    let mut out: Vec<(usize, DriveChoice)> = requests.join_all().await;
    out.sort_by_key(|(index, _)| *index);
    out.into_iter().map(|(_, choice)| choice).collect()
}

fn drive_failure(error: OAuthError) -> DriveFailure {
    match error {
        OAuthError::NotConfigured => DriveFailure::NotConfigured,
        OAuthError::Offline => DriveFailure::Offline,
        OAuthError::Rejected | OAuthError::Unavailable => DriveFailure::Unavailable,
    }
}

fn github_failure(state: SourceState) -> GitHubFailure {
    match state {
        _ if state.is_connection() => GitHubFailure::Offline,
        SourceState::RateLimited { .. } => GitHubFailure::RateLimited,
        SourceState::Revoked | SourceState::ReauthRequired => GitHubFailure::Rejected,
        SourceState::NoAccess => GitHubFailure::NoAccess,
        SourceState::Removed => GitHubFailure::NotFound,
        SourceState::Failed {
            reason: Some(SourceState::EMPTY_REPOSITORY),
            ..
        } => GitHubFailure::Empty,
        _ => GitHubFailure::Unexpected,
    }
}
