//! Motor de contexto do PromptLens (port de `playertwo1/orca-enhance-prompt`
//! v2.9.0, `src/context/*`). Especificação: `docs/fork-reference/CONTEXT-SPEC.md`.
//!
//! O motor é somente leitura (nunca escreve no repositório alvo), cancelável e
//! não depende de `gpui` nem de APIs Win32.
//!
//! ```no_run
//! use promptlens_core::context::{CancellationToken, ContextEngine, Level, Request};
//! let engine = ContextEngine::new();
//! let mut req = Request::new("corrige o login", Level::Deep);
//! req.root = Some(".".into());
//! let block = engine.gather(&req, &CancellationToken::new()).unwrap();
//! println!("{}", block.to_xml());
//! ```

pub mod cancel;
pub mod ecosystem;
pub mod files;
pub mod format;
pub mod git;
pub mod instructions;
pub mod relevance;
pub mod secrets;
pub mod stack;

pub use cancel::{CancellationToken, Cancelled};
pub use ecosystem::{CapKind, Capability};
pub use files::IgnoreFilesInfo;
pub use format::{
    AttachedImage, as_material, build_user_message, escape_attr, fit_budget, format_project_context,
};
pub use secrets::{RedactionEntry, RedactionReport};

use files::Excludes;
use instructions::ScopedRule;
use regex::{Regex, RegexBuilder};
use secrets::{redact_file_with_entries, redact_secrets_with_entries};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant, SystemTime};

/// TTL das partes estáticas (regras, árvore, stack...) e retenção máxima (4x).
pub const STATIC_TTL: Duration = Duration::from_millis(90_000);
pub const STATIC_KEEP: Duration = Duration::from_millis(360_000);
/// Orçamento de leitura de regras/README/"Always include" (`readProjectRules`).
pub const RULES_BUDGET: usize = 9000;
/// Exclusões padrão do `orca-plugin.json`.
pub const DEFAULT_EXCLUDES: &str = "dist/\nbuild/\nout/\ncoverage/\n*.lock\npackage-lock.json\npnpm-lock.yaml\n*.min.js\n*.map\n*.snap";
/// Limite de memória aproximado para o índice incremental de trigramas (32 MB).
const MAX_TRIGRAM_INDEX_BYTES: usize = 32 * 1024 * 1024;
/// Limite de memória aproximado para o cache LRU de conteúdo e redação por workspace (32 MB).
const MAX_CONTENT_CACHE_BYTES: usize = 32 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Níveis
// ---------------------------------------------------------------------------

/// Os 5 níveis de contexto, em ordem de riqueza.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Off,
    Basic,
    Standard,
    Deep,
    Max,
}

impl Level {
    pub const PROJECT_FILES: Self = Self::Standard;
    pub const GIT_CHANGES: Self = Self::Deep;

    pub fn rank(self) -> u8 {
        self as u8
    }

    /// Orçamento de caracteres do bloco inteiro.
    pub fn budget(self) -> usize {
        match self {
            Level::Off => 0,
            Level::Basic => 1_000,
            Level::Standard => 12_000,
            Level::Deep => 28_000,
            Level::Max => 45_000,
        }
    }

    /// Quantos arquivos relevantes por palavra-chave.
    pub fn relevant_files(self) -> usize {
        match self {
            Level::Deep => 6,
            Level::Max => 10,
            _ => 0,
        }
    }

    pub fn at_least(self, min: Level) -> bool {
        self >= min
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Basic => "basic",
            Level::Standard => "standard",
            Level::Deep => "deep",
            Level::Max => "max",
        }
    }

    fn snippet_chars(self) -> usize {
        if self == Level::Max { 1800 } else { 1400 }
    }

    fn diff_chars(self) -> usize {
        if self == Level::Max { 9000 } else { 5000 }
    }
}

// ---------------------------------------------------------------------------
// Entrada e saída
// ---------------------------------------------------------------------------

/// Um bloco selecionável do contexto (a UI pode desmarcá-lo via `Options::exclude_ids`).
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Identificador estável (`tree`, `rules:AGENTS.md`, `file:src/a.rs`, `git:diff`...).
    pub id: String,
    pub kind: String,
    pub label: String,
    /// Motivo curto exibido na UI/XML (`keyword match`, `trimmed`...).
    pub note: Option<String>,
    pub content: String,
    pub chars: usize,
    /// Quantos segredos foram mascarados dentro deste item.
    pub secrets_masked: usize,
    /// Metadados nomeados dos segredos mascarados neste item (sem valores brutos).
    pub masked_secrets: Vec<RedactionEntry>,
}

impl Item {
    pub fn new(id: &str, kind: &str, label: &str, content: String) -> Self {
        let chars = content.chars().count();
        Self {
            id: id.into(),
            kind: kind.into(),
            label: label.into(),
            note: None,
            content,
            chars,
            secrets_masked: 0,
            masked_secrets: Vec::new(),
        }
    }

    pub fn with_note(mut self, note: &str) -> Self {
        self.note = Some(note.to_string());
        self
    }

    pub fn with_redactions(mut self, count: usize, entries: Vec<RedactionEntry>) -> Self {
        self.secrets_masked = count;
        self.masked_secrets = entries;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    Working,
    Blocked,
    Waiting,
    Done,
}

impl AgentState {
    fn rank(self) -> u8 {
        match self {
            AgentState::Working => 0,
            AgentState::Blocked => 1,
            AgentState::Waiting => 2,
            AgentState::Done => 3,
        }
    }

    fn label(self) -> &'static str {
        match self {
            AgentState::Working => "working",
            AgentState::Blocked => "blocked",
            AgentState::Waiting => "waiting",
            AgentState::Done => "done",
        }
    }
}

/// Sessão de outro agente (só `Max`, e só se `Options::other_agents` for `Some`).
#[derive(Debug, Clone)]
pub struct AgentSession {
    pub terminal_id: String,
    pub title: Option<String>,
    pub agent: Option<String>,
    pub state: AgentState,
    pub state_started_at_ms: u64,
    pub output: String,
}

/// Saída do terminal do agente alvo (só `Max`).
#[derive(Debug, Clone)]
pub struct TerminalInput {
    pub title: String,
    pub output: String,
    /// Padrão 100, máximo 400.
    pub lines: usize,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub allow_git: bool,
    pub allow_project_files: bool,
    pub allow_personal_skills: bool,
    /// Quando `true` (padrão), mascara segredos reconhecidos durante a coleta.
    pub mask_secrets: bool,
    pub exclude_patterns: Vec<String>,
    /// Ids desmarcados na UI.
    pub exclude_ids: HashSet<String>,
    /// Arquivos "Always include" (relativos à raiz).
    pub always_include: Vec<String>,
    /// Arquivos salvos no editor nos últimos 45 min (já filtrados pelo chamador).
    pub editor_saves: Vec<String>,
    /// Entradas recentes de atividade de agentes (já dentro da janela de 45 min).
    pub activity: Vec<String>,
    pub terminal: Option<TerminalInput>,
    pub other_agents: Option<Vec<AgentSession>>,
    /// Relógio injetável (ms) para os "há quanto tempo" dos agentes; 0 = não informado.
    pub now_ms: u64,
    /// 1..=8 (padrão 4).
    pub max_sessions: usize,
    /// 10..=300 (padrão 80).
    pub session_lines: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            allow_git: true,
            allow_project_files: true,
            allow_personal_skills: false,
            mask_secrets: true,
            exclude_patterns: DEFAULT_EXCLUDES.lines().map(str::to_string).collect(),
            exclude_ids: HashSet::new(),
            always_include: Vec::new(),
            editor_saves: Vec::new(),
            activity: Vec::new(),
            terminal: None,
            other_agents: None,
            now_ms: 0,
            max_sessions: 4,
            session_lines: 80,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    /// `None` = modo "Sem projeto".
    pub root: Option<PathBuf>,
    pub workspace_name: String,
    /// Agente alvo (`claude`, `codex`...).
    pub agent: Option<String>,
    pub prompt: String,
    pub level: Level,
    pub options: Options,
}

impl Request {
    pub fn new(prompt: &str, level: Level) -> Self {
        Self {
            root: None,
            workspace_name: String::new(),
            agent: None,
            prompt: prompt.to_string(),
            level,
            options: Options::default(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ContextBlock {
    /// Itens finais, já ajustados ao orçamento e na ordem de prioridade.
    pub items: Vec<Item>,
    /// Chaves de aviso (`note.project_files_off`, `note.no_project`).
    pub notes: Vec<String>,
    pub root: Option<String>,
    pub capabilities: Vec<Capability>,
    /// Caminho da capacidade acionada no prompt, se houver.
    pub invoked_capability: Option<String>,
    /// Quantos segredos foram mascarados ao montar o contexto.
    pub secrets_masked: usize,
    /// Nível efetivamente usado (pode ser rebaixado para `Basic`).
    pub level: Option<Level>,
    /// Arquivos `.promptlensignore` / `.ignore` detectados na raiz do repositório.
    pub ignore_files: IgnoreFilesInfo,
    /// Arquivos descobertos no repositório (não sensíveis e não excluídos), para o seletor de fixação.
    pub files: Vec<String>,
}

impl ContextBlock {
    /// `<project_context>…</project_context>` (vazio se não há itens).
    pub fn to_xml(&self) -> String {
        format_project_context(&self.items)
    }
}

// ---------------------------------------------------------------------------
// Índice incremental de trigramas (validado por mtime/len, limite de 32 MB)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
    is_symlink: bool,
}

fn file_stamp_from_meta(meta: &std::fs::Metadata) -> FileStamp {
    FileStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
        is_symlink: meta.file_type().is_symlink(),
    }
}

fn file_stamp(full: &Path) -> Option<FileStamp> {
    std::fs::symlink_metadata(full)
        .ok()
        .map(|m| file_stamp_from_meta(&m))
}

// ---------------------------------------------------------------------------
// Cache de conteúdo e redação por workspace (validado por FileStamp, 32 MB)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct RedactedContent {
    text: Arc<str>,
    count: usize,
    entries: Arc<[RedactionEntry]>,
}

struct ContentEntry {
    stamp: FileStamp,
    raw: Arc<str>,
    redacted: Option<RedactedContent>,
    approx_bytes: usize,
    seq: u64,
}

struct ContentCache {
    max_bytes: usize,
    next_seq: u64,
    approx_bytes: usize,
    entries: HashMap<String, ContentEntry>,
    order: BTreeMap<u64, String>,
    #[cfg(test)]
    hits: usize,
}

impl Default for ContentCache {
    fn default() -> Self {
        Self::with_max_bytes(MAX_CONTENT_CACHE_BYTES)
    }
}

fn estimate_redacted_bytes(redacted: &RedactedContent) -> usize {
    let entries_bytes: usize = redacted
        .entries
        .iter()
        .map(|e| e.label.len() + e.placeholder.len() + std::mem::size_of::<RedactionEntry>())
        .sum();
    redacted.text.len() + entries_bytes + 32
}

impl ContentCache {
    fn with_max_bytes(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            next_seq: 0,
            approx_bytes: 0,
            entries: HashMap::new(),
            order: BTreeMap::new(),
            #[cfg(test)]
            hits: 0,
        }
    }

