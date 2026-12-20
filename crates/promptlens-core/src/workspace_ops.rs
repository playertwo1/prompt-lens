use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::context::secrets::redact_secrets;

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Computes a deterministic 64-bit FNV-1a + length content hash as hex.
pub fn content_hash(bytes: &[u8]) -> String {
    const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;

    let mut hash = FNV_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}-{}", bytes.len())
}

/// Proposal for editing a single file inside a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEditProposal {
    pub relative_path: String,
    pub original_content: String,
    pub expected_original_hash: String,
    pub new_content: String,
    pub rationale: String,
    pub selected: bool,
}

impl FileEditProposal {
    /// Creates a new [`FileEditProposal`] and computes `expected_original_hash`
    /// from `original_content`.
    pub fn new(
        relative_path: impl Into<String>,
        original_content: impl Into<String>,
        new_content: impl Into<String>,
        rationale: impl Into<String>,
        selected: bool,
    ) -> Self {
        let original_content = original_content.into();
        let expected_original_hash = content_hash(original_content.as_bytes());
        Self {
            relative_path: relative_path.into(),
            original_content,
            expected_original_hash,
            new_content: new_content.into(),
            rationale: rationale.into(),
            selected,
        }
    }
}

/// Outcome of applying a single [`FileEditProposal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyStatus {
    Applied,
    SkippedUnselected,
    Conflict {
        expected_hash: String,
        actual_hash: String,
    },
    RejectedPathTraversal {
        reason: String,
    },
    IoError {
        message: String,
    },
}

/// Per-file result returned by [`WorkspaceChangesetApplier::apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyItemResult {
    pub relative_path: String,
    pub status: ApplyStatus,
    pub backup_path: Option<PathBuf>,
}

/// Aggregated report for a batch of [`FileEditProposal`] applications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    pub results: Vec<ApplyItemResult>,
    pub applied_count: usize,
    pub conflict_count: usize,
    pub rejected_count: usize,
    pub skipped_count: usize,
}

/// Outcome of restoring a file from its backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreStatus {
    Restored,
    SkippedExternalModification,
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Safely applies selected [`FileEditProposal`]s within a canonical `root_dir`,
/// creating recoverable backups in `backup_dir` and detecting external conflicts.
#[derive(Debug, Clone)]
pub struct WorkspaceChangesetApplier {
    root_dir: PathBuf,
    backup_dir: PathBuf,
}

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

