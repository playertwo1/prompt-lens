//! Coleta Git (port de `src/context/git.ts`).
//!
//! Todo `git` roda sem shell, sem janela de console no Windows, com timeout e
//! cancelamento cooperativo (o processo filho é morto ao cancelar).

use super::cancel::{CancellationToken, Cancelled};
use super::files::{
    Excludes, is_agent_config, is_personal_notes, is_sensitive, sensitive_pathspecs,
};
use super::secrets::{RedactionEntry, redact_file_with_entries, redact_secrets_with_entries};
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const LOCKFILES: &[&str] = &[
    "*.lock",
    "*.lockb",
    "*.lockfile",
    "*-lock.json",
    "*-lock.yaml",
    "*-lock.yml",
    "*.lock.json",
    "*.lock.hcl",
    "npm-shrinkwrap.json",
    "go.sum",
];
pub const MAX_DIFF_EXCLUSIONS: usize = 300;
pub const MAX_STATUS_LINES: usize = 60;

/// Resultado interno de um `git`: distingue estouro de `max_bytes` de outras falhas.
pub(super) enum GitOutput {
    Ok(String),
    TooLarge,
    Failed,
}

/// Resultado de um `git`: `Ok(None)` em erro/timeout; `Err` só se cancelado.
fn run_git(
    root: &Path,
    args: &[String],
    timeout: Duration,
    max_bytes: usize,
    cancel: &CancellationToken,
) -> Result<Option<String>, Cancelled> {
    match run_git_raw(root, args, timeout, max_bytes, cancel)? {
        GitOutput::Ok(text) => Ok(Some(text)),
        GitOutput::TooLarge | GitOutput::Failed => Ok(None),
    }
}

fn run_git_raw(
    root: &Path,
    args: &[String],
    timeout: Duration,
    max_bytes: usize,
    cancel: &CancellationToken,
) -> Result<GitOutput, Cancelled> {
    cancel.check()?;
    let mut cmd = Command::new("git");
    cmd.args([
        "--no-optional-locks",
        "-c",
        "core.quotepath=off",
        "-c",
        "color.ui=never",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "diff.autoRefreshIndex=false",
    ])
    .args(args)
    .current_dir(root)
    .env("GIT_OPTIONAL_LOCKS", "0")
    .env("GIT_TERMINAL_PROMPT", "0")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(mut child) = cmd.spawn() else {
        return Ok(GitOutput::Failed);
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return Ok(GitOutput::Failed);
    };

    // Sinal compartilhado entre a thread leitora de stdout e o CancellationToken:
    // acorda imediatamente no EOF, ao cancelar ou ao estourar o timeout, sem polling fixo.
    let signal = Arc::new((Mutex::new(false), Condvar::new()));
    let _cancel_guard = cancel.subscribe(Arc::clone(&signal));
    let reader_done = Arc::new(AtomicBool::new(false));
    let reader_signal = Arc::clone(&signal);
    let reader_done_flag = Arc::clone(&reader_done);

    // Ler em outra thread evita deadlock com saídas grandes; ao atingir o
    // limite o cano é fechado e o git termina com SIGPIPE/EPIPE.
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stdout)
            .take(max_bytes as u64 + 1)
            .read_to_end(&mut buf);
        reader_done_flag.store(true, Ordering::Release);
        let mut done = reader_signal.0.lock().unwrap_or_else(|e| e.into_inner());
        *done = true;
        reader_signal.1.notify_all();
        buf
    });

    let deadline = Instant::now() + timeout;
    {
        let mut guard = signal.0.lock().unwrap_or_else(|e| e.into_inner());
        while !*guard {
            if cancel.is_cancelled() || reader_done.load(Ordering::Acquire) {
                break;
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (g, wait_res) = signal
                .1
                .wait_timeout(guard, remaining)
                .unwrap_or_else(|e| e.into_inner());
            guard = g;
            if wait_res.timed_out() {
                break;
            }
        }
    }

    if cancel.is_cancelled() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(Cancelled);
    }

    if !reader_done.load(Ordering::Acquire) {
        // Estourou o timeout enquanto o filho ainda estava rodando.
        let _ = child.kill();
        let _ = child.wait();
        return Ok(GitOutput::Failed);
    }

    let buf = reader.join().unwrap_or_default();
    if buf.len() > max_bytes {
        let _ = child.kill();
        let _ = child.wait();
        return Ok(GitOutput::TooLarge);
    }

    // Stdout já fechou; colhe o status de saída respeitando o prazo restante.
    let Some(status) = wait_for_exit(child, deadline, cancel)? else {
        return Ok(GitOutput::Failed);
    };

    if !status.success() {
        return Ok(GitOutput::Failed);
    }
    let text = match String::from_utf8(buf) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    };
    Ok(GitOutput::Ok(text))
}

/// Colhe o status de saída após o fechamento de stdout sem busy-spin:
/// tenta `try_wait` imediatamente e, se o processo ainda estiver finalizando,
/// usa backoff exponencial via `Condvar` inscrita no `CancellationToken`.
fn wait_for_exit(
    mut child: Child,
    deadline: Instant,
    cancel: &CancellationToken,
) -> Result<Option<ExitStatus>, Cancelled> {
    const INITIAL_BACKOFF: Duration = Duration::from_millis(1);
    const MAX_BACKOFF: Duration = Duration::from_millis(25);

    match child.try_wait() {
        Ok(Some(status)) => return Ok(Some(status)),
        Ok(None) => {}
        Err(_) => return Ok(None),
    }

    let signal = Arc::new((Mutex::new(false), Condvar::new()));
    let _cancel_guard = cancel.subscribe(Arc::clone(&signal));
    let mut backoff = INITIAL_BACKOFF;

    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(Some(status)),
            Ok(None) => {}
            Err(_) => return Ok(None),
        }
        let Some(remaining) = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        };
        let wait_for = backoff.min(remaining);
        {
            let guard = signal.0.lock().unwrap_or_else(|e| e.into_inner());
            if !*guard {
                let _ = signal
                    .1
                    .wait_timeout(guard, wait_for)
                    .unwrap_or_else(|e| e.into_inner());
            }
        }
        backoff = backoff.saturating_mul(2).min(MAX_BACKOFF);
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// `.git` (pasta ou arquivo de worktree/submódulo) na raiz ou em algum ancestral.
/// Sem isso não há repositório e evitamos o custo de iniciar um processo.
pub(super) fn has_git_marker(root: &Path) -> bool {
    let start = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    start.ancestors().any(|dir| dir.join(".git").exists())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct GitMetaStamp {
    modified: Option<std::time::SystemTime>,
    len: u64,
    #[cfg(unix)]
    ino: u64,
}

impl GitMetaStamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            modified: meta.modified().ok(),
            len: meta.len(),
            #[cfg(unix)]
            ino: {
                use std::os::unix::fs::MetadataExt;
                meta.ino()
            },
        })
    }
}

