//! Persistência de memória por projeto em SQLite com migração versionada (W3.1).
//!
//! - Tabela `schema_migrations` para controle idempotente de versão em transação.
//! - Tabela `project_memory` isolada por `project_key`, com suporte a favoritos e busca local.
//! - Rollback integral em caso de falha durante a migração, preservando tabelas existentes (ex.: histórico V1).

use super::StorageError;
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const CURRENT_SCHEMA_VERSION: i64 = 1;

/// Entrada de memória associada a um projeto específico.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryEntry {
    pub id: String,
    pub project_key: String,
    pub category: String,
    pub title: String,
    pub content: String,
    pub favorite: bool,
    pub created_at_ms: i64,
    pub expires_at_ms: Option<i64>,
}

/// Armazenamento SQLite de memória por projeto com migração transacional.
pub struct MemoryStore {
    conn: Connection,
}

impl MemoryStore {
    /// Abre (ou cria) o banco SQLite no caminho informado e executa a migração.
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        let conn = Connection::open(path)?;
        Self::from_connection(conn)
    }

    /// Abre um banco em memória (útil para testes e modo privado) e executa a migração.
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn)
    }

    /// Inicializa o `MemoryStore` a partir de uma conexão existente e executa a migração.
    pub fn from_connection(conn: Connection) -> Result<Self, StorageError> {
        let mut store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    /// Executa a migração versionada de forma idempotente dentro de uma transação.
    pub fn migrate(&mut self) -> Result<(), StorageError> {
        self.migrate_with_hook(|_| Ok(()))
    }

    fn migrate_with_hook<F>(&mut self, after_v1_hook: F) -> Result<(), StorageError>
    where
        F: FnOnce(&rusqlite::Transaction<'_>) -> Result<(), StorageError>,
    {
        let tx = self.conn.transaction()?;

        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at_ms INTEGER NOT NULL
            );",
        )?;

        let already_applied: Option<i64> = tx
            .query_row(
                "SELECT version FROM schema_migrations WHERE version = ?1",
                params![CURRENT_SCHEMA_VERSION],
                |row| row.get(0),
            )
            .optional()?;

        if already_applied.is_none() {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS project_memory (
                    id TEXT PRIMARY KEY,
                    project_key TEXT NOT NULL,
                    category TEXT NOT NULL,
                    title TEXT NOT NULL,
                    content TEXT NOT NULL,
                    favorite INTEGER NOT NULL DEFAULT 0,
                    created_at_ms INTEGER NOT NULL,
                    expires_at_ms INTEGER
                );
                CREATE INDEX IF NOT EXISTS idx_project_memory_project_key
                    ON project_memory (project_key);
                CREATE INDEX IF NOT EXISTS idx_project_memory_favorite
                    ON project_memory (project_key, favorite);",
            )?;

            after_v1_hook(&tx)?;

            let now_ms = current_time_ms();
            tx.execute(
                "INSERT INTO schema_migrations (version, applied_at_ms) VALUES (?1, ?2)",
                params![CURRENT_SCHEMA_VERSION, now_ms],
            )?;
        }

        tx.commit()?;
        Ok(())
    }

    /// Insere ou atualiza uma entrada de memória.
    pub fn put_entry(&self, entry: &MemoryEntry) -> Result<(), StorageError> {
        let fav = i32::from(entry.favorite);
        self.conn.execute(
            "INSERT INTO project_memory (
                id, project_key, category, title, content, favorite, created_at_ms, expires_at_ms
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(id) DO UPDATE SET
                project_key = excluded.project_key,
                category = excluded.category,
                title = excluded.title,
                content = excluded.content,
                favorite = excluded.favorite,
                created_at_ms = excluded.created_at_ms,
                expires_at_ms = excluded.expires_at_ms",
            params![
                entry.id,
                entry.project_key,
                entry.category,
                entry.title,
                entry.content,
                fav,
                entry.created_at_ms,
                entry.expires_at_ms,
            ],
        )?;
        Ok(())
    }

    /// Marca ou desmarca uma entrada como favorita dentro do projeto informado.
    /// Retorna `true` se alguma linha foi atualizada.
    pub fn set_favorite(
        &self,
        project_key: &str,
        id: &str,
        favorite: bool,
    ) -> Result<bool, StorageError> {
        let fav = i32::from(favorite);
        let changed = self.conn.execute(
            "UPDATE project_memory SET favorite = ?1 WHERE id = ?2 AND project_key = ?3",
            params![fav, id, project_key],
        )?;
        Ok(changed > 0)
    }

    /// Busca entradas apenas do `project_key` ativo cujo título ou conteúdo contenha `query`.
    pub fn search(&self, project_key: &str, query: &str) -> Result<Vec<MemoryEntry>, StorageError> {
        let trimmed = query.trim();
        let mut entries = Vec::new();

        if trimmed.is_empty() {
            let mut stmt = self.conn.prepare(
                "SELECT id, project_key, category, title, content, favorite, created_at_ms, expires_at_ms
                 FROM project_memory
                 WHERE project_key = ?1
                 ORDER BY favorite DESC, created_at_ms DESC",
            )?;
            let rows = stmt.query_map(params![project_key], map_row)?;
            for row in rows {
                entries.push(row?);
            }
        } else {
            let pattern = format!("%{}%", escape_like(trimmed));
            let mut stmt = self.conn.prepare(
                "SELECT id, project_key, category, title, content, favorite, created_at_ms, expires_at_ms
                 FROM project_memory
                 WHERE project_key = ?1
                   AND (LOWER(title) LIKE LOWER(?2) ESCAPE '\\' OR LOWER(content) LIKE LOWER(?2) ESCAPE '\\')
                 ORDER BY favorite DESC, created_at_ms DESC",
            )?;
            let rows = stmt.query_map(params![project_key, pattern], map_row)?;
            for row in rows {
                entries.push(row?);
            }
        }

        Ok(entries)
    }

    /// Retorna a quantidade de entradas armazenadas para o `project_key` informado.
    pub fn count_by_project(&self, project_key: &str) -> Result<usize, StorageError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM project_memory WHERE project_key = ?1",
            params![project_key],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Acesso somente leitura à conexão interna (útil para inspeção em testes).
    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MemoryEntry> {
    let fav: i32 = row.get(5)?;
    Ok(MemoryEntry {
        id: row.get(0)?,
        project_key: row.get(1)?,
        category: row.get(2)?,
        title: row.get(3)?,
        content: row.get(4)?,
        favorite: fav != 0,
        created_at_ms: row.get(6)?,
        expires_at_ms: row.get(7)?,
    })
}

fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn current_time_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed_v1_history(conn: &Connection) {
        conn.execute_batch(
            "CREATE TABLE history (
                id TEXT PRIMARY KEY,
                created_at_ms INTEGER NOT NULL,
                prompt TEXT NOT NULL
            );
            INSERT INTO history (id, created_at_ms, prompt) VALUES
                ('h1', 1000, 'primeiro prompt v1'),
                ('h2', 2000, 'segundo prompt v1');",
        )
        .expect("v1 history seed");
    }

    fn make_entry(id: &str, project_key: &str, title: &str, content: &str) -> MemoryEntry {
        MemoryEntry {
            id: id.to_string(),
            project_key: project_key.to_string(),
            category: "decision".to_string(),
            title: title.to_string(),
            content: content.to_string(),
            favorite: false,
            created_at_ms: 1_700_000_000_000,
            expires_at_ms: None,
        }
    }

    #[test]
    fn c1_migrate_twice_preserves_v1_history_and_counts() {
        let conn = Connection::open_in_memory().expect("in-memory sqlite");
        seed_v1_history(&conn);

        let mut store = MemoryStore::from_connection(conn).expect("first migration");
        store
            .put_entry(&make_entry("m1", "proj-a", "Arquitetura", "Usar SQLite"))
            .expect("put_entry");

        // Migrar uma segunda vez deve ser idempotente e preservar contagens.
        store.migrate().expect("second migration");

        let history_count: i64 = store
            .connection()
            .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
            .expect("history count");
        assert_eq!(history_count, 2);

        assert_eq!(store.count_by_project("proj-a").expect("count"), 1);

        let migration_rows: i64 = store
            .connection()
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .expect("schema_migrations count");
        assert_eq!(migration_rows, 1);
    }

    #[test]
    fn c1_search_isolates_by_active_project_key() {
        let store = MemoryStore::open_in_memory().expect("open_in_memory");

        store
            .put_entry(&make_entry(
                "a1",
                "proj-alpha",
                "Configuração de cache",
                "termo-comum para alpha",
            ))
            .expect("put alpha");
        store
            .put_entry(&make_entry(
                "b1",
                "proj-beta",
                "Configuração de rede",
                "termo-comum para beta",
            ))
            .expect("put beta");

        let alpha_results = store
            .search("proj-alpha", "termo-comum")
            .expect("search alpha");
        assert_eq!(alpha_results.len(), 1);
        assert_eq!(alpha_results[0].id, "a1");
        assert_eq!(alpha_results[0].project_key, "proj-alpha");

        let beta_results = store
            .search("proj-beta", "termo-comum")
            .expect("search beta");
        assert_eq!(beta_results.len(), 1);
        assert_eq!(beta_results[0].id, "b1");
        assert_eq!(beta_results[0].project_key, "proj-beta");
    }

    #[test]
    fn c1_induced_migration_error_rolls_back_cleanly() {
        let conn = Connection::open_in_memory().expect("in-memory sqlite");
        seed_v1_history(&conn);

        let mut store = MemoryStore { conn };
        let err = store
            .migrate_with_hook(|_tx| Err(StorageError::NotFound))
            .expect_err("induced error must fail migration");
        assert!(matches!(err, StorageError::NotFound));

        // Tabela V1 deve permanecer intacta.
        let history_count: i64 = store
            .connection()
            .query_row("SELECT COUNT(*) FROM history", [], |r| r.get(0))
            .expect("history count after rollback");
        assert_eq!(history_count, 2);

        // project_memory não deve existir após rollback.
        let project_memory_exists: Option<String> = store
            .connection()
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='table' AND name='project_memory'",
                [],
                |r| r.get(0),
            )
            .optional()
            .expect("sqlite_master query");
        assert!(project_memory_exists.is_none());
    }

    #[test]
    fn set_favorite_updates_only_matching_project() {
        let store = MemoryStore::open_in_memory().expect("open_in_memory");
        store
            .put_entry(&make_entry("e1", "proj-a", "Título", "Conteúdo"))
            .expect("put_entry");

        assert!(
            !store
                .set_favorite("proj-b", "e1", true)
                .expect("wrong project")
        );
        assert!(
            store
                .set_favorite("proj-a", "e1", true)
                .expect("right project")
        );

        let results = store.search("proj-a", "").expect("search");
        assert_eq!(results.len(), 1);
        assert!(results[0].favorite);
    }
}
