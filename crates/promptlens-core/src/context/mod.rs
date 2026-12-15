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

mod cache;
pub mod cancel;
pub mod ecosystem;
pub mod files;
pub mod format;
pub mod git;
pub mod instructions;
mod pipeline;
mod probing;
pub mod relevance;
pub mod secrets;
pub mod stack;

pub use cancel::{CancellationToken, Cancelled};
pub use ecosystem::{CapKind, Capability};
pub use files::IgnoreFilesInfo;
pub use format::{
    AttachedImage, as_material, build_user_message, build_user_message_with_refinement,
    escape_attr, fit_budget, format_project_context,
};
pub use secrets::{RedactionEntry, RedactionReport};

#[cfg(test)]
use cache::RedactedContent;
use cache::{ContentCache, TrigramIndex};
use files::Excludes;
use instructions::ScopedRule;
use pipeline::{RelevanceInputs, relevant_files};
use regex::Regex;
use secrets::redact_secrets_with_entries;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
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

/// Um bloco de contexto coletado para compor `<project_context>`.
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

#[derive(Debug, Clone)]
pub struct Options {
    pub allow_git: bool,
    pub allow_project_files: bool,
    /// Quando `true` (padrão), mascara segredos reconhecidos durante a coleta.
    pub mask_secrets: bool,
    pub exclude_patterns: Vec<String>,
    /// Ids desmarcados na UI.
    pub exclude_ids: HashSet<String>,
    /// Arquivos "Always include" (relativos à raiz).
    pub always_include: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            allow_git: true,
            allow_project_files: true,
            mask_secrets: true,
            exclude_patterns: DEFAULT_EXCLUDES.lines().map(str::to_string).collect(),
            exclude_ids: HashSet::new(),
            always_include: Vec::new(),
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

/// Mantém o cache das partes estáticas, o índice incremental de trigramas,
/// o cache limitado de conteúdo/redação e os leitores confinados por raiz.
#[derive(Default)]
pub struct ContextEngine {
    cache: Mutex<HashMap<CacheKey, (Instant, Arc<Static>)>>,
    trigrams: Mutex<TrigramCache>,
    contents: Mutex<ContentCacheMap>,
    readers: Mutex<ReaderCacheMap>,
    #[cfg(test)]
    stats: Arc<RelevantStats>,
}

impl ContextEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Descarta o cache e o índice incremental (use ao detectar mudança grande no projeto).
    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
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

        // ---- Básico: workspace/branch, agente alvo e skill invocada.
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

        if let Some(st) = &st {
            capabilities = st.capabilities.clone();
        }
        if let Some(cap_) = ecosystem::find_invoked(&req.prompt, &capabilities)
            && let Some(base) = root
            && let Some((item, m)) =
                ecosystem::read_capability_body_with_mask(base, cap_, opts.mask_secrets)
        {
            masked += m;
            invoked_capability = Some(cap_.path.clone());
            items.push(item);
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

            // ---- Deep: branch specs, git, arquivos relevantes e regras por escopo.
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
                let (picked, m) = relevant_files(RelevanceInputs {
                    root,
                    st,
                    caches: &caches,
                    req,
                    level,
                    changed: &changed,
                    git_sync: git_sync.as_ref(),
                    cancel,
                })?;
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