/// Resolve o diretório `.git` real e a raiz da worktree a partir de `root`
/// (suporta worktrees/submódulos via `gitdir:`).
fn resolve_git_dir(root: &Path) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let start = std::fs::canonicalize(root).ok()?;
    let worktree_root = start.ancestors().find(|a| a.join(".git").exists())?;
    let dot_git = worktree_root.join(".git");
    let git_dir = if dot_git.is_file() {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let target = text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim();
        if target.is_empty() {
            return None;
        }
        let target = Path::new(target);
        if target.is_absolute() {
            target.to_path_buf()
        } else {
            worktree_root.join(target)
        }
    } else {
        dot_git
    };
    Some((git_dir, worktree_root.to_path_buf()))
}

/// Deriva o prefixo do workspace relativo à raiz da worktree, usando `/` e barra final
/// para subdiretórios ou string vazia quando `start == worktree_root`.
fn workspace_prefix_for(start: &Path, worktree_root: &Path) -> Option<String> {
    let rel = start.strip_prefix(worktree_root).ok()?;
    let mut parts: Vec<&str> = Vec::new();
    for comp in rel.components() {
        match comp {
            std::path::Component::Normal(seg) => parts.push(seg.to_str()?),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    if parts.is_empty() {
        Some(String::new())
    } else {
        Some(format!("{}/", parts.join("/")))
    }
}

/// Normaliza um caminho retornado por `git status --porcelain=v1` (sempre relativo à raiz
/// do repositório) para um caminho relativo ao workspace.
///
/// - Retorna o caminho original quando `workspace_prefix` é vazio (workspace na raiz).
/// - Remove `workspace_prefix` para caminhos dentro do workspace.
/// - Retorna `Some("")` quando um diretório não rastreado é igual ou contém `workspace_prefix`.
/// - Retorna `None` para caminhos irmãos fora do workspace.
pub(super) fn normalize_repo_status_path(path: &str, workspace_prefix: &str) -> Option<String> {
    if workspace_prefix.is_empty() {
        return Some(path.to_string());
    }
    if let Some(rel) = path.strip_prefix(workspace_prefix) {
        return Some(rel.to_string());
    }
    if path.ends_with('/') && workspace_prefix.starts_with(path) {
        return Some(String::new());
    }
    None
}

/// Resolve o diretório comum do Git (em worktrees ligadas, apontado por `commondir`).
fn resolve_common_dir(git_dir: &Path) -> std::path::PathBuf {
    let Ok(text) = std::fs::read_to_string(git_dir.join("commondir")) else {
        return git_dir.to_path_buf();
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return git_dir.to_path_buf();
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        git_dir.join(path)
    }
}

/// Subconjunto de `GitStateFingerprint` que identifica exclusivamente o estado de `HEAD`
/// (sem `index_stamp`), para cachear `git log` sem invalidar em `git add`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GitHeadKey {
    git_dir: std::path::PathBuf,
    head: String,
    resolved_ref: Option<(Option<String>, Option<GitMetaStamp>)>,
    packed_refs_stamp: Option<GitMetaStamp>,
}

/// Impressão digital leve (O(1) syscalls) do estado do repositório Git:
/// `HEAD`, referência resolvida (conteúdo + metadados), `packed-refs` e `index`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GitStateFingerprint {
    git_dir: std::path::PathBuf,
    workspace_prefix: String,
    head: String,
    resolved_ref: Option<(Option<String>, Option<GitMetaStamp>)>,
    packed_refs_stamp: Option<GitMetaStamp>,
    index_stamp: Option<GitMetaStamp>,
}

impl GitStateFingerprint {
    pub(super) fn head_key(&self) -> GitHeadKey {
        GitHeadKey {
            git_dir: self.git_dir.clone(),
            head: self.head.clone(),
            resolved_ref: self.resolved_ref.clone(),
            packed_refs_stamp: self.packed_refs_stamp.clone(),
        }
    }

    pub(super) fn capture(root: &Path) -> Option<Self> {
        if std::env::var_os("GIT_DIR").is_some() || std::env::var_os("GIT_WORK_TREE").is_some() {
            return None;
        }
        let start = std::fs::canonicalize(root).ok()?;
        let (git_dir, worktree_root) = resolve_git_dir(&start)?;
        let workspace_prefix = workspace_prefix_for(&start, &worktree_root)?;
        let common_dir = resolve_common_dir(&git_dir);
        let head = std::fs::read_to_string(git_dir.join("HEAD"))
            .ok()?
            .trim()
            .to_string();
        if head.is_empty() {
            return None;
        }
        let resolved_ref = head.strip_prefix("ref:").map(|raw| {
            let ref_rel = raw.trim();
            let candidate = git_dir.join(ref_rel);
            let target = if candidate.exists() || common_dir == git_dir {
                candidate
            } else {
                common_dir.join(ref_rel)
            };
            let stamp = GitMetaStamp::of(&target);
            let content = stamp
                .as_ref()
                .filter(|s| s.len <= 256)
                .and_then(|_| std::fs::read_to_string(&target).ok())
                .map(|s| s.trim().to_string());
            (content, stamp)
        });
        let packed_refs_stamp = GitMetaStamp::of(&common_dir.join("packed-refs"));
        let index_stamp = GitMetaStamp::of(&git_dir.join("index"));
        Some(Self {
            git_dir,
            workspace_prefix,
            head,
            resolved_ref,
            packed_refs_stamp,
            index_stamp,
        })
    }

