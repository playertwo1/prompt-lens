//! CLIs de assinatura (`src/cli.ts` do fork): Claude Code, Codex, Agy CLI e `custom-cli`.
//!
//! - detecção no `PATH` (com `PATHEXT` no Windows), no `Path` do Registro e nas pastas padrão dos instaladores;
//! - argumentos one-shot **exatamente** como na especificação;
//! - execução assíncrona, sem janela preta (`CREATE_NO_WINDOW`), numa pasta temporária vazia, com
//!   timeout e cancelamento que mata a árvore de processos.

use crate::context::CancellationToken;
use crate::error::{ErrorCode, LlmError};
use crate::prompts::strip_think;
use regex::Regex;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub const INSTRUCTION: &str =
    "Follow the instructions in the input exactly and output only the final prompt.";
pub const NOT_THE_PROJECT: &str = "You are running in an empty temporary folder that is not the user's project. What you know about your own working directory, whether it is a git repository, your platform, your shell or your tools says nothing about that project: never mention it and never rely on it. The agent that receives your prompt works inside the user's project and can read all of it.";

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CliKind {
    ClaudeCode,
    Codex,
    AgyCli,
    CustomCli,
}

impl CliKind {
    /// Preset (`claude-code`, `codex`, `agy-cli`, `custom-cli`) → tipo. `gemini-cli` é o nome
    /// antigo do Agy CLI e continua aceito para perfis salvos antes da troca.
    pub fn from_preset(preset: &str) -> Option<Self> {
        Some(match preset {
            "claude-code" => CliKind::ClaudeCode,
            "codex" => CliKind::Codex,
            "agy-cli" | "gemini-cli" => CliKind::AgyCli,
            "custom-cli" => CliKind::CustomCli,
            _ => return None,
        })
    }

    pub fn preset_id(self) -> &'static str {
        match self {
            CliKind::ClaudeCode => "claude-code",
            CliKind::Codex => "codex",
            CliKind::AgyCli => "agy-cli",
            CliKind::CustomCli => "custom-cli",
        }
    }

    /// `CLI_BINARIES` (o `custom-cli` não tem binário fixo).
    pub fn binary(self) -> Option<&'static str> {
        match self {
            CliKind::ClaudeCode => Some("claude"),
            CliKind::Codex => Some("codex"),
            CliKind::AgyCli => Some("agy"),
            CliKind::CustomCli => None,
        }
    }
}

/// `SAFE_TOKEN = /^[\w.:/=@+,-]{1,200}$/` (`\w` do JS é só ASCII).
pub fn is_safe_token(s: &str) -> bool {
    (1..=200).contains(&s.len())
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'_' | b'.' | b':' | b'/' | b'=' | b'@' | b'+' | b',' | b'-'
                )
        })
}

/// `cliArgs`: argumentos do modo one-shot. `model` e argumentos custom fora do `SAFE_TOKEN` são
/// descartados. `out_file` e `images` só valem para o Codex. `effort` (`low|medium|high`) vale para
/// Claude Code (`--effort`), Codex (`-c model_reasoning_effort=`) e Agy CLI (`--effort`).
pub fn cli_args(
    kind: CliKind,
    model: &str,
    effort: Option<&str>,
    out_file: Option<&str>,
    images: &[String],
    custom_args: &str,
) -> Vec<String> {
    let s = |v: &str| v.to_string();
    let model_ok = is_safe_token(model);
    let effort = effort.filter(|e| matches!(*e, "low" | "medium" | "high"));
    match kind {
        CliKind::ClaudeCode => {
            let mut a: Vec<String> = [
                "-p",
                "--output-format",
                "text",
                "--tools",
                "",
                "--no-session-persistence",
                "--setting-sources",
                "",
                "--system-prompt",
                INSTRUCTION,
            ]
            .iter()
            .map(|v| s(v))
            .collect();
            if model_ok {
                a.extend([s("--model"), s(model)]);
            }
            if let Some(e) = effort {
                a.extend([s("--effort"), s(e)]);
            }
            a
        }
        CliKind::Codex => {
            let mut a: Vec<String> = [
                "exec",
                "--skip-git-repo-check",
                "--ephemeral",
                "--sandbox",
                "read-only",
                "--ignore-rules",
                "--color",
                "never",
            ]
            .iter()
            .map(|v| s(v))
            .collect();
            if let Some(out) = out_file {
                a.extend([s("-o"), s(out)]);
            }
            if model_ok {
                a.extend([s("-m"), s(model)]);
            }
            if let Some(e) = effort {
                a.extend([s("-c"), format!("model_reasoning_effort={e}")]);
            }
            for img in images {
                a.extend([s("-i"), s(img)]);
            }
            a.push(s("-"));
            a
        }
        CliKind::AgyCli => {
            let mut a: Vec<String> = ["-p", "--output-format", "text", "--disable-slash-commands"]
                .iter()
                .map(|v| s(v))
                .collect();
            if model_ok {
                a.extend([s("--model"), s(model)]);
            }
            if let Some(e) = effort {
                a.extend([s("--effort"), s(e)]);
            }
            a
        }
        CliKind::CustomCli => custom_args
            .split_whitespace()
            .filter(|t| is_safe_token(t))
            .map(s)
            .collect(),
    }
}

/// Texto enviado no stdin para todos os tipos de CLI.
pub fn stdin_payload(system: &str, user: &str) -> String {
    format!("<instructions>\n{system}\n\n{NOT_THE_PROJECT}\n</instructions>\n\n{user}")
}

