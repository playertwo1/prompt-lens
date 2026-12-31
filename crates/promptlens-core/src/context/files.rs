//! Descoberta de arquivos, filtros de segurança, árvore e snippets
//! (port de `src/context/files.ts` e `gitignore.ts`).
//!
//! Nada aqui escreve no repositório alvo: só leitura.

use super::cancel::{CancellationToken, Cancelled};
use regex::Regex;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs::{File, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

pub const WALK_SKIP: &[&str] = &[
    ".git",
    "node_modules",
    ".orca",
    "dist",
    "build",
    "out",
    "target",
    ".next",
    ".nuxt",
    ".venv",
    "venv",
    "__pycache__",
    ".cache",
    "coverage",
    "vendor",
    ".idea",
    ".vscode",
    ".turbo",
    ".svelte-kit",
    "Pods",
];
pub const AGENT_DOTDIRS: &[&str] = &[
    ".claude",
    ".agents",
    ".codex",
    ".gemini",
    ".cursor",
    ".specify",
    ".openspec",
    ".github",
];
pub const LOCAL_AGENT_FILES: &[&str] = &["CLAUDE.local.md", ".mcp.json"];
pub const AGENT_WORKTREES: &str = "worktrees";
pub const SKIP_IN_SKILLS: &[&str] = &[
    "references",
    "scripts",
    "assets",
    "templates",
    "examples",
    "fixtures",
    "data",
];
pub const OUTPUT_FOLDERS: &[&str] = &["dist", "build", "out", "coverage"];
/// Arquivos de exclusão somente leitura descobertos na raiz do projeto.
pub const IGNORE_FILES: &[&str] = &[".promptlensignore", ".ignore"];

pub const MAX_WALK_FILES: usize = 8000;
pub const MAX_WALK_DEPTH: usize = 6;
pub const AGENT_DIR_MAX_FILES: usize = 150;
pub const AGENT_DIR_MAX_DEPTH: usize = 4;

// ---------------------------------------------------------------------------
// Filtros de caminho
// ---------------------------------------------------------------------------

fn norm(path: &str) -> Cow<'_, str> {
    if path.contains('\\') {
        Cow::Owned(path.replace('\\', "/"))
    } else {
        Cow::Borrowed(path)
    }
}

fn ascii_lowercase_cow(s: &str) -> Cow<'_, str> {
    if s.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(s.to_ascii_lowercase())
    } else {
        Cow::Borrowed(s)
    }
}

pub fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