    pub(super) fn normalize_status_path(&self, repo_path: &str) -> Option<String> {
        normalize_repo_status_path(repo_path, &self.workspace_prefix)
    }
}

pub fn is_git_repo(root: &Path, cancel: &CancellationToken) -> Result<bool, Cancelled> {
    cancel.check()?;
    if !has_git_marker(root) {
        return Ok(false);
    }
    let out = run_git(
        root,
        &args(&["rev-parse", "--is-inside-work-tree"]),
        Duration::from_millis(2000),
        10_000,
        cancel,
    )?;
    Ok(out.is_some_and(|s| s.trim() == "true"))
}

pub fn current_branch(
    root: &Path,
    cancel: &CancellationToken,
) -> Result<Option<String>, Cancelled> {
    cancel.check()?;
    if std::env::var_os("GIT_DIR").is_none() && std::env::var_os("GIT_WORK_TREE").is_none() {
        return Ok(crate::variables::read_branch_fast(root));
    }
    let out = run_git(
        root,
        &args(&["branch", "--show-current"]),
        Duration::from_millis(2000),
        10_000,
        cancel,
    )?;
    Ok(out.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
}

/// `ls-files -co --exclude-standard` (rastreados + novos não ignorados).
pub fn git_files(
    root: &Path,
    cancel: &CancellationToken,
) -> Result<Option<Vec<String>>, Cancelled> {
    let out = run_git(
        root,
        &args(&["ls-files", "-co", "--exclude-standard", "-z"]),
        Duration::from_millis(6000),
        16_000_000,
        cancel,
    )?;
    Ok(out.map(|s| {
        s.split('\0')
            .filter(|p| !p.is_empty())
            .take(50_000)
            .map(str::to_string)
            .collect()
    }))
}

/// Caminho de uma linha `--porcelain=v1` (`XY caminho` ou `XY antigo -> novo`).
fn porcelain_path(line: &str) -> Option<String> {
    let rest = line.get(3..)?;
    let path = rest.rsplit(" -> ").next().unwrap_or(rest);
    Some(path.trim().trim_matches('"').to_string())
}

/// Caminhos de uma linha rastreada do `--porcelain=v1` (ambos os lados em `R`/`C`).
fn porcelain_tracked_paths(line: &str) -> Vec<String> {
    if line.len() < 4
        || line.starts_with("## ")
        || line.starts_with("?? ")
        || line.starts_with("!! ")
    {
        return Vec::new();
    }
    let Some(rest) = line.get(3..) else {
        return Vec::new();
    };
    let clean = |s: &str| s.trim().trim_matches('"').to_string();
    let is_rename_or_copy = matches!(line.as_bytes().first(), Some(b'R' | b'C'));
    if is_rename_or_copy && let Some((old, new)) = rest.split_once(" -> ") {
        return vec![clean(old), clean(new)];
    }
    vec![clean(rest)]
}

fn is_diff_refused(path: &str, excludes: &Excludes) -> bool {
    is_sensitive(path) || is_agent_config(path) || !excludes.allows(path)
}

pub struct GitStatus {
    /// Texto para o item `git:status` (cabeçalho `## branch` + até 60 linhas).
    pub text: String,
    /// Caminhos alterados (alimentam o boost de relevância).
    pub changed: HashSet<String>,
    /// `true` se o porcelain bruto teve qualquer linha não-cabeçalho que não começa com `?? `.
    pub has_tracked_changes: bool,
    /// Caminhos rastreados alterados (incluindo origem/destino em renomeações/cópias).
    pub tracked_changed: HashSet<String>,
    /// Caminhos rastreados recusados para diff (`is_sensitive`, `is_agent_config` ou `!excludes.allows`).
    pub refused_tracked: HashSet<String>,
    /// Quantidade de entradas rastreadas mantidas para diff.
    pub kept_tracked_entries: usize,
}

pub fn git_status(
    root: &Path,
    excludes: &Excludes,
    cancel: &CancellationToken,
) -> Result<Option<GitStatus>, Cancelled> {
    let Some(out) = run_git(
        root,
        &args(&["status", "--porcelain=v1", "-b", "--untracked-files=normal"]),
        Duration::from_millis(4000),
        2_000_000,
        cancel,
    )?
    else {
        return Ok(None);
    };
    let mut header = String::new();
    let mut lines = Vec::new();
    let mut changed = HashSet::new();
    let mut has_tracked_changes = false;
    let mut tracked_changed = HashSet::new();
    let mut refused_tracked = HashSet::new();
    let mut kept_tracked_entries = 0usize;
    for line in out.lines() {
        if let Some(branch) = line.strip_prefix("## ") {
            header = format!("## {branch}");
            continue;
        }
        if !line.is_empty() && !line.starts_with("?? ") {
            has_tracked_changes = true;
            let tracked = porcelain_tracked_paths(line);
            if !tracked.is_empty() {
                let any_refused = tracked.iter().any(|p| is_diff_refused(p, excludes));
                if any_refused {
                    refused_tracked.extend(tracked.iter().cloned());
                } else {
                    kept_tracked_entries += 1;
                }
                tracked_changed.extend(tracked);
            }
        }
        let Some(path) = porcelain_path(line) else {
            continue;
        };
        if is_sensitive(&path) || is_personal_notes(&path) || excludes.is_excluded(&path) {
            continue;
        }
        changed.insert(path);
        if lines.len() < MAX_STATUS_LINES {
            lines.push(line.to_string());
        }
    }
    let mut text = header;
    for l in lines {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&l);
    }
    Ok(Some(GitStatus {
        text,
        changed,
        has_tracked_changes,
        tracked_changed,
        refused_tracked,
        kept_tracked_entries,
    }))
}