// ---------------------------------------------------------------------------
// Detecção
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedCli {
    pub kind: CliKind,
    pub binary: String,
    pub path: PathBuf,
}

fn pathext_list(pathext: &str) -> Vec<String> {
    pathext
        .split(';')
        .map(|e| e.trim().to_lowercase())
        .filter(|e| e.starts_with('.'))
        .collect()
}

/// Extensões que o `CreateProcess` consegue executar, na ordem de preferência: o binário nativo
/// (`.exe`) vence os shims do npm (`.cmd`/`.bat`), que dependem do `cmd.exe` e do `node` no `PATH`.
const WINDOWS_RUNNABLE_EXTS: [&str; 4] = [".exe", ".cmd", ".bat", ".com"];

/// `pathext` filtrado para o que roda de verdade, já ordenado por [`WINDOWS_RUNNABLE_EXTS`].
/// No Windows, `PATHEXT` vazio ou sem nada executável cai na lista padrão.
fn runnable_exts(pathext: &str) -> Vec<&'static str> {
    let listed = pathext_list(pathext);
    let exts: Vec<&'static str> = WINDOWS_RUNNABLE_EXTS
        .into_iter()
        .filter(|e| listed.iter().any(|l| l == e))
        .collect();
    if exts.is_empty() && cfg!(windows) {
        WINDOWS_RUNNABLE_EXTS.to_vec()
    } else {
        exts
    }
}

/// Procura `name` em `path_var` (lista de pastas).
///
/// No Windows (ou quando `pathext` lista extensões executáveis) só devolve arquivos **com**
/// extensão executável, nunca o script sem extensão que o npm deixa ao lado do `.cmd` (um bash
/// script que o `CreateProcess` não executa). A ordem é por extensão (`.exe` > `.cmd` > `.bat` >
/// `.com`) em todas as pastas, e só depois pela ordem do `PATH`. Nos demais sistemas exige o bit
/// de execução.
pub fn find_executable(name: &str, path_var: &OsStr, pathext: &str) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = std::env::split_paths(path_var)
        .filter(|d| !d.as_os_str().is_empty())
        .collect();
    let exts = runnable_exts(pathext);
    if cfg!(windows) || !exts.is_empty() {
        // Nome já com extensão executável (`tool.exe`): vale como está.
        let explicit = Path::new(name)
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|e| {
                WINDOWS_RUNNABLE_EXTS.contains(&format!(".{}", e.to_lowercase()).as_str())
            });
        if explicit && let Some(found) = dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()) {
            return Some(found);
        }
        for ext in exts {
            if let Some(found) = dirs
                .iter()
                .map(|d| d.join(format!("{name}{ext}")))
                .find(|p| p.is_file())
            {
                return Some(found);
            }
        }
        None
    } else {
        dirs.iter()
            .map(|d| d.join(name))
            .find(|p| is_executable_file(p))
    }
}

