use std::collections::HashMap;
use std::sync::Mutex;

/// Autonomy mode for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutonomyMode {
    /// Requires explicit user confirmation for every tool/action.
    #[default]
    Supervised,
    /// Automates only `ReadAuthorized`; all other actions require approval.
    Moderate,
    /// Automates `ReadAuthorized` and `ReversibleLocalTask`; `WriteFile`,
    /// `ExternalSend`, and `ExecuteCommand` always require one-shot approval.
    Advanced,
}

/// Classification of an action for autonomy policy enforcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    ReadAuthorized,
    ReversibleLocalTask,
    WriteFile,
    ExternalSend,
    ExecuteCommand,
}

impl ActionKind {
    fn tag(self) -> u8 {
        match self {
            Self::ReadAuthorized => 1,
            Self::ReversibleLocalTask => 2,
            Self::WriteFile => 3,
            Self::ExternalSend => 4,
            Self::ExecuteCommand => 5,
        }
    }
}

/// Request for an effectful or read action, bound to exact identity and payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRequest {
    pub id: String,
    pub account_id: String,
    pub session_id: String,
    pub revision: u64,
    pub destination: String,
    pub payload_bytes: Vec<u8>,
    pub kind: ActionKind,
}

impl ActionRequest {
    /// Computes the deterministic [`ApprovalBinding`] over `id`, `account_id`,
    /// `session_id`, `revision`, `destination`, `payload_bytes`, and `kind`.
    pub fn binding(&self) -> ApprovalBinding {
        ApprovalBinding::from_request(self)
    }
}

/// Cryptographic binding (SHA-256) tying a one-shot approval to the exact
/// account, session, revision, destination, and payload bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ApprovalBinding([u8; 32]);

impl ApprovalBinding {
    /// Computes a deterministic SHA-256 binding for `req`.
    pub fn from_request(req: &ActionRequest) -> Self {
        let mut hasher = Sha256::new();
        hasher.update_len_prefixed(req.id.as_bytes());
        hasher.update_len_prefixed(req.account_id.as_bytes());
        hasher.update_len_prefixed(req.session_id.as_bytes());
        hasher.update(&req.revision.to_le_bytes());
        hasher.update_len_prefixed(req.destination.as_bytes());
        hasher.update_len_prefixed(&req.payload_bytes);
        hasher.update(&[req.kind.tag()]);
        Self(hasher.finalize())
    }

    /// Returns the raw 32-byte digest.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Lifecycle state of an action inside [`EffectBarrier`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectState {
    AwaitingApproval,
    Executing,
    Succeeded,
    Failed(String),
    Rejected,
    Revoked,
    /// Execution outcome was unknown/interrupted; automatic retry is blocked.
    Uncertain,
}

/// Decision returned when submitting an [`ActionRequest`] to [`EffectBarrier`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BarrierDecision {
    AllowedAutomatically,
    RequiresApproval(ApprovalBinding),
}

/// Outcome of executing an approved or automatically allowed action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionOutcome {
    Succeeded,
    Failed(String),
    Uncertain,
}

/// Errors returned by [`EffectBarrier`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalError {
    AlreadyConsumed,
    BindingMismatch,
    DuplicateId,
    NotExecuting,
    NotFound,
    RejectedOrRevoked,
    UncertainBlocked,
}

struct BarrierEntry {
    request: ActionRequest,
    binding: ApprovalBinding,
    state: EffectState,
}

/// Thread-safe centralized barrier enforcing autonomy modes and one-shot approvals.
pub struct EffectBarrier {
    inner: Mutex<BarrierInner>,
}

struct BarrierInner {
    mode: AutonomyMode,
    entries: HashMap<String, BarrierEntry>,
}

impl EffectBarrier {
    /// Creates a new [`EffectBarrier`] with the given [`AutonomyMode`].
    pub fn new(mode: AutonomyMode) -> Self {
        Self {
            inner: Mutex::new(BarrierInner {
                mode,
                entries: HashMap::new(),
            }),
        }
    }

