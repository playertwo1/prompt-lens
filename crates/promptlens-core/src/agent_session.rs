//! Shared agent session state, monotonic turn numbering, cancellation, and stale-revision filtering.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// Default maximum number of turns retained per session.
pub const DEFAULT_MAX_TURNS: usize = 200;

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
    pub turns: VecDeque<AgentTurn>,
    next_turn_id: u64,
}

impl AgentSession {
    fn new(id: AgentSessionId, project_id: Option<String>, account_id: String) -> Self {
        Self {
            id,
            project_id,
            account_id,
            revision: 0,
            turns: VecDeque::new(),
            next_turn_id: 1,
        }
    }
}

/// Thread-safe store for [`AgentSession`] instances shared between windows.
#[derive(Debug)]
pub struct AgentSessionStore {
    sessions: Mutex<HashMap<AgentSessionId, AgentSession>>,
    max_turns: usize,
}

impl Default for AgentSessionStore {
    fn default() -> Self {
        Self::with_max_turns(DEFAULT_MAX_TURNS)
    }
}

impl AgentSessionStore {
    /// Creates an empty [`AgentSessionStore`] with [`DEFAULT_MAX_TURNS`] capacity per session.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty [`AgentSessionStore`] retaining at most `max_turns` turns per session.
    ///
    /// Values of `0` are clamped to `1` so active turns can always be recorded.
    pub fn with_max_turns(max_turns: usize) -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            max_turns: max_turns.max(1),
        }
    }

    /// Returns the configured maximum number of turns retained per session.
    pub fn max_turns(&self) -> usize {
        self.max_turns
    }

    /// Opens an existing session or creates a new one if it does not exist yet.
    ///
    /// If a session already exists under `session_id` for a different `project_id`, it is
    /// replaced with a fresh empty session (with an incremented revision) so turns from another
    /// project are never attached silently.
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
        match sessions.entry(session_id.clone()) {
            Entry::Occupied(mut entry) => {
                if entry.get().project_id != project_id {
                    let next_revision = entry.get().revision.saturating_add(1);
                    let mut replacement = AgentSession::new(session_id, project_id, account_id);
                    replacement.revision = next_revision;
                    entry.insert(replacement);
                }
                entry.get().clone()
            }
            Entry::Vacant(entry) => entry
                .insert(AgentSession::new(session_id, project_id, account_id))
                .clone(),
        }
    }

    /// Begins a new monotonically numbered turn and returns `(turn_id, revision)`.
    ///
    /// Automatically evicts the oldest turns when the session reaches `max_turns`.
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

        while session.turns.len() >= self.max_turns {
            session.turns.pop_front();
        }

        session.turns.push_back(AgentTurn {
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

    /// Replaces an active turn's content with `final_content` and marks it
    /// [`TurnState::Completed`] if `revision` matches.
    ///
    /// Returns `false` if the session/turn is missing, the revision is stale, or the turn is
    /// already terminal.
    pub fn complete_turn_with_content(
        &self,
        session_id: &AgentSessionId,
        turn_id: u64,
        revision: u64,
        final_content: impl Into<String>,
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

        turn.content = final_content.into();
        turn.state = TurnState::Completed;
        true
    }

    /// Marks an active turn as [`TurnState::Failed`] if `revision` matches.
    ///
    /// Returns `false` if the session/turn is missing, the revision is stale, or the turn is
    /// already terminal.
    pub fn fail_turn(&self, session_id: &AgentSessionId, turn_id: u64, revision: u64) -> bool {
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

        turn.state = TurnState::Failed;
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

    /// Returns the number of retained turns in the session, or `0` if the session does not exist.
    pub fn turn_count(&self, session_id: &AgentSessionId) -> usize {
        let sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        sessions.get(session_id).map_or(0, |s| s.turns.len())
    }

    /// Returns the ID of the most recent retained turn in the session, if any.
    pub fn last_turn_id(&self, session_id: &AgentSessionId) -> Option<u64> {
        let sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        sessions
            .get(session_id)
            .and_then(|s| s.turns.back().map(|t| t.id))
    }

    /// Borrows the session's turn deque under the store lock for lightweight in-memory reads.
    ///
    /// Callers should keep `f` fast and free of blocking I/O so other readers/writers do not stall.
    pub fn with_turns<R>(
        &self,
        session_id: &AgentSessionId,
        f: impl FnOnce(&VecDeque<AgentTurn>) -> R,
    ) -> Option<R> {
        let sessions = self
            .sessions
            .lock()
            .expect("agent session store mutex poisoned");
        sessions.get(session_id).map(|s| f(&s.turns))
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

    #[test]
    fn open_session_enforces_project_isolation_and_invalidates_stale_revisions() {
        let store = AgentSessionStore::new();
        let session_id = AgentSessionId::new("shared-id");

        store.open_session(session_id.clone(), Some("proj-a".into()), "acct-1");
        let (t1, rev1) = store
            .begin_turn(&session_id, TurnRole::User, "project A prompt")
            .expect("turn 1");
        assert_eq!(t1, 1);

        // Reopening with the same project_id preserves existing turns.
        let same_project = store.open_session(session_id.clone(), Some("proj-a".into()), "acct-1");
        assert_eq!(same_project.turns.len(), 1);
        assert_eq!(same_project.turns[0].content, "project A prompt");

        // Reopening the same session_id with a different project_id must not inherit old turns.
        let other_project = store.open_session(session_id.clone(), Some("proj-b".into()), "acct-2");
        assert_eq!(other_project.project_id.as_deref(), Some("proj-b"));
        assert_eq!(other_project.account_id, "acct-2");
        assert!(other_project.turns.is_empty());
        assert!(other_project.revision > rev1);
        assert_eq!(store.turn_count(&session_id), 0);

        // Starting a turn in project B must reject stale revisions from project A.
        let (t_b1, rev_b1) = store
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("project B turn 1");
        assert_eq!(t_b1, 1);
        assert!(rev_b1 > rev1);
        assert!(!store.append_chunk(&session_id, t_b1, rev1, "leaked-from-a"));
        assert!(store.append_chunk(&session_id, t_b1, rev_b1, "project B reply"));
        assert!(store.complete_turn(&session_id, t_b1, rev_b1));

        // Switching from Some("proj-b") to None also isolates.
        let global_session = store.open_session(session_id.clone(), None, "acct-2");
        assert_eq!(global_session.project_id, None);
        assert!(global_session.turns.is_empty());
    }

    #[test]
    fn bounded_turn_ring_buffer_evicts_oldest_and_keeps_monotonic_ids() {
        let store = AgentSessionStore::with_max_turns(3);
        assert_eq!(store.max_turns(), 3);

        let session_id = AgentSessionId::new("sess-bounded");
        store.open_session(session_id.clone(), Some("proj-a".into()), "acct-1");

        let mut recorded = Vec::new();
        for i in 1..=5 {
            let (turn_id, rev) = store
                .begin_turn(&session_id, TurnRole::User, format!("turn-{i}"))
                .expect("turn should start");
            assert_eq!(turn_id, i as u64);
            assert!(store.complete_turn(&session_id, turn_id, rev));
            recorded.push((turn_id, rev));
        }

        assert_eq!(store.turn_count(&session_id), 3);
        assert_eq!(store.last_turn_id(&session_id), Some(5));

        let ids_and_contents: Vec<(u64, String)> = store
            .with_turns(&session_id, |turns| {
                turns.iter().map(|t| (t.id, t.content.clone())).collect()
            })
            .expect("session exists");
        assert_eq!(
            ids_and_contents,
            vec![
                (3, "turn-3".to_owned()),
                (4, "turn-4".to_owned()),
                (5, "turn-5".to_owned()),
            ]
        );

        // Evicted turns and stale revisions are rejected cleanly.
        let (evicted_id, evicted_rev) = recorded[0];
        assert!(!store.append_chunk(&session_id, evicted_id, evicted_rev, "late"));
        assert!(!store.complete_turn(&session_id, evicted_id, evicted_rev));
        assert_eq!(store.cancel_turn(&session_id, evicted_id), None);

        // Next turn still receives strictly increasing ID 6.
        let (t6, rev6) = store
            .begin_turn(&session_id, TurnRole::Assistant, "turn-6")
            .expect("turn 6");
        assert_eq!(t6, 6);
        assert!(rev6 > recorded[4].1);
        assert_eq!(store.turn_count(&session_id), 3);
        assert_eq!(store.last_turn_id(&session_id), Some(6));
    }

    #[test]
    fn zero_max_turns_is_clamped_to_one() {
        let store = AgentSessionStore::with_max_turns(0);
        assert_eq!(store.max_turns(), 1);
        let session_id = AgentSessionId::new("sess-clamp");
        store.open_session(session_id.clone(), None, "acct-1");
        let (t1, rev1) = store
            .begin_turn(&session_id, TurnRole::User, "only")
            .expect("turn 1");
        assert!(store.complete_turn(&session_id, t1, rev1));
        assert_eq!(store.turn_count(&session_id), 1);
    }

    #[test]
    fn complete_turn_with_content_and_fail_turn_enforce_revision_and_terminal_guards() {
        let store = AgentSessionStore::new();
        let session_id = AgentSessionId::new("sess-lifecycle");
        store.open_session(session_id.clone(), Some("proj-a".into()), "acct-1");

        // Non-streaming or post-reset completion writes final content into an active turn.
        let (t1, rev1) = store
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 1");
        assert!(store.append_chunk(&session_id, t1, rev1, "stale partial"));
        assert!(store.complete_turn_with_content(&session_id, t1, rev1, "final output"));
        // Terminal turn rejects further mutations even with the same revision.
        assert!(!store.append_chunk(&session_id, t1, rev1, "late"));
        assert!(!store.complete_turn_with_content(&session_id, t1, rev1, "overwrite"));
        assert!(!store.fail_turn(&session_id, t1, rev1));

        // Active turn can transition to Failed and then rejects late chunks/completions.
        let (t2, rev2) = store
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 2");
        assert!(store.append_chunk(&session_id, t2, rev2, "partial before error"));
        assert!(!store.fail_turn(&session_id, t2, rev1));
        assert!(store.fail_turn(&session_id, t2, rev2));
        assert!(!store.append_chunk(&session_id, t2, rev2, "after fail"));
        assert!(!store.complete_turn_with_content(&session_id, t2, rev2, "after fail"));
        assert!(!store.fail_turn(&session_id, t2, rev2));

        // Cancelled turn bumps revision and rejects late complete_turn_with_content / fail_turn.
        let (t3, rev3) = store
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 3");
        let rev_after_cancel = store.cancel_turn(&session_id, t3).expect("cancel turn 3");
        assert!(rev_after_cancel > rev3);
        assert!(!store.complete_turn_with_content(&session_id, t3, rev3, "late final"));
        assert!(!store.fail_turn(&session_id, t3, rev3));
        assert!(!store.complete_turn_with_content(
            &session_id,
            t3,
            rev_after_cancel,
            "still terminal"
        ));
        assert!(!store.fail_turn(&session_id, t3, rev_after_cancel));

        let snap = store.snapshot(&session_id).expect("session snapshot");
        assert_eq!(snap.turns.len(), 3);
        assert_eq!(snap.turns[0].state, TurnState::Completed);
        assert_eq!(snap.turns[0].content, "final output");
        assert_eq!(snap.turns[1].state, TurnState::Failed);
        assert_eq!(snap.turns[1].content, "partial before error");
        assert_eq!(snap.turns[2].state, TurnState::Cancelled);
        assert_eq!(snap.turns[2].content, "");
    }
}
