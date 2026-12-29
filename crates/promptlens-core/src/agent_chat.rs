//! Conversas em memória, compartilhadas entre as janelas.
//!
//! Quem grava em disco é o chamador, com [`ChatStore::persistable_since`] e
//! [`crate::storage::agent_history::AgentHistoryStore`].

use crate::context::secrets::{redact_secrets, redact_secrets_detailed};
use crate::providers::{ChatMessage, ChatRole};
use crate::skills::origins::InstructionOrigin;
use crate::storage::now_ms;
use memchr::memmem::Finder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Limite do texto de um envio, em caracteres.
pub const MAX_USER_CHARS: usize = 200_000;
/// Limite de uma resposta; o excedente é cortado e marcado.
pub const MAX_RESPONSE_CHARS: usize = 200_000;
/// Máximo de mensagens anteriores enviadas como contexto.
pub const MAX_HISTORY_MESSAGES: usize = 24;
/// Máximo de caracteres de contexto.
pub const MAX_HISTORY_CHARS: usize = 100_000;
const TITLE_CHARS: usize = 48;

/// Identidade de uma conta dentro de um provedor, igual em conversas, fontes e enxame. Não carrega token.
/// Para modelos, `account` é o id do perfil.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AccountRef {
    pub provider: String,
    pub account: String,
    #[serde(default)]
    pub organization: Option<String>,
}

impl AccountRef {
    /// Conta sem organização.
    pub fn new(provider: &str, account: &str) -> Self {
        Self {
            provider: provider.to_string(),
            account: account.to_string(),
            organization: None,
        }
    }
}

/// Motivo de falha de um turno; a interface traduz a chave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnFailure {
    Reauth,
    Forbidden,
    UsageLimit,
    Offline,
    Service,
    Storage,
    Model,
    Refused,
    OutputLimit,
    TooLarge,
    Unexpected,
}

impl TurnFailure {
    const ALL: [Self; 11] = [
        Self::Reauth,
        Self::Forbidden,
        Self::UsageLimit,
        Self::Offline,
        Self::Service,
        Self::Storage,
        Self::Model,
        Self::Refused,
        Self::OutputLimit,
        Self::TooLarge,
        Self::Unexpected,
    ];

    /// Chave estável, a mesma do registro salvo.
    pub fn key(self) -> &'static str {
        match self {
            Self::Reauth => "reauth",
            Self::Forbidden => "forbidden",
            Self::UsageLimit => "usage-limit",
            Self::Offline => "offline",
            Self::Service => "service",
            Self::Storage => "storage",
            Self::Model => "model",
            Self::Refused => "refused",
            Self::OutputLimit => "output-limit",
            Self::TooLarge => "too-large",
            Self::Unexpected => "unexpected",
        }
    }

    /// Lê a chave; desconhecida vira [`TurnFailure::Unexpected`].
    pub fn from_key(key: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.key() == key)
            .unwrap_or(Self::Unexpected)
    }
}

/// Estado de um turno.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnState {
    Sending,
    Streaming,
    Completed,
    Failed(TurnFailure),
    Cancelled {
        by_disconnect: bool,
    },
    /// Envio feito, resposta desconhecida.
    Uncertain,
    /// O processo fechou durante o pedido; o resultado é desconhecido.
    Interrupted,
}

impl TurnState {
    /// Ainda há pedido em andamento.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Sending | Self::Streaming)
    }

    /// Aceita repetição, sempre por ação da pessoa.
    pub fn can_resend(self) -> bool {
        matches!(self, Self::Uncertain | Self::Interrupted | Self::Failed(_))
    }

    /// Chave estável, a mesma do registro salvo.
    pub fn key(self) -> &'static str {
        match self {
            Self::Sending => "sending",
            Self::Streaming => "streaming",
            Self::Completed => "completed",
            Self::Failed(_) => "failed",
            Self::Cancelled { .. } => "cancelled",
            Self::Uncertain => "uncertain",
            Self::Interrupted => "interrupted",
        }
    }
}

/// Referência de um anexo já enviado: nome e tamanho, nunca o conteúdo.
#[derive(Clone, PartialEq, Eq)]
pub struct TurnAttachment {
    pub name: String,
    pub bytes: u64,
}

impl fmt::Debug for TurnAttachment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TurnAttachment(bytes={})", self.bytes)
    }
}

/// Um turno da conversa.
#[derive(Clone, PartialEq, Eq)]
pub struct Turn {
    pub id: String,
    pub role: ChatRole,
    pub text: String,
    pub state: TurnState,
    pub request_id: Option<String>,
    pub truncated: bool,
    pub attachments: Vec<TurnAttachment>,
    pub created_ms: i64,
}

impl fmt::Debug for Turn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Turn(id={}, role={:?}, state={:?})",
            self.id, self.role, self.state
        )
    }
}

/// Uma conversa. `project_key` agrupa; o `id` é próprio de cada conversa.
#[derive(Clone, PartialEq)]
pub struct Conversation {
    pub id: String,
    /// Vazio até o primeiro envio.
    pub title: String,
    pub project_key: Option<String>,
    pub project_name: Option<String>,
    pub account: AccountRef,
    pub account_name: String,
    pub model_id: String,
    pub model_name: String,
    /// Sem setter: uma conversa privada nunca passa a ser gravável.
    pub(crate) private: bool,
    pub pinned: bool,
    pub archived: bool,
    pub turns: Vec<Turn>,
    /// Estado da skill (`skill`, `skillOnce`, `interview`), opaco para a conversa.
    pub skill_state: Option<Value>,
    /// Registro das origens das instruções do último envio (S15).
    pub origins: Vec<InstructionOrigin>,
    /// Execução do enxame ligada à conversa.
    pub swarm_run: Option<String>,
    pub created_ms: i64,
    pub updated_ms: i64,
    /// Revisão do store na última mudança.
    pub revision: u64,
}

impl fmt::Debug for Conversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Conversation(id={}, private={}, turns={})",
            self.id,
            self.private,
            self.turns.len()
        )
    }
}

impl Conversation {
    /// Vive só na memória do processo.
    pub fn is_private(&self) -> bool {
        self.private
    }

