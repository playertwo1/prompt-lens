//! Histórico de sessões de agente em SQLite local, isolado do histórico de melhorias (`history`).
//!
//! Suporta três modos de persistência:
//! - [`AgentHistoryMode::Volatile`]: mantém turnos apenas em memória durante a execução.
//! - [`AgentHistoryMode::PersistentOptIn`]: persiste em SQLite (`agent_sessions` e `agent_turns`)
//!   quando `private_mode == false`.
//! - [`AgentHistoryMode::PrivateBlocked`]: bloqueia qualquer gravação em disco.
//!
//! Todas as consultas e gravações são estritamente isoladas por `project_id`.

use super::{Result, now_ms};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

const AGENT_HISTORY_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS agent_sessions (
    project_id  TEXT NOT NULL,
    session_id  TEXT NOT NULL,
    mode        TEXT NOT NULL,
    created_ms  INTEGER NOT NULL,
    updated_ms  INTEGER NOT NULL,
    PRIMARY KEY (project_id, session_id)
);
CREATE INDEX IF NOT EXISTS agent_sessions_project_updated
    ON agent_sessions(project_id, updated_ms DESC);

CREATE TABLE IF NOT EXISTS agent_turns (
    project_id   TEXT NOT NULL,
    session_id   TEXT NOT NULL,
    turn_number  INTEGER NOT NULL,
    role         TEXT NOT NULL,
    content      TEXT NOT NULL,
    state        TEXT NOT NULL,
    timestamp_ms INTEGER NOT NULL,
    PRIMARY KEY (project_id, session_id, turn_number),
    FOREIGN KEY (project_id, session_id)
        REFERENCES agent_sessions(project_id, session_id)
        ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS agent_turns_session_order
    ON agent_turns(project_id, session_id, turn_number ASC);
";

/// Política de persistência do histórico de uma sessão de agente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentHistoryMode {
    /// Mantém turnos apenas em memória; nunca grava em SQLite.
    Volatile,
    /// Persiste turnos em SQLite quando o modo privado não está ativo.
    PersistentOptIn,
    /// Bloqueia gravação em disco (e não persiste em SQLite).
    PrivateBlocked,
}

impl AgentHistoryMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Volatile => "volatile",
            Self::PersistentOptIn => "persistent_opt_in",
            Self::PrivateBlocked => "private_blocked",
        }
    }

    fn should_persist_to_disk(self, private_mode: bool) -> bool {
        self == Self::PersistentOptIn && !private_mode
    }
}

/// Turno armazenado de uma sessão de agente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAgentTurn {
    pub turn_number: u64,
    pub role: String,
    pub content: String,
    pub state: String,
    pub timestamp_ms: i64,
}

/// Armazenamento isolado de sessões e turnos de agente.
pub struct AgentHistoryStore {
    conn: Mutex<Connection>,
    volatile_turns: Mutex<HashMap<(String, String), Vec<StoredAgentTurn>>>,
}