    /// Returns the current [`AutonomyMode`].
    pub fn mode(&self) -> AutonomyMode {
        self.inner
            .lock()
            .expect("EffectBarrier mutex poisoned")
            .mode
    }

    /// Updates the [`AutonomyMode`].
    pub fn set_mode(&self, mode: AutonomyMode) {
        self.inner
            .lock()
            .expect("EffectBarrier mutex poisoned")
            .mode = mode;
    }

    /// Submits an [`ActionRequest`] to the barrier.
    ///
    /// Duplicate `req.id` submissions are rejected without modifying the existing entry:
    /// - [`EffectState::Uncertain`] returns `Err(ApprovalError::UncertainBlocked)` to prevent automatic retry.
    /// - [`EffectState::Rejected`] or [`EffectState::Revoked`] returns `Err(ApprovalError::RejectedOrRevoked)`.
    /// - [`EffectState::Executing`], [`EffectState::Succeeded`], or [`EffectState::Failed`] returns `Err(ApprovalError::AlreadyConsumed)`.
    /// - [`EffectState::AwaitingApproval`] returns `Err(ApprovalError::DuplicateId)`.
    pub fn submit(&self, req: ActionRequest) -> Result<BarrierDecision, ApprovalError> {
        let mut guard = self.inner.lock().expect("EffectBarrier mutex poisoned");
        if let Some(existing) = guard.entries.get(&req.id) {
            return Err(match existing.state {
                EffectState::Uncertain => ApprovalError::UncertainBlocked,
                EffectState::Rejected | EffectState::Revoked => ApprovalError::RejectedOrRevoked,
                EffectState::Executing | EffectState::Succeeded | EffectState::Failed(_) => {
                    ApprovalError::AlreadyConsumed
                }
                EffectState::AwaitingApproval => ApprovalError::DuplicateId,
            });
        }

        let binding = req.binding();
        let automatic = match guard.mode {
            AutonomyMode::Supervised => false,
            AutonomyMode::Moderate => req.kind == ActionKind::ReadAuthorized,
            AutonomyMode::Advanced => matches!(
                req.kind,
                ActionKind::ReadAuthorized | ActionKind::ReversibleLocalTask
            ),
        };

        let state = if automatic {
            EffectState::Executing
        } else {
            EffectState::AwaitingApproval
        };

        guard.entries.insert(
            req.id.clone(),
            BarrierEntry {
                request: req,
                binding,
                state,
            },
        );

        if automatic {
            Ok(BarrierDecision::AllowedAutomatically)
        } else {
            Ok(BarrierDecision::RequiresApproval(binding))
        }
    }

    /// Atomically verifies `binding` and consumes the one-shot approval for `id`.
    ///
    /// Concurrent calls for the same `id` will yield `Ok(ActionRequest)` at most once;
    /// subsequent calls receive `Err(ApprovalError::AlreadyConsumed)`.
    pub fn approve_and_consume(
        &self,
        id: &str,
        binding: &ApprovalBinding,
    ) -> Result<ActionRequest, ApprovalError> {
        let mut guard = self.inner.lock().expect("EffectBarrier mutex poisoned");
        let entry = guard.entries.get_mut(id).ok_or(ApprovalError::NotFound)?;

        match entry.state {
            EffectState::Uncertain => return Err(ApprovalError::UncertainBlocked),
            EffectState::Rejected | EffectState::Revoked => {
                return Err(ApprovalError::RejectedOrRevoked);
            }
            EffectState::Executing | EffectState::Succeeded | EffectState::Failed(_) => {
                return Err(ApprovalError::AlreadyConsumed);
            }
            EffectState::AwaitingApproval => {}
        }

        if entry.binding != *binding {
            return Err(ApprovalError::BindingMismatch);
        }

        entry.state = EffectState::Executing;
        Ok(entry.request.clone())
    }