const SENSITIVE_EXACT: &[&str] = &[
    "keystore.properties",
    ".npmrc",
    ".netrc",
    ".pgpass",
    ".pypirc",
    ".htpasswd",
    "kubeconfig",
];
const SENSITIVE_PREFIXES: &[&str] = &[".env", "id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];
const SENSITIVE_SUFFIXES: &[&str] = &[
    ".env",
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    ".p8",
    ".ppk",
    ".keystore",
    ".jks",
    ".tfvars",
    ".tfvars.json",
    ".tfstate",
];
const SENSITIVE_COMPOUND_GLOBS: &[&str] = &[
    "*.tfstate.*",
    "*service*account*.json",
    "password*.txt",
    "password*.csv",
];
const SENSITIVE_WORDS: &[&str] = &["secret", "secrets", "credential", "credentials"];

fn is_sep(c: Option<u8>) -> bool {
    matches!(c, Some(b'.' | b'_' | b'-'))
}

/// Nome do arquivo (sem diferenciar maiúsculas) contra os globs de `SENSITIVE_NAMES`:
/// `.env*`, `*.env`, `*.pem`, `id_rsa*`, `*.tfstate.*`, `*service*account*.json`,
/// `password*.txt|csv` e, para cada palavra, `w`, `w[._-]*`, `*[._-]w` e `*[._-]w[._-]*`.
fn is_sensitive_name(name: &str) -> bool {
    let n = ascii_lowercase_cow(name);
    let n_str = n.as_ref();
    let b = n_str.as_bytes();
    if SENSITIVE_EXACT.contains(&n_str)
        || SENSITIVE_PREFIXES.iter().any(|p| n_str.starts_with(p))
        || SENSITIVE_SUFFIXES.iter().any(|x| n_str.ends_with(x))
        || SENSITIVE_COMPOUND_GLOBS
            .iter()
            .any(|g| wildcard_match(g.as_bytes(), b))
    {
        return true;
    }
    for word in SENSITIVE_WORDS {
        let mut from = 0;
        while let Some(rel) = n_str[from..].find(word) {
            let idx = from + rel;
            let end = idx + word.len();
            let before = idx.checked_sub(1).map(|i| b[i]);
            let after = b.get(end).copied();
            let starts = idx == 0;
            let ends = end == b.len();
            if (starts && ends)
                || (starts && is_sep(after))
                || (is_sep(before) && ends)
                || (is_sep(before) && is_sep(after))
            {
                return true;
            }
            from = idx + 1;
        }
    }
    false
}

const SENSITIVE_FOLDERS: &[&str] = &["secrets", ".ssh"];

/// Gera os pathspecs `:(exclude,glob,icase)` do Git a partir das tabelas únicas de `files.rs`.
pub(super) fn sensitive_pathspecs() -> Vec<String> {
    let mut specs = Vec::new();
    for prefix in SENSITIVE_PREFIXES {
        specs.push(format!(":(exclude,glob,icase)**/{prefix}*"));
    }
    for suffix in SENSITIVE_SUFFIXES {
        specs.push(format!(":(exclude,glob,icase)**/*{suffix}"));
    }
    for exact in SENSITIVE_EXACT {
        specs.push(format!(":(exclude,glob,icase)**/{exact}"));
    }
    for glob in SENSITIVE_COMPOUND_GLOBS {
        specs.push(format!(":(exclude,glob,icase)**/{glob}"));
    }
    for word in SENSITIVE_WORDS {
        for pat in [
            (*word).to_string(),
            format!("{word}[._-]*"),
            format!("*[._-]{word}"),
            format!("*[._-]{word}[._-]*"),
        ] {
            specs.push(format!(":(exclude,glob,icase)**/{pat}"));
        }
    }
    for folder in SENSITIVE_FOLDERS {
        specs.push(format!(":(exclude,glob,icase)**/{folder}/**"));
    }
    specs
}
const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "bmp", "icns", "avif", "pdf", "zip", "gz", "tgz",
    "tar", "xz", "zst", "7z", "rar", "jar", "apk", "dex", "class", "rlib", "exe", "dll", "so",
    "dylib", "wasm", "woff", "woff2", "ttf", "otf", "mp3", "mp4", "mov", "avi", "wav", "flac",
    "ogg", "bin", "dat", "db", "sqlite", "sqlite3", "pb", "onnx", "parquet",
];

/// Credenciais, chaves e afins: nunca listadas, lidas nem citadas.
/// Casa o nome do arquivo com `SENSITIVE_NAMES` ou qualquer pasta-pai `secrets/`/`.ssh/`.
pub fn is_sensitive(path: &str) -> bool {
    let p = norm(path);
    if is_sensitive_name(basename(&p)) {
        return true;
    }
    let mut parts = p.split('/').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_some()
            && SENSITIVE_FOLDERS
                .iter()
                .any(|f| part.eq_ignore_ascii_case(f))
        {
            return true;
        }
    }
    false
}

/// `mcp.json`, `.mcp.json`, `mcp-xyz.json`, `settings.local.json` e
/// `.claude|.gemini|.codex|.cursor/settings.json|config.toml`.
/// Só `read_agent_config` pode lê-las (apenas nomes de servidores MCP).
pub fn is_agent_config(path: &str) -> bool {
    let mut it = path.rsplit(['/', '\\']);
    let name = it.next().unwrap_or("");
    if name.eq_ignore_ascii_case("settings.local.json") {
        return true;
    }
    let clean = name.strip_prefix('.').unwrap_or(name);
    let clean_bytes = clean.as_bytes();
    if clean_bytes.len() >= 8
        && clean_bytes[..3].eq_ignore_ascii_case(b"mcp")
        && clean_bytes[clean_bytes.len() - 5..].eq_ignore_ascii_case(b".json")
    {
        let mid = &clean[3..clean.len() - 5];
        let ok = mid.is_empty()
            || (mid.starts_with(['.', '_', '-'])
                && mid
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')));
        if ok {
            return true;
        }
    }
    let parent = it.next().unwrap_or("");
    const CONFIG_DIRS: &[&str] = &[".claude", ".gemini", ".codex", ".cursor"];
    CONFIG_DIRS.iter().any(|d| parent.eq_ignore_ascii_case(d))
        && (name.eq_ignore_ascii_case("settings.json") || name.eq_ignore_ascii_case("config.toml"))
}

/// Notas pessoais (`CLAUDE.local.md`): reconhecidas mas jamais lidas.
pub fn is_personal_notes(path: &str) -> bool {
    basename(path).eq_ignore_ascii_case("claude.local.md")
}

pub fn is_binary_path(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        BINARY_EXTENSIONS
            .iter()
            .any(|b| ext.eq_ignore_ascii_case(b))
    })
}

