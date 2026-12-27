//! Leitura verificável: confere a revisão antes da cópia, descarta resposta tardia e só usa cópia sem rede.

use super::cache::{CachedEntry, SourceCache};
use super::drive::{DriveClient, RemoteItem, RemoteText};
use super::github::{GitHubBatchCache, GitHubClient};
use super::http::RemoteResult;
use super::models::{AccountRef, SourceRef, SourceState};
use super::store::SourceStore;
use super::{blocking, lock};
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};

const EPOCH_CHANGED: SourceState = SourceState::failed("account_epoch_changed");

/// Resultado de ler uma fonte vinculada.
#[derive(Clone, PartialEq, Eq)]
pub struct SourceReadResult {
    pub state: SourceState,
    /// O vínculo como ficou depois da leitura.
    pub source: SourceRef,
    /// Texto com os segredos mascarados. Nulo quando nada pode ser usado.
    pub content: Option<String>,
    /// Quantos segredos foram mascarados.
    pub masked: usize,
    /// O arquivo passou do limite e só o começo foi lido.
    pub truncated: bool,
    /// Planilha: só a primeira aba.
    pub first_sheet_only: bool,
    pub from_cache: bool,
    pub revision_changed: bool,
    /// Cópia usada sem rede, por escolha da pessoa.
    pub stale: bool,
    /// A conta, o vínculo ou a revisão mudou durante a leitura: ignore o resultado.
    pub discarded: bool,
}

impl SourceReadResult {
    pub(super) fn empty(state: SourceState, source: SourceRef) -> Self {
        Self {
            state,
            source,
            content: None,
            masked: 0,
            truncated: false,
            first_sheet_only: false,
            from_cache: false,
            revision_changed: false,
            stale: false,
            discarded: false,
        }
    }

    fn filled(state: SourceState, source: SourceRef, entry: CachedEntry) -> Self {
        Self {
            content: Some(entry.content),
            truncated: entry.truncated,
            first_sheet_only: entry.first_sheet_only,
            ..Self::empty(state, source)
        }
    }

    fn discarded(source: SourceRef) -> Self {
        Self {
            discarded: true,
            ..Self::empty(EPOCH_CHANGED, source)
        }
    }
}

impl fmt::Debug for SourceReadResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SourceReadResult")
            .field("state", &self.state)
            .field("source", &self.source)
            .field("from_cache", &self.from_cache)
            .field("revision_changed", &self.revision_changed)
            .field("stale", &self.stale)
            .field("discarded", &self.discarded)
            .finish_non_exhaustive()
    }
}

/// Encerrar acesso e gravar uma leitura nunca se intercalam. A época muda quando a conta sai ou volta.
#[derive(Default)]
pub(super) struct AccessGate {
    turn: Mutex<()>,
    epochs: Mutex<HashMap<AccountRef, u64>>,
}

impl AccessGate {
    /// Não é reentrante.
    pub fn exclusive<T>(&self, work: impl FnOnce() -> T) -> T {
        let _turn = lock(&self.turn);
        work()
    }

    pub fn epoch(&self, account: &AccountRef) -> u64 {
        lock(&self.epochs).get(account).copied().unwrap_or(0)
    }

    pub fn advance(&self, account: &AccountRef) {
        *lock(&self.epochs).entry(account.clone()).or_insert(0) += 1;
    }
}

/// Origem de um vínculo.
#[derive(Clone)]
pub(super) enum RemoteReader {
    Drive(DriveClient),
    GitHub(GitHubClient),
}

impl RemoteReader {
    async fn item(
        &self,
        source: &SourceRef,
        github_batch: Option<&GitHubBatchCache>,
    ) -> RemoteResult<RemoteItem> {
        match self {
            Self::Drive(client) => client.metadata(&source.item_id).await,
            Self::GitHub(client) => client.item(source, github_batch).await,
        }
    }

