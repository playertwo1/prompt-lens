//! Coleta Git (port de `src/context/git.ts`).
//!
//! Todo `git` roda sem shell, sem janela de console no Windows, com timeout e
//! cancelamento cooperativo (o processo filho é morto ao cancelar).

use super::cancel::{CancellationToken, Cancelled};
use super::files::{Excludes, is_agent_config, is_personal_notes, is_sensitive};
use super::secrets::{redact_file_counted, redact_secrets_counted};
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
const SENSITIVE_GLOB_NAMES: &[&str] = &[
    ".env*",
    "*.env",
    "*.pem",
    "*.key",
    "*.p12",
    "*.pfx",
    "*.p8",
    "*.ppk",
    "*.keystore",
    "*.jks",
    "keystore.properties",
    "id_rsa*",
    "id_dsa*",
    "id_ecdsa*",
    "id_ed25519*",
    ".npmrc",
    ".netrc",
    ".pgpass",
    ".pypirc",
    ".htpasswd",
    "kubeconfig",
    "*.tfvars",
    "*.tfvars.json",
    "*.tfstate",
    "*.tfstate.*",
    "*service*account*.json",
    "password*.txt",
    "password*.csv",
];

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
    // Ler em outra thread evita deadlock com saídas grandes; ao atingir o
    // limite o cano é fechado e o git termina com SIGPIPE/EPIPE.
    let done = Arc::new(AtomicBool::new(false));
    let reader_done = Arc::clone(&done);
    let reader_cancel = cancel.clone();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stdout)
            .take(max_bytes as u64 + 1)
            .read_to_end(&mut buf);
        reader_done.store(true, Ordering::Release);
        reader_cancel.notify_sync();
        buf
    });
    let deadline = Instant::now() + timeout;
    match cancel.wait_until_or_cancelled(deadline, || done.load(Ordering::Acquire)) {
        Err(Cancelled) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Cancelled);
        }
        Ok(false) => {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        Ok(true) => {}
    }
    let buf = reader.join().unwrap_or_default();
    // Estourar o buffer descarta a saída (o original falha com maxBuffer).
    if buf.len() > max_bytes {
        let _ = child.kill();
        let _ = child.wait();
        return Ok(None);
    }
    let Ok(status) = child.wait() else {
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
    for line in out.lines() {
        if let Some(branch) = line.strip_prefix("## ") {
            header = format!("## {branch}");
            continue;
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
    Ok(Some(GitStatus { text, changed }))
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
    for name in SENSITIVE_GLOB_NAMES {
        specs.push(format!(":(exclude,glob,icase)**/{name}"));
    }
    for word in ["secret", "secrets", "credential", "credentials"] {
        for pat in [
            word.to_string(),
            format!("{word}[._-]*"),
            format!("*[._-]{word}"),
            format!("*[._-]{word}[._-]*"),
        ] {
            specs.push(format!(":(exclude,glob,icase)**/{pat}"));
        }
    }
    for folder in ["secrets", ".ssh"] {
        specs.push(format!(":(exclude,glob,icase)**/{folder}/**"));
    }
    for lock in LOCKFILES {
        specs.push(format!(":(exclude,glob)**/{lock}"));
    }
    specs.push(":(exclude,glob)**/*.min.*".to_string());
    specs.push(":(exclude,glob)**/*.map".to_string());
    specs
}

/// Corta `text` em `max_chars` já mascarado: pega um pouco além do limite,
/// descarta a palavra/linha pela metade, mascara tudo e só então fatia.
pub fn masked_start(text: &str, max_chars: usize) -> (String, usize) {
    if text.chars().count() <= max_chars {
        let (t, n) = redact_secrets_counted(text);
        return (t, n);
    }
    let head: String = text.chars().take(max_chars + 2000).collect();
    let trimmed = match head.rfind(char::is_whitespace) {
        Some(i) => &head[..i],
        None => head.as_str(),
    };
    let (masked, n) = redact_secrets_counted(trimmed);
    (masked.chars().take(max_chars).collect(), n)
}

/// Fatia um texto já redigido em até `max_chars` caracteres, preferindo cortar
/// em fronteira de espaço em branco para não quebrar palavras ou tokens pela metade.
fn truncate_at_whitespace(text: &str, max_chars: usize) -> &str {
    let Some((end, _)) = text.char_indices().nth(max_chars) else {
        return text;
    };
    let prefix = &text[..end];
    match prefix.rfind(char::is_whitespace) {
        Some(i) if i > 0 => prefix[..i].trim_end(),
        _ => prefix,
    }
}

pub struct GitDiff {
    pub text: String,
    pub masked: usize,
}

/// Diff contra `HEAD` (stat + patch), recusando arquivos sensíveis/excluídos.
/// Devolve `None` se houver exclusões demais (evita vazar por omissão).
pub fn git_diff(
    root: &Path,
    max_chars: usize,
    excludes: &Excludes,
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
    let mut allowed_count = 0usize;
    let mut tokens = names.split('\0').filter(|t| !t.is_empty());
    while let Some(status) = tokens.next() {
        let n_paths = if status.starts_with('R') || status.starts_with('C') {
            2
        } else {
            1
        };
        let paths: Vec<&str> = tokens.by_ref().take(n_paths).collect();
        let any_refused = paths
            .iter()
            .any(|p| is_sensitive(p) || is_agent_config(p) || !excludes.allows(p));
        if any_refused {
            refused.extend(paths.iter().map(|p| p.to_string()));
        } else if !paths.is_empty() {
            allowed_count += 1;
        }
    }
    if allowed_count == 0 || refused.len() > MAX_DIFF_EXCLUSIONS {
        return Ok(None);
    }
    let mut specs = safe_pathspecs();
    specs.extend(refused.iter().map(|p| format!(":(exclude,literal){p}")));

    let mut stat_args = args(&["diff", "HEAD", "-M", "--stat=100", "--"]);
    stat_args.extend(specs.iter().cloned());
    let stat = run_git(
        root,
        &stat_args,
        Duration::from_millis(4000),
        4_000_000,
        cancel,
    )?;
    let mut patch_args = args(&["diff", "HEAD", "-M", "-U2", "--no-ext-diff", "--"]);
    patch_args.extend(specs);
    let Some(patch) = run_git(
        root,
        &patch_args,
        Duration::from_millis(4000),
        4_000_000,
        cancel,
    )?
    else {
        return Ok(None);
    };
    if patch.trim().is_empty() {
        return Ok(None);
    }

    let mut masked = 0usize;
    let mut redacted = String::new();
    for part in split_diff(&patch) {
        let path = diff_b_path(part).unwrap_or_default();
        let (text, n) = redact_file_counted(&path, part);
        masked += n;
        redacted.push_str(&text);
    }
    let mut text = String::new();
    if let Some(stat) = stat.filter(|s| !s.trim().is_empty()) {
        let (s, n) = redact_secrets_counted(stat.trim_end());
        masked += n;
        text.push_str(&s);
        text.push_str("\n\n");
    }
    if redacted.chars().count() > max_chars {
        text.push_str(truncate_at_whitespace(&redacted, max_chars));
        text.push_str("\n…(diff truncated)");
    } else {
        text.push_str(redacted.trim_end());
    }
    Ok(Some(GitDiff { text, masked }))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_at_whitespace_slices_cleanly_without_re_redacting() {
        let already = "alpha beta [redacted] gamma delta";
        assert_eq!(truncate_at_whitespace(already, 100), already);
        assert_eq!(truncate_at_whitespace(already, 12), "alpha beta");
        assert_eq!(truncate_at_whitespace("abcdefghij", 4), "abcd");
    }

    #[test]
    fn masked_start_keeps_public_unredacted_behavior() {
        let raw = format!(
            "prefix OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz123456 {}",
            "word ".repeat(600)
        );
        let (cut, n) = masked_start(&raw, 64);
        assert_eq!(n, 1);
        assert!(cut.contains("[redacted]"));
        assert!(!cut.contains("sk-abcdef"));
        assert!(cut.chars().count() <= 64);
    }

    #[test]
    fn run_git_cancellation_terminates_promptly() {
        let token = CancellationToken::new();
        let trigger = token.clone();
        // Spawn a git command that blocks via a slow config/rev-list or sleep alias.
        // Using `-c alias.slow=!sleep 5` works on Unix shells; if git is absent, skip.
        if Command::new("git")
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return;
        }
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(25));
            trigger.cancel();
        });
        let started = Instant::now();
        let res = run_git(
            Path::new("."),
            &args(&["-c", "alias.slow=!sleep 2", "slow"]),
            Duration::from_secs(5),
            1024,
            &token,
        );
        handle.join().unwrap();
        assert_eq!(res, Err(Cancelled));
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "cancellation took {:?}",
            started.elapsed()
        );
    }
}
