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
pub mod compress;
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
pub mod token_tree;
pub mod url_mention;

pub use crate::tokens::{TokenEncoding, count_tokens, count_tokens_default, truncate_to_tokens};
pub use cancel::{CancellationToken, Cancelled};
pub use ecosystem::{
    CapKind, Capability, CapabilityCollision, InvokedResolution, WorkspaceMcpDiscovery,
    discover_workspace_mcp_configs,
};
pub use files::IgnoreFilesInfo;
pub use format::{
    AttachedImage, ContextFormat, ContextFormatOptions, MIN_TRIM_ROOM_TOKENS, OmissionReason,
    OmittedItem, as_material, build_user_message, build_user_message_for_target,
    build_user_message_with_refinement, escape_attr, fit_budget, fit_budget_with_options,
    fit_budget_with_report, format_project_context, format_project_context_with,
};
pub use secrets::{RedactionEntry, RedactionReport};
pub use token_tree::{TokenTreeNode, build_token_tree};
pub use url_mention::{
    CachedUrlContent, FetchedUrlContent, MAX_URL_MARKDOWN_CHARS, UrlFetchError, UrlMentionCache,
    fetch_url_markdown, format_url_chip_label, is_blocked_host, is_blocked_ip,
    normalize_url_mention, validate_url,
};