impl WorkspaceChangesetApplier {
    pub fn new(root_dir: impl Into<PathBuf>, backup_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
            backup_dir: backup_dir.into(),
        }
    }

    /// Resolves `relative_path` strictly inside `self.root_dir`, rejecting
    /// absolute paths, `..` traversal, and symlinks/junctions escaping `root_dir`.
    pub fn resolve_safe_path(&self, relative_path: &str) -> Result<PathBuf, String> {
        if relative_path.is_empty() {
            return Err("relative_path cannot be empty".to_owned());
        }
        if relative_path.contains('\0') {
            return Err("relative_path contains null byte".to_owned());
        }
        if relative_path.starts_with('/')
            || relative_path.starts_with('\\')
            || has_windows_drive_prefix(relative_path)
        {
            return Err(format!("absolute path rejected: {relative_path}"));
        }
        let bytes = relative_path.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return Err(format!("absolute path rejected: {relative_path}"));
        }

        let bytes = relative_path.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return Err(format!("absolute path rejected: {relative_path}"));
        }

        if relative_path
            .split(['/', '\\'])
            .any(|segment| segment == "..")
        {
            return Err(format!("path traversal '..' rejected: {relative_path}"));
        }

        let rel = Path::new(relative_path);
        if rel.is_absolute() {
            return Err(format!("absolute path rejected: {relative_path}"));
        }

        for component in rel.components() {
            match component {
                Component::Normal(_) | Component::CurDir => {}
                Component::ParentDir => {
                    return Err(format!("path traversal '..' rejected: {relative_path}"));
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(format!(
                        "non-relative path component rejected: {relative_path}"
                    ));
                }
            }
        }

        let canonical_root = fs::canonicalize(&self.root_dir)
            .map_err(|err| format!("failed to canonicalize root_dir: {err}"))?;
        let candidate = canonical_root.join(rel);

        if candidate.exists() {
            let canonical_target = fs::canonicalize(&candidate)
                .map_err(|err| format!("failed to canonicalize target: {err}"))?;
            if !canonical_target.starts_with(&canonical_root) {
                return Err(format!(
                    "resolved path escapes root_dir: {}",
                    canonical_target.display()
                ));
            }
            return Ok(canonical_target);
        }

        // For non-existent targets, verify the nearest existing ancestor stays inside root_dir.
        let mut ancestor = candidate.parent();
        while let Some(dir) = ancestor {
            if dir.exists() {
                let canonical_ancestor = fs::canonicalize(dir)
                    .map_err(|err| format!("failed to canonicalize ancestor: {err}"))?;
                if !canonical_ancestor.starts_with(&canonical_root) {
                    return Err(format!(
                        "ancestor path escapes root_dir: {}",
                        canonical_ancestor.display()
                    ));
                }
                return Ok(candidate);
            }
            ancestor = dir.parent();
        }

        Err("no existing ancestor directory found".to_owned())
    }

    /// Applies all selected proposals, skipping unselected ones, rejecting path
    /// traversal, preserving externally modified files, and writing backups.
    pub fn apply(&self, proposals: &[FileEditProposal]) -> ApplyReport {
        let mut results = Vec::with_capacity(proposals.len());
        let mut applied_count = 0;
        let mut conflict_count = 0;
        let mut rejected_count = 0;
        let mut skipped_count = 0;

        for proposal in proposals {
            if !proposal.selected {
                skipped_count += 1;
                results.push(ApplyItemResult {
                    relative_path: proposal.relative_path.clone(),
                    status: ApplyStatus::SkippedUnselected,
                    backup_path: None,
                });
                continue;
            }

            let target_path = match self.resolve_safe_path(&proposal.relative_path) {
                Ok(path) => path,
                Err(reason) => {
                    rejected_count += 1;
                    results.push(ApplyItemResult {
                        relative_path: proposal.relative_path.clone(),
                        status: ApplyStatus::RejectedPathTraversal { reason },
                        backup_path: None,
                    });
                    continue;
                }
            };

            let current_bytes = match fs::read(&target_path) {
                Ok(bytes) => bytes,
                Err(err) => {
                    results.push(ApplyItemResult {
                        relative_path: proposal.relative_path.clone(),
                        status: ApplyStatus::IoError {
                            message: format!("failed to read target file: {err}"),
                        },
                        backup_path: None,
                    });
                    continue;
                }
            };

            let actual_hash = content_hash(&current_bytes);
            if actual_hash != proposal.expected_original_hash {
                conflict_count += 1;
                results.push(ApplyItemResult {
                    relative_path: proposal.relative_path.clone(),
                    status: ApplyStatus::Conflict {
                        expected_hash: proposal.expected_original_hash.clone(),
                        actual_hash,
                    },
                    backup_path: None,
                });
                continue;
            }

            let backup_path = self.backup_dir.join(&proposal.relative_path);
            if let Some(parent) = backup_path.parent()
                && let Err(err) = fs::create_dir_all(parent)
            {
                results.push(ApplyItemResult {
                    relative_path: proposal.relative_path.clone(),
                    status: ApplyStatus::IoError {
                        message: format!("failed to create backup directory: {err}"),
                    },
                    backup_path: None,
                });
                continue;
            }

            if let Err(err) = fs::write(&backup_path, &current_bytes) {
                results.push(ApplyItemResult {
                    relative_path: proposal.relative_path.clone(),
                    status: ApplyStatus::IoError {
                        message: format!("failed to write backup: {err}"),
                    },
                    backup_path: None,
                });
                continue;
            }

            if let Err(err) = fs::write(&target_path, proposal.new_content.as_bytes()) {
                results.push(ApplyItemResult {
                    relative_path: proposal.relative_path.clone(),
                    status: ApplyStatus::IoError {
                        message: format!("failed to write target file: {err}"),
                    },
                    backup_path: Some(backup_path),
                });
                continue;
            }

            // Re-read and verify written content.
            match fs::read(&target_path) {
                Ok(reread)
                    if content_hash(&reread) == content_hash(proposal.new_content.as_bytes()) =>
                {
                    applied_count += 1;
                    results.push(ApplyItemResult {
                        relative_path: proposal.relative_path.clone(),
                        status: ApplyStatus::Applied,
                        backup_path: Some(backup_path),
                    });
                }
                Ok(_) => {
                    results.push(ApplyItemResult {
                        relative_path: proposal.relative_path.clone(),
                        status: ApplyStatus::IoError {
                            message: "post-write verification hash mismatch".to_owned(),
                        },
                        backup_path: Some(backup_path),
                    });
                }
                Err(err) => {
                    results.push(ApplyItemResult {
                        relative_path: proposal.relative_path.clone(),
                        status: ApplyStatus::IoError {
                            message: format!("failed to re-read target file: {err}"),
                        },
                        backup_path: Some(backup_path),
                    });
                }
            }
        }

        ApplyReport {
            results,
            applied_count,
            conflict_count,
            rejected_count,
            skipped_count,
        }
    }

    /// Restores `relative_path` from `backup_dir` only if the current file still
    /// matches `expected_applied_hash`, avoiding overwriting posterior work.
    pub fn restore_backup(
        &self,
        relative_path: &str,
        expected_applied_hash: &str,
    ) -> Result<RestoreStatus, String> {
        let target_path = self.resolve_safe_path(relative_path)?;
        let current_bytes =
            fs::read(&target_path).map_err(|err| format!("failed to read target file: {err}"))?;

        if content_hash(&current_bytes) != expected_applied_hash {
            return Ok(RestoreStatus::SkippedExternalModification);
        }

        let backup_path = self.backup_dir.join(relative_path);
        let backup_bytes =
            fs::read(&backup_path).map_err(|err| format!("failed to read backup file: {err}"))?;
        fs::write(&target_path, backup_bytes)
            .map_err(|err| format!("failed to restore target file: {err}"))?;

        Ok(RestoreStatus::Restored)
    }
}

