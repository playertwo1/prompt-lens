//! Shared agent session state, monotonic turn numbering, cancellation, and stale-revision filtering.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// Default maximum number of turns retained per session.
pub const DEFAULT_MAX_TURNS: usize = 200;

/// Default maximum number of sessions retained in memory across projects.
pub const DEFAULT_MAX_SESSIONS: usize = 32;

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

    fn has_active_turn(&self) -> bool {
        self.turns.iter().any(|turn| turn.state.is_active())
    }
}

#[derive(Debug)]
struct SessionEntry {
    session: AgentSession,
    last_accessed: u64,
}

#[derive(Debug, Default)]
struct SessionStoreInner {
    sessions: HashMap<AgentSessionId, SessionEntry>,
    next_access_seq: u64,
}

impl SessionStoreInner {
    fn next_seq(&mut self) -> u64 {
        self.next_access_seq += 1;
        self.next_access_seq
    }

    fn evict_inactive_until(&mut self, target_len: usize, keep: Option<&AgentSessionId>) {
        while self.sessions.len() > target_len {
            let victim = self
                .sessions
                .iter()
                .filter(|(id, entry)| {
                    keep.is_none_or(|protected| *id != protected)
                        && !entry.session.has_active_turn()
                })
                .min_by_key(|(_, entry)| entry.last_accessed)
                .map(|(id, _)| id.clone());
            let Some(victim_id) = victim else {
                break;
            };
            self.sessions.remove(&victim_id);
        }
    }
}

/// Thread-safe store for [`AgentSession`] instances shared between windows.
#[derive(Debug)]
pub struct AgentSessionStore {
    inner: Mutex<SessionStoreInner>,
    max_sessions: usize,
    max_turns: usize,
}

impl Default for AgentSessionStore {
    fn default() -> Self {
        Self::with_limits(DEFAULT_MAX_SESSIONS, DEFAULT_MAX_TURNS)
    }
}

impl AgentSessionStore {
    /// Creates an empty [`AgentSessionStore`] with [`DEFAULT_MAX_SESSIONS`] and
    /// [`DEFAULT_MAX_TURNS`] capacity limits.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an empty [`AgentSessionStore`] retaining at most `max_turns` turns per session
    /// and [`DEFAULT_MAX_SESSIONS`] sessions in memory.
    ///
    /// Values of `0` are clamped to `1` so active turns can always be recorded.
    pub fn with_max_turns(max_turns: usize) -> Self {
        Self::with_limits(DEFAULT_MAX_SESSIONS, max_turns)
    }

    /// Creates an empty [`AgentSessionStore`] retaining at most `max_sessions` sessions and
    /// `max_turns` turns per session.
    ///
    /// Values of `0` are clamped to `1` so at least one session and active turn can be recorded.
    pub fn with_limits(max_sessions: usize, max_turns: usize) -> Self {
        Self {
            inner: Mutex::new(SessionStoreInner::default()),
            max_sessions: max_sessions.max(1),
            max_turns: max_turns.max(1),
        }
    }

    /// Returns the configured maximum number of sessions retained in memory.
    pub fn max_sessions(&self) -> usize {
        self.max_sessions
    }

    /// Returns the configured maximum number of turns retained per session.
    pub fn max_turns(&self) -> usize {
        self.max_turns
    }

    /// Returns the number of sessions currently retained in memory.
    pub fn session_count(&self) -> usize {
        let inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        inner.sessions.len()
    }

    /// Explicitly removes a session from the store, returning it if it existed.
    pub fn remove_session(&self, session_id: &AgentSessionId) -> Option<AgentSession> {
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        inner.sessions.remove(session_id).map(|entry| entry.session)
    }

