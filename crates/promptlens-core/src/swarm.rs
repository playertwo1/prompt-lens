use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;

/// Execution state of a swarm slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SliceState {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
}

/// A single unit of work in a swarm execution plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmSlice {
    pub id: String,
    pub specialty: String,
    pub dependencies: Vec<String>,
    pub write_paths: Vec<String>,
    pub state: SliceState,
}

impl SwarmSlice {
    /// Creates a new pending slice with the given metadata.
    pub fn new(
        id: impl Into<String>,
        specialty: impl Into<String>,
        dependencies: Vec<String>,
        write_paths: Vec<String>,
    ) -> Self {
        Self {
            id: id.into(),
            specialty: specialty.into(),
            dependencies,
            write_paths,
            state: SliceState::Pending,
        }
    }
}

/// Errors produced when validating a swarm plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanValidationError {
    DuplicateSliceId {
        slice_id: String,
    },
    MissingDependency {
        slice_id: String,
        dependency_id: String,
    },
    CycleDetected {
        involved_slices: Vec<String>,
    },
}

impl fmt::Display for PlanValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateSliceId { slice_id } => {
                write!(f, "duplicate slice id: {slice_id}")
            }
            Self::MissingDependency {
                slice_id,
                dependency_id,
            } => {
                write!(
                    f,
                    "slice '{slice_id}' depends on missing slice '{dependency_id}'"
                )
            }
            Self::CycleDetected { involved_slices } => {
                write!(
                    f,
                    "cycle detected involving slices: {}",
                    involved_slices.join(", ")
                )
            }
        }
    }
}

impl std::error::Error for PlanValidationError {}

/// Validates a swarm plan DAG for duplicate IDs, missing dependencies, and cycles.
pub struct SwarmPlanValidator;

impl SwarmPlanValidator {
    /// Validates the given slices and returns a topological order of slice IDs on success.
    pub fn validate(slices: &[SwarmSlice]) -> Result<Vec<String>, PlanValidationError> {
        let mut ids = HashSet::with_capacity(slices.len());
        for slice in slices {
            if !ids.insert(slice.id.as_str()) {
                return Err(PlanValidationError::DuplicateSliceId {
                    slice_id: slice.id.clone(),
                });
            }
        }

        let mut in_degree: HashMap<&str, usize> = HashMap::with_capacity(slices.len());
        let mut dependents: HashMap<&str, Vec<&str>> = HashMap::with_capacity(slices.len());

        for slice in slices {
            in_degree.insert(slice.id.as_str(), 0);
            dependents.entry(slice.id.as_str()).or_default();
        }

        for slice in slices {
            for dep in &slice.dependencies {
                if !ids.contains(dep.as_str()) {
                    return Err(PlanValidationError::MissingDependency {
                        slice_id: slice.id.clone(),
                        dependency_id: dep.clone(),
                    });
                }
                if let Some(deg) = in_degree.get_mut(slice.id.as_str()) {
                    *deg += 1;
                }
                dependents
                    .entry(dep.as_str())
                    .or_default()
                    .push(slice.id.as_str());
            }
        }

        let mut queue: VecDeque<&str> = VecDeque::new();
        for slice in slices {
            if in_degree.get(slice.id.as_str()).copied().unwrap_or(0) == 0 {
                queue.push_back(slice.id.as_str());
            }
        }

        let mut topo_order = Vec::with_capacity(slices.len());
        while let Some(current) = queue.pop_front() {
            topo_order.push(current.to_owned());
            if let Some(children) = dependents.get(current) {
                for &child in children {
                    if let Some(deg) = in_degree.get_mut(child) {
                        *deg -= 1;
                        if *deg == 0 {
                            queue.push_back(child);
                        }
                    }
                }
            }
        }

        if topo_order.len() != slices.len() {
            let involved_slices = slices
                .iter()
                .filter(|s| in_degree.get(s.id.as_str()).copied().unwrap_or(0) > 0)
                .map(|s| s.id.clone())
                .collect();
            return Err(PlanValidationError::CycleDetected { involved_slices });
        }

        Ok(topo_order)
    }
}