#[cfg(unix)]
fn is_executable_file(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable_file(p: &Path) -> bool {
    p.is_file()
}

/// Detecta `claude`, `codex` e `agy` em `path_var`.
pub fn detect_clis(path_var: &OsStr, pathext: &str) -> Vec<DetectedCli> {
    [CliKind::ClaudeCode, CliKind::Codex, CliKind::AgyCli]
        .into_iter()
        .filter_map(|kind| {
            let binary = kind.binary()?;
            find_executable(binary, path_var, pathext).map(|path| DetectedCli {
                kind,
                binary: binary.to_string(),
                path,
            })
        })
        .collect()
}

/// Pastas onde os instaladores de CLIs costumam deixar o executável no Windows, como
/// `(variável de ambiente, subpastas)`.
const WINDOWS_CLI_DIRS: &[(&str, &[&str])] = &[
    ("USERPROFILE", &[".local", "bin"]),
    ("LOCALAPPDATA", &["Programs", "OpenAI", "Codex", "bin"]),
    ("LOCALAPPDATA", &["agy", "bin"]),
    ("APPDATA", &["npm"]),
    ("USERPROFILE", &[".bun", "bin"]),
    ("USERPROFILE", &[".cargo", "bin"]),
    ("USERPROFILE", &[".claude", "local"]),
];

/// As pastas de [`WINDOWS_CLI_DIRS`] resolvidas com `env` (variável ausente ou vazia é pulada).
pub fn windows_cli_dirs(env: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    WINDOWS_CLI_DIRS
        .iter()
        .filter_map(|(var, parts)| {
            let base = env(var).filter(|b| !b.is_empty())?;
            Some(
                parts
                    .iter()
                    .fold(PathBuf::from(base), |dir, part| dir.join(part)),
            )
        })
        .collect()
}

fn dir_key(dir: &Path) -> String {
    let text = dir.to_string_lossy();
    let trimmed = text.trim_end_matches(['\\', '/']);
    if cfg!(windows) {
        trimmed.to_lowercase()
    } else {
        trimmed.to_string()
    }
}

/// `base` (um `PATH`) seguido de `extra`, sem repetir pastas (no Windows ignora maiúsculas e a
/// barra final).
pub fn merge_search_paths(base: &OsStr, extra: impl IntoIterator<Item = PathBuf>) -> OsString {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(base)
        .filter(|d| !d.as_os_str().is_empty())
        .collect();
    let mut seen: std::collections::HashSet<String> = dirs.iter().map(|d| dir_key(d)).collect();
    for dir in extra {
        if !dir.as_os_str().is_empty() && seen.insert(dir_key(&dir)) {
            dirs.push(dir);
        }
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| base.to_os_string())
}

/// Troca `%VAR%` pelo valor de `lookup` (o que não existe fica como está), como os `Path` do
/// Registro do Windows (`REG_EXPAND_SZ`) exigem.
pub fn expand_env_vars(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 && lookup(&after[..end]).is_some() => {
                out.push_str(&lookup(&after[..end]).unwrap_or_default());
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `Path` de usuário e de máquina gravados no Registro: o que um programa aberto pelo Menu Iniciar
/// ou pelo Explorer deveria enxergar, mesmo com o ambiente herdado desatualizado.
#[cfg(windows)]
fn registry_path_dirs() -> Vec<PathBuf> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let user = read_registry_path(HKEY_CURRENT_USER, "Environment");
    let machine = read_registry_path(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
    );
    [user, machine]
        .into_iter()
        .flatten()
        .flat_map(|raw| {
            let expanded = expand_env_vars(&raw, |v| std::env::var(v).ok());
            std::env::split_paths(&expanded)
                .filter(|d| !d.as_os_str().is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(not(windows))]
fn registry_path_dirs() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(windows)]
fn read_registry_path(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
) -> Option<String> {
    use windows::Win32::System::Registry::{
        KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;
    let subkey: Vec<u16> = subkey.encode_utf16().chain(Some(0)).collect();
    let name: Vec<u16> = "Path".encode_utf16().chain(Some(0)).collect();
    let mut key = windows::Win32::System::Registry::HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            root,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        )
        .is_err()
        {
            return None;
        }
        let mut bytes = 0u32;
        let mut value = None;
        if RegQueryValueExW(
            key,
            PCWSTR(name.as_ptr()),
            None,
            None,
            None,
            Some(&mut bytes),
        )
        .is_ok()
            && bytes > 0
        {
            let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
            let mut size = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                key,
                PCWSTR(name.as_ptr()),
                None,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
            .is_ok()
            {
                let units = (size as usize / 2).min(buf.len());
                value = Some(
                    String::from_utf16_lossy(&buf[..units])
                        .trim_end_matches('\0')
                        .to_string(),
                );
            }
        }
        let _ = RegCloseKey(key);
        value
    }
}

fn default_pathext() -> String {
    std::env::var("PATHEXT").unwrap_or_else(|_| {
        if cfg!(windows) {
            ".COM;.EXE;.BAT;.CMD".into()
        } else {
            String::new()
        }
    })
}

/// Onde procurar CLIs: o `PATH` do processo; no Windows, também o `Path` do Registro e as pastas
/// padrão dos instaladores (só as que existem), sem repetir nada.
pub fn search_path() -> OsString {
    search_path_from(&std::env::var_os("PATH").unwrap_or_default())
}

fn search_path_from(base: &OsStr) -> OsString {
    if !cfg!(windows) {
        return base.to_os_string();
    }
    let known = windows_cli_dirs(|var| std::env::var_os(var))
        .into_iter()
        .filter(|d| d.is_dir());
    merge_search_paths(base, registry_path_dirs().into_iter().chain(known))
}

/// Detecta `claude`, `codex` e `agy` onde um usuário os instalaria de fato: no `PATH` do
/// processo mais, no Windows, o `Path` do Registro e as pastas padrão (ver [`search_path`]). É o
/// que mantém o app achando as CLIs quando aberto pelo Menu Iniciar, com `PATH` herdado antigo.
pub fn detect_installed_clis() -> Vec<DetectedCli> {
    detect_clis(&search_path(), &default_pathext())
}

/// Resolve o executável de um perfil CLI: o `custom-cli` usa `command` (caminho ou nome no `PATH`).
pub fn resolve_executable(kind: CliKind, command: &str) -> Option<PathBuf> {
    let path_var = search_path();
    let pathext = default_pathext();
    match kind.binary() {
        Some(bin) => find_executable(bin, &path_var, &pathext),
        None => {
            let c = command.trim();
            if c.is_empty() {
                return None;
            }
            let p = Path::new(c);
            if p.is_absolute() {
                p.is_file().then(|| p.to_path_buf())
            } else {
                find_executable(c, &path_var, &pathext)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Execução
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct CliRunConfig {
    pub kind: CliKind,
    pub executable: PathBuf,
    pub model: String,
    /// Esforço de raciocínio (`low|medium|high`); `None` = Auto.
    pub effort: Option<String>,
    pub custom_args: String,
    /// Imagens por caminho (só o Codex usa `-i`).
    pub image_paths: Vec<String>,
    pub timeout: Duration,
}

static SIGN_IN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)log ?in|auth|sign in|credential|unauthori[sz]ed|401").unwrap()
});
static LIMIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)limit|quota|429|rate").unwrap());

/// Classifica a saída de um CLI que terminou com código diferente de zero.
pub fn classify_failure(stdout: &str, stderr: &str) -> LlmError {
    let source = if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    let lines: Vec<&str> = source.trim().lines().collect();
    let tail = lines[lines.len().saturating_sub(3)..].join("\n");
    let detail: String = tail.chars().take(300).collect();
    if SIGN_IN.is_match(&detail) {
        LlmError::new(ErrorCode::ActionFailed, "error.cli_sign_in").with_detail(detail)
    } else if LIMIT.is_match(&detail) {
        LlmError::new(ErrorCode::RateLimited, "error.cli_failed").with_detail(detail)
    } else {
        LlmError::new(ErrorCode::ActionFailed, "error.cli_failed").with_detail(detail)
    }
}

/// `cmdQuote`: aspas para o `cmd.exe`, recusando o que ele reinterpretaria.
pub fn cmd_quote(arg: &str) -> Result<String, LlmError> {
    if arg.chars().any(|c| {
        matches!(
            c,
            '"' | '%' | '^' | '&' | '|' | '<' | '>' | '!' | '\r' | '\n'
        )
    }) {
        return Err(
            LlmError::new(ErrorCode::InvalidParams, "error.cli_unsafe_arg")
                .with_detail(arg.chars().take(60).collect::<String>()),
        );
    }
    Ok(format!("\"{arg}\""))
}

fn is_cmd_shim(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// Pasta temporária vazia (`enhance-prompt-*`), removida ao sair do escopo.
struct ScratchDir(PathBuf);

static SCRATCH_SEQ: AtomicU64 = AtomicU64::new(0);

impl ScratchDir {
    fn create() -> std::io::Result<Self> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "enhance-prompt-{}-{:x}-{}",
            std::process::id(),
            nanos,
            SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn build_command(
    executable: &Path,
    args: &[String],
    cwd: &Path,
) -> Result<tokio::process::Command, LlmError> {
    let mut cmd;
    if cfg!(windows) && is_cmd_shim(executable) {
        // `cmd.exe /d /s /c ""shim" "arg" ..."`: cada pedaço entre aspas, validado por `cmd_quote`.
        let mut line = cmd_quote(&executable.to_string_lossy())?;
        for a in args {
            line.push(' ');
            line.push_str(&cmd_quote(a)?);
        }
        cmd = tokio::process::Command::new(
            std::env::var_os("COMSPEC").unwrap_or_else(|| OsString::from("cmd.exe")),
        );
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.as_std_mut()
                .args(["/d", "/s", "/c"])
                .raw_arg(format!("\"{line}\""));
        }
        #[cfg(not(windows))]
        {
            let _ = line;
        }
    } else {
        cmd = tokio::process::Command::new(executable);
        cmd.args(args);
    }
    // Um app aberto pelo Menu Iniciar herda um `PATH` antigo: o shim `.cmd` do npm precisa achar o
    // `node` (e a CLI as ferramentas dela), então o filho recebe o mesmo `PATH` da detecção.
    cmd.env("PATH", search_path());
    cmd.current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    #[cfg(unix)]
    cmd.process_group(0);
    Ok(cmd)
}

/// Mata o processo e seus filhos (`taskkill /T /F` no Windows; grupo de processos no POSIX).
async fn kill_tree(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    #[cfg(windows)]
    {
        let mut k = tokio::process::Command::new("taskkill");
        k.args(["/pid", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        k.creation_flags(CREATE_NO_WINDOW);
        let _ = k.status().await;
    }
    #[cfg(unix)]
    {
        let _ = tokio::process::Command::new("kill")
            .args(["-TERM", &format!("-{pid}")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
}

async fn read_all<R: tokio::io::AsyncRead + Unpin>(mut r: R) -> Vec<u8> {
    let mut buf = Vec::new();
    let _ = r.read_to_end(&mut buf).await;
    buf
}

async fn wait_cancelled(cancel: &CancellationToken) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Executa o CLI uma vez e devolve o prompt melhorado.
pub async fn run_cli(
    cfg: &CliRunConfig,
    system: &str,
    user: &str,
    cancel: &CancellationToken,
) -> Result<String, LlmError> {
    if cancel.is_cancelled() {
        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
    }
    let scratch = ScratchDir::create().map_err(|e| {
        LlmError::new(ErrorCode::ActionFailed, "error.cli_failed").with_detail(e.to_string())
    })?;
    let out_file = (cfg.kind == CliKind::Codex).then(|| scratch.0.join("last-message.txt"));
    let args = cli_args(
        cfg.kind,
        &cfg.model,
        cfg.effort.as_deref(),
        out_file
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
            .as_deref(),
        &cfg.image_paths,
        &cfg.custom_args,
    );
    let mut command = build_command(&cfg.executable, &args, &scratch.0)?;
    let mut child = command.spawn().map_err(|e| {
        LlmError::new(ErrorCode::ActionFailed, "error.cli_not_found")
            .with_detail(format!("{}: {e}", cfg.executable.display()))
    })?;
    let pid = child.id();
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");
    let payload = stdin_payload(system, user);

    let work = async {
        let write = async move {
            if let Some(mut s) = stdin {
                let _ = s.write_all(payload.as_bytes()).await;
                let _ = s.shutdown().await;
            }
        };
        let (_, out, err) = tokio::join!(write, read_all(stdout), read_all(stderr));
        let status = child.wait().await;
        (status, out, err)
    };

    let (status, out, err) = tokio::select! {
        r = work => r,
        () = wait_cancelled(cancel) => {
            kill_tree(pid).await;
            return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
        }
        () = tokio::time::sleep(cfg.timeout) => {
            kill_tree(pid).await;
            return Err(LlmError::new(ErrorCode::Timeout, "error.model_timeout"));
        }
    };
    let stdout = String::from_utf8_lossy(&out).to_string();
    let stderr = String::from_utf8_lossy(&err).to_string();
    let status = status.map_err(|e| {
        LlmError::new(ErrorCode::ActionFailed, "error.cli_failed").with_detail(e.to_string())
    })?;
    if !status.success() {
        return Err(classify_failure(&stdout, &stderr));
    }
    let raw = match &out_file {
        Some(p) => std::fs::read_to_string(p).unwrap_or(stdout),
        None => stdout,
    };
    let text = strip_think(&raw);
    if text.is_empty() {
        return Err(LlmError::new(ErrorCode::ActionFailed, "error.cli_empty"));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn cli_args_fixture_cases() {
        assert_eq!(
            cli_args(CliKind::ClaudeCode, "haiku", None, None, &[], ""),
            v(&[
                "-p",
                "--output-format",
                "text",
                "--tools",
                "",
                "--no-session-persistence",
                "--setting-sources",
                "",
                "--system-prompt",
                INSTRUCTION,
                "--model",
                "haiku"
            ])
        );
        let unsafe_model = cli_args(CliKind::ClaudeCode, "x; rm -rf /", None, None, &[], "");
        assert!(!unsafe_model.contains(&"--model".to_string()));
        assert_eq!(
            cli_args(
                CliKind::Codex,
                "gpt-5",
                None,
                Some("/tmp/last-message.txt"),
                &v(&["/tmp/a.png"]),
                ""
            ),
            v(&[
                "exec",
                "--skip-git-repo-check",
                "--ephemeral",
                "--sandbox",
                "read-only",
                "--ignore-rules",
                "--color",
                "never",
                "-o",
                "/tmp/last-message.txt",
                "-m",
                "gpt-5",
                "-i",
                "/tmp/a.png",
                "-"
            ])
        );
        assert_eq!(
            cli_args(CliKind::AgyCli, "", None, None, &[], ""),
            v(&["-p", "--output-format", "text", "--disable-slash-commands"])
        );
        assert_eq!(
            cli_args(CliKind::AgyCli, "gemini-4-neon", None, None, &[], ""),
            v(&[
                "-p",
                "--output-format",
                "text",
                "--disable-slash-commands",
                "--model",
                "gemini-4-neon"
            ])
        );
        assert!(
            !cli_args(CliKind::AgyCli, "x; rm -rf /", None, None, &[], "")
                .contains(&"--model".to_string())
        );
        assert_eq!(
            cli_args(
                CliKind::CustomCli,
                "",
                None,
                None,
                &[],
                "run --quiet $(evil) \"x\""
            ),
            v(&["run", "--quiet"])
        );
    }

    #[test]
    fn effort_maps_to_each_cli_flag() {
        let cc = cli_args(CliKind::ClaudeCode, "sonnet", Some("high"), None, &[], "");
        assert_eq!(
            &cc[cc.len() - 4..],
            ["--model", "sonnet", "--effort", "high"]
        );
        // Auto (None) e valores fora da lista não emitem a flag.
        assert!(
            !cli_args(CliKind::ClaudeCode, "sonnet", None, None, &[], "")
                .contains(&"--effort".to_string())
        );
        assert!(
            !cli_args(CliKind::ClaudeCode, "sonnet", Some("max; x"), None, &[], "")
                .contains(&"--effort".to_string())
        );

        let cx = cli_args(
            CliKind::Codex,
            "gpt-5",
            Some("low"),
            Some("/tmp/o.txt"),
            &[],
            "",
        );
        assert_eq!(
            cx,
            v(&[
                "exec",
                "--skip-git-repo-check",
                "--ephemeral",
                "--sandbox",
                "read-only",
                "--ignore-rules",
                "--color",
                "never",
                "-o",
                "/tmp/o.txt",
                "-m",
                "gpt-5",
                "-c",
                "model_reasoning_effort=low",
                "-"
            ])
        );
        assert!(
            !cli_args(CliKind::Codex, "", None, None, &[], "")
                .iter()
                .any(|a| a == "-c")
        );

        // Agy CLI: `--model` e `--effort` depois dos argumentos fixos.
        assert_eq!(
            cli_args(
                CliKind::AgyCli,
                "gemini-4-neon",
                Some("medium"),
                None,
                &[],
                ""
            ),
            v(&[
                "-p",
                "--output-format",
                "text",
                "--disable-slash-commands",
                "--model",
                "gemini-4-neon",
                "--effort",
                "medium"
            ])
        );
        assert_eq!(
            cli_args(CliKind::AgyCli, "", Some("high"), None, &[], ""),
            v(&[
                "-p",
                "--output-format",
                "text",
                "--disable-slash-commands",
                "--effort",
                "high"
            ])
        );
        assert!(
            !cli_args(CliKind::AgyCli, "gemini-4-neon", None, None, &[], "")
                .contains(&"--effort".to_string())
        );
        assert!(
            !cli_args(
                CliKind::AgyCli,
                "gemini-4-neon",
                Some("xhigh"),
                None,
                &[],
                ""
            )
            .contains(&"--effort".to_string())
        );
        assert_eq!(
            cli_args(CliKind::CustomCli, "", Some("high"), None, &[], "run"),
            v(&["run"])
        );
    }

    #[test]
    fn claude_code_args_match_the_spec_command_line() {
        let a = cli_args(CliKind::ClaudeCode, "", None, None, &[], "");
        assert_eq!(a.len(), 10);
        assert_eq!(a[4], "");
        assert_eq!(a[7], "");
    }

    #[test]
    fn safe_token_rules() {
        for ok in ["haiku", "gpt-5", "claude-haiku-4-5", "a/b:c=d@e+f,g.h_i"] {
            assert!(is_safe_token(ok), "{ok}");
        }
        for bad in ["", "a b", "x;y", "$(x)", "\"q\"", "ação", &"a".repeat(201)] {
            assert!(!is_safe_token(bad), "{bad}");
        }
    }

    #[test]
    fn stdin_payload_shape() {
        let p = stdin_payload("SYS", "USR");
        assert_eq!(
            p,
            format!("<instructions>\nSYS\n\n{NOT_THE_PROJECT}\n</instructions>\n\nUSR")
        );
    }

    #[test]
    fn failure_classification() {
        let e = classify_failure("", "Error: please log in first");
        assert_eq!(e.message, "error.cli_sign_in");
        let e = classify_failure("", "HTTP 401 unauthorized");
        assert_eq!(e.message, "error.cli_sign_in");
        let e = classify_failure("", "you hit the usage limit");
        assert_eq!(
            (e.code, e.message.as_str()),
            (ErrorCode::RateLimited, "error.cli_failed")
        );
        let e = classify_failure("segfault", "");
        assert_eq!(
            (e.code, e.message.as_str(), e.detail.as_deref()),
            (
                ErrorCode::ActionFailed,
                "error.cli_failed",
                Some("segfault")
            )
        );
        let long = "x".repeat(900);
        assert_eq!(classify_failure("", &long).detail.unwrap().len(), 300);
        let many = "a\nb\nc\nd\ne";
        assert_eq!(
            classify_failure("", many).detail.as_deref(),
            Some("c\nd\ne")
        );
    }

    #[test]
    fn cmd_quote_rejects_metacharacters() {
        assert_eq!(cmd_quote("--model").unwrap(), "\"--model\"");
        assert_eq!(cmd_quote("").unwrap(), "\"\"");
        for bad in [
            "a\"b", "100%", "a^b", "a&b", "a|b", "a<b", "a>b", "a!b", "a\nb",
        ] {
            assert!(cmd_quote(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn detect_clis_finds_binaries_with_pathext() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("claude.exe"), "").unwrap();
        std::fs::write(dir.path().join("agy.cmd"), "").unwrap();
        std::fs::write(other.path().join("codex.bat"), "").unwrap();
        std::fs::write(other.path().join("claude.exe"), "").unwrap(); // o primeiro do PATH vence
        let path = std::env::join_paths([dir.path(), other.path()]).unwrap();
        let found = detect_clis(&path, ".COM;.EXE;.BAT;.CMD");
        let kinds: Vec<_> = found.iter().map(|d| d.kind).collect();
        assert_eq!(
            kinds,
            [CliKind::ClaudeCode, CliKind::Codex, CliKind::AgyCli]
        );
        assert_eq!(found[0].path, dir.path().join("claude.exe"));
        assert_eq!(found[1].path, other.path().join("codex.bat"));
        assert!(detect_clis(OsStr::new(""), ".EXE").is_empty());
    }

    // --- prioridade de extensões e pastas extras (Windows) ------------------------------------

    fn touch(dir: &Path, name: &str) {
        std::fs::write(dir.join(name), "").unwrap();
    }

    const WIN_EXT: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.JS";

    #[test]
    fn windows_prefers_exe_over_cmd_and_never_returns_the_extensionless_script() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "claude"); // script bash do npm: o CreateProcess não executa
        touch(dir.path(), "claude.cmd");
        touch(dir.path(), "claude.exe");
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert_eq!(
            find_executable("claude", &path, WIN_EXT),
            Some(dir.path().join("claude.exe"))
        );
    }

    #[test]
    fn windows_falls_back_to_cmd_then_bat_and_ignores_extensionless_files() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "claude");
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert_eq!(
            find_executable("claude", &path, WIN_EXT),
            None,
            "só o arquivo sem extensão"
        );
        touch(dir.path(), "claude.bat");
        assert_eq!(
            find_executable("claude", &path, WIN_EXT),
            Some(dir.path().join("claude.bat"))
        );
        touch(dir.path(), "claude.cmd");
        assert_eq!(
            find_executable("claude", &path, WIN_EXT),
            Some(dir.path().join("claude.cmd")),
            ".cmd vence .bat"
        );
        // .vbs/.js do PATHEXT não rodam via CreateProcess
        touch(dir.path(), "agy.vbs");
        assert_eq!(find_executable("agy", &path, WIN_EXT), None);
    }

    #[test]
    fn exe_in_a_later_folder_beats_a_cmd_shim_in_an_earlier_one() {
        let npm = tempfile::tempdir().unwrap();
        let local = tempfile::tempdir().unwrap();
        touch(npm.path(), "codex.cmd");
        touch(local.path(), "codex.exe");
        let path = std::env::join_paths([npm.path(), local.path()]).unwrap();
        assert_eq!(
            find_executable("codex", &path, WIN_EXT),
            Some(local.path().join("codex.exe"))
        );
    }

    #[test]
    fn explicit_extension_in_the_name_is_respected() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "mytool.exe");
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert_eq!(
            find_executable("mytool.exe", &path, WIN_EXT),
            Some(dir.path().join("mytool.exe"))
        );
    }

    #[test]
    fn extra_dirs_are_searched_after_path_without_duplicates() {
        let on_path = tempfile::tempdir().unwrap();
        let extra = tempfile::tempdir().unwrap();
        touch(extra.path(), "claude.exe");
        touch(extra.path(), "codex.cmd");
        let base = std::env::join_paths([on_path.path()]).unwrap();
        assert!(
            detect_clis(&base, WIN_EXT).is_empty(),
            "PATH herdado sem as pastas das CLIs"
        );

        let merged = merge_search_paths(
            &base,
            [
                extra.path().to_path_buf(),
                on_path.path().to_path_buf(),
                extra.path().to_path_buf(),
            ],
        );
        let dirs: Vec<PathBuf> = std::env::split_paths(&merged).collect();
        assert_eq!(
            dirs,
            [on_path.path().to_path_buf(), extra.path().to_path_buf()]
        );
        let found = detect_clis(&merged, WIN_EXT);
        assert_eq!(
            found.iter().map(|d| d.kind).collect::<Vec<_>>(),
            [CliKind::ClaudeCode, CliKind::Codex]
        );
        assert_eq!(found[0].path, extra.path().join("claude.exe"));
        assert_eq!(found[1].path, extra.path().join("codex.cmd"));
    }

    #[cfg(windows)]
    #[test]
    fn merge_ignores_case_and_trailing_slash_on_windows() {
        let merged = merge_search_paths(
            OsStr::new(r"C:\Users\Me\.local\bin"),
            [PathBuf::from(r"c:\users\me\.LOCAL\bin\")],
        );
        assert_eq!(std::env::split_paths(&merged).count(), 1);
    }

    #[test]
    fn windows_cli_dirs_follow_the_standard_install_locations() {
        let env = |var: &str| -> Option<OsString> {
            match var {
                "USERPROFILE" => Some("U".into()),
                "LOCALAPPDATA" => Some("L".into()),
                "APPDATA" => Some("A".into()),
                _ => None,
            }
        };
        let dirs = windows_cli_dirs(env);
        let expect: Vec<PathBuf> = [
            ["U", ".local", "bin"].iter().collect::<PathBuf>(),
            ["L", "Programs", "OpenAI", "Codex", "bin"].iter().collect(),
            ["L", "agy", "bin"].iter().collect(),
            ["A", "npm"].iter().collect(),
            ["U", ".bun", "bin"].iter().collect(),
            ["U", ".cargo", "bin"].iter().collect(),
            ["U", ".claude", "local"].iter().collect(),
        ]
        .to_vec();
        assert_eq!(dirs, expect);
        assert!(windows_cli_dirs(|_| None).is_empty());
        assert!(windows_cli_dirs(|_| Some(OsString::new())).is_empty());
    }

    #[test]
    fn expand_env_vars_handles_registry_paths() {
        let lookup =
            |v: &str| (v.eq_ignore_ascii_case("USERPROFILE")).then(|| r"C:\Users\Me".to_string());
        assert_eq!(
            expand_env_vars(r"%USERPROFILE%\.local\bin;C:\x", lookup),
            r"C:\Users\Me\.local\bin;C:\x"
        );
        assert_eq!(expand_env_vars(r"%NOPE%\bin", lookup), r"%NOPE%\bin");
        assert_eq!(expand_env_vars("100%", lookup), "100%");
        assert_eq!(expand_env_vars("%%x", lookup), "%%x");
    }

    /// Verificação real nesta máquina (depende do que está instalado): `cargo test -p promptlens-core
    /// -- --ignored detects_claude_codex_and_agy_even_with_a_stale_path --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore = "depende das CLIs instaladas nesta máquina"]
    fn detects_claude_codex_and_agy_even_with_a_stale_path() {
        // PATH "velho" como o de um app aberto pelo Menu Iniciar: sem nenhuma pasta de CLI.
        let stale = OsStr::new(r"C:\Windows\System32");
        assert!(detect_clis(stale, &default_pathext()).is_empty());
        let found = detect_clis(&search_path_from(stale), &default_pathext());
        for cli in &found {
            println!("{:?} -> {}", cli.kind, cli.path.display());
        }
        let kinds: Vec<_> = found.iter().map(|d| d.kind).collect();
        assert!(
            kinds.contains(&CliKind::ClaudeCode),
            "claude não encontrado: {found:?}"
        );
        assert!(
            kinds.contains(&CliKind::Codex),
            "codex não encontrado: {found:?}"
        );
        assert!(
            kinds.contains(&CliKind::AgyCli),
            "agy não encontrado: {found:?}"
        );
        let agy = found.iter().find(|d| d.kind == CliKind::AgyCli).unwrap();
        assert_eq!(
            agy.path.file_name().and_then(OsStr::to_str),
            Some("agy.exe"),
            "{:?}",
            agy.path
        );
        for cli in &found {
            let ext = cli
                .path
                .extension()
                .and_then(OsStr::to_str)
                .unwrap_or_default()
                .to_lowercase();
            assert!(
                ["exe", "cmd", "bat", "com"].contains(&ext.as_str()),
                "{:?}",
                cli.path
            );
        }
        // E o `detect_installed_clis()` do processo atual enxerga o mesmo.
        let real: Vec<_> = detect_installed_clis().iter().map(|d| d.kind).collect();
        assert!(
            real.contains(&CliKind::ClaudeCode)
                && real.contains(&CliKind::Codex)
                && real.contains(&CliKind::AgyCli),
            "{real:?}"
        );
    }

    #[test]
    fn kinds_map_to_presets() {
        assert_eq!(CliKind::from_preset("agy-cli"), Some(CliKind::AgyCli));
        assert_eq!(
            CliKind::from_preset("gemini-cli"),
            Some(CliKind::AgyCli),
            "nome antigo continua valendo"
        );
        assert_eq!(CliKind::AgyCli.preset_id(), "agy-cli");
        assert_eq!(CliKind::AgyCli.binary(), Some("agy"));
        assert_eq!(CliKind::from_preset("openai"), None);
        assert_eq!(CliKind::Codex.binary(), Some("codex"));
        assert_eq!(CliKind::CustomCli.binary(), None);
        assert_eq!(CliKind::ClaudeCode.preset_id(), "claude-code");
    }

    // --- execução real (scripts falsos; Windows usa .cmd via `cmd.exe /d /s /c`) -------------

    #[cfg(windows)]
    mod run {
        use super::*;

        fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
            let p = dir.join(format!("{name}.cmd"));
            std::fs::write(&p, format!("@echo off\r\n{body}\r\n")).unwrap();
            p
        }

        fn cfg(kind: CliKind, exe: PathBuf) -> CliRunConfig {
            CliRunConfig {
                kind,
                executable: exe,
                model: String::new(),
                effort: None,
                custom_args: String::new(),
                image_paths: vec![],
                timeout: Duration::from_secs(20),
            }
        }

        #[tokio::test]
        async fn claude_code_reads_stdout_and_receives_the_payload_on_stdin() {
            let dir = tempfile::tempdir().unwrap();
            // `more` copia o stdin (o payload) para o stdout.
            let exe = script(dir.path(), "claude", "more");
            let out = run_cli(
                &cfg(CliKind::ClaudeCode, exe),
                "SYSTEM-TEXT",
                "USER-TEXT",
                &CancellationToken::new(),
            )
            .await
            .unwrap();
            assert!(out.contains("<instructions>"), "{out}");
            assert!(out.contains("SYSTEM-TEXT"));
            assert!(out.contains("USER-TEXT"));
            assert!(out.contains("not the user's project"));
        }

        #[tokio::test]
        async fn agy_cli_runs_with_one_shot_flags() {
            let dir = tempfile::tempdir().unwrap();
            // ecoa os três primeiros argumentos para provar que `-p --output-format text` chegou, e consome o stdin
            let exe = script(dir.path(), "agy", "more > nul\r\necho flag=%~1 %~2 %~3");
            let out = run_cli(
                &cfg(CliKind::AgyCli, exe),
                "S",
                "U",
                &CancellationToken::new(),
            )
            .await
            .unwrap();
            assert_eq!(out, "flag=-p --output-format text");
        }

        #[tokio::test]
        async fn codex_reads_the_last_message_file() {
            let dir = tempfile::tempdir().unwrap();
            let body = [
                "setlocal",
                ":loop",
                "if \"%~1\"==\"\" goto done",
                "if \"%~1\"==\"-o\" set OUT=%~2",
                "shift",
                "goto loop",
                ":done",
                "more > nul",
                "echo from-file> \"%OUT%\"",
                "echo from-stdout",
            ]
            .join("\r\n");
            let exe = script(dir.path(), "codex", &body);
            let out = run_cli(
                &cfg(CliKind::Codex, exe),
                "S",
                "U",
                &CancellationToken::new(),
            )
            .await
            .unwrap();
            assert_eq!(out, "from-file");
        }

        #[tokio::test]
        async fn nonzero_exit_is_classified() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(
                dir.path(),
                "claude",
                "more > nul\r\necho Please log in 1>&2\r\nexit /b 1",
            );
            let e = run_cli(
                &cfg(CliKind::ClaudeCode, exe),
                "S",
                "U",
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
            assert_eq!(e.message, "error.cli_sign_in");
        }

        #[tokio::test]
        async fn empty_output_is_an_error() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(dir.path(), "claude", "more > nul");
            let e = run_cli(
                &cfg(CliKind::ClaudeCode, exe),
                "S",
                "U",
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
            assert_eq!(e.message, "error.cli_empty");
        }

        #[tokio::test]
        async fn custom_cli_uses_safe_custom_args() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(dir.path(), "mytool", "more > nul\r\necho args=%~1 %~2 %~3");
            let mut c = cfg(CliKind::CustomCli, exe);
            c.custom_args = "run --quiet $(evil)".into();
            let out = run_cli(&c, "S", "U", &CancellationToken::new())
                .await
                .unwrap();
            assert_eq!(out, "args=run --quiet");
        }

        #[tokio::test]
        async fn timeout_kills_the_process_tree() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(dir.path(), "claude", "ping -n 30 127.0.0.1 > nul");
            let mut c = cfg(CliKind::ClaudeCode, exe);
            c.timeout = Duration::from_millis(400);
            let started = std::time::Instant::now();
            let e = run_cli(&c, "S", "U", &CancellationToken::new())
                .await
                .unwrap_err();
            assert_eq!(e.code, ErrorCode::Timeout);
            assert!(started.elapsed() < Duration::from_secs(10));
        }

        #[tokio::test]
        async fn cancellation_stops_a_running_cli() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(dir.path(), "claude", "ping -n 30 127.0.0.1 > nul");
            let token = CancellationToken::new();
            let t2 = token.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                t2.cancel();
            });
            let started = std::time::Instant::now();
            let e = run_cli(&cfg(CliKind::ClaudeCode, exe), "S", "U", &token)
                .await
                .unwrap_err();
            assert_eq!(e.code, ErrorCode::Cancelled);
            assert!(started.elapsed() < Duration::from_secs(10));
        }

        #[tokio::test]
        async fn missing_executable_reports_not_found() {
            let cfg = cfg(
                CliKind::ClaudeCode,
                PathBuf::from("C:/definitely/not/here/claude.exe"),
            );
            let e = run_cli(&cfg, "S", "U", &CancellationToken::new())
                .await
                .unwrap_err();
            assert_eq!(e.message, "error.cli_not_found");
        }

        #[tokio::test]
        async fn already_cancelled_token_never_spawns() {
            let token = CancellationToken::new();
            token.cancel();
            let cfg = cfg(
                CliKind::ClaudeCode,
                PathBuf::from("C:/definitely/not/here/claude.exe"),
            );
            assert_eq!(
                run_cli(&cfg, "S", "U", &token).await.unwrap_err().code,
                ErrorCode::Cancelled
            );
        }
    }
}
