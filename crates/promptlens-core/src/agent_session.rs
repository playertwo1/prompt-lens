//! Shared agent session state, monotonic turn numbering, cancellation, and stale-revision filtering.

use std::collections::HashMap;
use std::sync::Mutex;

/// Unique identifier for a shared agent session across windows.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AgentSessionId(pub String);

impl AgentSessionId {
    /// Creates a new [`AgentSessionId`] from any string-like value.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Returns the underlying string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for AgentSessionId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for AgentSessionId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

/// Role of a participant in an agent turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnRole {
    User,
    Assistant,
    System,
}

/// Lifecycle state of an [`AgentTurn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnState {
    Pending,
    Streaming,
    Completed,
    Cancelled,
    Failed,
    Uncertain,
}

impl TurnState {
    /// Returns `true` if the turn can still accept streaming chunks or transitions.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Streaming)
    }

    /// Returns `true` if the turn has reached a terminal state.
    pub fn is_terminal(self) -> bool {
        !self.is_active()
    }
}

/// A single numbered turn within an [`AgentSession`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentTurn {
    pub id: u64,
    pub role: TurnRole,
    pub content: String,
    pub state: TurnState,
    pub revision: u64,
}

/// Shared session state synchronized across windows (e.g. Floating and Workbench).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentSession {
    pub id: AgentSessionId,
    pub project_id: Option<String>,
    pub account_id: String,
    pub revision: u64,
    pub turns: Vec<AgentTurn>,
    next_turn_id: u64,
}

impl AgentSession {
    fn new(id: AgentSessionId, project_id: Option<String>, account_id: String) -> Self {
        Self {
            id,
            project_id,
            account_id,
            revision: 0,
            turns: Vec::new(),
            next_turn_id: 1,
        }
    }
}

/// Thread-safe store for [`AgentSession`] instances shared between windows.
#[derive(Debug, Default)]
pub struct AgentSessionStore {
    sessions: Mutex<HashMap<AgentSessionId, AgentSession>>,
}

impl AgentSessionStore {
    /// Creates an empty [`AgentSessionStore`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens an existing session or creates a new one if it does not exist yet.
    pub fn open_session(
        &self,
        session_id: AgentSessionId,
        project_id: Option<String>,
        account_id: impl Into<String>,
    ) -> AgentSession {
        let mut sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        let account_id = account_id.into();
        sessions
            .entry(session_id.clone())
            .or_insert_with(|| AgentSession::new(session_id, project_id, account_id))
            .clone()
    }

    /// Begins a new monotonically numbered turn and returns `(turn_id, revision)`.
    ///
    /// Returns `None` if the session does not exist.
    pub fn begin_turn(
        &self,
        session_id: &AgentSessionId,
        role: TurnRole,
        initial_content: impl Into<String>,
    ) -> Option<(u64, u64)> {
        let mut sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        let session = sessions.get_mut(session_id)?;

        let turn_id = session.next_turn_id;
        session.next_turn_id += 1;
        session.revision += 1;
        let revision = session.revision;

        session.turns.push(AgentTurn {
            id: turn_id,
            role,
            content: initial_content.into(),
            state: TurnState::Pending,
            revision,
        });

        Some((turn_id, revision))
    }

    /// Appends a streaming chunk to an active turn if `revision` matches the session's current
    /// revision.
    ///
    /// Events carrying an older revision or targeting a cancelled/terminal turn are discarded and
    /// return `false`.
    pub fn append_chunk(
        &self,
        session_id: &AgentSessionId,
        turn_id: u64,
        revision: u64,
        chunk: &str,
    ) -> bool {
        let mut sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        let Some(session) = sessions.get_mut(session_id) else {
            return false;
        };

        if session.revision != revision {
            return false;
        }

        let Some(turn) = session.turns.iter_mut().find(|t| t.id == turn_id) else {
            return false;
        };

        if !turn.state.is_active() || turn.revision != revision {
            return false;
        }

        turn.state = TurnState::Streaming;
        turn.content.push_str(chunk);
        true
    }

