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
pub use format::{
    AttachedImage, as_material, build_user_message, escape_attr, fit_budget, format_project_context,
};

use files::Excludes;
use instructions::ScopedRule;
use secrets::redact_secrets_counted;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

/// TTL das partes estáticas (regras, árvore, stack...) e retenção máxima (4x).
pub const STATIC_TTL: Duration = Duration::from_millis(90_000);
pub const STATIC_KEEP: Duration = Duration::from_millis(360_000);
/// Orçamento de leitura de regras/README/"Always include" (`readProjectRules`).
pub const RULES_BUDGET: usize = 9000;
/// Exclusões padrão do `orca-plugin.json`.
pub const DEFAULT_EXCLUDES: &str = "dist/\nbuild/\nout/\ncoverage/\n*.lock\npackage-lock.json\npnpm-lock.yaml\n*.min.js\n*.map\n*.snap";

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
        }
    }

    pub fn with_note(mut self, note: &str) -> Self {
        self.note = Some(note.to_string());
        self
    }
}

/// Resumo de um item para a lista de caixas de seleção da UI.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectableItem {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub note: Option<String>,
    pub chars: usize,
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
}

impl ContextBlock {
    pub fn selectable(&self) -> Vec<SelectableItem> {
        self.items
            .iter()
            .map(|i| SelectableItem {
                id: i.id.clone(),
                kind: i.kind.clone(),
                label: i.label.clone(),
                note: i.note.clone(),
                chars: i.chars,
            })
            .collect()
    }

    /// `<project_context>…</project_context>` (vazio se não há itens).
    pub fn to_xml(&self) -> String {
        format_project_context(&self.items)
    }

    /// Acrescenta itens (ex.: arquivos escolhidos pela IA no `Max`) e reajusta ao orçamento.
    pub fn append_and_refit(&mut self, extra: Vec<Item>) {
        let budget = self.level.map_or(0, Level::budget);
        let mut all = std::mem::take(&mut self.items);
        all.extend(extra);
        self.items = fit_budget(all, budget);
    }
}

// ---------------------------------------------------------------------------
// Motor
// ---------------------------------------------------------------------------

struct Static {
    is_git: bool,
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

type CacheKey = (PathBuf, bool, String);

/// Mantém o cache das partes estáticas entre coletas.
#[derive(Default)]
pub struct ContextEngine {
    cache: Mutex<HashMap<CacheKey, (Instant, Arc<Static>)>>,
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