    /// Identificador do pedido em andamento.
    pub fn active_request(&self) -> Option<&str> {
        self.turns
            .iter()
            .rev()
            .find(|t| t.state.is_active())
            .and_then(|t| t.request_id.as_deref())
    }

    /// Turnos concluídos que seguem como contexto, do mais antigo para o mais novo.
    pub fn context(&self) -> Vec<ChatMessage> {
        context_of(&self.turns).0
    }

    /// Mensagens concluídas que ficaram fora do contexto pelos limites.
    pub fn omitted_from_context(&self) -> usize {
        context_of(&self.turns).1
    }
}

fn format_bytes(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KiB", bytes.div_ceil(1024)),
        _ => format!("{:.1} MiB", bytes as f64 / 1_048_576.0),
    }
}

fn message_of(turn: &Turn) -> ChatMessage {
    let mut text = turn.text.clone();
    if turn.role == ChatRole::User && !turn.attachments.is_empty() {
        // O conteúdo do anexo só segue no turno em que foi anexado.
        let refs: Vec<String> = turn
            .attachments
            .iter()
            .map(|a| format!("{} ({})", a.name, format_bytes(a.bytes)))
            .collect();
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&format!("[Anexo no turno: {}]", refs.join(", ")));
    }
    ChatMessage {
        role: turn.role,
        text,
    }
}

/// Descarta mensagens inteiras mais antigas; a mais nova entra mesmo que passe do limite sozinha.
fn context_of(turns: &[Turn]) -> (Vec<ChatMessage>, usize) {
    let completed: Vec<&Turn> = turns
        .iter()
        .filter(|t| t.state == TurnState::Completed)
        .collect();
    let mut selected = Vec::new();
    let mut total = 0;
    for turn in completed.iter().rev().take(MAX_HISTORY_MESSAGES) {
        let message = message_of(turn);
        let size = message.text.chars().count();
        if !selected.is_empty() && total + size > MAX_HISTORY_CHARS {
            break;
        }
        total += size;
        selected.push(message);
    }
    selected.reverse();
    let omitted = completed.len() - selected.len();
    (selected, omitted)
}

/// Dados de uma conversa nova.
#[derive(Debug, Clone)]
pub struct NewConversation {
    pub project_key: Option<String>,
    pub project_name: Option<String>,
    pub account: AccountRef,
    pub account_name: String,
    pub model_id: String,
    pub model_name: String,
}

/// Linha de lista, sem as mensagens.
#[derive(Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub project_key: Option<String>,
    pub private: bool,
    pub pinned: bool,
    pub archived: bool,
    pub updated_ms: i64,
    pub last_state: Option<TurnState>,
}

impl fmt::Debug for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Summary(id={}, private={})", self.id, self.private)
    }
}

/// Identifica o pedido ao qual uma resposta pertence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub conversation_id: String,
    pub request_id: String,
}

/// O que mandar ao modelo, fixado no momento do envio.
#[derive(Clone, PartialEq, Eq)]
pub struct Outgoing {
    pub ticket: Ticket,
    pub history: Vec<ChatMessage>,
    /// Texto da pessoa já mascarado.
    pub user: String,
}

impl fmt::Debug for Outgoing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Outgoing({:?}, history={})",
            self.ticket,
            self.history.len()
        )
    }
}

/// Recusa de uma operação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatError {
    Missing,
    Busy,
    EmptyText,
    TooLarge,
    NothingToResend,
    /// O conteúdo dos anexos não é guardado: repetir exige anexar de novo.
    AttachmentsNeedReattach,
}

impl ChatError {
    /// Chave estável para a interface traduzir.
    pub fn key(self) -> &'static str {
        match self {
            Self::Missing => "chat.missing",
            Self::Busy => "chat.busy",
            Self::EmptyText => "chat.empty_text",
            Self::TooLarge => "chat.too_large",
            Self::NothingToResend => "chat.nothing_to_resend",
            Self::AttachmentsNeedReattach => "chat.reattach",
        }
    }
}

impl fmt::Display for ChatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl std::error::Error for ChatError {}

/// Id único entre processos sem dependência nova.
fn new_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    format!(
        "{:x}-{:x}-{:x}",
        now_ms(),
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

fn title_from(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    match line.char_indices().nth(TITLE_CHARS) {
        Some((end, _)) => format!("{}…", line[..end].trim_end()),
        None => line.to_owned(),
    }
}

/// Acrescenta até o limite da resposta; devolve se houve corte.
fn append_capped(text: &mut String, chunk: &str) -> bool {
    // Bytes nunca são menos que caracteres: abaixo do limite em bytes não precisa contar.
    if text.len() + chunk.len() <= MAX_RESPONSE_CHARS {
        text.push_str(chunk);
        return false;
    }
    let room = MAX_RESPONSE_CHARS.saturating_sub(text.chars().count());
    match chunk.char_indices().nth(room) {
        Some((end, _)) => {
            text.push_str(&chunk[..end]);
            true
        }
        None => {
            text.push_str(chunk);
            false
        }
    }
}

struct CachedSearchText {
    revision: u64,
    title: String,
    turns: Vec<String>,
}

impl CachedSearchText {
    fn from_conversation(conversation: &Conversation) -> Self {
        Self {
            revision: conversation.revision,
            title: conversation.title.to_lowercase(),
            turns: conversation
                .turns
                .iter()
                .map(|t| t.text.to_lowercase())
                .collect(),
        }
    }

    fn matches(&self, finder: &Finder<'_>) -> bool {
        finder.find(self.title.as_bytes()).is_some()
            || self
                .turns
                .iter()
                .any(|text| finder.find(text.as_bytes()).is_some())
    }
}

#[derive(Default)]
struct Inner {
    items: HashMap<String, Conversation>,
    search_cache: HashMap<String, CachedSearchText>,
    #[cfg(test)]
    search_cache_builds: u64,
    current: Option<String>,
    revision: u64,
}

impl Inner {
    fn insert(&mut self, mut conversation: Conversation) {
        self.revision += 1;
        conversation.revision = self.revision;
        self.items.insert(conversation.id.clone(), conversation);
    }

    /// A revisão só sobe quando a mudança acontece.
    fn edit<R>(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Conversation) -> Result<R, ChatError>,
    ) -> Result<R, ChatError> {
        let conversation = self.items.get_mut(id).ok_or(ChatError::Missing)?;
        let out = change(conversation)?;
        self.revision += 1;
        conversation.revision = self.revision;
        Ok(out)
    }

    /// Aplica em um pedido ainda ativo; resposta tardia não encontra nada.
    fn reply(&mut self, ticket: &Ticket, change: impl FnOnce(&mut Conversation)) -> bool {
        self.edit(&ticket.conversation_id, |c| {
            if c.active_request() != Some(ticket.request_id.as_str()) {
                return Err(ChatError::Missing);
            }
            c.updated_ms = now_ms();
            change(c);
            Ok(())
        })
        .is_ok()
    }

    fn remove(&mut self, id: &str) -> Option<Conversation> {
        let removed = self.items.remove(id)?;
        self.search_cache.remove(id);
        self.revision += 1;
        if self.current.as_deref() == Some(id) {
            self.current = self.latest();
        }
        Some(removed)
    }

    fn latest(&self) -> Option<String> {
        self.items
            .values()
            .max_by_key(|c| (c.updated_ms, c.revision))
            .map(|c| c.id.clone())
    }
}