/// Normalizes a write path for conflict comparison (case-insensitive, forward slashes).
fn normalize_path(path: &str) -> String {
    let mut normalized = path.trim().replace('\\', "/");
    while normalized.starts_with("./") {
        normalized = normalized[2..].to_owned();
    }
    normalized.to_ascii_lowercase()
}

/// Checks whether two normalized paths conflict (equal or one is a parent directory of the other).
fn paths_conflict(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let a_prefix = format!("{}/", a.trim_end_matches('/'));
    let b_prefix = format!("{}/", b.trim_end_matches('/'));
    b.starts_with(&a_prefix) || a.starts_with(&b_prefix)
}

/// Schedules swarm slices in parallel batches respecting concurrency limits,
/// dependencies, disjoint write paths, pause/resume, cancellation, and effect idempotency.
#[derive(Debug)]
pub struct SwarmScheduler {
    slices: Vec<SwarmSlice>,
    max_concurrency: usize,
    paused: bool,
    completed_effects: HashSet<String>,
}

impl SwarmScheduler {
    /// Creates a new scheduler after validating the plan DAG.
    pub fn new(
        slices: Vec<SwarmSlice>,
        max_concurrency: usize,
    ) -> Result<Self, PlanValidationError> {
        SwarmPlanValidator::validate(&slices)?;
        Ok(Self {
            slices,
            max_concurrency: max_concurrency.max(1),
            paused: false,
            completed_effects: HashSet::new(),
        })
    }

    /// Pauses dispatching of new slices.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Resumes dispatching of pending slices.
    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// Returns whether the scheduler is currently paused.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Cancels a specific slice if it is not already completed.
    pub fn cancel_slice(&mut self, slice_id: &str) -> bool {
        if let Some(slice) = self.slices.iter_mut().find(|s| s.id == slice_id)
            && slice.state != SliceState::Completed
        {
            slice.state = SliceState::Cancelled;
            return true;
        }
        false
    }

    /// Cancels all non-completed slices immediately.
    pub fn cancel_all(&mut self) {
        for slice in &mut self.slices {
            if slice.state != SliceState::Completed {
                slice.state = SliceState::Cancelled;
            }
        }
    }

    /// Marks a slice as completed.
    pub fn mark_completed(&mut self, slice_id: &str) -> bool {
        if let Some(slice) = self.slices.iter_mut().find(|s| s.id == slice_id) {
            slice.state = SliceState::Completed;
            return true;
        }
        false
    }

    /// Marks a slice as failed.
    pub fn mark_failed(&mut self, slice_id: &str) -> bool {
        if let Some(slice) = self.slices.iter_mut().find(|s| s.id == slice_id) {
            slice.state = SliceState::Failed;
            return true;
        }
        false
    }

    /// Records an external effect as completed for idempotency.
    /// Returns `true` if the effect was newly recorded, `false` if already completed.
    pub fn record_effect(&mut self, effect_id: impl Into<String>) -> bool {
        self.completed_effects.insert(effect_id.into())
    }

    /// Checks whether an external effect has already been completed.
    pub fn has_completed_effect(&self, effect_id: &str) -> bool {
        self.completed_effects.contains(effect_id)
    }

    /// Returns a slice by ID.
    pub fn slice(&self, slice_id: &str) -> Option<&SwarmSlice> {
        self.slices.iter().find(|s| s.id == slice_id)
    }

    /// Returns all slices.
    pub fn slices(&self) -> &[SwarmSlice] {
        &self.slices
    }