// ---------------------------------------------------------------------------
// Padrões de exclusão configuráveis (`excludePatterns`)
// ---------------------------------------------------------------------------

/// Regra de exclusão compilada. Os casos comuns (nome de pasta e glob de nome de
/// arquivo) são casados sem regex; o resto cai no regex.
enum Rule {
    /// `build/`: qualquer pasta-pai com esse nome. `skip_agent`: ignora caminhos que
    /// começam em `.claude/`, `.agents/`... (só para pastas de saída como `dist/`).
    DirName {
        name: String,
        skip_agent: bool,
    },
    /// `*.lock`, `package-lock.json`: glob (`*`/`?`) sobre o nome do arquivo.
    BaseGlob(Vec<u8>),
    Re(Regex),
}

/// Casamento com `*` e `?` (iterativo, sem recursão), já em minúsculas.
fn wildcard_match(pat: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while t < text.len() {
        if p < pat.len() && (pat[p] == b'?' || pat[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pat.len() && pat[p] == b'*' {
            star = p;
            mark = t;
            p += 1;
        } else if star != usize::MAX {
            p = star + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == b'*' {
        p += 1;
    }
    p == pat.len()
}

/// Resumo somente leitura dos arquivos de exclusão detectados na raiz do projeto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IgnoreFilesInfo {
    pub files: Vec<String>,
    pub rule_count: usize,
}

const MAX_IGNORE_FILE_BYTES: usize = 64 * 1024;

/// Lê `.promptlensignore` e `.ignore` da raiz do repositório via leitura confinada.
/// Nunca escreve no repositório e rejeita symlinks que escapam da raiz.
pub(super) fn read_ignore_files(reader: &Reader) -> (Vec<String>, IgnoreFilesInfo) {
    let mut patterns = Vec::new();
    let mut info = IgnoreFilesInfo::default();
    for name in IGNORE_FILES {
        let Some(text) = reader.read_text(name, MAX_IGNORE_FILE_BYTES) else {
            continue;
        };
        let mut count = 0usize;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            patterns.push(line.to_string());
            count += 1;
        }
        info.files.push((*name).to_string());
        info.rule_count += count;
    }
    (patterns, info)
}

/// Padrões de exclusão compilados (`dist/`, `*.lock`, ...).
#[derive(Default)]
pub struct Excludes(Vec<Rule>);

fn glob_source(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '*' && chars.get(i + 1) == Some(&'*') {
            if chars.get(i + 2) == Some(&'/') {
                out.push_str("(?:.*/)?");
                i += 3;
            } else {
                out.push_str(".*");
                i += 2;
            }
        } else if c == '*' {
            out.push_str("[^/]*");
            i += 1;
        } else if c == '?' {
            out.push_str("[^/]");
            i += 1;
        } else {
            out.push_str(&regex::escape(&c.to_string()));
            i += 1;
        }
    }
    out
}

impl Excludes {
    /// Cada linha é um padrão; linhas vazias e `#` são ignoradas.
    pub fn compile<S: AsRef<str>>(patterns: &[S]) -> Self {
        let mut out = Vec::new();
        for raw in patterns {
            let line = raw.as_ref().trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let dir_only = line.ends_with('/');
            let body = line.trim_end_matches('/');
            let anchored = body.contains('/');
            let body = body.trim_start_matches('/');
            let wild = body.contains(['*', '?']);
            if !anchored && !dir_only {
                out.push(Rule::BaseGlob(body.to_ascii_lowercase().into_bytes()));
                continue;
            }
            if !anchored && dir_only && !wild {
                out.push(Rule::DirName {
                    name: body.to_ascii_lowercase(),
                    skip_agent: OUTPUT_FOLDERS.contains(&body),
                });
                continue;
            }
            let src = glob_source(body);
            let pattern = if dir_only {
                if anchored {
                    format!("^{src}/")
                } else {
                    format!("(?:^|/){src}/")
                }
            } else {
                format!("^{src}$")
            };
            if let Ok(r) = Regex::new(&format!("(?i){pattern}")) {
                out.push(Rule::Re(r));
            }
        }
        Excludes(out)
    }

    pub fn is_excluded(&self, path: &str) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let p = norm(path);
        let p_str = p.as_ref();
        let base = ascii_lowercase_cow(basename(p_str));
        let mut in_agent_dir: Option<bool> = None;
        self.0.iter().any(|rule| match rule {
            Rule::BaseGlob(g) => wildcard_match(g, base.as_bytes()),
            Rule::DirName { name, skip_agent } => {
                if *skip_agent {
                    let is_agent = *in_agent_dir.get_or_insert_with(|| {
                        AGENT_DOTDIRS.iter().any(|d| {
                            p_str.len() > d.len()
                                && p_str.as_bytes()[d.len()] == b'/'
                                && p_str[..d.len()].eq_ignore_ascii_case(d)
                        })
                    });
                    if is_agent {
                        return false;
                    }
                }
                let mut parts = p_str.split('/').peekable();
                while let Some(part) = parts.next() {
                    if parts.peek().is_some() && part.eq_ignore_ascii_case(name) {
                        return true;
                    }
                }
                false
            }
            Rule::Re(r) => r.is_match(p_str),
        })
    }

    pub fn allows(&self, path: &str) -> bool {
        !self.is_excluded(path)
    }
}