    /// Rejects a pending approval, preventing any future execution.
    pub fn reject(&self, id: &str) -> Result<(), ApprovalError> {
        let mut guard = self.inner.lock().expect("EffectBarrier mutex poisoned");
        let entry = guard.entries.get_mut(id).ok_or(ApprovalError::NotFound)?;
        match entry.state {
            EffectState::AwaitingApproval => {
                entry.state = EffectState::Rejected;
                Ok(())
            }
            EffectState::Uncertain => Err(ApprovalError::UncertainBlocked),
            EffectState::Rejected | EffectState::Revoked => Err(ApprovalError::RejectedOrRevoked),
            EffectState::Executing | EffectState::Succeeded | EffectState::Failed(_) => {
                Err(ApprovalError::AlreadyConsumed)
            }
        }
    }

    /// Revokes a pending approval, preventing any future execution.
    pub fn revoke(&self, id: &str) -> Result<(), ApprovalError> {
        let mut guard = self.inner.lock().expect("EffectBarrier mutex poisoned");
        let entry = guard.entries.get_mut(id).ok_or(ApprovalError::NotFound)?;
        match entry.state {
            EffectState::AwaitingApproval => {
                entry.state = EffectState::Revoked;
                Ok(())
            }
            EffectState::Uncertain => Err(ApprovalError::UncertainBlocked),
            EffectState::Rejected | EffectState::Revoked => Err(ApprovalError::RejectedOrRevoked),
            EffectState::Executing | EffectState::Succeeded | EffectState::Failed(_) => {
                Err(ApprovalError::AlreadyConsumed)
            }
        }
    }

    /// Records the execution outcome for `id`.
    ///
    /// Only entries currently in [`EffectState::Executing`] may transition to an
    /// outcome state; all other states return an error without modifying the entry.
    pub fn record_outcome(&self, id: &str, outcome: ExecutionOutcome) -> Result<(), ApprovalError> {
        let mut guard = self.inner.lock().expect("EffectBarrier mutex poisoned");
        let entry = guard.entries.get_mut(id).ok_or(ApprovalError::NotFound)?;
        match entry.state {
            EffectState::Executing => {}
            EffectState::Uncertain => return Err(ApprovalError::UncertainBlocked),
            EffectState::Rejected | EffectState::Revoked => {
                return Err(ApprovalError::RejectedOrRevoked);
            }
            EffectState::Succeeded | EffectState::Failed(_) => {
                return Err(ApprovalError::AlreadyConsumed);
            }
            EffectState::AwaitingApproval => return Err(ApprovalError::NotExecuting),
        }
        entry.state = match outcome {
            ExecutionOutcome::Succeeded => EffectState::Succeeded,
            ExecutionOutcome::Failed(reason) => EffectState::Failed(reason),
            ExecutionOutcome::Uncertain => EffectState::Uncertain,
        };
        Ok(())
    }

    /// Returns the current [`EffectState`] for `id`, if present.
    pub fn state(&self, id: &str) -> Option<EffectState> {
        self.inner
            .lock()
            .expect("EffectBarrier mutex poisoned")
            .entries
            .get(id)
            .map(|e| e.state.clone())
    }
}

