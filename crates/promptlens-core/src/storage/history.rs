//! Histórico de prompts em SQLite local (`rusqlite` com SQLite embutido + FTS5).
//!
//! Textos passam por `redact_secrets` antes de entrar: uma chave colada num pedido nunca chega ao disco.

use super::{Result, StorageError, now_ms};
use crate::context::secrets::redact_secrets;
use rusqlite::{Connection, Row, params};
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
CREATE INDEX IF NOT EXISTS history_created ON history(created_ms DESC);
CREATE INDEX IF NOT EXISTS history_project ON history(project);
CREATE INDEX IF NOT EXISTS history_model ON history(model);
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    /// Texto livre: busca full-text (prefixo, sem acentos, todas as palavras).
    pub text: Option<String>,
    pub project: Option<String>,
    pub model: Option<String>,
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

const COLUMNS: &str = "h.id, h.created_ms, h.project, h.model, h.profile_id, h.style, h.original, h.enhanced, h.duration_ms";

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

    /// Busca com filtros opcionais. Com texto: ordenado por relevância (BM25); sem texto: mais recentes primeiro.
    pub fn search(&self, q: &Query) -> Result<Vec<Entry>> {
        let conn = self.conn.lock().unwrap();
        let limit = i64::try_from(if q.limit == 0 { 50 } else { q.limit }).unwrap_or(50);
        let offset = i64::try_from(q.offset).unwrap_or(0);
        let fts = q.text.as_deref().and_then(fts_query);
        let rows = if let Some(fts) = fts {
            let mut stmt = conn.prepare(&format!(
                "SELECT {COLUMNS} FROM history_fts f JOIN history h ON h.id = f.rowid
                 WHERE history_fts MATCH ?1 AND (?2 IS NULL OR h.project = ?2) AND (?3 IS NULL OR h.model = ?3)
                 ORDER BY f.rank, h.created_ms DESC LIMIT ?4 OFFSET ?5"
            ))?;
            stmt.query_map(
                params![fts, q.project, q.model, limit, offset],
                row_to_entry,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?
        } else if q.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            // texto sem nenhuma palavra pesquisável (só pontuação): nada casa
            Vec::new()
        } else {
            let mut stmt = conn.prepare(&format!(
                "SELECT {COLUMNS} FROM history h
                 WHERE (?1 IS NULL OR h.project = ?1) AND (?2 IS NULL OR h.model = ?2)
                 ORDER BY h.created_ms DESC, h.id DESC LIMIT ?3 OFFSET ?4"
            ))?;
            stmt.query_map(params![q.project, q.model, limit, offset], row_to_entry)?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        Ok(rows)
    }

    /// Exclui um item (e a entrada correspondente no índice). `false` se não existia.
    pub fn delete(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn.execute("DELETE FROM history WHERE id = ?1", [id])? > 0)
    }

    /// Conta itens que casam com os filtros de `q` (ignora `limit` e `offset`).
    pub fn count_matching(&self, q: &Query) -> Result<i64> {
        let conn = self.conn.lock().unwrap();
        let fts = q.text.as_deref().and_then(fts_query);
        let count = if let Some(fts) = fts {
            conn.query_row(
                "SELECT COUNT(*) FROM history_fts f JOIN history h ON h.id = f.rowid
                 WHERE history_fts MATCH ?1 AND (?2 IS NULL OR h.project = ?2) AND (?3 IS NULL OR h.model = ?3)",
                params![fts, q.project, q.model],
                |r| r.get(0),
            )?
        } else if q.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            0
        } else {
            conn.query_row(
                "SELECT COUNT(*) FROM history h
                 WHERE (?1 IS NULL OR h.project = ?1) AND (?2 IS NULL OR h.model = ?2)",
                params![q.project, q.model],
                |r| r.get(0),
            )?
        };
        Ok(count)
    }

    /// Apaga apenas os itens que casam com `q`; sem filtros ativos, delega para [`Self::clear`].
    pub fn clear_matching(&self, q: &Query) -> Result<usize> {
        if !q.has_filters() {
            return self.clear();
        }
        let fts = q.text.as_deref().and_then(fts_query);
        if let Some(fts) = fts {
            let conn = self.conn.lock().unwrap();
            let tx = conn.unchecked_transaction()?;
            let ids: Vec<i64> = {
                let mut stmt = tx.prepare(
                    "SELECT h.id FROM history_fts f JOIN history h ON h.id = f.rowid
                     WHERE history_fts MATCH ?1 AND (?2 IS NULL OR h.project = ?2) AND (?3 IS NULL OR h.model = ?3)",
                )?;
                stmt.query_map(params![fts, q.project, q.model], |r| r.get(0))?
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
            let conn = self.conn.lock().unwrap();
            let n = conn.execute(
                "DELETE FROM history
                 WHERE (?1 IS NULL OR project = ?1) AND (?2 IS NULL OR model = ?2)",
                params![q.project, q.model],
            )?;
            Ok(n)
        }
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

    /// Verifica o índice FTS contra a tabela de conteúdo (`false` = corrompido).
    pub fn integrity_ok(&self) -> Result<bool> {
        let conn = self.conn.lock().unwrap();
        Ok(conn
            .execute(
                "INSERT INTO history_fts(history_fts, rank) VALUES ('integrity-check', 1)",
                [],
            )
            .is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn ids(v: &[Entry]) -> Vec<i64> {
        v.iter().map(|e| e.id).collect()
    }

    #[test]
    fn fts5_is_available_and_finds_words_in_either_column() {
        let h = seeded();
        let r = h
            .search(&Query {
                text: Some("login".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&r), [1]);
        let r = h
            .search(&Query {
                text: Some("session".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&r), [1], "acha no texto melhorado também");
        assert!(h.integrity_ok().unwrap());
    }

    #[test]
    fn search_supports_prefixes_multiple_words_and_ignores_diacritics() {
        let h = seeded();
        assert_eq!(
            ids(&h
                .search(&Query {
                    text: Some("auth".into()),
                    ..Default::default()
                })
                .unwrap()),
            [1]
        );
        assert_eq!(
            ids(&h
                .search(&Query {
                    text: Some("autent".into()),
                    ..Default::default()
                })
                .unwrap()),
            [3]
        );
        assert_eq!(
            h.search(&Query {
                text: Some("the".into()),
                ..Default::default()
            })
            .unwrap()
            .len(),
            3
        );
        assert_eq!(
            ids(&h
                .search(&Query {
                    text: Some("dark toggle".into()),
                    ..Default::default()
                })
                .unwrap()),
            [2]
        );
        assert_eq!(
            ids(&h
                .search(&Query {
                    text: Some("modulo autenticacao".into()),
                    ..Default::default()
                })
                .unwrap()),
            [3]
        );
        assert_eq!(
            ids(&h
                .search(&Query {
                    text: Some("módulo".into()),
                    ..Default::default()
                })
                .unwrap()),
            [3]
        );
        assert!(
            h.search(&Query {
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
            let r = h.search(&Query {
                text: Some(hostile.into()),
                ..Default::default()
            });
            assert!(r.is_ok(), "{hostile}: {:?}", r.err());
        }
        assert_eq!(h.count().unwrap(), 4);
        assert!(
            h.search(&Query {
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
            .search(&Query {
                project: Some("c:/work/app".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&by_project), [2, 1], "mais recente primeiro");
        let by_model = h
            .search(&Query {
                model: Some("gpt-4.1-mini".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&by_model), [3, 1]);
        let both = h
            .search(&Query {
                project: Some("c:/work/app".into()),
                model: Some("gpt-4.1-mini".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ids(&both), [1]);
        let text_and_filter = h
            .search(&Query {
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
            .search(&Query {
                limit: 2,
                ..Default::default()
            })
            .unwrap();
        let page2 = h
            .search(&Query {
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
            h.search(&Query {
                text: Some("login".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        assert!(
            h.search(&Query {
                text: Some("session".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        assert_eq!(h.count().unwrap(), 3);
        assert!(h.integrity_ok().unwrap());
    }

    #[test]
    fn clear_empties_everything() {
        let h = seeded();
        assert_eq!(h.clear().unwrap(), 4);
        assert_eq!(h.count().unwrap(), 0);
        assert!(
            h.search(&Query {
                text: Some("toggle".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        let id = h.add(&entry(None, "m", "fresh start", "Fresh.")).unwrap();
        assert_eq!(
            ids(&h
                .search(&Query {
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
        assert_eq!(ids(&h.search(&Query::default()).unwrap()), [4, 3]);
        assert!(
            h.search(&Query {
                text: Some("login".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        assert_eq!(
            ids(&h
                .search(&Query {
                    text: Some("autent".into()),
                    ..Default::default()
                })
                .unwrap()),
            [3]
        );
        assert!(h.integrity_ok().unwrap());

        // Model-only scoped delete
        let h = seeded();
        let q = Query {
            model: Some("gpt-4.1-mini".into()),
            ..Default::default()
        };
        assert_eq!(h.clear_matching(&q).unwrap(), 2);
        assert_eq!(ids(&h.search(&Query::default()).unwrap()), [4, 2]);
        assert!(h.integrity_ok().unwrap());

        // Text + project scoped delete (FTS5)
        let h = seeded();
        let q = Query {
            text: Some("the".into()),
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        assert_eq!(h.count_matching(&q).unwrap(), 2);
        assert_eq!(h.clear_matching(&q).unwrap(), 2);
        assert_eq!(ids(&h.search(&Query::default()).unwrap()), [4, 3]);
        assert_eq!(
            ids(&h
                .search(&Query {
                    text: Some("the".into()),
                    ..Default::default()
                })
                .unwrap()),
            [4]
        );
        assert!(h.integrity_ok().unwrap());

        // Punctuation-only query deletes nothing
        let h = seeded();
        let q = Query {
            text: Some("!!!".into()),
            ..Default::default()
        };
        assert!(q.has_filters());
        assert_eq!(h.clear_matching(&q).unwrap(), 0);
        assert_eq!(h.count().unwrap(), 4);
        assert!(h.integrity_ok().unwrap());

        // Unfiltered query clears all and keeps FTS usable for new inserts
        assert_eq!(h.clear_matching(&Query::default()).unwrap(), 4);
        assert_eq!(h.count().unwrap(), 0);
        assert!(h.integrity_ok().unwrap());
        let id = h.add(&entry(None, "m", "after clear", "Works.")).unwrap();
        assert_eq!(
            ids(&h
                .search(&Query {
                    text: Some("after".into()),
                    ..Default::default()
                })
                .unwrap()),
            [id]
        );
        assert!(h.integrity_ok().unwrap());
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
                h.search(&Query {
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
                .search(&Query {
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
            "CREATE INDEX IF NOT EXISTS history_model ON history(model);",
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
            .search(&Query {
                text: Some("antigo".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].enhanced, "resposta antiga");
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
                        .search(&Query {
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
}
