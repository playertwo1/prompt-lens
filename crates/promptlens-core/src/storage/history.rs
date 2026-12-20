//! Histórico de prompts em SQLite local (`rusqlite` com SQLite embutido + FTS5).
//!
//! Textos passam por `redact_secrets` antes de entrar: uma chave colada num pedido nunca chega ao disco.

use super::{Result, StorageError, now_ms};
use crate::context::secrets::redact_secrets;
use rusqlite::{Connection, Row, params, params_from_iter, types::Value};
use serde::Serialize;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

const NO_MAX_ID: i64 = i64::MIN;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS history (
    id          INTEGER PRIMARY KEY,
    created_ms  INTEGER NOT NULL,
    project     TEXT,
    model       TEXT NOT NULL DEFAULT '',
    profile_id  TEXT NOT NULL DEFAULT '',
    style       TEXT NOT NULL DEFAULT '',
    original    TEXT NOT NULL,
    enhanced    TEXT NOT NULL,
    duration_ms INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS history_created_id ON history(created_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS history_project_created ON history(project, created_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS history_model_created ON history(model, created_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS history_project_model_created ON history(project, model, created_ms DESC, id DESC);
DROP INDEX IF EXISTS history_created;
DROP INDEX IF EXISTS history_project;
DROP INDEX IF EXISTS history_model;
CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
    original, enhanced,
    content='history', content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER IF NOT EXISTS history_ai AFTER INSERT ON history BEGIN
    INSERT INTO history_fts(rowid, original, enhanced) VALUES (new.id, new.original, new.enhanced);
END;
CREATE TRIGGER IF NOT EXISTS history_ad AFTER DELETE ON history BEGIN
    INSERT INTO history_fts(history_fts, rowid, original, enhanced) VALUES ('delete', old.id, old.original, old.enhanced);
END;
CREATE TRIGGER IF NOT EXISTS history_au AFTER UPDATE OF original, enhanced ON history BEGIN
    INSERT INTO history_fts(history_fts, rowid, original, enhanced) VALUES ('delete', old.id, old.original, old.enhanced);
    INSERT INTO history_fts(rowid, original, enhanced) VALUES (new.id, new.original, new.enhanced);
END;
";

const SCHEMA_VERSION: i64 = 2;

const PINNED_MIGRATION_INDEXES: &str = "
CREATE INDEX IF NOT EXISTS history_pinned_created_id ON history(pinned DESC, created_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS history_project_pinned_created ON history(project, pinned DESC, created_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS history_model_pinned_created ON history(model, pinned DESC, created_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS history_project_model_pinned_created ON history(project, model, pinned DESC, created_ms DESC, id DESC);
CREATE INDEX IF NOT EXISTS history_style ON history(style);
";

const ORIGINAL_HASH_MIGRATION_INDEX: &str = "
CREATE INDEX IF NOT EXISTS history_original_hash_created_id ON history(original_hash, created_ms DESC, id DESC);
";

const UPGRADE_HISTORY_AU_TRIGGER: &str = "
DROP TRIGGER IF EXISTS history_au;
CREATE TRIGGER history_au AFTER UPDATE OF original, enhanced ON history BEGIN
    INSERT INTO history_fts(history_fts, rowid, original, enhanced) VALUES ('delete', old.id, old.original, old.enhanced);
    INSERT INTO history_fts(rowid, original, enhanced) VALUES (new.id, new.original, new.enhanced);
END;
";

/// Hash determinístico FNV-1a de 64 bits sobre os bytes UTF-8 de `text`.
fn original_hash(text: &str) -> i64 {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = FNV_OFFSET_BASIS;
    for &byte in text.as_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    i64::from_le_bytes(hash.to_le_bytes())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NewEntry {
    /// Chave canônica do projeto (`canonical_project_key`), se houver.
    pub project: Option<String>,
    pub model: String,
    pub profile_id: String,
    pub style: String,
    pub original: String,
    pub enhanced: String,
    pub duration_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub id: i64,
    pub created_ms: i64,
    pub project: Option<String>,
    pub model: String,
    pub profile_id: String,
    pub style: String,
    pub original: String,
    pub enhanced: String,
    pub duration_ms: i64,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntrySummary {
    pub id: i64,
    pub created_ms: i64,
    pub project: Option<String>,
    pub model: String,
    pub style: String,
    pub original_preview: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// Texto livre: busca full-text (prefixo, sem acentos, todas as palavras).
    pub text: Option<String>,
    pub project: Option<String>,
    pub model: Option<String>,
    pub style: Option<String>,
    pub pinned_only: bool,
    /// Cursor keyset `(pinned, created_ms, id)` para paginação cronológica sem `OFFSET` (ignorado em buscas FTS).
    pub before: Option<(bool, i64, i64)>,
    /// 0 = padrão (50).
    pub limit: usize,
    pub offset: usize,
}

impl Query {
    /// `true` quando há texto pesquisável/não vazio ou algum filtro ativo.
    pub fn has_filters(&self) -> bool {
        self.text.as_deref().is_some_and(|t| !t.trim().is_empty())
            || self.project.is_some()
            || self.model.is_some()
            || self.style.is_some()
            || self.pinned_only
    }
}

pub struct History {
    conn: Mutex<Connection>,
    max_id: AtomicI64,
}

fn row_to_entry(r: &Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: r.get(0)?,
        created_ms: r.get(1)?,
        project: r.get(2)?,
        model: r.get(3)?,
        profile_id: r.get(4)?,
        style: r.get(5)?,
        original: r.get(6)?,
        enhanced: r.get(7)?,
        duration_ms: r.get(8)?,
        pinned: r.get::<_, i64>(9)? != 0,
    })
}

fn row_to_summary(r: &Row<'_>) -> rusqlite::Result<EntrySummary> {
    Ok(EntrySummary {
        id: r.get(0)?,
        created_ms: r.get(1)?,
        project: r.get(2)?,
        model: r.get(3)?,
        style: r.get(4)?,
        original_preview: r.get(5)?,
        pinned: r.get::<_, i64>(6)? != 0,
    })
}

const COLUMNS: &str = "h.id, h.created_ms, h.project, h.model, h.profile_id, h.style, h.original, h.enhanced, h.duration_ms, h.pinned";
const SUMMARY_COLUMNS: &str =
    "h.id, h.created_ms, h.project, h.model, h.style, substr(h.original, 1, 240), h.pinned";
const HISTORY_FROM_PLAIN: &str = "FROM history h";
const HISTORY_FROM_FTS: &str = "FROM history_fts f JOIN history h ON h.id = f.rowid";

enum TextFilter {
    Fts(String),
    Unmatchable,
    None,
}

fn classify_text_filter(text: Option<&str>) -> TextFilter {
    let Some(text) = text else {
        return TextFilter::None;
    };
    if let Some(fts) = fts_query(text) {
        TextFilter::Fts(fts)
    } else if !text.trim().is_empty() {
        // texto sem nenhuma palavra pesquisável (só pontuação): nada casa
        TextFilter::Unmatchable
    } else {
        TextFilter::None
    }
}

fn format_where_clause(clauses: &[&str]) -> String {
    if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    }
}

struct SqlFilters {
    clauses: Vec<&'static str>,
    values: Vec<Value>,
}

impl SqlFilters {
    fn for_query(fts: Option<String>, q: &Query, qualified: bool) -> Self {
        let mut clauses = Vec::new();
        let mut values = Vec::new();
        if let Some(fts) = fts {
            clauses.push("history_fts MATCH ?");
            values.push(Value::Text(fts));
        }
        append_project_model_filters(&mut clauses, &mut values, q, qualified);
        Self { clauses, values }
    }

    fn push_clause(&mut self, clause: &'static str) {
        self.clauses.push(clause);
    }

    fn push_before(&mut self, before: (bool, i64, i64)) {
        let (pinned, created_ms, id) = before;
        self.clauses
            .push("(h.pinned, h.created_ms, h.id) < (?, ?, ?)");
        self.values.push(Value::Integer(i64::from(pinned)));
        self.values.push(Value::Integer(created_ms));
        self.values.push(Value::Integer(id));
    }

    fn push_max_id(&mut self, max_id: Option<i64>, qualified: bool) {
        if let Some(max_id) = max_id {
            self.clauses
                .push(if qualified { "h.id <= ?" } else { "id <= ?" });
            self.values.push(Value::Integer(max_id));
        }
    }

    fn finish(self) -> (String, Vec<Value>) {
        (format_where_clause(&self.clauses), self.values)
    }
}

fn append_project_model_filters(
    clauses: &mut Vec<&'static str>,
    values: &mut Vec<Value>,
    q: &Query,
    qualified: bool,
) {
    if let Some(project) = &q.project {
        clauses.push(if qualified {
            "h.project = ?"
        } else {
            "project = ?"
        });
        values.push(Value::Text(project.clone()));
    }
    if let Some(model) = &q.model {
        clauses.push(if qualified {
            "h.model = ?"
        } else {
            "model = ?"
        });
        values.push(Value::Text(model.clone()));
    }
    if let Some(style) = &q.style {
        clauses.push(if qualified {
            "h.style = ?"
        } else {
            "style = ?"
        });
        values.push(Value::Text(style.clone()));
    }
    if q.pinned_only {
        clauses.push(if qualified {
            "h.pinned = 1"
        } else {
            "pinned = 1"
        });
    }
}

fn build_search_sql(columns: &str, q: &Query) -> Option<(String, Vec<Value>)> {
    build_search_sql_inner(columns, q, false)
}

fn build_search_sql_inner(
    columns: &str,
    q: &Query,
    unlimited_when_zero: bool,
) -> Option<(String, Vec<Value>)> {
    let limit = if unlimited_when_zero && q.limit == 0 {
        None
    } else {
        Some(i64::try_from(if q.limit == 0 { 50 } else { q.limit }).unwrap_or(50))
    };
    let offset = i64::try_from(q.offset).unwrap_or(0);
    match classify_text_filter(q.text.as_deref()) {
        TextFilter::Fts(fts) => {
            let (where_sql, mut values) = SqlFilters::for_query(Some(fts), q, true).finish();
            let pagination = match limit {
                Some(lim) => {
                    values.push(Value::Integer(lim));
                    values.push(Value::Integer(offset));
                    " LIMIT ? OFFSET ?"
                }
                None => "",
            };
            let sql = format!(
                "SELECT {columns} {HISTORY_FROM_FTS}{where_sql} \
                 ORDER BY f.rank, h.pinned DESC, h.created_ms DESC, h.id DESC{pagination}"
            );
            Some((sql, values))
        }
        TextFilter::Unmatchable => None,
        TextFilter::None => {
            let mut filters = SqlFilters::for_query(None, q, true);
            if let Some(before) = q.before {
                filters.push_before(before);
            }
            let (where_sql, mut values) = filters.finish();
            let pagination = match limit {
                Some(lim) => {
                    values.push(Value::Integer(lim));
                    if offset > 0 {
                        values.push(Value::Integer(offset));
                        " LIMIT ? OFFSET ?"
                    } else {
                        " LIMIT ?"
                    }
                }
                None => "",
            };
            let sql = format!(
                "SELECT {columns} {HISTORY_FROM_PLAIN}{where_sql} \
                 ORDER BY h.pinned DESC, h.created_ms DESC, h.id DESC{pagination}"
            );
            Some((sql, values))
        }
    }
}

fn build_count_sql(q: &Query) -> Option<(String, Vec<Value>)> {
    let (from_sql, fts) = match classify_text_filter(q.text.as_deref()) {
        TextFilter::Fts(fts) => (HISTORY_FROM_FTS, Some(fts)),
        TextFilter::Unmatchable => return None,
        TextFilter::None => (HISTORY_FROM_PLAIN, None),
    };
    let (where_sql, values) = SqlFilters::for_query(fts, q, true).finish();
    Some((format!("SELECT COUNT(*) {from_sql}{where_sql}"), values))
}

fn build_clear_fts_ids_sql(fts: String, q: &Query, max_id: Option<i64>) -> (String, Vec<Value>) {
    let mut filters = SqlFilters::for_query(Some(fts), q, true);
    filters.push_clause("h.pinned = 0");
    filters.push_max_id(max_id, true);
    let (where_sql, values) = filters.finish();
    (format!("SELECT h.id {HISTORY_FROM_FTS}{where_sql}"), values)
}

fn build_clear_delete_sql(q: &Query, max_id: Option<i64>) -> (String, Vec<Value>) {
    let mut filters = SqlFilters::for_query(None, q, false);
    filters.push_clause("pinned = 0");
    filters.push_max_id(max_id, false);
    let (where_sql, values) = filters.finish();
    (format!("DELETE FROM history{where_sql}"), values)
}

fn build_find_by_original_sql(original: &str, limit: usize) -> (String, Vec<Value>) {
    let limit = i64::try_from(if limit == 0 { 20 } else { limit }).unwrap_or(20);
    let redacted = redact_secrets(original);
    let orig_hash = original_hash(original);
    if redacted == original {
        let sql = format!(
            "SELECT {COLUMNS} FROM history h \
             WHERE h.original_hash = ?1 AND h.original = ?2 \
             ORDER BY h.created_ms DESC, h.id DESC LIMIT ?3"
        );
        let values = vec![
            Value::Integer(orig_hash),
            Value::Text(original.to_owned()),
            Value::Integer(limit),
        ];
        (sql, values)
    } else {
        let redacted_hash = original_hash(&redacted);
        let sql = format!(
            "SELECT {COLUMNS} FROM history h \
             WHERE h.original_hash IN (?1, ?2) AND (h.original = ?3 OR h.original = ?4) \
             ORDER BY h.created_ms DESC, h.id DESC LIMIT ?5"
        );
        let values = vec![
            Value::Integer(orig_hash),
            Value::Integer(redacted_hash),
            Value::Text(original.to_owned()),
            Value::Text(redacted),
            Value::Integer(limit),
        ];
        (sql, values)
    }
}

/// Palavras da busca viram `"palavra"*` (todas obrigatórias, prefixo). Sem palavras = `None`.
pub fn fts_query(text: &str) -> Option<String> {
    let terms: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

impl History {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init(conn, true)
    }

    /// Banco em memória (testes e pré-visualizações).
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?, false)
    }

    fn init(conn: Connection, is_file: bool) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        if is_file {
            conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        }
        conn.execute_batch(SCHEMA)?;
        Self::migrate(&conn)?;
        let initial_max_id: Option<i64> =
            conn.query_row("SELECT MAX(id) FROM history", [], |r| r.get(0))?;
        Ok(Self {
            conn: Mutex::new(conn),
            max_id: AtomicI64::new(initial_max_id.unwrap_or(NO_MAX_ID)),
        })
    }

    fn refresh_max_id(&self, conn: &Connection) -> Result<()> {
        let current: Option<i64> =
            conn.query_row("SELECT MAX(id) FROM history", [], |r| r.get(0))?;
        self.max_id
            .store(current.unwrap_or(NO_MAX_ID), Ordering::Release);
        Ok(())
    }

    fn migrate(conn: &Connection) -> Result<()> {
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < SCHEMA_VERSION {
            let tx = conn.unchecked_transaction()?;
            let cols: Vec<String> = {
                let mut stmt = tx.prepare("PRAGMA table_info(history)")?;
                stmt.query_map([], |r| r.get::<_, String>(1))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            if version < 1 {
                if !cols.iter().any(|name| name == "pinned") {
                    tx.execute(
                        "ALTER TABLE history ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
                        [],
                    )?;
                }
                tx.execute_batch(PINNED_MIGRATION_INDEXES)?;
            }
            if version < 2 {
                tx.execute_batch(UPGRADE_HISTORY_AU_TRIGGER)?;
                if !cols.iter().any(|name| name == "original_hash") {
                    tx.execute(
                        "ALTER TABLE history ADD COLUMN original_hash INTEGER NOT NULL DEFAULT 0",
                        [],
                    )?;
                }
                let rows: Vec<(i64, String)> = {
                    let mut stmt = tx.prepare("SELECT id, original FROM history")?;
                    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()?
                };
                {
                    let mut update =
                        tx.prepare("UPDATE history SET original_hash = ?1 WHERE id = ?2")?;
                    for (id, original) in rows {
                        update.execute(params![original_hash(&original), id])?;
                    }
                }
                tx.execute_batch(ORIGINAL_HASH_MIGRATION_INDEX)?;
            }
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            tx.commit()?;
        }
        Ok(())
    }

    pub fn add(&self, entry: &NewEntry) -> Result<i64> {
        self.add_at(entry, now_ms())
    }

    pub fn add_at(&self, entry: &NewEntry, created_ms: i64) -> Result<i64> {
        let redacted_original = redact_secrets(&entry.original);
        let redacted_enhanced = redact_secrets(&entry.enhanced);
        let orig_hash = original_hash(&redacted_original);
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO history (created_ms, project, model, profile_id, style, original, enhanced, duration_ms, original_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                created_ms,
                entry.project,
                entry.model,
                entry.profile_id,
                entry.style,
                redacted_original,
                redacted_enhanced,
                entry.duration_ms,
                orig_hash
            ],
        )?;
        let id = conn.last_insert_rowid();
        self.max_id.fetch_max(id, Ordering::AcqRel);
        Ok(id)
    }

    pub fn get(&self, id: i64) -> Result<Entry> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM history h WHERE h.id = ?1"),
            [id],
            row_to_entry,
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => StorageError::NotFound,
            other => other.into(),
        })
    }

    /// Busca leve para listagem: projeta apenas metadados e prefixo de `original` (240 chars).
    pub fn search_summaries(&self, q: &Query) -> Result<Vec<EntrySummary>> {
        let Some((sql, values)) = build_search_sql(SUMMARY_COLUMNS, q) else {
            return Ok(Vec::new());
        };
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params_from_iter(values), row_to_summary)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Fixa ou desfixa um item do histórico. `false` se o ID não existir.
    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute(
            "UPDATE history SET pinned = ?1 WHERE id = ?2",
            params![i64::from(pinned), id],
        )? > 0)
    }

    /// Exclui um item (e a entrada correspondente no índice). `false` se não existia.
    pub fn delete(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        let deleted = conn.execute("DELETE FROM history WHERE id = ?1", [id])? > 0;
        if deleted {
            self.refresh_max_id(&conn)?;
        }
        Ok(deleted)
    }

    /// Conta itens que casam com os filtros de `q` (ignora `limit` e `offset`).
    pub fn count_matching(&self, q: &Query) -> Result<i64> {
        let Some((sql, values)) = build_count_sql(q) else {
            return Ok(0);
        };
        let conn = self.conn.lock().unwrap();
        let count = conn.query_row(&sql, params_from_iter(values), |r| r.get(0))?;
        Ok(count)
    }

    /// Apaga apenas os itens não fixados que casam com `q`; sem filtros ativos, delega para [`Self::clear`].
    pub fn clear_matching(&self, q: &Query) -> Result<usize> {
        self.clear_matching_up_to(q, None)
    }

    /// Apaga apenas os itens que casam com `q` com `id <= max_id` (quando informado).
    /// Sem filtros ativos e sem `max_id`, delega para [`Self::clear`].
    pub fn clear_matching_up_to(&self, q: &Query, max_id: Option<i64>) -> Result<usize> {
        if !q.has_filters() {
            return match max_id {
                Some(max_id) => {
                    let conn = self.conn.lock().unwrap();
                    let n = conn.execute(
                        "DELETE FROM history WHERE pinned = 0 AND id <= ?1",
                        [max_id],
                    )?;
                    if n > 0 {
                        self.refresh_max_id(&conn)?;
                    }
                    Ok(n)
                }
                None => self.clear(),
            };
        }
        if q.pinned_only {
            // Itens fixados são protegidos contra limpeza em lote.
            return Ok(0);
        }
        match classify_text_filter(q.text.as_deref()) {
            TextFilter::Fts(fts) => {
                let (sql, values) = build_clear_fts_ids_sql(fts, q, max_id);
                let conn = self.conn.lock().unwrap();
                let tx = conn.unchecked_transaction()?;
                let ids: Vec<i64> = {
                    let mut stmt = tx.prepare(&sql)?;
                    stmt.query_map(params_from_iter(values), |r| r.get(0))?
                        .collect::<rusqlite::Result<Vec<_>>>()?
                };
                let mut deleted = 0usize;
                {
                    let mut del = tx.prepare("DELETE FROM history WHERE id = ?1 AND pinned = 0")?;
                    for id in ids {
                        deleted += del.execute([id])?;
                    }
                }
                tx.commit()?;
                if deleted > 0 {
                    self.refresh_max_id(&conn)?;
                }
                Ok(deleted)
            }
            TextFilter::Unmatchable => Ok(0),
            TextFilter::None => {
                let (sql, values) = build_clear_delete_sql(q, max_id);
                let conn = self.conn.lock().unwrap();
                let n = conn.execute(&sql, params_from_iter(values))?;
                if n > 0 {
                    self.refresh_max_id(&conn)?;
                }
                Ok(n)
            }
        }
    }

    /// Maior `id` conhecido em memória (sem adquirir o lock do SQLite).
    pub fn max_id_watermark(&self) -> Option<i64> {
        match self.max_id.load(Ordering::Acquire) {
            NO_MAX_ID => None,
            id => Some(id),
        }
    }

    /// Maior `id` atualmente salvo no histórico (`None` se vazio).
    pub fn max_id(&self) -> Result<Option<i64>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.query_row("SELECT MAX(id) FROM history", [], |r| r.get(0))?)
    }

    /// Apaga todos os itens não fixados (ação "limpar histórico"), preservando itens fixados.
    pub fn clear(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute("DELETE FROM history WHERE pinned = 0", [])?;
        conn.execute(
            "INSERT INTO history_fts(history_fts) VALUES ('rebuild')",
            [],
        )?;
        if n > 0 {
            self.refresh_max_id(&conn)?;
        }
        Ok(n)
    }

    pub fn count(&self) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))?)
    }

    fn distinct(&self, column: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("SELECT DISTINCT {column} FROM history WHERE {column} IS NOT NULL AND {column} <> '' ORDER BY {column}"))?;
        Ok(stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?)
    }

    /// Projetos presentes no histórico (para o filtro da UI).
    pub fn projects(&self) -> Result<Vec<String>> {
        self.distinct("project")
    }

    /// Modelos presentes no histórico (para o filtro da UI).
    pub fn models(&self) -> Result<Vec<String>> {
        self.distinct("model")
    }

    /// Estilos presentes no histórico (para o filtro da UI).
    pub fn styles(&self) -> Result<Vec<String>> {
        self.distinct("style")
    }

    /// Busca entradas salvas com o mesmo texto `original` (mais recentes primeiro).
    pub fn find_by_original(&self, original: &str, limit: usize) -> Result<Vec<Entry>> {
        if original.trim().is_empty() {
            return Ok(Vec::new());
        }
        let (sql, values) = build_find_by_original_sql(original, limit);
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params_from_iter(values), row_to_entry)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Busca entradas completas que casam com `q` (usada na exportação; `limit == 0` retorna todas).
    pub fn search_entries(&self, q: &Query) -> Result<Vec<Entry>> {
        let Some((sql, values)) = build_search_sql_inner(COLUMNS, q, true) else {
            return Ok(Vec::new());
        };
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params_from_iter(values), row_to_entry)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Exporta as entradas que casam com `q` para um arquivo Markdown em `path`.
    pub fn export_markdown(&self, q: &Query, path: &Path) -> Result<usize> {
        let entries = self.search_entries(q)?;
        let content = format_entries_markdown(&entries);
        std::fs::write(path, content)?;
        Ok(entries.len())
    }

    /// Exporta as entradas que casam com `q` para um arquivo JSON em `path`.
    pub fn export_json(&self, q: &Query, path: &Path) -> Result<usize> {
        let entries = self.search_entries(q)?;
        let content = format_entries_json(&entries)?;
        std::fs::write(path, content)?;
        Ok(entries.len())
    }
}

