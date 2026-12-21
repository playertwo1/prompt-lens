//! Core GitHub publish, pull-request merge, and release draft policies (W5).

use std::fmt;

use crate::sha256::sha256_hex;

/// Errors returned by GitHub publish policy validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishPolicyError {
    /// Force-push is strictly forbidden, even in advanced modes.
    ForcePushForbidden,
    /// Direct writes to the repository's default branch are forbidden.
    DefaultBranchProtected { branch: String },
    /// Edit approval does not grant push approval; a distinct push approval hash is required.
    MissingPushApproval,
    /// The approval hash does not match the expected payload hash.
    ApprovalHashMismatch { expected: String, actual: String },
    /// Remote `head_sha` changed between preview and publish.
    RemoteHeadChanged { expected: String, actual: String },
    /// Remote state was uncertain (e.g., timeout) and reconciliation found an existing PR/commit.
    DuplicateOperationDetected { existing_id: String },
    /// Remote reconciliation failed after a timeout/uncertainty.
    RemoteReconciliationFailed { reason: String },
}

impl fmt::Display for PublishPolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForcePushForbidden => write!(f, "force-push is strictly forbidden"),
            Self::DefaultBranchProtected { branch } => {
                write!(f, "direct write to default branch '{branch}' is forbidden")
            }
            Self::MissingPushApproval => {
                write!(f, "push approval is required separately from edit approval")
            }
            Self::ApprovalHashMismatch { expected, actual } => {
                write!(
                    f,
                    "approval hash mismatch: expected {expected}, got {actual}"
                )
            }
            Self::RemoteHeadChanged { expected, actual } => {
                write!(
                    f,
                    "remote head_sha changed: expected {expected}, got {actual}"
                )
            }
            Self::DuplicateOperationDetected { existing_id } => {
                write!(f, "duplicate operation detected on remote: {existing_id}")
            }
            Self::RemoteReconciliationFailed { reason } => {
                write!(f, "remote reconciliation failed: {reason}")
            }
        }
    }
}

impl std::error::Error for PublishPolicyError {}

/// Request parameters for publishing changes to a GitHub branch/PR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishRequest {
    pub default_branch: String,
    pub target_branch: String,
    pub force: bool,
    pub expected_remote_head_sha: String,
    pub edit_approval_hash: Option<String>,
    pub push_approval_hash: Option<String>,
    pub expected_push_hash: String,
}

/// Outcome of querying remote state during publish or timeout reconciliation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemotePublishProbe {
    /// Remote head matches or differs; no duplicate PR/commit exists yet.
    HeadSha(String),
    /// A PR or commit for this operation already exists on the remote.
    AlreadyPublished { existing_id: String },
    /// Remote query timed out or failed.
    Uncertain(String),
}

/// Trait abstracting remote GitHub state queries for publish revalidation.
pub trait RemotePublishInspector {
    fn probe_remote_state(&self, branch: &str) -> RemotePublishProbe;
}

/// Policy enforcing safe GitHub publish semantics.
#[derive(Debug, Default, Clone, Copy)]
pub struct GitHubPublishPolicy;

impl GitHubPublishPolicy {
    /// Validates a publish request against local invariants and remote `head_sha`.
    ///
    /// If `timed_out` is true, queries `inspector` to reconcile remote state and prevent
    /// duplicate PRs or commits.
    pub fn validate_publish<I: RemotePublishInspector>(
        &self,
        req: &PublishRequest,
        inspector: &I,
        timed_out: bool,
    ) -> Result<(), PublishPolicyError> {
        if req.force {
            return Err(PublishPolicyError::ForcePushForbidden);
        }

        if req.target_branch == req.default_branch {
            return Err(PublishPolicyError::DefaultBranchProtected {
                branch: req.target_branch.clone(),
            });
        }

        let push_hash = req
            .push_approval_hash
            .as_deref()
            .ok_or(PublishPolicyError::MissingPushApproval)?;

        // Approving an edit must never implicitly approve a push.
        if req.edit_approval_hash.as_deref() == Some(push_hash)
            && push_hash != req.expected_push_hash
        {
            return Err(PublishPolicyError::MissingPushApproval);
        }

        if push_hash != req.expected_push_hash {
            return Err(PublishPolicyError::ApprovalHashMismatch {
                expected: req.expected_push_hash.clone(),
                actual: push_hash.to_string(),
            });
        }

        match inspector.probe_remote_state(&req.target_branch) {
            RemotePublishProbe::AlreadyPublished { existing_id } => {
                Err(PublishPolicyError::DuplicateOperationDetected { existing_id })
            }
            RemotePublishProbe::Uncertain(reason) => {
                Err(PublishPolicyError::RemoteReconciliationFailed { reason })
            }
            RemotePublishProbe::HeadSha(actual_sha) => {
                if actual_sha != req.expected_remote_head_sha {
                    return Err(PublishPolicyError::RemoteHeadChanged {
                        expected: req.expected_remote_head_sha.clone(),
                        actual: actual_sha,
                    });
                }
                if timed_out {
                    // Reconciled cleanly with matching head and no duplicate found.
                    Ok(())
                } else {
                    Ok(())
                }
            }
        }
    }
}