// ---------------------------------------------------------------------------
// Leitura confinada
// ---------------------------------------------------------------------------

fn refused_name(rel: &str) -> bool {
    is_sensitive(rel) || is_agent_config(rel) || is_personal_notes(rel) || is_binary_path(rel)
}

/// Leitor confinado a uma raiz. Canonicaliza a raiz uma única vez e guarda em
/// cache os diretórios-pai já canonicalizados para evitar syscalls repetidas.
pub struct Reader {
    root: PathBuf,
    real_root: Option<PathBuf>,
    parent_cache: RwLock<HashMap<PathBuf, Option<PathBuf>>>,
}

impl Reader {
    pub fn new(root: &Path) -> Self {
        Self::with_real_root(root, std::fs::canonicalize(root).ok())
    }

    pub(super) fn with_real_root(root: &Path, real_root: Option<PathBuf>) -> Self {
        let mut cache = HashMap::new();
        if let Some(ref rr) = real_root {
            cache.insert(root.to_path_buf(), Some(rr.clone()));
        }
        Self {
            root: root.to_path_buf(),
            real_root,
            parent_cache: RwLock::new(cache),
        }
    }

    fn canonical_parent(&self, parent: &Path) -> Option<PathBuf> {
        {
            let cache = self.parent_cache.read().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = cache.get(parent) {
                return cached.clone();
            }
        }
        let resolved = std::fs::canonicalize(parent).ok();
        let mut cache = self.parent_cache.write().unwrap_or_else(|e| e.into_inner());
        cache.insert(parent.to_path_buf(), resolved.clone());
        resolved
    }

    pub(super) fn confined_with_meta(&self, rel: &str, meta: &Metadata) -> Option<PathBuf> {
        if rel.contains("..") {
            return None;
        }
        let real_root = self.real_root.as_ref()?;
        let full = self.root.join(rel);
        // No Windows, `key.pem.`, `key.pem::$DATA` e nomes 8.3 abrem outro nome:
        // nesses casos só o caminho canônico revela o arquivo real.
        let alias = rel.ends_with(['.', ' ']) || rel.contains([':', '~']);
        let real = if !meta.file_type().is_symlink() && !alias {
            let parent = full.parent()?;
            let file_name = full.file_name()?;
            let real_parent = self.canonical_parent(parent)?;
            real_parent.join(file_name)
        } else {
            std::fs::canonicalize(&full).ok()?
        };
        let inside = real.strip_prefix(real_root).ok()?;
        // Um link `README.md -> .env` aponta para um nome recusado.
        let target_rel = inside.to_string_lossy().replace('\\', "/");
        if refused_name(&target_rel) {
            return None;
        }
        Some(real)
    }

