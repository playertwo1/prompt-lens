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

/// Resultado de um `git`: `Ok(None)` em erro/timeout; `Err` só se cancelado.
fn run_git(
    root: &Path,
    args: &[String],
    timeout: Duration,
    max_bytes: usize,
    cancel: &CancellationToken,
) -> Result<Option<String>, Cancelled> {
    cancel.check()?;
    let mut cmd = Command::new("git");
    cmd.args([
        "-c",
        "core.quotepath=off",
        "-c",
        "color.ui=never",
        "-c",
        "core.fsmonitor=false",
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
        return Ok(None);
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return Ok(None);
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
        return Ok(None);
    }

    let buf = reader.join().unwrap_or_default();
    if buf.len() > max_bytes {
        let _ = child.kill();
        let _ = child.wait();
        return Ok(None);
    }

    // Stdout já fechou; colhe o status de saída respeitando o prazo restante.
    let Some(status) = wait_for_exit(child, deadline, cancel)? else {
        return Ok(None);
    };

    if !status.success() {
        return Ok(None);
    }
    let text = match String::from_utf8(buf) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    };
    Ok(Some(text))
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
fn has_git_marker(root: &Path) -> bool {
    let start = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    start.ancestors().any(|dir| dir.join(".git").exists())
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

pub struct GitStatus {
    /// Texto para o item `git:status` (cabeçalho `## branch` + até 60 linhas).
    pub text: String,
    /// Caminhos alterados (alimentam o boost de relevância).
    pub changed: HashSet<String>,
    /// `true` se o porcelain bruto teve qualquer linha não-cabeçalho que não começa com `?? `.
    pub has_tracked_changes: bool,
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
    for line in out.lines() {
        if let Some(branch) = line.strip_prefix("## ") {
            header = format!("## {branch}");
            continue;
        }
        if !line.is_empty() && !line.starts_with("?? ") {
            has_tracked_changes = true;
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

/// Diff contra `HEAD` (stat + patch), recusando arquivos sensíveis/excluídos.
/// Devolve `None` se houver exclusões demais (evita vazar por omissão) ou árvore limpa.
pub(super) fn git_diff_with_mask(
    root: &Path,
    max_chars: usize,
    excludes: &Excludes,
    mask_secrets: bool,
    cancel: &CancellationToken,
) -> Result<Option<GitDiff>, Cancelled> {
    let Some(names) = run_git(
        root,
        &args(&["diff", "HEAD", "--name-status", "-z", "-M", "--", "."]),
        Duration::from_millis(4000),
        2_000_000,
        cancel,
    )?
    else {
        return Ok(None);
    };
    let mut refused: HashSet<String> = HashSet::new();
    let mut kept_entries = 0usize;
    let mut tokens = names.split('\0').filter(|t| !t.is_empty());
    while let Some(status) = tokens.next() {
        let n_paths = if status.starts_with('R') || status.starts_with('C') {
            2
        } else {
            1
        };
        let paths: Vec<&str> = tokens.by_ref().take(n_paths).collect();
        if paths.is_empty() {
            continue;
        }
        let any_refused = paths
            .iter()
            .any(|p| is_sensitive(p) || is_agent_config(p) || !excludes.allows(p));
        if any_refused {
            refused.extend(paths.iter().map(|p| p.to_string()));
        } else {
            kept_entries += 1;
        }
    }
    if kept_entries == 0 || refused.len() > MAX_DIFF_EXCLUSIONS {
        return Ok(None);
    }
    let mut specs = safe_pathspecs();
    specs.extend(refused.iter().map(|p| format!(":(exclude,literal){p}")));

    let mut stat_args = args(&["diff", "HEAD", "-M", "--stat=100", "--"]);
    stat_args.extend(specs.iter().cloned());
    let mut patch_args = args(&["diff", "HEAD", "-M", "-U2", "--no-ext-diff", "--"]);
    patch_args.extend(specs);

    let (stat_res, patch_res) = std::thread::scope(|s| {
        let h_stat = s.spawn(|| {
            run_git(
                root,
                &stat_args,
                Duration::from_millis(4000),
                4_000_000,
                cancel,
            )
        });
        let h_patch = s.spawn(|| {
            run_git(
                root,
                &patch_args,
                Duration::from_millis(4000),
                4_000_000,
                cancel,
            )
        });
        let stat_res = h_stat.join().unwrap_or(Err(Cancelled));
        let patch_res = h_patch.join().unwrap_or(Err(Cancelled));
        (stat_res, patch_res)
    });
    let stat = stat_res?;
    let Some(patch) = patch_res? else {
        return Ok(None);
    };
    if patch.trim().is_empty() {
        return Ok(None);
    }

    let mut masked = 0usize;
    let mut entries: Vec<RedactionEntry> = Vec::new();
    let mut redacted = String::new();
    let mut acc_chars = 0usize;
    let mut truncated = false;

    for part in split_diff(&patch) {
        if acc_chars >= max_chars {
            truncated = true;
            break;
        }
        let remaining = max_chars - acc_chars;
        let path = diff_b_path(part).unwrap_or_default();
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
    if let Some(stat) = stat.filter(|s| !s.trim().is_empty()) {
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

fn diff_b_path(part: &str) -> Option<String> {
    let first = part.lines().next()?;
    let rest = first.strip_prefix("diff --git ")?;
    let idx = rest.rfind(" b/")?;
    Some(rest[idx + 3..].to_string())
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
}