#[derive(Serialize)]
struct HistoryJsonExport<'a> {
    version: u32,
    count: usize,
    entries: &'a [Entry],
}

/// Formata entradas do histórico como Markdown estruturado.
pub fn format_entries_markdown(entries: &[Entry]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# PromptLens History Export\n");
    for (idx, entry) in entries.iter().enumerate() {
        if idx > 0 {
            let _ = writeln!(out, "---\n");
        }
        let pin_tag = if entry.pinned { " [Pinned]" } else { "" };
        let _ = writeln!(out, "## Entry #{}{pin_tag}\n", entry.id);
        let project = entry.project.as_deref().unwrap_or("None");
        let _ = writeln!(out, "- **Project**: `{project}`");
        let _ = writeln!(out, "- **Model**: `{}`", entry.model);
        if !entry.style.trim().is_empty() {
            let _ = writeln!(out, "- **Style**: `{}`", entry.style);
        }
        let _ = writeln!(out, "- **Duration**: {} ms", entry.duration_ms);
        let _ = writeln!(out, "- **Created (ms)**: {}\n", entry.created_ms);
        let _ = writeln!(out, "### Original\n\n{}\n", entry.original);
        let _ = writeln!(out, "### Improved\n\n{}\n", entry.enhanced);
    }
    out
}