    async fn text(&self, source: &SourceRef, item: &RemoteItem) -> RemoteResult<RemoteText> {
        match self {
            Self::Drive(client) => {
                client
                    .text(&source.item_id, or(&item.mime_type, &source.mime_type))
                    .await
            }
            Self::GitHub(client) => client.text(source, item).await,
        }
    }
}

fn or<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value
    }
}

pub(super) type RemoteFor = Arc<dyn Fn(&SourceRef) -> Option<RemoteReader> + Send + Sync>;

#[derive(Clone)]
pub(super) struct SourceReader {
    pub remote: RemoteFor,
    pub cache: Arc<SourceCache>,
    pub store: Arc<SourceStore>,
    pub gate: Arc<AccessGate>,
    pub now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
}

/// O que fazer depois dos metadados.
enum Next {
    Done(Box<SourceReadResult>),
    Download(RemoteItem),
}

impl SourceReader {
    /// Lê na origem. Sem rede, só entrega a cópia da mesma revisão quando `allow_stale` vem da pessoa.
    pub async fn read(&self, source: &SourceRef, allow_stale: bool) -> SourceReadResult {
        if self.is_revoked(source).await {
            return SourceReadResult::empty(SourceState::Revoked, source.clone());
        }
        let Some(remote) = (self.remote)(source) else {
            return SourceReadResult::empty(SourceState::Unsupported, source.clone());
        };
        let epoch = self.gate.epoch(&source.account);
        let item = remote.item(source, None).await;
        let (reader, link) = (self.clone(), source.clone());
        let item = match blocking(move || reader.after_item(link, item, epoch, allow_stale)).await {
            Next::Done(result) => return *result,
            Next::Download(item) => item,
        };
        let text = remote.text(source, &item).await;
        let (reader, link) = (self.clone(), source.clone());
        blocking(move || reader.after_text(link, item, text, epoch, allow_stale)).await
    }

    /// Confirma na origem que a fonte ainda pode ser usada, sem baixar o conteúdo.
    pub async fn check(
        &self,
        source: &SourceRef,
        github_batch: Option<Arc<GitHubBatchCache>>,
    ) -> SourceState {
        if self.is_revoked(source).await {
            return SourceState::Revoked;
        }
        let Some(remote) = (self.remote)(source) else {
            return SourceState::Unsupported;
        };
        let epoch = self.gate.epoch(&source.account);
        let state = match remote.item(source, github_batch.as_deref()).await {
            Ok(item) => state_of(&item),
            Err(state) => state,
        };
        let (reader, source) = (self.clone(), source.clone());
        blocking(move || {
            // A conta pode ter saído enquanto a origem respondia.
            if reader.cache.is_revoked(&source) {
                return SourceState::Revoked;
            }
            if reader.gate.epoch(&source.account) != epoch {
                return EPOCH_CHANGED;
            }
            reader.block(&source, state);
            state
        })
        .await
    }

    async fn is_revoked(&self, source: &SourceRef) -> bool {
        let (cache, source) = (self.cache.clone(), source.clone());
        blocking(move || cache.is_revoked(&source)).await
    }

    fn after_item(
        &self,
        source: SourceRef,
        item: RemoteResult<RemoteItem>,
        epoch: u64,
        allow_stale: bool,
    ) -> Next {
        if self.gate.epoch(&source.account) != epoch {
            return Next::Done(Box::new(SourceReadResult::discarded(source)));
        }
        let item = match item {
            Ok(item) => item,
            Err(state) => return Next::Done(Box::new(self.failure(source, state, allow_stale))),
        };
        let state = state_of(&item);
        if state != SourceState::Ok {
            self.block(&source, state);
            return Next::Done(Box::new(SourceReadResult::empty(state, source)));
        }
        // Origem sem revisão: não há como provar que a cópia é a atual, então baixa de novo.
        if item.revision.is_empty() || item.revision != source.revision {
            return Next::Download(item);
        }
        let Some(entry) = self.cache.get(&source) else {
            return Next::Download(item);
        };
        let updated = SourceRef {
            read_at: Some((self.now_ms)()),
            container: item.container.or_else(|| source.container.clone()),
            ..source.clone()
        };
        if !self.keep(&source, &updated, None, epoch) {
            return Next::Done(Box::new(SourceReadResult::discarded(source)));
        }
        Next::Done(Box::new(SourceReadResult {
            from_cache: true,
            ..SourceReadResult::filled(SourceState::Ok, updated, entry)
        }))
    }