    fn alloc_seq(&mut self) -> u64 {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        seq
    }

    fn touch(&mut self, path: &str) {
        let Some(old_seq) = self.entries.get(path).map(|e| e.seq) else {
            return;
        };
        let new_seq = self.alloc_seq();
        if let Some(key) = self.order.remove(&old_seq) {
            self.order.insert(new_seq, key);
        }
        if let Some(entry) = self.entries.get_mut(path) {
            entry.seq = new_seq;
        }
    }

    fn remove_path(&mut self, path: &str) {
        let Some(entry) = self.entries.remove(path) else {
            return;
        };
        self.order.remove(&entry.seq);
        self.approx_bytes = self.approx_bytes.saturating_sub(entry.approx_bytes);
    }

    fn evict_to_fit(&mut self, needed: usize) {
        while self.approx_bytes.saturating_add(needed) > self.max_bytes {
            let Some((_, oldest_path)) = self.order.pop_first() else {
                break;
            };
            if let Some(old) = self.entries.remove(&oldest_path) {
                self.approx_bytes = self.approx_bytes.saturating_sub(old.approx_bytes);
            }
        }
    }

    fn get_raw(&mut self, path: &str, stamp: FileStamp) -> Option<Arc<str>> {
        if stamp.is_symlink {
            self.remove_path(path);
            return None;
        }
        let matches = self.entries.get(path).is_some_and(|e| e.stamp == stamp);
        if matches {
            self.touch(path);
            #[cfg(test)]
            {
                self.hits += 1;
            }
            self.entries.get(path).map(|e| Arc::clone(&e.raw))
        } else {
            self.remove_path(path);
            None
        }
    }

    fn get_redacted(&mut self, path: &str, stamp: FileStamp) -> Option<RedactedContent> {
        if stamp.is_symlink {
            self.remove_path(path);
            return None;
        }
        let matches = self.entries.get(path).is_some_and(|e| e.stamp == stamp);
        if matches {
            let red = self.entries.get(path).and_then(|e| e.redacted.clone());
            if red.is_some() {
                self.touch(path);
                #[cfg(test)]
                {
                    self.hits += 1;
                }
            }
            red
        } else {
            self.remove_path(path);
            None
        }
    }

    fn insert_raw(&mut self, path: String, stamp: FileStamp, raw: Arc<str>) -> bool {
        if stamp.is_symlink {
            self.remove_path(&path);
            return false;
        }
        if self.entries.get(&path).is_some_and(|e| e.stamp == stamp) {
            return true;
        }
        self.remove_path(&path);
        let est_bytes = path.len() + raw.len() + 64;
        if est_bytes > self.max_bytes {
            return false;
        }
        self.evict_to_fit(est_bytes);
        let seq = self.alloc_seq();
        self.approx_bytes += est_bytes;
        self.order.insert(seq, path.clone());
        self.entries.insert(
            path,
            ContentEntry {
                stamp,
                raw,
                redacted: None,
                approx_bytes: est_bytes,
                seq,
            },
        );
        true
    }

    fn upsert_redacted(
        &mut self,
        path: String,
        stamp: FileStamp,
        raw: Arc<str>,
        redacted: RedactedContent,
    ) -> bool {
        if stamp.is_symlink {
            self.remove_path(&path);
            return false;
        }
        let red_bytes = estimate_redacted_bytes(&redacted);
        if let Some(existing) = self.entries.get(&path)
            && existing.stamp == stamp
        {
            if existing.redacted.is_some() {
                return true;
            }
            let total_entry_bytes = existing.approx_bytes.saturating_add(red_bytes);
            if total_entry_bytes > self.max_bytes {
                return false;
            }
            let old_seq = existing.seq;
            self.order.remove(&old_seq);
            self.evict_to_fit(red_bytes);
            let new_seq = self.alloc_seq();
            if let Some(entry) = self.entries.get_mut(&path) {
                entry.redacted = Some(redacted);
                entry.approx_bytes = total_entry_bytes;
                entry.seq = new_seq;
                self.approx_bytes += red_bytes;
                self.order.insert(new_seq, path);
                return true;
            }
            return false;
        }

        self.remove_path(&path);
        let est_bytes = path.len() + raw.len() + red_bytes + 64;
        if est_bytes > self.max_bytes {
            return false;
        }
        self.evict_to_fit(est_bytes);
        let seq = self.alloc_seq();
        self.approx_bytes += est_bytes;
        self.order.insert(seq, path.clone());
        self.entries.insert(
            path,
            ContentEntry {
                stamp,
                raw,
                redacted: Some(redacted),
                approx_bytes: est_bytes,
                seq,
            },
        );
        true
    }
}

struct DocEntry {
    path: String,
    stamp: FileStamp,
    trigrams: Vec<u64>,
    approx_bytes: usize,
}

#[derive(Default)]
struct FastU64Hasher(u64);

impl std::hash::Hasher for FastU64Hasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ (b as u64)).wrapping_mul(0x517cc1b727220a95);
        }
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0 ^ i).wrapping_mul(0x517cc1b727220a95);
    }
}

type FastU64BuildHasher = std::hash::BuildHasherDefault<FastU64Hasher>;

#[derive(Default)]
struct TrigramIndex {
    next_id: u32,
    path_to_id: HashMap<String, u32>,
    docs: HashMap<u32, DocEntry>,
    postings: HashMap<u64, Vec<u32>, FastU64BuildHasher>,
    approx_bytes: usize,
    last_git_fingerprint: Option<git::GitStateFingerprint>,
    last_dirty_paths: HashSet<String>,
}

fn pack_trigram(a: char, b: char, c: char) -> u64 {
    ((a as u64) << 42) | ((b as u64) << 21) | (c as u64)
}

fn extract_trigrams(text: &str) -> Vec<u64> {
    if text.is_ascii() {
        let bytes = text.as_bytes();
        if bytes.len() < 3 {
            return Vec::new();
        }
        let mut set: HashSet<u64, FastU64BuildHasher> = HashSet::with_capacity_and_hasher(
            (bytes.len() / 4).clamp(64, 4096),
            FastU64BuildHasher::default(),
        );
        let mut a = bytes[0].to_ascii_lowercase() as u64;
        let mut b = bytes[1].to_ascii_lowercase() as u64;
        for &raw in &bytes[2..] {
            let c = raw.to_ascii_lowercase() as u64;
            set.insert((a << 42) | (b << 21) | c);
            a = b;
            b = c;
        }
        return set.into_iter().collect();
    }
    let mut set: HashSet<u64, FastU64BuildHasher> =
        HashSet::with_capacity_and_hasher(256, FastU64BuildHasher::default());
    let mut prev2: Option<char> = None;
    let mut prev1: Option<char> = None;
    for ch in text.chars() {
        for lc in ch.to_lowercase() {
            if let (Some(a), Some(b)) = (prev2, prev1) {
                set.insert(pack_trigram(a, b, lc));
            }
            prev2 = prev1;
            prev1 = Some(lc);
        }
    }
    set.into_iter().collect()
}

impl TrigramIndex {
    fn remove_path(&mut self, path: &str) {
        let Some(id) = self.path_to_id.remove(path) else {
            return;
        };
        let Some(entry) = self.docs.remove(&id) else {
            return;
        };
        self.approx_bytes = self.approx_bytes.saturating_sub(entry.approx_bytes);
        for tri in entry.trigrams {
            if let Some(list) = self.postings.get_mut(&tri) {
                if let Ok(pos) = list.binary_search(&id) {
                    list.remove(pos);
                }
                if list.is_empty() {
                    self.postings.remove(&tri);
                }
            }
        }
    }