use cache::{
    BgIndexCoordinator, ContentCache, FileStamp, IgnoreStamps, TrigramIndex, file_stamp_from_meta,
    ignore_file_stamps,
};
#[cfg(test)]
use cache::{RedactedContent, file_stamp};
use files::Excludes;
use instructions::ScopedRule;
#[cfg(test)]
use pipeline::{RelevanceInputs, relevant_files};
#[cfg(test)]
use probing::{LineMatcher, SnippetMatcher, snippet_from_text};
#[cfg(test)]
use regex::RegexBuilder;
use secrets::redact_secrets_with_entries;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Context, Poll, Waker};
#[cfg(test)]
use std::time::SystemTime;
use std::time::{Duration, Instant};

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

    /// Orçamento padrão de tokens BPE do bloco inteiro.
    pub fn budget(self) -> usize {
        match self {
            Level::Off => 0,
            Level::Basic => 250,
            Level::Standard => 3_000,
            Level::Deep => 7_000,
            Level::Max => 11_250,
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
    /// Contagem BPE de tokens deste item (na codificação ativa ao empacotar, ou `o200k_base` por padrão).
    pub tokens: usize,
    /// Quantos segredos foram mascarados dentro deste item.
    pub secrets_masked: usize,
    /// Metadados nomeados dos segredos mascarados neste item (sem valores brutos).
    pub masked_secrets: Vec<RedactionEntry>,
}

impl Item {
    pub fn new(id: &str, kind: &str, label: &str, content: String) -> Self {
        let chars = content.chars().count();
        let tokens = count_tokens_default(&content);
        Self {
            id: id.into(),
            kind: kind.into(),
            label: label.into(),
            note: None,
            content,
            chars,
            tokens,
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
    /// Quando `true`, comprime código-fonte suportado via Tree-sitter AST mantendo assinaturas e tipos.
    pub compress_code: bool,
    pub exclude_patterns: Vec<String>,
    /// Ids desmarcados na UI.
    pub exclude_ids: HashSet<String>,
    /// Arquivos "Always include" (relativos à raiz).
    pub always_include: Vec<String>,
    /// Codificação BPE usada para contagem e orçamento de tokens.
    pub token_encoding: TokenEncoding,
    /// Sobrescrita opcional de orçamento em tokens BPE (quando `Some`, substitui `Level::budget`).
    pub custom_token_budget: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            allow_git: true,
            allow_project_files: true,
            mask_secrets: true,
            compress_code: false,
            exclude_patterns: DEFAULT_EXCLUDES.lines().map(str::to_string).collect(),
            exclude_ids: HashSet::new(),
            always_include: Vec::new(),
            token_encoding: TokenEncoding::default(),
            custom_token_budget: None,
        }
    }
}

/// Referência efêmera (`@arquivo`, `@pasta/`, `@git-diff`, `@https://...`) anexada apenas ao prompt atual.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EphemeralMention {
    /// Caminho relativo de arquivo dentro do workspace.
    File(String),
    /// Caminho relativo de diretório dentro do workspace.
    Folder(String),
    /// Diff atual do repositório Git (`git diff`).
    GitDiff,
    /// Página web HTTP/HTTPS resolvida em segundo plano e armazenada no cache TTL em memória.
    Url(String),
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
    /// Menções `@` efêmeras válidas apenas para esta coleta (nunca persistidas em `always_include`).
    pub ephemeral_mentions: Vec<EphemeralMention>,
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
            ephemeral_mentions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ContextBlock {
    /// Itens finais, já ajustados ao orçamento e na ordem de prioridade.
    pub items: Vec<Item>,
    /// Itens descartados por `fit_budget_with_report` ao aplicar o orçamento do nível.
    pub omitted: Vec<OmittedItem>,
    /// Chaves de aviso (`note.project_files_off`, `note.no_project`).
    pub notes: Vec<String>,
    pub root: Option<String>,
    pub capabilities: Vec<Capability>,
    /// Caminho da capacidade acionada no prompt, se houver (apenas quando única).
    pub invoked_capability: Option<String>,
    /// Colisão detectada ao resolver o comando inicial do prompt, sem desempate silencioso.
    pub invoked_collision: Option<CapabilityCollision>,
    /// Quantos segredos foram mascarados ao montar o contexto.
    pub secrets_masked: usize,
    /// Nível efetivamente usado (pode ser rebaixado para `Basic`).
    pub level: Option<Level>,
    /// Arquivos `.promptlensignore` / `.ignore` detectados na raiz do repositório.
    pub ignore_files: IgnoreFilesInfo,
    /// Arquivos descobertos no repositório (não sensíveis e não excluídos), para o seletor de fixação.
    pub files: Vec<String>,
    /// Codificação BPE usada ao ajustar o orçamento deste bloco.
    pub token_encoding: TokenEncoding,
    /// Orçamento efetivo de tokens BPE aplicado ao bloco.
    pub budget_tokens: usize,
    /// Total de tokens BPE consumidos pelos itens incluídos.
    pub used_tokens: usize,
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

type CacheKey = (PathBuf, bool, bool, String, IgnoreStamps);
type TrigramCache = HashMap<PathBuf, (Instant, Arc<RwLock<TrigramIndex>>, Arc<BgIndexCoordinator>)>;
type ContentCacheMap = HashMap<PathBuf, (Instant, Arc<Mutex<ContentCache>>)>;
type ReaderCacheMap = HashMap<(PathBuf, Option<PathBuf>), (Instant, Arc<files::Reader>)>;
type GitLogCacheMap = HashMap<PathBuf, (Instant, git::GitHeadKey, String)>;

#[cfg(test)]
#[derive(Default)]
struct RelevantStats {
    disk_reads: AtomicUsize,
    redactions: AtomicUsize,
    stat_calls: AtomicUsize,
    git_log_calls: AtomicUsize,
    diff_calls: AtomicUsize,
    cold_direct_scans: AtomicUsize,
    sync_trigram_upserts: AtomicUsize,
    bg_index_spawns: AtomicUsize,
}

struct GitSyncHint {
    fingerprint: git::GitStateFingerprint,
    dirty_paths: HashSet<String>,
    untracked_dir_prefixes: Vec<String>,
}

struct RelevantCaches {
    index: Arc<RwLock<TrigramIndex>>,
    bg_index: Arc<BgIndexCoordinator>,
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
    git_logs: Mutex<GitLogCacheMap>,
    url_cache: Mutex<url_mention::UrlMentionCache>,
    #[cfg(test)]
    stats: Arc<RelevantStats>,
}

impl ContextEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lê uma entrada fresca de menção `@url` do cache em memória (sem I/O de rede).
    pub fn get_cached_url(&self, url: &str) -> Option<url_mention::CachedUrlContent> {
        self.url_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(url)
    }

    /// Insere ou atualiza o Markdown extraído de uma menção `@url` no cache em memória.
    pub fn insert_cached_url(&self, url: String, content: url_mention::CachedUrlContent) {
        self.url_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(url, content);
    }

    /// Invalida uma entrada específica do cache de `@url` (ex.: ao solicitar retry manual).
    pub fn invalidate_cached_url(&self, url: &str) -> bool {
        self.url_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .invalidate(url)
    }

    /// Descarta o cache e o índice incremental (use ao detectar mudança grande no projeto).
    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        {
            let mut map = self.trigrams.lock().unwrap_or_else(|e| e.into_inner());
            for (_, (_, _, bg)) in map.drain() {
                bg.cancel();
            }
        }
        self.contents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.readers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.git_logs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    /// Remove entradas expiradas de todos os quatro caches do motor (estático, índice incremental
    /// de trigramas, conteúdo/redação e leitores confinados por raiz) — útil quando o app fica
    /// ocioso na bandeja sem janelas abertas.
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
            map.retain(|_, (at, _, bg)| {
                let keep = at.elapsed() < max_age;
                if !keep {
                    bg.cancel();
                }
                keep
            });
            removed += before - map.len();
        }
        {
            let mut map = self.contents.lock().unwrap_or_else(|e| e.into_inner());
            let before = map.len();
            map.retain(|_, (at, _)| at.elapsed() < max_age);
            removed += before - map.len();
        }
        {
            let mut map = self.readers.lock().unwrap_or_else(|e| e.into_inner());
            let before = map.len();
            map.retain(|_, (at, _)| at.elapsed() < max_age);
            removed += before - map.len();
        }
        {
            let mut map = self.git_logs.lock().unwrap_or_else(|e| e.into_inner());
            let before = map.len();
            map.retain(|_, (at, _, _)| at.elapsed() < max_age);
            removed += before - map.len();
        }
        {
            let mut url_cache = self.url_cache.lock().unwrap_or_else(|e| e.into_inner());
            removed += url_cache.prune_older_than(max_age);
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

    fn trigram_entry(&self, root: &Path) -> (Arc<RwLock<TrigramIndex>>, Arc<BgIndexCoordinator>) {
        let mut map = self.trigrams.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (at, _, bg)| {
            let keep = at.elapsed() < STATIC_KEEP;
            if !keep {
                bg.cancel();
            }
            keep
        });
        let entry = map.entry(root.to_path_buf()).or_insert_with(|| {
            (
                Instant::now(),
                Arc::new(RwLock::new(TrigramIndex::default())),
                Arc::new(BgIndexCoordinator::default()),
            )
        });
        entry.0 = Instant::now();
        (Arc::clone(&entry.1), Arc::clone(&entry.2))
    }

    #[cfg(test)]
    fn trigram_index(&self, root: &Path) -> Arc<RwLock<TrigramIndex>> {
        self.trigram_entry(root).0
    }

    #[cfg(test)]
    fn bg_index(&self, root: &Path) -> Arc<BgIndexCoordinator> {
        self.trigram_entry(root).1
    }

    #[cfg(test)]
    fn wait_for_bg_index(&self, root: &Path, timeout: Duration) -> bool {
        let bg = {
            let map = self.trigrams.lock().unwrap_or_else(|e| e.into_inner());
            map.get(root).map(|(_, _, bg)| Arc::clone(bg))
        };
        match bg {
            Some(bg) => bg.wait_idle(timeout),
            None => true,
        }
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

    fn get_cached_git_log(&self, root: &Path, head_key: &git::GitHeadKey) -> Option<String> {
        let mut map = self.git_logs.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (at, _, _)| at.elapsed() < STATIC_KEEP);
        map.get(root)
            .filter(|(at, key, _)| at.elapsed() < STATIC_TTL && key == head_key)
            .map(|(_, _, log)| log.clone())
    }

    fn insert_cached_git_log(&self, root: &Path, head_key: git::GitHeadKey, log: String) {
        let mut map = self.git_logs.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, (at, _, _)| at.elapsed() < STATIC_KEEP);
        map.insert(root.to_path_buf(), (Instant::now(), head_key, log));
    }

    fn run_git_log(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<Option<String>, Cancelled> {
        #[cfg(test)]
        self.stats.git_log_calls.fetch_add(1, Ordering::Relaxed);
        git::git_log(root, cancel)
    }

    fn run_combined_diff(
        &self,
        root: &Path,
        extra_excludes: &[String],
        cancel: &CancellationToken,
    ) -> Result<git::GitOutput, Cancelled> {
        #[cfg(test)]
        self.stats.diff_calls.fetch_add(1, Ordering::Relaxed);
        git::run_combined_diff(root, extra_excludes, cancel)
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
        let mut invoked_collision = None;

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
                        let (inferred_git, git_listed) = if may_be_git
                            && level.at_least(Level::GIT_CHANGES)
                        {
                            // Onda única a frio (Deep/Max): ls-files, status, log e diff combinado em paralelo.
                            let pre_log_head =
                                git::GitStateFingerprint::capture(root).map(|fp| fp.head_key());
                            let cached_log = pre_log_head
                                .as_ref()
                                .and_then(|k| self.get_cached_git_log(root, k));
                            let log_was_cached = cached_log.is_some();
                            let (files_res, status_res, log_res, diff_res) =
                                std::thread::scope(|s| {
                                    let h_files = s.spawn(|| git::git_files(root, cancel));
                                    let h_status =
                                        s.spawn(|| git::git_status(root, &excludes, cancel));
                                    let h_log = cached_log
                                        .is_none()
                                        .then(|| s.spawn(|| self.run_git_log(root, cancel)));
                                    let h_diff =
                                        s.spawn(|| self.run_combined_diff(root, &[], cancel));
                                    (
                                        h_files.join().unwrap_or(Err(Cancelled)),
                                        h_status.join().unwrap_or(Err(Cancelled)),
                                        match h_log {
                                            Some(h) => h.join().unwrap_or(Err(Cancelled)),
                                            None => Ok(cached_log),
                                        },
                                        h_diff.join().unwrap_or(Err(Cancelled)),
                                    )
                                });
                            let git_listed = files_res?;
                            let status = status_res?;
                            let log = log_res?;
                            if !log_was_cached
                                && let (Some(head_key), Some(text)) = (pre_log_head, log.as_ref())
                            {
                                self.insert_cached_git_log(root, head_key, text.clone());
                            }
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
        match ecosystem::find_invoked_detailed(&req.prompt, &capabilities) {
            InvokedResolution::Unique(cap_) => {
                if let Some(base) = root
                    && let Some((item, m)) =
                        ecosystem::read_capability_body_with_mask(base, cap_, opts.mask_secrets)
                {
                    masked += m;
                    invoked_capability = Some(cap_.path.clone());
                    items.push(item);
                }
            }
            InvokedResolution::Collision(colliding) => {
                let trigger = req
                    .prompt
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string();
                let paths = colliding.into_iter().map(|c| c.path.clone()).collect();
                invoked_collision = Some(CapabilityCollision { trigger, paths });
                notes.push("note.capability_collision".to_string());
            }
            InvokedResolution::None => {}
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
                let (specs, m) = ecosystem::find_branch_specs_with_mask(
                    root,
                    branch.as_deref().unwrap_or(""),
                    &st.known,
                    4,
                    opts.mask_secrets,
                );
                masked += m;
                items.extend(specs);
                let mut changed: HashSet<String> = HashSet::new();
                let mut git_sync_base: Option<(git::GitStateFingerprint, HashSet<String>)> = None;
                if is_git && opts.allow_git {
                    let (status, log, diff) = match prefetched_git.take() {
                        Some(pg) => {
                            let diff = git::finalize_combined_diff(
                                root,
                                pg.raw_diff,
                                pg.status.as_ref(),
                                level.diff_chars(),
                                excludes,
                                opts.mask_secrets,
                                cancel,
                            )?;
                            (pg.status, pg.log, diff)
                        }
                        None => {
                            // Caminho a quente (cache de Static): reaproveita git_log por HEAD e
                            // só roda run_combined_diff se houver alterações rastreadas elegíveis.
                            let pre_log_head =
                                git::GitStateFingerprint::capture(root).map(|fp| fp.head_key());
                            let cached_log = pre_log_head
                                .as_ref()
                                .and_then(|k| self.get_cached_git_log(root, k));
                            let (status, log) = if let Some(log) = cached_log {
                                (git::git_status(root, excludes, cancel)?, Some(log))
                            } else {
                                let (status_res, log_res) = std::thread::scope(|s| {
                                    let h_log = s.spawn(|| self.run_git_log(root, cancel));
                                    let status_res = git::git_status(root, excludes, cancel);
                                    (status_res, h_log.join().unwrap_or(Err(Cancelled)))
                                });
                                let status = status_res?;
                                let log = log_res?;
                                if let (Some(head_key), Some(text)) = (pre_log_head, log.as_ref()) {
                                    self.insert_cached_git_log(root, head_key, text.clone());
                                }
                                (status, log)
                            };
                            let skip_diff = status.as_ref().is_some_and(|st| {
                                !st.has_tracked_changes
                                    || st.kept_tracked_entries == 0
                                    || st.refused_tracked.len() > git::MAX_DIFF_EXCLUSIONS
                            });
                            let diff = if skip_diff {
                                None
                            } else {
                                let extra_excludes: Vec<String> = status
                                    .as_ref()
                                    .map(|st| st.refused_tracked.iter().cloned().collect())
                                    .unwrap_or_default();
                                match self.run_combined_diff(root, &extra_excludes, cancel)? {
                                    raw @ git::GitOutput::Ok(_) => git::finalize_combined_diff(
                                        root,
                                        raw,
                                        status.as_ref(),
                                        level.diff_chars(),
                                        excludes,
                                        opts.mask_secrets,
                                        cancel,
                                    )?,
                                    git::GitOutput::TooLarge | git::GitOutput::Failed => None,
                                }
                            };
                            (status, log, diff)
                        }
                    };

                    if let Some(status) = status {
                        if let Some(fp) = git::GitStateFingerprint::capture(root) {
                            let mut dirty_paths = HashSet::new();
                            for path in &status.changed {
                                if let Some(rel) = fp.normalize_status_path(path) {
                                    if !rel.is_empty() {
                                        changed.insert(rel.clone());
                                    }
                                    dirty_paths.insert(rel);
                                }
                            }
                            for path in &status.tracked_changed {
                                if let Some(rel) = fp.normalize_status_path(path) {
                                    dirty_paths.insert(rel);
                                }
                            }
                            git_sync_base = Some((fp, dirty_paths));
                        } else {
                            changed.extend(status.changed.iter().cloned());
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

                let (index, bg_index) = self.trigram_entry(root);
                let caches = RelevantCaches {
                    index,
                    bg_index,
                    contents: self.content_cache(root),
                    reader: self.reader_for(root, &st.real_root),
                    #[cfg(test)]
                    stats: Arc::clone(&self.stats),
                };
                let git_sync = git_sync_base.map(|(fingerprint, dirty_paths)| {
                    let untracked_dir_prefixes = dirty_paths
                        .iter()
                        .filter(|p| p.is_empty() || p.ends_with('/'))
                        .cloned()
                        .collect();
                    GitSyncHint {
                        fingerprint,
                        dirty_paths,
                        untracked_dir_prefixes,
                    }
                });
                let (picked, m) = pipeline::relevant_files(pipeline::RelevanceInputs {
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

        if !req.ephemeral_mentions.is_empty() {
            let has_git_diff = items.iter().any(|i| i.id == "git:diff");
            let (mention_items, mention_masked) = self.gather_ephemeral_mentions(
                root,
                st.as_deref(),
                opts,
                is_git,
                level,
                has_git_diff,
                &req.ephemeral_mentions,
                cancel,
            )?;
            masked += mention_masked;
            items.extend(mention_items);
        }

        items.retain(|i| !opts.exclude_ids.contains(&i.id));
        let budget_tokens = opts.custom_token_budget.unwrap_or_else(|| level.budget());
        let (items, omitted) = fit_budget_with_options(items, budget_tokens, opts.token_encoding);
        let used_tokens = items.iter().map(|i| i.tokens).sum();
        let (ignore_files, discovered_files) = match &st {
            Some(s) => (s.ignore_files.clone(), s.files.clone()),
            None => (IgnoreFilesInfo::default(), Vec::new()),
        };
        Ok(ContextBlock {
            items,
            omitted,
            notes,
            root: root.map(|r| r.display().to_string()),
            capabilities,
            invoked_capability,
            invoked_collision,
            secrets_masked: masked,
            level: Some(level),
            ignore_files,
            files: discovered_files,
            token_encoding: opts.token_encoding,
            budget_tokens,
            used_tokens,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn gather_ephemeral_mentions(
        &self,
        root: Option<&Path>,
        st: Option<&Static>,
        opts: &Options,
        is_git: bool,
        level: Level,
        has_git_diff: bool,
        mentions: &[EphemeralMention],
        cancel: &CancellationToken,
    ) -> Result<(Vec<Item>, usize), Cancelled> {
        const MAX_MENTION_FILE_BYTES: usize = 32 * 1024;
        const MAX_MENTION_FILE_CHARS: usize = 6_000;
        const MAX_FOLDER_LIST_ENTRIES: usize = 40;
        const MAX_FOLDER_PREVIEW_FILES: usize = 3;
        const MAX_FOLDER_PREVIEW_CHARS: usize = 1_500;

        let mut out = Vec::new();
        let mut total_masked = 0usize;
        let mut seen = HashSet::new();

        let owned_excludes;
        let excludes = match (root, st) {
            (_, Some(s)) => Some(&s.excludes),
            (Some(r), None) => {
                let (_, _, ex) = prepare_static_excludes(r, opts);
                owned_excludes = ex;
                Some(&owned_excludes)
            }
            (None, None) => None,
        };
        let reader = root.map(|r| {
            let real_root = st
                .and_then(|s| s.real_root.clone())
                .or_else(|| std::fs::canonicalize(r).ok());
            self.reader_for(r, &real_root)
        });

        for mention in mentions {
            cancel.check()?;
            if !seen.insert(mention) {
                continue;
            }
            match mention {
                EphemeralMention::File(raw) => {
                    let (Some(excludes), Some(reader)) = (excludes, reader.as_ref()) else {
                        continue;
                    };
                    if !opts.allow_project_files {
                        continue;
                    }
                    let Some(rel) = normalize_mention_path(raw, false) else {
                        continue;
                    };
                    if is_blocked_mention_path(&rel, false) || !excludes.allows(&rel) {
                        continue;
                    }
                    let Some(raw_text) = reader.read_text(&rel, MAX_MENTION_FILE_BYTES) else {
                        continue;
                    };
                    let (text, m, entries, note) = if opts.compress_code {
                        let (redacted_full, m, entries) = if opts.mask_secrets {
                            let r = secrets::redact_file_with_entries(&rel, &raw_text);
                            (r.text, r.count, r.entries)
                        } else {
                            (raw_text, 0, Vec::new())
                        };
                        cancel.check()?;
                        match compress::compress_source(
                            &rel,
                            &redacted_full,
                            MAX_MENTION_FILE_CHARS,
                        ) {
                            Some(compressed) => {
                                (compressed, m, entries, "ephemeral mention, compressed")
                            }
                            None => (
                                redacted_full.chars().take(MAX_MENTION_FILE_CHARS).collect(),
                                m,
                                entries,
                                "ephemeral mention",
                            ),
                        }
                    } else {
                        let truncated: String =
                            raw_text.chars().take(MAX_MENTION_FILE_CHARS).collect();
                        let (text, m, entries) = if opts.mask_secrets {
                            let r = redact_secrets_with_entries(&truncated);
                            (r.text, r.count, r.entries)
                        } else {
                            (truncated, 0, Vec::new())
                        };
                        (text, m, entries, "ephemeral mention")
                    };
                    total_masked += m;
                    out.push(
                        Item::new(
                            &format!("mention:file:{rel}"),
                            "mention",
                            &format!("@{rel}"),
                            text,
                        )
                        .with_note(note)
                        .with_redactions(m, entries),
                    );
                }
                EphemeralMention::Folder(raw) => {
                    let (Some(root), Some(excludes), Some(reader)) =
                        (root, excludes, reader.as_ref())
                    else {
                        continue;
                    };
                    if !opts.allow_project_files {
                        continue;
                    }
                    let Some(rel) = normalize_mention_path(raw, true) else {
                        continue;
                    };
                    if is_blocked_mention_path(&rel, true) || !excludes.allows(&rel) {
                        continue;
                    }
                    let prefix = format!("{rel}/");
                    let mut children: Vec<String> = if let Some(s) = st {
                        s.files
                            .iter()
                            .filter(|f| f.starts_with(&prefix))
                            .cloned()
                            .collect()
                    } else {
                        let folder_abs = root.join(&rel);
                        if !folder_abs.is_dir() {
                            continue;
                        }
                        let walked = files::walk_files(
                            &folder_abs,
                            files::MAX_WALK_FILES,
                            files::MAX_WALK_DEPTH,
                            cancel,
                        )?;
                        walked
                            .into_iter()
                            .map(|f| format!("{prefix}{f}"))
                            .filter(|f| !is_blocked_mention_path(f, false) && excludes.allows(f))
                            .collect()
                    };
                    children.sort();
                    if children.is_empty() {
                        continue;
                    }

                    let mut body = String::new();
                    let listed_count = children.len().min(MAX_FOLDER_LIST_ENTRIES);
                    for path in &children[..listed_count] {
                        body.push_str(path);
                        body.push('\n');
                    }
                    if children.len() > listed_count {
                        body.push_str(&format!(
                            "… (+{} more files)\n",
                            children.len() - listed_count
                        ));
                    }

                    let mut folder_masked = 0usize;
                    let mut folder_entries = Vec::new();
                    let mut previewed = 0usize;
                    for child in &children {
                        if previewed >= MAX_FOLDER_PREVIEW_FILES {
                            break;
                        }
                        if is_blocked_mention_path(child, false) || !excludes.allows(child) {
                            continue;
                        }
                        if let Some(raw_text) = reader.read_text(child, MAX_MENTION_FILE_BYTES) {
                            let snippet: String =
                                raw_text.chars().take(MAX_FOLDER_PREVIEW_CHARS).collect();
                            let (text, m, entries) = if opts.mask_secrets {
                                let r = redact_secrets_with_entries(&snippet);
                                (r.text, r.count, r.entries)
                            } else {
                                (snippet, 0, Vec::new())
                            };
                            folder_masked += m;
                            folder_entries.extend(entries);
                            body.push_str(&format!("\n--- {child} ---\n{text}\n"));
                            previewed += 1;
                        }
                    }

                    total_masked += folder_masked;
                    out.push(
                        Item::new(
                            &format!("mention:folder:{rel}"),
                            "mention",
                            &format!("@{rel}/"),
                            body.trim_end().to_owned(),
                        )
                        .with_note("ephemeral mention")
                        .with_redactions(folder_masked, folder_entries),
                    );
                }
                EphemeralMention::GitDiff => {
                    let (Some(root), Some(excludes)) = (root, excludes) else {
                        continue;
                    };
                    if !opts.allow_git || !is_git || has_git_diff {
                        continue;
                    }
                    let raw = self.run_combined_diff(root, &[], cancel)?;
                    if let Some(diff) = git::finalize_combined_diff(
                        root,
                        raw,
                        None,
                        level.diff_chars().max(5_000),
                        excludes,
                        opts.mask_secrets,
                        cancel,
                    )? {
                        total_masked += diff.masked;
                        out.push(
                            Item::new("mention:git-diff", "mention", "@git-diff", diff.text)
                                .with_note("ephemeral mention")
                                .with_redactions(diff.masked, diff.entries),
                        );
                    }
                }
                EphemeralMention::Url(raw) => {
                    let Ok(url) = url_mention::normalize_url_mention(raw) else {
                        continue;
                    };
                    let Some(cached) = self.get_cached_url(&url) else {
                        continue;
                    };
                    // Redige segredos ANTES de truncar para nunca expor um segredo cortado ao meio.
                    let (redacted, m, entries) = if opts.mask_secrets {
                        let r = redact_secrets_with_entries(&cached.markdown);
                        (r.text, r.count, r.entries)
                    } else {
                        (cached.markdown, 0, Vec::new())
                    };
                    let text = if redacted.chars().count() > url_mention::MAX_URL_MARKDOWN_CHARS {
                        let mut cut: String = redacted
                            .chars()
                            .take(url_mention::MAX_URL_MARKDOWN_CHARS)
                            .collect();
                        cut.push_str("\n…(truncated)");
                        cut
                    } else {
                        redacted
                    };
                    if text.trim().is_empty() {
                        continue;
                    }
                    total_masked += m;
                    out.push(
                        Item::new(
                            &format!("mention:url:{url}"),
                            "mention",
                            &format!("@{url}"),
                            text,
                        )
                        .with_note("ephemeral mention")
                        .with_redactions(m, entries),
                    );
                }
            }
        }

        Ok((out, total_masked))
    }
}

fn normalize_mention_path(raw: &str, is_folder: bool) -> Option<String> {
    let normalized = raw.trim().replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./").trim_start_matches('/');
    let trimmed = if is_folder {
        trimmed.trim_end_matches('/')
    } else {
        trimmed
    };
    if trimmed.is_empty() || trimmed.contains("..") {
        return None;
    }
    Some(trimmed.to_owned())
}

fn is_blocked_mention_path(rel: &str, is_folder: bool) -> bool {
    rel.contains("..")
        || files::is_sensitive(rel)
        || files::is_agent_config(rel)
        || files::is_personal_notes(rel)
        || (!is_folder && files::is_binary_path(rel))
}

impl Drop for ContextEngine {
    fn drop(&mut self) {
        if let Ok(map) = self.trigrams.get_mut() {
            for (_, _, bg) in map.values() {
                bg.cancel();
            }
        }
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
