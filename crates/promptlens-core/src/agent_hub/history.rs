//! Gravação das conversas: consolidada durante a resposta e completa antes de cada pedido.

use super::{AgentHub, HubConfig, lock};
use crate::storage::agent_history::{
    AgentHistoryStore, FILE_NAME, HistoryConsent, HistoryError, HistoryStatus, ProjectFilter,
};
use crate::storage::now_ms;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Espera entre gravações enquanto a resposta chega.
const DEBOUNCE: Duration = Duration::from_millis(750);
const DAY_MS: i64 = 86_400_000;

/// O que a tela diz sobre o histórico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryHealth {
    /// A pessoa não pediu para guardar: tudo some ao sair do app.
    Off,
    Ready,
    /// O arquivo anterior não abriu; ficou guardado com outro nome.
    Quarantined,
    /// Gravado por uma versão mais nova: nada é escrito.
    NewerVersion,
    WriteFailed,
}

pub(super) struct History {
    path: PathBuf,
    store: Option<AgentHistoryStore>,
    newer: bool,
    failed: bool,
    /// Revisão do [`crate::agent_chat::ChatStore`] já gravada.
    saved: u64,
    unreadable: usize,
}

impl History {
    pub(super) fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(FILE_NAME),
            store: None,
            newer: false,
            failed: false,
            saved: 0,
            unreadable: 0,
        }
    }

    /// A próxima gravação leva todas as conversas.
    pub(super) fn save_everything(&mut self) {
        self.saved = 0;
    }

    fn ensure_open(&mut self) -> bool {
        if self.store.is_some() {
            return true;
        }
        if self.newer {
            return false;
        }
        match AgentHistoryStore::open(&self.path) {
            Ok(store) => self.store = Some(store),
            Err(HistoryError::NewerVersion) => self.newer = true,
            Err(_) => self.failed = true,
        }
        self.store.is_some()
    }
}

impl AgentHub {
    /// Lê as conversas guardadas, mesmo com a gravação desligada: elas continuam legíveis e apagáveis.
    pub(super) fn open_history(&self, config: &HubConfig) {
        let mut history = lock(&self.history);
        if !(config.save_history || history.path.exists()) || !history.ensure_open() {
            return;
        }
        let Some(store) = &history.store else { return };
        let mut found = Vec::new();
        let mut unreadable = 0;
        let mut failed = false;
        for archived in [false, true] {
            match store.list(ProjectFilter::All, archived) {
                Ok(listing) => {
                    found.extend(listing.conversations);
                    unreadable += listing.unreadable;
                }
                Err(_) => failed = true,
            }
        }
        history.failed = failed;
        history.unreadable = unreadable;
        self.chat.restore(found);
        history.saved = self.chat.revision();
        drop(history);
        self.apply_conversation_retention(config.retention_days);
    }

    pub fn history_health(&self) -> HistoryHealth {
        let save = self.accounts.config().save_history;
        let history = lock(&self.history);
        if history.newer {
            HistoryHealth::NewerVersion
        } else if history.failed {
            HistoryHealth::WriteFailed
        } else if !save {
            HistoryHealth::Off
        } else if history.store.as_ref().map(AgentHistoryStore::status)
            == Some(HistoryStatus::Quarantined)
        {
            HistoryHealth::Quarantined
        } else {
            HistoryHealth::Ready
        }
    }

    /// Conversas guardadas que esta versão não conseguiu ler. Continuam no disco.
    pub fn unreadable_conversations(&self) -> usize {
        lock(&self.history).unreadable
    }

    /// Grava o que mudou. Falso quando o disco recusou: um pedido novo não deve ir para a rede.
    /// Sem consentimento ou com arquivo de versão mais nova, nada é gravado e a tela já avisa.
    pub fn save_now(&self) -> bool {
        let mut history = lock(&self.history);
        if !self.accounts.config().save_history {
            return true;
        }
        if !history.ensure_open() {
            return history.newer;
        }
        // Lida antes das conversas: uma mudança no meio é gravada de novo na próxima vez.
        let revision = self.chat.revision();
        if revision == history.saved && !history.failed {
            return true;
        }
        let pending = self.chat.persistable_since(history.saved);
        let Some(store) = &history.store else {
            return false;
        };
        let saved = pending.iter().filter(|c| !c.turns.is_empty()).all(|c| {
            match store.save(c, HistoryConsent::PersistentOptIn) {
                // Um registro ilegível fica como está; a conversa segue só na memória.
                Ok(()) | Err(HistoryError::Deleted | HistoryError::Unreadable) => true,
                Err(_) => false,
            }
        });
        if saved {
            history.saved = revision;
        }
        history.failed = !saved;
        saved
    }