    fn upsert_trigrams(&mut self, path: String, stamp: FileStamp, trigrams: Vec<u64>) -> bool {
        self.remove_path(&path);
        let est_bytes = path.len() + trigrams.len() * 16 + 64;
        if self.approx_bytes + est_bytes > MAX_TRIGRAM_INDEX_BYTES {
            return false;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        for &tri in &trigrams {
            self.postings.entry(tri).or_default().push(id);
        }
        self.approx_bytes += est_bytes;
        self.path_to_id.insert(path.clone(), id);
        self.docs.insert(
            id,
            DocEntry {
                path,
                stamp,
                trigrams,
                approx_bytes: est_bytes,
            },
        );
        true
    }

    fn query_candidates(&self, needle: &str) -> Vec<String> {
        let tris = extract_trigrams(needle);
        if tris.is_empty() {
            return Vec::new();
        }
        let mut lists: Vec<&[u32]> = Vec::with_capacity(tris.len());
        for tri in &tris {
            let Some(list) = self.postings.get(tri) else {
                return Vec::new();
            };
            lists.push(list.as_slice());
        }
        lists.sort_by_key(|l| l.len());
        let mut acc: Vec<u32> = lists[0].to_vec();
        for list in &lists[1..] {
            acc.retain(|id| list.binary_search(id).is_ok());
            if acc.is_empty() {
                return Vec::new();
            }
        }
        acc.into_iter()
            .filter_map(|id| self.docs.get(&id).map(|d| d.path.clone()))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Motor
// ---------------------------------------------------------------------------

struct Static {
    is_git: bool,
    excludes: Excludes,
    ignore_files: IgnoreFilesInfo,
    real_root: Option<PathBuf>,
    files: Vec<String>,
    known: Vec<String>,
    extras: Vec<Item>,
    rules: Vec<Item>,
    specs: Vec<Item>,
    scoped: Vec<ScopedRule>,
    readme: Option<Item>,
    stack: Option<Item>,
    catalog: Option<Item>,
    tree: Option<Item>,
    capabilities: Vec<Capability>,
    masked: usize,
}

type IgnoreStamps = Vec<Option<FileStamp>>;
type CacheKey = (PathBuf, bool, bool, String, IgnoreStamps);

fn ignore_file_stamps(root: &Path) -> IgnoreStamps {
    files::IGNORE_FILES
        .iter()
        .map(|name| file_stamp(&root.join(name)))
        .collect()
}
struct PersonalCapabilities {
    capabilities: Vec<Capability>,
    masked: usize,
}

type PersonalCacheKey = (PathBuf, bool);
type PersonalCache = HashMap<PersonalCacheKey, (Instant, Arc<PersonalCapabilities>)>;
type TrigramCache = HashMap<PathBuf, (Instant, Arc<RwLock<TrigramIndex>>)>;
type ContentCacheMap = HashMap<PathBuf, (Instant, Arc<Mutex<ContentCache>>)>;
type ReaderCacheMap = HashMap<(PathBuf, Option<PathBuf>), (Instant, Arc<files::Reader>)>;

#[cfg(test)]
#[derive(Default)]
struct RelevantStats {
    disk_reads: AtomicUsize,
    redactions: AtomicUsize,
    stat_calls: AtomicUsize,
}

struct GitSyncHint {
    fingerprint: git::GitStateFingerprint,
    dirty_paths: HashSet<String>,
    untracked_dir_prefixes: Vec<String>,
}

struct RelevantCaches {
    index: Arc<RwLock<TrigramIndex>>,
    contents: Arc<Mutex<ContentCache>>,
    reader: Arc<files::Reader>,
    #[cfg(test)]
    stats: Arc<RelevantStats>,
}

/// Mantém o cache das partes estáticas, habilidades pessoais, o índice incremental de trigramas,
/// o cache limitado de conteúdo/redação e os leitores confinados por raiz.
#[derive(Default)]
pub struct ContextEngine {
    cache: Mutex<HashMap<CacheKey, (Instant, Arc<Static>)>>,
    personal_cache: Mutex<PersonalCache>,
    trigrams: Mutex<TrigramCache>,
    contents: Mutex<ContentCacheMap>,
    readers: Mutex<ReaderCacheMap>,
    #[cfg(test)]
    stats: Arc<RelevantStats>,
}

fn split_lines(s: &str, n: usize) -> String {
    let all: Vec<&str> = s
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .collect();
    all[all.len().saturating_sub(n)..].join("\n")
}

fn since(ms: u64) -> String {
    let secs = ms / 1000;
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

impl ContextEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Descarta o cache e o índice incremental (use ao detectar mudança grande no projeto).
    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.personal_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.trigrams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.contents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.readers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Remove entradas expiradas do cache estático e do índice incremental de trigramas
    /// (útil quando o app fica ocioso na bandeja sem janelas abertas).
    pub fn prune_expired(&self) -> usize {
        self.prune_older_than(STATIC_KEEP)
    }

    /// Remove entradas cujo timestamp atingiu ou excedeu `max_age` e devolve quantas foram removidas.
    pub fn prune_older_than(&self, max_age: Duration) -> usize {
        let mut removed = 0;
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            let before = cache.len();
            cache.retain(|_, (at, _)| at.elapsed() < max_age);
            removed += before - cache.len();
        }
        {
            let mut map = self.trigrams.lock().unwrap_or_else(|e| e.into_inner());
            let before = map.len();
            map.retain(|_, (at, _)| at.elapsed() < max_age);
            removed += before - map.len();
        }
        removed
    }

    /// Coleta o contexto de forma bloqueante. Respeita `cancel` em toda etapa
    /// (walk, git e leitura de arquivos) e devolve `Err(Cancelled)`.
    pub fn gather(
        &self,
        req: &Request,
        cancel: &CancellationToken,
    ) -> Result<ContextBlock, Cancelled> {
        cancel.check()?;
        self.gather_inner(req, cancel)
    }

    /// Versão assíncrona: o trabalho roda numa thread dedicada e o future acorda
    /// ao terminar (não exige runtime; funciona com qualquer executor).
    pub fn gather_async(self: &Arc<Self>, req: Request, cancel: CancellationToken) -> GatherFuture {
        let slot = Arc::new(Mutex::new(Slot {
            result: None,
            waker: None,
        }));
        let engine = Arc::clone(self);
        let shared = Arc::clone(&slot);
        std::thread::spawn(move || {
            let result = engine.gather(&req, &cancel);
            let waker = {
                let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
                s.result = Some(result);
                s.waker.take()
            };
            if let Some(w) = waker {
                w.wake();
            }
        });
        GatherFuture { slot }
    }

    fn get_cached_static(&self, key: &CacheKey) -> Option<Arc<Static>> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|_, (at, _)| at.elapsed() < STATIC_KEEP);
        cache
            .get(key)
            .filter(|(at, _)| at.elapsed() < STATIC_TTL)
            .map(|(_, st)| Arc::clone(st))
    }