/// Errors returned by pull-request merge gate validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeGateError {
    /// The pull request has merge conflicts.
    HasConflicts,
    /// One or more required status checks failed or are still pending.
    ChecksFailed { failing_checks: Vec<String> },
    /// The remote `head_sha` does not match the `head_sha` bound to the user's confirmation.
    HeadShaMismatch { confirmed: String, actual: String },
    /// Explicit confirmation bound to `head_sha` is missing.
    MissingExplicitConfirmation,
}

impl fmt::Display for MergeGateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HasConflicts => write!(f, "pull request has merge conflicts"),
            Self::ChecksFailed { failing_checks } => {
                write!(f, "required checks failed: {}", failing_checks.join(", "))
            }
            Self::HeadShaMismatch { confirmed, actual } => {
                write!(
                    f,
                    "head_sha mismatch: confirmed {confirmed}, actual {actual}"
                )
            }
            Self::MissingExplicitConfirmation => {
                write!(f, "explicit confirmation bound to head_sha is required")
            }
        }
    }
}

impl std::error::Error for MergeGateError {}

/// Status of a required CI/Actions check on a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredCheck {
    pub name: String,
    pub passed: bool,
}

/// Snapshot of a pull request's mergeability state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestState {
    pub head_sha: String,
    pub has_conflicts: bool,
    pub required_checks: Vec<RequiredCheck>,
    pub confirmed_head_sha: Option<String>,
}

/// Gate that blocks merging a pull request unless all safety invariants hold.
#[derive(Debug, Default, Clone, Copy)]
pub struct PullRequestMergeGate;

impl PullRequestMergeGate {
    /// Validates whether the pull request may be merged.
    pub fn validate_merge(&self, state: &PullRequestState) -> Result<(), MergeGateError> {
        let confirmed = state
            .confirmed_head_sha
            .as_deref()
            .ok_or(MergeGateError::MissingExplicitConfirmation)?;

        if confirmed != state.head_sha {
            return Err(MergeGateError::HeadShaMismatch {
                confirmed: confirmed.to_string(),
                actual: state.head_sha.clone(),
            });
        }

        if state.has_conflicts {
            return Err(MergeGateError::HasConflicts);
        }

        let failing_checks: Vec<String> = state
            .required_checks
            .iter()
            .filter(|c| !c.passed)
            .map(|c| c.name.clone())
            .collect();

        if !failing_checks.is_empty() {
            return Err(MergeGateError::ChecksFailed { failing_checks });
        }

        Ok(())
    }
}

/// Errors returned by release draft building and artifact checksum verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseDraftError {
    /// Explicit confirmation is required to create a release draft.
    MissingExplicitConfirmation,
    /// Release must always be created with `draft: true` by default.
    NonDraftReleaseForbidden,
    /// Artifact SHA-256 checksum does not match the expected digest.
    ChecksumMismatch {
        artifact_name: String,
        expected: String,
        actual: String,
    },
}

impl fmt::Display for ReleaseDraftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingExplicitConfirmation => {
                write!(
                    f,
                    "explicit confirmation is required to create a release draft"
                )
            }
            Self::NonDraftReleaseForbidden => {
                write!(f, "releases must be created with draft: true")
            }
            Self::ChecksumMismatch {
                artifact_name,
                expected,
                actual,
            } => write!(
                f,
                "SHA-256 mismatch for '{artifact_name}': expected {expected}, got {actual}"
            ),
        }
    }
}