    /// Selects and transitions the next batch of runnable slices to `SliceState::Running`.
    pub fn next_batch(&mut self) -> Vec<String> {
        if self.paused {
            return Vec::new();
        }

        let running_count = self
            .slices
            .iter()
            .filter(|s| s.state == SliceState::Running)
            .count();
        if running_count >= self.max_concurrency {
            return Vec::new();
        }

        let available_slots = self.max_concurrency - running_count;

        let completed_ids: HashSet<String> = self
            .slices
            .iter()
            .filter(|s| s.state == SliceState::Completed)
            .map(|s| s.id.clone())
            .collect();

        let mut active_write_paths: Vec<String> = self
            .slices
            .iter()
            .filter(|s| s.state == SliceState::Running)
            .flat_map(|s| s.write_paths.iter().map(|p| normalize_path(p)))
            .collect();

        let mut selected_indices = Vec::new();

        for (idx, slice) in self.slices.iter().enumerate() {
            if selected_indices.len() >= available_slots {
                break;
            }
            if slice.state != SliceState::Pending {
                continue;
            }

            let deps_satisfied = slice.dependencies.iter().all(|d| completed_ids.contains(d));
            if !deps_satisfied {
                continue;
            }

            let normalized_writes: Vec<String> = slice
                .write_paths
                .iter()
                .map(|p| normalize_path(p))
                .collect();

            let has_conflict = normalized_writes.iter().any(|candidate| {
                active_write_paths
                    .iter()
                    .any(|active| paths_conflict(candidate, active))
            });

            if has_conflict {
                continue;
            }

            active_write_paths.extend(normalized_writes);
            selected_indices.push(idx);
        }

        let mut dispatched = Vec::with_capacity(selected_indices.len());
        for idx in selected_indices {
            self.slices[idx].state = SliceState::Running;
            dispatched.push(self.slices[idx].id.clone());
        }

        dispatched
    }
}

/// Independent audit verdict required before integrating a slice's output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditVerdict {
    Approved {
        auditor_id: String,
        candidate_hash: String,
    },
    Rejected {
        auditor_id: String,
        reason: String,
    },
}

/// Errors produced during swarm integration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntegrationError {
    OutOfScopeWrite {
        slice_id: String,
        path: String,
    },
    WriteConflict {
        slice_a: String,
        slice_b: String,
        path: String,
    },
    AuditNotApproved {
        slice_id: String,
        reason: String,
    },
    SelfApprovalForbidden {
        slice_id: String,
        auditor_id: String,
    },
    CandidateHashMismatch {
        slice_id: String,
        expected: String,
        actual: String,
    },
}

impl fmt::Display for IntegrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfScopeWrite { slice_id, path } => {
                write!(
                    f,
                    "slice '{slice_id}' wrote outside declared write_paths: {path}"
                )
            }
            Self::WriteConflict {
                slice_a,
                slice_b,
                path,
            } => {
                write!(
                    f,
                    "write conflict between '{slice_a}' and '{slice_b}' on '{path}'"
                )
            }
            Self::AuditNotApproved { slice_id, reason } => {
                write!(f, "slice '{slice_id}' failed audit gate: {reason}")
            }
            Self::SelfApprovalForbidden {
                slice_id,
                auditor_id,
            } => {
                write!(
                    f,
                    "slice '{slice_id}' cannot be self-approved by '{auditor_id}'"
                )
            }
            Self::CandidateHashMismatch {
                slice_id,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "candidate hash mismatch for slice '{slice_id}': expected {expected}, got {actual}"
                )
            }
        }
    }
}

impl std::error::Error for IntegrationError {}

/// Candidate output produced by a completed slice, ready for integration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceCandidate<'a> {
    pub slice: &'a SwarmSlice,
    pub author_id: &'a str,
    pub candidate_hash: &'a str,
    pub touched_paths: &'a [String],
    pub verdict: Option<&'a AuditVerdict>,
}

/// Validates scope, cross-slice conflicts, and independent audit gates before integration.
pub struct SwarmIntegrator;

