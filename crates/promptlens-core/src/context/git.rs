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
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stdout)
            .take(max_bytes as u64 + 1)
            .read_to_end(&mut buf);
        buf
    });
    let started = Instant::now();
    let success = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => {
                if started.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(_) => return Ok(None),
        }
    };
    let buf = reader.join().unwrap_or_default();
    // Estourar o buffer descarta a saída (o original falha com maxBuffer).
    if !success && buf.len() <= max_bytes {
        return Ok(None);
    }
    if buf.len() > max_bytes {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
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
    let has_git_env = std::env::var_os("GIT_DIR").is_some_and(|v| !v.is_empty())
        || std::env::var_os("GIT_WORK_TREE").is_some_and(|v| !v.is_empty());
    if has_git_env {
        let out = run_git(
            root,
            &args(&["branch", "--show-current"]),
            Duration::from_millis(2000),
            10_000,
            cancel,
        )?;
        return Ok(out.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
    }
    Ok(crate::variables::read_branch_fast(root))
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
    /// Verdadeiro se `--porcelain=v1` bruto contém qualquer linha não-cabeçalho
    /// que não começa com `?? ` (antes dos filtros de sensíveis/exclusão).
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
        if line.is_empty() {
            continue;
        }
        if !line.starts_with("?? ") {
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
    let mut has_allowed = false;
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
            has_allowed = true;
        }
    }
    if !has_allowed || refused.len() > MAX_DIFF_EXCLUSIONS {
        return Ok(None);
    }
    let mut specs = safe_pathspecs();
    specs.extend(refused.iter().map(|p| format!(":(exclude,literal){p}")));

    let mut stat_args = args(&["diff", "HEAD", "-M", "--stat=100", "--"]);
    stat_args.extend(specs.iter().cloned());
    let mut patch_args = args(&["diff", "HEAD", "-M", "-U2", "--no-ext-diff", "--"]);
    patch_args.extend(specs);

    let (stat, patch) = std::thread::scope(|s| {
        let stat_handle = s.spawn(|| {
            run_git(
                root,
                &stat_args,
                Duration::from_millis(4000),
                4_000_000,
                cancel,
            )
        });
        let patch = run_git(
            root,
            &patch_args,
            Duration::from_millis(4000),
            4_000_000,
            cancel,
        );
        let stat = stat_handle.join().unwrap_or(Ok(None));
        (stat, patch)
    });
    let stat = stat?;
    let Some(patch) = patch? else {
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
        let (cut, n) = masked_start(&redacted, max_chars);
        masked += n;
        text.push_str(&cut);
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
