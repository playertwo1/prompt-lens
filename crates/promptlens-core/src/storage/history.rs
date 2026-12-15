//! Histórico de prompts em SQLite local (`rusqlite` com SQLite embutido + FTS5).
//!
//! Textos passam por `redact_secrets` antes de entrar: uma chave colada num pedido nunca chega ao disco.

use super::{Result, StorageError, now_ms};
use crate::context::secrets::redact_secrets;
use rusqlite::{Connection, Row, params, params_from_iter, types::Value};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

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
CREATE TRIGGER IF NOT EXISTS history_au AFTER UPDATE ON history BEGIN
    INSERT INTO history_fts(history_fts, rowid, original, enhanced) VALUES ('delete', old.id, old.original, old.enhanced);
    INSERT INTO history_fts(rowid, original, enhanced) VALUES (new.id, new.original, new.enhanced);
END;
";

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

#[derive(Debug, Clone, PartialEq, Eq)]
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntrySummary {
    pub id: i64,
    pub created_ms: i64,
    pub project: Option<String>,
    pub model: String,
    pub original_preview: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// Texto livre: busca full-text (prefixo, sem acentos, todas as palavras).
    pub text: Option<String>,
    pub project: Option<String>,
    pub model: Option<String>,
    /// Cursor keyset `(created_ms, id)` para paginação cronológica sem `OFFSET` (ignorado em buscas FTS).
    pub before: Option<(i64, i64)>,
    /// 0 = padrão (50).
    pub limit: usize,
    pub offset: usize,
}

impl Query {
    /// `true` quando há texto pesquisável/não vazio ou filtro por projeto/modelo ativo.
    pub fn has_filters(&self) -> bool {
        self.text.as_deref().is_some_and(|t| !t.trim().is_empty())
            || self.project.is_some()
            || self.model.is_some()
    }
}

pub struct History {
    conn: Mutex<Connection>,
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
    })
}

fn row_to_summary(r: &Row<'_>) -> rusqlite::Result<EntrySummary> {
    Ok(EntrySummary {
        id: r.get(0)?,
        created_ms: r.get(1)?,
        project: r.get(2)?,
        model: r.get(3)?,
        original_preview: r.get(4)?,
    })
}

const COLUMNS: &str = "h.id, h.created_ms, h.project, h.model, h.profile_id, h.style, h.original, h.enhanced, h.duration_ms";
const SUMMARY_COLUMNS: &str = "h.id, h.created_ms, h.project, h.model, substr(h.original, 1, 240)";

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
}

fn build_search_sql(columns: &str, q: &Query) -> Option<(String, Vec<Value>)> {
    let limit = i64::try_from(if q.limit == 0 { 50 } else { q.limit }).unwrap_or(50);
    let offset = i64::try_from(q.offset).unwrap_or(0);
    let fts = q.text.as_deref().and_then(fts_query);
    if let Some(fts) = fts {
        let mut clauses = vec!["history_fts MATCH ?"];
        let mut values = vec![Value::Text(fts)];
        append_project_model_filters(&mut clauses, &mut values, q, true);
        values.push(Value::Integer(limit));
        values.push(Value::Integer(offset));
        let sql = format!(
            "SELECT {columns} FROM history_fts f JOIN history h ON h.id = f.rowid \
             WHERE {} ORDER BY f.rank, h.created_ms DESC LIMIT ? OFFSET ?",
            clauses.join(" AND ")
        );
        Some((sql, values))
    } else if q.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
        // texto sem nenhuma palavra pesquisável (só pontuação): nada casa
        None
    } else {
        let mut clauses: Vec<&'static str> = Vec::new();
        let mut values: Vec<Value> = Vec::new();
        append_project_model_filters(&mut clauses, &mut values, q, true);
        if let Some((created_ms, id)) = q.before {
            clauses.push("(h.created_ms, h.id) < (?, ?)");
            values.push(Value::Integer(created_ms));
            values.push(Value::Integer(id));
        }
        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };
        values.push(Value::Integer(limit));
        let pagination = if offset > 0 {
            values.push(Value::Integer(offset));
            "LIMIT ? OFFSET ?"
        } else {
            "LIMIT ?"
        };
        let sql = format!(
            "SELECT {columns} FROM history h{where_sql} \
             ORDER BY h.created_ms DESC, h.id DESC {pagination}"
        );
        Some((sql, values))
    }
}