    /// Exclui a conversa daqui e do disco e encerra o pedido dela. Falso se o disco recusou.
    pub fn delete_conversation(&self, id: &str) -> bool {
        let active_request = {
            let mut skills = lock(&self.skills);
            let req = self
                .chat
                .remove(id)
                .and_then(|c| c.active_request().map(str::to_owned));
            skills.remove(id);
            req
        };
        if let Some(request) = active_request {
            self.stop(&request);
        }
        lock(&self.drafts).remove(id);
        lock(&self.sections).drop_private_session(id);
        let deleted = {
            let mut history = lock(&self.history);
            if history.store.is_none() && !history.path.exists() {
                true
            } else {
                history.ensure_open()
                    && history
                        .store
                        .as_ref()
                        .is_some_and(|store| store.delete(id).is_ok())
            }
        };
        self.ring();
        deleted
    }

    /// Fecha a conversa: a privada e a vazia somem, com o pedido em andamento.
    pub fn close_conversation(&self, id: &str) {
        let closed = {
            let mut skills = lock(&self.skills);
            let gone = self.chat.close(id);
            if gone.is_some() {
                skills.remove(id);
            }
            gone
        };
        if let Some(gone) = closed {
            if let Some(request) = gone.active_request() {
                self.stop(request);
            }
            lock(&self.drafts).remove(id);
            lock(&self.sections).drop_private_session(id);
        }
        self.ring();
    }

    fn expired_conversations(&self, days: u32) -> Vec<String> {
        if days == 0 {
            return Vec::new();
        }
        let cutoff = now_ms() - i64::from(days) * DAY_MS;
        self.chat
            .list()
            .into_iter()
            .filter(|c| !c.private && !c.pinned && c.updated_ms < cutoff)
            .filter(|c| !c.last_state.is_some_and(|state| state.is_active()))
            .map(|c| c.id)
            .collect()
    }

    /// Quantas conversas e execuções o prazo apagaria.
    pub fn expired_count(&self, days: u32) -> usize {
        self.expired_conversations(days).len() + self.swarm.expired_count(days)
    }

    fn apply_conversation_retention(&self, days: u32) -> bool {
        let expired = self.expired_conversations(days);
        // Sem `all`: uma falha não impede as demais.
        let failed = expired
            .iter()
            .filter(|id| !self.delete_conversation(id))
            .count();
        failed == 0
    }

    /// Apaga o que passou do prazo. Fixadas, privadas e em andamento ficam. Falso se o disco recusou algo.
    pub async fn apply_retention(self: &Arc<Self>, days: u32) -> bool {
        let hub = Arc::clone(self);
        let conversations =
            tokio::task::spawn_blocking(move || hub.apply_conversation_retention(days));
        let runs = self.swarm.apply_retention(days).await.is_ok();
        conversations.await.unwrap_or(false) && runs
    }

    pub(super) fn has_unsaved_history(&self) -> bool {
        if !self.accounts.config().save_history {
            return false;
        }
        let history = lock(&self.history);
        self.chat.revision() != history.saved || history.failed
    }

    pub(super) fn watch_history(self: &Arc<Self>) {
        let (weak, dirty) = (Arc::downgrade(self), Arc::clone(&self.dirty));
        crate::runtime::shared().spawn(async move {
            loop {
                dirty.notified().await;
                tokio::time::sleep(DEBOUNCE).await;
                let Some(hub) = weak.upgrade() else { return };
                if !hub.has_unsaved_history() {
                    continue;
                }
                let before = hub.history_health();
                let _ = tokio::task::spawn_blocking({
                    let hub = Arc::clone(&hub);
                    move || hub.save_now()
                })
                .await;
                if hub.history_health() != before {
                    hub.ring();
                }
            }
        });
    }
}