    fn insert_cached_static(&self, key: CacheKey, st: Arc<Static>) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (Instant::now(), st));
    }

    fn personal_capabilities(
        &self,
        home: &Path,
        mask_secrets: bool,
        cancel: &CancellationToken,
    ) -> Result<Arc<PersonalCapabilities>, Cancelled> {
        self.personal_capabilities_at(home, mask_secrets, Instant::now(), cancel)
    }

    fn personal_capabilities_at(
        &self,
        home: &Path,
        mask_secrets: bool,
        now: Instant,
        cancel: &CancellationToken,
    ) -> Result<Arc<PersonalCapabilities>, Cancelled> {
        let key: PersonalCacheKey = (home.to_path_buf(), mask_secrets);
        {
            let mut cache = self
                .personal_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            cache.retain(|_, (at, _)| now.saturating_duration_since(*at) < STATIC_KEEP);
            if let Some((at, entry)) = cache.get(&key)
                && now.saturating_duration_since(*at) < STATIC_TTL
            {
                return Ok(Arc::clone(entry));
            }
        }
        let files = ecosystem::personal_files(home, cancel)?;
        let (capabilities, masked) =
            ecosystem::discover_capabilities_with_mask(home, &files, true, mask_secrets, cancel)?;
        let entry = Arc::new(PersonalCapabilities {
            capabilities,
            masked,
        });
        self.personal_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (now, Arc::clone(&entry)));
        Ok(entry)
    }

    fn trigram_index(&self, root: &Path) -> Arc<RwLock<TrigramIndex>> {
        let mut map = self.trigrams.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (at, _)| at.elapsed() < STATIC_KEEP);
        let entry = map.entry(root.to_path_buf()).or_insert_with(|| {
            (
                Instant::now(),
                Arc::new(RwLock::new(TrigramIndex::default())),
            )
        });
        entry.0 = Instant::now();
        Arc::clone(&entry.1)
    }

    fn reader_for(&self, root: &Path, real_root: &Option<PathBuf>) -> Arc<files::Reader> {
        let mut map = self.readers.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (at, _)| at.elapsed() < STATIC_KEEP);
        let key = (root.to_path_buf(), real_root.clone());
        let entry = map.entry(key).or_insert_with(|| {
            (
                Instant::now(),
                Arc::new(files::Reader::with_real_root(root, real_root.clone())),
            )
        });
        entry.0 = Instant::now();
        Arc::clone(&entry.1)
    }

    fn content_cache(&self, root: &Path) -> Arc<Mutex<ContentCache>> {
        let mut map = self.contents.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (at, _)| at.elapsed() < STATIC_KEEP);
        let entry = map.entry(root.to_path_buf()).or_insert_with(|| {
            (
                Instant::now(),
                Arc::new(Mutex::new(ContentCache::default())),
            )
        });
        entry.0 = Instant::now();
        Arc::clone(&entry.1)
    }

    fn gather_inner(
        &self,
        req: &Request,
        cancel: &CancellationToken,
    ) -> Result<ContextBlock, Cancelled> {
        let opts = &req.options;
        let mut level = req.level;
        if level == Level::Off {
            return Ok(ContextBlock {
                level: Some(Level::Off),
                ..Default::default()
            });
        }
        let mut notes: Vec<String> = Vec::new();
        if !opts.allow_project_files && level.at_least(Level::PROJECT_FILES) {
            level = Level::Basic;
            notes.push("note.project_files_off".to_string());
        }
        let mut masked = 0usize;
        let mut items: Vec<Item> = Vec::new();
        let mut capabilities: Vec<Capability> = Vec::new();
        let mut invoked_capability = None;

        let root = req.root.as_deref();
        let name = if req.workspace_name.is_empty() {
            root.and_then(|r| r.file_name())
                .map(|n| n.to_string_lossy().to_string())
        } else {
            Some(req.workspace_name.clone())
        };

        // ---- Básico: workspace/branch, agente alvo e skill pessoal invocada.
        let mut st: Option<Arc<Static>> = None;
        let mut prefetched_git: Option<PrefetchedGit> = None;
        let mut is_git = false;
        let mut branch: Option<String> = None;
        match root {
            None => {
                notes.push("note.no_project".to_string());
                let label = name.clone().unwrap_or_else(|| "Sem projeto".to_string());
                items.push(Item::new(
                    "workspace",
                    "workspace",
                    "Workspace",
                    format!("{label} (no project folder)"),
                ));
            }
            Some(root) => {
                if level.at_least(Level::PROJECT_FILES) {
                    let key = static_cache_key(root, opts);
                    if let Some(cached) = self.get_cached_static(&key) {
                        is_git = cached.is_git;
                        st = Some(cached);
                    } else {
                        let (real_root, ignore_files, excludes) =
                            prepare_static_excludes(root, opts);
                        let may_be_git = opts.allow_git && git::has_git_marker(root);
                        let (inferred_git, git_listed) =
                            if may_be_git && level.at_least(Level::GIT_CHANGES) {
                                // Onda única a frio (Deep/Max): ls-files, status, log e diff combinado em paralelo.
                                let (files_res, status_res, log_res, diff_res) =
                                    std::thread::scope(|s| {
                                        let h_files = s.spawn(|| git::git_files(root, cancel));
                                        let h_status =
                                            s.spawn(|| git::git_status(root, &excludes, cancel));
                                        let h_log = s.spawn(|| git::git_log(root, cancel));
                                        let h_diff =
                                            s.spawn(|| git::run_combined_diff(root, &[], cancel));
                                        (
                                            h_files.join().unwrap_or(Err(Cancelled)),
                                            h_status.join().unwrap_or(Err(Cancelled)),
                                            h_log.join().unwrap_or(Err(Cancelled)),
                                            h_diff.join().unwrap_or(Err(Cancelled)),
                                        )
                                    });
                                let git_listed = files_res?;
                                let status = status_res?;
                                let log = log_res?;
                                let raw_diff = diff_res?;
                                let inferred = git_listed.is_some() || status.is_some();
                                prefetched_git = Some(PrefetchedGit {
                                    status,
                                    log,
                                    raw_diff,
                                });
                                (inferred, git_listed)
                            } else if may_be_git {
                                let git_listed = git::git_files(root, cancel)?;
                                let inferred = git_listed.is_some();
                                (inferred, git_listed)
                            } else {
                                (false, None)
                            };
                        let built = Arc::new(finish_build_static(
                            root,
                            opts,
                            inferred_git,
                            git_listed,
                            real_root,
                            ignore_files,
                            excludes,
                            cancel,
                        )?);
                        self.insert_cached_static(key, Arc::clone(&built));
                        is_git = inferred_git;
                        st = Some(built);
                    }
                } else if opts.allow_git {
                    is_git = git::is_git_repo(root, cancel)?;
                }
                if is_git && opts.allow_git {
                    branch = git::current_branch(root, cancel)?;
                }
                let label = name.clone().unwrap_or_default();
                let content = match &branch {
                    Some(b) => format!("{label} (branch {b})"),
                    None => label,
                };
                items.push(Item::new("workspace", "workspace", "Workspace", content));
            }
        }
        if let Some(agent) = req.agent.as_deref().filter(|a| !a.is_empty()) {
            items.push(Item::new(
                "agent",
                "agent",
                "Target agent",
                agent.to_string(),
            ));
        }

        let personal_caps = if opts.allow_personal_skills {
            match ecosystem::home_dir() {
                Some(home) => {
                    let cached = self.personal_capabilities(&home, opts.mask_secrets, cancel)?;
                    masked += cached.masked;
                    Some((home, cached))
                }
                None => None,
            }
        } else {
            None
        };

        if let Some(st) = &st {
            capabilities = st.capabilities.clone();
        }
        if let Some((_, cached)) = &personal_caps {
            let known: HashSet<String> = capabilities
                .iter()
                .map(|c| format!("{}:{}", c.kind.as_str(), c.name.to_lowercase()))
                .collect();
            capabilities.extend(
                cached
                    .capabilities
                    .iter()
                    .filter(|c| {
                        !known.contains(&format!("{}:{}", c.kind.as_str(), c.name.to_lowercase()))
                    })
                    .cloned(),
            );
        }
        if let Some(cap_) = ecosystem::find_invoked(&req.prompt, &capabilities) {
            let base = if cap_.personal {
                personal_caps.as_ref().map(|(h, _)| h.clone())
            } else {
                root.map(Path::to_path_buf)
            };
            if let Some(base) = base
                && let Some((item, m)) =
                    ecosystem::read_capability_body_with_mask(&base, cap_, opts.mask_secrets)
            {
                masked += m;
                invoked_capability = Some(cap_.path.clone());
                items.push(item);
            }
        }
        cancel.check()?;

        // ---- Standard: regras, specs, README, catálogo, stack e árvore.
        if let (Some(root), Some(st)) = (root, &st) {
            masked += st.masked;
            items.extend(st.extras.iter().cloned());
            items.extend(st.rules.iter().cloned());
            items.extend(st.specs.iter().cloned());
            items.extend(st.readme.clone());
            items.extend(st.catalog.clone());
            items.extend(st.stack.clone());
            if !opts.exclude_ids.contains("tree") {
                items.extend(st.tree.clone());
            }

            // ---- Deep: branch specs, git, arquivos relevantes, regras por escopo, saves, atividade.
            if level.at_least(Level::GIT_CHANGES) {
                let excludes = &st.excludes;
                if let Some(b) = &branch {
                    let (specs, m) = ecosystem::find_branch_specs_with_mask(
                        root,
                        b,
                        &st.known,
                        4,
                        opts.mask_secrets,
                    );
                    masked += m;
                    items.extend(specs);
                }
                let mut changed: HashSet<String> = HashSet::new();
                let mut git_sync_base: Option<(git::GitStateFingerprint, HashSet<String>)> = None;
                if is_git && opts.allow_git {
                    let (status, log, raw_diff) = match prefetched_git.take() {
                        Some(pg) => (pg.status, pg.log, pg.raw_diff),
                        None => {
                            // Onda única a quente (cache de Static): status, log e diff combinado em paralelo.
                            let (status_res, log_res, diff_res) = std::thread::scope(|s| {
                                let h_status = s.spawn(|| git::git_status(root, excludes, cancel));
                                let h_log = s.spawn(|| git::git_log(root, cancel));
                                let h_diff = s.spawn(|| git::run_combined_diff(root, &[], cancel));
                                (
                                    h_status.join().unwrap_or(Err(Cancelled)),
                                    h_log.join().unwrap_or(Err(Cancelled)),
                                    h_diff.join().unwrap_or(Err(Cancelled)),
                                )
                            });
                            (status_res?, log_res?, diff_res?)
                        }
                    };
                    let diff = git::finalize_combined_diff(
                        root,
                        raw_diff,
                        status.as_ref(),
                        level.diff_chars(),
                        excludes,
                        opts.mask_secrets,
                        cancel,
                    )?;

                    if let Some(status) = status {
                        changed.extend(status.changed.iter().cloned());
                        if let Some(fp) = git::GitStateFingerprint::capture(root) {
                            let mut dirty_paths = status.changed;
                            dirty_paths.extend(status.tracked_changed);
                            git_sync_base = Some((fp, dirty_paths));
                        }
                        let (text, m, entries) = if opts.mask_secrets {
                            let r = redact_secrets_with_entries(&status.text);
                            (r.text, r.count, r.entries)
                        } else {
                            (status.text, 0, Vec::new())
                        };
                        masked += m;
                        items.push(
                            Item::new("git:status", "git", "git:status", text)
                                .with_redactions(m, entries),
                        );
                    }
                    if let Some(log) = log {
                        let (text, m, entries) = if opts.mask_secrets {
                            let r = redact_secrets_with_entries(&log);
                            (r.text, r.count, r.entries)
                        } else {
                            (log, 0, Vec::new())
                        };
                        masked += m;
                        items.push(
                            Item::new("git:log", "git", "git:log", text)
                                .with_redactions(m, entries),
                        );
                    }
                    if let Some(diff) = diff {
                        masked += diff.masked;
                        items.push(
                            Item::new("git:diff", "git", "git:diff", diff.text)
                                .with_redactions(diff.masked, diff.entries),
                        );
                    }
                }
                if !opts.editor_saves.is_empty() {
                    let saved: Vec<&String> = opts
                        .editor_saves
                        .iter()
                        .filter(|p| !files::is_sensitive(p) && excludes.allows(p))
                        .take(20)
                        .collect();
                    if !saved.is_empty() {
                        changed.extend(saved.iter().map(|p| p.to_string()));
                        if let Some((_, dirty_paths)) = &mut git_sync_base {
                            dirty_paths.extend(saved.iter().map(|p| p.to_string()));
                        }
                        let body: Vec<String> = saved.iter().map(|p| format!("- {p}")).collect();
                        items.push(Item::new(
                            "saved",
                            "saved",
                            "Recently saved files",
                            body.join("\n"),
                        ));
                    }
                }
                if !opts.activity.is_empty() {
                    let start = opts.activity.len().saturating_sub(60);
                    let mut act_masked = 0usize;
                    let mut act_entries = Vec::new();
                    let rows: Vec<String> = opts.activity[start..]
                        .iter()
                        .map(|a| {
                            let t = if opts.mask_secrets {
                                let r = redact_secrets_with_entries(a);
                                act_masked += r.count;
                                act_entries.extend(r.entries);
                                r.text
                            } else {
                                a.clone()
                            };
                            format!("- {}", t.chars().take(160).collect::<String>())
                        })
                        .collect();
                    masked += act_masked;
                    items.push(
                        Item::new(
                            "activity",
                            "activity",
                            "Recent agent activity",
                            rows.join("\n"),
                        )
                        .with_redactions(act_masked, act_entries),
                    );
                }

                let caches = RelevantCaches {
                    index: self.trigram_index(root),
                    contents: self.content_cache(root),
                    reader: self.reader_for(root, &st.real_root),
                    #[cfg(test)]
                    stats: Arc::clone(&self.stats),
                };
                let git_sync = git_sync_base.map(|(fingerprint, dirty_paths)| {
                    let untracked_dir_prefixes = dirty_paths
                        .iter()
                        .filter(|p| p.ends_with('/'))
                        .cloned()
                        .collect();
                    GitSyncHint {
                        fingerprint,
                        dirty_paths,
                        untracked_dir_prefixes,
                    }
                });
                let (picked, m) = relevant_files(
                    root,
                    st,
                    &caches,
                    req,
                    level,
                    &changed,
                    git_sync.as_ref(),
                    cancel,
                )?;
                masked += m;
                let picked_paths: Vec<String> = picked
                    .iter()
                    .filter_map(|i| i.id.strip_prefix("file:").map(str::to_string))
                    .collect();
                items.extend(picked);
                let mut scope_paths = picked_paths;
                scope_paths.extend(changed.iter().cloned());
                for rule in instructions::match_scoped_rules(&st.scoped, &scope_paths) {
                    items.push(
                        Item::new(
                            &format!("rules:{}", rule.path),
                            "rules",
                            &rule.path,
                            rule.content.clone(),
                        )
                        .with_note("path-scoped rule")
                        .with_redactions(rule.secrets_masked, rule.masked_secrets.clone()),
                    );
                }

                // ---- Max: terminal e outros agentes.
                if level == Level::Max {
                    masked += max_extras(opts, &mut items);
                }
            }
        }

        items.retain(|i| !opts.exclude_ids.contains(&i.id));
        let items = fit_budget(items, level.budget());
        let (ignore_files, discovered_files) = match &st {
            Some(s) => (s.ignore_files.clone(), s.files.clone()),
            None => (IgnoreFilesInfo::default(), Vec::new()),
        };
        Ok(ContextBlock {
            items,
            notes,
            root: root.map(|r| r.display().to_string()),
            capabilities,
            invoked_capability,
            secrets_masked: masked,
            level: Some(level),
            ignore_files,
            files: discovered_files,
        })
    }
}

