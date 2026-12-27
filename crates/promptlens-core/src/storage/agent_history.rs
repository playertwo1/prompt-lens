//! Conversas salvas em SQLite, só com consentimento.
//!
//! Um registro JSON versionado por conversa (o contrato de `docs/qa/evolucao-v1/fixtures`) mais as
//! colunas de índice. Tudo é bloqueante: o chamador escolhe onde rodar.

use crate::agent_chat::{AccountRef, Conversation, Turn, TurnAttachment, TurnFailure, TurnState};
use crate::context::secrets::redact_secrets;
use crate::providers::ChatRole;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Params, params};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Nome do arquivo dentro da pasta de dados do aplicativo.
pub const FILE_NAME: &str = "agent-history.sqlite3";
const SCHEMA_VERSION: i64 = 1;
const RECORD_VERSION: u64 = 1;

const SCHEMA: &str = "
CREATE TABLE conversations (
    id          TEXT PRIMARY KEY NOT NULL,
    project_key TEXT,
    updated_ms  INTEGER NOT NULL,
    pinned      INTEGER NOT NULL,
    archived    INTEGER NOT NULL,
    search_fold TEXT NOT NULL,
    data        TEXT NOT NULL
);
CREATE INDEX conversations_project ON conversations(project_key, archived, updated_ms);
";

/// A escolha da pessoa sobre gravar conversas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryConsent {
    PersistentOptIn,
    Off,
}

/// Como o arquivo abriu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryStatus {
    Ready,
    /// O arquivo anterior não abriu; foi guardado com outro nome e um novo começou.
    Quarantined,
}

/// Falha do histórico, sem conteúdo de conversa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryError {
    /// Gravado por uma versão mais nova: fica intacto.
    NewerVersion,
    Storage,
    Private,
    NoConsent,
    NotFound,
    /// O registro existe, esta versão não o lê e ele não é sobrescrito.
    Unreadable,
    /// Excluída nesta sessão: gravação atrasada não a recria.
    Deleted,
}

impl HistoryError {
    /// Chave estável para a interface traduzir.
    pub fn key(self) -> &'static str {
        match self {
            Self::NewerVersion => "history.newer_version",
            Self::Storage => "history.storage",
            Self::Private => "history.private",
            Self::NoConsent => "history.no_consent",
            Self::NotFound => "history.not_found",
            Self::Unreadable => "history.unreadable",
            Self::Deleted => "history.deleted",
        }
    }
}

impl fmt::Display for HistoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl std::error::Error for HistoryError {}

impl From<rusqlite::Error> for HistoryError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}

/// Filtro de projeto de uma listagem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectFilter<'a> {
    All,
    NoProject,
    Project(&'a str),
}

/// Conversas legíveis e quantos registros ficaram guardados sem poder ser lidos.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub conversations: Vec<Conversation>,
    pub unreadable: usize,
}

struct Db {
    conn: Connection,
    deleted: HashSet<String>,
    known_readable: HashSet<String>,
    data_version: i64,
}

impl Db {
    fn sync_data_version(&mut self) -> Result<(), HistoryError> {
        let current = data_version(&self.conn)?;
        if current != self.data_version {
            self.known_readable.clear();
            self.data_version = current;
        }
        Ok(())
    }
}

/// Histórico de conversas em disco.
pub struct AgentHistoryStore {
    db: Mutex<Db>,
    status: HistoryStatus,
}

