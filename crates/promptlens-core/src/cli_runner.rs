//! CLIs de assinatura (`src/cli.ts` do fork): Claude Code, Codex, Agy CLI e `custom-cli`.
//!
//! - detecção no `PATH` (com `PATHEXT` no Windows), no `Path` do Registro e nas pastas padrão dos instaladores;
//! - argumentos one-shot **exatamente** como na especificação;
//! - execução assíncrona, sem janela preta (`CREATE_NO_WINDOW`), numa pasta temporária vazia, com
//!   timeout e cancelamento que mata a árvore de processos.

use crate::context::CancellationToken;
use crate::error::{ErrorCode, LlmError};
use crate::prompts::strip_think;
use crate::stream::{StreamEvent, StreamSender, ThinkFilter, Utf8Decoder};
use regex::Regex;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, OnceLock};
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

    /// Flag opcional passada antes do prompt ao abrir a CLI em modo interativo no terminal.
    /// Para o Agy CLI, `-i` (`--prompt-interactive`) abre a sessão já com o prompt, sem modo one-shot.
    pub fn interactive_prompt_flag(self) -> Option<&'static str> {
        match self {
            CliKind::AgyCli => Some("-i"),
            CliKind::ClaudeCode | CliKind::Codex | CliKind::CustomCli => None,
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

/// Erros de sintaxe ou segurança ao analisar `custom_args` de uma CLI personalizada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomArgsError {
    /// Aspas simples ou duplas abertas sem fechamento.
    UnclosedQuote,
    /// Byte NUL (`\0`) ou quebra de linha (`\r`, `\n`) não permitidos em argumentos.
    ControlChar,
    /// Argumento com metacaractere recusado por `cmd_quote` ao executar shim `.cmd`/`.bat`.
    UnsafeCmdShimArg(String),
}

impl CustomArgsError {
    /// Chave i18n para exibir o erro inline no modal de provedor.
    pub fn i18n_key(&self) -> &'static str {
        match self {
            CustomArgsError::UnclosedQuote => "ui.custom_args_unclosed_quote",
            CustomArgsError::ControlChar => "ui.custom_args_control_char",
            CustomArgsError::UnsafeCmdShimArg(_) => "ui.custom_args_unsafe_cmd_shim",
        }
    }

    /// Converte o erro de análise para [`LlmError`] usado em tempo de execução.
    pub fn to_llm_error(&self) -> LlmError {
        match self {
            CustomArgsError::UnclosedQuote => {
                LlmError::new(ErrorCode::InvalidParams, "error.cli_unclosed_quote")
            }
            CustomArgsError::ControlChar => {
                LlmError::new(ErrorCode::InvalidParams, "error.cli_unsafe_arg")
            }
            CustomArgsError::UnsafeCmdShimArg(arg) => {
                LlmError::new(ErrorCode::InvalidParams, "error.cli_unsafe_arg")
                    .with_detail(arg.chars().take(60).collect::<String>())
            }
        }
    }
}

/// Analisador determinístico de argumentos extras para `custom-cli`.
///
/// Suporta aspas simples (`'...'`), aspas duplas (`"..."`), espaços dentro de aspas e barras
/// invertidas literais do Windows (`\`). Recusa aspas não fechadas, bytes NUL e quebras de linha.
pub fn parse_custom_args(input: &str) -> Result<Vec<String>, CustomArgsError> {
    if input.chars().any(|c| matches!(c, '\0' | '\r' | '\n')) {
        return Err(CustomArgsError::ControlChar);
    }

    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;

    for ch in input.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            None => match ch {
                '\'' | '"' => {
                    quote = Some(ch);
                    in_token = true;
                }
                c if c.is_whitespace() => {
                    if in_token {
                        args.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                c => {
                    current.push(c);
                    in_token = true;
                }
            },
        }
    }

    if quote.is_some() {
        return Err(CustomArgsError::UnclosedQuote);
    }
    if in_token {
        args.push(current);
    }
    Ok(args)
}

/// Analisa `custom_args` e aplica as checagens de [`cmd_quote`] quando `command` aponta para um
/// shim `.cmd` ou `.bat`.
pub fn parse_custom_args_for_command(
    command: &str,
    input: &str,
) -> Result<Vec<String>, CustomArgsError> {
    let args = parse_custom_args(input)?;
    let cmd_trimmed = command.trim().trim_matches('"');
    if is_cmd_shim(Path::new(cmd_trimmed)) {
        for arg in &args {
            if cmd_quote(arg).is_err() {
                return Err(CustomArgsError::UnsafeCmdShimArg(arg.clone()));
            }
        }
    }
    Ok(args)
}

/// `cliArgs`: argumentos do modo one-shot. `model` fora do `SAFE_TOKEN` é descartado para CLIs de
/// assinatura; `custom-cli` usa [`parse_custom_args`] com erro explícito. `out_file` e `images` só
/// valem para o Codex. `effort` (`low|medium|high`) vale para Claude Code (`--effort`), Codex
/// (`-c model_reasoning_effort=`) e Agy CLI (`--effort`).
pub fn cli_args(
    kind: CliKind,
    model: &str,
    effort: Option<&str>,
    out_file: Option<&str>,
    images: &[String],
    custom_args: &str,
) -> Result<Vec<String>, LlmError> {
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
            Ok(a)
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
            Ok(a)
        }
        CliKind::AgyCli => {
            // `agy` lê o prompt de stdin em modo print quando stdin é pipe; `-p` exige argumento
            // inline (`-p="prompt"`), então passá-lo antes de `--output-format` faz a flag engolir
            // `--output-format` como se fosse o prompt.
            let mut a: Vec<String> = ["--output-format", "text", "--disable-slash-commands"]
                .iter()
                .map(|v| s(v))
                .collect();
            if model_ok {
                a.extend([s("--model"), s(model)]);
            }
            if let Some(e) = effort {
                a.extend([s("--effort"), s(e)]);
            }
            Ok(a)
        }
        CliKind::CustomCli => parse_custom_args(custom_args).map_err(|e| e.to_llm_error()),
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

static REGISTRY_PATH_PROVIDER: OnceLock<fn() -> Vec<String>> = OnceLock::new();

/// Registra o leitor de `Path` do Registro fornecido pela camada de plataforma (Windows).
/// Chamadas subsequentes são ignoradas (`OnceLock`).
pub fn set_registry_path_provider(provider: fn() -> Vec<String>) {
    let _ = REGISTRY_PATH_PROVIDER.set(provider);
}