    /// Descarta o cache (use ao detectar mudança grande no projeto).
    pub fn clear_cache(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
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

    fn static_parts(
        &self,
        root: &Path,
        opts: &Options,
        cancel: &CancellationToken,
    ) -> Result<Arc<Static>, Cancelled> {
        let key: CacheKey = (
            root.to_path_buf(),
            opts.allow_git,
            format!(
                "{}\u{0}{}",
                opts.exclude_patterns.join("\n"),
                opts.always_include.join("\n")
            ),
        );
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            cache.retain(|_, (at, _)| at.elapsed() < STATIC_KEEP);
            if let Some((at, st)) = cache.get(&key)
                && at.elapsed() < STATIC_TTL
            {
                return Ok(Arc::clone(st));
            }
        }
        let st = Arc::new(build_static(root, opts, cancel)?);
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, (Instant::now(), Arc::clone(&st)));
        Ok(st)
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
                    let s = self.static_parts(root, opts, cancel)?;
                    is_git = s.is_git;
                    st = Some(s);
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
                    let files = ecosystem::personal_files(&home, cancel)?;
                    let (caps, m) = ecosystem::discover_capabilities(&home, &files, true, cancel)?;
                    masked += m;
                    Some((home, caps))
                }
                None => None,
            }
        } else {
            None
        };

        if let Some(st) = &st {
            capabilities = st.capabilities.clone();
        }
        if let Some((_, caps)) = &personal_caps {
            let known: HashSet<String> = capabilities
                .iter()
                .map(|c| format!("{}:{}", c.kind.as_str(), c.name.to_lowercase()))
                .collect();
            capabilities.extend(
                caps.iter()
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
                && let Some((item, m)) = ecosystem::read_capability_body(&base, cap_)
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
                let excludes = Excludes::compile(&opts.exclude_patterns);
                if let Some(b) = &branch {
                    let (specs, m) = ecosystem::find_branch_specs(root, b, &st.known, 4);
                    masked += m;
                    items.extend(specs);
                }
                let mut changed: HashSet<String> = HashSet::new();
                if is_git && opts.allow_git {
                    let (status, log) = std::thread::scope(|s| {
                        let log_handle = s.spawn(|| git::git_log(root, cancel));
                        let status = git::git_status(root, &excludes, cancel);
                        let log = log_handle.join().unwrap_or(Ok(None));
                        (status, log)
                    });
                    let status = status?;
                    let log = log?;
                    let should_diff = status.as_ref().is_none_or(|s| s.has_tracked_changes);
                    if let Some(status) = status {
                        changed.extend(status.changed);
                        let (text, m) = redact_secrets_counted(&status.text);
                        masked += m;
                        items.push(Item::new("git:status", "git", "git:status", text));
                    }
                    if let Some(log) = log {
                        let (text, m) = redact_secrets_counted(&log);
                        masked += m;
                        items.push(Item::new("git:log", "git", "git:log", text));
                    }
                    if should_diff
                        && let Some(diff) =
                            git::git_diff(root, level.diff_chars(), &excludes, cancel)?
                    {
                        masked += diff.masked;
                        items.push(Item::new("git:diff", "git", "git:diff", diff.text));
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
                    let rows: Vec<String> = opts.activity[start..]
                        .iter()
                        .map(|a| {
                            let (t, m) = redact_secrets_counted(a);
                            masked += m;
                            format!("- {}", t.chars().take(160).collect::<String>())
                        })
                        .collect();
                    items.push(Item::new(
                        "activity",
                        "activity",
                        "Recent agent activity",
                        rows.join("\n"),
                    ));
                }

                let (picked, m) = relevant_files(root, st, req, level, &changed, cancel)?;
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
                        .with_note("path-scoped rule"),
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
        Ok(ContextBlock {
            items,
            notes,
            root: root.map(|r| r.display().to_string()),
            capabilities,
            invoked_capability,
            secrets_masked: masked,
            level: Some(level),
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
            let (text, m) = redact_secrets_counted(&joined);
            masked += m;
            items.push(Item::new(
                "terminal",
                "terminal",
                &format!("Recent output: {}", t.title),
                text,
            ));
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
            let (masked_all, m) = redact_secrets_counted(&a.output);
            masked += m;
            let tail = split_lines(&masked_all, lines);
            let tail = if tail.chars().count() > max_chars {
                let skip = tail.chars().count() - max_chars;
                format!("…\n{}", tail.chars().skip(skip).collect::<String>())
            } else {
                tail
            };
            if !tail.is_empty() {
                items.push(Item::new(
                    &format!("session:{}", a.terminal_id),
                    "session",
                    &format!("Session: {}", a.title.as_deref().unwrap_or(&a.terminal_id)),
                    tail,
                ));
            }
        }
    }
    masked
}

fn build_static(
    root: &Path,
    opts: &Options,
    cancel: &CancellationToken,
) -> Result<Static, Cancelled> {
    let excludes = Excludes::compile(&opts.exclude_patterns);
    let is_git = opts.allow_git && git::is_git_repo(root, cancel)?;
    let listed = match if is_git {
        git::git_files(root, cancel)?
    } else {
        None
    } {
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
    let rules =
        instructions::read_project_rules(root, &known, &opts.always_include, RULES_BUDGET, cancel)?;
    let stack = stack::detect_stack(root, &known, &mcp);
    let (capabilities, cap_masked) = ecosystem::discover_capabilities(root, &known, false, cancel)?;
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
    Ok(Static {
        is_git,
        files: file_list,
        known,
        extras: rules.extras,
        rules: rules.rules,
        specs: rules.specs,
        scoped: rules.scoped,
        readme: rules.readme,
        stack: stack
            .text
            .map(|t| Item::new("stack", "stack", "Stack & commands", t)),
        catalog,
        tree,
        capabilities,
        masked: rules.masked + stack.masked + cap_masked,
    })
}

/// Arquivos relevantes por palavra-chave (Deep: 6, Max: 10), com trecho já mascarado.
fn relevant_files(
    root: &Path,
    st: &Static,
    req: &Request,
    level: Level,
    changed: &HashSet<String>,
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

    let reader = files::Reader::new(root);
    let targets = relevance::grep_targets(&keywords);
    let mut per_word: Vec<(relevance::Weighted, HashMap<String, usize>)> = targets
        .iter()
        .map(|t| (t.clone(), HashMap::new()))
        .collect();
    if !targets.is_empty() {
        let lowered: Vec<String> = targets.iter().map(|t| t.word.to_lowercase()).collect();
        // Quantas linhas de cada arquivo contêm cada palavra (equivale ao `grep -c -F -i`).
        let scan = |part: &[String]| -> Result<Vec<(String, Vec<usize>)>, Cancelled> {
            let mut out = Vec::new();
            for path in part {
                cancel.check()?;
                let Some(text) = reader.read_text(path, 200_000) else {
                    continue;
                };
                let text = text.to_lowercase();
                let counts: Vec<usize> = lowered
                    .iter()
                    .map(|w| {
                        // Avoid searching every line for terms absent from the entire file.
                        if !text.contains(w.as_str()) {
                            return 0;
                        }
                        text.lines().filter(|l| l.contains(w.as_str())).count()
                    })
                    .collect();
                if counts.iter().any(|&n| n > 0) {
                    out.push((path.clone(), counts));
                }
            }
            Ok(out)
        };
        type ScanResult = Result<Vec<(String, Vec<usize>)>, Cancelled>;
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .min(8);
        let results: Vec<ScanResult> = if pool.len() < 64 || threads < 2 {
            vec![scan(&pool)]
        } else {
            let chunk = pool.len().div_ceil(threads);
            std::thread::scope(|scope| {
                let handles: Vec<_> = pool
                    .chunks(chunk)
                    .map(|part| scope.spawn(|| scan(part)))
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
    let content = relevance::content_scores(&per_word, st.files.len());
    let scored = relevance::score_files(
        &pool,
        &keywords,
        &content,
        changed,
        relevance::prompt_mentions_tests(&req.prompt),
    );
    let mut items = Vec::new();
    let mut masked = 0usize;
    let words: Vec<String> = keywords.iter().map(|k| k.word.to_lowercase()).collect();
    for s in scored.into_iter().take(cap_n) {
        cancel.check()?;
        let Some(raw) = reader.read_text(&s.path, 200_000) else {
            continue;
        };
        // Mascarar ANTES de recortar o trecho.
        let (text, m) = secrets::redact_file_counted(&s.path, &raw);
        masked += m;
        let hits: Vec<usize> = text
            .lines()
            .enumerate()
            .filter(|(_, l)| {
                let l = l.to_lowercase();
                words
                    .iter()
                    .any(|w| !w.contains('/') && l.contains(w.as_str()))
            })
            .map(|(i, _)| i + 1)
            .take(6)
            .collect();
        let body = files::snippet(&text, &hits, level.snippet_chars());
        let note = if changed.contains(&s.path) {
            "changed file"
        } else {
            "keyword match"
        };
        items.push(Item::new(&format!("file:{}", s.path), "file", &s.path, body).with_note(note));
    }
    Ok((items, masked))
}

/// Cria itens `file` para caminhos escolhidos pelo modelo no nível `Max`
/// (`relevance::apply_picks` valida a lista antes).
pub fn picked_file_items(root: &Path, picks: &[String]) -> (Vec<Item>, usize) {
    let mut items = Vec::new();
    let mut masked = 0usize;
    for p in picks {
        let Some(raw) = files::read_text(root, p, 200_000) else {
            continue;
        };
        let (text, m) = secrets::redact_file_counted(p, &raw);
        masked += m;
        items.push(
            Item::new(
                &format!("file:{p}"),
                "file",
                p,
                files::snippet(&text, &[], 1800),
            )
            .with_note("picked by AI"),
        );
    }
    (items, masked)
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