/// Formata entradas do histórico como JSON indentado.
pub fn format_entries_json(entries: &[Entry]) -> Result<String> {
    let payload = HistoryJsonExport {
        version: 1,
        count: entries.len(),
        entries,
    };
    Ok(serde_json::to_string_pretty(&payload)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifica o índice FTS contra a tabela de conteúdo (`false` = corrompido).
    fn fts_integrity_ok(history: &History) -> Result<bool> {
        let conn = history.conn.lock().unwrap();
        Ok(conn
            .execute(
                "INSERT INTO history_fts(history_fts, rank) VALUES ('integrity-check', 1)",
                [],
            )
            .is_ok())
    }

    fn entry(project: Option<&str>, model: &str, original: &str, enhanced: &str) -> NewEntry {
        NewEntry {
            project: project.map(str::to_string),
            model: model.into(),
            profile_id: "p1".into(),
            style: "balanced".into(),
            original: original.into(),
            enhanced: enhanced.into(),
            duration_ms: 1200,
        }
    }

    fn seeded() -> History {
        let h = History::open_in_memory().unwrap();
        h.add_at(
            &entry(
                Some("c:/work/app"),
                "gpt-4.1-mini",
                "fix the login timeout",
                "Investigate why src/auth/session.ts expires early.",
            ),
            100,
        )
        .unwrap();
        h.add_at(
            &entry(
                Some("c:/work/app"),
                "claude-haiku-4-5",
                "add dark mode toggle",
                "Add a toggle in the settings panel.",
            ),
            200,
        )
        .unwrap();
        h.add_at(
            &entry(
                Some("c:/work/api"),
                "gpt-4.1-mini",
                "refatorar o módulo de autenticação",
                "Refatore o módulo de autenticação em passos pequenos.",
            ),
            300,
        )
        .unwrap();
        h.add_at(
            &entry(
                None,
                "haiku",
                "explain the build",
                "Explain how the build pipeline works.",
            ),
            400,
        )
        .unwrap();
        h
    }

    fn ids(v: &[EntrySummary]) -> Vec<i64> {
        v.iter().map(|e| e.id).collect()
    }

    #[test]
    fn fts5_is_available_and_finds_words_in_either_column() {
        let h = seeded();
        let r = h
            .search_summaries(&Query {
                text: Some("login".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&r), [1]);
        let r = h
            .search_summaries(&Query {
                text: Some("session".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&r), [1], "acha no texto melhorado também");
        assert!(fts_integrity_ok(&h).unwrap());
    }

    #[test]
    fn search_supports_prefixes_multiple_words_and_ignores_diacritics() {
        let h = seeded();
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("auth".into()),
                    ..Default::default()
                })
                .unwrap()),
            [1]
        );
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("autent".into()),
                    ..Default::default()
                })
                .unwrap()),
            [3]
        );
        assert_eq!(
            h.search_summaries(&Query {
                text: Some("the".into()),
                ..Default::default()
            })
            .unwrap()
            .len(),
            3
        );
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("dark toggle".into()),
                    ..Default::default()
                })
                .unwrap()),
            [2]
        );
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("modulo autenticacao".into()),
                    ..Default::default()
                })
                .unwrap()),
            [3]
        );
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("módulo".into()),
                    ..Default::default()
                })
                .unwrap()),
            [3]
        );
        assert!(
            h.search_summaries(&Query {
                text: Some("nonexistentword".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
    }

    #[test]
    fn search_text_is_never_interpreted_as_fts_syntax() {
        let h = seeded();
        for hostile in [
            "\"",
            "login OR",
            "NEAR(",
            "a*b",
            "col:val",
            "(((",
            "-login",
            "'; DROP TABLE history;--",
        ] {
            let r = h.search_summaries(&Query {
                text: Some(hostile.into()),
                ..Default::default()
            });
            assert!(r.is_ok(), "{hostile}: {:?}", r.err());
        }
        assert_eq!(h.count().unwrap(), 4);
        assert!(
            h.search_summaries(&Query {
                text: Some("***".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
    }

    #[test]
    fn filters_by_project_and_model() {
        let h = seeded();
        let by_project = h
            .search_summaries(&Query {
                project: Some("c:/work/app".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&by_project), [2, 1], "mais recente primeiro");
        let by_model = h
            .search_summaries(&Query {
                model: Some("gpt-4.1-mini".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&by_model), [3, 1]);
        let both = h
            .search_summaries(&Query {
                project: Some("c:/work/app".into()),
                model: Some("gpt-4.1-mini".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&both), [1]);
        let text_and_filter = h
            .search_summaries(&Query {
                text: Some("autent".into()),
                project: Some("c:/work/api".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&text_and_filter), [3]);
    }

    #[test]
    fn pagination_and_ordering_without_text() {
        let h = seeded();
        let page1 = h
            .search_summaries(&Query {
                limit: 2,
                ..Default::default()
            })
            .unwrap();
        let page2 = h
            .search_summaries(&Query {
                limit: 2,
                offset: 2,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&page1), [4, 3]);
        assert_eq!(ids(&page2), [2, 1]);
    }

    #[test]
    fn delete_removes_from_table_and_index() {
        let h = seeded();
        assert!(h.delete(1).unwrap());
        assert!(!h.delete(1).unwrap());
        assert!(matches!(h.get(1), Err(StorageError::NotFound)));
        assert!(
            h.search_summaries(&Query {
                text: Some("login".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        assert!(
            h.search_summaries(&Query {
                text: Some("session".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        assert_eq!(h.count().unwrap(), 3);
        assert!(fts_integrity_ok(&h).unwrap());
    }

    #[test]
    fn clear_empties_everything() {
        let h = seeded();
        assert_eq!(h.clear().unwrap(), 4);
        assert_eq!(h.count().unwrap(), 0);
        assert!(
            h.search_summaries(&Query {
                text: Some("toggle".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        let id = h.add(&entry(None, "m", "fresh start", "Fresh.")).unwrap();
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("fresh".into()),
                    ..Default::default()
                })
                .unwrap()),
            [id]
        );
    }

    #[test]
    fn count_matching_respects_all_filter_combinations() {
        let h = seeded();
        assert_eq!(h.count_matching(&Query::default()).unwrap(), 4);
        assert_eq!(
            h.count_matching(&Query {
                project: Some("c:/work/app".into()),
                ..Default::default()
            })
            .unwrap(),
            2
        );
        assert_eq!(
            h.count_matching(&Query {
                model: Some("gpt-4.1-mini".into()),
                ..Default::default()
            })
            .unwrap(),
            2
        );
        assert_eq!(
            h.count_matching(&Query {
                project: Some("c:/work/app".into()),
                model: Some("gpt-4.1-mini".into()),
                ..Default::default()
            })
            .unwrap(),
            1
        );
        assert_eq!(
            h.count_matching(&Query {
                text: Some("autent".into()),
                project: Some("c:/work/api".into()),
                ..Default::default()
            })
            .unwrap(),
            1
        );
        assert_eq!(
            h.count_matching(&Query {
                text: Some("***".into()),
                ..Default::default()
            })
            .unwrap(),
            0
        );
        assert_eq!(
            h.count_matching(&Query {
                text: Some("nonexistent".into()),
                ..Default::default()
            })
            .unwrap(),
            0
        );
    }

    #[test]
    fn clear_matching_deletes_only_scoped_entries_and_preserves_fts_integrity() {
        // Project-only scoped delete
        let h = seeded();
        let q = Query {
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        assert_eq!(h.count_matching(&q).unwrap(), 2);
        assert_eq!(h.clear_matching(&q).unwrap(), 2);
        assert_eq!(h.count().unwrap(), 2);
        assert_eq!(ids(&h.search_summaries(&Query::default()).unwrap()), [4, 3]);
        assert!(
            h.search_summaries(&Query {
                text: Some("login".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("autent".into()),
                    ..Default::default()
                })
                .unwrap()),
            [3]
        );
        assert!(fts_integrity_ok(&h).unwrap());

        // Model-only scoped delete
        let h = seeded();
        let q = Query {
            model: Some("gpt-4.1-mini".into()),
            ..Default::default()
        };
        assert_eq!(h.clear_matching(&q).unwrap(), 2);
        assert_eq!(ids(&h.search_summaries(&Query::default()).unwrap()), [4, 2]);
        assert!(fts_integrity_ok(&h).unwrap());

        // Text + project scoped delete (FTS5)
        let h = seeded();
        let q = Query {
            text: Some("the".into()),
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        assert_eq!(h.count_matching(&q).unwrap(), 2);
        assert_eq!(h.clear_matching(&q).unwrap(), 2);
        assert_eq!(ids(&h.search_summaries(&Query::default()).unwrap()), [4, 3]);
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("the".into()),
                    ..Default::default()
                })
                .unwrap()),
            [4]
        );
        assert!(fts_integrity_ok(&h).unwrap());

        // Punctuation-only query deletes nothing
        let h = seeded();
        let q = Query {
            text: Some("!!!".into()),
            ..Default::default()
        };
        assert!(q.has_filters());
        assert_eq!(h.clear_matching(&q).unwrap(), 0);
        assert_eq!(h.count().unwrap(), 4);
        assert!(fts_integrity_ok(&h).unwrap());

        // Unfiltered query clears all and keeps FTS usable for new inserts
        assert_eq!(h.clear_matching(&Query::default()).unwrap(), 4);
        assert_eq!(h.count().unwrap(), 0);
        assert!(fts_integrity_ok(&h).unwrap());
        let id = h.add(&entry(None, "m", "after clear", "Works.")).unwrap();
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("after".into()),
                    ..Default::default()
                })
                .unwrap()),
            [id]
        );
        assert!(fts_integrity_ok(&h).unwrap());
    }

    #[test]
    fn clear_matching_up_to_preserves_newer_rows_and_fts_integrity() {
        // Empty table max_id is None
        let empty = History::open_in_memory().unwrap();
        assert_eq!(empty.max_id().unwrap(), None);

        // Unfiltered clear_matching_up_to keeps rows inserted after cutoff
        let h = seeded();
        let cutoff = h.max_id().unwrap();
        assert_eq!(cutoff, Some(4));
        let newer = h
            .add(&entry(
                Some("c:/work/app"),
                "gpt-4.1-mini",
                "newer unfiltered prompt",
                "Newer unfiltered.",
            ))
            .unwrap();
        assert!(newer > cutoff.unwrap());
        assert_eq!(
            h.clear_matching_up_to(&Query::default(), cutoff).unwrap(),
            4
        );
        assert_eq!(h.count().unwrap(), 1);
        assert_eq!(
            ids(&h.search_summaries(&Query::default()).unwrap()),
            [newer]
        );
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("unfiltered".into()),
                    ..Default::default()
                })
                .unwrap()),
            [newer]
        );
        assert!(fts_integrity_ok(&h).unwrap());

        // Filtered (project) clear_matching_up_to keeps newer matching row
        let h = seeded();
        let cutoff = h.max_id().unwrap();
        let newer = h
            .add(&entry(
                Some("c:/work/app"),
                "gpt-4.1-mini",
                "newer app prompt",
                "Newer app.",
            ))
            .unwrap();
        let q = Query {
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        assert_eq!(h.clear_matching_up_to(&q, cutoff).unwrap(), 2);
        assert_eq!(ids(&h.search_summaries(&q).unwrap()), [newer]);
        assert_eq!(h.count().unwrap(), 3);
        assert_eq!(
            ids(&h
                .search_summaries(&Query {
                    text: Some("newer".into()),
                    ..Default::default()
                })
                .unwrap()),
            [newer]
        );
        assert!(fts_integrity_ok(&h).unwrap());

        // Text (FTS5) + project clear_matching_up_to keeps newer matching row
        let h = seeded();
        let cutoff = h.max_id().unwrap();
        let newer = h
            .add(&entry(
                Some("c:/work/app"),
                "gpt-4.1-mini",
                "fix the newer login",
                "Fix the newer login.",
            ))
            .unwrap();
        let q = Query {
            text: Some("the".into()),
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        assert_eq!(h.clear_matching_up_to(&q, cutoff).unwrap(), 2);
        assert_eq!(ids(&h.search_summaries(&q).unwrap()), [newer]);
        assert_eq!(h.count().unwrap(), 3);
        assert!(fts_integrity_ok(&h).unwrap());

        // Punctuation-only query with cutoff deletes nothing
        let h = seeded();
        let cutoff = h.max_id().unwrap();
        let q = Query {
            text: Some("!!!".into()),
            ..Default::default()
        };
        assert_eq!(h.clear_matching_up_to(&q, cutoff).unwrap(), 0);
        assert_eq!(h.count().unwrap(), 4);
        assert!(fts_integrity_ok(&h).unwrap());
    }

    #[test]
    fn punctuation_only_and_whitespace_text_behave_consistently_across_queries() {
        let h = seeded();
        let cutoff = h.max_id().unwrap();

        // Punctuation-only text (even with a matching project filter) yields zero results and deletes nothing.
        let punct = Query {
            text: Some("---!!!---".into()),
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        assert!(punct.has_filters());
        assert!(h.search_summaries(&punct).unwrap().is_empty());
        assert!(h.search_entries(&punct).unwrap().is_empty());
        assert_eq!(h.count_matching(&punct).unwrap(), 0);
        assert_eq!(h.clear_matching_up_to(&punct, cutoff).unwrap(), 0);
        assert_eq!(h.count().unwrap(), 4);

        // Whitespace-only text falls back to plain filters across search, count, and clear_matching_up_to.
        let whitespace = Query {
            text: Some("   \t\n ".into()),
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        assert!(whitespace.has_filters());
        assert_eq!(ids(&h.search_summaries(&whitespace).unwrap()), [2, 1]);
        assert_eq!(
            h.search_entries(&whitespace)
                .unwrap()
                .iter()
                .map(|e| e.id)
                .collect::<Vec<_>>(),
            [2, 1]
        );
        assert_eq!(h.count_matching(&whitespace).unwrap(), 2);
        assert_eq!(h.clear_matching_up_to(&whitespace, Some(1)).unwrap(), 1);
        assert_eq!(ids(&h.search_summaries(&whitespace).unwrap()), [2]);
        assert!(fts_integrity_ok(&h).unwrap());
    }

    #[test]
    fn distinct_filters_lists() {
        let h = seeded();
        assert_eq!(h.projects().unwrap(), ["c:/work/api", "c:/work/app"]);
        assert_eq!(
            h.models().unwrap(),
            ["claude-haiku-4-5", "gpt-4.1-mini", "haiku"]
        );
    }

    #[test]
    fn secrets_are_redacted_before_hitting_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        let secret = "sk-abcdefghijklmnopqrstuvwxyz123456";
        {
            let h = History::open(&path).unwrap();
            h.add(&entry(
                None,
                "m",
                &format!("use OPENAI_API_KEY={secret} to call it"),
                &format!("Call it with token {secret}"),
            ))
            .unwrap();
            assert!(
                h.search_summaries(&Query {
                    text: Some("abcdefghijklmnopqrstuvwxyz123456".into()),
                    ..Default::default()
                })
                .unwrap()
                .is_empty()
            );
            let e = h.get(1).unwrap();
            assert!(!e.original.contains("sk-abcdef"), "{}", e.original);
            assert!(!e.enhanced.contains("sk-abcdef"), "{}", e.enhanced);
        }
        // nenhum byte do arquivo contém a chave (tabela nem índice FTS)
        let bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()));
    }

    #[test]
    fn persists_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.sqlite");
        History::open(&path)
            .unwrap()
            .add_at(&entry(None, "m", "persisted request", "Persisted."), 5)
            .unwrap();
        let again = History::open(&path).unwrap();
        assert_eq!(again.count().unwrap(), 1);
        assert_eq!(
            ids(&again
                .search_summaries(&Query {
                    text: Some("persisted".into()),
                    ..Default::default()
                })
                .unwrap()),
            [1]
        );
    }

    #[test]
    fn fts_query_builder() {
        assert_eq!(
            fts_query("fix login").as_deref(),
            Some("\"fix\"* \"login\"*")
        );
        assert_eq!(fts_query("  ").as_deref(), None);
        assert_eq!(fts_query("a-b_c").as_deref(), Some("\"a\"* \"b\"* \"c\"*"));
    }

    #[test]
    fn legacy_database_opens_with_data_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        // Esquema anterior ao índice por modelo, em rollback journal (sem WAL).
        let legacy = SCHEMA.replace(
            "CREATE INDEX IF NOT EXISTS history_model_created ON history(model, created_ms DESC, id DESC);",
            "",
        );
        assert_ne!(legacy, SCHEMA);
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(&legacy).unwrap();
        conn.execute(
            "INSERT INTO history (created_ms, project, model, original, enhanced) \
             VALUES (1, 'c:/app', 'm1', 'pedido antigo', 'resposta antiga')",
            [],
        )
        .unwrap();
        drop(conn);

        let h = History::open(&path).unwrap();
        assert_eq!(h.count().unwrap(), 1);
        let found = h
            .search_summaries(&Query {
                text: Some("antigo".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(h.get(found[0].id).unwrap().enhanced, "resposta antiga");
        assert_eq!(h.models().unwrap(), ["m1"]);
    }

    #[test]
    fn file_backed_history_uses_wal_busy_timeout_and_model_index() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        let h = History::open(&path).unwrap();
        h.add(&entry(Some("c:/app"), "gpt-4.1-mini", "hello", "world"))
            .unwrap();

        let conn = h.conn.lock().unwrap();
        let journal: String = conn
            .query_row("PRAGMA journal_mode;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(journal.to_ascii_lowercase(), "wal");
        let sync_mode: i64 = conn
            .query_row("PRAGMA synchronous;", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync_mode, 1, "NORMAL synchronous mode");
        let busy_ms: i64 = conn
            .query_row("PRAGMA busy_timeout;", [], |r| r.get(0))
            .unwrap();
        assert!(busy_ms >= 5000, "busy_timeout={busy_ms}");

        let mut stmt = conn
            .prepare("EXPLAIN QUERY PLAN SELECT DISTINCT model FROM history WHERE model IS NOT NULL AND model <> '' ORDER BY model")
            .unwrap();
        let plan: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(
            plan.iter().any(|line| line.contains("history_model")),
            "expected history_model index in query plan, got: {plan:?}"
        );
    }

    #[test]
    fn concurrent_reads_and_writes_succeed_without_busy_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("concurrent.sqlite");
        let writer = std::sync::Arc::new(History::open(&path).unwrap());
        let reader = std::sync::Arc::new(History::open(&path).unwrap());

        let w = std::thread::spawn({
            let writer = std::sync::Arc::clone(&writer);
            move || {
                for i in 0..40 {
                    writer
                        .add(&entry(
                            Some("p"),
                            "m1",
                            &format!("req {i}"),
                            &format!("enh {i}"),
                        ))
                        .unwrap();
                }
            }
        });
        let r = std::thread::spawn({
            let reader = std::sync::Arc::clone(&reader);
            move || {
                for _ in 0..40 {
                    let _ = reader
                        .search_summaries(&Query {
                            text: Some("req".into()),
                            ..Default::default()
                        })
                        .unwrap();
                    let _ = reader.models().unwrap();
                }
            }
        });
        w.join().unwrap();
        r.join().unwrap();
        assert_eq!(writer.count().unwrap(), 40);
    }

    fn explain_sql(h: &History, sql: &str, values: Vec<Value>) -> Vec<String> {
        let conn = h.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        stmt.query_map(params_from_iter(values), |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    }

    fn explain_plan(h: &History, columns: &str, q: &Query) -> Vec<String> {
        let (sql, values) = build_search_sql(columns, q).expect("query should produce SQL");
        explain_sql(h, &sql, values)
    }

    #[test]
    fn query_plans_use_composite_indexes_without_temp_btree() {
        let h = seeded();
        let cases: &[(&str, Query, &str, bool)] = &[
            (
                "unfiltered",
                Query {
                    limit: 101,
                    ..Default::default()
                },
                "history_pinned_created_id",
                false,
            ),
            (
                "unfiltered keyset",
                Query {
                    before: Some((false, 300, 3)),
                    limit: 101,
                    ..Default::default()
                },
                "history_pinned_created_id",
                true,
            ),
            (
                "project filter",
                Query {
                    project: Some("c:/work/app".into()),
                    limit: 101,
                    ..Default::default()
                },
                "history_project_pinned_created",
                true,
            ),
            (
                "project keyset",
                Query {
                    project: Some("c:/work/app".into()),
                    before: Some((false, 200, 2)),
                    limit: 101,
                    ..Default::default()
                },
                "history_project_pinned_created",
                true,
            ),
            (
                "model filter",
                Query {
                    model: Some("gpt-4.1-mini".into()),
                    limit: 101,
                    ..Default::default()
                },
                "history_model_pinned_created",
                true,
            ),
            (
                "model keyset",
                Query {
                    model: Some("gpt-4.1-mini".into()),
                    before: Some((false, 300, 3)),
                    limit: 101,
                    ..Default::default()
                },
                "history_model_pinned_created",
                true,
            ),
            (
                "project+model filter",
                Query {
                    project: Some("c:/work/app".into()),
                    model: Some("gpt-4.1-mini".into()),
                    limit: 101,
                    ..Default::default()
                },
                "history_project_model_pinned_created",
                true,
            ),
            (
                "project+model keyset",
                Query {
                    project: Some("c:/work/app".into()),
                    model: Some("gpt-4.1-mini".into()),
                    before: Some((false, 200, 2)),
                    limit: 101,
                    ..Default::default()
                },
                "history_project_model_pinned_created",
                true,
            ),
        ];

        for (label, q, expected_index, expect_search) in cases {
            let plan = explain_plan(&h, SUMMARY_COLUMNS, q);
            assert!(
                !plan.iter().any(|line| line.contains("TEMP B-TREE")),
                "{label}: unexpected temp B-tree in plan: {plan:?}"
            );
            assert!(
                plan.iter().any(|line| line.contains(expected_index)),
                "{label}: expected index {expected_index}, got: {plan:?}"
            );
            if *expect_search {
                assert!(
                    plan.iter()
                        .any(|line| line.contains("SEARCH") && line.contains(expected_index)),
                    "{label}: expected SEARCH using {expected_index}, got: {plan:?}"
                );
            }
        }

        // Unfiltered count_matching emits no WHERE clause.
        let (unfiltered_count_sql, unfiltered_count_values) =
            build_count_sql(&Query::default()).expect("unfiltered count SQL");
        assert_eq!(unfiltered_count_sql, "SELECT COUNT(*) FROM history h");
        assert!(unfiltered_count_values.is_empty());

        // Filtered count_matching and clear_matching seek composite indexes.
        let filter_cases: &[(&str, Query, &[&str])] = &[
            (
                "project filter",
                Query {
                    project: Some("c:/work/app".into()),
                    ..Default::default()
                },
                &["history_project_created", "history_project_pinned_created"],
            ),
            (
                "model filter",
                Query {
                    model: Some("gpt-4.1-mini".into()),
                    ..Default::default()
                },
                &["history_model_created", "history_model_pinned_created"],
            ),
            (
                "project+model filter",
                Query {
                    project: Some("c:/work/app".into()),
                    model: Some("gpt-4.1-mini".into()),
                    ..Default::default()
                },
                &[
                    "history_project_model_created",
                    "history_project_model_pinned_created",
                ],
            ),
        ];

        for (label, q, expected_indexes) in filter_cases {
            let (count_sql, count_values) =
                build_count_sql(q).expect("filtered count query should produce SQL");
            let count_plan = explain_sql(&h, &count_sql, count_values);
            assert!(
                count_plan.iter().any(|line| {
                    line.contains("SEARCH") && expected_indexes.iter().any(|idx| line.contains(idx))
                }),
                "count_matching ({label}): expected SEARCH using one of {expected_indexes:?}, got: {count_plan:?}"
            );

            let (delete_sql, delete_values) = build_clear_delete_sql(q, None);
            let delete_plan = explain_sql(&h, &delete_sql, delete_values);
            assert!(
                delete_plan.iter().any(|line| {
                    line.contains("SEARCH") && expected_indexes.iter().any(|idx| line.contains(idx))
                }),
                "clear_matching ({label}): expected SEARCH using one of {expected_indexes:?}, got: {delete_plan:?}"
            );
        }

        // projects() and models() use composite indexes without a temp B-tree.
        for (column, expected_indexes) in [
            (
                "project",
                &["history_project_created", "history_project_pinned_created"][..],
            ),
            (
                "model",
                &["history_model_created", "history_model_pinned_created"][..],
            ),
        ] {
            let sql = format!(
                "SELECT DISTINCT {column} FROM history WHERE {column} IS NOT NULL AND {column} <> '' ORDER BY {column}"
            );
            let plan = explain_sql(&h, &sql, Vec::new());
            assert!(
                !plan.iter().any(|line| line.contains("TEMP B-TREE")),
                "distinct({column}): unexpected temp B-tree in plan: {plan:?}"
            );
            assert!(
                plan.iter()
                    .any(|line| expected_indexes.iter().any(|idx| line.contains(idx))),
                "distinct({column}): expected one of {expected_indexes:?}, got: {plan:?}"
            );
        }
    }

    #[test]
    fn search_summaries_truncates_preview_to_240_chars() {
        let h = History::open_in_memory().unwrap();
        let long_original = format!("{}{}", "   ".repeat(40), "a".repeat(300));
        let long_enhanced = "e".repeat(4000);
        let id = h
            .add_at(
                &entry(
                    Some("c:/work/app"),
                    "gpt-4.1-mini",
                    &long_original,
                    &long_enhanced,
                ),
                1000,
            )
            .unwrap();

        let summaries = h
            .search_summaries(&Query {
                limit: 10,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].id, id);
        assert_eq!(summaries[0].original_preview.chars().count(), 240);
        assert_eq!(
            summaries[0].original_preview,
            long_original.chars().take(240).collect::<String>()
        );

        let full = h.get(id).unwrap();
        assert_eq!(full.original, long_original);
        assert_eq!(full.enhanced, long_enhanced);
    }

    #[test]
    fn keyset_pagination_breaks_ties_on_equal_created_ms() {
        let h = History::open_in_memory().unwrap();
        let id1 = h
            .add_at(&entry(Some("p"), "m", "first", "e1"), 500)
            .unwrap();
        let id2 = h
            .add_at(&entry(Some("p"), "m", "second", "e2"), 500)
            .unwrap();
        let id3 = h
            .add_at(&entry(Some("p"), "m", "third", "e3"), 500)
            .unwrap();
        let id4 = h
            .add_at(&entry(Some("p"), "m", "fourth", "e4"), 600)
            .unwrap();

        let page1 = h
            .search_summaries(&Query {
                project: Some("p".into()),
                limit: 2,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            page1.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![id4, id3]
        );

        let last1 = page1.last().unwrap();
        let page2 = h
            .search_summaries(&Query {
                project: Some("p".into()),
                before: Some((last1.pinned, last1.created_ms, last1.id)),
                limit: 2,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            page2.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![id2, id1]
        );

        let last2 = page2.last().unwrap();
        let page3 = h
            .search_summaries(&Query {
                project: Some("p".into()),
                before: Some((last2.pinned, last2.created_ms, last2.id)),
                limit: 2,
                ..Default::default()
            })
            .unwrap();
        assert!(page3.is_empty());
    }

    #[test]
    fn legacy_database_upgrade_adds_composite_indexes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy_indexes.sqlite");
        let legacy_schema = "
        CREATE TABLE IF NOT EXISTS history (
            id          INTEGER PRIMARY KEY,
            created_ms  INTEGER NOT NULL,
            project     TEXT,
            model       TEXT NOT NULL DEFAULT '',
            profile_id  TEXT NOT NULL DEFAULT '',
            style       TEXT NOT NULL DEFAULT '',
            original    TEXT NOT NULL,
            enhanced    TEXT NOT NULL,
            duration_ms INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS history_created ON history(created_ms DESC);
        CREATE INDEX IF NOT EXISTS history_project ON history(project);
        CREATE INDEX IF NOT EXISTS history_model ON history(model);
        ";
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(legacy_schema).unwrap();
        conn.execute(
            "INSERT INTO history (created_ms, project, model, original, enhanced) \
             VALUES (10, 'c:/work/app', 'gpt-4.1-mini', 'old prompt', 'old enhanced')",
            [],
        )
        .unwrap();
        drop(conn);

        let h = History::open(&path).unwrap();
        let indexes: Vec<String> = {
            let conn = h.conn.lock().unwrap();
            let mut stmt = conn
                .prepare(
                    "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'history'",
                )
                .unwrap();
            stmt.query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        };
        for redundant in ["history_created", "history_project", "history_model"] {
            assert!(
                !indexes.iter().any(|name| name == redundant),
                "expected redundant index {redundant} to be dropped, got: {indexes:?}"
            );
        }
        for composite in [
            "history_created_id",
            "history_project_created",
            "history_model_created",
            "history_project_model_created",
        ] {
            assert!(
                indexes.iter().any(|name| name == composite),
                "expected composite index {composite} to exist, got: {indexes:?}"
            );
        }
        let plan = explain_plan(
            &h,
            SUMMARY_COLUMNS,
            &Query {
                project: Some("c:/work/app".into()),
                model: Some("gpt-4.1-mini".into()),
                before: Some((false, 20, 99)),
                limit: 10,
                ..Default::default()
            },
        );
        assert!(
            plan.iter().any(|line| line.contains("SEARCH")
                && line.contains("history_project_model_pinned_created")),
            "expected upgraded composite index in plan, got: {plan:?}"
        );
        let rows = h
            .search_summaries(&Query {
                project: Some("c:/work/app".into()),
                model: Some("gpt-4.1-mini".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].original_preview, "old prompt");
    }

    #[test]
    fn ten_thousand_row_benchmark_compares_legacy_vs_optimized() {
        let h = History::open_in_memory().unwrap();
        let orig = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(45);
        let enh = "Enhanced structured prompt body with context and steps. ".repeat(60);
        {
            let conn = h.conn.lock().unwrap();
            conn.execute_batch("BEGIN").unwrap();
            let mut stmt = conn
                .prepare(
                    "INSERT INTO history (created_ms, project, model, profile_id, style, original, enhanced, duration_ms) \
                     VALUES (?1, ?2, ?3, 'p1', 'balanced', ?4, ?5, 120)",
                )
                .unwrap();
            for i in 0..10_000i64 {
                let project = format!("c:/work/proj-{}", i % 20);
                let model = format!("model-{}", i % 5);
                stmt.execute(params![
                    1_700_000_000_000i64 + i * 1000,
                    project,
                    model,
                    orig,
                    enh
                ])
                .unwrap();
            }
            conn.execute_batch("COMMIT").unwrap();
        }

        // Legacy query: static OR filter with zero matches + full columns
        let t0 = std::time::Instant::now();
        let legacy_zero: Vec<Entry> = {
            let conn = h.conn.lock().unwrap();
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT {COLUMNS} FROM history h \
                     WHERE (?1 IS NULL OR h.project = ?1) AND (?2 IS NULL OR h.model = ?2) \
                     ORDER BY h.created_ms DESC, h.id DESC LIMIT ?3 OFFSET ?4"
                ))
                .unwrap();
            stmt.query_map(
                params![
                    Some("c:/work/missing"),
                    Option::<String>::None,
                    101i64,
                    0i64
                ],
                row_to_entry,
            )
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
        };
        let legacy_zero_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(legacy_zero.is_empty());

        // Optimized query: dynamic WHERE + composite index + summary projection
        let t1 = std::time::Instant::now();
        let opt_zero = h
            .search_summaries(&Query {
                project: Some("c:/work/missing".into()),
                limit: 101,
                ..Default::default()
            })
            .unwrap();
        let opt_zero_ms = t1.elapsed().as_secs_f64() * 1000.0;
        assert!(opt_zero.is_empty());

        // Legacy deep page: OFFSET 5000 + full columns
        let t2 = std::time::Instant::now();
        let legacy_page: Vec<Entry> = {
            let conn = h.conn.lock().unwrap();
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT {COLUMNS} FROM history h \
                     WHERE (?1 IS NULL OR h.project = ?1) AND (?2 IS NULL OR h.model = ?2) \
                     ORDER BY h.created_ms DESC, h.id DESC LIMIT ?3 OFFSET ?4"
                ))
                .unwrap();
            stmt.query_map(
                params![
                    Option::<String>::None,
                    Option::<String>::None,
                    101i64,
                    5000i64
                ],
                row_to_entry,
            )
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
        };
        let legacy_offset_ms = t2.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(legacy_page.len(), 101);
        let legacy_bytes: usize = legacy_page
            .iter()
            .map(|e| e.original.len() + e.enhanced.len())
            .sum();

        // Optimized deep page: keyset cursor at row 5000 + summary projection
        let cursor_row = h.get(5001).unwrap();
        let t3 = std::time::Instant::now();
        let opt_page = h
            .search_summaries(&Query {
                before: Some((cursor_row.pinned, cursor_row.created_ms, cursor_row.id)),
                limit: 101,
                ..Default::default()
            })
            .unwrap();
        let opt_keyset_ms = t3.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(opt_page.len(), 101);
        assert_eq!(opt_page[0].id, legacy_page[0].id);
        let opt_bytes: usize = opt_page.iter().map(|s| s.original_preview.len()).sum();

        eprintln!(
            "10k benchmark: zero-match {legacy_zero_ms:.2}ms -> {opt_zero_ms:.2}ms | deep-page {legacy_offset_ms:.2}ms ({legacy_bytes} B) -> {opt_keyset_ms:.2}ms ({opt_bytes} B)"
        );
        assert!(opt_bytes * 10 < legacy_bytes);

        // Legacy OR count_matching vs dynamic WHERE count_matching
        let t4 = std::time::Instant::now();
        let legacy_count: i64 = {
            let conn = h.conn.lock().unwrap();
            conn.query_row(
                "SELECT COUNT(*) FROM history h \
                 WHERE (?1 IS NULL OR h.project = ?1) AND (?2 IS NULL OR h.model = ?2)",
                params![Some("c:/work/proj-7"), Option::<String>::None],
                |r| r.get(0),
            )
            .unwrap()
        };
        let legacy_count_ms = t4.elapsed().as_secs_f64() * 1000.0;

        let t5 = std::time::Instant::now();
        let opt_count = h
            .count_matching(&Query {
                project: Some("c:/work/proj-7".into()),
                ..Default::default()
            })
            .unwrap();
        let opt_count_ms = t5.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(legacy_count, 500);
        assert_eq!(opt_count, legacy_count);

        // Legacy OR clear_matching vs dynamic WHERE clear_matching (zero-match seek)
        let t6 = std::time::Instant::now();
        let legacy_clear: usize = {
            let conn = h.conn.lock().unwrap();
            conn.execute(
                "DELETE FROM history \
                 WHERE (?1 IS NULL OR project = ?1) AND (?2 IS NULL OR model = ?2)",
                params![Some("c:/work/missing"), Option::<String>::None],
            )
            .unwrap()
        };
        let legacy_clear_ms = t6.elapsed().as_secs_f64() * 1000.0;

        let t7 = std::time::Instant::now();
        let opt_clear = h
            .clear_matching(&Query {
                project: Some("c:/work/missing".into()),
                ..Default::default()
            })
            .unwrap();
        let opt_clear_ms = t7.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(legacy_clear, 0);
        assert_eq!(opt_clear, 0);

        eprintln!(
            "10k count/clear benchmark: count_matching {legacy_count_ms:.2}ms -> {opt_count_ms:.2}ms | clear_matching {legacy_clear_ms:.2}ms -> {opt_clear_ms:.2}ms"
        );
    }

    #[test]
    fn migration_v0_to_v1_adds_pinned_preserves_entries_and_passes_fts_integrity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v0.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            let v: i64 = conn
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, 0);
            conn.execute(
                "INSERT INTO history (created_ms, project, model, style, original, enhanced, duration_ms)
                 VALUES (100, 'c:/work/app', 'claude-haiku-4-5', 'concise', 'fix paste bug', 'Fix paste bug cleanly.', 850)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO history (created_ms, project, model, style, original, enhanced, duration_ms)
                 VALUES (200, 'c:/work/api', 'gpt-4o-mini', 'balanced', 'add retry logic', 'Add exponential backoff.', 920)",
                [],
            )
            .unwrap();
        }

        let h = History::open(&path).unwrap();
        {
            let conn = h.conn.lock().unwrap();
            let v: i64 = conn
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, SCHEMA_VERSION);
        }
        assert_eq!(h.count().unwrap(), 2);
        let e1 = h.get(1).unwrap();
        assert!(!e1.pinned);
        assert_eq!(e1.style, "concise");
        assert!(fts_integrity_ok(&h).unwrap());

        // Reopening is idempotent.
        drop(h);
        let h2 = History::open(&path).unwrap();
        assert_eq!(h2.count().unwrap(), 2);
        assert!(fts_integrity_ok(&h2).unwrap());
    }

    #[test]
    fn pinning_orders_first_persists_and_keyset_paginates_across_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pin.sqlite");
        {
            let h = History::open(&path).unwrap();
            h.add_at(&entry(Some("p"), "m", "oldest", "e1"), 100)
                .unwrap();
            h.add_at(&entry(Some("p"), "m", "second", "e2"), 200)
                .unwrap();
            h.add_at(&entry(Some("p"), "m", "third", "e3"), 300)
                .unwrap();
            h.add_at(&entry(Some("p"), "m", "newest", "e4"), 400)
                .unwrap();

            assert!(h.set_pinned(1, true).unwrap());
            assert!(!h.set_pinned(999, true).unwrap());
        }

        let h = History::open(&path).unwrap();
        assert!(h.get(1).unwrap().pinned);
        assert!(!h.get(4).unwrap().pinned);

        let all = h.search_summaries(&Query::default()).unwrap();
        assert_eq!(ids(&all), [1, 4, 3, 2]);
        assert!(all[0].pinned);
        assert!(!all[1].pinned);

        // Keyset pagination crosses from pinned (id=1) to unpinned (id=4, 3, 2).
        let p1 = h
            .search_summaries(&Query {
                limit: 2,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&p1), [1, 4]);

        let last1 = p1.last().unwrap();
        let p2 = h
            .search_summaries(&Query {
                before: Some((last1.pinned, last1.created_ms, last1.id)),
                limit: 2,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&p2), [3, 2]);

        // Also test cursor ending right on the pinned row itself.
        let p_from_pin = h
            .search_summaries(&Query {
                before: Some((true, 100, 1)),
                limit: 3,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&p_from_pin), [4, 3, 2]);

        // pinned_only filter.
        let pinned_only = Query {
            pinned_only: true,
            ..Default::default()
        };
        assert!(pinned_only.has_filters());
        assert_eq!(ids(&h.search_summaries(&pinned_only).unwrap()), [1]);
        assert_eq!(h.count_matching(&pinned_only).unwrap(), 1);
        assert!(fts_integrity_ok(&h).unwrap());
    }

    #[test]
    fn style_filter_and_distinct_styles_work() {
        let h = History::open_in_memory().unwrap();
        let mut e1 = entry(Some("p"), "m", "alpha", "e1");
        e1.style = "concise".into();
        let mut e2 = entry(Some("p"), "m", "beta", "e2");
        e2.style = "balanced".into();
        let mut e3 = entry(Some("p"), "m", "gamma", "e3");
        e3.style = String::new();
        h.add_at(&e1, 100).unwrap();
        h.add_at(&e2, 200).unwrap();
        h.add_at(&e3, 300).unwrap();

        assert_eq!(h.styles().unwrap(), ["balanced", "concise"]);
        let q = Query {
            style: Some("concise".into()),
            ..Default::default()
        };
        assert!(q.has_filters());
        assert_eq!(ids(&h.search_summaries(&q).unwrap()), [1]);
        assert_eq!(h.count_matching(&q).unwrap(), 1);
    }

    #[test]
    fn clear_and_clear_matching_protect_pinned_entries() {
        let h = seeded();
        assert!(h.set_pinned(1, true).unwrap());
        assert!(h.set_pinned(3, true).unwrap());

        // Scoped project clear deletes unpinned id=2, preserves pinned id=1.
        let q_proj = Query {
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        assert_eq!(h.clear_matching(&q_proj).unwrap(), 1);
        assert!(h.get(1).is_ok());
        assert!(matches!(h.get(2), Err(StorageError::NotFound)));
        assert!(fts_integrity_ok(&h).unwrap());

        // Pinned-only clear deletes nothing.
        let q_pin = Query {
            pinned_only: true,
            ..Default::default()
        };
        assert_eq!(h.clear_matching(&q_pin).unwrap(), 0);
        assert_eq!(h.count().unwrap(), 3);

        // FTS clear_matching protects pinned rows.
        let q_fts = Query {
            text: Some("the".into()),
            ..Default::default()
        };
        assert_eq!(h.clear_matching(&q_fts).unwrap(), 1); // deletes unpinned id=4, keeps pinned id=1
        assert!(h.get(1).is_ok());
        assert!(matches!(h.get(4), Err(StorageError::NotFound)));
        assert!(fts_integrity_ok(&h).unwrap());

        // Unfiltered clear() preserves pinned entries id=1 and id=3.
        h.add_at(&entry(None, "m", "temp", "Temp."), 500).unwrap();
        assert_eq!(h.count().unwrap(), 3);
        assert_eq!(h.clear().unwrap(), 1);
        assert_eq!(ids(&h.search_summaries(&Query::default()).unwrap()), [3, 1]);
        assert!(fts_integrity_ok(&h).unwrap());
    }

    #[test]
    fn export_markdown_and_json_write_filtered_valid_output() {
        let dir = tempfile::tempdir().unwrap();
        let h = seeded();
        h.set_pinned(1, true).unwrap();

        let q = Query {
            project: Some("c:/work/app".into()),
            ..Default::default()
        };

        let md_path = dir.path().join("history.md");
        let md_count = h.export_markdown(&q, &md_path).unwrap();
        assert_eq!(md_count, 2);
        let md = std::fs::read_to_string(&md_path).unwrap();
        assert!(md.contains("# PromptLens History Export"));
        assert!(md.contains("[Pinned]"));
        assert!(md.contains("fix the login timeout"));
        assert!(md.contains("add dark mode toggle"));
        assert!(!md.contains("refatorar"));

        let json_path = dir.path().join("history.json");
        let json_count = h.export_json(&q, &json_path).unwrap();
        assert_eq!(json_count, 2);
        let raw = std::fs::read_to_string(&json_path).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed["version"], 1);
        assert_eq!(parsed["count"], 2);
        let entries = parsed["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["id"], 1);
        assert_eq!(entries[0]["pinned"], true);
        assert_eq!(entries[1]["id"], 2);
        assert_eq!(entries[1]["pinned"], false);
    }

    #[test]
    fn find_by_original_returns_matching_entries_newest_first_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.db");
        {
            let h = History::open(&db).unwrap();
            h.add_at(
                &entry(
                    Some("proj"),
                    "claude-sonnet-4",
                    "fix src/app.rs",
                    "First enhanced",
                ),
                100,
            )
            .unwrap();
            h.add_at(
                &entry(Some("proj"), "gpt-4.1", "other prompt", "Other enhanced"),
                150,
            )
            .unwrap();
            h.add_at(
                &entry(Some("proj"), "gpt-4.1", "fix src/app.rs", "Second enhanced"),
                200,
            )
            .unwrap();
        }

        let reopened = History::open(&db).unwrap();
        let matches = reopened.find_by_original("fix src/app.rs", 10).unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].enhanced, "Second enhanced");
        assert_eq!(matches[0].model, "gpt-4.1");
        assert_eq!(matches[1].enhanced, "First enhanced");
        assert_eq!(matches[1].model, "claude-sonnet-4");
        assert!(reopened.find_by_original("   ", 10).unwrap().is_empty());
    }

    #[test]
    fn search_summaries_includes_style_and_tracks_max_id_watermark() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.db");

        let h = History::open(&db).unwrap();
        assert_eq!(h.max_id_watermark(), None);

        let mut e1 = entry(Some("proj"), "gpt-4.1", "first", "First");
        e1.style = "concise".into();
        let id1 = h.add_at(&e1, 100).unwrap();
        assert_eq!(h.max_id_watermark(), Some(id1));

        let mut e2 = entry(Some("proj"), "gpt-4.1", "second", "Second");
        e2.style = "detailed".into();
        let id2 = h.add_at(&e2, 200).unwrap();
        assert_eq!(h.max_id_watermark(), Some(id2));

        let summaries = h.search_summaries(&Query::default()).unwrap();
        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].id, id2);
        assert_eq!(summaries[0].style, "detailed");
        assert_eq!(summaries[1].id, id1);
        assert_eq!(summaries[1].style, "concise");

        // Reopening initializes watermark from SQLite.
        drop(h);
        let reopened = History::open(&db).unwrap();
        assert_eq!(reopened.max_id_watermark(), Some(id2));

        // Deleting highest row updates watermark so subsequent clears don't overestimate.
        assert!(reopened.delete(id2).unwrap());
        assert_eq!(reopened.max_id_watermark(), Some(id1));

        // Clearing remaining unpinned rows resets watermark to None.
        assert_eq!(reopened.clear().unwrap(), 1);
        assert_eq!(reopened.max_id_watermark(), None);
    }

    #[test]
    fn original_hash_is_deterministic_fnv1a_64() {
        assert_eq!(
            original_hash(""),
            i64::from_le_bytes(0xcbf2_9ce4_8422_2325_u64.to_le_bytes())
        );
        assert_eq!(
            original_hash("a"),
            i64::from_le_bytes(0xaf63_dc4c_8601_ec8c_u64.to_le_bytes())
        );
        assert_eq!(
            original_hash("foobar"),
            i64::from_le_bytes(0x8594_4171_f739_67e8_u64.to_le_bytes())
        );
        assert_eq!(
            original_hash("corrigir validação UTF-8 🚀"),
            original_hash("corrigir validação UTF-8 🚀")
        );
        assert_ne!(original_hash("prompt a"), original_hash("prompt b"));
    }

    #[test]
    fn migration_v1_to_v2_backfills_original_hash_and_passes_fts_integrity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v1.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            conn.execute(
                "ALTER TABLE history ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .unwrap();
            conn.execute_batch(PINNED_MIGRATION_INDEXES).unwrap();
            conn.pragma_update(None, "user_version", 1i64).unwrap();

            conn.execute(
                "INSERT INTO history (created_ms, project, model, style, original, enhanced, duration_ms, pinned)
                 VALUES (100, 'c:/work/app', 'claude-haiku-4-5', 'concise', 'fix paste bug', 'Fix paste bug v1.', 850, 1)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO history (created_ms, project, model, style, original, enhanced, duration_ms, pinned)
                 VALUES (200, 'c:/work/app', 'gpt-4o-mini', 'balanced', 'fix paste bug', 'Fix paste bug v2.', 920, 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO history (created_ms, project, model, style, original, enhanced, duration_ms, pinned)
                 VALUES (300, 'c:/work/api', 'gpt-4o-mini', 'balanced', 'add retry logic', 'Add exponential backoff.', 700, 0)",
                [],
            )
            .unwrap();
        }

        let h = History::open(&path).unwrap();
        {
            let conn = h.conn.lock().unwrap();
            let v: i64 = conn
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            assert_eq!(v, SCHEMA_VERSION);

            let has_index: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'index' AND name = 'history_original_hash_created_id'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(has_index);

            let mut stmt = conn
                .prepare("SELECT original, original_hash FROM history ORDER BY id ASC")
                .unwrap();
            let stored: Vec<(String, i64)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            assert_eq!(stored.len(), 3);
            for (orig, hash) in stored {
                assert_eq!(hash, original_hash(&orig));
            }
        }

        let matches = h.find_by_original("fix paste bug", 10).unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].enhanced, "Fix paste bug v2.");
        assert_eq!(matches[1].enhanced, "Fix paste bug v1.");
        assert!(matches[1].pinned);
        assert!(fts_integrity_ok(&h).unwrap());

        // Reopening is idempotent.
        drop(h);
        let h2 = History::open(&path).unwrap();
        assert_eq!(h2.count().unwrap(), 3);
        assert_eq!(h2.find_by_original("fix paste bug", 10).unwrap().len(), 2);
        assert!(fts_integrity_ok(&h2).unwrap());
    }

    #[test]
    fn find_by_original_uses_hash_index_and_handles_redaction_and_collisions() {
        let h = History::open_in_memory().unwrap();
        let secret_prompt = "use OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz123456 to call it";
        let redacted_prompt = redact_secrets(secret_prompt);
        assert_ne!(secret_prompt, redacted_prompt);

        h.add_at(&entry(Some("p"), "m1", "prompt alpha", "enh alpha 1"), 100)
            .unwrap();
        h.add_at(&entry(Some("p"), "m2", "prompt alpha", "enh alpha 2"), 200)
            .unwrap();
        let beta_id = h
            .add_at(&entry(Some("p"), "m1", "prompt beta", "enh beta"), 150)
            .unwrap();
        h.add_at(&entry(Some("p"), "m1", secret_prompt, "enh secret"), 300)
            .unwrap();

        // Unredacted query plan seeks history_original_hash_created_id without a temp B-tree.
        let (sql, values) = build_find_by_original_sql("prompt alpha", 20);
        let plan = explain_sql(&h, &sql, values);
        assert!(
            plan.iter()
                .any(|line| line.contains("SEARCH")
                    && line.contains("history_original_hash_created_id")),
            "expected SEARCH using history_original_hash_created_id, got: {plan:?}"
        );
        assert!(
            !plan.iter().any(|line| line.contains("TEMP B-TREE")),
            "unexpected temp B-tree in unredacted find_by_original plan: {plan:?}"
        );

        // Redacted query plan also seeks history_original_hash_created_id.
        let (redacted_sql, redacted_values) = build_find_by_original_sql(secret_prompt, 20);
        let redacted_plan = explain_sql(&h, &redacted_sql, redacted_values);
        assert!(
            redacted_plan
                .iter()
                .any(|line| line.contains("SEARCH")
                    && line.contains("history_original_hash_created_id")),
            "expected SEARCH using history_original_hash_created_id for redacted prompt, got: {redacted_plan:?}"
        );

        // Secret-redacted matching works with both raw and redacted inputs.
        let raw_matches = h.find_by_original(secret_prompt, 10).unwrap();
        assert_eq!(raw_matches.len(), 1);
        assert_eq!(raw_matches[0].original, redacted_prompt);
        let redacted_matches = h.find_by_original(&redacted_prompt, 10).unwrap();
        assert_eq!(redacted_matches.len(), 1);
        assert_eq!(redacted_matches[0].id, raw_matches[0].id);

        // Forced hash collision: set prompt beta's hash to prompt alpha's hash.
        {
            let conn = h.conn.lock().unwrap();
            conn.execute(
                "UPDATE history SET original_hash = ?1 WHERE id = ?2",
                params![original_hash("prompt alpha"), beta_id],
            )
            .unwrap();
        }
        let alpha_matches = h.find_by_original("prompt alpha", 10).unwrap();
        assert_eq!(alpha_matches.len(), 2);
        assert!(alpha_matches.iter().all(|e| e.original == "prompt alpha"));
        assert_eq!(alpha_matches[0].enhanced, "enh alpha 2");
        assert_eq!(alpha_matches[1].enhanced, "enh alpha 1");

        // Removing the index makes the plan stop using history_original_hash_created_id.
        {
            let conn = h.conn.lock().unwrap();
            conn.execute("DROP INDEX history_original_hash_created_id", [])
                .unwrap();
        }
        let (sql_after_drop, values_after_drop) = build_find_by_original_sql("prompt alpha", 20);
        let plan_after_drop = explain_sql(&h, &sql_after_drop, values_after_drop);
        assert!(
            !plan_after_drop
                .iter()
                .any(|line| line.contains("history_original_hash_created_id")),
            "expected plan without index to stop referencing history_original_hash_created_id, got: {plan_after_drop:?}"
        );
    }

    #[test]
    fn find_by_original_50k_row_benchmark_outperforms_unindexed_scan() {
        let h = History::open_in_memory().unwrap();
        let target_original =
            "Refactor the authentication middleware to support refresh token rotation cleanly.";
        let target_hash = original_hash(target_original);
        let padding = "x".repeat(200);
        {
            let conn = h.conn.lock().unwrap();
            conn.execute_batch("BEGIN").unwrap();
            let mut stmt = conn
                .prepare(
                    "INSERT INTO history (created_ms, project, model, profile_id, style, original, enhanced, duration_ms, original_hash) \
                     VALUES (?1, 'c:/work/app', 'gpt-4.1-mini', 'p1', 'balanced', ?2, 'enhanced body', 120, ?3)",
                )
                .unwrap();
            for i in 0..50_000i64 {
                let (orig, hash) = if i == 12_345 || i == 42_000 {
                    (target_original.to_owned(), target_hash)
                } else {
                    let s = format!("prompt number {i} {padding}");
                    let hval = original_hash(&s);
                    (s, hval)
                };
                stmt.execute(params![1_700_000_000_000i64 + i * 1000, orig, hash])
                    .unwrap();
            }
            conn.execute_batch("COMMIT").unwrap();
        }

        let unindexed_sql = format!(
            "SELECT {COLUMNS} FROM history h \
             WHERE h.original = ?1 OR h.original = ?2 \
             ORDER BY h.created_ms DESC, h.id DESC LIMIT ?3"
        );
        let missing_original = "this prompt does not exist in the 50k table";

        let run_unindexed = |query_text: &str| -> (Vec<Entry>, f64) {
            let conn = h.conn.lock().unwrap();
            let mut stmt = conn.prepare(&unindexed_sql).unwrap();
            let t0 = std::time::Instant::now();
            let rows = stmt
                .query_map(params![query_text, query_text, 20i64], row_to_entry)
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            (rows, t0.elapsed().as_secs_f64() * 1000.0)
        };

        let (legacy_hit, legacy_hit_ms) = run_unindexed(target_original);
        let (legacy_miss, legacy_miss_ms) = run_unindexed(missing_original);
        assert_eq!(legacy_hit.len(), 2);
        assert!(legacy_miss.is_empty());

        let t_hit = std::time::Instant::now();
        let indexed_hit = h.find_by_original(target_original, 20).unwrap();
        let indexed_hit_ms = t_hit.elapsed().as_secs_f64() * 1000.0;

        let t_miss = std::time::Instant::now();
        let indexed_miss = h.find_by_original(missing_original, 20).unwrap();
        let indexed_miss_ms = t_miss.elapsed().as_secs_f64() * 1000.0;

        assert_eq!(indexed_hit, legacy_hit);
        assert!(indexed_miss.is_empty());

        eprintln!(
            "50k find_by_original benchmark: hit {legacy_hit_ms:.3}ms -> {indexed_hit_ms:.3}ms | miss {legacy_miss_ms:.3}ms -> {indexed_miss_ms:.3}ms"
        );
        assert!(
            indexed_hit_ms < legacy_hit_ms,
            "expected indexed hit ({indexed_hit_ms:.3}ms) to beat unindexed scan ({legacy_hit_ms:.3}ms)"
        );
        assert!(
            indexed_miss_ms < legacy_miss_ms,
            "expected indexed miss ({indexed_miss_ms:.3}ms) to beat unindexed scan ({legacy_miss_ms:.3}ms)"
        );
    }
}