fn expand_and_split_path_values(
    values: &[String],
    lookup: impl Fn(&str) -> Option<String>,
) -> Vec<PathBuf> {
    values
        .iter()
        .flat_map(|raw| {
            let expanded = expand_env_vars(raw, &lookup);
            std::env::split_paths(&expanded)
                .filter(|d| !d.as_os_str().is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// `Path` de usuário e de máquina gravados no Registro: o que um programa aberto pelo Menu Iniciar
/// ou pelo Explorer deveria enxergar, mesmo com o ambiente herdado desatualizado.
fn registry_path_dirs() -> Vec<PathBuf> {
    let Some(provider) = REGISTRY_PATH_PROVIDER.get() else {
        return Vec::new();
    };
    let values = provider();
    expand_and_split_path_values(&values, |v| std::env::var(v).ok())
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

/// Versão assíncrona de [`search_path`] executada no pool bloqueante do Tokio.
pub async fn search_path_async() -> OsString {
    tokio::task::spawn_blocking(search_path)
        .await
        .unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

/// Versão assíncrona de [`resolve_executable`] executada no pool bloqueante do Tokio.
pub async fn resolve_executable_async(kind: CliKind, command: String) -> Option<PathBuf> {
    tokio::task::spawn_blocking(move || resolve_executable(kind, &command))
        .await
        .ok()
        .flatten()
}

/// Tempo limite do teste de autenticação de CLI (45 segundos, suficiente para CLIs com modelos
/// mais lentos na inicialização como Carbon/Opus/Astra responderem ao ping).
pub const AUTH_PROBE_TIMEOUT: Duration = Duration::from_secs(45);

/// Executa uma verificação headless mínima para confirmar que a CLI está autenticada.
/// Falhas de login são classificadas por [`classify_failure`] como `error.cli_sign_in`.
pub async fn probe_cli_auth(
    kind: CliKind,
    executable: PathBuf,
    model: String,
    custom_args: String,
    cancel: &CancellationToken,
) -> Result<(), LlmError> {
    let cfg = CliRunConfig {
        kind,
        executable,
        model,
        effort: None,
        custom_args,
        image_paths: Vec::new(),
        timeout: AUTH_PROBE_TIMEOUT,
    };
    run_cli(&cfg, "Reply with OK.", "ping", cancel)
        .await
        .map(|_| ())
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
    Regex::new(r"(?i)log ?in|auth|sign in|credential|unauthori[sz]ed|\b401\b").unwrap()
});
static EXPLICIT_SIGN_IN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)authentication required|waiting for authentication|please (log ?in|sign in)|not logged in|unauthori[sz]ed|\b401\b").unwrap()
});
static LIMIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)limit|quota|\b429\b|rate|too many requests|out of credits|exhausted|try again later",
    )
    .unwrap()
});
static TIMEOUT_ERR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)timed? ?out|timeout|deadline exceeded|\b408\b").unwrap());
static SERVER_OR_NET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(500|502|503|504|529)\b|overloaded|internal server error|bad gateway|service unavailable|gateway timeout|server error|temporarily unavailable|connection (reset|refused|closed|aborted)|network error|econnreset|econnrefused|etimedout|enotfound|broken pipe").unwrap()
});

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
    let full = match (stdout.trim().is_empty(), stderr.trim().is_empty()) {
        (true, _) => stderr.to_string(),
        (_, true) => stdout.to_string(),
        (false, false) => format!("{stderr}\n{stdout}"),
    };
    if SIGN_IN.is_match(&detail) || EXPLICIT_SIGN_IN.is_match(&full) {
        LlmError::new(ErrorCode::ActionFailed, "error.cli_sign_in").with_detail(detail)
    } else if LIMIT.is_match(&detail) || LIMIT.is_match(&full) {
        LlmError::new(ErrorCode::RateLimited, "error.cli_failed").with_detail(detail)
    } else if TIMEOUT_ERR.is_match(&detail) || TIMEOUT_ERR.is_match(&full) {
        LlmError::new(ErrorCode::Timeout, "error.cli_failed").with_detail(detail)
    } else if SERVER_OR_NET.is_match(&detail) || SERVER_OR_NET.is_match(&full) {
        LlmError::new(ErrorCode::Unavailable, "error.cli_failed").with_detail(detail)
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

pub fn is_cmd_shim(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// Pasta temporária vazia (`enhance-prompt-*`), removida de forma assíncrona ao terminar ou no
/// pool bloqueante ao cair fora de escopo.
struct ScratchDir(Option<PathBuf>);

static SCRATCH_SEQ: AtomicU64 = AtomicU64::new(0);

impl ScratchDir {
    fn next_path() -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::env::temp_dir().join(format!(
            "enhance-prompt-{}-{:x}-{}",
            std::process::id(),
            nanos,
            SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed)
        ))
    }

    async fn create_async() -> std::io::Result<Self> {
        let dir = Self::next_path();
        tokio::fs::create_dir_all(&dir).await?;
        Ok(Self(Some(dir)))
    }

    fn path(&self) -> &Path {
        self.0.as_deref().expect("ScratchDir still active")
    }

    fn take_path(&mut self) -> Option<PathBuf> {
        self.0.take()
    }

    async fn cleanup(mut self) {
        if let Some(dir) = self.0.take() {
            let _ = tokio::fs::remove_dir_all(dir).await;
        }
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn_blocking(move || {
                    let _ = std::fs::remove_dir_all(dir);
                });
            } else {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }
}

/// Prazo curto entre `SIGTERM` e escalação para `SIGKILL` no encerramento da árvore POSIX.
const KILL_GRACE: Duration = Duration::from_millis(200);

/// Limite máximo de bytes lidos de `stdout` (e arquivo `-o`) de um CLI.
const MAX_CLI_STDOUT_BYTES: usize = 4 * 1024 * 1024;

/// Limite máximo de bytes lidos de `stderr` de um CLI.
const MAX_CLI_STDERR_BYTES: usize = 1024 * 1024;

/// Guarda RAII que encerra a árvore de processos caso `run_cli` seja descartado antes da saída
/// normal ou da limpeza explícita, coordenando a remoção da pasta temporária somente depois que a
/// árvore terminar.
struct ChildTreeGuard {
    pid: Option<u32>,
    scratch: Option<ScratchDir>,
}

impl ChildTreeGuard {
    fn new(pid: Option<u32>, scratch: ScratchDir) -> Self {
        Self {
            pid,
            scratch: Some(scratch),
        }
    }

    fn disarm(&mut self) {
        self.pid = None;
    }

    async fn cleanup_scratch(&mut self) {
        if let Some(scratch) = self.scratch.take() {
            scratch.cleanup().await;
        }
    }
}

impl Drop for ChildTreeGuard {
    fn drop(&mut self) {
        let pid = self.pid.take();
        let scratch_dir = self.scratch.as_mut().and_then(ScratchDir::take_path);
        if pid.is_none() && scratch_dir.is_none() {
            return;
        }
        let teardown = move || {
            if let Some(pid) = pid {
                kill_tree_sync(pid);
            }
            if let Some(dir) = scratch_dir {
                let _ = std::fs::remove_dir_all(dir);
            }
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn_blocking(teardown);
        } else {
            teardown();
        }
    }
}

