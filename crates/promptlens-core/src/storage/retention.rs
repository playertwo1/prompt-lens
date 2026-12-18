//! Retenção por categoria, prévia de limpeza seletiva, proteção de favoritos
//! e sessão privada exclusivamente em RAM (W3.2 / C2 · R-W3.2).

use rusqlite::{Connection, params};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Política de retenção com TTL (em milissegundos) por categoria.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RetentionPolicy {
    ttl_by_category_ms: BTreeMap<String, i64>,
    default_ttl_ms: Option<i64>,
}

impl RetentionPolicy {
    /// Cria uma política vazia (sem expiração automática).
    pub fn new() -> Self {
        Self::default()
    }

    /// Define o TTL padrão (em ms) para categorias sem regra específica.
    pub fn with_default_ttl_ms(mut self, ttl_ms: i64) -> Self {
        self.default_ttl_ms = Some(ttl_ms.max(0));
        self
    }

    /// Define o TTL (em ms) para uma categoria específica.
    pub fn with_category_ttl_ms(mut self, category: impl Into<String>, ttl_ms: i64) -> Self {
        self.ttl_by_category_ms
            .insert(category.into(), ttl_ms.max(0));
        self
    }

    /// Retorna o TTL (em ms) aplicável à categoria, ou `None` se não expirar.
    pub fn ttl_for(&self, category: &str) -> Option<i64> {
        self.ttl_by_category_ms
            .get(category)
            .copied()
            .or(self.default_ttl_ms)
    }
}

/// Prévia somente leitura da limpeza seletiva para um projeto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupPreview {
    pub target_project: String,
    pub evaluated_at_ms: i64,
    pub eligible_ids: Vec<i64>,
    pub preserved_favorite_count: usize,
    pub preserved_other_project_count: usize,
    pub preserved_active_count: usize,
}

impl CleanupPreview {
    /// Quantidade de entradas elegíveis para remoção.
    pub fn eligible_count(&self) -> usize {
        self.eligible_ids.len()
    }
}

/// Gerenciador de retenção com relógio injetável para testes determinísticos.
pub struct RetentionManager {
    policy: RetentionPolicy,
    clock_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl RetentionManager {
    /// Cria um gerenciador com a política e o relógio informados.
    pub fn new(
        policy: RetentionPolicy,
        clock_ms: impl Fn() -> i64 + Send + Sync + 'static,
    ) -> Self {
        Self {
            policy,
            clock_ms: Arc::new(clock_ms),
        }
    }

    /// Garante a existência da tabela de entradas de retenção no SQLite.
    pub fn ensure_schema(conn: &Connection) -> rusqlite::Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS retention_entries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_key TEXT NOT NULL,
                category TEXT NOT NULL,
                content TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL,
                is_favorite INTEGER NOT NULL DEFAULT 0
            );",
        )
    }

    /// Calcula a prévia de limpeza sem alterar nenhuma linha no banco.
    pub fn preview_cleanup(
        &self,
        conn: &Connection,
        target_project: &str,
    ) -> rusqlite::Result<CleanupPreview> {
        let now_ms = (self.clock_ms)();
        let mut stmt = conn.prepare(
            "SELECT id, project_key, category, created_at_ms, is_favorite
             FROM retention_entries
             ORDER BY id ASC",
        )?;

        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;

        let mut eligible_ids = Vec::new();
        let mut preserved_favorite_count = 0;
        let mut preserved_other_project_count = 0;
        let mut preserved_active_count = 0;

        for row in rows {
            let (id, project_key, category, created_at_ms, is_favorite) = row?;
            if project_key != target_project {
                preserved_other_project_count += 1;
                continue;
            }
            if is_favorite != 0 {
                preserved_favorite_count += 1;
                continue;
            }
            let expired = self
                .policy
                .ttl_for(&category)
                .is_some_and(|ttl_ms| now_ms.saturating_sub(created_at_ms) >= ttl_ms);
            if expired {
                eligible_ids.push(id);
            } else {
                preserved_active_count += 1;
            }
        }

        Ok(CleanupPreview {
            target_project: target_project.to_string(),
            evaluated_at_ms: now_ms,
            eligible_ids,
            preserved_favorite_count,
            preserved_other_project_count,
            preserved_active_count,
        })
    }

    /// Aplica a limpeza somente se `confirmed == true`.
    /// Quando `confirmed == false`, nenhuma linha é alterada.
    pub fn apply_cleanup(
        &self,
        conn: &mut Connection,
        target_project: &str,
        confirmed: bool,
    ) -> rusqlite::Result<CleanupPreview> {
        let preview = self.preview_cleanup(conn, target_project)?;
        if !confirmed || preview.eligible_ids.is_empty() {
            return Ok(preview);
        }

        let tx = conn.transaction()?;
        {
            let mut del = tx.prepare(
                "DELETE FROM retention_entries
                 WHERE id = ?1 AND project_key = ?2 AND is_favorite = 0",
            )?;
            for id in &preview.eligible_ids {
                del.execute(params![id, target_project])?;
            }
        }
        tx.commit()?;

        Ok(preview)
    }
}

/// Entrada mantida exclusivamente em memória RAM durante uma sessão privada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivateEntry {
    pub id: u64,
    pub category: String,
    pub content: String,
    pub created_at_ms: i64,
}

/// Sessão privada exclusivamente em RAM: nunca grava em SQLite, WAL ou logs,
/// e zera o conteúdo em memória ao ser encerrada (`Drop`).
#[derive(Debug, Default)]
pub struct PrivateRamSession {
    entries: Vec<PrivateEntry>,
    next_id: u64,
}