pub fn git_log(root: &Path, cancel: &CancellationToken) -> Result<Option<String>, Cancelled> {
    let out = run_git(
        root,
        &args(&["log", "-n6", "--no-merges", "--pretty=format:%h %s (%cr)"]),
        Duration::from_millis(4000),
        2_000_000,
        cancel,
    )?;
    Ok(out.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
}

/// Pathspecs que deixam de fora sensíveis, lockfiles, `*.min.*` e `*.map`.
pub fn safe_pathspecs() -> Vec<String> {
    let mut specs = vec![".".to_string()];
    specs.extend(sensitive_pathspecs());
    for lock in LOCKFILES {
        specs.push(format!(":(exclude,glob)**/{lock}"));
    }
    specs.push(":(exclude,glob)**/*.min.*".to_string());
    specs.push(":(exclude,glob)**/*.map".to_string());
    specs
}

pub struct GitDiff {
    pub text: String,
    pub masked: usize,
    pub entries: Vec<RedactionEntry>,
}

const MAX_DIFF_BYTES: usize = 4_000_000;

/// Executa o diff combinado (`--stat=100` + `-p -U2 --no-ext-diff`) em um único processo,
/// sempre com `safe_pathspecs()` e exclusões literais opcionais extras.
pub(super) fn run_combined_diff(
    root: &Path,
    extra_excludes: &[String],
    cancel: &CancellationToken,
) -> Result<GitOutput, Cancelled> {
    let mut diff_args = args(&[
        "diff",
        "HEAD",
        "-M",
        "--stat=100",
        "-p",
        "-U2",
        "--no-ext-diff",
        "--",
    ]);
    diff_args.extend(safe_pathspecs());
    diff_args.extend(
        extra_excludes
            .iter()
            .map(|p| format!(":(exclude,literal){p}")),
    );
    run_git_raw(
        root,
        &diff_args,
        Duration::from_millis(4000),
        MAX_DIFF_BYTES,
        cancel,
    )
}

/// Diff contra `HEAD` (stat + patch), recusando arquivos sensíveis/excluídos.
/// Devolve `None` se houver exclusões demais (evita vazar por omissão) ou árvore limpa.
#[cfg(test)]
pub(super) fn git_diff_with_mask(
    root: &Path,
    max_chars: usize,
    excludes: &Excludes,
    mask_secrets: bool,
    cancel: &CancellationToken,
) -> Result<Option<GitDiff>, Cancelled> {
    let (status_res, raw_res) = std::thread::scope(|s| {
        let h_status = s.spawn(|| git_status(root, excludes, cancel));
        let h_diff = s.spawn(|| run_combined_diff(root, &[], cancel));
        (
            h_status.join().unwrap_or(Err(Cancelled)),
            h_diff.join().unwrap_or(Err(Cancelled)),
        )
    });
    let status = status_res?;
    let raw = raw_res?;
    finalize_combined_diff(
        root,
        raw,
        status.as_ref(),
        max_chars,
        excludes,
        mask_secrets,
        cancel,
    )
}

/// Filtra em memória o resultado do diff combinado, aplica fallback em estouro de 4 MB,
/// mascara segredos e trunca no limite de caracteres.
pub(super) fn finalize_combined_diff(
    root: &Path,
    raw: GitOutput,
    status: Option<&GitStatus>,
    max_chars: usize,
    excludes: &Excludes,
    mask_secrets: bool,
    cancel: &CancellationToken,
) -> Result<Option<GitDiff>, Cancelled> {
    if let Some(st) = status
        && (!st.has_tracked_changes
            || st.kept_tracked_entries == 0
            || st.refused_tracked.len() > MAX_DIFF_EXCLUSIONS)
    {
        return Ok(None);
    }

    let combined = match raw {
        GitOutput::Ok(text) => text,
        GitOutput::TooLarge => {
            let Some(st) = status.filter(|s| {
                s.kept_tracked_entries > 0
                    && !s.refused_tracked.is_empty()
                    && s.refused_tracked.len() <= MAX_DIFF_EXCLUSIONS
            }) else {
                return Ok(None);
            };
            let extra: Vec<String> = st.refused_tracked.iter().cloned().collect();
            match run_combined_diff(root, &extra, cancel)? {
                GitOutput::Ok(text) => text,
                GitOutput::TooLarge | GitOutput::Failed => return Ok(None),
            }
        }
        GitOutput::Failed => return Ok(None),
    };

    if combined.trim().is_empty() {
        return Ok(None);
    }

    let (raw_stat, raw_patch) = split_combined_diff(&combined);
    if raw_patch.trim().is_empty() {
        return Ok(None);
    }

    let all_blocks = split_diff(raw_patch);
    let mut block_kept: Vec<bool> = Vec::with_capacity(all_blocks.len());
    let mut kept_blocks: Vec<(&str, String)> = Vec::with_capacity(all_blocks.len());
    let mut dropped_paths: HashSet<String> = HashSet::new();

    for part in &all_blocks {
        let (a_path, b_path) = diff_block_paths(part);
        let refused_block = a_path
            .as_deref()
            .is_some_and(|p| is_diff_refused(p, excludes))
            || b_path
                .as_deref()
                .is_some_and(|p| is_diff_refused(p, excludes));
        if refused_block {
            block_kept.push(false);
            if let Some(p) = a_path {
                dropped_paths.insert(p);
            }
            if let Some(p) = b_path {
                dropped_paths.insert(p);
            }
        } else {
            block_kept.push(true);
            let path = b_path.or(a_path).unwrap_or_default();
            kept_blocks.push((*part, path));
        }
    }

    if kept_blocks.is_empty() || dropped_paths.len() > MAX_DIFF_EXCLUSIONS {
        return Ok(None);
    }

    let kept_parts: Vec<&str> = kept_blocks.iter().map(|(part, _)| *part).collect();
    let empty_refused = HashSet::new();
    let refused_set = status.map_or(&empty_refused, |s| &s.refused_tracked);
    let filtered_stat = raw_stat.and_then(|stat| {
        filter_stat_section(stat, &block_kept, &kept_parts, excludes, refused_set)
    });

    let mut masked = 0usize;
    let mut entries: Vec<RedactionEntry> = Vec::new();
    let mut redacted = String::new();
    let mut acc_chars = 0usize;
    let mut truncated = false;

    for (part, path) in kept_blocks {
        if acc_chars >= max_chars {
            truncated = true;
            break;
        }
        let remaining = max_chars - acc_chars;
        let (chunk_text, chunk_chars) = if mask_secrets {
            let (slice, was_presliced) = preslice_diff_chunk(part, remaining);
            let mut report = redact_file_with_entries(&path, slice);
            let mut chars = report.text.chars().count();
            if was_presliced && chars <= remaining {
                report = redact_file_with_entries(&path, part);
                chars = report.text.chars().count();
            }
            masked += report.count;
            entries.extend(report.entries);
            (report.text, chars)
        } else {
            let (slice, _) = preslice_diff_chunk(part, remaining);
            let chars = slice.chars().count();
            (slice.to_string(), chars)
        };
        if acc_chars + chunk_chars > max_chars {
            redacted.extend(chunk_text.chars().take(remaining));
            truncated = true;
            break;
        } else {
            redacted.push_str(&chunk_text);
            acc_chars += chunk_chars;
        }
    }

    let mut text = String::new();
    if let Some(stat) = filtered_stat.filter(|s| !s.trim().is_empty()) {
        if mask_secrets {
            let report = redact_secrets_with_entries(stat.trim_end());
            masked += report.count;
            entries.extend(report.entries);
            text.push_str(&report.text);
        } else {
            text.push_str(stat.trim_end());
        }
        text.push_str("\n\n");
    }
    if truncated {
        text.push_str(&redacted);
        text.push_str("\n…(diff truncated)");
    } else {
        text.push_str(redacted.trim_end());
    }
    Ok(Some(GitDiff {
        text,
        masked,
        entries,
    }))
}

/// Separa o cabeçalho `--stat` dos blocos `diff --git ` em uma saída combinada.
fn split_combined_diff(raw: &str) -> (Option<&str>, &str) {
    if raw.starts_with("diff --git ") {
        return (None, raw);
    }
    let Some(idx) = raw.find("\ndiff --git ") else {
        return (None, "");
    };
    let stat = raw[..idx].trim_end_matches(['\r', '\n']);
    let patch = &raw[idx + 1..];
    let stat_opt = (!stat.trim().is_empty()).then_some(stat);
    (stat_opt, patch)
}

/// Divide o patch em blocos que começam em `diff --git `.
fn split_diff(patch: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = Vec::new();
    if patch.starts_with("diff --git ") {
        starts.push(0);
    }
    for (i, _) in patch.match_indices("\ndiff --git ") {
        starts.push(i + 1);
    }
    if starts.first() != Some(&0) {
        starts.insert(0, 0);
    }
    let mut parts = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        let e = starts.get(k + 1).copied().unwrap_or(patch.len());
        if s < e {
            parts.push(&patch[s..e]);
        }
    }
    parts
}