    pub(super) fn confined(&self, rel: &str) -> Option<PathBuf> {
        if rel.contains("..") {
            return None;
        }
        self.real_root.as_ref()?;
        let full = self.root.join(rel);
        let meta = std::fs::symlink_metadata(&full).ok()?;
        self.confined_with_meta(rel, &meta)
    }

    /// Lê texto usando `Metadata` já obtida por `symlink_metadata`, preservando todas
    /// as checagens de confinamento, symlinks, nomes recusados, limite e NUL.
    pub(super) fn read_text_with_meta(
        &self,
        rel: &str,
        meta: &Metadata,
        max_bytes: usize,
    ) -> Option<String> {
        if refused_name(rel) {
            return None;
        }
        read_limited(&self.confined_with_meta(rel, meta)?, max_bytes)
    }

    /// Lê texto de um arquivo do projeto, recusando sensíveis, configs de agente,
    /// notas pessoais, binários, `..`, links que escapam da raiz e arquivos com NUL.
    pub fn read_text(&self, rel: &str, max_bytes: usize) -> Option<String> {
        if refused_name(rel) {
            return None;
        }
        read_limited(&self.confined(rel)?, max_bytes)
    }
}

fn read_limited(path: &Path, max_bytes: usize) -> Option<String> {
    let mut buf = Vec::new();
    File::open(path)
        .ok()?
        .take(max_bytes as u64)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.contains(&0) {
        return None;
    }
    match String::from_utf8(buf) {
        Ok(s) => Some(s),
        Err(e) => Some(String::from_utf8_lossy(e.as_bytes()).into_owned()),
    }
}

/// Atalho de [`Reader::read_text`] para leituras avulsas.
pub fn read_text(root: &Path, rel: &str, max_bytes: usize) -> Option<String> {
    Reader::new(root).read_text(rel, max_bytes)
}

/// Leitura restrita a configs de agente (só para descobrir nomes de servidores MCP).
pub fn read_agent_config(root: &Path, rel: &str) -> Option<String> {
    if rel.contains("..") || !is_agent_config(rel) {
        return None;
    }
    let real_root = std::fs::canonicalize(root).ok()?;
    let real = std::fs::canonicalize(root.join(rel)).ok()?;
    real.strip_prefix(&real_root).ok()?;
    read_limited(&real, 200_000)
}

// ---------------------------------------------------------------------------
// Walk (crate `ignore`)
// ---------------------------------------------------------------------------

fn entry_is_dir(e: &ignore::DirEntry) -> bool {
    e.file_type().is_some_and(|t| t.is_dir())
}

