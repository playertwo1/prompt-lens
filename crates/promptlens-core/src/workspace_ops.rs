use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::context::files::WALK_SKIP;
use crate::context::secrets::redact_secrets;

/// Maximum bytes captured per child output stream (stdout / stderr).
const MAX_CAPTURE_BYTES: usize = 1024 * 1024;

static SANDBOX_COUNTER: AtomicU64 = AtomicU64::new(0);

fn has_windows_drive_prefix(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn normalize_relative_path(relative_path: &str) -> Result<PathBuf, String> {
    if relative_path.is_empty() {
        return Err("relative_path cannot be empty".to_owned());
    }
    if relative_path.contains('\0') {
        return Err("relative_path contains null byte".to_owned());
    }
    if relative_path.starts_with('/') || relative_path.starts_with('\\') {
        return Err(format!("absolute path rejected: {relative_path}"));
    }
    if has_windows_drive_prefix(relative_path) {
        return Err(format!("windows drive prefix rejected: {relative_path}"));
    }

    let mut normalized = PathBuf::new();
    for segment in relative_path.split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(format!("path traversal '..' rejected: {relative_path}"));
        }
        if normalized.as_os_str().is_empty() && has_windows_drive_prefix(segment) {
            return Err(format!("windows drive prefix rejected: {relative_path}"));
        }
        normalized.push(segment);
    }

    if normalized.as_os_str().is_empty() {
        return Err(format!(
            "relative_path must reference a file inside root_dir: {relative_path}"
        ));
    }
    if normalized.is_absolute() {
        return Err(format!("absolute path rejected: {relative_path}"));
    }

    for component in normalized.components() {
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

    Ok(normalized)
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

/// Safely applies selected [`FileEditProposal`]s within a canonical `root_dir`,
/// creating recoverable backups in `backup_dir` and detecting external conflicts.
#[derive(Debug, Clone)]
pub struct WorkspaceChangesetApplier {
    root_dir: PathBuf,
    backup_dir: PathBuf,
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
        self.resolve_safe_paths(relative_path)
            .map(|(target_path, _)| target_path)
    }

    fn resolve_safe_paths(&self, relative_path: &str) -> Result<(PathBuf, PathBuf), String> {
        let normalized_rel = normalize_relative_path(relative_path)?;

        let canonical_root = fs::canonicalize(&self.root_dir)
            .map_err(|err| format!("failed to canonicalize root_dir: {err}"))?;
        let candidate = canonical_root.join(&normalized_rel);

        if candidate.exists() {
            let canonical_target = fs::canonicalize(&candidate)
                .map_err(|err| format!("failed to canonicalize target: {err}"))?;
            if !canonical_target.starts_with(&canonical_root) {
                return Err(format!(
                    "resolved path escapes root_dir: {}",
                    canonical_target.display()
                ));
            }
            return Ok((canonical_target, normalized_rel));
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
                return Ok((candidate, normalized_rel));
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

            let (target_path, normalized_rel) =
                match self.resolve_safe_paths(&proposal.relative_path) {
                    Ok(paths) => paths,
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

            let backup_path = self.backup_dir.join(&normalized_rel);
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
        let (target_path, normalized_rel) = self.resolve_safe_paths(relative_path)?;
        let current_bytes =
            fs::read(&target_path).map_err(|err| format!("failed to read target file: {err}"))?;

        if content_hash(&current_bytes) != expected_applied_hash {
            return Ok(RestoreStatus::SkippedExternalModification);
        }

        let backup_path = self.backup_dir.join(&normalized_rel);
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
        let pid = std::process::id();
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_root = std::env::temp_dir();

        let mut sandbox_dir = None;
        for _ in 0..64 {
            let seq = SANDBOX_COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = temp_root.join(format!("promptlens-sandbox-{pid}-{timestamp}-{seq}"));
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    sandbox_dir = Some(candidate);
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => {
                    return Err(TaskError::IoError(format!(
                        "failed to create disposable directory: {err}"
                    )));
                }
            }
        }

        let sandbox_dir = sandbox_dir.ok_or_else(|| {
            TaskError::IoError("failed to allocate unique disposable directory".to_owned())
        })?;

        let workspace = Self { path: sandbox_dir };
        copy_dir_recursive(source_dir, &workspace.path).map_err(|err| {
            TaskError::IoError(format!("failed to create disposable copy: {err}"))
        })?;
        Ok(workspace)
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
        if file_type.is_symlink() {
            continue;
        }
        let file_name = entry.file_name();
        let target = dst.join(&file_name);
        if file_type.is_dir() {
            if file_name
                .to_str()
                .is_some_and(|name| WALK_SKIP.contains(&name))
            {
                continue;
            }
            copy_dir_recursive(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

struct BoundedReader {
    rx: mpsc::Receiver<Vec<u8>>,
}

fn spawn_bounded_reader<R: Read + Send + 'static>(
    mut reader: R,
    max_bytes: usize,
) -> BoundedReader {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut captured = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if captured.len() < max_bytes {
                        let remaining = max_bytes - captured.len();
                        let to_copy = n.min(remaining);
                        captured.extend_from_slice(&chunk[..to_copy]);
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let _ = tx.send(captured);
    });
    BoundedReader { rx }
}

#[cfg(test)]
fn join_reader(handle: Option<BoundedReader>) -> Vec<u8> {
    handle
        .and_then(|reader| reader.rx.recv().ok())
        .unwrap_or_default()
}

fn collect_reader_until(reader: Option<BoundedReader>, deadline: Instant) -> Option<Vec<u8>> {
    let Some(reader) = reader else {
        return Some(Vec::new());
    };
    let remaining = deadline.saturating_duration_since(Instant::now());
    match reader.rx.recv_timeout(remaining) {
        Ok(bytes) => Some(bytes),
        Err(mpsc::RecvTimeoutError::Timeout) => None,
        Err(mpsc::RecvTimeoutError::Disconnected) => Some(Vec::new()),
    }
}

#[cfg(unix)]
struct ProcessTreeGuard {
    pgid: Option<i32>,
}

#[cfg(unix)]
impl ProcessTreeGuard {
    fn configure_command(command: &mut Command) {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }

    fn attach(child: &Child) -> Self {
        let pgid = i32::try_from(child.id()).ok().filter(|&pid| pid > 0);
        Self { pgid }
    }

    fn terminate_group(&self) {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        const SIGKILL: i32 = 9;
        if let Some(pgid) = self.pgid {
            // SAFETY: `pgid` is the dedicated process group ID created via
            // `CommandExt::process_group(0)` for this child process tree.
            unsafe {
                kill(-pgid, SIGKILL);
            }
        }
    }

    fn terminate(&self, child: &mut Child) {
        self.terminate_group();
        let _ = child.kill();
    }
}

#[cfg(windows)]
struct ProcessTreeGuard {
    job: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl ProcessTreeGuard {
    fn configure_command(_command: &mut Command) {}

    fn attach(child: &Child) -> Self {
        use std::ffi::c_void;
        use std::os::windows::io::AsRawHandle as _;
        use std::ptr::{null, null_mut};

        const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;
        const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;

        #[repr(C)]
        #[derive(Default)]
        struct JobObjectBasicLimitInformation {
            _per_process_user_time_limit: i64,
            _per_job_user_time_limit: i64,
            limit_flags: u32,
            _minimum_working_set_size: usize,
            _maximum_working_set_size: usize,
            _active_process_limit: u32,
            _affinity: usize,
            _priority_class: u32,
            _scheduling_class: u32,
        }

        #[repr(C)]
        #[derive(Default)]
        struct JobObjectExtendedLimitInformation {
            basic_limit_information: JobObjectBasicLimitInformation,
            _io_info: [u64; 6],
            _process_memory_limit: usize,
            _job_memory_limit: usize,
            _peak_process_memory_used: usize,
            _peak_job_memory_used: usize,
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateJobObjectW(
                lp_job_attributes: *const c_void,
                lp_name: *const u16,
            ) -> *mut c_void;
            fn SetInformationJobObject(
                h_job: *mut c_void,
                job_object_information_class: u32,
                lp_job_object_information: *const c_void,
                cb_job_object_information_length: u32,
            ) -> i32;
            fn AssignProcessToJobObject(h_job: *mut c_void, h_process: *mut c_void) -> i32;
            fn CloseHandle(h_object: *mut c_void) -> i32;
        }

        // SAFETY: Creating an unnamed job object with default security attributes.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        if job.is_null() {
            return Self { job: null_mut() };
        }

        let mut info = JobObjectExtendedLimitInformation::default();
        info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        // SAFETY: `job` is a valid Job Object handle and `info` matches
        // `JOBOBJECT_EXTENDED_LIMIT_INFORMATION` layout and size.
        let configured = unsafe {
            SetInformationJobObject(
                job,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                (&raw const info).cast::<c_void>(),
                size_of::<JobObjectExtendedLimitInformation>() as u32,
            )
        };
        if configured == 0 {
            // SAFETY: `job` is an open handle owned by this guard.
            unsafe {
                CloseHandle(job);
            }
            return Self { job: null_mut() };
        }

        // SAFETY: `job` is a valid Job Object handle and `child.as_raw_handle()` is the
        // live process handle owned by `child`.
        let assigned = unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) };
        if assigned == 0 {
            // SAFETY: `job` is an open handle owned by this guard.
            unsafe {
                CloseHandle(job);
            }
            return Self { job: null_mut() };
        }

        Self { job }
    }

    fn terminate_group(&self) {
        use std::ffi::c_void;

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn TerminateJobObject(h_job: *mut c_void, u_exit_code: u32) -> i32;
        }

        if !self.job.is_null() {
            // SAFETY: `self.job` is a valid Job Object handle owned by this guard.
            unsafe {
                TerminateJobObject(self.job, 1);
            }
        }
    }

    fn terminate(&self, child: &mut Child) {
        self.terminate_group();
        let _ = child.kill();
    }
}