/// Extrai os caminhos `a/` e `b/` de um bloco `diff --git`.
fn diff_block_paths(part: &str) -> (Option<String>, Option<String>) {
    let clean = |s: &str| s.trim().trim_matches('"').to_string();
    let mut from_path: Option<String> = None;
    let mut to_path: Option<String> = None;
    for line in part.lines().skip(1).take(8) {
        if line.starts_with("@@ ") || line.starts_with("--- ") || line.starts_with("+++ ") {
            break;
        }
        if let Some(p) = line
            .strip_prefix("rename from ")
            .or_else(|| line.strip_prefix("copy from "))
        {
            from_path = Some(clean(p));
        } else if let Some(p) = line
            .strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
        {
            to_path = Some(clean(p));
        }
    }
    if from_path.is_some() || to_path.is_some() {
        return (from_path, to_path);
    }
    let Some(first) = part.lines().next() else {
        return (None, None);
    };
    let Some(rest) = first.strip_prefix("diff --git ") else {
        return (None, None);
    };
    if let Some(after_a) = rest.strip_prefix("a/")
        && after_a.len() >= 3
        && (after_a.len() - 3).is_multiple_of(2)
    {
        let half = (after_a.len() - 3) / 2;
        if after_a.is_char_boundary(half)
            && after_a.is_char_boundary(half + 3)
            && &after_a[half..half + 3] == " b/"
            && after_a[..half] == after_a[half + 3..]
        {
            let p = clean(&after_a[..half]);
            return (Some(p.clone()), Some(p));
        }
    }
    let Some(idx) = rest.rfind(" b/") else {
        return (None, None);
    };
    let a = rest[..idx]
        .strip_prefix("a/")
        .map(clean)
        .filter(|s| !s.is_empty());
    let b = Some(clean(&rest[idx + 3..])).filter(|s| !s.is_empty());
    (a, b)
}

/// Filtra a seção `--stat`, removendo linhas de arquivos recusados.
fn filter_stat_section(
    stat: &str,
    block_kept: &[bool],
    kept_blocks: &[&str],
    excludes: &Excludes,
    refused: &HashSet<String>,
) -> Option<String> {
    let lines: Vec<&str> = stat.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let (file_lines, summary_line) = if lines.last().is_some_and(|l| !l.contains(" | ")) {
        (&lines[..lines.len() - 1], lines.last().copied())
    } else {
        (&lines[..], None)
    };

    let any_dropped = block_kept.iter().any(|&k| !k);
    let mut kept_lines: Vec<String> = Vec::with_capacity(file_lines.len());

    if file_lines.len() == block_kept.len() {
        for (line, &keep) in file_lines.iter().zip(block_kept.iter()) {
            if keep {
                kept_lines.push((*line).to_string());
            }
        }
    } else {
        for &line in file_lines {
            if !stat_line_is_refused(line, excludes, refused) {
                kept_lines.push(line.to_string());
            }
        }
    }

    if kept_lines.is_empty() {
        return None;
    }

    if !any_dropped {
        if let Some(summary) = summary_line {
            kept_lines.push(summary.to_string());
        }
    } else {
        kept_lines.push(summarize_kept_blocks(kept_blocks));
    }

    Some(kept_lines.join("\n"))
}