    /// Opens an existing session or creates a new one if it does not exist yet.
    ///
    /// If a session already exists under `session_id` for a different `project_id`, it is
    /// replaced with a fresh empty session (with an incremented revision) so turns from another
    /// project are never attached silently.
    ///
    /// When inserting a new session at `max_sessions` capacity, the least-recently-used inactive
    /// session (with no `Pending` or `Streaming` turn) is evicted. Sessions with active turns are
    /// kept intact rather than evicted mid-stream.
    pub fn open_session(
        &self,
        session_id: AgentSessionId,
        project_id: Option<String>,
        account_id: impl Into<String>,
    ) -> AgentSession {
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        let account_id = account_id.into();
        let seq = inner.next_seq();
        let is_new = !inner.sessions.contains_key(&session_id);
        if is_new {
            inner.evict_inactive_until(self.max_sessions - 1, None);
        }

        let snapshot = match inner.sessions.entry(session_id.clone()) {
            Entry::Occupied(mut entry) => {
                if entry.get().session.project_id != project_id {
                    let next_revision = entry.get().session.revision.saturating_add(1);
                    let mut replacement =
                        AgentSession::new(session_id.clone(), project_id, account_id);
                    replacement.revision = next_revision;
                    entry.insert(SessionEntry {
                        session: replacement,
                        last_accessed: seq,
                    });
                } else {
                    entry.get_mut().last_accessed = seq;
                }
                entry.get().session.clone()
            }
            Entry::Vacant(entry) => entry
                .insert(SessionEntry {
                    session: AgentSession::new(session_id.clone(), project_id, account_id),
                    last_accessed: seq,
                })
                .session
                .clone(),
        };

        if !is_new && inner.sessions.len() > self.max_sessions {
            inner.evict_inactive_until(self.max_sessions, Some(&session_id));
        }
        snapshot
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
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        let seq = inner.next_seq();
        let entry = inner.sessions.get_mut(session_id)?;
        entry.last_accessed = seq;
        let session = &mut entry.session;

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
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        let Some(entry) = inner.sessions.get_mut(session_id) else {
            return false;
        };
        let session = &mut entry.session;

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

    /// Clears an active turn's accumulated content and resets its state back to
    /// [`TurnState::Pending`] if `revision` matches, preserving `turn_id` and `revision`.
    ///
    /// Used when a provider fallback emits a stream reset so partial output from an aborted
    /// attempt is discarded while the existing turn handle stays valid for the retry.
    pub fn reset_turn_content(
        &self,
        session_id: &AgentSessionId,
        turn_id: u64,
        revision: u64,
    ) -> bool {
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        let Some(entry) = inner.sessions.get_mut(session_id) else {
            return false;
        };
        let session = &mut entry.session;

        if session.revision != revision {
            return false;
        }

        let Some(turn) = session.turns.iter_mut().find(|t| t.id == turn_id) else {
            return false;
        };

        if !turn.state.is_active() || turn.revision != revision {
            return false;
        }

        turn.content.clear();
        turn.state = TurnState::Pending;
        true
    }

    /// Marks an active turn as [`TurnState::Completed`] if `revision` matches.
    ///
    /// Returns `false` if the session/turn is missing, the revision is stale, or the turn is
    /// already terminal.
    pub fn complete_turn(&self, session_id: &AgentSessionId, turn_id: u64, revision: u64) -> bool {
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        let Some(entry) = inner.sessions.get_mut(session_id) else {
            return false;
        };
        let session = &mut entry.session;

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
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        let Some(entry) = inner.sessions.get_mut(session_id) else {
            return false;
        };
        let session = &mut entry.session;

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
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        let Some(entry) = inner.sessions.get_mut(session_id) else {
            return false;
        };
        let session = &mut entry.session;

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
        let mut inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        let session = &mut inner.sessions.get_mut(session_id)?.session;
        let turn = session.turns.iter_mut().find(|t| t.id == turn_id)?;

        if turn.state.is_active() {
            turn.state = TurnState::Cancelled;
        }
        session.revision += 1;
        Some(session.revision)
    }

    /// Returns the number of retained turns in the session, or `0` if the session does not exist.
    pub fn turn_count(&self, session_id: &AgentSessionId) -> usize {
        let inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        inner
            .sessions
            .get(session_id)
            .map_or(0, |e| e.session.turns.len())
    }

    /// Returns the ID of the most recent retained turn in the session, if any.
    pub fn last_turn_id(&self, session_id: &AgentSessionId) -> Option<u64> {
        let inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        inner
            .sessions
            .get(session_id)
            .and_then(|e| e.session.turns.back().map(|t| t.id))
    }

    /// Borrows the session's turn deque under the store lock for lightweight in-memory reads.
    ///
    /// Callers should keep `f` fast and free of blocking I/O so other readers/writers do not stall.
    pub fn with_turns<R>(
        &self,
        session_id: &AgentSessionId,
        f: impl FnOnce(&VecDeque<AgentTurn>) -> R,
    ) -> Option<R> {
        let inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        inner.sessions.get(session_id).map(|e| f(&e.session.turns))
    }

    /// Returns a point-in-time snapshot of the session, if it exists.
    pub fn snapshot(&self, session_id: &AgentSessionId) -> Option<AgentSession> {
        let inner = self
            .inner
            .lock()
            .expect("agent session store mutex poisoned");
        inner.sessions.get(session_id).map(|e| e.session.clone())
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

    #[test]
    fn reset_turn_content_clears_active_turn_and_rejects_stale_or_terminal_turns() {
        let store = AgentSessionStore::new();
        let session_id = AgentSessionId::new("sess-reset");
        store.open_session(session_id.clone(), Some("proj-a".into()), "acct-1");

        // Active streaming turn clears content, returns to Pending, and keeps turn_id/revision.
        let (t1, rev1) = store
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 1");
        assert!(store.append_chunk(&session_id, t1, rev1, "aborted attempt"));
        assert!(store.reset_turn_content(&session_id, t1, rev1));

        let snap = store.snapshot(&session_id).expect("session snapshot");
        assert_eq!(snap.revision, rev1);
        assert_eq!(snap.turns[0].id, t1);
        assert_eq!(snap.turns[0].revision, rev1);
        assert_eq!(snap.turns[0].state, TurnState::Pending);
        assert_eq!(snap.turns[0].content, "");

        // The preserved handle continues accepting retry chunks and completion.
        assert!(store.append_chunk(&session_id, t1, rev1, "retry output"));
        assert!(store.complete_turn(&session_id, t1, rev1));

        // Terminal Completed turn rejects reset_turn_content.
        assert!(!store.reset_turn_content(&session_id, t1, rev1));

        // Stale revision and missing session/turn are rejected.
        let (t2, rev2) = store
            .begin_turn(&session_id, TurnRole::Assistant, "initial")
            .expect("turn 2");
        assert!(!store.reset_turn_content(&session_id, t2, rev1));
        assert!(!store.reset_turn_content(&session_id, 999, rev2));
        assert!(!store.reset_turn_content(&AgentSessionId::new("missing"), t2, rev2));

        // Resetting a Pending turn clears its initial content and keeps it Pending.
        assert!(store.reset_turn_content(&session_id, t2, rev2));
        assert!(store.fail_turn(&session_id, t2, rev2));
        assert!(!store.reset_turn_content(&session_id, t2, rev2));

        // Terminal Cancelled turn rejects reset_turn_content with old and new revisions.
        let (t3, rev3) = store
            .begin_turn(&session_id, TurnRole::Assistant, "")
            .expect("turn 3");
        assert!(store.append_chunk(&session_id, t3, rev3, "partial"));
        let rev_after_cancel = store.cancel_turn(&session_id, t3).expect("cancel turn 3");
        assert!(!store.reset_turn_content(&session_id, t3, rev3));
        assert!(!store.reset_turn_content(&session_id, t3, rev_after_cancel));

        let final_snap = store.snapshot(&session_id).expect("final snapshot");
        assert_eq!(final_snap.turns[0].content, "retry output");
        assert_eq!(final_snap.turns[1].state, TurnState::Failed);
        assert_eq!(final_snap.turns[1].content, "");
        assert_eq!(final_snap.turns[2].state, TurnState::Cancelled);
        assert_eq!(final_snap.turns[2].content, "partial");
    }

    #[test]
    fn remove_session_and_zero_max_sessions_clamp_work() {
        let store = AgentSessionStore::with_limits(0, 0);
        assert_eq!(store.max_sessions(), 1);
        assert_eq!(store.max_turns(), 1);
        assert_eq!(store.session_count(), 0);

        let s1 = AgentSessionId::new("sess-1");
        store.open_session(s1.clone(), Some("proj-1".into()), "acct-1");
        assert_eq!(store.session_count(), 1);

        let removed = store.remove_session(&s1).expect("s1 should be removed");
        assert_eq!(removed.id, s1);
        assert_eq!(store.session_count(), 0);
        assert!(store.snapshot(&s1).is_none());
        assert!(store.remove_session(&s1).is_none());
    }

    #[test]
    fn lru_session_eviction_respects_recency_and_protects_active_turns() {
        let store = AgentSessionStore::with_limits(2, 10);
        assert_eq!(store.max_sessions(), 2);

        let s1 = AgentSessionId::new("project:p1");
        let s2 = AgentSessionId::new("project:p2");
        let s3 = AgentSessionId::new("project:p3");
        let s4 = AgentSessionId::new("project:p4");

        store.open_session(s1.clone(), Some("p1".into()), "acct");
        store.open_session(s2.clone(), Some("p2".into()), "acct");
        assert_eq!(store.session_count(), 2);

        // Touch s1 via open_session so s2 becomes least-recently-used.
        store.open_session(s1.clone(), Some("p1".into()), "acct");
        store.open_session(s3.clone(), Some("p3".into()), "acct");
        assert_eq!(store.session_count(), 2);
        assert!(store.snapshot(&s1).is_some());
        assert!(store.snapshot(&s2).is_none());
        assert!(store.snapshot(&s3).is_some());

        // Touch s1 via begin_turn (and complete it) so s3 becomes least-recently-used.
        let (t1, rev1) = store
            .begin_turn(&s1, TurnRole::User, "hello")
            .expect("turn on s1");
        assert!(store.complete_turn(&s1, t1, rev1));
        store.open_session(s4.clone(), Some("p4".into()), "acct");
        assert_eq!(store.session_count(), 2);
        assert!(store.snapshot(&s1).is_some());
        assert!(store.snapshot(&s3).is_none());
        assert!(store.snapshot(&s4).is_some());

        // Keep an active turn on s1; opening a new session must evict inactive s4 instead.
        let (active_s1, rev_s1) = store
            .begin_turn(&s1, TurnRole::Assistant, "")
            .expect("active turn on s1");
        assert!(store.append_chunk(&s1, active_s1, rev_s1, "streaming"));
        // Reopen s4 so s4 is more recent than s1, yet s1 is active so s4 must be evicted.
        store.open_session(s4.clone(), Some("p4".into()), "acct");
        store.open_session(s2.clone(), Some("p2".into()), "acct");
        assert_eq!(store.session_count(), 2);
        assert!(store.snapshot(&s1).is_some());
        assert!(store.snapshot(&s2).is_some());
        assert!(store.snapshot(&s4).is_none());

        // If every retained session has an active turn, do not evict any in-flight stream.
        let (active_s2, rev_s2) = store
            .begin_turn(&s2, TurnRole::Assistant, "")
            .expect("active turn on s2");
        store.open_session(s3.clone(), Some("p3".into()), "acct");
        assert_eq!(store.session_count(), 3);
        assert!(store.snapshot(&s1).is_some());
        assert!(store.snapshot(&s2).is_some());
        assert!(store.snapshot(&s3).is_some());

        // Once active turns finish, the next open_session trims back down to max_sessions.
        assert!(store.complete_turn(&s1, active_s1, rev_s1));
        assert!(store.complete_turn(&s2, active_s2, rev_s2));
        store.open_session(s4.clone(), Some("p4".into()), "acct");
        assert_eq!(store.session_count(), 2);
        assert!(store.snapshot(&s1).is_none());
        assert!(store.snapshot(&s2).is_none());
        assert!(store.snapshot(&s3).is_some());
        assert!(store.snapshot(&s4).is_some());
    }
}