#[cfg(windows)]
impl Drop for ProcessTreeGuard {
    fn drop(&mut self) {
        use std::ffi::c_void;

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CloseHandle(h_object: *mut c_void) -> i32;
        }

        if !self.job.is_null() {
            // SAFETY: `self.job` is a valid Job Object handle owned by this guard.
            unsafe {
                CloseHandle(self.job);
            }
            self.job = std::ptr::null_mut();
        }
    }
}

#[cfg(not(any(unix, windows)))]
struct ProcessTreeGuard;

#[cfg(not(any(unix, windows)))]
impl ProcessTreeGuard {
    fn configure_command(_command: &mut Command) {}

    fn attach(_child: &Child) -> Self {
        Self
    }

    fn terminate_group(&self) {}

    fn terminate(&self, child: &mut Child) {
        let _ = child.kill();
    }
}

fn run_command_with_timeout(
    mut command: Command,
    program: &str,
    timeout_ms: u64,
) -> Result<TaskOutput, TaskError> {
    ProcessTreeGuard::configure_command(&mut command);

    let mut child = command
        .spawn()
        .map_err(|err| TaskError::IoError(format!("failed to spawn {program}: {err}")))?;
    let process_tree = ProcessTreeGuard::attach(&child);

    let stdout_handle = child
        .stdout
        .take()
        .map(|out| spawn_bounded_reader(out, MAX_CAPTURE_BYTES));
    let stderr_handle = child
        .stderr
        .take()
        .map(|err| spawn_bounded_reader(err, MAX_CAPTURE_BYTES));

    let timeout = Duration::from_millis(timeout_ms.max(1));
    let start = Instant::now();
    let deadline = start + timeout;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let Some(stdout_bytes) = collect_reader_until(stdout_handle, deadline) else {
                    process_tree.terminate_group();
                    return Err(TaskError::Timeout { timeout_ms });
                };
                let Some(stderr_bytes) = collect_reader_until(stderr_handle, deadline) else {
                    process_tree.terminate_group();
                    return Err(TaskError::Timeout { timeout_ms });
                };
                let stdout_raw = String::from_utf8_lossy(&stdout_bytes);
                let stderr_raw = String::from_utf8_lossy(&stderr_bytes);

                return Ok(TaskOutput {
                    exit_code: status.code().unwrap_or(-1),
                    stdout: redact_secrets(&stdout_raw),
                    stderr: redact_secrets(&stderr_raw),
                    timed_out: false,
                });
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    process_tree.terminate(&mut child);
                    let _ = child.wait();
                    drop(stdout_handle);
                    drop(stderr_handle);
                    return Err(TaskError::Timeout { timeout_ms });
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                process_tree.terminate(&mut child);
                let _ = child.wait();
                drop(stdout_handle);
                drop(stderr_handle);
                return Err(TaskError::IoError(format!(
                    "failed waiting for {program}: {err}"
                )));
            }
        }
    }
}