impl AgentHistoryStore {
    /// Abre ou cria o arquivo. Um arquivo corrompido é separado, nunca apagado.
    pub fn open(path: &Path) -> Result<Self, HistoryError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|_| HistoryError::Storage)?;
        }
        let (conn, status) = match connect(path) {
            Ok(conn) => (conn?, HistoryStatus::Ready),
            Err(e)
                if matches!(
                    e.sqlite_error_code(),
                    Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
                ) =>
            {
                quarantine(path).map_err(|_| HistoryError::Storage)?;
                (connect(path)??, HistoryStatus::Quarantined)
            }
            Err(e) => return Err(e.into()),
        };
        let data_version = data_version(&conn)?;
        Ok(Self {
            db: Mutex::new(Db {
                conn,
                deleted: HashSet::new(),
                known_readable: HashSet::new(),
                data_version,
            }),
            status,
        })
    }

    pub fn status(&self) -> HistoryStatus {
        self.status
    }

    fn lock(&self) -> MutexGuard<'_, Db> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Grava a conversa inteira em uma transação.
    pub fn save(
        &self,
        conversation: &Conversation,
        consent: HistoryConsent,
    ) -> Result<(), HistoryError> {
        if conversation.is_private() {
            return Err(HistoryError::Private);
        }
        if consent != HistoryConsent::PersistentOptIn {
            return Err(HistoryError::NoConsent);
        }
        let mut db = self.lock();
        if db.deleted.contains(&conversation.id) {
            return Err(HistoryError::Deleted);
        }
        db.sync_data_version()?;
        if !db.known_readable.contains(&conversation.id) {
            match read(&db.conn, &conversation.id) {
                Ok(_) | Err(HistoryError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        write(&db.conn, conversation)?;
        db.known_readable.insert(conversation.id.clone());
        Ok(())
    }

    pub fn load(&self, id: &str) -> Result<Conversation, HistoryError> {
        read(&self.lock().conn, id)
    }

    /// Fixadas primeiro, depois as mais recentes.
    pub fn list(
        &self,
        project: ProjectFilter<'_>,
        archived: bool,
    ) -> Result<Listing, HistoryError> {
        let (filtered, key) = match project {
            ProjectFilter::All => (false, None),
            ProjectFilter::NoProject => (true, None),
            ProjectFilter::Project(key) => (true, Some(key)),
        };
        collect(
            &self.lock().conn,
            "SELECT data FROM conversations
             WHERE archived = ?1 AND (NOT ?2 OR project_key IS ?3)
             ORDER BY pinned DESC, updated_ms DESC",
            params![archived, filtered, key],
        )
    }

    /// Título ou texto, sem diferenciar maiúsculas e acentos; busca vazia não casa nada.
    pub fn search(&self, query: &str) -> Result<Listing, HistoryError> {
        let needle = fold(query.trim());
        if needle.is_empty() {
            return Ok(Listing::default());
        }
        collect(
            &self.lock().conn,
            "SELECT data FROM conversations WHERE instr(search_fold, ?1) > 0
             ORDER BY pinned DESC, updated_ms DESC",
            params![needle],
        )
    }

    /// Renomear grava texto novo, por isso exige consentimento.
    pub fn rename(
        &self,
        id: &str,
        title: &str,
        consent: HistoryConsent,
    ) -> Result<(), HistoryError> {
        if consent != HistoryConsent::PersistentOptIn {
            return Err(HistoryError::NoConsent);
        }
        let title = title.trim();
        self.update(id, |c| title.clone_into(&mut c.title))
    }

    pub fn set_pinned(&self, id: &str, pinned: bool) -> Result<(), HistoryError> {
        self.update(id, |c| c.pinned = pinned)
    }

    /// Arquiva (`true`) ou restaura (`false`).
    pub fn set_archived(&self, id: &str, archived: bool) -> Result<(), HistoryError> {
        self.update(id, |c| c.archived = archived)
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut Conversation)) -> Result<(), HistoryError> {
        let db = self.lock();
        let mut conversation = read(&db.conn, id)?;
        change(&mut conversation);
        write(&db.conn, &conversation)
    }

    /// Apaga o registro, mesmo ilegível: é um pedido explícito da pessoa.
    pub fn delete(&self, id: &str) -> Result<(), HistoryError> {
        let mut db = self.lock();
        db.deleted.insert(id.to_owned());
        db.known_readable.remove(id);
        db.conn
            .execute("DELETE FROM conversations WHERE id = ?1", [id])?;
        // Tira do diário os bytes já apagados do banco; se outro leitor impedir, fica para depois.
        let _ = db
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        Ok(())
    }
}

fn connect(path: &Path) -> rusqlite::Result<Result<Connection, HistoryError>> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // A versão é lida antes de qualquer escrita: um esquema futuro não é tocado.
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        return Ok(Err(HistoryError::NewerVersion));
    }
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA secure_delete = ON;",
    )?;
    if version < SCHEMA_VERSION {
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(SCHEMA)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
    }
    // Lê uma linha de verdade: um cabeçalho válido pode esconder páginas ilegíveis.
    conn.query_row("SELECT id FROM conversations LIMIT 1", [], |_| Ok(()))
        .optional()?;
    Ok(Ok(conn))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn quarantine(path: &Path) -> std::io::Result<()> {
    let mut n = 1;
    let mut target = with_suffix(path, ".ilegivel.1");
    while target.exists() {
        n += 1;
        target = with_suffix(path, &format!(".ilegivel.{n}"));
    }
    // Os auxiliares acompanham: o diário pode ter turnos ainda não consolidados.
    for suffix in ["-journal", "-wal", "-shm"] {
        let side = with_suffix(path, suffix);
        if side.exists() {
            std::fs::rename(side, with_suffix(&target, suffix))?;
        }
    }
    std::fs::rename(path, target)
}

