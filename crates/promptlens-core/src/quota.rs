//! Quota tracking, atomic per-window reservation, and local selection simulation.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Origin of a quota observation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuotaSource {
    /// Reported directly by the provider's official quota endpoint or headers.
    Official,
    /// Estimated locally from recent usage.
    LocalEstimate,
    /// No reliable quota observation is available.
    Unknown,
}

/// Quota state for a single account and rate-limit window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaWindow {
    /// Identifier of the quota window (e.g. `"5h"`, `"daily"`, `"rpm"`).
    pub window_id: String,
    /// Remaining units available in this window, or `None` if unknown.
    pub available: Option<u64>,
    /// Total window capacity, if known.
    pub limit: Option<u64>,
    /// Minimum units that must remain unreserved after a reservation.
    pub reserve_floor: u64,
    /// Unix timestamp in milliseconds when this window resets, if known.
    pub resets_at_ms: Option<u64>,
    /// Unix timestamp in milliseconds when this state was observed or updated.
    pub observed_at_ms: u64,
    /// Origin of the quota data.
    pub source: QuotaSource,
}

/// Token representing an active atomic reservation against a [`QuotaWindow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservationToken {
    /// Account that owns the reserved window.
    pub account_id: String,
    /// Window identifier where units were reserved.
    pub window_id: String,
    /// Number of units reserved.
    pub amount: u64,
    /// Timestamp in milliseconds when the reservation was granted.
    pub reserved_at_ms: u64,
}

/// Errors returned by [`QuotaTracker::try_reserve`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReserveError {
    /// Reserving `cost` would drop `available` below `reserve_floor`.
    BelowReserve,
    /// The window's available balance is `None` (unknown).
    UnknownBalance,
    /// No window was registered for `(account_id, window_id)`.
    WindowNotFound,
}

impl fmt::Display for ReserveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BelowReserve => write!(f, "reservation would breach reserve floor"),
            Self::UnknownBalance => write!(f, "quota balance is unknown"),
            Self::WindowNotFound => write!(f, "quota window not found"),
        }
    }
}

impl std::error::Error for ReserveError {}

/// Local evaluation status for a single candidate window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaStatus {
    /// Candidate can accommodate `cost` while respecting `reserve_floor`.
    Available {
        remaining_after: u64,
        source: QuotaSource,
    },
    /// Candidate has a known balance, but `cost` would breach `reserve_floor`.
    BelowReserve {
        available: u64,
        reserve_floor: u64,
        source: QuotaSource,
    },
    /// Candidate balance is `None` and must be treated as unknown.
    Unknown { source: QuotaSource },
    /// No window is registered for this candidate.
    NotFound,
}

/// Simulation result for a single `(account_id, window_id)` candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateEvaluation {
    /// Account identifier.
    pub account_id: String,
    /// Window identifier.
    pub window_id: String,
    /// Local quota status for the requested cost.
    pub status: QuotaStatus,
    /// Whether this candidate is eligible for selection.
    pub eligible: bool,
}

/// Outcome of [`QuotaTracker::simulate_selection`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulationResult {
    /// First eligible `(account_id, window_id)` pair, if any.
    pub selected: Option<(String, String)>,
    /// Per-candidate local evaluations in input order.
    pub evaluations: Vec<CandidateEvaluation>,
    /// Clock timestamp in milliseconds when the simulation ran.
    pub evaluated_at_ms: u64,
}

/// Thread-safe quota tracker with an injectable clock for deterministic testing.
pub struct QuotaTracker {
    clock_ms: Box<dyn Fn() -> u64 + Send + Sync>,
    windows: Mutex<HashMap<(String, String), QuotaWindow>>,
}

impl QuotaTracker {
    /// Creates a new tracker using the provided millisecond clock.
    pub fn new(clock_ms: Box<dyn Fn() -> u64 + Send + Sync>) -> Self {
        Self {
            clock_ms,
            windows: Mutex::new(HashMap::new()),
        }
    }