/// Turnos do pedido ativo passam ao estado final.
fn finish(conversation: &mut Conversation, state: TurnState) {
    for turn in &mut conversation.turns {
        if turn.state.is_active() {
            turn.state = state;
        }
    }
}

fn answer(conversation: &mut Conversation) -> Option<&mut Turn> {
    conversation
        .turns
        .iter_mut()
        .rev()
        .find(|t| t.state.is_active() && t.role == ChatRole::Assistant)
}

/// Conversas compartilhadas entre a janela principal e a flutuante.
#[derive(Default)]
pub struct ChatStore {
    inner: Mutex<Inner>,
}

impl ChatStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sobe a cada mudança; a interface compara para redesenhar.
    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// Cria e seleciona uma conversa.
    pub fn create(&self, new: NewConversation) -> String {
        self.add(new, false)
    }

    /// Cria e seleciona uma conversa que não deixa rastro em disco.
    pub fn create_private(&self, new: NewConversation) -> String {
        self.add(new, true)
    }

    fn add(&self, new: NewConversation, private: bool) -> String {
        let id = new_id();
        let now = now_ms();
        let mut inner = self.lock();
        inner.insert(Conversation {
            id: id.clone(),
            title: String::new(),
            project_key: new.project_key,
            project_name: new.project_name,
            account: new.account,
            account_name: new.account_name,
            model_id: new.model_id,
            model_name: new.model_name,
            private,
            pinned: false,
            archived: false,
            turns: Vec::new(),
            skill_state: None,
            origins: Vec::new(),
            swarm_run: None,
            created_ms: now,
            updated_ms: now,
            revision: 0,
        });
        inner.current = Some(id.clone());
        id
    }

    /// Acrescenta as conversas lidas do disco sem sobrescrever as já abertas; devolve quantas entraram.
    pub fn restore(&self, conversations: Vec<Conversation>) -> usize {
        let mut inner = self.lock();
        let mut added = 0;
        for mut conversation in conversations {
            if inner.items.contains_key(&conversation.id) {
                continue;
            }
            // Nada volta em andamento e nada é reenviado sozinho.
            finish(&mut conversation, TurnState::Interrupted);
            inner.insert(conversation);
            added += 1;
        }
        if inner.current.is_none() {
            inner.current = inner.latest();
        }
        added
    }

    /// Restaura (se preciso) e seleciona uma conversa escolhida no histórico.
    pub fn open(&self, conversation: Conversation) {
        let id = conversation.id.clone();
        self.restore(vec![conversation]);
        self.select(&id);
    }

    /// Troca a conversa atual; pedidos em andamento continuam na conversa de origem.
    pub fn select(&self, id: &str) -> bool {
        let mut inner = self.lock();
        if !inner.items.contains_key(id) {
            return false;
        }
        if inner.current.as_deref() != Some(id) {
            inner.current = Some(id.to_owned());
            inner.revision += 1;
        }
        true
    }

    pub fn current_id(&self) -> Option<String> {
        self.lock().current.clone()
    }

    pub fn get(&self, id: &str) -> Option<Conversation> {
        self.lock().items.get(id).cloned()
    }

    /// Conversas cujo título ou alguma mensagem contém `query`, sem diferenciar maiúsculas.
    pub fn search_ids(&self, query: &str) -> HashSet<String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return HashSet::new();
        }
        let needle = trimmed.to_lowercase();
        let finder = Finder::new(needle.as_bytes());
        let mut inner = self.lock();
        let Inner {
            items,
            search_cache,
            #[cfg(test)]
            search_cache_builds,
            ..
        } = &mut *inner;
        let mut hits = HashSet::new();
        for (id, conversation) in items.iter() {
            let cached = match search_cache.get_mut(id) {
                Some(entry) if entry.revision == conversation.revision => entry,
                Some(entry) => {
                    *entry = CachedSearchText::from_conversation(conversation);
                    #[cfg(test)]
                    {
                        *search_cache_builds += 1;
                    }
                    entry
                }
                None => {
                    #[cfg(test)]
                    {
                        *search_cache_builds += 1;
                    }
                    search_cache
                        .entry(id.clone())
                        .or_insert_with(|| CachedSearchText::from_conversation(conversation))
                }
            };
            if cached.matches(&finder) {
                hits.insert(id.clone());
            }
        }
        hits
    }

    /// Todas as conversas, da mais recente para a mais antiga.
    pub fn list(&self) -> Vec<Summary> {
        let inner = self.lock();
        let mut items: Vec<&Conversation> = inner.items.values().collect();
        items.sort_by_key(|c| std::cmp::Reverse((c.updated_ms, c.revision)));
        items
            .into_iter()
            .map(|c| Summary {
                id: c.id.clone(),
                title: c.title.clone(),
                project_key: c.project_key.clone(),
                private: c.private,
                pinned: c.pinned,
                archived: c.archived,
                updated_ms: c.updated_ms,
                last_state: c.turns.last().map(|t| t.state),
            })
            .collect()
    }

    /// Conversas a gravar depois da revisão `since`: nunca privadas nem vazias.
    pub fn persistable_since(&self, since: u64) -> Vec<Conversation> {
        self.lock()
            .items
            .values()
            .filter(|c| !c.private && !c.turns.is_empty() && c.revision > since)
            .cloned()
            .collect()
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<(), ChatError> {
        let title = redact_secrets(title.trim());
        if title.is_empty() {
            return Err(ChatError::EmptyText);
        }
        self.lock().edit(id, |c| {
            c.title = title;
            Ok(())
        })
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<(), ChatError> {
        self.lock().edit(id, |c| {
            c.pinned = pinned;
            Ok(())
        })
    }

    pub fn set_archived(&self, id: &str, archived: bool) -> Result<(), ChatError> {
        self.lock().edit(id, |c| {
            c.archived = archived;
            Ok(())
        })
    }

    pub fn set_skill_state(&self, id: &str, state: Option<Value>) -> Result<(), ChatError> {
        self.lock().edit(id, |c| {
            c.skill_state = state;
            Ok(())
        })
    }

    pub fn set_origins(&self, id: &str, origins: Vec<InstructionOrigin>) -> Result<(), ChatError> {
        self.lock().edit(id, |c| {
            c.origins = origins;
            Ok(())
        })
    }

    pub fn set_swarm_run(&self, id: &str, run: Option<String>) -> Result<(), ChatError> {
        self.lock().edit(id, |c| {
            c.swarm_run = run;
            Ok(())
        })
    }

    /// Troca explícita de conta ou modelo; recusada durante uma resposta.
    pub fn set_target(
        &self,
        id: &str,
        account: AccountRef,
        account_name: String,
        model_id: String,
        model_name: String,
    ) -> Result<(), ChatError> {
        self.lock().edit(id, |c| {
            if c.active_request().is_some() {
                return Err(ChatError::Busy);
            }
            c.account = account;
            c.account_name = account_name;
            c.model_id = model_id;
            c.model_name = model_name;
            Ok(())
        })
    }

    /// Cria o turno da pessoa e a resposta em andamento; um pedido por conversa.
    pub fn send(
        &self,
        id: &str,
        text: &str,
        attachments: Vec<TurnAttachment>,
    ) -> Result<Outgoing, ChatError> {
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return Err(ChatError::EmptyText);
        }
        if text.chars().count() > MAX_USER_CHARS {
            return Err(ChatError::TooLarge);
        }
        let masked = redact_secrets_detailed(text).text;
        let request_id = new_id();
        let now = now_ms();
        self.lock().edit(id, |c| {
            if c.active_request().is_some() {
                return Err(ChatError::Busy);
            }
            let history = c.context();
            if c.title.is_empty() {
                c.title = title_from(&masked);
            }
            let turn = |role, text: &str, attachments| Turn {
                id: new_id(),
                role,
                text: text.to_owned(),
                state: TurnState::Sending,
                request_id: Some(request_id.clone()),
                truncated: false,
                attachments,
                created_ms: now,
            };
            c.turns.push(turn(ChatRole::User, &masked, attachments));
            c.turns.push(turn(ChatRole::Assistant, "", Vec::new()));
            c.updated_ms = now;
            Ok(Outgoing {
                ticket: Ticket {
                    conversation_id: c.id.clone(),
                    request_id,
                },
                history,
                user: masked,
            })
        })
    }

    /// Repete, por ação da pessoa, a última resposta incerta, interrompida ou com falha.
    pub fn resend(&self, id: &str) -> Result<Outgoing, ChatError> {
        let request_id = new_id();
        let now = now_ms();
        self.lock().edit(id, |c| {
            if c.active_request().is_some() {
                return Err(ChatError::Busy);
            }
            let index = c
                .turns
                .iter()
                .rposition(|t| t.role == ChatRole::Assistant && t.state.can_resend())
                .filter(|&i| i > 0)
                .ok_or(ChatError::NothingToResend)?;
            if !c.turns[index - 1].attachments.is_empty() {
                return Err(ChatError::AttachmentsNeedReattach);
            }
            let history = context_of(&c.turns[..index - 1]).0;
            for turn in &mut c.turns[index - 1..=index] {
                turn.state = TurnState::Sending;
                turn.request_id = Some(request_id.clone());
            }
            let reply = &mut c.turns[index];
            reply.text.clear();
            reply.truncated = false;
            reply.created_ms = now;
            c.updated_ms = now;
            Ok(Outgoing {
                ticket: Ticket {
                    conversation_id: c.id.clone(),
                    request_id,
                },
                history,
                user: c.turns[index - 1].text.clone(),
            })
        })
    }

    /// Anexa um trecho de streaming; `false` se o pedido já não está ativo.
    pub fn append(&self, ticket: &Ticket, chunk: &str) -> bool {
        self.lock().reply(ticket, |c| {
            if let Some(turn) = answer(c) {
                turn.truncated |= append_capped(&mut turn.text, chunk);
                turn.state = TurnState::Streaming;
            }
        })
    }

    /// Conclui o pedido. Texto final não vazio substitui o acumulado.
    pub fn complete(&self, ticket: &Ticket, final_text: &str) -> bool {
        self.lock().reply(ticket, |c| {
            if !final_text.is_empty()
                && let Some(turn) = answer(c)
            {
                turn.text.clear();
                turn.truncated = append_capped(&mut turn.text, final_text);
            }
            finish(c, TurnState::Completed);
        })
    }

    /// Falha confirmada; o trecho recebido fica.
    pub fn fail(&self, ticket: &Ticket, failure: TurnFailure) -> bool {
        self.lock()
            .reply(ticket, |c| finish(c, TurnState::Failed(failure)))
    }

    /// Não se sabe o que aconteceu no provedor (rede caiu, fluxo sem fim).
    pub fn uncertain(&self, ticket: &Ticket) -> bool {
        self.lock()
            .reply(ticket, |c| finish(c, TurnState::Uncertain))
    }

    /// Cancela o pedido da conversa e devolve o identificador para parar a rede.
    pub fn cancel(&self, id: &str) -> Option<String> {
        self.lock()
            .edit(id, |c| {
                let request = c.active_request().ok_or(ChatError::Missing)?.to_owned();
                finish(
                    c,
                    TurnState::Cancelled {
                        by_disconnect: false,
                    },
                );
                c.updated_ms = now_ms();
                Ok(request)
            })
            .ok()
    }

    /// Cancela os pedidos das conversas de uma conta desconectada; as outras não mudam.
    pub fn disconnect(&self, account: &AccountRef) -> Vec<String> {
        let mut inner = self.lock();
        let ids: Vec<String> = inner
            .items
            .values()
            .filter(|c| c.account == *account && c.active_request().is_some())
            .map(|c| c.id.clone())
            .collect();
        ids.iter()
            .filter_map(|id| {
                inner
                    .edit(id, |c| {
                        let request = c.active_request().map(str::to_owned);
                        finish(
                            c,
                            TurnState::Cancelled {
                                by_disconnect: true,
                            },
                        );
                        c.updated_ms = now_ms();
                        request.ok_or(ChatError::Missing)
                    })
                    .ok()
            })
            .collect()
    }

    /// Contexto dos turnos concluídos; vazio se a conversa não existe.
    pub fn context(&self, id: &str) -> Vec<ChatMessage> {
        self.lock()
            .items
            .get(id)
            .map(Conversation::context)
            .unwrap_or_default()
    }

    /// Fecha a conversa. Privada ou vazia some e é devolvida; as demais continuam.
    pub fn close(&self, id: &str) -> Option<Conversation> {
        let mut inner = self.lock();
        let conversation = inner.items.get(id)?;
        if conversation.private || conversation.turns.is_empty() {
            return inner.remove(id);
        }
        if inner.current.as_deref() == Some(id) {
            inner.current = None;
            inner.revision += 1;
        }
        None
    }

    /// Retira da memória (exclusão); respostas atrasadas não a recriam.
    pub fn remove(&self, id: &str) -> Option<Conversation> {
        self.lock().remove(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str) -> AccountRef {
        AccountRef {
            provider: "simulado".into(),
            account: id.into(),
            organization: None,
        }
    }

    fn new(project: Option<&str>, account_id: &str) -> NewConversation {
        NewConversation {
            project_key: project.map(str::to_owned),
            project_name: project.map(str::to_owned),
            account: account(account_id),
            account_name: account_id.into(),
            model_id: "modelo-x".into(),
            model_name: "Modelo X".into(),
        }
    }

    fn turn_up(store: &ChatStore, id: &str, ask: &str, reply: &str) {
        let out = store.send(id, ask, Vec::new()).unwrap();
        assert!(store.complete(&out.ticket, reply));
    }

    fn texts(messages: &[ChatMessage]) -> Vec<&str> {
        messages.iter().map(|m| m.text.as_str()).collect()
    }

    fn last(store: &ChatStore, id: &str) -> Turn {
        store.get(id).unwrap().turns.last().unwrap().clone()
    }

    #[test]
    fn store_is_shareable_between_windows() {
        fn shared<T: Send + Sync>() {}
        shared::<ChatStore>();
    }

    #[test]
    fn send_streams_and_completes_one_request_at_a_time() {
        let store = ChatStore::new();
        let id = store.create(new(Some("atlas"), "a"));
        let before = store.revision();
        let out = store
            .send(&id, "  Corrija a busca\ndetalhes ", Vec::new())
            .unwrap();
        assert_eq!(out.user, "Corrija a busca\ndetalhes");
        assert!(out.history.is_empty());
        assert_eq!(store.send(&id, "de novo", Vec::new()), Err(ChatError::Busy));
        assert!(store.append(&out.ticket, "Cer"));
        assert!(store.append(&out.ticket, "to."));
        assert_eq!(last(&store, &id).state, TurnState::Streaming);
        assert!(store.complete(&out.ticket, ""));
        let conversation = store.get(&id).unwrap();
        assert_eq!(conversation.title, "Corrija a busca");
        assert_eq!(conversation.turns.len(), 2);
        assert!(
            conversation
                .turns
                .iter()
                .all(|t| t.state == TurnState::Completed)
        );
        assert_eq!(conversation.turns[1].text, "Certo.");
        assert!(store.revision() > before);
    }

    #[test]
    fn late_reply_is_ignored_after_every_ending() {
        let store = ChatStore::new();
        let id = store.create(new(None, "a"));

        let cancelled = store.send(&id, "um", Vec::new()).unwrap();
        assert!(store.append(&cancelled.ticket, "parte"));
        assert_eq!(store.cancel(&id), Some(cancelled.ticket.request_id.clone()));
        assert_eq!(store.cancel(&id), None);
        let revision = store.revision();
        assert!(!store.append(&cancelled.ticket, " tarde"));
        assert!(!store.complete(&cancelled.ticket, "tarde"));
        assert_eq!(store.revision(), revision);
        assert_eq!(last(&store, &id).text, "parte");

        let next = store.send(&id, "dois", Vec::new()).unwrap();
        assert!(!store.complete(&cancelled.ticket, "tarde"));
        assert!(store.fail(&next.ticket, TurnFailure::Service));
        assert!(!store.append(&next.ticket, "x"));
        assert_eq!(
            last(&store, &id).state,
            TurnState::Failed(TurnFailure::Service)
        );

        let removed = store.send(&id, "três", Vec::new()).unwrap();
        assert!(store.remove(&id).is_some());
        assert!(!store.complete(&removed.ticket, "tarde"));
        assert!(store.get(&id).is_none());
    }

    #[test]
    fn switching_conversation_project_or_account_never_mixes_replies() {
        let store = ChatStore::new();
        let first = store.create(new(Some("atlas"), "a"));
        let second = store.create(new(Some("atlas"), "a"));
        let other_account = store.create(new(Some("atlas"), "b"));
        let other_project = store.create(new(Some("boreal"), "a"));
        assert_ne!(first, second);

        let one = store.send(&first, "um", Vec::new()).unwrap();
        store.select(&second);
        let two = store.send(&second, "dois", Vec::new()).unwrap();
        store.select(&other_account);
        let three = store.send(&other_account, "três", Vec::new()).unwrap();
        store.select(&other_project);
        assert_eq!(
            store.set_target(&first, account("b"), "b".into(), "m2".into(), "M2".into()),
            Err(ChatError::Busy)
        );
        assert!(store.append(&two.ticket, "R2"));
        assert!(store.append(&one.ticket, "R1"));
        assert!(store.append(&three.ticket, "R3"));

        // Desconectar a conta b não toca nas respostas da conta a.
        assert_eq!(
            store.disconnect(&account("b")),
            vec![three.ticket.request_id.clone()]
        );
        assert_eq!(
            last(&store, &other_account).state,
            TurnState::Cancelled {
                by_disconnect: true
            }
        );
        assert!(!store.append(&three.ticket, "tarde"));
        assert!(store.complete(&one.ticket, ""));
        assert!(store.complete(&two.ticket, ""));

        assert_eq!(texts(&store.context(&first)), ["um", "R1"]);
        assert_eq!(texts(&store.context(&second)), ["dois", "R2"]);
        assert_eq!(last(&store, &other_account).text, "R3");
        assert!(store.context(&other_project).is_empty());

        store
            .set_target(&first, account("b"), "b".into(), "m2".into(), "M2".into())
            .unwrap();
        let moved = store.send(&first, "segue", Vec::new()).unwrap();
        assert_eq!(texts(&moved.history), ["um", "R1"]);
        assert_eq!(store.get(&second).unwrap().account, account("a"));
    }

    #[test]
    fn resend_is_explicit_and_does_not_duplicate_the_user_turn() {
        let store = ChatStore::new();
        let id = store.create(new(None, "a"));
        assert_eq!(store.resend(&id), Err(ChatError::NothingToResend));
        turn_up(&store, &id, "A", "ra");
        let failed = store.send(&id, "B", Vec::new()).unwrap();
        assert!(store.uncertain(&failed.ticket));
        turn_up(&store, &id, "C", "rc");

        let again = store.resend(&id).unwrap();
        assert_eq!(again.user, "B");
        assert_eq!(texts(&again.history), ["A", "ra"]);
        assert!(!store.complete(&failed.ticket, "tarde"));
        assert!(store.complete(&again.ticket, "rb"));
        let conversation = store.get(&id).unwrap();
        assert_eq!(conversation.turns.len(), 6);
        assert_eq!(conversation.turns[3].text, "rb");

        let attached = TurnAttachment {
            name: "a.kt".into(),
            bytes: 1,
        };
        let out = store.send(&id, "D", vec![attached]).unwrap();
        assert!(store.fail(&out.ticket, TurnFailure::Offline));
        assert_eq!(store.resend(&id), Err(ChatError::AttachmentsNeedReattach));
    }

    #[test]
    fn context_keeps_only_completed_turns_within_the_android_limits() {
        let store = ChatStore::new();
        let id = store.create(new(None, "a"));
        for i in 0..20 {
            turn_up(&store, &id, &format!("p{i}"), &format!("r{i}"));
        }
        let out = store.send(&id, "falhou", Vec::new()).unwrap();
        store.fail(&out.ticket, TurnFailure::Model);
        store.send(&id, "andamento", Vec::new()).unwrap();

        let context = store.context(&id);
        assert_eq!(context.len(), MAX_HISTORY_MESSAGES);
        assert_eq!(context[0].text, "p8");
        assert_eq!(context[0].role, ChatRole::User);
        assert_eq!(context[23].text, "r19");
        assert_eq!(store.get(&id).unwrap().omitted_from_context(), 16);

        let big = store.create(new(None, "a"));
        let reply = "é".repeat(60_000);
        turn_up(&store, &big, "um", &reply);
        turn_up(&store, &big, "dois", &reply);
        assert_eq!(texts(&store.context(&big)), ["dois", reply.as_str()]);

        // A mais nova entra inteira mesmo maior que o limite.
        let huge = store.create(new(None, "a"));
        let reply = "x".repeat(MAX_HISTORY_CHARS + 1);
        turn_up(&store, &huge, "oi", &reply);
        assert_eq!(texts(&store.context(&huge)), [reply.as_str()]);
    }

    #[test]
    fn attachment_reference_follows_without_content() {
        let store = ChatStore::new();
        let id = store.create(new(None, "a"));
        let attach = |name: &str, bytes| TurnAttachment {
            name: name.into(),
            bytes,
        };
        let out = store
            .send(
                &id,
                "veja",
                vec![attach("a.kt", 120), attach("b.log", 2_000)],
            )
            .unwrap();
        store.complete(&out.ticket, "ok");
        assert_eq!(
            store.context(&id)[0].text,
            "veja\n[Anexo no turno: a.kt (120 B), b.log (2 KiB)]"
        );
    }

    #[test]
    fn limits_and_masking_apply_before_anything_is_stored() {
        let store = ChatStore::new();
        let id = store.create(new(None, "a"));
        assert_eq!(
            store.send(&id, "   ", Vec::new()),
            Err(ChatError::EmptyText)
        );
        assert_eq!(
            store.send(&id, &"z".repeat(MAX_USER_CHARS + 1), Vec::new()),
            Err(ChatError::TooLarge)
        );
        assert_eq!(
            store.send("nenhuma", "oi", Vec::new()),
            Err(ChatError::Missing)
        );
        let key = format!("sk-ant-api03-{}", "a1B2c3D4".repeat(6));
        let out = store.send(&id, &format!("use {key}"), Vec::new()).unwrap();
        assert!(!out.user.contains(&key));
        assert!(!store.get(&id).unwrap().title.contains(&key));

        store.append(&out.ticket, &"y".repeat(MAX_RESPONSE_CHARS - 1));
        store.append(&out.ticket, "ééé");
        let reply = last(&store, &id);
        assert_eq!(reply.text.chars().count(), MAX_RESPONSE_CHARS);
        assert!(reply.truncated);
        store.complete(&out.ticket, &"w".repeat(MAX_RESPONSE_CHARS + 10));
        assert_eq!(last(&store, &id).text.len(), MAX_RESPONSE_CHARS);
        assert!(last(&store, &id).truncated);

        let long = store.create(new(None, "a"));
        store.send(&long, &"ç".repeat(60), Vec::new()).unwrap();
        assert_eq!(
            store.get(&long).unwrap().title,
            format!("{}…", "ç".repeat(TITLE_CHARS))
        );
    }

    #[test]
    fn restored_request_is_interrupted_and_never_resent_by_itself() {
        let source = ChatStore::new();
        let id = source.create(new(Some("atlas"), "a"));
        let out = source.send(&id, "B", Vec::new()).unwrap();
        source.append(&out.ticket, "trecho");

        let store = ChatStore::new();
        assert_eq!(store.restore(vec![source.get(&id).unwrap()]), 1);
        assert_eq!(store.restore(vec![source.get(&id).unwrap()]), 0);
        assert_eq!(store.current_id(), Some(id.clone()));
        let conversation = store.get(&id).unwrap();
        assert_eq!(conversation.active_request(), None);
        assert!(
            conversation
                .turns
                .iter()
                .all(|t| t.state == TurnState::Interrupted)
        );
        assert!(!store.complete(&out.ticket, "tarde"));
        assert!(store.context(&id).is_empty());
        assert_eq!(store.resend(&id).unwrap().user, "B");
    }

    #[test]
    fn private_conversation_is_never_persistable_and_vanishes_on_close() {
        let store = ChatStore::new();
        let kept = store.create(new(None, "a"));
        turn_up(&store, &kept, "pública", "ok");
        let since = store.revision();
        let secret = store.create_private(new(Some("atlas"), "a"));
        turn_up(&store, &secret, "MARCADOR", "ok");
        store.set_pinned(&secret, true).unwrap();
        store.rename(&secret, "MARCADOR").unwrap();
        assert!(store.get(&secret).unwrap().is_private());
        assert!(store.persistable_since(since).is_empty());
        assert_eq!(store.persistable_since(0).len(), 1);
        assert!(!format!("{:?}", store.get(&secret).unwrap()).contains("MARCADOR"));
        assert!(!format!("{:?}", store.list()).contains("MARCADOR"));

        assert!(store.close(&secret).is_some());
        assert!(store.get(&secret).is_none());
        assert_eq!(store.current_id(), Some(kept.clone()));
        assert!(store.close(&kept).is_none());
        assert!(store.get(&kept).is_some());
        assert_eq!(store.current_id(), None);
        assert!(store.select(&kept));
    }

    #[test]
    fn search_ids_matches_title_and_messages_without_crossing_turn_boundaries() {
        let store = ChatStore::new();
        let by_title = store.create(new(None, "a"));
        store.rename(&by_title, "Filtros").unwrap();

        let by_unicode = store.create(new(None, "a"));
        store.rename(&by_unicode, "x").unwrap();
        turn_up(&store, &by_unicode, "o PREÇO fica", "ok");

        let archived = store.create(new(None, "a"));
        store.rename(&archived, "x").unwrap();
        turn_up(&store, &archived, "alpha", "beta");
        store.set_archived(&archived, true).unwrap();

        assert!(store.search_ids("").is_empty());
        assert!(store.search_ids("   \t\n ").is_empty());
        // Blank queries must not populate the lazy search cache.
        assert!(store.lock().search_cache.is_empty());

        assert_eq!(store.search_ids("FILT"), HashSet::from([by_title.clone()]));
        assert_eq!(
            store.search_ids("preço"),
            HashSet::from([by_unicode.clone()])
        );
        assert_eq!(
            store.search_ids("  PREÇO  "),
            HashSet::from([by_unicode.clone()])
        );
        assert_eq!(store.search_ids("ALPHA"), HashSet::from([archived.clone()]));
        assert!(store.search_ids("zz").is_empty());

        // Must not match across adjacent turn boundaries or title/turn boundary.
        assert!(store.search_ids("alphabeta").is_empty());
        assert!(store.search_ids("xalpha").is_empty());
    }

    #[test]
    fn search_ids_invalidates_cache_on_mutations_and_drops_removed_entries() {
        let store = ChatStore::new();
        let id = store.create(new(None, "a"));
        store.rename(&id, "Inicial").unwrap();
        assert_eq!(store.search_ids("inicial"), HashSet::from([id.clone()]));

        // rename
        store.rename(&id, "Renomeado").unwrap();
        assert!(store.search_ids("inicial").is_empty());
        assert_eq!(store.search_ids("RENOMEADO"), HashSet::from([id.clone()]));

        // send + append + complete
        let out = store.send(&id, "Pergunta Única", Vec::new()).unwrap();
        assert_eq!(store.search_ids("única"), HashSet::from([id.clone()]));
        assert!(store.append(&out.ticket, "Trecho Parcial"));
        assert_eq!(store.search_ids("parcial"), HashSet::from([id.clone()]));
        assert!(store.complete(&out.ticket, "Resposta Final"));
        assert!(store.search_ids("parcial").is_empty());
        assert_eq!(store.search_ids("final"), HashSet::from([id.clone()]));

        // resend clears old assistant reply text
        let failed = store.send(&id, "Segunda", Vec::new()).unwrap();
        assert!(store.append(&failed.ticket, "Obsoleto"));
        assert!(store.fail(&failed.ticket, TurnFailure::Offline));
        assert_eq!(store.search_ids("obsoleto"), HashSet::from([id.clone()]));
        let retry = store.resend(&id).unwrap();
        assert!(store.search_ids("obsoleto").is_empty());
        assert!(store.complete(&retry.ticket, "Substituido"));
        assert_eq!(store.search_ids("substituido"), HashSet::from([id.clone()]));

        // restore adds a new conversation and makes it searchable
        let source = ChatStore::new();
        let restored_id = source.create(new(Some("atlas"), "a"));
        turn_up(&source, &restored_id, "Restaurada", "Conteúdo");
        let restored_conv = source.get(&restored_id).unwrap();
        assert_eq!(store.restore(vec![restored_conv]), 1);
        assert_eq!(
            store.search_ids("restaurada"),
            HashSet::from([restored_id.clone()])
        );

        // remove drops both item and cached search entry
        assert!(store.remove(&id).is_some());
        assert!(store.search_ids("renomeado").is_empty());
        assert!(!store.lock().search_cache.contains_key(&id));
        assert!(store.lock().search_cache.contains_key(&restored_id));
    }

    #[test]
    fn search_ids_reuses_cached_entries_across_repeated_queries() {
        let store = ChatStore::new();
        let first = store.create(new(None, "a"));
        turn_up(&store, &first, "Primeira pergunta", "Primeira resposta");
        let second = store.create(new(None, "a"));
        turn_up(&store, &second, "Segunda pergunta", "Segunda resposta");

        // Lazy: no cache entries built before any non-empty search.
        {
            let inner = store.lock();
            assert!(inner.search_cache.is_empty());
            assert_eq!(inner.search_cache_builds, 0);
        }

        // First search populates both entries once.
        assert_eq!(store.search_ids("primeira"), HashSet::from([first.clone()]));
        let (first_ptr, second_ptr) = {
            let inner = store.lock();
            assert_eq!(inner.search_cache.len(), 2);
            assert_eq!(inner.search_cache_builds, 2);
            (
                inner.search_cache[&first].title.as_ptr(),
                inner.search_cache[&second].title.as_ptr(),
            )
        };

        // Repeated searches on unchanged conversations reuse cached entries without rebuilding.
        assert_eq!(store.search_ids("segunda"), HashSet::from([second.clone()]));
        assert_eq!(
            store.search_ids("pergunta"),
            HashSet::from([first.clone(), second.clone()])
        );
        assert!(store.search_ids("inexistente").is_empty());
        {
            let inner = store.lock();
            assert_eq!(inner.search_cache_builds, 2);
            assert_eq!(inner.search_cache[&first].title.as_ptr(), first_ptr);
            assert_eq!(inner.search_cache[&second].title.as_ptr(), second_ptr);
        }

        // Mutating only `first` rebuilds only `first` on the next search.
        store.rename(&first, "Novo título").unwrap();
        assert_eq!(store.search_ids("título"), HashSet::from([first.clone()]));
        {
            let inner = store.lock();
            assert_eq!(inner.search_cache_builds, 3);
            assert_eq!(inner.search_cache[&second].title.as_ptr(), second_ptr);
        }
    }

    #[test]
    #[ignore = "manual performance benchmark: run with --release -- --ignored --nocapture"]
    fn bench_search_ids_vs_legacy_scan() {
        use std::time::Instant;

        const CONVERSATIONS: usize = 200;
        const TURNS_PER_CONVERSATION: usize = 20;
        const TURN_BYTES: usize = 4_096;
        const QUERIES: usize = 50;

        let store = ChatStore::new();
        let filler = "Lorem Ipsum Dolor Sit Amet Consectetur Adipiscing Elit. ".repeat(80);
        let filler = &filler[..TURN_BYTES];

        for c in 0..CONVERSATIONS {
            let id = store.create(new(Some("atlas"), "a"));
            store.rename(&id, &format!("Conversa Número {c}")).unwrap();
            for t in 0..(TURNS_PER_CONVERSATION / 2) {
                let user = format!("Turno {c}-{t} {filler}");
                let reply = if c % 25 == 0 && t == 5 {
                    format!("Preço Especial Marcador-{c} {filler}")
                } else {
                    format!("Resposta {c}-{t} {filler}")
                };
                turn_up(&store, &id, &user, &reply);
            }
        }

        let queries: Vec<String> = (0..QUERIES)
            .map(|i| match i % 5 {
                0 => "preço especial".to_string(),
                1 => "marcador-50".to_string(),
                2 => "conversa número 199".to_string(),
                3 => "nao-existe-em-lugar-nenhum".to_string(),
                _ => "turno 100-3".to_string(),
            })
            .collect();

        let legacy_search = |q: &str| -> HashSet<String> {
            let needle = q.trim().to_lowercase();
            store
                .list()
                .into_iter()
                .filter(|row| {
                    let turns = store.get(&row.id).map(|c| c.turns).unwrap_or_default();
                    row.title.to_lowercase().contains(&needle)
                        || turns
                            .iter()
                            .any(|t| t.text.to_lowercase().contains(&needle))
                })
                .map(|row| row.id)
                .collect()
        };

        let legacy_start = Instant::now();
        let mut legacy_results = Vec::with_capacity(QUERIES);
        for q in &queries {
            legacy_results.push(legacy_search(q));
        }
        let legacy_elapsed = legacy_start.elapsed();

        let cold_start = Instant::now();
        let cold_hit = store.search_ids(&queries[0]);
        let cold_elapsed = cold_start.elapsed();
        assert_eq!(cold_hit, legacy_results[0]);

        let warm_start = Instant::now();
        let mut cached_results = Vec::with_capacity(QUERIES);
        for q in &queries {
            cached_results.push(store.search_ids(q));
        }
        let warm_elapsed = warm_start.elapsed();

        assert_eq!(cached_results, legacy_results);
        let speedup = legacy_elapsed.as_secs_f64() / warm_elapsed.as_secs_f64().max(f64::EPSILON);
        println!(
            "legacy ({QUERIES} queries): {:?} ({:.2} ms/query)",
            legacy_elapsed,
            legacy_elapsed.as_secs_f64() * 1000.0 / QUERIES as f64
        );
        println!("search_ids cold (1st query): {:?}", cold_elapsed);
        println!(
            "search_ids warm ({QUERIES} queries): {:?} ({:.2} ms/query, {:.1}x speedup)",
            warm_elapsed,
            warm_elapsed.as_secs_f64() * 1000.0 / QUERIES as f64,
            speedup
        );
    }
}