fn parse(text: &str) -> Option<Conversation> {
    match decode(&serde_json::from_str(text).ok()?) {
        Decoded::Ok(conversation) => Some(*conversation),
        Decoded::Future | Decoded::Invalid => None,
    }
}

fn data_version(conn: &Connection) -> Result<i64, HistoryError> {
    conn.query_row("PRAGMA data_version", [], |r| r.get(0))
        .map_err(HistoryError::from)
}

fn read(conn: &Connection, id: &str) -> Result<Conversation, HistoryError> {
    let data = conn
        .query_row("SELECT data FROM conversations WHERE id = ?1", [id], |r| {
            Ok(r.get::<_, String>(0).ok())
        })
        .optional()?
        .ok_or(HistoryError::NotFound)?;
    data.as_deref()
        .and_then(parse)
        .ok_or(HistoryError::Unreadable)
}

fn write(conn: &Connection, conversation: &Conversation) -> Result<(), HistoryError> {
    let record = encode(conversation);
    // A busca indexa o mesmo texto mascarado que vai no registro.
    let mut searchable = vec![record["title"].as_str().unwrap_or_default()];
    for message in record["messages"].as_array().into_iter().flatten() {
        searchable.push(message["text"].as_str().unwrap_or_default());
    }
    conn.execute(
        "INSERT INTO conversations (id, project_key, updated_ms, pinned, archived, search_fold, data)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(id) DO UPDATE SET project_key = ?2, updated_ms = ?3, pinned = ?4,
             archived = ?5, search_fold = ?6, data = ?7",
        params![
            conversation.id,
            conversation.project_key,
            conversation.updated_ms,
            conversation.pinned,
            conversation.archived,
            fold(&searchable.join("\n")),
            record.to_string(),
        ],
    )?;
    Ok(())
}

fn collect(conn: &Connection, sql: &str, args: impl Params) -> Result<Listing, HistoryError> {
    let mut statement = conn.prepare(sql)?;
    let mut rows = statement.query(args)?;
    let mut listing = Listing::default();
    while let Some(row) = rows.next()? {
        match row.get::<_, String>(0).ok().as_deref().and_then(parse) {
            Some(conversation) => listing.conversations.push(conversation),
            None => listing.unreadable += 1,
        }
    }
    Ok(listing)
}

fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

/// Resposta incompleta pode parar no meio de um segredo, que a máscara não reconhece: a última
/// palavra fica fora.
fn stored_text(turn: &Turn) -> String {
    let settled = if turn.role == ChatRole::Assistant && turn.state != TurnState::Completed {
        turn.text.trim_end_matches(|c: char| !c.is_whitespace())
    } else {
        &turn.text
    };
    redact_secrets(settled)
}