impl AgentHistoryStore {
    /// Abre (ou cria) o banco SQLite no caminho informado e inicializa as tabelas de agente.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = path.as_ref().parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init_connection(conn)
    }

    /// Abre um banco SQLite em memória (útil para testes e execução efêmera).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init_connection(conn)
    }

    fn init_connection(conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;",
        )?;
        conn.execute_batch(AGENT_HISTORY_SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
            volatile_turns: Mutex::new(HashMap::new()),
        })
    }

    /// Registra um turno para `(project_id, session_id)`.
    ///
    /// Só grava no SQLite quando `mode == AgentHistoryMode::PersistentOptIn && !private_mode`.
    /// Em `Volatile` (sem modo privado), mantém apenas em memória.
    /// Em `PrivateBlocked` ou `private_mode == true`, bloqueia a gravação em disco.
    pub fn record_turn(
        &self,
        project_id: &str,
        session_id: &str,
        mode: AgentHistoryMode,
        private_mode: bool,
        turn: StoredAgentTurn,
    ) -> Result<()> {
        if mode.should_persist_to_disk(private_mode) {
            let conn = self
                .conn
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = now_ms();
            conn.execute(
                "INSERT INTO agent_sessions (project_id, session_id, mode, created_ms, updated_ms)
                 VALUES (?1, ?2, ?3, ?4, ?4)
                 ON CONFLICT(project_id, session_id) DO UPDATE SET
                     mode = excluded.mode,
                     updated_ms = excluded.updated_ms",
                params![project_id, session_id, mode.as_str(), now],
            )?;
            let turn_number_i64 = i64::try_from(turn.turn_number).unwrap_or(i64::MAX);
            conn.execute(
                "INSERT INTO agent_turns (
                     project_id, session_id, turn_number, role, content, state, timestamp_ms
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(project_id, session_id, turn_number) DO UPDATE SET
                     role = excluded.role,
                     content = excluded.content,
                     state = excluded.state,
                     timestamp_ms = excluded.timestamp_ms",
                params![
                    project_id,
                    session_id,
                    turn_number_i64,
                    turn.role,
                    turn.content,
                    turn.state,
                    turn.timestamp_ms
                ],
            )?;
            return Ok(());
        }

        if mode == AgentHistoryMode::Volatile && !private_mode {
            let mut volatile = self
                .volatile_turns
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = volatile
                .entry((project_id.to_string(), session_id.to_string()))
                .or_default();
            if let Some(existing) = entry.iter_mut().find(|t| t.turn_number == turn.turn_number) {
                *existing = turn;
            } else {
                entry.push(turn);
                entry.sort_by_key(|t| t.turn_number);
            }
        }

        Ok(())
    }

    /// Carrega os turnos de uma sessão pertencente estritamente a `project_id`.
    pub fn load_session_turns(
        &self,
        project_id: &str,
        session_id: &str,
    ) -> Result<Vec<StoredAgentTurn>> {
        let mut turns = {
            let conn = self
                .conn
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut stmt = conn.prepare(
                "SELECT turn_number, role, content, state, timestamp_ms
                 FROM agent_turns
                 WHERE project_id = ?1 AND session_id = ?2
                 ORDER BY turn_number ASC",
            )?;
            let rows = stmt.query_map(params![project_id, session_id], |row| {
                let turn_number_i64: i64 = row.get(0)?;
                Ok(StoredAgentTurn {
                    turn_number: u64::try_from(turn_number_i64).unwrap_or(0),
                    role: row.get(1)?,
                    content: row.get(2)?,
                    state: row.get(3)?,
                    timestamp_ms: row.get(4)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };

        if turns.is_empty() {
            let volatile = self
                .volatile_turns
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(mem_turns) = volatile.get(&(project_id.to_string(), session_id.to_string()))
            {
                turns.extend(mem_turns.iter().cloned());
            }
        }

        Ok(turns)
    }

    /// Lista os IDs de sessão persistidos para `project_id` (mais recentes primeiro).
    pub fn list_persisted_sessions(&self, project_id: &str) -> Result<Vec<String>> {
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stmt = conn.prepare(
            "SELECT session_id
             FROM agent_sessions
             WHERE project_id = ?1
             ORDER BY updated_ms DESC, session_id ASC",
        )?;
        let rows = stmt.query_map(params![project_id], |row| row.get(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Remove todas as sessões e turnos associados a `project_id`.
    pub fn clear_project_history(&self, project_id: &str) -> Result<()> {
        {
            let conn = self
                .conn
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            conn.execute(
                "DELETE FROM agent_sessions WHERE project_id = ?1",
                params![project_id],
            )?;
        }
        let mut volatile = self
            .volatile_turns
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        volatile.retain(|(proj, _), _| proj != project_id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDb {
        dir: PathBuf,
        db_path: PathBuf,
    }

    impl TempDb {
        fn new(name: &str) -> Self {
            let unique = format!(
                "promptlens-agent-history-{name}-{}-{}",
                std::process::id(),
                now_ms()
            );
            let dir = std::env::temp_dir().join(unique);
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            let db_path = dir.join("agent_history.db");
            Self { dir, db_path }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn sample_turn(turn_number: u64, role: &str, content: &str) -> StoredAgentTurn {
        StoredAgentTurn {
            turn_number,
            role: role.to_string(),
            content: content.to_string(),
            state: "completed".to_string(),
            timestamp_ms: 1_700_000_000_000 + i64::try_from(turn_number).unwrap_or(0),
        }
    }

    #[test]
    fn c2_rw1_2_volatile_vs_persistent_opt_in_and_project_isolation() {
        let temp = TempDb::new("c2");

        {
            let store = AgentHistoryStore::open(&temp.db_path).expect("open store");

            // Sessão 1: volátil (fica só em memória, nunca vai para o SQLite).
            store
                .record_turn(
                    "proj_a",
                    "sess_volatile",
                    AgentHistoryMode::Volatile,
                    false,
                    sample_turn(1, "user", "volátil não deve sobreviver ao reinício"),
                )
                .expect("record volatile");
            assert_eq!(
                store
                    .load_session_turns("proj_a", "sess_volatile")
                    .expect("load volatile in-memory")
                    .len(),
                1
            );

            // Sessão 2: persistente opt-in com modo privado desligado (grava no SQLite).
            store
                .record_turn(
                    "proj_a",
                    "sess_persistent",
                    AgentHistoryMode::PersistentOptIn,
                    false,
                    sample_turn(1, "user", "pergunta persistente"),
                )
                .expect("record persistent turn 1");
            store
                .record_turn(
                    "proj_a",
                    "sess_persistent",
                    AgentHistoryMode::PersistentOptIn,
                    false,
                    sample_turn(2, "assistant", "resposta persistente"),
                )
                .expect("record persistent turn 2");
        }

        // Simula reinício reabrindo o mesmo arquivo SQLite.
        let reopened = AgentHistoryStore::open(&temp.db_path).expect("reopen store");

        let volatile_after_restart = reopened
            .load_session_turns("proj_a", "sess_volatile")
            .expect("load volatile after restart");
        assert!(
            volatile_after_restart.is_empty(),
            "sessão volátil não pode retornar após reinício"
        );

        let persistent_after_restart = reopened
            .load_session_turns("proj_a", "sess_persistent")
            .expect("load persistent after restart");
        assert_eq!(persistent_after_restart.len(), 2);
        assert_eq!(persistent_after_restart[0].content, "pergunta persistente");
        assert_eq!(persistent_after_restart[1].content, "resposta persistente");

        // Isolamento estrito por project_id: proj_b lê zero turnos de proj_a.
        let other_project_turns = reopened
            .load_session_turns("proj_b", "sess_persistent")
            .expect("load other project turns");
        assert!(other_project_turns.is_empty());
        assert!(
            reopened
                .list_persisted_sessions("proj_b")
                .expect("list proj_b sessions")
                .is_empty()
        );
    }

    #[test]
    fn private_mode_and_private_blocked_never_write_to_sqlite() {
        let temp = TempDb::new("private-block");

        {
            let store = AgentHistoryStore::open(&temp.db_path).expect("open store");
            store
                .record_turn(
                    "proj_a",
                    "sess_private_flag",
                    AgentHistoryMode::PersistentOptIn,
                    true,
                    sample_turn(1, "user", "segredo privado"),
                )
                .expect("record with private_mode=true");
            store
                .record_turn(
                    "proj_a",
                    "sess_private_mode",
                    AgentHistoryMode::PrivateBlocked,
                    false,
                    sample_turn(1, "user", "bloqueado"),
                )
                .expect("record with PrivateBlocked");
        }

        let reopened = AgentHistoryStore::open(&temp.db_path).expect("reopen store");
        assert!(
            reopened
                .load_session_turns("proj_a", "sess_private_flag")
                .expect("load private_flag")
                .is_empty()
        );
        assert!(
            reopened
                .load_session_turns("proj_a", "sess_private_mode")
                .expect("load private_mode")
                .is_empty()
        );
    }
}