fn stat_line_is_refused(line: &str, excludes: &Excludes, refused: &HashSet<String>) -> bool {
    let Some((left, _)) = line.split_once(" | ") else {
        return false;
    };
    let raw = left.trim();
    let check_path = |p: &str| {
        let p = p.trim().trim_matches('"');
        if is_diff_refused(p, excludes) || refused.contains(p) {
            return true;
        }
        if let Some(suffix) = p.strip_prefix("...") {
            return refused.iter().any(|r| r.ends_with(suffix));
        }
        false
    };
    if let Some((old, new)) = expand_stat_rename(raw) {
        return check_path(&old) || check_path(&new);
    }
    check_path(raw)
}

fn expand_stat_rename(raw: &str) -> Option<(String, String)> {
    if let (Some(open), Some(close)) = (raw.find('{'), raw.rfind('}'))
        && open < close
        && let Some((old_mid, new_mid)) = raw[open + 1..close].split_once(" => ")
    {
        let prefix = &raw[..open];
        let suffix = &raw[close + 1..];
        let join_parts = |mid: &str| {
            let mut s = format!("{prefix}{mid}{suffix}");
            while s.contains("//") {
                s = s.replace("//", "/");
            }
            s.trim_start_matches('/').to_string()
        };
        return Some((join_parts(old_mid), join_parts(new_mid)));
    }
    raw.split_once(" => ")
        .map(|(old, new)| (old.trim().to_string(), new.trim().to_string()))
}

fn summarize_kept_blocks(kept_blocks: &[&str]) -> String {
    let files = kept_blocks.len();
    let mut insertions = 0usize;
    let mut deletions = 0usize;
    for block in kept_blocks {
        let mut in_hunk = false;
        for line in block.lines() {
            if line.starts_with("@@ ") {
                in_hunk = true;
                continue;
            }
            if !in_hunk {
                continue;
            }
            if line.starts_with('+') && !line.starts_with("+++ ") {
                insertions += 1;
            } else if line.starts_with('-') && !line.starts_with("--- ") {
                deletions += 1;
            }
        }
    }
    let file_word = if files == 1 { "file" } else { "files" };
    let mut summary = format!(" {files} {file_word} changed");
    if insertions > 0 {
        let word = if insertions == 1 {
            "insertion"
        } else {
            "insertions"
        };
        summary.push_str(&format!(", {insertions} {word}(+)"));
    }
    if deletions > 0 {
        let word = if deletions == 1 {
            "deletion"
        } else {
            "deletions"
        };
        summary.push_str(&format!(", {deletions} {word}(-)"));
    }
    summary
}

/// Recorta um bloco de diff muito maior que `remaining_chars` em uma fronteira de linha
/// com margem de segurança antes de chamar `redact_file_with_entries`.
/// Se o prefixo recortado abrir um bloco `PRIVATE KEY-----` sem fechá-lo, estende o recorte
/// até depois da linha de fechamento correspondente ou recua para o bloco inteiro.
fn preslice_diff_chunk(part: &str, remaining_chars: usize) -> (&str, bool) {
    let budget_chars = remaining_chars.saturating_mul(2).saturating_add(4096);
    if part.len() <= budget_chars {
        return (part, false);
    }
    let Some((byte_idx, _)) = part.char_indices().nth(budget_chars) else {
        return (part, false);
    };
    let mut cut = match part[byte_idx..].find('\n') {
        Some(rel) => byte_idx + rel + 1,
        None => return (part, false),
    };
    if cut >= part.len() {
        return (part, false);
    }

    if has_unclosed_private_key(&part[..cut]) {
        let mut offset = cut;
        let mut closed = false;
        while offset < part.len() {
            let line_end = match part[offset..].find('\n') {
                Some(rel) => offset + rel + 1,
                None => part.len(),
            };
            let line = &part[offset..line_end];
            offset = line_end;
            if line.contains("-----END ") && line.contains("PRIVATE KEY-----") {
                cut = offset;
                closed = true;
                break;
            }
        }
        if !closed || cut >= part.len() {
            return (part, false);
        }
    } else if part[..cut]
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .is_some_and(is_key_tail_line)
    {
        let mut offset = cut;
        while offset < part.len() {
            let line_end = match part[offset..].find('\n') {
                Some(rel) => offset + rel + 1,
                None => part.len(),
            };
            let line = &part[offset..line_end];
            offset = line_end;
            if line.contains("-----END ") && line.contains("PRIVATE KEY-----") {
                cut = offset;
                break;
            }
            if !is_key_tail_line(line) {
                break;
            }
        }
        if cut >= part.len() {
            return (part, false);
        }
    }

    (&part[..cut], true)
}