impl SwarmIntegrator {
    /// Verifies that all touched paths are within the slice's declared `write_paths`,
    /// that no two candidates conflict on the same path, and that each candidate has an
    /// independent `AuditVerdict::Approved` matching its `candidate_hash`.
    pub fn validate_integration(candidates: &[SliceCandidate<'_>]) -> Result<(), IntegrationError> {
        let mut claimed_paths: Vec<(&str, String)> = Vec::new();

        for candidate in candidates {
            let allowed: Vec<String> = candidate
                .slice
                .write_paths
                .iter()
                .map(|p| normalize_path(p))
                .collect();

            for touched in candidate.touched_paths {
                let norm_touched = normalize_path(touched);
                let in_scope = allowed.iter().any(|a| paths_conflict(a, &norm_touched));
                if !in_scope {
                    return Err(IntegrationError::OutOfScopeWrite {
                        slice_id: candidate.slice.id.clone(),
                        path: touched.clone(),
                    });
                }

                if let Some((other_slice, _)) = claimed_paths
                    .iter()
                    .find(|(_, p)| paths_conflict(p, &norm_touched))
                {
                    return Err(IntegrationError::WriteConflict {
                        slice_a: (*other_slice).to_owned(),
                        slice_b: candidate.slice.id.clone(),
                        path: touched.clone(),
                    });
                }

                claimed_paths.push((candidate.slice.id.as_str(), norm_touched));
            }

            match candidate.verdict {
                Some(AuditVerdict::Approved {
                    auditor_id,
                    candidate_hash,
                }) => {
                    if auditor_id == candidate.author_id {
                        return Err(IntegrationError::SelfApprovalForbidden {
                            slice_id: candidate.slice.id.clone(),
                            auditor_id: auditor_id.clone(),
                        });
                    }
                    if candidate_hash != candidate.candidate_hash {
                        return Err(IntegrationError::CandidateHashMismatch {
                            slice_id: candidate.slice.id.clone(),
                            expected: candidate.candidate_hash.to_owned(),
                            actual: candidate_hash.clone(),
                        });
                    }
                }
                Some(AuditVerdict::Rejected { reason, .. }) => {
                    return Err(IntegrationError::AuditNotApproved {
                        slice_id: candidate.slice.id.clone(),
                        reason: reason.clone(),
                    });
                }
                None => {
                    return Err(IntegrationError::AuditNotApproved {
                        slice_id: candidate.slice.id.clone(),
                        reason: "missing audit verdict".to_owned(),
                    });
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cycle_and_missing_dependency() {
        let cyclic = vec![
            SwarmSlice::new(
                "a",
                "core",
                vec!["b".to_owned()],
                vec!["src/a.rs".to_owned()],
            ),
            SwarmSlice::new(
                "b",
                "core",
                vec!["a".to_owned()],
                vec!["src/b.rs".to_owned()],
            ),
        ];
        assert!(matches!(
            SwarmPlanValidator::validate(&cyclic),
            Err(PlanValidationError::CycleDetected { .. })
        ));

        let missing = vec![SwarmSlice::new(
            "a",
            "core",
            vec!["nonexistent".to_owned()],
            vec!["src/a.rs".to_owned()],
        )];
        assert_eq!(
            SwarmPlanValidator::validate(&missing),
            Err(PlanValidationError::MissingDependency {
                slice_id: "a".to_owned(),
                dependency_id: "nonexistent".to_owned(),
            })
        );
    }

    #[test]
    fn parallelizes_disjoint_writes_and_serializes_shared_write_path() {
        let slices = vec![
            SwarmSlice::new("s1", "core", vec![], vec!["src/a.rs".to_owned()]),
            SwarmSlice::new("s2", "core", vec![], vec!["src/b.rs".to_owned()]),
            SwarmSlice::new("s3", "core", vec![], vec!["src/a.rs".to_owned()]),
        ];
        let mut scheduler = SwarmScheduler::new(slices, 4).expect("valid plan");

        let batch1 = scheduler.next_batch();
        assert_eq!(batch1, vec!["s1", "s2"]);

        scheduler.mark_completed("s1");
        let batch2 = scheduler.next_batch();
        assert_eq!(batch2, vec!["s3"]);
    }

    #[test]
    fn respects_max_concurrency_limit() {
        let slices = vec![
            SwarmSlice::new("s1", "core", vec![], vec!["src/1.rs".to_owned()]),
            SwarmSlice::new("s2", "core", vec![], vec!["src/2.rs".to_owned()]),
            SwarmSlice::new("s3", "core", vec![], vec!["src/3.rs".to_owned()]),
            SwarmSlice::new("s4", "core", vec![], vec!["src/4.rs".to_owned()]),
        ];
        let mut scheduler = SwarmScheduler::new(slices, 2).expect("valid plan");

        let batch1 = scheduler.next_batch();
        assert_eq!(batch1.len(), 2);
        assert_eq!(batch1, vec!["s1", "s2"]);

        assert!(scheduler.next_batch().is_empty());

        scheduler.mark_completed("s1");
        let batch2 = scheduler.next_batch();
        assert_eq!(batch2, vec!["s3"]);
    }

    #[test]
    fn rejects_out_of_scope_write() {
        let slice = SwarmSlice::new("s1", "core", vec![], vec!["src/allowed.rs".to_owned()]);
        let touched = vec!["src/secret.rs".to_owned()];
        let verdict = AuditVerdict::Approved {
            auditor_id: "auditor-1".to_owned(),
            candidate_hash: "hash-1".to_owned(),
        };
        let candidate = SliceCandidate {
            slice: &slice,
            author_id: "author-1",
            candidate_hash: "hash-1",
            touched_paths: &touched,
            verdict: Some(&verdict),
        };

        assert_eq!(
            SwarmIntegrator::validate_integration(&[candidate]),
            Err(IntegrationError::OutOfScopeWrite {
                slice_id: "s1".to_owned(),
                path: "src/secret.rs".to_owned(),
            })
        );
    }

    #[test]
    fn enforces_independent_audit_gate() {
        let slice = SwarmSlice::new("s1", "core", vec![], vec!["src/a.rs".to_owned()]);
        let touched = vec!["src/a.rs".to_owned()];

        let self_approved = AuditVerdict::Approved {
            auditor_id: "author-1".to_owned(),
            candidate_hash: "hash-1".to_owned(),
        };
        let candidate_self = SliceCandidate {
            slice: &slice,
            author_id: "author-1",
            candidate_hash: "hash-1",
            touched_paths: &touched,
            verdict: Some(&self_approved),
        };
        assert!(matches!(
            SwarmIntegrator::validate_integration(&[candidate_self]),
            Err(IntegrationError::SelfApprovalForbidden { .. })
        ));

        let valid_verdict = AuditVerdict::Approved {
            auditor_id: "auditor-2".to_owned(),
            candidate_hash: "hash-1".to_owned(),
        };
        let candidate_valid = SliceCandidate {
            slice: &slice,
            author_id: "author-1",
            candidate_hash: "hash-1",
            touched_paths: &touched,
            verdict: Some(&valid_verdict),
        };
        assert!(SwarmIntegrator::validate_integration(&[candidate_valid]).is_ok());
    }

    #[test]
    fn supports_pause_resume_cancel_and_idempotency() {
        let slices = vec![
            SwarmSlice::new("s1", "core", vec![], vec!["src/a.rs".to_owned()]),
            SwarmSlice::new(
                "s2",
                "core",
                vec!["s1".to_owned()],
                vec!["src/b.rs".to_owned()],
            ),
        ];
        let mut scheduler = SwarmScheduler::new(slices, 2).expect("valid plan");

        assert!(scheduler.record_effect("eff-1"));
        assert!(!scheduler.record_effect("eff-1"));
        assert!(scheduler.has_completed_effect("eff-1"));

        scheduler.pause();
        assert!(scheduler.next_batch().is_empty());

        scheduler.resume();
        assert_eq!(scheduler.next_batch(), vec!["s1"]);

        scheduler.mark_completed("s1");
        scheduler.cancel_all();

        assert_eq!(
            scheduler.slice("s1").map(|s| s.state),
            Some(SliceState::Completed)
        );
        assert_eq!(
            scheduler.slice("s2").map(|s| s.state),
            Some(SliceState::Cancelled)
        );
        assert!(scheduler.next_batch().is_empty());
    }
}