#[cfg(unix)]
fn process_group_alive_sync(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    std::process::Command::new("kill")
        .args(["-s", "0", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(unix)]
async fn process_group_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    tokio::process::Command::new("kill")
        .args(["-s", "0", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}

fn kill_tree_sync(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/pid", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(unix)]
    {
        if pid > 0 {
            let pgid = format!("-{pid}");
            let _ = std::process::Command::new("kill")
                .args(["-s", "TERM", "--", &pgid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let deadline = std::time::Instant::now() + KILL_GRACE;
            while process_group_alive_sync(pid) {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if remaining.is_zero() {
                    let _ = std::process::Command::new("kill")
                        .args(["-s", "KILL", "--", &pgid])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                    let kill_deadline = std::time::Instant::now() + Duration::from_millis(100);
                    while process_group_alive_sync(pid) && std::time::Instant::now() < kill_deadline
                    {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    break;
                }
                std::thread::sleep(remaining.min(Duration::from_millis(10)));
            }
        }
    }
}

fn build_command(
    executable: &Path,
    args: &[String],
    cwd: &Path,
    path_env: &OsStr,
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
    cmd.env("PATH", path_env);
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

/// Mata o processo e seus filhos (`taskkill /T /F` no Windows; grupo de processos com `SIGTERM` e
/// escalação para `SIGKILL` no POSIX) e faz reap do processo filho antes da remoção do scratch.
async fn kill_tree(pid: Option<u32>, child: &mut tokio::process::Child) {
    let Some(pid) = pid else {
        let _ = child.start_kill();
        let _ = tokio::time::timeout(KILL_GRACE, child.wait()).await;
        return;
    };
    #[cfg(windows)]
    {
        let mut k = tokio::process::Command::new("taskkill");
        k.args(["/pid", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        k.creation_flags(CREATE_NO_WINDOW);
        let _ = k.status().await;
        let _ = tokio::time::timeout(KILL_GRACE, child.wait()).await;
    }
    #[cfg(unix)]
    {
        if pid > 0 {
            let pgid = format!("-{pid}");
            let _ = tokio::process::Command::new("kill")
                .args(["-s", "TERM", "--", &pgid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            let exited = tokio::time::timeout(KILL_GRACE, child.wait()).await.is_ok();
            let group_still_alive = process_group_alive(pid).await;
            if !exited || group_still_alive {
                let _ = tokio::process::Command::new("kill")
                    .args(["-s", "KILL", "--", &pgid])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await;
                let _ = child.start_kill();
                let _ = tokio::time::timeout(KILL_GRACE, child.wait()).await;
                let kill_deadline = tokio::time::Instant::now() + Duration::from_millis(100);
                while process_group_alive(pid).await && tokio::time::Instant::now() < kill_deadline
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        }
    }
}

/// Sobreposição mínima em bytes para detectar o literal mais longo
/// (`"waiting for authentication"`, 26 bytes) quando dividido entre leituras consecutivas.
const AUTH_PROMPT_OVERLAP_BYTES: usize = "waiting for authentication".len() - 1;

static INTERACTIVE_AUTH_PROMPT: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
    regex::bytes::Regex::new(r"(?i-u)authentication required|waiting for authentication").unwrap()
});

fn auth_prompt_window(bytes: &[u8], prev_len: usize) -> &[u8] {
    let window_start = prev_len
        .min(bytes.len())
        .saturating_sub(AUTH_PROMPT_OVERLAP_BYTES);
    &bytes[window_start..]
}

struct AuthPromptWatch {
    notify: tokio::sync::Notify,
    triggered: AtomicBool,
    detail: std::sync::Mutex<Option<String>>,
}

impl AuthPromptWatch {
    fn new() -> Self {
        Self {
            notify: tokio::sync::Notify::new(),
            triggered: AtomicBool::new(false),
            detail: std::sync::Mutex::new(None),
        }
    }

    fn inspect(&self, bytes: &[u8], prev_len: usize) {
        if self.triggered.load(Ordering::Acquire) {
            return;
        }
        if !INTERACTIVE_AUTH_PROMPT.is_match(auth_prompt_window(bytes, prev_len)) {
            return;
        }
        let mut slot = self.detail.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_none() {
            let text = String::from_utf8_lossy(bytes);
            let first_line = text
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("Authentication required")
                .trim();
            *slot = Some(first_line.chars().take(300).collect());
            self.triggered.store(true, Ordering::Release);
            self.notify.notify_one();
        }
    }

    fn take_detail(&self) -> String {
        self.detail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| "Authentication required".to_string())
    }
}

async fn read_all<R: tokio::io::AsyncRead + Unpin>(r: R, max_bytes: usize) -> (Vec<u8>, bool) {
    let mut buf = Vec::new();
    let _ = r.take(max_bytes as u64 + 1).read_to_end(&mut buf).await;
    let truncated = buf.len() > max_bytes;
    if truncated {
        buf.truncate(max_bytes);
    }
    (buf, truncated)
}

async fn read_stderr_watching<R: tokio::io::AsyncRead + Unpin>(
    mut r: R,
    max_bytes: usize,
    auth_watch: Option<&AuthPromptWatch>,
) -> (Vec<u8>, bool) {
    let Some(watch) = auth_watch else {
        return read_all(r, max_bytes).await;
    };
    let mut out = Vec::new();
    let mut truncated = false;
    let mut chunk = [0u8; 4096];
    loop {
        match r.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let remaining = max_bytes.saturating_sub(out.len());
                let take = n.min(remaining);
                if take > 0 {
                    let prev_len = out.len();
                    let slice = &chunk[..take];
                    out.extend_from_slice(slice);
                    watch.inspect(&out, prev_len);
                }
                if n > remaining {
                    truncated = true;
                    break;
                }
            }
        }
    }
    (out, truncated)
}

async fn read_stdout_streaming<R: tokio::io::AsyncRead + Unpin>(
    mut r: R,
    stream: Option<&StreamSender>,
    max_bytes: usize,
    auth_watch: Option<&AuthPromptWatch>,
) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    let mut chunk = [0u8; 4096];
    let mut decoder = Utf8Decoder::new();
    let mut think = ThinkFilter::new();
    loop {
        match r.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let remaining = max_bytes.saturating_sub(out.len());
                let take = n.min(remaining);
                if take > 0 {
                    let prev_len = out.len();
                    let slice = &chunk[..take];
                    out.extend_from_slice(slice);
                    if let Some(watch) = auth_watch {
                        watch.inspect(&out, prev_len);
                    }
                    if let Some(tx) = stream {
                        let decoded = decoder.push(slice);
                        if !decoded.is_empty() {
                            let visible = think.push(&decoded);
                            if !visible.is_empty() {
                                let _ = tx.send(StreamEvent::Delta(visible));
                            }
                        }
                    }
                }
                if n > remaining {
                    truncated = true;
                    break;
                }
            }
        }
    }
    if let Some(tx) = stream {
        let rest = decoder.finish();
        if !rest.is_empty() {
            let visible = think.push(&rest);
            if !visible.is_empty() {
                let _ = tx.send(StreamEvent::Delta(visible));
            }
        }
        let tail = think.finish();
        if !tail.is_empty() {
            let _ = tx.send(StreamEvent::Delta(tail));
        }
    }
    (out, truncated)
}

async fn read_bounded_file_to_string(path: &Path, max_bytes: usize) -> Option<(String, bool)> {
    let file = tokio::fs::File::open(path).await.ok()?;
    let (bytes, truncated) = read_all(file, max_bytes).await;
    Some((String::from_utf8_lossy(&bytes).into_owned(), truncated))
}

/// Executa o CLI uma vez e devolve o prompt melhorado.
pub async fn run_cli(
    cfg: &CliRunConfig,
    system: &str,
    user: &str,
    cancel: &CancellationToken,
) -> Result<String, LlmError> {
    run_cli_streaming(cfg, system, user, cancel, None).await
}

/// Igual a [`run_cli`], mas emite chunks incrementais de `stdout` via `stream` sem esperar EOF.
/// Para o Codex, os chunks de `stdout` são emitidos ao vivo enquanto o resultado final é
/// reconciliado com `-o last-message.txt` na saída do processo.
pub async fn run_cli_streaming(
    cfg: &CliRunConfig,
    system: &str,
    user: &str,
    cancel: &CancellationToken,
    stream: Option<&StreamSender>,
) -> Result<String, LlmError> {
    if cancel.is_cancelled() {
        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
    }
    let path_env = search_path_async().await;
    if cancel.is_cancelled() {
        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
    }
    let scratch = ScratchDir::create_async().await.map_err(|e| {
        LlmError::new(ErrorCode::ActionFailed, "error.cli_failed").with_detail(e.to_string())
    })?;
    if cancel.is_cancelled() {
        scratch.cleanup().await;
        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
    }
    let out_file = (cfg.kind == CliKind::Codex).then(|| scratch.path().join("last-message.txt"));
    let args = match cli_args(
        cfg.kind,
        &cfg.model,
        cfg.effort.as_deref(),
        out_file
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
            .as_deref(),
        &cfg.image_paths,
        &cfg.custom_args,
    ) {
        Ok(a) => a,
        Err(e) => {
            scratch.cleanup().await;
            return Err(e);
        }
    };
    if cfg.kind == CliKind::CustomCli && is_cmd_shim(&cfg.executable) {
        for arg in &args {
            if let Err(e) = cmd_quote(arg) {
                scratch.cleanup().await;
                return Err(e);
            }
        }
    }
    let mut command = match build_command(&cfg.executable, &args, scratch.path(), &path_env) {
        Ok(c) => c,
        Err(e) => {
            scratch.cleanup().await;
            return Err(e);
        }
    };
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            scratch.cleanup().await;
            return Err(
                LlmError::new(ErrorCode::ActionFailed, "error.cli_not_found")
                    .with_detail(format!("{}: {e}", cfg.executable.display())),
            );
        }
    };
    let pid = child.id();
    let mut tree_guard = ChildTreeGuard::new(pid, scratch);
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");
    let payload = stdin_payload(system, user);

    let auth_watch = (cfg.kind == CliKind::AgyCli).then(AuthPromptWatch::new);

    enum RunStop {
        Finished {
            status: std::io::Result<std::process::ExitStatus>,
            out: Vec<u8>,
            out_truncated: bool,
            err: Vec<u8>,
        },
        Cancelled,
        TimedOut,
        AuthPrompt,
    }

    let stop = {
        let auth_ref = auth_watch.as_ref();
        let work = async {
            let write = async move {
                if let Some(mut s) = stdin {
                    let _ = s.write_all(payload.as_bytes()).await;
                    let _ = s.shutdown().await;
                }
            };
            let (_, (out, out_truncated), (err, _err_truncated)) = tokio::join!(
                write,
                read_stdout_streaming(stdout, stream, MAX_CLI_STDOUT_BYTES, auth_ref),
                read_stderr_watching(stderr, MAX_CLI_STDERR_BYTES, auth_ref)
            );
            let status = child.wait().await;
            RunStop::Finished {
                status,
                out,
                out_truncated,
                err,
            }
        };
        let auth_wait = async {
            match auth_ref {
                Some(w) => w.notify.notified().await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            r = work => r,
            () = auth_wait => RunStop::AuthPrompt,
            () = cancel.cancelled() => RunStop::Cancelled,
            () = tokio::time::sleep(cfg.timeout) => RunStop::TimedOut,
        }
    };

    let (status, out, out_truncated, err) = match stop {
        RunStop::Finished {
            status,
            out,
            out_truncated,
            err,
        } => {
            tree_guard.disarm();
            (status, out, out_truncated, err)
        }
        RunStop::Cancelled => {
            kill_tree(pid, &mut child).await;
            tree_guard.disarm();
            tree_guard.cleanup_scratch().await;
            return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
        }
        RunStop::TimedOut => {
            kill_tree(pid, &mut child).await;
            tree_guard.disarm();
            tree_guard.cleanup_scratch().await;
            return Err(LlmError::new(ErrorCode::Timeout, "error.model_timeout"));
        }
        RunStop::AuthPrompt => {
            let detail = auth_watch
                .as_ref()
                .map(AuthPromptWatch::take_detail)
                .unwrap_or_else(|| "Authentication required".to_string());
            kill_tree(pid, &mut child).await;
            tree_guard.disarm();
            tree_guard.cleanup_scratch().await;
            return Err(
                LlmError::new(ErrorCode::ActionFailed, "error.cli_sign_in").with_detail(detail)
            );
        }
    };
    let stdout = String::from_utf8_lossy(&out).to_string();
    let stderr = String::from_utf8_lossy(&err).to_string();
    if out_truncated {
        tree_guard.cleanup_scratch().await;
        return Err(LlmError::new(ErrorCode::Unavailable, "error.bad_response")
            .with_detail(format!("CLI stdout exceeded {MAX_CLI_STDOUT_BYTES} bytes")));
    }
    let status = match status {
        Ok(s) => s,
        Err(e) => {
            tree_guard.cleanup_scratch().await;
            return Err(LlmError::new(ErrorCode::ActionFailed, "error.cli_failed")
                .with_detail(e.to_string()));
        }
    };
    if !status.success() {
        tree_guard.cleanup_scratch().await;
        return Err(classify_failure(&stdout, &stderr));
    }
    let (raw, file_truncated) = match &out_file {
        Some(p) => match read_bounded_file_to_string(p, MAX_CLI_STDOUT_BYTES).await {
            Some(pair) => pair,
            None => (stdout, false),
        },
        None => (stdout, false),
    };
    tree_guard.cleanup_scratch().await;
    if file_truncated {
        return Err(
            LlmError::new(ErrorCode::Unavailable, "error.bad_response").with_detail(format!(
                "CLI output file exceeded {MAX_CLI_STDOUT_BYTES} bytes"
            )),
        );
    }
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
            cli_args(CliKind::ClaudeCode, "haiku", None, None, &[], "").unwrap(),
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
        let unsafe_model =
            cli_args(CliKind::ClaudeCode, "x; rm -rf /", None, None, &[], "").unwrap();
        assert!(!unsafe_model.contains(&"--model".to_string()));
        assert_eq!(
            cli_args(
                CliKind::Codex,
                "gpt-5",
                None,
                Some("/tmp/last-message.txt"),
                &v(&["/tmp/a.png"]),
                ""
            )
            .unwrap(),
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
            cli_args(CliKind::AgyCli, "", None, None, &[], "").unwrap(),
            v(&["--output-format", "text", "--disable-slash-commands"])
        );
        assert_eq!(
            cli_args(CliKind::AgyCli, "gemini-4-neon", None, None, &[], "").unwrap(),
            v(&[
                "--output-format",
                "text",
                "--disable-slash-commands",
                "--model",
                "gemini-4-neon"
            ])
        );
        assert!(
            !cli_args(CliKind::AgyCli, "x; rm -rf /", None, None, &[], "")
                .unwrap()
                .contains(&"--model".to_string())
        );
        assert_eq!(
            cli_args(
                CliKind::CustomCli,
                "ignored-model",
                None,
                None,
                &[],
                r#"--config "C:\Program Files\App\cfg.json" --flag"#
            )
            .unwrap(),
            v(&["--config", r"C:\Program Files\App\cfg.json", "--flag"])
        );
    }

    #[test]
    fn parse_custom_args_supports_quotes_spaces_and_windows_backslashes() {
        assert_eq!(parse_custom_args("").unwrap(), Vec::<String>::new());
        assert_eq!(parse_custom_args("   \t  ").unwrap(), Vec::<String>::new());
        assert_eq!(
            parse_custom_args(r#"--config "C:\Program Files\App\cfg.json" --flag"#).unwrap(),
            v(&["--config", r"C:\Program Files\App\cfg.json", "--flag"])
        );
        assert_eq!(
            parse_custom_args(r#"--dir "C:\Program Files\App\" --out 'C:\Users\My Dir\out.txt'"#)
                .unwrap(),
            v(&[
                "--dir",
                r"C:\Program Files\App\",
                "--out",
                r"C:\Users\My Dir\out.txt",
            ])
        );
        assert_eq!(
            parse_custom_args(r#"--prompt="hello world" '--msg="quoted"' --empty "" ''"#).unwrap(),
            v(&[
                "--prompt=hello world",
                r#"--msg="quoted""#,
                "--empty",
                "",
                "",
            ])
        );
    }

    #[test]
    fn parse_custom_args_rejects_unclosed_quotes_control_chars_and_unsafe_cmd_shims() {
        assert_eq!(
            parse_custom_args(r#"--config "C:\Program Files\App\cfg.json"#),
            Err(CustomArgsError::UnclosedQuote)
        );
        assert_eq!(
            parse_custom_args("--flag 'unterminated"),
            Err(CustomArgsError::UnclosedQuote)
        );
        assert_eq!(
            parse_custom_args("--flag\0value"),
            Err(CustomArgsError::ControlChar)
        );
        assert_eq!(
            parse_custom_args("--flag\nvalue"),
            Err(CustomArgsError::ControlChar)
        );
        assert_eq!(
            parse_custom_args("--flag\rvalue"),
            Err(CustomArgsError::ControlChar)
        );

        let err =
            cli_args(CliKind::CustomCli, "", None, None, &[], "--flag \"unclosed").unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidParams);
        assert_eq!(err.message, "error.cli_unclosed_quote");

        // `.cmd` and `.bat` shims enforce `cmd_quote` safety checks.
        assert_eq!(
            parse_custom_args_for_command(
                r"C:\Tools\my-cli.cmd",
                r#"--config "C:\Program Files\App\cfg.json" --quiet"#
            )
            .unwrap(),
            v(&["--config", r"C:\Program Files\App\cfg.json", "--quiet"])
        );
        assert_eq!(
            parse_custom_args_for_command(r"C:\Tools\my-cli.bat", "--flag a&b"),
            Err(CustomArgsError::UnsafeCmdShimArg("a&b".to_string()))
        );
        assert_eq!(
            parse_custom_args_for_command(r"C:\Tools\my-cli.CMD", "'say \"hi\"'"),
            Err(CustomArgsError::UnsafeCmdShimArg("say \"hi\"".to_string()))
        );
        // Native executables do not go through `cmd.exe`, so literal metacharacters are allowed.
        assert_eq!(
            parse_custom_args_for_command(r"C:\Tools\my-cli.exe", "'a&b' '%PATH%'").unwrap(),
            v(&["a&b", "%PATH%"])
        );
    }

    #[test]
    fn effort_maps_to_each_cli_flag() {
        let cc = cli_args(CliKind::ClaudeCode, "sonnet", Some("high"), None, &[], "").unwrap();
        assert_eq!(
            &cc[cc.len() - 4..],
            ["--model", "sonnet", "--effort", "high"]
        );
        // Auto (None) e valores fora da lista não emitem a flag.
        assert!(
            !cli_args(CliKind::ClaudeCode, "sonnet", None, None, &[], "")
                .unwrap()
                .contains(&"--effort".to_string())
        );
        assert!(
            !cli_args(CliKind::ClaudeCode, "sonnet", Some("max; x"), None, &[], "")
                .unwrap()
                .contains(&"--effort".to_string())
        );

        let cx = cli_args(
            CliKind::Codex,
            "gpt-5",
            Some("low"),
            Some("/tmp/o.txt"),
            &[],
            "",
        )
        .unwrap();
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
                .unwrap()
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
            )
            .unwrap(),
            v(&[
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
            cli_args(CliKind::AgyCli, "", Some("high"), None, &[], "").unwrap(),
            v(&[
                "--output-format",
                "text",
                "--disable-slash-commands",
                "--effort",
                "high"
            ])
        );
        assert!(
            !cli_args(CliKind::AgyCli, "gemini-4-neon", None, None, &[], "")
                .unwrap()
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
            .unwrap()
            .contains(&"--effort".to_string())
        );
        assert_eq!(
            cli_args(CliKind::CustomCli, "", Some("high"), None, &[], "run").unwrap(),
            v(&["run"])
        );
    }

    #[test]
    fn claude_code_args_match_the_spec_command_line() {
        let a = cli_args(CliKind::ClaudeCode, "", None, None, &[], "").unwrap();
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
        // Erros transitórios de servidor, rede e timeout em CLIs devem acionar fallback.
        let e = classify_failure("", "Error: HTTP 503 Service Unavailable");
        assert_eq!(e.code, ErrorCode::Unavailable);
        assert!(e.is_transient());
        let e = classify_failure("", "API overloaded, please try again");
        assert_eq!(e.code, ErrorCode::Unavailable);
        assert!(e.is_transient());
        let e = classify_failure("", "request timed out after 30s");
        assert_eq!(e.code, ErrorCode::Timeout);
        assert!(e.is_transient());
        // Erro transitório antes das últimas 3 linhas ou em stdout continua sendo classificado.
        let multi = "Error: 429 Too Many Requests\nline 2\nline 3\nline 4\nline 5";
        let e = classify_failure("", multi);
        assert_eq!(e.code, ErrorCode::RateLimited);
        assert!(e.is_transient());
        let e = classify_failure("Error: quota exceeded", "warning: verbose log");
        assert_eq!(e.code, ErrorCode::RateLimited);
        assert!(e.is_transient());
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

    #[test]
    fn expand_and_split_path_values_expands_splits_and_filters_empty_entries() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let lookup = |v: &str| match v {
            "HOME_DIR" => Some("/users/me".to_string()),
            "TOOLS_DIR" => Some("/opt/tools".to_string()),
            _ => None,
        };
        let raw = vec![
            format!("{sep}%HOME_DIR%/bin{sep}{sep}%UNKNOWN%/bin{sep}"),
            String::new(),
            format!("%TOOLS_DIR%/bin{sep}/usr/local/bin"),
        ];
        let dirs = expand_and_split_path_values(&raw, lookup);
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/users/me/bin"),
                PathBuf::from("%UNKNOWN%/bin"),
                PathBuf::from("/opt/tools/bin"),
                PathBuf::from("/usr/local/bin"),
            ]
        );
        assert!(registry_path_dirs().is_empty());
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

    #[test]
    fn interactive_prompt_flag_matches_each_cli_kind() {
        assert_eq!(CliKind::ClaudeCode.interactive_prompt_flag(), None);
        assert_eq!(CliKind::Codex.interactive_prompt_flag(), None);
        assert_eq!(CliKind::AgyCli.interactive_prompt_flag(), Some("-i"));
        assert_eq!(CliKind::CustomCli.interactive_prompt_flag(), None);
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
            // ecoa os três primeiros argumentos para provar que `--output-format text --disable-slash-commands` chegou, e consome o stdin
            let exe = script(dir.path(), "agy", "more > nul\r\necho flag=%~1 %~2 %~3");
            let out = run_cli(
                &cfg(CliKind::AgyCli, exe),
                "S",
                "U",
                &CancellationToken::new(),
            )
            .await
            .unwrap();
            assert_eq!(out, "flag=--output-format text --disable-slash-commands");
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
        async fn custom_cli_passes_quoted_args_and_rejects_unsafe_cmd_shim_args() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(
                dir.path(),
                "mytool",
                "more > nul\r\necho args=[%~1][%~2][%~3]",
            );
            let mut c = cfg(CliKind::CustomCli, exe.clone());
            c.custom_args = r#"--config "C:\Program Files\App\cfg.json" --quiet"#.into();
            let out = run_cli(&c, "S", "U", &CancellationToken::new())
                .await
                .unwrap();
            assert_eq!(
                out,
                r"args=[--config][C:\Program Files\App\cfg.json][--quiet]"
            );

            let mut bad_quote = cfg(CliKind::CustomCli, exe.clone());
            bad_quote.custom_args = r#"--config "unclosed"#.into();
            let err = run_cli(&bad_quote, "S", "U", &CancellationToken::new())
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidParams);
            assert_eq!(err.message, "error.cli_unclosed_quote");

            let mut unsafe_cmd = cfg(CliKind::CustomCli, exe);
            unsafe_cmd.custom_args = "--flag a&b".into();
            let err = run_cli(&unsafe_cmd, "S", "U", &CancellationToken::new())
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidParams);
            assert_eq!(err.message, "error.cli_unsafe_arg");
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

    #[cfg(unix)]
    mod unix_run {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
            let p = dir.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            let mut perms = std::fs::metadata(&p).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&p, perms).unwrap();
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
                timeout: Duration::from_secs(10),
            }
        }

        fn pid_alive(pid: u32) -> bool {
            std::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        }

        #[tokio::test]
        async fn timeout_kills_process_tree_and_removes_scratch_dir() {
            let dir = tempfile::tempdir().unwrap();
            let pid_file = dir.path().join("grandchild.pid");
            let cwd_file = dir.path().join("scratch.path");
            let exe = script(
                dir.path(),
                "hang",
                &format!(
                    "pwd > \"{}\"\nsleep 30 &\necho $! > \"{}\"\nwait",
                    cwd_file.display(),
                    pid_file.display()
                ),
            );
            let mut c = cfg(CliKind::ClaudeCode, exe);
            c.timeout = Duration::from_millis(250);
            let err = run_cli(&c, "S", "U", &CancellationToken::new())
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::Timeout);

            tokio::time::sleep(Duration::from_millis(50)).await;
            let scratch_path = PathBuf::from(std::fs::read_to_string(&cwd_file).unwrap().trim());
            assert!(
                !scratch_path.exists(),
                "scratch dir leaked: {}",
                scratch_path.display()
            );
            if let Ok(pid_str) = std::fs::read_to_string(&pid_file)
                && let Ok(pid) = pid_str.trim().parse::<u32>()
            {
                assert!(
                    !pid_alive(pid),
                    "grandchild process {pid} still alive after timeout"
                );
            }
        }

        #[tokio::test]
        async fn dropping_run_cli_future_triggers_drop_guard_and_cleans_scratch() {
            let dir = tempfile::tempdir().unwrap();
            let pid_file = dir.path().join("grandchild.pid");
            let cwd_file = dir.path().join("scratch.path");
            let exe = script(
                dir.path(),
                "hang-drop",
                &format!(
                    "pwd > \"{}\"\nsleep 30 &\necho $! > \"{}\"\nwait",
                    cwd_file.display(),
                    pid_file.display()
                ),
            );
            let c = cfg(CliKind::ClaudeCode, exe);
            let token = CancellationToken::new();
            {
                let fut = run_cli(&c, "S", "U", &token);
                tokio::pin!(fut);
                // Poll until the script has written its pid file, then drop the future.
                let wait_ready = async {
                    for _ in 0..40 {
                        if pid_file.exists()
                            && std::fs::read_to_string(&pid_file)
                                .is_ok_and(|s| !s.trim().is_empty())
                        {
                            return;
                        }
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                };
                tokio::select! {
                    _ = &mut fut => panic!("run_cli exited unexpectedly"),
                    () = wait_ready => {}
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            let scratch_path = PathBuf::from(std::fs::read_to_string(&cwd_file).unwrap().trim());
            assert!(
                !scratch_path.exists(),
                "scratch dir leaked on drop: {}",
                scratch_path.display()
            );
            let pid: u32 = std::fs::read_to_string(&pid_file)
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            assert!(
                !pid_alive(pid),
                "grandchild process {pid} still alive after drop"
            );
        }

        #[tokio::test]
        async fn cancellation_stops_running_cli_and_cleans_scratch() {
            let dir = tempfile::tempdir().unwrap();
            let cwd_file = dir.path().join("scratch.path");
            let exe = script(
                dir.path(),
                "hang-cancel",
                &format!("pwd > \"{}\"\nsleep 30", cwd_file.display()),
            );
            let token = CancellationToken::new();
            let trigger = token.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(80)).await;
                trigger.cancel();
            });
            let started = std::time::Instant::now();
            let err = run_cli(&cfg(CliKind::ClaudeCode, exe), "S", "U", &token)
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::Cancelled);
            assert!(started.elapsed() < Duration::from_secs(2));
            let scratch_path = PathBuf::from(std::fs::read_to_string(&cwd_file).unwrap().trim());
            assert!(
                !scratch_path.exists(),
                "scratch dir leaked on cancel: {}",
                scratch_path.display()
            );
        }

        #[tokio::test]
        async fn probe_cli_auth_classifies_sign_in_and_success() {
            let dir = tempfile::tempdir().unwrap();
            let signed_out = script(
                dir.path(),
                "cli-out",
                "echo 'Please log in first' >&2\nexit 1",
            );
            let err = probe_cli_auth(
                CliKind::ClaudeCode,
                signed_out,
                String::new(),
                String::new(),
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
            assert_eq!(err.message, "error.cli_sign_in");

            let signed_in = script(dir.path(), "cli-ok", "cat >/dev/null\necho OK");
            assert!(
                probe_cli_auth(
                    CliKind::ClaudeCode,
                    signed_in,
                    String::new(),
                    String::new(),
                    &CancellationToken::new()
                )
                .await
                .is_ok()
            );
        }

        #[tokio::test]
        async fn run_cli_streaming_emits_stdout_chunks_before_eof_and_strips_think() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(
                dir.path(),
                "cli-stream",
                "cat >/dev/null\nprintf '<think>hidden</think>First '\nsleep 0.25\nprintf 'Second'\n",
            );
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let c = cfg(CliKind::ClaudeCode, exe);
            let cancel = CancellationToken::new();
            let started = std::time::Instant::now();
            let handle =
                tokio::spawn(
                    async move { run_cli_streaming(&c, "S", "U", &cancel, Some(&tx)).await },
                );

            let first = tokio::time::timeout(Duration::from_millis(200), rx.recv())
                .await
                .expect("first chunk should arrive before child exits")
                .expect("stream should emit first delta");
            let first_elapsed = started.elapsed();
            assert_eq!(first, StreamEvent::Delta("First ".into()));

            let mut rest = Vec::new();
            while let Some(ev) = rx.recv().await {
                rest.push(ev);
            }
            let final_text = handle.await.unwrap().unwrap();
            assert_eq!(final_text, "First Second");
            assert_eq!(rest, vec![StreamEvent::Delta("Second".into())]);
            assert!(
                first_elapsed < Duration::from_millis(200),
                "first chunk arrived too late: {first_elapsed:?}"
            );
        }

        #[tokio::test]
        async fn run_cli_streaming_codex_streams_stdout_and_reconciles_last_message() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(
                dir.path(),
                "codex-stream",
                "cat >/dev/null\nout=''\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = '-o' ]; then out=\"$2\"; shift 2; else shift; fi\ndone\nprintf 'streaming progress...'\nprintf 'Reconciled final prompt' > \"$out\"\n",
            );
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let c = cfg(CliKind::Codex, exe);
            let final_text = run_cli_streaming(&c, "S", "U", &CancellationToken::new(), Some(&tx))
                .await
                .unwrap();
            drop(tx);
            let mut deltas = String::new();
            while let Some(ev) = rx.recv().await {
                if let StreamEvent::Delta(d) = ev {
                    deltas.push_str(&d);
                }
            }
            assert_eq!(deltas, "streaming progress...");
            assert_eq!(final_text, "Reconciled final prompt");
        }

        #[tokio::test]
        async fn custom_cli_passes_quoted_windows_path_args_verbatim_and_rejects_errors() {
            let dir = tempfile::tempdir().unwrap();
            let exe = script(
                dir.path(),
                "custom-echo",
                "cat >/dev/null\nprintf '%s|%s|%s\\n' \"$1\" \"$2\" \"$3\"\n",
            );
            let mut c = cfg(CliKind::CustomCli, exe.clone());
            c.custom_args = r#"--config "C:\Program Files\App\cfg.json" --flag"#.into();
            let out = run_cli(&c, "S", "U", &CancellationToken::new())
                .await
                .unwrap();
            assert_eq!(out, r"--config|C:\Program Files\App\cfg.json|--flag");

            let mut bad_quote = cfg(CliKind::CustomCli, exe);
            bad_quote.custom_args = r#"--config "C:\Program Files\App\cfg.json"#.into();
            let err = run_cli(&bad_quote, "S", "U", &CancellationToken::new())
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidParams);
            assert_eq!(err.message, "error.cli_unclosed_quote");

            let mut unsafe_shim = cfg(CliKind::CustomCli, dir.path().join("runner.cmd"));
            unsafe_shim.custom_args = "--flag a&b".into();
            let err = run_cli(&unsafe_shim, "S", "U", &CancellationToken::new())
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidParams);
            assert_eq!(err.message, "error.cli_unsafe_arg");
        }

        #[tokio::test]
        async fn timeout_escalates_to_sigkill_when_unix_child_ignores_sigterm() {
            let dir = tempfile::tempdir().unwrap();
            let pid_file = dir.path().join("stubborn.pid");
            let cwd_file = dir.path().join("scratch.path");
            let exe = script(
                dir.path(),
                "ignore-term",
                &format!(
                    "trap '' TERM\npwd > \"{}\"\necho $$ > \"{}\"\nwhile true; do sleep 1; done",
                    cwd_file.display(),
                    pid_file.display()
                ),
            );
            let mut c = cfg(CliKind::ClaudeCode, exe);
            c.timeout = Duration::from_millis(200);
            let err = run_cli_streaming(&c, "S", "U", &CancellationToken::new(), None)
                .await
                .unwrap_err();
            assert_eq!(err.code, ErrorCode::Timeout);

            let pid: u32 = std::fs::read_to_string(&pid_file)
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            assert!(
                !pid_alive(pid),
                "stubborn process {pid} ignoring SIGTERM survived SIGKILL escalation"
            );
            let scratch_path = PathBuf::from(std::fs::read_to_string(&cwd_file).unwrap().trim());
            assert!(
                !scratch_path.exists(),
                "scratch dir leaked after SIGKILL escalation: {}",
                scratch_path.display()
            );
        }

        #[test]
        fn dropping_run_cli_streaming_on_timeout_does_not_block_two_worker_runtime() {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let dir = tempfile::tempdir().unwrap();
                let pid_file = dir.path().join("stubborn-drop.pid");
                let cwd_file = dir.path().join("scratch.path");
                let exe = script(
                    dir.path(),
                    "ignore-term-drop",
                    &format!(
                        "trap '' TERM\npwd > \"{}\"\necho $$ > \"{}\"\nwhile true; do sleep 1; done",
                        cwd_file.display(),
                        pid_file.display()
                    ),
                );
                let mut c = cfg(CliKind::ClaudeCode, exe);
                c.timeout = Duration::from_secs(30);
                let token = CancellationToken::new();

                // Drop the future via an outer timeout (mirroring fallback::run_chain) and verify
                // the 2-worker runtime remains immediately responsive while teardown runs on the
                // blocking pool.
                let dropped_started = std::time::Instant::now();
                let res = tokio::time::timeout(
                    Duration::from_millis(150),
                    run_cli_streaming(&c, "S", "U", &token, None),
                )
                .await;
                assert!(res.is_err(), "outer timeout should drop run_cli_streaming");

                // Schedule immediate async work right after drop: if Drop blocked a worker thread
                // for KILL_GRACE (200 ms), two concurrent tasks on a 2-worker runtime would stall.
                let probe_started = std::time::Instant::now();
                let (a, b) = tokio::join!(
                    tokio::spawn(async { 1u32 }),
                    tokio::spawn(async { 2u32 }),
                );
                assert_eq!(a.unwrap() + b.unwrap(), 3);
                assert!(
                    probe_started.elapsed() < Duration::from_millis(100),
                    "2-worker runtime stalled after drop: {:?}",
                    probe_started.elapsed()
                );
                assert!(
                    dropped_started.elapsed() < Duration::from_millis(400),
                    "drop itself blocked: {:?}",
                    dropped_started.elapsed()
                );

                // Wait for background blocking teardown (SIGTERM grace + SIGKILL + scratch removal).
                let deadline = std::time::Instant::now() + Duration::from_secs(2);
                let pid: u32 = std::fs::read_to_string(&pid_file)
                    .unwrap()
                    .trim()
                    .parse()
                    .unwrap();
                let scratch_path =
                    PathBuf::from(std::fs::read_to_string(&cwd_file).unwrap().trim());
                while (pid_alive(pid) || scratch_path.exists())
                    && std::time::Instant::now() < deadline
                {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                assert!(!pid_alive(pid), "stubborn process {pid} still alive after drop");
                assert!(
                    !scratch_path.exists(),
                    "scratch dir leaked after drop: {}",
                    scratch_path.display()
                );
            });
        }
    }

    #[tokio::test]
    async fn read_all_and_read_stdout_streaming_enforce_byte_caps() {
        let oversized = vec![b'x'; 1024];

        let (bytes, truncated) = read_all(std::io::Cursor::new(oversized.clone()), 128).await;
        assert!(truncated);
        assert_eq!(bytes.len(), 128);

        let (exact_bytes, exact_truncated) =
            read_all(std::io::Cursor::new(vec![b'y'; 128]), 128).await;
        assert!(!exact_truncated);
        assert_eq!(exact_bytes.len(), 128);

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (stream_bytes, stream_truncated) =
            read_stdout_streaming(std::io::Cursor::new(oversized), Some(&tx), 128, None).await;
        drop(tx);
        assert!(stream_truncated);
        assert_eq!(stream_bytes.len(), 128);
        let mut streamed = String::new();
        while let Some(ev) = rx.recv().await {
            if let StreamEvent::Delta(d) = ev {
                streamed.push_str(&d);
            }
        }
        assert_eq!(streamed.len(), 128);

        // Verify exact-limit streaming input is not marked truncated.
        let (exact_stream, exact_stream_truncated) =
            read_stdout_streaming(std::io::Cursor::new(vec![b'z'; 128]), None, 128, None).await;
        assert!(!exact_stream_truncated);
        assert_eq!(exact_stream.len(), 128);
    }

    struct ChunkedReader {
        data: Vec<u8>,
        pos: usize,
        chunk_size: usize,
    }

    impl ChunkedReader {
        fn new(data: Vec<u8>, chunk_size: usize) -> Self {
            Self {
                data,
                pos: 0,
                chunk_size: chunk_size.max(1),
            }
        }
    }

    impl tokio::io::AsyncRead for ChunkedReader {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            if self.pos >= self.data.len() {
                return std::task::Poll::Ready(Ok(()));
            }
            let end = (self.pos + self.chunk_size)
                .min(self.pos + buf.remaining())
                .min(self.data.len());
            buf.put_slice(&self.data[self.pos..end]);
            self.pos = end;
            std::task::Poll::Ready(Ok(()))
        }
    }

    #[test]
    fn auth_prompt_watch_detects_prompts_split_across_chunk_boundaries() {
        let patterns = [
            "Authentication required",
            "Waiting for authentication",
            "aUtHeNtIcAtIoN rEqUiReD",
            "WAITING FOR AUTHENTICATION",
        ];

        // 1-byte and arbitrary chunk sizes with a prefix larger than the overlap window.
        for pattern in patterns {
            let payload = format!("prefix-line-with-more-than-25-bytes\n{pattern} -- please login");
            for chunk_size in [1, 2, 3, 5, 7, 13, 25, 26, 64] {
                let watch = AuthPromptWatch::new();
                let mut buf = Vec::new();
                for chunk in payload.as_bytes().chunks(chunk_size) {
                    let prev_len = buf.len();
                    buf.extend_from_slice(chunk);
                    watch.inspect(&buf, prev_len);
                }
                assert!(
                    watch.triggered.load(Ordering::Acquire),
                    "pattern {pattern:?} not detected with chunk_size={chunk_size}"
                );
                assert_eq!(watch.take_detail(), "prefix-line-with-more-than-25-bytes");
            }
        }

        // Every single 2-chunk split point inside the pattern after a long prefix.
        for pattern in ["Authentication required", "Waiting for authentication"] {
            let prefix = "x".repeat(AUTH_PROMPT_OVERLAP_BYTES + 10);
            for split in 1..pattern.len() {
                let watch = AuthPromptWatch::new();
                let mut buf = format!("{prefix}{}", &pattern[..split]).into_bytes();
                watch.inspect(&buf, 0);
                assert!(
                    !watch.triggered.load(Ordering::Acquire),
                    "unexpected match before completion for {pattern:?} split={split}"
                );
                let prev_len = buf.len();
                buf.extend_from_slice(&pattern.as_bytes()[split..]);
                watch.inspect(&buf, prev_len);
                assert!(
                    watch.triggered.load(Ordering::Acquire),
                    "pattern {pattern:?} missed at split={split}"
                );
            }
        }
    }

    #[test]
    fn auth_prompt_watch_handles_invalid_utf8_around_overlap_boundary() {
        let watch = AuthPromptWatch::new();
        let mut buf = Vec::new();
        // Leading valid text followed by invalid UTF-8 bytes right before and across the boundary.
        let mut prefix = b"first line ".to_vec();
        prefix.extend_from_slice(&[0xFF, 0xFE, 0xE2, 0x82]);
        prefix.extend_from_slice(&[b'a'; 40]);
        prefix.extend_from_slice(&[0xC0, 0xAF, 0x80, 0xFF]);

        let mut payload = prefix;
        payload.extend_from_slice(b"Waiting for ");
        let split_at = payload.len();
        payload.extend_from_slice(b"authentication");
        payload.extend_from_slice(&[0xFF, 0xFE]);

        // Feed in small chunks so the overlap boundary lands inside invalid UTF-8 sequences.
        for chunk in payload[..split_at].chunks(3) {
            let prev_len = buf.len();
            buf.extend_from_slice(chunk);
            watch.inspect(&buf, prev_len);
        }
        assert!(!watch.triggered.load(Ordering::Acquire));

        for chunk in payload[split_at..].chunks(3) {
            let prev_len = buf.len();
            buf.extend_from_slice(chunk);
            watch.inspect(&buf, prev_len);
        }
        assert!(watch.triggered.load(Ordering::Acquire));
        let detail = watch.take_detail();
        assert!(detail.starts_with("first line "));
        assert!(detail.contains('\u{FFFD}'));
        assert!(detail.chars().count() <= 300);

        // Verify 300-character truncation is preserved.
        let long_watch = AuthPromptWatch::new();
        let long_line = format!("{} Authentication required", "a".repeat(350));
        long_watch.inspect(long_line.as_bytes(), 0);
        assert!(long_watch.triggered.load(Ordering::Acquire));
        assert_eq!(long_watch.take_detail().chars().count(), 300);
    }

    #[test]
    fn auth_prompt_watch_short_circuits_after_trigger() {
        let watch = AuthPromptWatch::new();
        // Default fallback before any trigger.
        assert_eq!(watch.take_detail(), "Authentication required");

        let first = b"First prompt line\nAuthentication required\n";
        watch.inspect(first, 0);
        assert!(watch.triggered.load(Ordering::Acquire));
        assert_eq!(watch.take_detail(), "First prompt line");

        // Subsequent calls with a different buffer must short-circuit and never overwrite detail.
        let second = b"Second prompt line\nWaiting for authentication\n";
        watch.inspect(second, 0);
        assert!(watch.triggered.load(Ordering::Acquire));
        assert_eq!(watch.take_detail(), "First prompt line");
    }

    #[tokio::test]
    async fn auth_prompt_window_scans_linear_bytes_and_readers_detect_split_prompts() {
        // Verify total bytes scanned across 4 MiB stdout in 4 KiB chunks is strictly O(N).
        let chunk_size = 4096usize;
        let num_chunks = MAX_CLI_STDOUT_BYTES / chunk_size;
        let mut total_scanned = 0usize;
        let buf = vec![b'x'; MAX_CLI_STDOUT_BYTES];
        for i in 0..num_chunks {
            let prev_len = i * chunk_size;
            let cur_len = prev_len + chunk_size;
            total_scanned += auth_prompt_window(&buf[..cur_len], prev_len).len();
        }
        let expected_max = MAX_CLI_STDOUT_BYTES + num_chunks * AUTH_PROMPT_OVERLAP_BYTES;
        assert!(
            total_scanned <= expected_max,
            "expected linear scan <= {expected_max}, got {total_scanned}"
        );

        // Verify read_stdout_streaming and read_stderr_watching detect prompts split across reads.
        let stdout_watch = AuthPromptWatch::new();
        let stdout_payload = b"stdout header\nWaiting for authentication now\n".to_vec();
        let _ = read_stdout_streaming(
            ChunkedReader::new(stdout_payload, 5),
            None,
            MAX_CLI_STDOUT_BYTES,
            Some(&stdout_watch),
        )
        .await;
        assert!(stdout_watch.triggered.load(Ordering::Acquire));
        assert_eq!(stdout_watch.take_detail(), "stdout header");

        let stderr_watch = AuthPromptWatch::new();
        let stderr_payload = b"\n  stderr notice  \nAuthentication required\n".to_vec();
        let _ = read_stderr_watching(
            ChunkedReader::new(stderr_payload, 1),
            MAX_CLI_STDERR_BYTES,
            Some(&stderr_watch),
        )
        .await;
        assert!(stderr_watch.triggered.load(Ordering::Acquire));
        assert_eq!(stderr_watch.take_detail(), "stderr notice");
    }
}