impl PrivateRamSession {
    /// Inicia uma nova sessão privada em RAM.
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 1,
        }
    }

    /// Adiciona uma entrada exclusivamente em RAM.
    pub fn push(
        &mut self,
        category: impl Into<String>,
        content: impl Into<String>,
        created_at_ms: i64,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push(PrivateEntry {
            id,
            category: category.into(),
            content: content.into(),
            created_at_ms,
        });
        id
    }

    /// Retorna as entradas atualmente em RAM.
    pub fn entries(&self) -> &[PrivateEntry] {
        &self.entries
    }

    /// Zera os buffers em memória e limpa a sessão.
    pub fn clear(&mut self) {
        for entry in &mut self.entries {
            let mut content_bytes = std::mem::take(&mut entry.content).into_bytes();
            content_bytes.fill(0);
            let mut category_bytes = std::mem::take(&mut entry.category).into_bytes();
            category_bytes.fill(0);
            entry.id = 0;
            entry.created_at_ms = 0;
        }
        self.entries.clear();
    }
}

impl Drop for PrivateRamSession {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};
    use tempfile::tempdir;

    fn insert_entry(
        conn: &Connection,
        project_key: &str,
        category: &str,
        content: &str,
        created_at_ms: i64,
        is_favorite: bool,
    ) -> i64 {
        conn.execute(
            "INSERT INTO retention_entries (project_key, category, content, created_at_ms, is_favorite)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![project_key, category, content, created_at_ms, i64::from(is_favorite)],
        )
        .expect("insert entry");
        conn.last_insert_rowid()
    }

    #[test]
    fn c2_retention_removes_expired_keeps_favorite_and_neighbor_project() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        RetentionManager::ensure_schema(&conn).expect("schema");

        let clock = Arc::new(AtomicI64::new(1_000));
        let clock_clone = Arc::clone(&clock);
        let policy = RetentionPolicy::new().with_category_ttl_ms("prompt", 5_000);
        let manager = RetentionManager::new(policy, move || clock_clone.load(Ordering::SeqCst));

        let expired_id = insert_entry(&conn, "proj-a", "prompt", "old", 1_000, false);
        let fav_id = insert_entry(&conn, "proj-a", "prompt", "fav", 1_000, true);
        let neighbor_id = insert_entry(&conn, "proj-b", "prompt", "other", 1_000, false);

        // Antes da validade: nada elegível.
        clock.store(5_999, Ordering::SeqCst);
        let before = manager
            .preview_cleanup(&conn, "proj-a")
            .expect("preview before expiry");
        assert_eq!(before.eligible_count(), 0);
        assert_eq!(before.preserved_favorite_count, 1);
        assert_eq!(before.preserved_other_project_count, 1);
        assert_eq!(before.preserved_active_count, 1);

        // Avança o relógio além da validade.
        clock.store(6_500, Ordering::SeqCst);
        let preview = manager
            .preview_cleanup(&conn, "proj-a")
            .expect("preview after expiry");
        assert_eq!(preview.eligible_ids, vec![expired_id]);
        assert_eq!(preview.preserved_favorite_count, 1);
        assert_eq!(preview.preserved_other_project_count, 1);

        // Aplica limpeza confirmada.
        let applied = manager
            .apply_cleanup(&mut conn, "proj-a", true)
            .expect("apply confirmed");
        assert_eq!(applied.eligible_ids, vec![expired_id]);

        let remaining: Vec<i64> = conn
            .prepare("SELECT id FROM retention_entries ORDER BY id ASC")
            .expect("prepare")
            .query_map([], |r| r.get(0))
            .expect("query")
            .map(|r| r.expect("row"))
            .collect();
        assert_eq!(remaining, vec![fav_id, neighbor_id]);
    }

    #[test]
    fn c2_cancel_cleanup_does_not_alter_rows() {
        let mut conn = Connection::open_in_memory().expect("open in-memory db");
        RetentionManager::ensure_schema(&conn).expect("schema");

        let policy = RetentionPolicy::new().with_category_ttl_ms("prompt", 1_000);
        let manager = RetentionManager::new(policy, || 10_000);

        let id = insert_entry(&conn, "proj-a", "prompt", "expired", 1_000, false);

        let result = manager
            .apply_cleanup(&mut conn, "proj-a", false)
            .expect("cancel cleanup");
        assert_eq!(result.eligible_ids, vec![id]);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM retention_entries", [], |r| r.get(0))
            .expect("count");
        assert_eq!(count, 1);
    }

    #[test]
    fn c2_private_ram_session_never_persists_to_db_or_wal() {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("history.db");
        let wal_path = dir.path().join("history.db-wal");

        {
            let conn = Connection::open(&db_path).expect("open db");
            conn.execute_batch("PRAGMA journal_mode = WAL;")
                .expect("wal mode");
            RetentionManager::ensure_schema(&conn).expect("schema");
            insert_entry(&conn, "proj-a", "prompt", "normal-entry", 1_000, false);
        }

        let marker = "PRIVATE_MARKER_C2_RW32";
        {
            let mut private_session = PrivateRamSession::new();
            private_session.push("prompt", marker, 2_000);
            assert_eq!(private_session.entries().len(), 1);
            assert_eq!(private_session.entries()[0].content, marker);
        }

        let db_bytes = std::fs::read(&db_path).expect("read db");
        assert!(
            !db_bytes
                .windows(marker.len())
                .any(|w| w == marker.as_bytes()),
            "private marker must not appear in sqlite db"
        );

        if wal_path.exists() {
            let wal_bytes = std::fs::read(&wal_path).expect("read wal");
            assert!(
                !wal_bytes
                    .windows(marker.len())
                    .any(|w| w == marker.as_bytes()),
                "private marker must not appear in sqlite wal"
            );
        }
    }
}