fn rel_path(root: &Path, p: &Path) -> Option<String> {
    Some(
        p.strip_prefix(root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/"),
    )
}

/// Caminha pelo projeto respeitando `.gitignore`, `.ignore` e `.promptlensignore`
/// de cada diretório (nunca `.git/info/exclude`, ignore global ou arquivos acima da raiz).
pub fn walk_files(
    root: &Path,
    max_files: usize,
    max_depth: usize,
    cancel: &CancellationToken,
) -> Result<Vec<String>, Cancelled> {
    let walker = ignore::WalkBuilder::new(root)
        .standard_filters(false)
        .hidden(false)
        .parents(false)
        .require_git(false)
        .git_ignore(true)
        .add_custom_ignore_filename(".gitignore")
        .add_custom_ignore_filename(".ignore")
        .add_custom_ignore_filename(".promptlensignore")
        .max_depth(Some(max_depth + 1))
        .filter_entry(|e| {
            if e.depth() == 0 || !entry_is_dir(e) {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            if WALK_SKIP.contains(&name.as_ref()) {
                return false;
            }
            if name.starts_with('.') && !(e.depth() == 1 && AGENT_DOTDIRS.contains(&name.as_ref()))
            {
                return false;
            }
            if e.depth() == 2 && name.as_ref() == AGENT_WORKTREES {
                let parent_is_agent = e
                    .path()
                    .parent()
                    .and_then(|p| p.file_name())
                    .is_some_and(|n| AGENT_DOTDIRS.contains(&n.to_string_lossy().as_ref()));
                if parent_is_agent {
                    return false;
                }
            }
            true
        })
        .build();
    let mut out = Vec::new();
    for entry in walker {
        cancel.check()?;
        let Ok(entry) = entry else { continue };
        if entry.file_type().is_some_and(|t| t.is_file())
            && let Some(rel) = rel_path(root, entry.path())
        {
            out.push(rel);
            if out.len() >= max_files {
                break;
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Lista os arquivos das pastas de agentes (`.claude`, `.codex`...), mesmo que
/// estejam no `.gitignore`: regras, skills e nomes de MCP continuam descobertos
/// sem aparecer na árvore.
pub fn walk_agent_dirs(root: &Path, cancel: &CancellationToken) -> Result<Vec<String>, Cancelled> {
    let mut out = Vec::new();
    for dir in AGENT_DOTDIRS {
        cancel.check()?;
        let base = root.join(dir);
        if !base.is_dir() {
            continue;
        }
        let base_for_filter = base.clone();
        let walker = ignore::WalkBuilder::new(&base)
            .standard_filters(false)
            .hidden(false)
            .max_depth(Some(AGENT_DIR_MAX_DEPTH))
            .filter_entry(move |e| {
                if e.depth() == 0 {
                    return true;
                }
                if !entry_is_dir(e) {
                    // Pastas de referência dentro de `skills/` não devem esgotar o limite.
                    return true;
                }
                let name = e.file_name().to_string_lossy();
                if WALK_SKIP.contains(&name.as_ref()) || name.starts_with('.') {
                    return false;
                }
                if e.depth() == 1 && name.as_ref() == AGENT_WORKTREES {
                    return false;
                }
                if SKIP_IN_SKILLS
                    .iter()
                    .any(|skip| name.eq_ignore_ascii_case(skip))
                {
                    let in_skills = e
                        .path()
                        .strip_prefix(&base_for_filter)
                        .ok()
                        .and_then(|r| r.parent())
                        .is_some_and(|parent| {
                            parent.components().any(|c| {
                                c.as_os_str()
                                    .to_string_lossy()
                                    .eq_ignore_ascii_case("skills")
                            })
                        });
                    if in_skills {
                        return false;
                    }
                }
                true
            })
            .build();
        let mut count = 0;
        for entry in walker {
            cancel.check()?;
            let Ok(entry) = entry else { continue };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            if let Some(rel) = rel_path(root, entry.path())
                && !is_sensitive(&rel)
            {
                out.push(rel);
                count += 1;
                if count >= AGENT_DIR_MAX_FILES {
                    break;
                }
            }
        }
    }
    for name in LOCAL_AGENT_FILES {
        if root.join(name).is_file() {
            out.push((*name).to_string());
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Remove duplicados mantendo a primeira ocorrência.
pub fn dedup_keep_order(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|s| seen.insert(s.clone()))
        .collect()
}

// ---------------------------------------------------------------------------
// Árvore e snippets
// ---------------------------------------------------------------------------

/// Resumo da árvore: contagem por pasta de nível 1 e subpasta de nível 2, mais
/// os arquivos da raiz em ordem alfabética.
pub fn tree_summary(files: &[String], max_lines: usize) -> String {
    use std::collections::BTreeMap;
    type DirSummary = (usize, BTreeMap<String, usize>, Vec<String>);
    let mut dirs: BTreeMap<String, DirSummary> = BTreeMap::new();
    let mut top_files: Vec<String> = Vec::new();
    for f in files {
        match f.split_once('/') {
            None => top_files.push(f.clone()),
            Some((dir, rest)) => {
                let entry = dirs.entry(dir.to_string()).or_default();
                entry.0 += 1;
                match rest.split_once('/') {
                    None => entry.2.push(f.clone()),
                    Some((sub, _)) => {
                        *entry.1.entry(format!("{dir}/{sub}")).or_default() += 1;
                    }
                }
            }
        }
    }
    top_files.sort();
    let mut lines: Vec<String> = Vec::new();
    for (dir, (total, subs, direct)) in &dirs {
        if subs.is_empty() {
            lines.push(format!("{dir}/ ({total})"));
            continue;
        }
        lines.push(format!("{dir}/"));
        for (sub, n) in subs {
            lines.push(format!("  {sub}/ ({n})"));
        }
        let mut direct = direct.clone();
        direct.sort();
        lines.extend(direct);
    }
    lines.extend(top_files);
    if lines.len() <= max_lines {
        return lines.join("\n");
    }
    let omitted = lines.len() - max_lines;
    lines.truncate(max_lines);
    format!("{}\n…({omitted} more)", lines.join("\n"))
}

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Trecho de um arquivo: 40 primeiras linhas sem acertos; senão, até 6 acertos
/// (1-based) com 4 linhas acima e 2 abaixo, numerados e separados por `…`.
pub fn snippet(text: &str, hits: &[usize], max_chars: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut keep: Vec<usize> = Vec::new();
    if hits.is_empty() {
        keep.extend(0..lines.len().min(40));
    } else {
        for &hit in hits.iter().take(6) {
            let start = hit.saturating_sub(5);
            let end = lines.len().min(hit + 2);
            for i in start..end {
                if !keep.contains(&i) {
                    keep.push(i);
                }
            }
        }
        keep.sort_unstable();
    }
    let mut out: Vec<String> = Vec::new();
    let mut size = 0;
    let mut prev: Option<usize> = None;
    for i in keep {
        let line = format!("{}: {}", i + 1, clip(lines[i], 240));
        if let Some(p) = prev
            && i != p + 1
        {
            out.push("…".to_string());
        }
        if size + line.chars().count() > max_chars {
            out.push("…".to_string());
            break;
        }
        size += line.chars().count();
        out.push(line);
        prev = Some(i);
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_caches_parent_dirs_and_handles_utf8_and_lossy_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("src/nested");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(sub.join("b.rs"), "fn b() {}\n").unwrap();
        std::fs::write(sub.join("latin1.txt"), b"caf\xe9\n").unwrap();

        let reader = Reader::new(dir.path());
        assert_eq!(
            reader.read_text("src/nested/a.rs", 1024).as_deref(),
            Some("fn a() {}\n")
        );
        assert!(
            reader
                .parent_cache
                .read()
                .unwrap()
                .contains_key(&dir.path().join("src/nested"))
        );
        assert_eq!(
            reader.read_text("src/nested/b.rs", 1024).as_deref(),
            Some("fn b() {}\n")
        );
        assert_eq!(
            reader.read_text("src/nested/latin1.txt", 1024).as_deref(),
            Some("caf\u{FFFD}\n")
        );
    }

    #[cfg(unix)]
    #[test]
    fn reader_blocks_symlink_leaves_and_symlink_parents_escaping_or_refused() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("outside.txt"), "nope").unwrap();

        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join(".env"), "SECRET=1").unwrap();
        std::fs::create_dir_all(root.path().join("secrets")).unwrap();
        std::fs::write(root.path().join("secrets/token.txt"), "topsecret").unwrap();
        std::fs::write(root.path().join("ok.txt"), "safe").unwrap();

        // Symlink leaf -> refused file
        std::os::unix::fs::symlink(root.path().join(".env"), root.path().join("README.md"))
            .unwrap();
        // Symlink leaf -> outside root
        std::os::unix::fs::symlink(
            outside.path().join("outside.txt"),
            root.path().join("escape.txt"),
        )
        .unwrap();
        // Symlink parent -> secrets dir
        std::os::unix::fs::symlink(root.path().join("secrets"), root.path().join("docs")).unwrap();
        // Symlink parent -> outside dir
        std::os::unix::fs::symlink(outside.path(), root.path().join("ext")).unwrap();

        let reader = Reader::new(root.path());
        assert_eq!(reader.read_text("ok.txt", 1024).as_deref(), Some("safe"));
        assert!(reader.read_text("README.md", 1024).is_none());
        assert!(reader.read_text("escape.txt", 1024).is_none());
        assert!(reader.read_text("docs/token.txt", 1024).is_none());
        assert!(reader.read_text("ext/outside.txt", 1024).is_none());
    }
}