impl std::error::Error for ReleaseDraftError {}

/// Entry used to build a local changelog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangelogEntry {
    pub id: String,
    pub title: String,
}

/// Artifact payload with its expected SHA-256 hex digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseArtifact {
    pub name: String,
    pub bytes: Vec<u8>,
    pub expected_sha256: String,
}

/// Verified release draft payload ready for GitHub API submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseDraft {
    pub tag_name: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
    pub verified_checksums: Vec<(String, String)>,
}

/// Builder for local changelogs and verified `draft: true` GitHub releases.
#[derive(Debug, Default, Clone, Copy)]
pub struct ReleaseDraftBuilder;

impl ReleaseDraftBuilder {
    /// Generates a markdown changelog from local commits or PRs.
    pub fn build_changelog(&self, entries: &[ChangelogEntry]) -> String {
        if entries.is_empty() {
            return String::from("## Changes\n\n- No changes recorded.\n");
        }
        let mut out = String::from("## Changes\n\n");
        for entry in entries {
            out.push_str(&format!("- {} ({})\n", entry.title, entry.id));
        }
        out
    }

    /// Builds a release draft, enforcing `draft: true`, explicit confirmation, and SHA-256
    /// verification for every artifact.
    pub fn build_draft(
        &self,
        tag_name: &str,
        title: &str,
        entries: &[ChangelogEntry],
        artifacts: &[ReleaseArtifact],
        draft: bool,
        explicit_confirmation: bool,
    ) -> Result<ReleaseDraft, ReleaseDraftError> {
        if !explicit_confirmation {
            return Err(ReleaseDraftError::MissingExplicitConfirmation);
        }
        if !draft {
            return Err(ReleaseDraftError::NonDraftReleaseForbidden);
        }

        let mut verified_checksums = Vec::with_capacity(artifacts.len());
        for artifact in artifacts {
            let actual = sha256_hex(&artifact.bytes);
            if !actual.eq_ignore_ascii_case(&artifact.expected_sha256) {
                return Err(ReleaseDraftError::ChecksumMismatch {
                    artifact_name: artifact.name.clone(),
                    expected: artifact.expected_sha256.clone(),
                    actual,
                });
            }
            verified_checksums.push((artifact.name.clone(), actual));
        }

        Ok(ReleaseDraft {
            tag_name: tag_name.to_string(),
            title: title.to_string(),
            body: self.build_changelog(entries),
            draft: true,
            verified_checksums,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockInspector {
        probe: RemotePublishProbe,
    }

    impl RemotePublishInspector for MockInspector {
        fn probe_remote_state(&self, _branch: &str) -> RemotePublishProbe {
            self.probe.clone()
        }
    }

    fn base_publish_request() -> PublishRequest {
        PublishRequest {
            default_branch: String::from("main"),
            target_branch: String::from("feat/w5"),
            force: false,
            expected_remote_head_sha: String::from("abc123"),
            edit_approval_hash: Some(String::from("edit-hash")),
            push_approval_hash: Some(String::from("push-hash")),
            expected_push_hash: String::from("push-hash"),
        }
    }

    #[test]
    fn force_push_is_strictly_forbidden() {
        let mut req = base_publish_request();
        req.force = true;
        let inspector = MockInspector {
            probe: RemotePublishProbe::HeadSha(String::from("abc123")),
        };
        let err = GitHubPublishPolicy
            .validate_publish(&req, &inspector, false)
            .unwrap_err();
        assert_eq!(err, PublishPolicyError::ForcePushForbidden);
    }

    #[test]
    fn default_branch_write_is_forbidden() {
        let mut req = base_publish_request();
        req.target_branch = String::from("main");
        let inspector = MockInspector {
            probe: RemotePublishProbe::HeadSha(String::from("abc123")),
        };
        let err = GitHubPublishPolicy
            .validate_publish(&req, &inspector, false)
            .unwrap_err();
        assert_eq!(
            err,
            PublishPolicyError::DefaultBranchProtected {
                branch: String::from("main"),
            }
        );
    }

    #[test]
    fn edit_approval_does_not_grant_push_approval() {
        let mut req = base_publish_request();
        req.push_approval_hash = None;
        let inspector = MockInspector {
            probe: RemotePublishProbe::HeadSha(String::from("abc123")),
        };
        let err = GitHubPublishPolicy
            .validate_publish(&req, &inspector, false)
            .unwrap_err();
        assert_eq!(err, PublishPolicyError::MissingPushApproval);
    }

    #[test]
    fn remote_head_change_and_timeout_duplicate_are_blocked() {
        let req = base_publish_request();
        let changed = MockInspector {
            probe: RemotePublishProbe::HeadSha(String::from("def456")),
        };
        assert_eq!(
            GitHubPublishPolicy
                .validate_publish(&req, &changed, false)
                .unwrap_err(),
            PublishPolicyError::RemoteHeadChanged {
                expected: String::from("abc123"),
                actual: String::from("def456"),
            }
        );

        let dup = MockInspector {
            probe: RemotePublishProbe::AlreadyPublished {
                existing_id: String::from("PR#42"),
            },
        };
        assert_eq!(
            GitHubPublishPolicy
                .validate_publish(&req, &dup, true)
                .unwrap_err(),
            PublishPolicyError::DuplicateOperationDetected {
                existing_id: String::from("PR#42"),
            }
        );
    }

    #[test]
    fn merge_gate_blocks_conflicts_failing_checks_and_head_mismatch() {
        let gate = PullRequestMergeGate;

        let conflict_state = PullRequestState {
            head_sha: String::from("sha1"),
            has_conflicts: true,
            required_checks: vec![RequiredCheck {
                name: String::from("ci"),
                passed: true,
            }],
            confirmed_head_sha: Some(String::from("sha1")),
        };
        assert_eq!(
            gate.validate_merge(&conflict_state).unwrap_err(),
            MergeGateError::HasConflicts
        );

        let failed_check_state = PullRequestState {
            head_sha: String::from("sha1"),
            has_conflicts: false,
            required_checks: vec![RequiredCheck {
                name: String::from("lint"),
                passed: false,
            }],
            confirmed_head_sha: Some(String::from("sha1")),
        };
        assert_eq!(
            gate.validate_merge(&failed_check_state).unwrap_err(),
            MergeGateError::ChecksFailed {
                failing_checks: vec![String::from("lint")],
            }
        );

        let mismatch_state = PullRequestState {
            head_sha: String::from("sha2"),
            has_conflicts: false,
            required_checks: vec![],
            confirmed_head_sha: Some(String::from("sha1")),
        };
        assert_eq!(
            gate.validate_merge(&mismatch_state).unwrap_err(),
            MergeGateError::HeadShaMismatch {
                confirmed: String::from("sha1"),
                actual: String::from("sha2"),
            }
        );
    }

    #[test]
    fn release_draft_enforces_draft_mode_and_sha256_verification() {
        let builder = ReleaseDraftBuilder;
        let entries = vec![ChangelogEntry {
            id: String::from("#10"),
            title: String::from("Add W5 GitHub ops"),
        }];
        let payload = b"promptlens-release-binary".to_vec();
        let expected_sha = sha256_hex(&payload);

        let ok_draft = builder
            .build_draft(
                "v0.3.0",
                "Release v0.3.0",
                &entries,
                &[ReleaseArtifact {
                    name: String::from("promptlens.exe"),
                    bytes: payload.clone(),
                    expected_sha256: expected_sha.clone(),
                }],
                true,
                true,
            )
            .expect("valid draft should succeed");

        assert!(ok_draft.draft);
        assert!(ok_draft.body.contains("Add W5 GitHub ops (#10)"));
        assert_eq!(
            ok_draft.verified_checksums,
            vec![(String::from("promptlens.exe"), expected_sha)]
        );

        let mismatch_err = builder
            .build_draft(
                "v0.3.0",
                "Release v0.3.0",
                &entries,
                &[ReleaseArtifact {
                    name: String::from("promptlens.exe"),
                    bytes: payload,
                    expected_sha256: String::from(
                        "0000000000000000000000000000000000000000000000000000000000000000",
                    ),
                }],
                true,
                true,
            )
            .unwrap_err();
        assert!(matches!(
            mismatch_err,
            ReleaseDraftError::ChecksumMismatch { .. }
        ));
    }
}