/// Itens do nível `Max`: terminal do agente alvo, resumo e sessões de outros agentes.
fn max_extras(opts: &Options, items: &mut Vec<Item>) -> usize {
    let mut masked = 0usize;
    if let Some(t) = &opts.terminal {
        let lines = if t.lines == 0 { 100 } else { t.lines.min(400) };
        let joined = split_lines(&t.output, lines);
        if !joined.is_empty() {
            let (text, m, entries) = if opts.mask_secrets {
                let r = redact_secrets_with_entries(&joined);
                (r.text, r.count, r.entries)
            } else {
                (joined, 0, Vec::new())
            };
            masked += m;
            items.push(
                Item::new(
                    "terminal",
                    "terminal",
                    &format!("Recent output: {}", t.title),
                    text,
                )
                .with_redactions(m, entries),
            );
        }
    }
    if let Some(agents) = &opts.other_agents {
        let mut sorted: Vec<&AgentSession> = agents.iter().collect();
        sorted.sort_by(|a, b| {
            a.state
                .rank()
                .cmp(&b.state.rank())
                .then(b.state_started_at_ms.cmp(&a.state_started_at_ms))
        });
        sorted.truncate(opts.max_sessions.clamp(1, 8));
        if !sorted.is_empty() {
            let summary: Vec<String> = sorted
                .iter()
                .map(|a| {
                    format!(
                        "- {} · {} · {} for {}",
                        a.agent.as_deref().unwrap_or("agent"),
                        a.title.as_deref().unwrap_or(&a.terminal_id),
                        a.state.label(),
                        since(opts.now_ms.saturating_sub(a.state_started_at_ms))
                    )
                })
                .collect();
            items.push(Item::new(
                "agents",
                "agents",
                "Other agents",
                summary.join("\n"),
            ));
        }
        let lines = opts.session_lines.clamp(10, 300);
        let max_chars = if lines <= 80 {
            2500
        } else {
            8000.min(lines * 32)
        };
        for a in sorted {
            // Mascarar ANTES de fatiar as últimas linhas.
            let (masked_all, m, entries) = if opts.mask_secrets {
                let r = redact_secrets_with_entries(&a.output);
                (r.text, r.count, r.entries)
            } else {
                (a.output.clone(), 0, Vec::new())
            };
            masked += m;
            let tail = split_lines(&masked_all, lines);
            let tail = if tail.chars().count() > max_chars {
                let skip = tail.chars().count() - max_chars;
                format!("…\n{}", tail.chars().skip(skip).collect::<String>())
            } else {
                tail
            };
            if !tail.is_empty() {
                items.push(
                    Item::new(
                        &format!("session:{}", a.terminal_id),
                        "session",
                        &format!("Session: {}", a.title.as_deref().unwrap_or(&a.terminal_id)),
                        tail,
                    )
                    .with_redactions(m, entries),
                );
            }
        }
    }
    masked
}

struct PrefetchedGit {
    status: Option<git::GitStatus>,
    log: Option<String>,
    raw_diff: git::GitOutput,
}

fn static_cache_key(root: &Path, opts: &Options) -> CacheKey {
    (
        root.to_path_buf(),
        opts.allow_git,
        opts.mask_secrets,
        format!(
            "{}\u{0}{}",
            opts.exclude_patterns.join("\n"),
            opts.always_include.join("\n")
        ),
        ignore_file_stamps(root),
    )
}

fn prepare_static_excludes(
    root: &Path,
    opts: &Options,
) -> (Option<PathBuf>, IgnoreFilesInfo, Excludes) {
    let real_root = std::fs::canonicalize(root).ok();
    let reader = files::Reader::with_real_root(root, real_root.clone());
    let (ignore_patterns, ignore_files) = files::read_ignore_files(&reader);
    let mut merged_excludes =
        Vec::with_capacity(opts.exclude_patterns.len() + ignore_patterns.len());
    merged_excludes.extend(opts.exclude_patterns.iter().cloned());
    merged_excludes.extend(ignore_patterns);
    let excludes = Excludes::compile(&merged_excludes);
    (real_root, ignore_files, excludes)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Recebe os artefatos pré-computados da onda concorrente de git sem refazer leitura de disco"
)]
fn finish_build_static(
    root: &Path,
    opts: &Options,
    is_git: bool,
    git_listed: Option<Vec<String>>,
    real_root: Option<PathBuf>,
    ignore_files: IgnoreFilesInfo,
    excludes: Excludes,
    cancel: &CancellationToken,
) -> Result<Static, Cancelled> {
    let listed = match git_listed {
        Some(list) => list,
        None => files::walk_files(root, files::MAX_WALK_FILES, files::MAX_WALK_DEPTH, cancel)?,
    };
    let agent_listed = files::walk_agent_dirs(root, cancel)?;
    let file_list: Vec<String> = listed
        .iter()
        .filter(|f| {
            !files::is_sensitive(f)
                && !files::is_agent_config(f)
                && !files::is_personal_notes(f)
                && excludes.allows(f)
        })
        .cloned()
        .collect();
    let known: Vec<String> = files::dedup_keep_order(listed.iter().cloned().chain(agent_listed))
        .into_iter()
        .filter(|f| !files::is_sensitive(f) && excludes.allows(f))
        .collect();
    cancel.check()?;

    let mcp = ecosystem::discover_mcp_servers(root);
    let rules = instructions::read_project_rules_with_mask(
        root,
        &known,
        &opts.always_include,
        RULES_BUDGET,
        opts.mask_secrets,
        cancel,
    )?;
    let stack = stack::detect_stack_with_mask(root, &known, &mcp, opts.mask_secrets);
    let (capabilities, cap_masked) =
        ecosystem::discover_capabilities_with_mask(root, &known, false, opts.mask_secrets, cancel)?;
    let catalog_text =
        ecosystem::format_capabilities_catalog(&capabilities, ecosystem::CATALOG_MAX_CHARS);
    let catalog = (!catalog_text.is_empty())
        .then(|| Item::new("skills", "skills", "Capabilities catalog", catalog_text));
    let tree = (!file_list.is_empty()).then(|| {
        Item::new(
            "tree",
            "tree",
            "Repository tree",
            files::tree_summary(&file_list, 70),
        )
    });
    let stack_item = stack.text.map(|t| {
        Item::new("stack", "stack", "Stack & commands", t)
            .with_redactions(stack.masked, stack.entries)
    });
    Ok(Static {
        is_git,
        excludes,
        ignore_files,
        real_root,
        files: file_list,
        known,
        extras: rules.extras,
        rules: rules.rules,
        specs: rules.specs,
        scoped: rules.scoped,
        readme: rules.readme,
        stack: stack_item,
        catalog,
        tree,
        capabilities,
        masked: rules.masked + stack.masked + cap_masked,
    })
}