    fn after_text(
        &self,
        source: SourceRef,
        item: RemoteItem,
        text: RemoteResult<RemoteText>,
        epoch: u64,
        allow_stale: bool,
    ) -> SourceReadResult {
        if self.gate.epoch(&source.account) != epoch {
            return SourceReadResult::discarded(source);
        }
        let text = match text {
            Ok(text) => text,
            Err(state) => return self.failure(source, state, allow_stale),
        };
        let now = (self.now_ms)();
        let updated = SourceRef {
            name: or(&item.name, &source.name).to_string(),
            mime_type: or(&item.mime_type, &source.mime_type).to_string(),
            revision: or(&item.revision, &source.revision).to_string(),
            read_at: Some(now),
            container: item.container.or_else(|| source.container.clone()),
            ..source.clone()
        };
        let entry = CachedEntry {
            revision: updated.revision.clone(),
            content: text.text,
            cached_at: now,
            truncated: text.truncated,
            first_sheet_only: text.first_sheet_only,
        };
        if !self.keep(&source, &updated, Some(&entry), epoch) {
            return SourceReadResult::discarded(source);
        }
        SourceReadResult {
            revision_changed: item.revision.is_empty() || item.revision != source.revision,
            ..SourceReadResult::filled(SourceState::Ok, updated, entry)
        }
    }

    fn failure(
        &self,
        source: SourceRef,
        state: SourceState,
        allow_stale: bool,
    ) -> SourceReadResult {
        if !matches!(state, SourceState::Offline { .. }) {
            self.block(&source, state);
            return SourceReadResult::empty(state, source);
        }
        let Some(entry) = self.cache.get(&source) else {
            return SourceReadResult::empty(SourceState::OFFLINE, source);
        };
        let state = SourceState::Offline {
            copy_from: Some(entry.cached_at),
        };
        if !allow_stale {
            return SourceReadResult::empty(state, source);
        }
        SourceReadResult {
            from_cache: true,
            stale: true,
            ..SourceReadResult::filled(state, source, entry)
        }
    }

    /// Guarda a leitura. Falso, sem gravar, quando o acesso, o vínculo ou a revisão mudou enquanto a origem
    /// respondia. A cópia é só conveniência: disco cheio ou cifra fora do ar não derrubam a leitura.
    fn keep(
        &self,
        read: &SourceRef,
        updated: &SourceRef,
        entry: Option<&CachedEntry>,
        epoch: u64,
    ) -> bool {
        self.gate.exclusive(|| {
            if self.gate.epoch(&read.account) != epoch || self.cache.is_revoked(read) {
                return false;
            }
            let linked = self.store.find(&read.project_key, &read.id);
            let Some(linked) = linked.filter(|linked| {
                linked.revision == read.revision || linked.revision == updated.revision
            }) else {
                return false;
            };
            let stored = entry.is_none_or(|entry| self.cache.put(updated, entry).is_ok());
            if stored && (entry.is_some() || linked.container != updated.container) {
                // Sem gravar o vínculo, a próxima leitura baixa de novo.
                let _ = self.store.replace(updated, &linked.revision);
            }
            true
        })
    }

    /// Sem acesso confirmado, a cópia não pode mais ser usada, nem depois sem rede.
    fn block(&self, source: &SourceRef, state: SourceState) {
        match state {
            SourceState::Revoked | SourceState::ReauthRequired => self.cache.mark_revoked(source),
            SourceState::NoAccess | SourceState::Removed => self.cache.purge(source),
            _ => {}
        }
    }
}

fn state_of(item: &RemoteItem) -> SourceState {
    if item.trashed {
        SourceState::Removed
    } else if !item.can_download {
        SourceState::NoAccess
    } else {
        SourceState::Ok
    }
}