    /// Creates a new tracker using `SystemTime::now()`.
    pub fn with_system_clock() -> Self {
        Self::new(Box::new(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
                .unwrap_or(0)
        }))
    }

    /// Inserts or updates a quota window for `(account_id, window.window_id)`.
    pub fn upsert_window(&self, account_id: impl Into<String>, window: QuotaWindow) {
        let key = (account_id.into(), window.window_id.clone());
        let mut guard = self
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.insert(key, window);
    }

    /// Returns a snapshot of the registered window, if present.
    pub fn get_window(&self, account_id: &str, window_id: &str) -> Option<QuotaWindow> {
        let guard = self
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .get(&(account_id.to_owned(), window_id.to_owned()))
            .cloned()
    }

    /// Atomically reserves `cost` units if `available - cost >= reserve_floor`.
    pub fn try_reserve(
        &self,
        account_id: &str,
        window_id: &str,
        cost: u64,
    ) -> Result<ReservationToken, ReserveError> {
        let mut guard = self
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let key = (account_id.to_owned(), window_id.to_owned());
        let window = guard.get_mut(&key).ok_or(ReserveError::WindowNotFound)?;

        let available = window.available.ok_or(ReserveError::UnknownBalance)?;
        let remaining = available
            .checked_sub(cost)
            .filter(|&rem| rem >= window.reserve_floor)
            .ok_or(ReserveError::BelowReserve)?;

        let now = (self.clock_ms)();
        window.available = Some(remaining);
        window.observed_at_ms = now;

        Ok(ReservationToken {
            account_id: key.0,
            window_id: key.1,
            amount: cost,
            reserved_at_ms: now,
        })
    }

    /// Releases a previously granted reservation back into its window.
    ///
    /// Returns `true` if the window existed with a known balance and was refunded.
    pub fn release(&self, token: ReservationToken) -> bool {
        let mut guard = self
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let key = (token.account_id, token.window_id);
        let Some(window) = guard.get_mut(&key) else {
            return false;
        };
        let Some(available) = window.available else {
            return false;
        };

        window.available = Some(available.saturating_add(token.amount));
        window.observed_at_ms = (self.clock_ms)();
        true
    }

    /// Simulates candidate selection locally with zero external calls.
    ///
    /// Windows with `available == None` are reported as [`QuotaStatus::Unknown`]
    /// and never have a balance invented for them.
    pub fn simulate_selection(&self, candidates: &[(&str, &str)], cost: u64) -> SimulationResult {
        let guard = self
            .windows
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let evaluated_at_ms = (self.clock_ms)();
        let mut selected = None;
        let mut evaluations = Vec::with_capacity(candidates.len());

        for &(account_id, window_id) in candidates {
            let key = (account_id.to_owned(), window_id.to_owned());
            let (status, eligible) = match guard.get(&key) {
                None => (QuotaStatus::NotFound, false),
                Some(window) => match window.available {
                    None => (
                        QuotaStatus::Unknown {
                            source: QuotaSource::Unknown,
                        },
                        false,
                    ),
                    Some(available) => match available
                        .checked_sub(cost)
                        .filter(|&rem| rem >= window.reserve_floor)
                    {
                        Some(remaining_after) => (
                            QuotaStatus::Available {
                                remaining_after,
                                source: window.source,
                            },
                            true,
                        ),
                        None => (
                            QuotaStatus::BelowReserve {
                                available,
                                reserve_floor: window.reserve_floor,
                                source: window.source,
                            },
                            false,
                        ),
                    },
                },
            };

            if eligible && selected.is_none() {
                selected = Some((account_id.to_owned(), window_id.to_owned()));
            }

            evaluations.push(CandidateEvaluation {
                account_id: account_id.to_owned(),
                window_id: window_id.to_owned(),
                status,
                eligible,
            });
        }

        SimulationResult {
            selected,
            evaluations,
            evaluated_at_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    fn make_window(window_id: &str, available: Option<u64>, reserve_floor: u64) -> QuotaWindow {
        QuotaWindow {
            window_id: window_id.to_owned(),
            available,
            limit: Some(100),
            reserve_floor,
            resets_at_ms: Some(1_000_000),
            observed_at_ms: 1_000,
            source: if available.is_some() {
                QuotaSource::Official
            } else {
                QuotaSource::Unknown
            },
        }
    }

    #[test]
    fn c2_reserve_boundary_and_release() {
        let clock = Arc::new(AtomicU64::new(5_000));
        let clock_clone = Arc::clone(&clock);
        let tracker = QuotaTracker::new(Box::new(move || clock_clone.load(Ordering::SeqCst)));

        tracker.upsert_window("acct-1", make_window("5h", Some(10), 3));

        // Cost 8 would leave 2 < reserve_floor (3) -> rejected.
        assert_eq!(
            tracker.try_reserve("acct-1", "5h", 8),
            Err(ReserveError::BelowReserve)
        );

        // Cost 7 leaves 3 >= reserve_floor (3) -> succeeds.
        clock.store(6_000, Ordering::SeqCst);
        let token = tracker
            .try_reserve("acct-1", "5h", 7)
            .expect("cost 7 should fit");
        assert_eq!(token.amount, 7);
        assert_eq!(token.reserved_at_ms, 6_000);
        assert_eq!(
            tracker.get_window("acct-1", "5h").unwrap().available,
            Some(3)
        );

        // Releasing before send returns the 7 units.
        clock.store(7_000, Ordering::SeqCst);
        assert!(tracker.release(token));
        let after = tracker.get_window("acct-1", "5h").unwrap();
        assert_eq!(after.available, Some(10));
        assert_eq!(after.observed_at_ms, 7_000);
    }

    #[test]
    fn c2_concurrent_reservations_only_one_succeeds() {
        let tracker = Arc::new(QuotaTracker::new(Box::new(|| 10_000)));
        tracker.upsert_window("acct-1", make_window("5h", Some(10), 3));

        let t1 = {
            let tracker = Arc::clone(&tracker);
            thread::spawn(move || tracker.try_reserve("acct-1", "5h", 7))
        };
        let t2 = {
            let tracker = Arc::clone(&tracker);
            thread::spawn(move || tracker.try_reserve("acct-1", "5h", 7))
        };

        let r1 = t1.join().expect("thread 1 panicked");
        let r2 = t2.join().expect("thread 2 panicked");

        let successes = [&r1, &r2].iter().filter(|r| r.is_ok()).count();
        let below_reserve = [&r1, &r2]
            .iter()
            .filter(|r| matches!(r, Err(ReserveError::BelowReserve)))
            .count();

        assert_eq!(successes, 1, "exactly one concurrent request should win");
        assert_eq!(below_reserve, 1, "the other request must see BelowReserve");
        assert_eq!(
            tracker.get_window("acct-1", "5h").unwrap().available,
            Some(3)
        );
    }

    #[test]
    fn c2_unknown_balance_and_local_simulation() {
        let clock = Arc::new(AtomicU64::new(42_000));
        let clock_clone = Arc::clone(&clock);
        let tracker = QuotaTracker::new(Box::new(move || clock_clone.load(Ordering::SeqCst)));

        tracker.upsert_window("acct-unknown", make_window("5h", None, 3));
        tracker.upsert_window("acct-ok", make_window("5h", Some(10), 3));

        // Direct reservation on unknown balance fails with UnknownBalance.
        assert_eq!(
            tracker.try_reserve("acct-unknown", "5h", 1),
            Err(ReserveError::UnknownBalance)
        );

        // Simulation runs locally with zero external calls and preserves Unknown.
        let sim = tracker.simulate_selection(
            &[
                ("acct-unknown", "5h"),
                ("acct-missing", "5h"),
                ("acct-ok", "5h"),
            ],
            7,
        );

        assert_eq!(sim.evaluated_at_ms, 42_000);
        assert_eq!(sim.selected, Some(("acct-ok".to_owned(), "5h".to_owned())));
        assert_eq!(
            sim.evaluations[0].status,
            QuotaStatus::Unknown {
                source: QuotaSource::Unknown
            }
        );
        assert!(!sim.evaluations[0].eligible);
        assert_eq!(sim.evaluations[1].status, QuotaStatus::NotFound);
        assert!(!sim.evaluations[1].eligible);
        assert_eq!(
            sim.evaluations[2].status,
            QuotaStatus::Available {
                remaining_after: 3,
                source: QuotaSource::Official
            }
        );
        assert!(sim.evaluations[2].eligible);

        // Simulation must not mutate available balance.
        assert_eq!(
            tracker.get_window("acct-ok", "5h").unwrap().available,
            Some(10)
        );
    }
}