fn build_count_sql(q: &Query) -> Option<(String, Vec<Value>)> {
    let fts = q.text.as_deref().and_then(fts_query);
    if let Some(fts) = fts {
        let mut clauses = vec!["history_fts MATCH ?"];
        let mut values = vec![Value::Text(fts)];
        append_project_model_filters(&mut clauses, &mut values, q, true);
        let sql = format!(
            "SELECT COUNT(*) FROM history_fts f JOIN history h ON h.id = f.rowid WHERE {}",
            clauses.join(" AND ")
        );
        Some((sql, values))
    } else if q.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
        None
    } else {
        let mut clauses: Vec<&'static str> = Vec::new();
        let mut values: Vec<Value> = Vec::new();
        append_project_model_filters(&mut clauses, &mut values, q, true);
        let where_sql = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };
        Some((format!("SELECT COUNT(*) FROM history h{where_sql}"), values))
    }
}

fn build_clear_fts_ids_sql(fts: String, q: &Query, max_id: Option<i64>) -> (String, Vec<Value>) {
    let mut clauses = vec!["history_fts MATCH ?"];
    let mut values = vec![Value::Text(fts)];
    append_project_model_filters(&mut clauses, &mut values, q, true);
    if let Some(max_id) = max_id {
        clauses.push("h.id <= ?");
        values.push(Value::Integer(max_id));
    }
    let sql = format!(
        "SELECT h.id FROM history_fts f JOIN history h ON h.id = f.rowid WHERE {}",
        clauses.join(" AND ")
    );
    (sql, values)
}