/// Recorta o trecho a partir do texto já mascarado (ou bruto quando `mask_secrets == false`).
/// O chamador garante o invariante de mascarar o arquivo INTEIRO antes de recortar o trecho:
/// uma janela isolada perde o contexto (nome da variável linhas acima, cauda de chave privada
/// sem cabeçalho).
fn snippet_from_text(text: &str, hit_regex: Option<&Regex>, max_chars: usize) -> String {
    let hits: Vec<usize> = hit_regex.map_or_else(Vec::new, |re| {
        text.lines()
            .enumerate()
            .filter(|(_, l)| re.is_match(l))
            .map(|(i, _)| i + 1)
            .take(6)
            .collect()
    });
    files::snippet(text, &hits, max_chars)
}

fn contains_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let n = needle_lower.len();
    if n == 0 {
        return true;
    }
    if haystack.len() < n {
        return false;
    }
    let first = needle_lower[0];
    let last = haystack.len() - n;
    let mut i = 0;
    while i <= last {
        if haystack[i].to_ascii_lowercase() == first {
            let mut k = 1;
            while k < n && haystack[i + k].to_ascii_lowercase() == needle_lower[k] {
                k += 1;
            }
            if k == n {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Arquivos relevantes por palavra-chave (Deep: 6, Max: 10), com índice incremental de
/// trigramas, checagem de metadados sem lock exclusivo, cache LRU de conteúdo/redação
/// validado por `FileStamp` e redação paralela limitada.
#[expect(
    clippy::too_many_arguments,
    reason = "internal helper passing precomputed static state, caches, and optional Git sync hint"
)]
fn relevant_files(
    root: &Path,
    st: &Static,
    caches: &RelevantCaches,
    req: &Request,
    level: Level,
    changed: &HashSet<String>,
    git_sync: Option<&GitSyncHint>,
    cancel: &CancellationToken,
) -> Result<(Vec<Item>, usize), Cancelled> {
    let cap_n = level.relevant_files();
    let keywords = relevance::weighted_keywords(&req.prompt, 12);
    if cap_n == 0 || (keywords.is_empty() && changed.is_empty()) {
        return Ok((Vec::new(), 0));
    }
    // Fora do pool: regras/specs/skills já incluídos e prosa fora de docs/specs.
    let included: HashSet<String> = st
        .rules
        .iter()
        .chain(&st.specs)
        .chain(&st.extras)
        .filter_map(|i| i.id.split_once(':').map(|(_, p)| p.to_string()))
        .chain(st.capabilities.iter().map(|c| c.path.clone()))
        .collect();
    let pool: Vec<String> = st
        .files
        .iter()
        .filter(|f| relevance::is_candidate(f) && !included.contains(*f))
        .cloned()
        .collect();

    let targets = relevance::grep_targets(&keywords);
    let mut per_word: Vec<(relevance::Weighted, HashMap<String, usize>)> = targets
        .iter()
        .map(|t| (t.clone(), HashMap::new()))
        .collect();

    // Textos já carregados nesta coleta (reaproveitados do ContentCache ou lidos do disco).
    let mut read_cache: HashMap<String, Arc<str>> = HashMap::new();
    let pool_pos: HashMap<&str, usize> = pool
        .iter()
        .enumerate()
        .map(|(i, p)| (p.as_str(), i))
        .collect();
    let mut pool_stamps: Vec<Option<FileStamp>> = Vec::new();
    let mut pool_meta: Vec<Option<(FileStamp, std::fs::Metadata)>> = Vec::new();

    if !targets.is_empty() {
        let mut overflow_paths: Vec<String> = Vec::new();
        let mut candidate_set: HashSet<String> = HashSet::new();
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .min(8);

        // 1. Snapshot rápido dos FileStamps conhecidos sob read lock, liberado antes de qualquer I/O.
        let (
            stale,
            known_stamps,
            use_fast_path,
            prev_dirty,
            prev_dirty_prefixes,
            git_state_changed,
        ) = {
            let idx = caches.index.read().unwrap_or_else(|e| e.into_inner());
            let stale: Vec<String> = idx
                .path_to_id
                .keys()
                .filter(|p| !pool_pos.contains_key(p.as_str()))
                .cloned()
                .collect();
            let known: Vec<Option<FileStamp>> = pool
                .iter()
                .map(|path| {
                    idx.path_to_id
                        .get(path)
                        .and_then(|id| idx.docs.get(id))
                        .map(|d| d.stamp)
                })
                .collect();
            let (use_fast_path, prev_dirty, prev_dirty_prefixes, git_state_changed) = match git_sync
            {
                Some(hint) => {
                    let fp_matches = idx.last_git_fingerprint.as_ref() == Some(&hint.fingerprint);
                    let dirty_matches = idx.last_dirty_paths == hint.dirty_paths;
                    let prev_dirty = if fp_matches {
                        idx.last_dirty_paths.clone()
                    } else {
                        HashSet::new()
                    };
                    let prev_prefixes: Vec<String> = prev_dirty
                        .iter()
                        .filter(|p| p.ends_with('/'))
                        .cloned()
                        .collect();
                    (
                        fp_matches,
                        prev_dirty,
                        prev_prefixes,
                        !fp_matches || !dirty_matches,
                    )
                }
                None => {
                    let state_changed =
                        idx.last_git_fingerprint.is_some() || !idx.last_dirty_paths.is_empty();
                    (false, HashSet::new(), Vec::new(), state_changed)
                }
            };
            (
                stale,
                known,
                use_fast_path,
                prev_dirty,
                prev_dirty_prefixes,
                git_state_changed,
            )
        };

        // 2. Verifica `symlink_metadata` fora de qualquer lock.
        // Em repositórios Git a quente com fingerprint estável, faz stat apenas de caminhos
        // sujos (atuais ou da coleta anterior), prefixos de pastas não rastreadas, symlinks ou
        // ainda não indexados; caminhos limpos reaproveitam o `known_stamp`.
        cancel.check()?;
        let mut missing: Vec<String> = Vec::new();
        let mut dirty: Vec<(String, FileStamp, std::fs::Metadata)> = Vec::new();

        if use_fast_path && let Some(hint) = git_sync {
            let has_cur_dirty = !hint.dirty_paths.is_empty();
            let has_prev_dirty = !prev_dirty.is_empty();
            let has_cur_prefixes = !hint.untracked_dir_prefixes.is_empty();
            let has_prev_prefixes = !prev_dirty_prefixes.is_empty();

            let mut to_stat: Vec<usize> = Vec::new();
            for (i, (path, &known_stamp)) in pool.iter().zip(known_stamps.iter()).enumerate() {
                let needs_stat = known_stamp.is_none()
                    || known_stamp.is_some_and(|s| s.is_symlink)
                    || (has_cur_dirty && hint.dirty_paths.contains(path))
                    || (has_prev_dirty && prev_dirty.contains(path))
                    || (has_cur_prefixes
                        && hint
                            .untracked_dir_prefixes
                            .iter()
                            .any(|prefix| path.starts_with(prefix)))
                    || (has_prev_prefixes
                        && prev_dirty_prefixes
                            .iter()
                            .any(|prefix| path.starts_with(prefix)));
                if needs_stat {
                    to_stat.push(i);
                }
            }

            pool_stamps = known_stamps;
            pool_meta = vec![None; pool.len()];

            if !to_stat.is_empty() {
                type IndexedMetaResult = (
                    usize,
                    Option<FileStamp>,
                    Option<(FileStamp, std::fs::Metadata)>,
                    bool,
                    Option<(String, FileStamp, std::fs::Metadata)>,
                );
                let stat_indices =
                    |indices: &[usize]| -> Result<Vec<IndexedMetaResult>, Cancelled> {
                        let mut out = Vec::with_capacity(indices.len());
                        for &i in indices {
                            cancel.check()?;
                            let path = &pool[i];
                            let known_stamp = pool_stamps[i];
                            let full = root.join(path);
                            #[cfg(test)]
                            caches.stats.stat_calls.fetch_add(1, Ordering::Relaxed);
                            let Ok(meta) = std::fs::symlink_metadata(&full) else {
                                out.push((i, None, None, known_stamp.is_some(), None));
                                continue;
                            };
                            let stamp = file_stamp_from_meta(&meta);
                            let unchanged = !stamp.is_symlink && known_stamp == Some(stamp);
                            if !unchanged {
                                out.push((
                                    i,
                                    Some(stamp),
                                    None,
                                    false,
                                    Some((path.clone(), stamp, meta)),
                                ));
                            } else {
                                out.push((i, Some(stamp), Some((stamp, meta)), false, None));
                            }
                        }
                        Ok(out)
                    };

                let batches = if to_stat.len() < 64 || threads < 2 {
                    vec![stat_indices(&to_stat)]
                } else {
                    let chunk_size = to_stat.len().div_ceil(threads);
                    std::thread::scope(|scope| {
                        let handles: Vec<_> = to_stat
                            .chunks(chunk_size)
                            .map(|part| scope.spawn(|| stat_indices(part)))
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().unwrap_or(Err(Cancelled)))
                            .collect()
                    })
                };

                for batch in batches {
                    for (i, stamp, meta_entry, is_missing, dirty_entry) in batch? {
                        pool_stamps[i] = stamp;
                        pool_meta[i] = meta_entry;
                        if is_missing {
                            missing.push(pool[i].clone());
                        }
                        if let Some(d) = dirty_entry {
                            dirty.push(d);
                        }
                    }
                }
            }
        } else {
            type MetaBatch = (
                Vec<Option<FileStamp>>,
                Vec<Option<(FileStamp, std::fs::Metadata)>>,
                Vec<String>,
                Vec<(String, FileStamp, std::fs::Metadata)>,
            );
            let stat_chunk =
                |paths: &[String], known: &[Option<FileStamp>]| -> Result<MetaBatch, Cancelled> {
                    let mut stamps = Vec::with_capacity(paths.len());
                    let mut metas = Vec::with_capacity(paths.len());
                    let mut missing = Vec::new();
                    let mut dirty = Vec::new();
                    for (path, &known_stamp) in paths.iter().zip(known.iter()) {
                        cancel.check()?;
                        let full = root.join(path);
                        #[cfg(test)]
                        caches.stats.stat_calls.fetch_add(1, Ordering::Relaxed);
                        let Ok(meta) = std::fs::symlink_metadata(&full) else {
                            stamps.push(None);
                            metas.push(None);
                            if known_stamp.is_some() {
                                missing.push(path.clone());
                            }
                            continue;
                        };
                        let stamp = file_stamp_from_meta(&meta);
                        stamps.push(Some(stamp));
                        let unchanged = !stamp.is_symlink && known_stamp == Some(stamp);
                        if !unchanged {
                            dirty.push((path.clone(), stamp, meta));
                            metas.push(None);
                        } else {
                            metas.push(Some((stamp, meta)));
                        }
                    }
                    Ok((stamps, metas, missing, dirty))
                };

            let meta_batches = if pool.len() < 64 || threads < 2 {
                vec![stat_chunk(&pool, &known_stamps)]
            } else {
                let chunk_size = pool.len().div_ceil(threads);
                std::thread::scope(|scope| {
                    let handles: Vec<_> = pool
                        .chunks(chunk_size)
                        .zip(known_stamps.chunks(chunk_size))
                        .map(|(p_part, k_part)| scope.spawn(|| stat_chunk(p_part, k_part)))
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or(Err(Cancelled)))
                        .collect()
                })
            };

            pool_stamps.reserve(pool.len());
            pool_meta.reserve(pool.len());
            for batch in meta_batches {
                let (stamps, metas, m, d) = batch?;
                pool_stamps.extend(stamps);
                pool_meta.extend(metas);
                missing.extend(m);
                dirty.extend(d);
            }
        }

        // 3. Lê e extrai trigramas dos arquivos alterados em paralelo fora do lock.
        type IndexedChunk = Vec<(String, FileStamp, Option<(Arc<str>, Vec<u64>)>)>;
        let dirty_batches: Vec<Result<IndexedChunk, Cancelled>> = if dirty.is_empty() {
            Vec::new()
        } else {
            let process_chunk = |chunk: &[(String, FileStamp, std::fs::Metadata)]| -> Result<IndexedChunk, Cancelled> {
                let mut out = Vec::with_capacity(chunk.len());
                for (path, stamp, meta) in chunk {
                    cancel.check()?;
                    #[cfg(test)]
                    caches.stats.disk_reads.fetch_add(1, Ordering::Relaxed);
                    match caches.reader.read_text_with_meta(path, meta, 200_000) {
                        Some(text) => {
                            let tris = extract_trigrams(&text);
                            out.push((
                                path.clone(),
                                *stamp,
                                Some((Arc::<str>::from(text), tris)),
                            ));
                        }
                        None => out.push((path.clone(), *stamp, None)),
                    }
                }
                Ok(out)
            };

            if dirty.len() < 32 || threads < 2 {
                vec![process_chunk(&dirty)]
            } else {
                let chunk_size = dirty.len().div_ceil(threads);
                std::thread::scope(|scope| {
                    let handles: Vec<_> = dirty
                        .chunks(chunk_size)
                        .map(|part| scope.spawn(|| process_chunk(part)))
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or(Err(Cancelled)))
                        .collect()
                })
            }
        };

        // 4. Só adquire write lock em TrigramIndex se houver remoção, atualização ou mudança de estado Git.
        if !stale.is_empty() || !missing.is_empty() || !dirty.is_empty() || git_state_changed {
            let mut decoded: IndexedChunk = Vec::with_capacity(dirty.len());
            for batch in dirty_batches {
                decoded.extend(batch?);
            }
            let mut content_updates: Vec<(String, FileStamp, Option<Arc<str>>)> =
                Vec::with_capacity(decoded.len());
            {
                let mut idx = caches.index.write().unwrap_or_else(|e| e.into_inner());
                for p in &stale {
                    idx.remove_path(p);
                }
                for p in &missing {
                    idx.remove_path(p);
                }
                for (path, stamp, loaded) in decoded {
                    match loaded {
                        Some((text, tris)) => {
                            if !idx.upsert_trigrams(path.clone(), stamp, tris) {
                                overflow_paths.push(path.clone());
                            }
                            content_updates.push((path, stamp, Some(text)));
                        }
                        None => {
                            idx.remove_path(&path);
                            content_updates.push((path, stamp, None));
                        }
                    }
                }
                match git_sync {
                    Some(hint) => {
                        idx.last_git_fingerprint = Some(hint.fingerprint.clone());
                        idx.last_dirty_paths = hint.dirty_paths.clone();
                    }
                    None => {
                        idx.last_git_fingerprint = None;
                        idx.last_dirty_paths.clear();
                    }
                }
            }
            if !stale.is_empty() || !missing.is_empty() || !content_updates.is_empty() {
                let mut cc = caches.contents.lock().unwrap_or_else(|e| e.into_inner());
                for p in &stale {
                    cc.remove_path(p);
                }
                for p in &missing {
                    cc.remove_path(p);
                }
                for (path, stamp, loaded) in content_updates {
                    match loaded {
                        Some(text) => {
                            cc.insert_raw(path.clone(), stamp, Arc::clone(&text));
                            read_cache.insert(path, text);
                        }
                        None => cc.remove_path(&path),
                    }
                }
            }
        }

        {
            let idx = caches.index.read().unwrap_or_else(|e| e.into_inner());
            for t in &targets {
                for cand in idx.query_candidates(&t.word) {
                    candidate_set.insert(cand);
                }
            }
        }
        for p in overflow_paths {
            candidate_set.insert(p);
        }

        if !candidate_set.is_empty() {
            enum LineMatcher {
                Ascii(Vec<u8>),
                Unicode(Regex),
            }
            impl LineMatcher {
                fn new(word: &str) -> Self {
                    if word.is_ascii() {
                        Self::Ascii(
                            word.as_bytes()
                                .iter()
                                .map(|b| b.to_ascii_lowercase())
                                .collect(),
                        )
                    } else {
                        let re = RegexBuilder::new(&regex::escape(word))
                            .case_insensitive(true)
                            .build()
                            .unwrap_or_else(|e| panic!("Regex inválida em relevant_files: {e}"));
                        Self::Unicode(re)
                    }
                }
                fn matches(&self, text: &str) -> bool {
                    match self {
                        Self::Ascii(needle) => contains_ascii_ci(text.as_bytes(), needle),
                        Self::Unicode(re) => re.is_match(text),
                    }
                }
            }

            let matchers: Vec<LineMatcher> =
                targets.iter().map(|t| LineMatcher::new(&t.word)).collect();
            let mut candidates: Vec<String> = candidate_set.into_iter().collect();
            candidates.sort();

            // Reaproveita textos do ContentCache validados por FileStamp antes de ler do disco.
            let mut missing_reads: Vec<(String, Option<usize>)> = Vec::new();
            {
                let mut cc = caches.contents.lock().unwrap_or_else(|e| e.into_inner());
                for path in &candidates {
                    if read_cache.contains_key(path) {
                        continue;
                    }
                    let idx_opt = pool_pos.get(path.as_str()).copied();
                    if let Some(i) = idx_opt
                        && let Some(stamp) = pool_stamps.get(i).copied().flatten()
                        && let Some(cached) = cc.get_raw(path, stamp)
                    {
                        read_cache.insert(path.clone(), cached);
                        continue;
                    }
                    missing_reads.push((path.clone(), idx_opt));
                }
            }

            if !missing_reads.is_empty() {
                type LoadedChunk = Vec<(String, Option<FileStamp>, Arc<str>)>;
                let load_chunk =
                    |part: &[(String, Option<usize>)]| -> Result<LoadedChunk, Cancelled> {
                        let mut loaded = Vec::new();
                        for (path, idx_opt) in part {
                            cancel.check()?;
                            #[cfg(test)]
                            caches.stats.disk_reads.fetch_add(1, Ordering::Relaxed);
                            let meta_entry =
                                idx_opt.and_then(|i| pool_meta.get(i).and_then(Option::as_ref));
                            let (stamp_opt, text_opt) = match meta_entry {
                                Some((stamp, meta)) => (
                                    Some(*stamp),
                                    caches.reader.read_text_with_meta(path, meta, 200_000),
                                ),
                                None => (
                                    idx_opt.and_then(|i| pool_stamps.get(i).copied().flatten()),
                                    caches.reader.read_text(path, 200_000),
                                ),
                            };
                            if let Some(text) = text_opt {
                                loaded.push((path.clone(), stamp_opt, Arc::<str>::from(text)));
                            }
                        }
                        Ok(loaded)
                    };
                let batches = if missing_reads.len() < 32 || threads < 2 {
                    vec![load_chunk(&missing_reads)]
                } else {
                    let chunk = missing_reads.len().div_ceil(threads);
                    std::thread::scope(|scope| {
                        let handles: Vec<_> = missing_reads
                            .chunks(chunk)
                            .map(|part| scope.spawn(|| load_chunk(part)))
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().unwrap_or(Err(Cancelled)))
                            .collect()
                    })
                };
                let mut freshly_loaded = Vec::new();
                for b in batches {
                    freshly_loaded.extend(b?);
                }
                {
                    let mut cc = caches.contents.lock().unwrap_or_else(|e| e.into_inner());
                    for (p, stamp_opt, t) in freshly_loaded {
                        if let Some(st) = stamp_opt {
                            cc.insert_raw(p.clone(), st, Arc::clone(&t));
                        }
                        read_cache.insert(p, t);
                    }
                }
            }

            let count_chunk = |part: &[String]| -> Result<Vec<(String, Vec<usize>)>, Cancelled> {
                let mut out = Vec::new();
                for path in part {
                    cancel.check()?;
                    let Some(text) = read_cache.get(path) else {
                        continue;
                    };
                    let counts: Vec<usize> = matchers
                        .iter()
                        .map(|m| {
                            if !m.matches(text) {
                                return 0;
                            }
                            text.lines().filter(|l| m.matches(l)).count()
                        })
                        .collect();
                    if counts.iter().any(|&n| n > 0) {
                        out.push((path.clone(), counts));
                    }
                }
                Ok(out)
            };

            let results = if candidates.len() < 64 || threads < 2 {
                vec![count_chunk(&candidates)]
            } else {
                let chunk = candidates.len().div_ceil(threads);
                std::thread::scope(|scope| {
                    let handles: Vec<_> = candidates
                        .chunks(chunk)
                        .map(|part| scope.spawn(|| count_chunk(part)))
                        .collect();
                    handles
                        .into_iter()
                        .map(|h| h.join().unwrap_or(Err(Cancelled)))
                        .collect()
                })
            };

            for r in results {
                for (path, counts) in r? {
                    for (i, n) in counts.into_iter().enumerate() {
                        if n > 0 {
                            per_word[i].1.insert(path.clone(), n);
                        }
                    }
                }
            }
        }
    }

    let content = relevance::content_scores(&per_word, st.files.len());
    let scored = relevance::score_files(
        &pool,
        &keywords,
        &content,
        changed,
        relevance::prompt_mentions_tests(&req.prompt),
    );
    let hit_patterns: Vec<String> = keywords
        .iter()
        .filter(|k| !k.word.contains('/'))
        .map(|k| regex::escape(&k.word))
        .collect();
    let hit_regex = if hit_patterns.is_empty() {
        None
    } else {
        RegexBuilder::new(&hit_patterns.join("|"))
            .case_insensitive(true)
            .build()
            .ok()
    };

    let top: Vec<_> = scored.into_iter().take(cap_n).collect();
    let mask_secrets = req.options.mask_secrets;

    // Coleta stamps/metadados fora do lock para arquivos ainda não consultados (ex.: targets vazios).
    let mut top_meta: Vec<(Option<FileStamp>, Option<std::fs::Metadata>, Option<usize>)> =
        Vec::with_capacity(top.len());
    for s in &top {
        cancel.check()?;
        let idx_opt = pool_pos.get(s.path.as_str()).copied();
        if let Some(i) = idx_opt
            && let Some(st) = pool_stamps.get(i).copied().flatten()
        {
            top_meta.push((Some(st), None, Some(i)));
        } else if let Ok(meta) = std::fs::symlink_metadata(root.join(&s.path)) {
            let st = file_stamp_from_meta(&meta);
            top_meta.push((Some(st), Some(meta), idx_opt));
        } else {
            top_meta.push((None, None, idx_opt));
        }
    }

    enum PreparedFile {
        Raw(Arc<str>),
        Redacted(RedactedContent),
    }

    struct MissWork {
        slot_idx: usize,
        path: String,
        stamp: Option<FileStamp>,
        meta: Option<std::fs::Metadata>,
        pool_idx: Option<usize>,
        raw: Option<Arc<str>>,
    }

    let mut slots: Vec<Option<PreparedFile>> = (0..top.len()).map(|_| None).collect();
    let mut misses: Vec<MissWork> = Vec::new();
    {
        let mut cc = caches.contents.lock().unwrap_or_else(|e| e.into_inner());
        for (slot_idx, (s, (stamp, meta, pool_idx))) in top.iter().zip(top_meta).enumerate() {
            if mask_secrets {
                if let Some(st) = stamp
                    && let Some(red) = cc.get_redacted(&s.path, st)
                {
                    slots[slot_idx] = Some(PreparedFile::Redacted(red));
                    continue;
                }
                let raw = read_cache
                    .remove(&s.path)
                    .or_else(|| stamp.and_then(|st| cc.get_raw(&s.path, st)));
                misses.push(MissWork {
                    slot_idx,
                    path: s.path.clone(),
                    stamp,
                    meta,
                    pool_idx,
                    raw,
                });
            } else {
                let raw = read_cache
                    .remove(&s.path)
                    .or_else(|| stamp.and_then(|st| cc.get_raw(&s.path, st)));
                match raw {
                    Some(text) => slots[slot_idx] = Some(PreparedFile::Raw(text)),
                    None => misses.push(MissWork {
                        slot_idx,
                        path: s.path.clone(),
                        stamp,
                        meta,
                        pool_idx,
                        raw: None,
                    }),
                }
            }
        }
    }

    if !misses.is_empty() {
        struct MissResult {
            slot_idx: usize,
            path: String,
            stamp: Option<FileStamp>,
            raw: Arc<str>,
            redacted: Option<RedactedContent>,
        }

        let process_miss_chunk = |chunk: &[MissWork]| -> Result<Vec<MissResult>, Cancelled> {
            let mut out = Vec::with_capacity(chunk.len());
            for work in chunk {
                cancel.check()?;
                let raw = match &work.raw {
                    Some(text) => Arc::clone(text),
                    None => {
                        #[cfg(test)]
                        caches.stats.disk_reads.fetch_add(1, Ordering::Relaxed);
                        let meta_ref = work.meta.as_ref().or_else(|| {
                            work.pool_idx
                                .and_then(|i| pool_meta.get(i).and_then(Option::as_ref))
                                .map(|(_, m)| m)
                        });
                        let text = match meta_ref {
                            Some(meta) => {
                                caches.reader.read_text_with_meta(&work.path, meta, 200_000)
                            }
                            None => caches.reader.read_text(&work.path, 200_000),
                        };
                        match text {
                            Some(t) => Arc::from(t),
                            None => continue,
                        }
                    }
                };
                let redacted = if mask_secrets {
                    #[cfg(test)]
                    caches.stats.redactions.fetch_add(1, Ordering::Relaxed);
                    let report = redact_file_with_entries(&work.path, &raw);
                    Some(RedactedContent {
                        text: Arc::from(report.text),
                        count: report.count,
                        entries: Arc::from(report.entries),
                    })
                } else {
                    None
                };
                out.push(MissResult {
                    slot_idx: work.slot_idx,
                    path: work.path.clone(),
                    stamp: work.stamp,
                    raw,
                    redacted,
                });
            }
            Ok(out)
        };

        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .min(8)
            .min(misses.len());
        let batches: Vec<Result<Vec<MissResult>, Cancelled>> = if misses.len() <= 1 || threads < 2 {
            vec![process_miss_chunk(&misses)]
        } else {
            let chunk_size = misses.len().div_ceil(threads);
            std::thread::scope(|scope| {
                let handles: Vec<_> = misses
                    .chunks(chunk_size)
                    .map(|part| scope.spawn(|| process_miss_chunk(part)))
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap_or(Err(Cancelled)))
                    .collect()
            })
        };

        let mut resolved = Vec::with_capacity(misses.len());
        for batch in batches {
            resolved.extend(batch?);
        }

        {
            let mut cc = caches.contents.lock().unwrap_or_else(|e| e.into_inner());
            for res in resolved {
                if let Some(st) = res.stamp {
                    match &res.redacted {
                        Some(red) => {
                            cc.upsert_redacted(res.path, st, Arc::clone(&res.raw), red.clone());
                        }
                        None => {
                            cc.insert_raw(res.path, st, Arc::clone(&res.raw));
                        }
                    }
                }
                slots[res.slot_idx] = Some(match res.redacted {
                    Some(red) => PreparedFile::Redacted(red),
                    None => PreparedFile::Raw(res.raw),
                });
            }
        }
    }

    let mut items = Vec::new();
    let mut masked = 0usize;
    for (s, prepared) in top.into_iter().zip(slots) {
        cancel.check()?;
        let Some(prepared) = prepared else {
            continue;
        };
        let (body, m, entries) = match prepared {
            PreparedFile::Redacted(red) => (
                snippet_from_text(&red.text, hit_regex.as_ref(), level.snippet_chars()),
                red.count,
                red.entries.to_vec(),
            ),
            PreparedFile::Raw(raw) => (
                snippet_from_text(&raw, hit_regex.as_ref(), level.snippet_chars()),
                0,
                Vec::new(),
            ),
        };
        masked += m;
        let note = if changed.contains(&s.path) {
            "changed file"
        } else {
            "keyword match"
        };
        items.push(
            Item::new(&format!("file:{}", s.path), "file", &s.path, body)
                .with_note(note)
                .with_redactions(m, entries),
        );
    }
    Ok((items, masked))
}

// ---------------------------------------------------------------------------
// Future (sem runtime)
// ---------------------------------------------------------------------------

struct Slot {
    result: Option<Result<ContextBlock, Cancelled>>,
    waker: Option<Waker>,
}

/// Resultado de [`ContextEngine::gather_async`].
pub struct GatherFuture {
    slot: Arc<Mutex<Slot>>,
}

impl Future for GatherFuture {
    type Output = Result<ContextBlock, Cancelled>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        match slot.result.take() {
            Some(r) => Poll::Ready(r),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

#[cfg(test)]
mod tests;