/// Specification for a restricted local task executed on a disposable copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalTaskSpec {
    pub tool: String,
    pub args: Vec<String>,
    pub timeout_ms: u64,
}

/// Errors produced by [`RestrictedTaskRunner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskError {
    CommandBlocked { command: String },
    Timeout { timeout_ms: u64 },
    IoError(String),
}

/// Output captured from a restricted local task, with secrets redacted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

/// Disposable copy of a workspace directory that is removed on `Drop`.
struct DisposableWorkspace {
    path: PathBuf,
}

impl DisposableWorkspace {
    fn from_dir(source_dir: &Path) -> Result<Self, TaskError> {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let sandbox_dir = std::env::temp_dir().join(format!(
            "promptlens-sandbox-{}-{unique}",
            std::process::id()
        ));
        copy_dir_recursive(source_dir, &sandbox_dir).map_err(|err| {
            TaskError::IoError(format!("failed to create disposable copy: {err}"))
        })?;
        Ok(Self { path: sandbox_dir })
    }
}

impl Drop for DisposableWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Runs a restricted catalog of local verification tools (`format_check`,
/// `syntax_check`, `assertion_check`) on a disposable workspace copy.
#[derive(Debug, Clone)]
pub struct RestrictedTaskRunner {
    source_dir: PathBuf,
}

impl RestrictedTaskRunner {
    pub fn new(source_dir: impl Into<PathBuf>) -> Self {
        Self {
            source_dir: source_dir.into(),
        }
    }

    /// Executes `spec` if its `tool` is in the allowed catalog, blocking any
    /// arbitrary shell or unapproved command.
    pub fn run(&self, spec: &LocalTaskSpec) -> Result<TaskOutput, TaskError> {
        let (program, fixed_args): (&str, Vec<&str>) = match spec.tool.as_str() {
            "format_check" => ("rustfmt", vec!["--check"]),
            "syntax_check" => ("cargo", vec!["check", "--offline"]),
            "assertion_check" => ("cargo", vec!["test", "--offline"]),
            _ => {
                return Err(TaskError::CommandBlocked {
                    command: spec.tool.clone(),
                });
            }
        };

        let sandbox = DisposableWorkspace::from_dir(&self.source_dir)?;

        let mut command = Command::new(program);
        command
            .args(&fixed_args)
            .args(&spec.args)
            .current_dir(&sandbox.path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command
            .spawn()
            .map_err(|err| TaskError::IoError(format!("failed to spawn {program}: {err}")))?;

        let timeout = Duration::from_millis(spec.timeout_ms.max(1));
        let start = Instant::now();

        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut stdout_raw = String::new();
                    let mut stderr_raw = String::new();
                    if let Some(mut out) = child.stdout.take() {
                        let _ = out.read_to_string(&mut stdout_raw);
                    }
                    if let Some(mut err) = child.stderr.take() {
                        let _ = err.read_to_string(&mut stderr_raw);
                    }

                    return Ok(TaskOutput {
                        exit_code: status.code().unwrap_or(-1),
                        stdout: redact_secrets(&stdout_raw),
                        stderr: redact_secrets(&stderr_raw),
                        timed_out: false,
                    });
                }
                Ok(None) => {
                    if start.elapsed() >= timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(TaskError::Timeout {
                            timeout_ms: spec.timeout_ms,
                        });
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(err) => {
                    let _ = child.kill();
                    return Err(TaskError::IoError(format!(
                        "failed waiting for {program}: {err}"
                    )));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn rejects_path_traversal_and_absolute_paths() {
        let root = TempDir::new().expect("temp root");
        let backup = TempDir::new().expect("temp backup");
        let applier = WorkspaceChangesetApplier::new(root.path(), backup.path());

        let proposals = vec![
            FileEditProposal::new("../escape.txt", "a", "b", "traversal", true),
            FileEditProposal::new("/etc/passwd", "a", "b", "abs unix", true),
            FileEditProposal::new("C:\\Windows\\system.ini", "a", "b", "abs win", true),
        ];

        let report = applier.apply(&proposals);
        assert_eq!(report.rejected_count, 3);
        assert_eq!(report.applied_count, 0);
        for item in &report.results {
            assert!(matches!(
                item.status,
                ApplyStatus::RejectedPathTraversal { .. }
            ));
        }
    }

    #[test]
    fn applies_selected_skips_unselected_detects_conflict_and_restores_backup() {
        let root = TempDir::new().expect("temp root");
        let backup = TempDir::new().expect("temp backup");

        let file_a = root.path().join("a.txt");
        let file_b = root.path().join("b.txt");
        let file_c = root.path().join("c.txt");
        fs::write(&file_a, "alpha v1").expect("write a");
        fs::write(&file_b, "beta v1").expect("write b");
        fs::write(&file_c, "gamma external").expect("write c");

        let applier = WorkspaceChangesetApplier::new(root.path(), backup.path());
        let proposals = vec![
            FileEditProposal::new("a.txt", "alpha v1", "alpha v2", "update a", true),
            FileEditProposal::new("b.txt", "beta v1", "beta v2", "skip b", false),
            FileEditProposal::new("c.txt", "gamma v1", "gamma v2", "conflict c", true),
        ];

        let report = applier.apply(&proposals);
        assert_eq!(report.applied_count, 1);
        assert_eq!(report.skipped_count, 1);
        assert_eq!(report.conflict_count, 1);

        assert_eq!(fs::read_to_string(&file_a).expect("read a"), "alpha v2");
        assert_eq!(fs::read_to_string(&file_b).expect("read b"), "beta v1");
        assert_eq!(
            fs::read_to_string(&file_c).expect("read c"),
            "gamma external"
        );

        // Restore a.txt using its applied hash.
        let applied_hash = content_hash(b"alpha v2");
        let restore = applier
            .restore_backup("a.txt", &applied_hash)
            .expect("restore a");
        assert_eq!(restore, RestoreStatus::Restored);
        assert_eq!(
            fs::read_to_string(&file_a).expect("read restored a"),
            "alpha v1"
        );

        // If a.txt is modified externally after apply, restore_backup must not overwrite it.
        fs::write(&file_a, "posterior work").expect("write posterior");
        let skipped = applier
            .restore_backup("a.txt", &applied_hash)
            .expect("skip restore");
        assert_eq!(skipped, RestoreStatus::SkippedExternalModification);
        assert_eq!(
            fs::read_to_string(&file_a).expect("read posterior"),
            "posterior work"
        );
    }

    #[test]
    fn restricted_runner_blocks_shell_preserves_original_and_redacts_secrets() {
        let root = TempDir::new().expect("temp root");
        let sample = root.path().join("sample.rs");
        fs::write(&sample, "fn main() {}\n").expect("write sample");

        let runner = RestrictedTaskRunner::new(root.path());

        let blocked = runner.run(&LocalTaskSpec {
            tool: "bash".to_owned(),
            args: vec!["-c".to_owned(), "echo hi".to_owned()],
            timeout_ms: 2_000,
        });
        assert_eq!(
            blocked,
            Err(TaskError::CommandBlocked {
                command: "bash".to_owned()
            })
        );

        let ok = runner.run(&LocalTaskSpec {
            tool: "format_check".to_owned(),
            args: vec!["sample.rs".to_owned()],
            timeout_ms: 5_000,
        });
        let output = ok.expect("format_check should run");
        assert_eq!(output.exit_code, 0);
        assert!(!output.timed_out);
        assert_eq!(
            fs::read_to_string(&sample).expect("read sample"),
            "fn main() {}\n"
        );

        // Verify secret redaction helper works on task output strings.
        let redacted = redact_secrets("token=ghp_123456789012345678901234567890123456");
        assert!(!redacted.contains("ghp_123456789012345678901234567890123456"));
    }
}