fn blocked_arg_error(tool: &str, arg: &str) -> TaskError {
    TaskError::CommandBlocked {
        command: format!("{tool} {arg}"),
    }
}

fn is_safe_package_spec(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.contains("..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'@' | b':'))
}

fn is_safe_target_name(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn is_safe_features_list(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.contains("..")
        && value.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b',' | b' ' | b'/' | b'+')
        })
}

fn is_positive_integer(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && value.parse::<usize>().is_ok_and(|n| n > 0)
}

fn is_safe_color(value: &str) -> bool {
    matches!(value, "auto" | "always" | "never")
}

fn is_safe_message_format(value: &str) -> bool {
    matches!(
        value,
        "human"
            | "short"
            | "json"
            | "json-diagnostic-short"
            | "json-diagnostic-rendered-ansi"
            | "json-render-diagnostics"
    )
}

fn is_safe_test_filter(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.starts_with('+')
        && !value.contains("..")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.'))
}

fn validate_cargo_flag_value(flag: &str, value: &str) -> bool {
    match flag {
        "-p" | "--package" => is_safe_package_spec(value),
        "--bin" | "--example" | "--test" | "--bench" => is_safe_target_name(value),
        "-F" | "--features" => is_safe_features_list(value),
        "-j" | "--jobs" => is_positive_integer(value),
        "--message-format" => is_safe_message_format(value),
        "--color" => is_safe_color(value),
        _ => false,
    }
}