fn is_key_tail_line(line: &str) -> bool {
    let trimmed = line.trim_matches(|c| c == ' ' || c == '\t' || c == '\r' || c == '\n');
    let body = trimmed
        .strip_prefix('+')
        .or_else(|| trimmed.strip_prefix('-'))
        .unwrap_or(trimmed)
        .trim_start_matches([' ', '\t']);
    !body.is_empty()
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

fn has_unclosed_private_key(prefix: &str) -> bool {
    let mut unclosed = false;
    for line in prefix.lines() {
        if !line.contains("PRIVATE KEY-----") {
            continue;
        }
        let last_begin = line.rfind("-----BEGIN ");
        let last_end = line.rfind("-----END ");
        match (last_begin, last_end) {
            (Some(_), None) => unclosed = true,
            (None, Some(_)) => unclosed = false,
            (Some(b), Some(e)) => unclosed = b > e,
            (None, None) => {}
        }
    }
    unclosed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn_immediate_exit() -> Child {
        #[cfg(unix)]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.args(["-c", "exit 0"]);
            c
        };
        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("cmd");
            c.args(["/C", "exit 0"]);
            c
        };
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn immediate exit child")
    }

    fn spawn_delayed_exit_after_eof() -> Child {
        #[cfg(unix)]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.args(["-c", "printf 'ok'; exec 1>&-; exec sleep 0.05"]);
            c
        };
        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("ping");
            c.args(["-n", "2", "127.0.0.1"]);
            c
        };
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn delayed exit child")
    }

    fn spawn_long_running_after_eof() -> Child {
        #[cfg(unix)]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.args(["-c", "exec 1>&-; exec sleep 5"]);
            c
        };
        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("ping");
            c.args(["-n", "10", "127.0.0.1"]);
            c
        };
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn long running child")
    }

    #[test]
    fn wait_for_exit_returns_immediately_for_exited_child() {
        let mut child = spawn_immediate_exit();
        let mut buf = Vec::new();
        if let Some(mut stdout) = child.stdout.take() {
            let _ = stdout.read_to_end(&mut buf);
        }
        // Dá tempo para o processo concluir o encerramento no kernel antes do fast path.
        std::thread::sleep(Duration::from_millis(20));

        let cancel = CancellationToken::new();
        let started = Instant::now();
        let status = wait_for_exit(child, Instant::now() + Duration::from_secs(2), &cancel)
            .expect("not cancelled")
            .expect("exited status");
        assert!(status.success());
        assert!(started.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn wait_for_exit_waits_for_delayed_exit_after_stdout_eof() {
        let mut child = spawn_delayed_exit_after_eof();
        #[cfg(unix)]
        {
            let mut buf = Vec::new();
            let mut stdout = child.stdout.take().expect("piped stdout");
            stdout.read_to_end(&mut buf).expect("read stdout");
            assert_eq!(buf, b"ok");
        }
        #[cfg(windows)]
        {
            drop(child.stdout.take());
        }

        let cancel = CancellationToken::new();
        let status = wait_for_exit(child, Instant::now() + Duration::from_secs(5), &cancel)
            .expect("not cancelled")
            .expect("delayed exit status");
        assert!(status.success());
    }

    #[test]
    fn wait_for_exit_kills_child_on_deadline_timeout() {
        let mut child = spawn_long_running_after_eof();
        #[cfg(unix)]
        {
            let mut buf = Vec::new();
            let mut stdout = child.stdout.take().expect("piped stdout");
            stdout.read_to_end(&mut buf).expect("read stdout");
        }
        #[cfg(windows)]
        {
            drop(child.stdout.take());
        }

        let cancel = CancellationToken::new();
        let started = Instant::now();
        let res = wait_for_exit(child, Instant::now() + Duration::from_millis(40), &cancel)
            .expect("not cancelled");
        assert!(res.is_none());
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn wait_for_exit_wakes_promptly_on_cancellation() {
        let mut child = spawn_long_running_after_eof();
        #[cfg(unix)]
        {
            let mut buf = Vec::new();
            let mut stdout = child.stdout.take().expect("piped stdout");
            stdout.read_to_end(&mut buf).expect("read stdout");
        }
        #[cfg(windows)]
        {
            drop(child.stdout.take());
        }

        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            trigger.cancel();
        });

        let started = Instant::now();
        let res = wait_for_exit(child, Instant::now() + Duration::from_secs(5), &cancel);
        assert_eq!(res, Err(Cancelled));
        assert!(started.elapsed() < Duration::from_millis(500));
        handle.join().unwrap();
    }

    #[test]
    fn preslice_diff_chunk_extends_past_unclosed_private_key_and_falls_back_if_unterminated() {
        // 1. Oversized chunk with a PRIVATE KEY straddling the preslice boundary (~5096 chars for remaining=500).
        let mut with_closed_key = String::new();
        for i in 0..100 {
            with_closed_key.push_str(&format!("+pub fn pad_{i:04}() -> usize {{ {i} }}\n"));
        }
        with_closed_key.push_str("+-----BEGIN RSA PRIVATE KEY-----\n");
        for _ in 0..40 {
            with_closed_key.push_str("+MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n");
        }
        with_closed_key.push_str("+-----END RSA PRIVATE KEY-----\n");
        for i in 0..3000 {
            with_closed_key.push_str(&format!("+pub fn tail_{i:04}() -> usize {{ {i} }}\n"));
        }

        let (slice, was_presliced) = preslice_diff_chunk(&with_closed_key, 500);
        assert!(was_presliced);
        assert!(slice.len() < with_closed_key.len() / 2);
        assert!(slice.contains("+-----BEGIN RSA PRIVATE KEY-----"));
        assert!(slice.contains("+-----END RSA PRIVATE KEY-----"));
        assert!(slice.ends_with('\n'));

        // 2. Unterminated PRIVATE KEY falls back to the full chunk.
        let mut unterminated = String::new();
        for i in 0..100 {
            unterminated.push_str(&format!("+pub fn pad_{i:04}() -> usize {{ {i} }}\n"));
        }
        unterminated.push_str("+-----BEGIN PRIVATE KEY-----\n");
        for _ in 0..400 {
            unterminated.push_str("+MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n");
        }
        let (fallback, was_presliced) = preslice_diff_chunk(&unterminated, 500);
        assert!(!was_presliced);
        assert_eq!(fallback, unterminated);
    }

    #[test]
    fn git_state_fingerprint_tracks_worktree_and_commits() {
        let base = std::env::temp_dir().join(format!("promptlens-git-fp-{}", std::process::id()));
        let main_dir = base.join("main");
        let wt_dir = base.join("wt");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&main_dir).unwrap();

        let run = |dir: &Path, args: &[&str]| {
            let st = Command::new("git")
                .args([
                    "-c",
                    "user.email=test@example.com",
                    "-c",
                    "user.name=Test",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .current_dir(dir)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            st.is_ok_and(|s| s.success())
        };
        if !run(&main_dir, &["init", "-b", "main"]) {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        std::fs::write(main_dir.join("a.rs"), "pub fn a() {}\n").unwrap();
        assert!(run(&main_dir, &["add", "."]));
        assert!(run(&main_dir, &["commit", "-m", "init"]));
        assert!(run(
            &main_dir,
            &[
                "worktree",
                "add",
                "-b",
                "wt-branch",
                wt_dir.to_str().unwrap()
            ]
        ));

        let fp1 = GitStateFingerprint::capture(&wt_dir).expect("worktree fingerprint");
        let fp2 = GitStateFingerprint::capture(&wt_dir).expect("stable worktree fingerprint");
        assert_eq!(fp1, fp2);

        std::fs::write(wt_dir.join("a.rs"), "pub fn a() { let _ = 1; }\n").unwrap();
        assert!(run(&wt_dir, &["add", "a.rs"]));
        assert!(run(&wt_dir, &["commit", "-m", "wt commit"]));
        let fp3 = GitStateFingerprint::capture(&wt_dir).expect("updated worktree fingerprint");
        assert_ne!(
            fp1, fp3,
            "commit in linked worktree must change fingerprint"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn read_only_git_commands_do_not_mutate_index_on_mtime_bump() {
        let base = std::env::temp_dir().join(format!(
            "promptlens-git-no-index-mutate-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let run = |args: &[&str]| {
            let st = Command::new("git")
                .args([
                    "-c",
                    "user.email=test@example.com",
                    "-c",
                    "user.name=Test",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .current_dir(&base)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            st.is_ok_and(|s| s.success())
        };
        if !run(&["init", "-b", "main"]) {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        let tracked = base.join("a.rs");
        std::fs::write(&tracked, "pub fn a() { let _ = \"baseline\"; }\n").unwrap();
        assert!(run(&["add", "."]));
        assert!(run(&["commit", "-m", "init"]));

        let fp_before = GitStateFingerprint::capture(&base).expect("initial fingerprint");

        // Rewrite with identical HEAD content and a strictly newer mtime so Git's
        // stat-cache refresh path is triggered deterministically on Linux and Windows.
        std::fs::write(&tracked, "pub fn a() { let _ = \"baseline\"; }\n").unwrap();
        let bumped = std::time::SystemTime::now() + Duration::from_secs(2);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&tracked)
            .unwrap()
            .set_modified(bumped)
            .unwrap();

        let cancel = CancellationToken::new();
        let excludes = Excludes::default();
        let status = git_status(&base, &excludes, &cancel)
            .unwrap()
            .expect("git_status");
        assert!(!status.has_tracked_changes);
        assert!(status.changed.is_empty());

        let diff = run_combined_diff(&base, &[], &cancel).unwrap();
        assert!(matches!(diff, GitOutput::Ok(ref s) if s.trim().is_empty()));
        assert!(git_files(&base, &cancel).unwrap().is_some());
        assert!(git_log(&base, &cancel).unwrap().is_some());

        let fp_after = GitStateFingerprint::capture(&base).expect("post-read fingerprint");
        assert_eq!(
            fp_before, fp_after,
            "read-only git commands must not rewrite .git/index when a tracked file's mtime changes back to HEAD content"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn normalize_repo_status_path_maps_root_subdirectories_ancestors_and_siblings() {
        // Repository root (empty prefix) keeps paths as-is.
        assert_eq!(
            normalize_repo_status_path("src/main.rs", "").as_deref(),
            Some("src/main.rs")
        );
        assert_eq!(
            normalize_repo_status_path("scratch/", "").as_deref(),
            Some("scratch/")
        );

        // Subdirectory workspace: strips prefix for files and child directories.
        let prefix = "packages/app/";
        assert_eq!(
            normalize_repo_status_path("packages/app/src/index.ts", prefix).as_deref(),
            Some("src/index.ts")
        );
        assert_eq!(
            normalize_repo_status_path("packages/app/scratch/", prefix).as_deref(),
            Some("scratch/")
        );

        // Untracked directory equal to or containing the workspace prefix maps to "".
        assert_eq!(
            normalize_repo_status_path("packages/app/", prefix).as_deref(),
            Some("")
        );
        assert_eq!(
            normalize_repo_status_path("packages/", prefix).as_deref(),
            Some("")
        );

        // Sibling paths and partial-name collisions outside the workspace return None.
        assert_eq!(
            normalize_repo_status_path("packages/other/src/lib.rs", prefix),
            None
        );
        assert_eq!(normalize_repo_status_path("packages/other/", prefix), None);
        assert_eq!(
            normalize_repo_status_path("packages/app2/src/index.ts", prefix),
            None
        );
        assert_eq!(normalize_repo_status_path("packages-other/", prefix), None);
        assert_eq!(normalize_repo_status_path("README.md", prefix), None);
    }

    #[test]
    fn git_state_fingerprint_derives_workspace_prefix_in_subdir_and_worktree() {
        let base =
            std::env::temp_dir().join(format!("promptlens-git-fp-subdir-{}", std::process::id()));
        let main_dir = base.join("main");
        let wt_dir = base.join("wt");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(main_dir.join("packages/app/src")).unwrap();

        let run = |dir: &Path, args: &[&str]| {
            let st = Command::new("git")
                .args([
                    "-c",
                    "user.email=test@example.com",
                    "-c",
                    "user.name=Test",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .current_dir(dir)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            st.is_ok_and(|s| s.success())
        };
        if !run(&main_dir, &["init", "-b", "main"]) {
            let _ = std::fs::remove_dir_all(&base);
            return;
        }
        std::fs::write(main_dir.join("packages/app/src/lib.rs"), "pub fn a() {}\n").unwrap();
        assert!(run(&main_dir, &["add", "."]));
        assert!(run(&main_dir, &["commit", "-m", "init"]));
        assert!(run(
            &main_dir,
            &[
                "worktree",
                "add",
                "-b",
                "wt-subdir",
                wt_dir.to_str().unwrap()
            ]
        ));

        let root_fp = GitStateFingerprint::capture(&main_dir).expect("repo root fp");
        assert_eq!(root_fp.workspace_prefix, "");

        let subdir_fp =
            GitStateFingerprint::capture(&main_dir.join("packages/app")).expect("subdir fp");
        assert_eq!(subdir_fp.workspace_prefix, "packages/app/");
        assert_eq!(
            subdir_fp
                .normalize_status_path("packages/app/src/lib.rs")
                .as_deref(),
            Some("src/lib.rs")
        );

        let wt_subdir_fp =
            GitStateFingerprint::capture(&wt_dir.join("packages/app")).expect("wt subdir fp");
        assert_eq!(wt_subdir_fp.workspace_prefix, "packages/app/");
        assert_eq!(
            wt_subdir_fp
                .normalize_status_path("packages/app/src/lib.rs")
                .as_deref(),
            Some("src/lib.rs")
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