fn masked(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(redact_secrets(text)),
        Value::Array(items) => items.iter().map(masked).collect(),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), masked(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn encode(c: &Conversation) -> Value {
    let messages: Vec<Value> = c
        .turns
        .iter()
        .enumerate()
        .map(|(seq, turn)| {
            let mut message = json!({
                "id": turn.id,
                "seq": seq,
                "role": match turn.role {
                    ChatRole::User => "user",
                    ChatRole::Assistant => "assistant",
                },
                "text": stored_text(turn),
                "state": turn.state.key(),
                "requestId": turn.request_id,
                "truncated": turn.truncated,
                "createdAt": turn.created_ms,
            });
            match turn.state {
                TurnState::Failed(failure) => message["failure"] = failure.key().into(),
                TurnState::Cancelled {
                    by_disconnect: true,
                } => message["byDisconnect"] = true.into(),
                _ => {}
            }
            if !turn.attachments.is_empty() {
                message["attachments"] = turn
                    .attachments
                    .iter()
                    .map(|a| json!({"name": a.name, "bytes": a.bytes}))
                    .collect();
            }
            message
        })
        .collect();
    let mut record = json!({
        "schema": RECORD_VERSION,
        "id": c.id,
        "title": redact_secrets(&c.title),
        "createdAt": c.created_ms,
        "updatedAt": c.updated_ms,
        "projectId": c.project_key,
        "projectName": c.project_name,
        "account": {
            "provider": c.account.provider,
            "account": c.account.account,
            "organization": c.account.organization,
        },
        "accountName": c.account_name,
        "modelId": c.model_id,
        "modelName": c.model_name,
        "favorite": c.pinned,
        "archived": c.archived,
        "messages": messages,
    });
    if let Some(state) = &c.skill_state {
        record["skillState"] = masked(state);
    }
    if !c.origins.is_empty()
        && let Ok(origins) = serde_json::to_value(&c.origins)
    {
        record["origins"] = masked(&origins);
    }
    if let Some(run) = &c.swarm_run {
        record["swarmRun"] = run.as_str().into();
    }
    record
}

enum Decoded {
    Ok(Box<Conversation>),
    Future,
    Invalid,
}

fn decode(root: &Value) -> Decoded {
    match root.get("schema").and_then(Value::as_u64) {
        Some(version) if version > RECORD_VERSION => Decoded::Future,
        Some(RECORD_VERSION) => {
            read_record(root).map_or(Decoded::Invalid, |c| Decoded::Ok(Box::new(c)))
        }
        _ => Decoded::Invalid,
    }
}

fn text(object: &Value, key: &str) -> Option<String> {
    object.get(key)?.as_str().map(str::to_owned)
}

fn number(object: &Value, key: &str) -> Option<i64> {
    object.get(key)?.as_i64()
}

fn flag(object: &Value, key: &str) -> bool {
    object.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn read_turn(message: &Value) -> Option<Turn> {
    let state = match message.get("state")?.as_str()? {
        "completed" => TurnState::Completed,
        // Pedido em andamento quando o processo acabou nunca volta ativo.
        "sending" | "streaming" | "cancelling" | "interrupted" => TurnState::Interrupted,
        "failed" => TurnState::Failed(TurnFailure::from_key(
            &text(message, "failure").unwrap_or_default(),
        )),
        "cancelled" => TurnState::Cancelled {
            by_disconnect: flag(message, "byDisconnect"),
        },
        _ => TurnState::Uncertain,
    };
    let attachments = match message.get("attachments").and_then(Value::as_array) {
        Some(items) => items
            .iter()
            .map(|a| {
                Some(TurnAttachment {
                    name: text(a, "name")?,
                    bytes: a.get("bytes")?.as_u64()?,
                })
            })
            .collect::<Option<_>>()?,
        None => Vec::new(),
    };
    Some(Turn {
        id: text(message, "id")?,
        role: match message.get("role")?.as_str()? {
            "user" => ChatRole::User,
            "assistant" => ChatRole::Assistant,
            _ => return None,
        },
        text: text(message, "text")?,
        state,
        request_id: text(message, "requestId"),
        truncated: flag(message, "truncated"),
        attachments,
        created_ms: number(message, "createdAt")?,
    })
}

fn read_record(root: &Value) -> Option<Conversation> {
    let account = root.get("account")?;
    let mut messages: Vec<(i64, Turn)> = match root.get("messages").and_then(Value::as_array) {
        Some(items) => items
            .iter()
            .map(|m| Some((number(m, "seq")?, read_turn(m)?)))
            .collect::<Option<_>>()?,
        None => Vec::new(),
    };
    messages.sort_by_key(|(seq, _)| *seq);
    // O contrato guarda a skill em campos soltos; aqui eles formam o estado opaco.
    let skill_state = root.get("skillState").cloned().or_else(|| {
        let fields: serde_json::Map<String, Value> =
            ["skill", "skillOnce", "skillPinned", "interview"]
                .into_iter()
                .filter_map(|key| Some((key.to_owned(), root.get(key)?.clone())))
                .collect();
        (!fields.is_empty()).then_some(Value::Object(fields))
    });
    let origins = match root.get("origins") {
        None | Some(Value::Null) => Vec::new(),
        Some(value) => serde_json::from_value(value.clone()).ok()?,
    };
    Some(Conversation {
        id: text(root, "id")?,
        title: text(root, "title")?,
        project_key: text(root, "projectId"),
        project_name: text(root, "projectName"),
        account: AccountRef {
            provider: text(account, "provider")?,
            account: text(account, "account")?,
            organization: text(account, "organization"),
        },
        account_name: text(root, "accountName")?,
        model_id: text(root, "modelId")?,
        model_name: text(root, "modelName")?,
        private: false,
        pinned: flag(root, "favorite"),
        archived: flag(root, "archived"),
        turns: messages.into_iter().map(|(_, turn)| turn).collect(),
        skill_state,
        origins,
        swarm_run: text(root, "swarmRun"),
        created_ms: number(root, "createdAt")?,
        updated_ms: number(root, "updatedAt")?,
        revision: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_chat::{ChatStore, NewConversation};
    use tempfile::{TempDir, tempdir};

    const OPT_IN: HistoryConsent = HistoryConsent::PersistentOptIn;

    fn open(dir: &TempDir) -> AgentHistoryStore {
        AgentHistoryStore::open(&dir.path().join(FILE_NAME)).unwrap()
    }

    fn new(project: Option<&str>, account: &str) -> NewConversation {
        NewConversation {
            project_key: project.map(str::to_owned),
            project_name: project.map(str::to_owned),
            account: AccountRef {
                provider: "simulado".into(),
                account: account.into(),
                organization: None,
            },
            account_name: account.into(),
            model_id: "modelo-x".into(),
            model_name: "Modelo X".into(),
        }
    }

    fn talk(store: &ChatStore, id: &str, ask: &str, reply: &str) -> Conversation {
        let out = store.send(id, ask, Vec::new()).unwrap();
        store.complete(&out.ticket, reply);
        store.get(id).unwrap()
    }

    fn ids(listing: &Listing) -> Vec<&str> {
        let mut ids: Vec<&str> = listing
            .conversations
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        ids.sort_unstable();
        ids
    }

    fn sorted<const N: usize>(mut ids: [&str; N]) -> [&str; N] {
        ids.sort_unstable();
        ids
    }

    fn bytes_on_disk(dir: &TempDir) -> Vec<u8> {
        std::fs::read_dir(dir.path())
            .unwrap()
            .flat_map(|entry| std::fs::read(entry.unwrap().path()).unwrap_or_default())
            .collect()
    }

    fn contains(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|w| w == needle.as_bytes())
    }

    fn raw(dir: &TempDir) -> Connection {
        Connection::open(dir.path().join(FILE_NAME)).unwrap()
    }

    #[test]
    fn conversations_survive_reopening_and_stay_apart() {
        let dir = tempdir().unwrap();
        let chat = ChatStore::new();
        let a1 = chat.create(new(Some("atlas"), "a"));
        let a2 = chat.create(new(Some("atlas"), "a"));
        let b = chat.create(new(Some("atlas"), "b"));
        let free = chat.create(new(None, "a"));
        {
            let history = open(&dir);
            for (i, id) in [&a1, &a2, &b, &free].into_iter().enumerate() {
                let conversation = talk(&chat, id, &format!("assunto {i}"), "ok");
                history.save(&conversation, OPT_IN).unwrap();
            }
        }
        let history = open(&dir);
        assert_eq!(history.status(), HistoryStatus::Ready);
        let atlas = history
            .list(ProjectFilter::Project("atlas"), false)
            .unwrap();
        assert_eq!(ids(&atlas), sorted([&a1, &a2, &b]));
        let loose = history.list(ProjectFilter::NoProject, false).unwrap();
        assert_eq!(ids(&loose), [free.as_str()]);
        assert_eq!(
            history
                .list(ProjectFilter::All, false)
                .unwrap()
                .conversations
                .len(),
            4
        );
        assert_eq!(history.load(&b).unwrap().account.account, "b");
        assert_eq!(history.load(&a2).unwrap().turns[0].text, "assunto 1");

        let restored = ChatStore::new();
        restored.restore(
            history
                .list(ProjectFilter::All, false)
                .unwrap()
                .conversations,
        );
        assert_eq!(restored.context(&a1), chat.context(&a1));
    }

    #[test]
    fn full_record_round_trips() {
        let dir = tempdir().unwrap();
        let chat = ChatStore::new();
        let id = chat.create(new(Some("atlas"), "a"));
        let attached = TurnAttachment {
            name: "Search.kt".into(),
            bytes: 120,
        };
        let out = chat.send(&id, "um", vec![attached]).unwrap();
        chat.fail(&out.ticket, TurnFailure::UsageLimit);
        let out = chat.send(&id, "dois", Vec::new()).unwrap();
        chat.disconnect(&new(None, "a").account);
        assert!(!chat.append(&out.ticket, "tarde"));
        chat.set_skill_state(
            &id,
            Some(json!({"skill": {"id": "grill-me", "version": 1}})),
        )
        .unwrap();
        chat.set_swarm_run(&id, Some("run-1".into())).unwrap();
        let mut expected = chat.get(&id).unwrap();

        open(&dir).save(&expected, OPT_IN).unwrap();
        expected.revision = 0;
        assert_eq!(open(&dir).load(&id).unwrap(), expected);
    }

    #[test]
    fn search_rename_pin_archive_and_delete() {
        let dir = tempdir().unwrap();
        let history = open(&dir);
        let chat = ChatStore::new();
        let budget = chat.create(new(None, "a"));
        let other = chat.create(new(None, "a"));
        history
            .save(&talk(&chat, &budget, "Orçamento anual", "ok"), OPT_IN)
            .unwrap();
        history
            .save(&talk(&chat, &other, "outra coisa", "100% pronto"), OPT_IN)
            .unwrap();

        let found = history.search("  ORCAMENTO ").unwrap();
        assert_eq!(ids(&found), [budget.as_str()]);
        assert_eq!(ids(&history.search("100%").unwrap()), [other.as_str()]);
        assert!(history.search("%_").unwrap().conversations.is_empty());
        assert!(history.search("  ").unwrap().conversations.is_empty());

        history.rename(&other, " Plano Boreal ", OPT_IN).unwrap();
        assert_eq!(
            history.rename(&other, "x", HistoryConsent::Off),
            Err(HistoryError::NoConsent)
        );
        assert_eq!(ids(&history.search("boreal").unwrap()), [other.as_str()]);

        history.set_pinned(&budget, true).unwrap();
        let listed = history.list(ProjectFilter::All, false).unwrap();
        assert_eq!(listed.conversations[0].id, budget);

        history.set_archived(&budget, true).unwrap();
        assert_eq!(
            ids(&history.list(ProjectFilter::All, false).unwrap()),
            [other.as_str()]
        );
        assert_eq!(
            ids(&history.list(ProjectFilter::All, true).unwrap()),
            [budget.as_str()]
        );
        history.set_archived(&budget, false).unwrap();
        assert!(!history.load(&budget).unwrap().archived);

        history.delete(&budget).unwrap();
        assert_eq!(history.load(&budget), Err(HistoryError::NotFound));
        assert_eq!(
            history.save(&chat.get(&budget).unwrap(), OPT_IN),
            Err(HistoryError::Deleted)
        );
        assert_eq!(
            history.set_pinned(&budget, true),
            Err(HistoryError::NotFound)
        );
        assert!(!contains(&bytes_on_disk(&dir), "Orçamento"));
    }

    #[test]
    fn private_or_unconsented_conversations_never_reach_disk() {
        let dir = tempdir().unwrap();
        let history = open(&dir);
        let chat = ChatStore::new();
        let public = chat.create(new(Some("atlas"), "a"));
        let public = talk(&chat, &public, "MARCADOR-PUBLICO", "ok");
        history.save(&public, OPT_IN).unwrap();

        let secret = chat.create_private(new(Some("atlas"), "a"));
        let secret = talk(
            &chat,
            &secret,
            "MARCADOR-PRIVADO-7f3a",
            "MARCADOR-PRIVADO-7f3a",
        );
        assert_eq!(history.save(&secret, OPT_IN), Err(HistoryError::Private));

        let unconsented = chat.create(new(None, "a"));
        let unconsented = talk(&chat, &unconsented, "MARCADOR-SEM-OPCAO", "ok");
        assert_eq!(
            history.save(&unconsented, HistoryConsent::Off),
            Err(HistoryError::NoConsent)
        );
        for conversation in chat.persistable_since(0) {
            assert!(!conversation.is_private());
        }

        let path = dir.path().join(FILE_NAME);
        for suffix in ["", "-wal", "-shm"] {
            let bytes = std::fs::read(with_suffix(&path, suffix)).unwrap();
            for marker in ["MARCADOR-PRIVADO", "MARCADOR-SEM-OPCAO", &secret.id] {
                assert!(!contains(&bytes, marker), "{marker} em {suffix:?}");
            }
        }
        assert!(contains(&bytes_on_disk(&dir), "MARCADOR-PUBLICO"));
    }

    #[test]
    fn secrets_and_cut_words_stay_out_of_the_file() {
        let dir = tempdir().unwrap();
        let history = open(&dir);
        let chat = ChatStore::new();
        let id = chat.create(new(None, "a"));
        let key = format!("sk-ant-api03-{}", "a1B2c3D4".repeat(6));
        talk(&chat, &id, "qual a chave?", &format!("sua chave é {key}"));
        let out = chat.send(&id, "de novo", Vec::new()).unwrap();
        chat.append(&out.ticket, "a chave é sk-ant-api03-a1B2");
        chat.set_skill_state(&id, Some(json!({"interview": {"goal": key}})))
            .unwrap();
        let conversation = chat.get(&id).unwrap();
        history.save(&conversation, OPT_IN).unwrap();

        let bytes = bytes_on_disk(&dir);
        assert!(!contains(&bytes, "sk-ant-api03"));
        let loaded = history.load(&id).unwrap();
        assert_eq!(loaded.turns[3].text, "a chave é ");
        assert_eq!(loaded.turns[3].state, TurnState::Interrupted);
        // Regravar o que já veio do disco não corta mais nada.
        history.set_pinned(&id, true).unwrap();
        assert_eq!(history.load(&id).unwrap().turns, loaded.turns);
    }

    #[test]
    fn unreadable_record_is_kept_and_does_not_block_the_others() {
        let dir = tempdir().unwrap();
        let history = open(&dir);
        let chat = ChatStore::new();
        let good = chat.create(new(None, "a"));
        let good = talk(&chat, &good, "boa", "ok");
        let bad = chat.create(new(None, "a"));
        let bad = talk(&chat, &bad, "ruim", "ok");
        history.save(&good, OPT_IN).unwrap();
        history.save(&bad, OPT_IN).unwrap();

        for broken in ["{\"schema\":99}", "não é json"] {
            raw(&dir)
                .execute(
                    "UPDATE conversations SET data = ?1 WHERE id = ?2",
                    params![broken, bad.id],
                )
                .unwrap();
            let listing = history.list(ProjectFilter::All, false).unwrap();
            assert_eq!(ids(&listing), [good.id.as_str()]);
            assert_eq!(listing.unreadable, 1);
            assert_eq!(history.load(&bad.id), Err(HistoryError::Unreadable));
            assert_eq!(history.save(&bad, OPT_IN), Err(HistoryError::Unreadable));
            assert_eq!(
                history.set_pinned(&bad.id, true),
                Err(HistoryError::Unreadable)
            );
            let kept: String = raw(&dir)
                .query_row(
                    "SELECT data FROM conversations WHERE id = ?1",
                    [&bad.id],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(kept, broken);
        }
        history.delete(&bad.id).unwrap();
        assert_eq!(
            history.list(ProjectFilter::All, false).unwrap().unreadable,
            0
        );
    }

    #[test]
    fn newer_schema_is_neither_downgraded_nor_deleted() {
        let dir = tempdir().unwrap();
        drop(open(&dir));
        raw(&dir)
            .execute_batch("PRAGMA user_version = 99; CREATE TABLE futuro (x);")
            .unwrap();
        let before = std::fs::read(dir.path().join(FILE_NAME)).unwrap();
        let result = AgentHistoryStore::open(&dir.path().join(FILE_NAME));
        assert_eq!(result.err(), Some(HistoryError::NewerVersion));
        assert_eq!(std::fs::read(dir.path().join(FILE_NAME)).unwrap(), before);
        assert_eq!(
            std::fs::read_dir(dir.path())
                .unwrap()
                .filter(|e| e
                    .as_ref()
                    .unwrap()
                    .path()
                    .to_string_lossy()
                    .contains("ilegivel"))
                .count(),
            0
        );
    }

    #[test]
    fn corrupt_file_is_set_aside_and_a_new_one_starts() {
        let dir = tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let garbage = "isto não é um banco ".repeat(200);
        std::fs::write(&path, &garbage).unwrap();
        let history = open(&dir);
        assert_eq!(history.status(), HistoryStatus::Quarantined);
        assert_eq!(
            std::fs::read_to_string(with_suffix(&path, ".ilegivel.1")).unwrap(),
            garbage
        );
        assert!(
            history
                .list(ProjectFilter::All, false)
                .unwrap()
                .conversations
                .is_empty()
        );
    }

    #[test]
    fn shared_session_contract_decodes_as_declared() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/qa/evolucao-v1/fixtures/contratos.json");
        let root: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut seen = 0;
        for case in root["cases"].as_array().unwrap() {
            if case["contract"] != "session" {
                continue;
            }
            seen += 1;
            let outcome = match decode(&case["value"]) {
                Decoded::Ok(_) => "ok",
                Decoded::Future => "future",
                Decoded::Invalid => "invalid",
            };
            assert_eq!(case["expect"], outcome, "{}", case["name"]);
        }
        assert!(seen >= 4);

        let valid = root["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["contract"] == "session" && c["name"] == "valido")
            .unwrap();
        let Decoded::Ok(session) = decode(&valid["value"]) else {
            panic!("exemplo válido não leu");
        };
        assert_eq!(session.project_key.as_deref(), Some("proj-atlas"));
        let order: Vec<&str> = session.turns.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(order, ["m1", "m2", "m3", "m4"]);
        assert_eq!(session.turns[0].attachments[0].name, "Search.kt");
        assert_eq!(session.turns[3].state, TurnState::Interrupted);
        assert_eq!(session.turns[3].text, "Trecho par");
        assert_eq!(
            session.skill_state,
            Some(json!({"skill": {"id": "grill-me", "version": 1}}))
        );
    }

    #[test]
    fn shared_s15_origens_fixture_decodes_round_trips_and_keeps_corrupt_intact() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/qa/spec-kit/fixtures/origens.json");
        let root: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = root["cases"].as_array().unwrap();
        let mut session_cases = 0;
        for case in cases {
            if case["contract"] != "session_meta" {
                continue;
            }
            session_cases += 1;
            let Decoded::Ok(session) = decode(&case["value"]) else {
                panic!("falhou ao decodificar {}", case["name"]);
            };
            let reencoded = encode(&session);
            let Decoded::Ok(again) = decode(&reencoded) else {
                panic!("falhou no round-trip de {}", case["name"]);
            };
            assert_eq!(session.origins, again.origins, "{}", case["name"]);
            if case["name"] == "s15-conversa-com-origens-completas" {
                assert_eq!(session.origins.len(), 3);
                assert_eq!(reencoded.get("origins"), case["value"].get("origins"));
            } else if case["name"] == "s15-sessao-antiga-sem-origins" {
                assert!(session.origins.is_empty());
                assert!(reencoded.get("origins").is_none());
            }
        }
        assert_eq!(session_cases, 2);

        // Registro com `origins` ilegível não vira vazio e a gravação é recusada.
        let dir = tempdir().unwrap();
        let history = open(&dir);
        let corrupt = json!({
            "schema": 1,
            "id": "corrupt-origins",
            "title": "Quebrada",
            "createdAt": 1000,
            "updatedAt": 2000,
            "projectId": null,
            "projectName": null,
            "account": {"provider": "simulado", "account": "a", "organization": null},
            "accountName": "a",
            "modelId": "m",
            "modelName": "M",
            "favorite": false,
            "origins": [{"id": "x", "kind": "desconhecido", "source": "projeto", "revision": "", "reason": "r"}]
        })
        .to_string();
        raw(&dir)
            .execute(
                "INSERT INTO conversations (id, project_key, updated_ms, pinned, archived, search_fold, data)
                 VALUES (?1, NULL, 2000, 0, 0, 'quebrada', ?2)",
                params!["corrupt-origins", corrupt],
            )
            .unwrap();
        assert_eq!(
            history.load("corrupt-origins"),
            Err(HistoryError::Unreadable)
        );
        let chat = ChatStore::new();
        let temp_id = chat.create(new(None, "a"));
        let mut replacement = talk(&chat, &temp_id, "x", "y");
        replacement.id = "corrupt-origins".into();
        assert_eq!(
            history.save(&replacement, OPT_IN),
            Err(HistoryError::Unreadable)
        );
        let still_there: String = raw(&dir)
            .query_row(
                "SELECT data FROM conversations WHERE id = 'corrupt-origins'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(still_there, corrupt);
    }

    #[test]
    fn cached_readability_invalidates_on_external_corruption() {
        let dir = tempdir().unwrap();
        let history = open(&dir);
        let chat = ChatStore::new();
        let id = chat.create(new(None, "a"));
        let conv = talk(&chat, &id, "primeira", "ok");

        history.save(&conv, OPT_IN).unwrap();
        let version_after_first = {
            let db = history.lock();
            assert!(db.known_readable.contains(&id));
            db.data_version
        };

        // Segunda gravação pela mesma conexão reaproveita o cache sem mudar `data_version`.
        let conv = talk(&chat, &id, "segunda", "ok 2");
        history.save(&conv, OPT_IN).unwrap();
        {
            let db = history.lock();
            assert!(db.known_readable.contains(&id));
            assert_eq!(db.data_version, version_after_first);
        }

        // Corrupção externa por outra conexão invalida `known_readable` via `PRAGMA data_version`
        // mesmo sem chamar `load` ou `list` antes de `save`.
        for broken in ["{\"schema\":99}", "não é json"] {
            raw(&dir)
                .execute(
                    "UPDATE conversations SET data = ?1 WHERE id = ?2",
                    params![broken, id],
                )
                .unwrap();
            assert_eq!(history.save(&conv, OPT_IN), Err(HistoryError::Unreadable));
            assert!(!history.lock().known_readable.contains(&id));
            let kept: String = raw(&dir)
                .query_row("SELECT data FROM conversations WHERE id = ?1", [&id], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(kept, broken);
        }
    }
}