fn build_clear_delete_sql(q: &Query, max_id: Option<i64>) -> (String, Vec<Value>) {
    let mut clauses: Vec<&'static str> = Vec::new();
    let mut values: Vec<Value> = Vec::new();
    append_project_model_filters(&mut clauses, &mut values, q, false);
    if let Some(max_id) = max_id {
        clauses.push("id <= ?");
        values.push(Value::Integer(max_id));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", clauses.join(" AND "))
    };
    (format!("DELETE FROM history{where_sql}"), values)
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
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn add(&self, entry: &NewEntry) -> Result<i64> {
        self.add_at(entry, now_ms())
    }

    pub fn add_at(&self, entry: &NewEntry, created_ms: i64) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO history (created_ms, project, model, profile_id, style, original, enhanced, duration_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                created_ms,
                entry.project,
                entry.model,
                entry.profile_id,
                entry.style,
                redact_secrets(&entry.original),
                redact_secrets(&entry.enhanced),
                entry.duration_ms
            ],
        )?;
        Ok(conn.last_insert_rowid())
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

    /// Exclui um item (e a entrada correspondente no índice). `false` se não existia.
    pub fn delete(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM history WHERE id = ?1", [id])? > 0)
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

    /// Apaga apenas os itens que casam com `q`; sem filtros ativos, delega para [`Self::clear`].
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
                    let n = conn.execute("DELETE FROM history WHERE id <= ?1", [max_id])?;
                    Ok(n)
                }
                None => self.clear(),
            };
        }
        let fts = q.text.as_deref().and_then(fts_query);
        if let Some(fts) = fts {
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
                let mut del = tx.prepare("DELETE FROM history WHERE id = ?1")?;
                for id in ids {
                    deleted += del.execute([id])?;
                }
            }
            tx.commit()?;
            Ok(deleted)
        } else if q.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            Ok(0)
        } else {
            let (sql, values) = build_clear_delete_sql(q, max_id);
            let conn = self.conn.lock().unwrap();
            let n = conn.execute(&sql, params_from_iter(values))?;
            Ok(n)
        }
    }

    /// Maior `id` atualmente salvo no histórico (`None` se vazio).
    pub fn max_id(&self) -> Result<Option<i64>> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.query_row("SELECT MAX(id) FROM history", [], |r| r.get(0))?)
    }

    /// Apaga tudo (ação "limpar histórico").
    pub fn clear(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute("DELETE FROM history", [])?;
        conn.execute(
            "INSERT INTO history_fts(history_fts) VALUES ('rebuild')",
            [],
        )?;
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
                "history_created_id",
                false,
            ),
            (
                "unfiltered keyset",
                Query {
                    before: Some((300, 3)),
                    limit: 101,
                    ..Default::default()
                },
                "history_created_id",
                true,
            ),
            (
                "project filter",
                Query {
                    project: Some("c:/work/app".into()),
                    limit: 101,
                    ..Default::default()
                },
                "history_project_created",
                true,
            ),
            (
                "project keyset",
                Query {
                    project: Some("c:/work/app".into()),
                    before: Some((200, 2)),
                    limit: 101,
                    ..Default::default()
                },
                "history_project_created",
                true,
            ),
            (
                "model filter",
                Query {
                    model: Some("gpt-4.1-mini".into()),
                    limit: 101,
                    ..Default::default()
                },
                "history_model_created",
                true,
            ),
            (
                "model keyset",
                Query {
                    model: Some("gpt-4.1-mini".into()),
                    before: Some((300, 3)),
                    limit: 101,
                    ..Default::default()
                },
                "history_model_created",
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
                "history_project_model_created",
                true,
            ),
            (
                "project+model keyset",
                Query {
                    project: Some("c:/work/app".into()),
                    model: Some("gpt-4.1-mini".into()),
                    before: Some((200, 2)),
                    limit: 101,
                    ..Default::default()
                },
                "history_project_model_created",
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
        let filter_cases: &[(&str, Query, &str)] = &[
            (
                "project filter",
                Query {
                    project: Some("c:/work/app".into()),
                    ..Default::default()
                },
                "history_project_created",
            ),
            (
                "model filter",
                Query {
                    model: Some("gpt-4.1-mini".into()),
                    ..Default::default()
                },
                "history_model_created",
            ),
            (
                "project+model filter",
                Query {
                    project: Some("c:/work/app".into()),
                    model: Some("gpt-4.1-mini".into()),
                    ..Default::default()
                },
                "history_project_model_created",
            ),
        ];

        for (label, q, expected_index) in filter_cases {
            let (count_sql, count_values) =
                build_count_sql(q).expect("filtered count query should produce SQL");
            let count_plan = explain_sql(&h, &count_sql, count_values);
            assert!(
                count_plan
                    .iter()
                    .any(|line| line.contains("SEARCH") && line.contains(expected_index)),
                "count_matching ({label}): expected SEARCH using {expected_index}, got: {count_plan:?}"
            );

            let (delete_sql, delete_values) = build_clear_delete_sql(q, None);
            let delete_plan = explain_sql(&h, &delete_sql, delete_values);
            assert!(
                delete_plan
                    .iter()
                    .any(|line| line.contains("SEARCH") && line.contains(expected_index)),
                "clear_matching ({label}): expected SEARCH using {expected_index}, got: {delete_plan:?}"
            );
        }

        // projects() and models() use composite indexes without a temp B-tree.
        for (column, expected_index) in [
            ("project", "history_project_created"),
            ("model", "history_model_created"),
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
                plan.iter().any(|line| line.contains(expected_index)),
                "distinct({column}): expected {expected_index}, got: {plan:?}"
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
                before: Some((last1.created_ms, last1.id)),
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
                before: Some((last2.created_ms, last2.id)),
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
                before: Some((20, 99)),
                limit: 10,
                ..Default::default()
            },
        );
        assert!(
            plan.iter()
                .any(|line| line.contains("SEARCH")
                    && line.contains("history_project_model_created")),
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
                before: Some((cursor_row.created_ms, cursor_row.id)),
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
}