    /// Marks an active turn as [`TurnState::Completed`] if `revision` matches.
    ///
    /// Returns `false` if the session/turn is missing, the revision is stale, or the turn is
    /// already terminal.
    pub fn complete_turn(&self, session_id: &AgentSessionId, turn_id: u64, revision: u64) -> bool {
        let mut sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        let Some(session) = sessions.get_mut(session_id) else {
            return false;
        };

        if session.revision != revision {
            return false;
        }

        let Some(turn) = session.turns.iter_mut().find(|t| t.id == turn_id) else {
            return false;
        };

        if !turn.state.is_active() || turn.revision != revision {
            return false;
        }

        turn.state = TurnState::Completed;
        true
    }

    /// Cancels an active turn and increments the session revision so late responses are discarded.
    ///
    /// Returns the new session revision, or `None` if the session or turn does not exist.
    pub fn cancel_turn(&self, session_id: &AgentSessionId, turn_id: u64) -> Option<u64> {
        let mut sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        let session = sessions.get_mut(session_id)?;
        let turn = session.turns.iter_mut().find(|t| t.id == turn_id)?;

        if turn.state.is_active() {
            turn.state = TurnState::Cancelled;
        }
        session.revision += 1;
        Some(session.revision)
    }

    /// Returns a point-in-time snapshot of the session, if it exists.
    pub fn snapshot(&self, session_id: &AgentSessionId) -> Option<AgentSession> {
        let sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        sessions.get(session_id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn c1_rw1_1_alternating_windows_cancel_third_turn_discards_late_response() {
        let store = Arc::new(AgentSessionStore::new());
        let floating_view = Arc::clone(&store);
        let workbench_view = Arc::clone(&store);

        let session_id = AgentSessionId::new("sess-w1-1");
        floating_view.open_session(session_id.clone(), Some("proj-alpha".into()), "acct-1");

        // Turn 1 from Floating window.
        let (t1, rev1) = floating_view
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 1 should start");
        assert_eq!(t1, 1);
        assert!(floating_view.append_chunk(&session_id, t1, rev1, "first "));
        assert!(floating_view.append_chunk(&session_id, t1, rev1, "response"));
        assert!(floating_view.complete_turn(&session_id, t1, rev1));

        // Turn 2 from Workbench window.
        let (t2, rev2) = workbench_view
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 2 should start");
        assert_eq!(t2, 2);
        assert!(workbench_view.append_chunk(&session_id, t2, rev2, "second response"));
        assert!(workbench_view.complete_turn(&session_id, t2, rev2));

        // Turn 3 from Floating window, then cancelled before completion.
        let (t3, rev3) = floating_view
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 3 should start");
        assert_eq!(t3, 3);
        assert!(floating_view.append_chunk(&session_id, t3, rev3, "partial "));

        let rev_after_cancel = workbench_view
            .cancel_turn(&session_id, t3)
            .expect("turn 3 should cancel");
        assert!(rev_after_cancel > rev3);

        // Inject late response chunks and completion using the stale revision `rev3`.
        assert!(!floating_view.append_chunk(&session_id, t3, rev3, "late-chunk"));
        assert!(!floating_view.complete_turn(&session_id, t3, rev3));

        let snap = store.snapshot(&session_id).expect("session must exist");
        assert_eq!(snap.turns.len(), 3);

        let completed: Vec<&AgentTurn> = snap
            .turns
            .iter()
            .filter(|t| t.state == TurnState::Completed)
            .collect();
        assert_eq!(completed.len(), 2);
        assert_eq!(completed[0].content, "first response");
        assert_eq!(completed[1].content, "second response");

        assert_eq!(snap.turns[2].state, TurnState::Cancelled);
        assert_eq!(snap.turns[2].content, "partial ");
    }

    #[test]
    fn stale_revision_and_terminal_turns_are_rejected() {
        let store = AgentSessionStore::new();
        let session_id = AgentSessionId::new("sess-stale");
        store.open_session(session_id.clone(), None, "acct-2");

        let (t1, rev1) = store
            .begin_turn(&session_id, TurnRole::User, "hi")
            .expect("turn 1");
        assert!(store.complete_turn(&session_id, t1, rev1));

        // Appending to a completed turn is rejected.
        assert!(!store.append_chunk(&session_id, t1, rev1, "extra"));

        // Starting turn 2 advances revision, so rev1 is stale.
        let (t2, rev2) = store
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 2");
        assert_ne!(rev1, rev2);
        assert!(!store.append_chunk(&session_id, t2, rev1, "wrong-rev"));
        assert!(store.append_chunk(&session_id, t2, rev2, "ok"));
    }
}