/// Minimal FIPS 180-4 SHA-256 implementation with zero external dependencies.
struct Sha256 {
    state: [u32; 8],
    bit_len: u64,
    buffer: [u8; 64],
    buf_len: usize,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            bit_len: 0,
            buffer: [0; 64],
            buf_len: 0,
        }
    }

    fn update_len_prefixed(&mut self, data: &[u8]) {
        self.update(&(data.len() as u64).to_le_bytes());
        self.update(data);
    }

    fn update(&mut self, data: &[u8]) {
        self.bit_len = self.bit_len.wrapping_add((data.len() as u64) * 8);
        let mut offset = 0;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buffer[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            offset += take;
            if self.buf_len == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while offset + 64 <= data.len() {
            let block: [u8; 64] = data[offset..offset + 64].try_into().unwrap();
            self.compress(&block);
            offset += 64;
        }
        if offset < data.len() {
            let rem = data.len() - offset;
            self.buffer[..rem].copy_from_slice(&data[offset..]);
            self.buf_len = rem;
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let total_bits = self.bit_len;
        self.buffer[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buffer[self.buf_len..64].fill(0);
            let block = self.buffer;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buffer[self.buf_len..56].fill(0);
        self.buffer[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);

        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (i, &word) in w.iter().enumerate() {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    fn sample_request(id: &str, kind: ActionKind) -> ActionRequest {
        ActionRequest {
            id: id.to_string(),
            account_id: "acct-1".to_string(),
            session_id: "sess-1".to_string(),
            revision: 42,
            destination: "src/main.rs".to_string(),
            payload_bytes: b"fn main() {}".to_vec(),
            kind,
        }
    }

    #[test]
    fn c3_all_three_autonomy_modes_enforced() {
        let kinds = [
            ActionKind::ReadAuthorized,
            ActionKind::ReversibleLocalTask,
            ActionKind::WriteFile,
            ActionKind::ExternalSend,
            ActionKind::ExecuteCommand,
        ];

        // Supervised: every kind requires approval.
        let sup = EffectBarrier::new(AutonomyMode::Supervised);
        for (idx, kind) in kinds.iter().enumerate() {
            let req = sample_request(&format!("sup-{idx}"), *kind);
            assert!(matches!(
                sup.submit(req).unwrap(),
                BarrierDecision::RequiresApproval(_)
            ));
        }

        // Moderate: only ReadAuthorized is automatic.
        let mod_barrier = EffectBarrier::new(AutonomyMode::Moderate);
        for (idx, kind) in kinds.iter().enumerate() {
            let req = sample_request(&format!("mod-{idx}"), *kind);
            let decision = mod_barrier.submit(req).unwrap();
            if *kind == ActionKind::ReadAuthorized {
                assert_eq!(decision, BarrierDecision::AllowedAutomatically);
            } else {
                assert!(matches!(decision, BarrierDecision::RequiresApproval(_)));
            }
        }

        // Advanced: ReadAuthorized & ReversibleLocalTask are automatic;
        // WriteFile, ExternalSend, ExecuteCommand always require one-shot approval.
        let adv = EffectBarrier::new(AutonomyMode::Advanced);
        for (idx, kind) in kinds.iter().enumerate() {
            let req = sample_request(&format!("adv-{idx}"), *kind);
            let decision = adv.submit(req).unwrap();
            if matches!(
                kind,
                ActionKind::ReadAuthorized | ActionKind::ReversibleLocalTask
            ) {
                assert_eq!(decision, BarrierDecision::AllowedAutomatically);
            } else {
                assert!(matches!(decision, BarrierDecision::RequiresApproval(_)));
            }
        }
    }

    #[test]
    fn c3_concurrent_double_click_produces_exactly_one_effect() {
        let barrier = Arc::new(EffectBarrier::new(AutonomyMode::Advanced));
        let req = sample_request("write-1", ActionKind::WriteFile);
        let binding = match barrier.submit(req).unwrap() {
            BarrierDecision::RequiresApproval(b) => b,
            BarrierDecision::AllowedAutomatically => panic!("WriteFile must require approval"),
        };

        let effects_executed = Arc::new(AtomicUsize::new(0));
        let already_consumed_count = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for _ in 0..2 {
            let b = Arc::clone(&barrier);
            let execs = Arc::clone(&effects_executed);
            let consumed = Arc::clone(&already_consumed_count);
            handles.push(thread::spawn(move || {
                match b.approve_and_consume("write-1", &binding) {
                    Ok(_) => {
                        execs.fetch_add(1, Ordering::SeqCst);
                    }
                    Err(ApprovalError::AlreadyConsumed) => {
                        consumed.fetch_add(1, Ordering::SeqCst);
                    }
                    Err(other) => panic!("unexpected error: {other:?}"),
                }
            }));
        }

        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(effects_executed.load(Ordering::SeqCst), 1);
        assert_eq!(already_consumed_count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn c3_one_byte_payload_change_produces_zero_effects() {
        let barrier = EffectBarrier::new(AutonomyMode::Advanced);
        let req = sample_request("send-1", ActionKind::ExternalSend);
        let original_binding = match barrier.submit(req.clone()).unwrap() {
            BarrierDecision::RequiresApproval(b) => b,
            BarrierDecision::AllowedAutomatically => panic!("ExternalSend must require approval"),
        };

        let mut tampered = req;
        tampered.payload_bytes[0] ^= 0x01;
        let tampered_binding = tampered.binding();

        assert_ne!(original_binding, tampered_binding);
        assert_eq!(
            barrier.approve_and_consume("send-1", &tampered_binding),
            Err(ApprovalError::BindingMismatch)
        );
        assert_eq!(barrier.state("send-1"), Some(EffectState::AwaitingApproval));
    }

    #[test]
    fn c3_revocation_and_rejection_produce_zero_effects() {
        let barrier = EffectBarrier::new(AutonomyMode::Supervised);

        // Rejection
        let req_rej = sample_request("exec-rej", ActionKind::ExecuteCommand);
        let binding_rej = match barrier.submit(req_rej).unwrap() {
            BarrierDecision::RequiresApproval(b) => b,
            _ => panic!("expected RequiresApproval"),
        };
        barrier.reject("exec-rej").unwrap();
        assert_eq!(
            barrier.approve_and_consume("exec-rej", &binding_rej),
            Err(ApprovalError::RejectedOrRevoked)
        );
        assert_eq!(barrier.state("exec-rej"), Some(EffectState::Rejected));

        // Revocation
        let req_rev = sample_request("exec-rev", ActionKind::ExecuteCommand);
        let binding_rev = match barrier.submit(req_rev).unwrap() {
            BarrierDecision::RequiresApproval(b) => b,
            _ => panic!("expected RequiresApproval"),
        };
        barrier.revoke("exec-rev").unwrap();
        assert_eq!(
            barrier.approve_and_consume("exec-rev", &binding_rev),
            Err(ApprovalError::RejectedOrRevoked)
        );
        assert_eq!(barrier.state("exec-rev"), Some(EffectState::Revoked));
    }

    #[test]
    fn c3_uncertain_outcome_blocks_automatic_retry() {
        let barrier = EffectBarrier::new(AutonomyMode::Advanced);
        let req = sample_request("task-uncertain", ActionKind::ReversibleLocalTask);
        assert_eq!(
            barrier.submit(req.clone()).unwrap(),
            BarrierDecision::AllowedAutomatically
        );

        barrier
            .record_outcome("task-uncertain", ExecutionOutcome::Uncertain)
            .unwrap();
        assert_eq!(
            barrier.state("task-uncertain"),
            Some(EffectState::Uncertain)
        );

        // Resubmitting the same action ID must be blocked, never automatically retried.
        assert_eq!(barrier.submit(req), Err(ApprovalError::UncertainBlocked));
    }

    #[test]
    fn duplicate_submit_rejected_across_all_effect_states() {
        let barrier = EffectBarrier::new(AutonomyMode::Advanced);

        // 1. AwaitingApproval -> DuplicateId, preserving original ApprovalBinding and state.
        let req_await = sample_request("dup-await", ActionKind::WriteFile);
        let original_binding = match barrier.submit(req_await.clone()).unwrap() {
            BarrierDecision::RequiresApproval(b) => b,
            BarrierDecision::AllowedAutomatically => panic!("WriteFile must require approval"),
        };
        let mut modified_await = req_await;
        modified_await.payload_bytes = b"fn main() { panic!() }".to_vec();
        let modified_binding = modified_await.binding();
        assert_ne!(original_binding, modified_binding);
        assert_eq!(
            barrier.submit(modified_await),
            Err(ApprovalError::DuplicateId)
        );
        assert_eq!(
            barrier.state("dup-await"),
            Some(EffectState::AwaitingApproval)
        );
        assert_eq!(
            barrier.approve_and_consume("dup-await", &modified_binding),
            Err(ApprovalError::BindingMismatch)
        );
        assert!(
            barrier
                .approve_and_consume("dup-await", &original_binding)
                .is_ok()
        );
        assert_eq!(barrier.state("dup-await"), Some(EffectState::Executing));

        // 2. Executing -> AlreadyConsumed, state unchanged.
        let req_exec = sample_request("dup-exec", ActionKind::ReadAuthorized);
        assert_eq!(
            barrier.submit(req_exec.clone()).unwrap(),
            BarrierDecision::AllowedAutomatically
        );
        assert_eq!(
            barrier.submit(req_exec),
            Err(ApprovalError::AlreadyConsumed)
        );
        assert_eq!(barrier.state("dup-exec"), Some(EffectState::Executing));

        // 3. Succeeded -> AlreadyConsumed, state unchanged.
        let req_ok = sample_request("dup-ok", ActionKind::ReadAuthorized);
        assert_eq!(
            barrier.submit(req_ok.clone()).unwrap(),
            BarrierDecision::AllowedAutomatically
        );
        barrier
            .record_outcome("dup-ok", ExecutionOutcome::Succeeded)
            .unwrap();
        assert_eq!(barrier.submit(req_ok), Err(ApprovalError::AlreadyConsumed));
        assert_eq!(barrier.state("dup-ok"), Some(EffectState::Succeeded));

        // 4. Failed(_) -> AlreadyConsumed, state and reason unchanged.
        let req_fail = sample_request("dup-fail", ActionKind::ReadAuthorized);
        assert_eq!(
            barrier.submit(req_fail.clone()).unwrap(),
            BarrierDecision::AllowedAutomatically
        );
        barrier
            .record_outcome("dup-fail", ExecutionOutcome::Failed("disk full".into()))
            .unwrap();
        assert_eq!(
            barrier.submit(req_fail),
            Err(ApprovalError::AlreadyConsumed)
        );
        assert_eq!(
            barrier.state("dup-fail"),
            Some(EffectState::Failed("disk full".into()))
        );

        // 5. Rejected -> RejectedOrRevoked, state unchanged.
        let req_rej = sample_request("dup-rej", ActionKind::ExecuteCommand);
        barrier.submit(req_rej.clone()).unwrap();
        barrier.reject("dup-rej").unwrap();
        assert_eq!(
            barrier.submit(req_rej),
            Err(ApprovalError::RejectedOrRevoked)
        );
        assert_eq!(barrier.state("dup-rej"), Some(EffectState::Rejected));

        // 6. Revoked -> RejectedOrRevoked, state unchanged.
        let req_rev = sample_request("dup-rev", ActionKind::ExecuteCommand);
        barrier.submit(req_rev.clone()).unwrap();
        barrier.revoke("dup-rev").unwrap();
        assert_eq!(
            barrier.submit(req_rev),
            Err(ApprovalError::RejectedOrRevoked)
        );
        assert_eq!(barrier.state("dup-rev"), Some(EffectState::Revoked));

        // 7. Uncertain -> UncertainBlocked, state unchanged.
        let req_unc = sample_request("dup-unc", ActionKind::ReversibleLocalTask);
        barrier.submit(req_unc.clone()).unwrap();
        barrier
            .record_outcome("dup-unc", ExecutionOutcome::Uncertain)
            .unwrap();
        assert_eq!(
            barrier.submit(req_unc),
            Err(ApprovalError::UncertainBlocked)
        );
        assert_eq!(barrier.state("dup-unc"), Some(EffectState::Uncertain));
    }

    #[test]
    fn record_outcome_rejected_from_every_non_executing_state() {
        let barrier = EffectBarrier::new(AutonomyMode::Advanced);
        let outcomes = || {
            [
                ExecutionOutcome::Succeeded,
                ExecutionOutcome::Failed("boom".into()),
                ExecutionOutcome::Uncertain,
            ]
        };

        // Unknown ID -> NotFound.
        assert_eq!(
            barrier.record_outcome("missing", ExecutionOutcome::Succeeded),
            Err(ApprovalError::NotFound)
        );

        // 1. AwaitingApproval -> NotExecuting, state unchanged.
        let req_await = sample_request("out-await", ActionKind::WriteFile);
        barrier.submit(req_await).unwrap();
        for outcome in outcomes() {
            assert_eq!(
                barrier.record_outcome("out-await", outcome),
                Err(ApprovalError::NotExecuting)
            );
            assert_eq!(
                barrier.state("out-await"),
                Some(EffectState::AwaitingApproval)
            );
        }

        // 2. Succeeded -> AlreadyConsumed, state unchanged.
        let req_ok = sample_request("out-ok", ActionKind::ReadAuthorized);
        barrier.submit(req_ok).unwrap();
        barrier
            .record_outcome("out-ok", ExecutionOutcome::Succeeded)
            .unwrap();
        for outcome in outcomes() {
            assert_eq!(
                barrier.record_outcome("out-ok", outcome),
                Err(ApprovalError::AlreadyConsumed)
            );
            assert_eq!(barrier.state("out-ok"), Some(EffectState::Succeeded));
        }

        // 3. Failed(_) -> AlreadyConsumed, state and original reason unchanged.
        let req_fail = sample_request("out-fail", ActionKind::ReadAuthorized);
        barrier.submit(req_fail).unwrap();
        barrier
            .record_outcome("out-fail", ExecutionOutcome::Failed("timeout".into()))
            .unwrap();
        for outcome in outcomes() {
            assert_eq!(
                barrier.record_outcome("out-fail", outcome),
                Err(ApprovalError::AlreadyConsumed)
            );
            assert_eq!(
                barrier.state("out-fail"),
                Some(EffectState::Failed("timeout".into()))
            );
        }

        // 4. Rejected -> RejectedOrRevoked, state unchanged.
        let req_rej = sample_request("out-rej", ActionKind::ExternalSend);
        barrier.submit(req_rej).unwrap();
        barrier.reject("out-rej").unwrap();
        for outcome in outcomes() {
            assert_eq!(
                barrier.record_outcome("out-rej", outcome),
                Err(ApprovalError::RejectedOrRevoked)
            );
            assert_eq!(barrier.state("out-rej"), Some(EffectState::Rejected));
        }

        // 5. Revoked -> RejectedOrRevoked, state unchanged.
        let req_rev = sample_request("out-rev", ActionKind::ExternalSend);
        barrier.submit(req_rev).unwrap();
        barrier.revoke("out-rev").unwrap();
        for outcome in outcomes() {
            assert_eq!(
                barrier.record_outcome("out-rev", outcome),
                Err(ApprovalError::RejectedOrRevoked)
            );
            assert_eq!(barrier.state("out-rev"), Some(EffectState::Revoked));
        }

        // 6. Uncertain -> UncertainBlocked, state remains Uncertain even for Failed/Succeeded.
        let req_unc = sample_request("out-unc", ActionKind::ReversibleLocalTask);
        barrier.submit(req_unc).unwrap();
        barrier
            .record_outcome("out-unc", ExecutionOutcome::Uncertain)
            .unwrap();
        for outcome in outcomes() {
            assert_eq!(
                barrier.record_outcome("out-unc", outcome),
                Err(ApprovalError::UncertainBlocked)
            );
            assert_eq!(barrier.state("out-unc"), Some(EffectState::Uncertain));
        }
    }
}