fn validate_libtest_flag_value(flag: &str, value: &str) -> bool {
    match flag {
        "--test-threads" => is_positive_integer(value),
        "--skip" => is_safe_test_filter(value),
        "--color" => is_safe_color(value),
        "--format" => matches!(value, "pretty" | "terse"),
        _ => false,
    }
}

fn validate_task_args(tool: &str, args: &[String]) -> Result<Vec<OsString>, TaskError> {
    match tool {
        "format_check" => {
            if args.is_empty() {
                return Ok(Vec::new());
            }
            let mut validated = Vec::with_capacity(args.len() + 1);
            validated.push(OsString::from("--"));
            for arg in args {
                if arg.starts_with('-') {
                    return Err(blocked_arg_error(tool, arg));
                }
                let normalized =
                    normalize_relative_path(arg).map_err(|_| blocked_arg_error(tool, arg))?;
                validated.push(normalized.into_os_string());
            }
            Ok(validated)
        }
        "syntax_check" | "assertion_check" => {
            let is_assertion = tool == "assertion_check";
            let mut validated = Vec::with_capacity(args.len());
            let mut in_libtest = false;
            let mut i = 0;

            while i < args.len() {
                let arg = &args[i];
                if arg.contains('\0') {
                    return Err(blocked_arg_error(tool, arg));
                }

                if in_libtest {
                    if let Some((flag, value)) = arg.split_once('=') {
                        if !validate_libtest_flag_value(flag, value) {
                            return Err(blocked_arg_error(tool, arg));
                        }
                        validated.push(OsString::from(arg));
                        i += 1;
                        continue;
                    }

                    match arg.as_str() {
                        "--nocapture" | "--exact" | "--ignored" | "--include-ignored"
                        | "--list" | "--quiet" | "-q" | "--show-output" => {
                            validated.push(OsString::from(arg));
                            i += 1;
                        }
                        "--test-threads" | "--skip" | "--color" | "--format" => {
                            let Some(value) = args.get(i + 1) else {
                                return Err(blocked_arg_error(tool, arg));
                            };
                            if !validate_libtest_flag_value(arg, value) {
                                return Err(blocked_arg_error(tool, value));
                            }
                            validated.push(OsString::from(arg));
                            validated.push(OsString::from(value));
                            i += 2;
                        }
                        _ if !arg.starts_with('-') && is_safe_test_filter(arg) => {
                            validated.push(OsString::from(arg));
                            i += 1;
                        }
                        _ => return Err(blocked_arg_error(tool, arg)),
                    }
                    continue;
                }

                if arg == "--" {
                    if !is_assertion {
                        return Err(blocked_arg_error(tool, arg));
                    }
                    in_libtest = true;
                    validated.push(OsString::from(arg));
                    i += 1;
                    continue;
                }

                if let Some((flag, value)) = arg.split_once('=') {
                    if !validate_cargo_flag_value(flag, value) {
                        return Err(blocked_arg_error(tool, arg));
                    }
                    validated.push(OsString::from(arg));
                    i += 1;
                    continue;
                }

                match arg.as_str() {
                    "--workspace"
                    | "--all-targets"
                    | "--lib"
                    | "--bins"
                    | "--tests"
                    | "--examples"
                    | "--benches"
                    | "--all-features"
                    | "--no-default-features"
                    | "--release"
                    | "--locked"
                    | "--frozen"
                    | "--quiet"
                    | "-q"
                    | "--verbose"
                    | "-v" => {
                        validated.push(OsString::from(arg));
                        i += 1;
                    }
                    "--no-fail-fast" | "--no-run" | "--doc" if is_assertion => {
                        validated.push(OsString::from(arg));
                        i += 1;
                    }
                    "-p" | "--package" | "--bin" | "--example" | "--test" | "--bench" | "-F"
                    | "--features" | "-j" | "--jobs" | "--message-format" | "--color" => {
                        let Some(value) = args.get(i + 1) else {
                            return Err(blocked_arg_error(tool, arg));
                        };
                        if !validate_cargo_flag_value(arg, value) {
                            return Err(blocked_arg_error(tool, value));
                        }
                        validated.push(OsString::from(arg));
                        validated.push(OsString::from(value));
                        i += 2;
                    }
                    _ if is_assertion && !arg.starts_with('-') && is_safe_test_filter(arg) => {
                        validated.push(OsString::from(arg));
                        i += 1;
                    }
                    _ => return Err(blocked_arg_error(tool, arg)),
                }
            }

            Ok(validated)
        }
        _ => Err(TaskError::CommandBlocked {
            command: tool.to_owned(),
        }),
    }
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

        let validated_args = validate_task_args(&spec.tool, &spec.args)?;
        let sandbox = DisposableWorkspace::from_dir(&self.source_dir)?;

        let mut command = Command::new(program);
        command
            .args(&fixed_args)
            .args(&validated_args)
            .current_dir(&sandbox.path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        run_command_with_timeout(command, program, spec.timeout_ms)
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

    #[test]
    fn rejects_portable_traversal_drive_and_unc_paths() {
        let root = TempDir::new().expect("temp root");
        let backup = TempDir::new().expect("temp backup");
        let applier = WorkspaceChangesetApplier::new(root.path(), backup.path());

        let unsafe_paths = [
            "",
            ".",
            "./",
            "a\0b.txt",
            "../escape.txt",
            "..\\escape.txt",
            "nested\\..\\..\\escape.txt",
            "/etc/passwd",
            "\\Windows\\system.ini",
            "\\\\server\\share\\file.txt",
            "//server/share/file.txt",
            "C:\\Windows\\system.ini",
            "c:/Windows/system.ini",
            "C:relative.txt",
            "./C:/Windows/system.ini",
        ];

        for path in unsafe_paths {
            assert!(
                applier.resolve_safe_path(path).is_err(),
                "expected unsafe path to be rejected: {path:?}"
            );
        }

        let proposals: Vec<_> = unsafe_paths
            .iter()
            .map(|p| FileEditProposal::new(*p, "a", "b", "unsafe", true))
            .collect();
        let report = applier.apply(&proposals);
        assert_eq!(report.rejected_count, unsafe_paths.len());
        assert_eq!(report.applied_count, 0);
        for item in &report.results {
            assert!(
                matches!(item.status, ApplyStatus::RejectedPathTraversal { .. }),
                "expected RejectedPathTraversal for {:?}",
                item.relative_path
            );
        }
    }

    #[test]
    fn apply_and_restore_use_normalized_backup_path() {
        let root = TempDir::new().expect("temp root");
        let backup = TempDir::new().expect("temp backup");
        let nested_dir = root.path().join("src");
        fs::create_dir_all(&nested_dir).expect("create nested dir");
        let target = nested_dir.join("lib.rs");
        fs::write(&target, "pub fn v1() {}\n").expect("write target");

        let applier = WorkspaceChangesetApplier::new(root.path(), backup.path());
        let report = applier.apply(&[FileEditProposal::new(
            "./src\\lib.rs",
            "pub fn v1() {}\n",
            "pub fn v2() {}\n",
            "normalized backup test",
            true,
        )]);
        assert_eq!(report.applied_count, 1);
        let expected_backup = backup.path().join("src").join("lib.rs");
        assert_eq!(report.results[0].backup_path, Some(expected_backup.clone()));
        assert_eq!(
            fs::read_to_string(&expected_backup).expect("read backup"),
            "pub fn v1() {}\n"
        );

        let applied_hash = content_hash(b"pub fn v2() {}\n");
        let status = applier
            .restore_backup("src\\lib.rs", &applied_hash)
            .expect("restore via backslash path");
        assert_eq!(status, RestoreStatus::Restored);
        assert_eq!(
            fs::read_to_string(&target).expect("read restored target"),
            "pub fn v1() {}\n"
        );
    }

    #[test]
    fn disposable_workspace_skips_excluded_dirs_and_creates_unique_dirs() {
        let source = TempDir::new().expect("temp source");
        fs::create_dir_all(source.path().join("src")).expect("create src");
        fs::write(source.path().join("src/main.rs"), "fn main() {}\n").expect("write main.rs");

        for excluded in [".git", "target", "node_modules"] {
            let dir = source.path().join(excluded);
            fs::create_dir_all(&dir).expect("create excluded dir");
            fs::write(dir.join("artifact.bin"), "heavy data").expect("write excluded file");
        }

        #[cfg(unix)]
        {
            let outside = TempDir::new().expect("temp outside");
            let secret = outside.path().join("outside.txt");
            fs::write(&secret, "do not copy").expect("write outside");
            std::os::unix::fs::symlink(&secret, source.path().join("link.txt"))
                .expect("create file symlink");
            std::os::unix::fs::symlink(outside.path(), source.path().join("link_dir"))
                .expect("create dir symlink");
        }

        let ws1 = DisposableWorkspace::from_dir(source.path()).expect("workspace 1");
        let ws2 = DisposableWorkspace::from_dir(source.path()).expect("workspace 2");
        assert_ne!(ws1.path, ws2.path);

        assert!(ws1.path.join("src/main.rs").is_file());
        assert!(!ws1.path.join(".git").exists());
        assert!(!ws1.path.join("target").exists());
        assert!(!ws1.path.join("node_modules").exists());
        #[cfg(unix)]
        {
            assert!(!ws1.path.join("link.txt").exists());
            assert!(!ws1.path.join("link_dir").exists());
        }
    }

    #[test]
    fn restricted_runner_handles_large_stdout_and_stderr_without_deadlock() {
        let root = TempDir::new().expect("temp crate root");
        fs::create_dir_all(root.path().join("src")).expect("create src");
        fs::write(
            root.path().join("Cargo.toml"),
            "[package]\nname = \"noisy-check\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .expect("write Cargo.toml");
        fs::write(
            root.path().join("src/lib.rs"),
            r#"
#[test]
fn emits_over_128kib_on_stdout_and_stderr() {
    use std::io::Write;
    let chunk = "A".repeat(4096);
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    for _ in 0..40 {
        writeln!(out, "{chunk}").unwrap();
        writeln!(err, "{chunk}").unwrap();
    }
    writeln!(out, "token=ghp_123456789012345678901234567890123456").unwrap();
    out.flush().unwrap();
    err.flush().unwrap();
}
"#,
        )
        .expect("write src/lib.rs");

        let runner = RestrictedTaskRunner::new(root.path());
        let output = runner
            .run(&LocalTaskSpec {
                tool: "assertion_check".to_owned(),
                args: vec!["--".to_owned(), "--nocapture".to_owned()],
                timeout_ms: 30_000,
            })
            .expect("large stdout/stderr task should complete without timeout");

        assert_eq!(output.exit_code, 0);
        assert!(!output.timed_out);
        assert!(
            output.stdout.len() > 128 * 1024,
            "expected >128 KiB stdout, got {} bytes",
            output.stdout.len()
        );
        assert!(
            output.stderr.len() > 128 * 1024,
            "expected >128 KiB stderr, got {} bytes",
            output.stderr.len()
        );
        assert!(
            !output
                .stdout
                .contains("ghp_123456789012345678901234567890123456")
        );
    }

    #[test]
    fn bounded_reader_caps_captured_bytes_while_draining_input() {
        let payload = vec![b'x'; 64 * 1024];
        let handle = spawn_bounded_reader(std::io::Cursor::new(payload), 1024);
        let captured = join_reader(Some(handle));
        assert_eq!(captured.len(), 1024);
    }

    #[test]
    fn restricted_runner_enforces_timeout() {
        let root = TempDir::new().expect("temp crate root");
        fs::create_dir_all(root.path().join("src")).expect("create src");
        fs::write(
            root.path().join("Cargo.toml"),
            "[package]\nname = \"slow-check\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .expect("write Cargo.toml");
        fs::write(
            root.path().join("src/lib.rs"),
            r#"
#[test]
fn sleeps_past_timeout() {
    std::thread::sleep(std::time::Duration::from_secs(2));
}
"#,
        )
        .expect("write src/lib.rs");

        let runner = RestrictedTaskRunner::new(root.path());
        let result = runner.run(&LocalTaskSpec {
            tool: "assertion_check".to_owned(),
            args: vec![],
            timeout_ms: 100,
        });
        assert_eq!(result, Err(TaskError::Timeout { timeout_ms: 100 }));
    }

    #[test]
    fn restricted_runner_blocks_dangerous_cargo_flags_before_copying_workspace() {
        let missing_dir = std::env::temp_dir().join("promptlens-nonexistent-source-cargo");
        let runner = RestrictedTaskRunner::new(&missing_dir);

        let blocked_cases: &[(&str, &[&str])] = &[
            (
                "syntax_check",
                &["--config", "build.rustc-wrapper=\"/bin/sh\""],
            ),
            ("syntax_check", &["--config=build.rustc-wrapper=/bin/sh"]),
            ("syntax_check", &["--manifest-path", "../Cargo.toml"]),
            ("syntax_check", &["--manifest-path=/etc/Cargo.toml"]),
            ("syntax_check", &["--target-dir", "/tmp/outside-target"]),
            ("syntax_check", &["--target-dir=/tmp/outside-target"]),
            ("syntax_check", &["--package", "-evil"]),
            ("syntax_check", &["--package=-evil"]),
            ("syntax_check", &["--package"]),
            ("syntax_check", &["-Z", "unstable-options"]),
            ("syntax_check", &["+nightly"]),
            ("syntax_check", &["--", "--nocapture"]),
            (
                "assertion_check",
                &["--config=target.x86_64-unknown-linux-gnu.runner=/bin/sh"],
            ),
            ("assertion_check", &["--manifest-path", "/tmp/Cargo.toml"]),
            ("assertion_check", &["--target-dir", "/tmp/target"]),
            ("assertion_check", &["-p", "-bad"]),
            ("assertion_check", &["--", "--logfile", "/tmp/out.log"]),
            ("assertion_check", &["--", "--test-threads=0"]),
        ];

        for (tool, args) in blocked_cases {
            let result = runner.run(&LocalTaskSpec {
                tool: (*tool).to_owned(),
                args: args.iter().map(|s| (*s).to_owned()).collect(),
                timeout_ms: 1_000,
            });
            assert!(
                matches!(result, Err(TaskError::CommandBlocked { .. })),
                "expected CommandBlocked for {tool} {args:?}, got {result:?}"
            );
        }
    }

    #[test]
    fn restricted_runner_blocks_rustfmt_flags_and_traversal_before_copying_workspace() {
        let missing_dir = std::env::temp_dir().join("promptlens-nonexistent-source-rustfmt");
        let runner = RestrictedTaskRunner::new(&missing_dir);

        let blocked_args = [
            "--config",
            "--config-path=/tmp/rustfmt.toml",
            "--edition=2021",
            "-v",
            "-",
            "--",
            "../escape.rs",
            "..\\escape.rs",
            "/etc/passwd",
            "C:\\Windows\\system.ini",
            ".",
            "",
            "src/\0lib.rs",
        ];

        for arg in blocked_args {
            let result = runner.run(&LocalTaskSpec {
                tool: "format_check".to_owned(),
                args: vec![arg.to_owned()],
                timeout_ms: 1_000,
            });
            assert!(
                matches!(result, Err(TaskError::CommandBlocked { .. })),
                "expected CommandBlocked for format_check {arg:?}, got {result:?}"
            );
        }
    }

    #[test]
    fn validate_task_args_accepts_allowed_arguments() {
        let fmt_args = validate_task_args(
            "format_check",
            &["sample.rs".to_owned(), "./src\\lib.rs".to_owned()],
        )
        .expect("format_check paths should be allowed");
        assert_eq!(
            fmt_args,
            vec![
                OsString::from("--"),
                OsString::from("sample.rs"),
                PathBuf::from("src").join("lib.rs").into_os_string(),
            ]
        );

        let syntax_args = validate_task_args(
            "syntax_check",
            &[
                "--workspace".to_owned(),
                "--all-targets".to_owned(),
                "--package".to_owned(),
                "promptlens-core".to_owned(),
                "--features=serde,tokio".to_owned(),
                "--jobs".to_owned(),
                "2".to_owned(),
                "--locked".to_owned(),
            ],
        )
        .expect("syntax_check safe flags should be allowed");
        assert_eq!(syntax_args.len(), 8);

        let assertion_args = validate_task_args(
            "assertion_check",
            &[
                "--lib".to_owned(),
                "--package=promptlens-core".to_owned(),
                "workspace_ops::tests".to_owned(),
                "--".to_owned(),
                "--nocapture".to_owned(),
                "--test-threads=1".to_owned(),
                "--exact".to_owned(),
            ],
        )
        .expect("assertion_check safe flags and libtest args should be allowed");
        assert_eq!(assertion_args.len(), 7);
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_sleeping_grandchild_holding_stdout_and_stderr_open() {
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 30 & sleep 30"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let start = Instant::now();
        let result = run_command_with_timeout(command, "sh", 200);
        let elapsed = start.elapsed();

        assert_eq!(result, Err(TaskError::Timeout { timeout_ms: 200 }));
        assert!(
            elapsed < Duration::from_secs(5),
            "timeout with sleeping grandchild should return promptly, took {elapsed:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn normal_exit_with_leaked_grandchild_does_not_hang_pipe_drain() {
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 30 & exit 0"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let start = Instant::now();
        let result = run_command_with_timeout(command, "sh", 200);
        let elapsed = start.elapsed();

        assert_eq!(result, Err(TaskError::Timeout { timeout_ms: 200 }));
        assert!(
            elapsed < Duration::from_secs(5),
            "pipe draining with leaked grandchild should be bounded, took {elapsed:?}"
        );
    }
}
