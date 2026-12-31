//! Estado reativo compartilhado entre o Modo Flutuante e a Janela Completa.
//!
//! Há **um** `AppState` por janela: alternar de modo só muda a forma de desenhá-lo, então texto,
//! anexos, contexto marcado, histórico de desfazer e resultado sobrevivem à troca. Disco, git,
//! Credential Manager e HTTP rodam em segundo plano (`background_executor` / runtime do núcleo),
//! sempre com `CancellationToken`, e a UI nunca espera por eles.

mod ab_compare;
mod agent;
mod agents;
mod attachments;
mod background;
mod bootstrap;
mod context_preview;
pub use context_preview::{normalize_custom_token_budget, parse_custom_token_budget_input};
mod enhance;
pub use enhance::Fidelity;
#[cfg(test)]
pub(crate) use enhance::should_check;
mod history;
mod history_clear;
mod models;
mod prefs;
mod project;
mod quick_prompts;
mod rules;
mod scope;
mod sync;
mod types;

pub use ab_compare::{AbCompareMode, AbCompareState, AbSlot, AbSlotId, AbSlotPhase, CompareBase};
pub use agent::{ActiveTurnHandle, AgentHubState, AgentSubTab};
use models::attempt_reason;
#[cfg(test)]
use models::model_line;
pub use models::{ago, format_warnings};
pub use rules::{EvalMode, LiveEvalRunState};
pub use scope::ScopePreviewState;
pub use types::*;

use crate::app::set_capture_selection;
use crate::backend::{
    Backend, FileStamp, RevalidationDelta, Snapshot, StorageFileStamps, StorageLoadWarning,
    SyncedDomains, level_from_str,
};
use crate::cache::{
    BackendLoad, cached_file_stamps, mutate_cached_snapshot, mutate_cached_stamps, request_backend,
    sync_cached_snapshot, sync_cached_stamps, track_history_clear_flush,
};
use crate::engine::{
    AbRunJob, AbSlotSpec, DroppedAttachment, DroppedAttachmentReason, PreparedAbJob,
    RedactionGroup, RedactionSource, RunJob, RunOutcome, prepare_ab_job, resolve_ab_slot_chain,
    run_ab_slot, run_ab_slot_with_chain, run_job, test_connection,
};
use crate::i18n::{L, Lang, trx, tx};
use crate::prefs::Prefs;
use crate::theme::ThemePref;
use gpui::{Context, EventEmitter, ListAlignment, ListState, SharedString, Task, px};
use promptlens_core::attachments::{
    AttachmentError, AttachmentStore, MAX_IMAGES, RedactedFileGuard, SavedAttachment,
    read_attachment_file,
};
use promptlens_core::cli_runner::{CliKind, DetectedCli};
use promptlens_core::context::secrets::RedactionEntry;
use promptlens_core::context::{
    CancellationToken, Capability, ContextBlock, ContextFormat, ContextFormatOptions,
    DEFAULT_EXCLUDES, EphemeralMention, IgnoreFilesInfo, Level, OmittedItem, Request,
    discover_workspace_mcp_configs,
};
use promptlens_core::eval_live::{
    LiveEvalOptions, LiveEvalProgress, LiveStructureEvalReport, compare_structures_live,
};
use promptlens_core::eval_structure::{
    EvalCase, EvalContext, OutputAssertionReport, OutputAssertions, StructureEvalReport,
    compare_structures, default_eval_cases, evaluate_output_assertions, merge_eval_cases,
    reference_eval_cases,
};
use promptlens_core::fallback::{
    Attempt, ErrorClass, FallbackOn, StreamEvent, Telemetry, classify_error,
};
use promptlens_core::fidelity::{FidelityReport, check_fidelity};
use promptlens_core::pipeline::EnhanceOutput;
use promptlens_core::presets::{
    KeySource, PRESETS, Profile, ProviderKind, detect_present_env_vars, preset_or_custom,
    secret_key_name,
};
use promptlens_core::prompts::{OptimizationTarget, Style, stitch_continuation};
use promptlens_core::providers::ModelInfo;
use promptlens_core::quick::{
    QuickFolder, QuickImportReport, QuickImportWarning, QuickImportWarningKind, QuickLibrary,
    QuickMergeReport, QuickPrompt, QuickScopeFilter, QuickSearchIndex, SLOT_COUNT,
    STARTER_PACK_VERSION, apply_quick_prompt_update, assign_slot, context_quality_starter_pack,
    export_espanso_yaml, export_quick_library_json, lookup_snippet_in_prompts,
    merge_imported_library, merge_imported_library_with_report, merge_starter_pack,
    parse_imported_snippets_with_report, resolve_slots, restore_quick_revision, sanitize_library,
    starter_pack,
};
use promptlens_core::rules::{
    Rule, Structure, applicable_rules, built_in_structures, find_structure, project_scope,
};
use promptlens_core::skills::origins::{
    EditorResolutionInput, InstructionOrigin, ResolvedEditor, editor_origins_changed,
    resolve_editor,
};
use promptlens_core::storage::history::{Entry, EntrySummary, History, NewEntry, Query};
use promptlens_core::storage::{
    CustomStyle, Project, ProjectFilters, SecretGuardTarget, Settings, Storage, StorageError,
    SyncScope, custom_style_tag, new_id, normalize_project_key, now_ms, sanitize_project_filters,
    write_text_atomic,
};
use promptlens_core::stream::stream_channel;
use promptlens_core::tools_mcp::{McpConfigStore, McpImportWarning, McpServerScope, McpTransport};
use promptlens_core::variables::{
    Variables, expand, expand_all, expand_structure, mentions_clipboard_with_snippets,
};
use promptlens_platform::autostart::{AutostartError, is_autostart_enabled, set_autostart};
use promptlens_platform::opener::OpenRequest;
use promptlens_platform::traits::{FileOpener as _, PasteError, SecretError, SecretStore};
use promptlens_platform::windows::{RegistryRunKey, WindowsFileOpener};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub const HISTORY_CLEAR_UNDO_SECS: u64 = 8;

/// Erro de armazenamento específico da aba Histórico (busca inicial ou paginação).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryError {
    Search(String),
    LoadMore(String),
}

impl HistoryError {
    pub fn message(&self) -> &str {
        match self {
            HistoryError::Search(msg) | HistoryError::LoadMore(msg) => msg,
        }
    }
}

/// Erro ao carregar o detalhe completo de uma entrada específica do histórico.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryDetailError {
    NotFound,
    Storage(String),
}

impl From<StorageError> for HistoryDetailError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::NotFound => Self::NotFound,
            other => Self::Storage(other.to_string()),
        }
    }
}

/// Resultado de aplicar uma resposta de carregamento de detalhe ao `AppState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HistoryDetailOutcome {
    Ignored,
    Loaded,
    Evicted { next: Option<i64> },
    Error,
}

/// Barreira leve para serializar consultas em segundo plano após um commit de limpeza pendente.
#[derive(Clone)]
struct HistoryClearBarrier {
    inner: Arc<(Mutex<Option<bool>>, Condvar)>,
}

impl HistoryClearBarrier {
    fn new() -> Self {
        Self {
            inner: Arc::new((Mutex::new(None), Condvar::new())),
        }
    }

    fn finish(&self, ok: bool) {
        let (lock, cvar) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(ok);
            cvar.notify_all();
        }
    }

    /// Aguarda na thread de segundo plano até o commit terminar; retorna `true` se concluiu sem erro.
    fn wait(&self) -> bool {
        let (lock, cvar) = &*self.inner;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        while guard.is_none() {
            guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
        guard.unwrap_or(false)
    }

    fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

struct HistoryClearGuard {
    barrier: HistoryClearBarrier,
}

impl HistoryClearGuard {
    fn new(barrier: HistoryClearBarrier) -> Self {
        Self { barrier }
    }

    fn complete(self, ok: bool) {
        self.barrier.finish(ok);
    }
}

impl Drop for HistoryClearGuard {
    fn drop(&mut self) {
        self.barrier.finish(false);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CommittedHistoryClearEffects {
    needs_refresh: bool,
    needs_detail: Option<i64>,
}

/// Classificação do estado vazio da lista de histórico em ordem de prioridade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryEmptyState {
    StorageError,
    NoFilterMatches,
    SavingDisabled,
    Empty,
}

/// Classifica o estado vazio da aba Histórico: erro > filtros sem resultado > salvamento desativado > vazio.
pub fn classify_history_empty_state(
    has_error: bool,
    has_active_filters: bool,
    save_history: bool,
) -> HistoryEmptyState {
    if has_error {
        HistoryEmptyState::StorageError
    } else if has_active_filters {
        HistoryEmptyState::NoFilterMatches
    } else if !save_history {
        HistoryEmptyState::SavingDisabled
    } else {
        HistoryEmptyState::Empty
    }
}

struct HistorySearchPage {
    entries: Vec<EntrySummary>,
    total_count: i64,
    matched_count: i64,
    filters: Option<(Vec<String>, Vec<String>, Vec<String>)>,
}

/// Limpeza confirmada aguardando o fim da janela de desfazer antes de gravar no SQLite.
#[derive(Debug, Clone)]
pub struct PendingHistoryClear {
    pub id: u64,
    pub query: Query,
    pub max_id: Option<i64>,
    pub scoped: bool,
    pub affected_count: i64,
    pub prev_history: Vec<EntrySummary>,
    pub prev_rows: Vec<HistoryRowMeta>,
    pub prev_selected: Option<i64>,
    pub prev_detail: Option<Entry>,
    pub prev_has_more: bool,
    pub prev_count: i64,
    pub prev_match_count: i64,
    pub prev_query: String,
    pub prev_project: Option<String>,
    pub prev_model: Option<String>,
    pub prev_style: Option<String>,
    pub prev_pinned_only: bool,
}

/// Estado em memória do cartão opcional "Leitor novo" (R13). Nunca é persistido.
#[derive(Debug, Clone, Default)]
pub struct FreshReaderUiState {
    pub busy: bool,
    pub output: Option<String>,
    pub error: Option<crate::engine::FreshReaderError>,
    pub for_text: String,
    pub(crate) generation: u64,
    pub(crate) cancel: Option<CancellationToken>,
}

impl FreshReaderUiState {
    pub fn clear(&mut self) {
        if let Some(token) = self.cancel.take() {
            token.cancel();
        }
        self.busy = false;
        self.output = None;
        self.error = None;
        self.for_text.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn has_content(&self) -> bool {
        self.busy || self.output.is_some() || self.error.is_some()
    }
}

/// Estado persistente de UI do sync entre máquinas (em andamento, último resultado e erro).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SyncUiState {
    pub in_flight: bool,
    pub last_synced_at: Option<String>,
    pub last_summary: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Default)]
pub struct ClarifyState {
    pub text: String,
    pub questions: Vec<promptlens_core::clarify::ClarifyQuestion>,
    pub dismissed_for: Option<String>,
    pub clarify_offered: u32,
    pub clarify_dismissed: u32,
}

impl ClarifyState {
    /// Mostra o cartão de clarificação em Mini, Flutuante e na aba Melhorar do Workbench.
    pub fn card_visible(mode: Mode, tab: Tab) -> bool {
        match mode {
            Mode::Mini | Mode::Floating => true,
            Mode::Workbench => tab == Tab::Improve,
        }
    }

    pub fn clear_if_text_changed(&mut self, current: &str) {
        if !self.questions.is_empty() && self.text != current {
            self.questions.clear();
            self.text.clear();
        }
        if self.dismissed_for.as_deref() != Some(current) {
            self.dismissed_for = None;
        }
    }
}

pub struct AppState {
    pub lang: Lang,
    pub theme: ThemePref,
    pub mode: Mode,
    /// Modo Mini: a janela está recolhida na aba do canto (só em runtime).
    pub mini_collapsed: bool,
    /// Modo Mini: há resultado ou erro recente aguardando revisão do usuário (bloqueia auto-ocultar).
    pub mini_review_pending: bool,
    pub tab: Tab,
    pub rules_tab: RulesTab,
    pub agent: AgentHubState,
    agents: Option<Arc<promptlens_core::agent_hub::AgentHub>>,
    agents_failed: bool,
    /// Cópia compartilhada das regras da biblioteca lida pelo fornecedor do `AgentHub` (S15).
    shared_rules: Arc<std::sync::RwLock<Vec<Rule>>>,

    pub backend: Option<Arc<Backend>>,
    pub loaded: bool,
    pub notice: Option<String>,
    notice_gen: u64,

    pub settings: Settings,
    pub prefs: Prefs,
    pub projects: Vec<Project>,
    pub project: Option<Project>,
    pub project_filters: HashMap<String, ProjectFilters>,
    pub profiles: Vec<Profile>,
    pub key_sources: HashMap<String, KeySource>,
    pub detected_env_vars: Vec<&'static str>,
    pub clis: Vec<DetectedCli>,
    pub telemetry: Telemetry,
    pub rules: Vec<Rule>,
    pub structures: Vec<Structure>,
    /// Quick Prompts e pastas (P5).
    pub quick_lib: QuickLibrary,
    /// Índice pré-normalizado para busca rápida de Quick Prompts.
    pub quick_search_index: QuickSearchIndex,
    /// Aba Quick Prompts: `true` = grade, `false` = lista.
    pub quick_grid: bool,
    /// Filtro de escopo da biblioteca na aba Quick Prompts.
    pub quick_library_scope: QuickScopeFilter,
    /// Modo Append: disparar um Quick Prompt anexa ao rascunho em vez de substituí-lo.
    pub append_mode: bool,
    pub history_count: i64,

    pub level: Level,
    pub quick: QuickSel,
    /// Modo de aplicação dinâmica de Skills no Melhorar (`Off` por padrão).
    pub improve_skill_mode: promptlens_core::skills::enhance::SkillSelectionMode,
    /// Modo do Enxame no Melhorar (`Off` por padrão); pode valer junto com Skills.
    pub improve_swarm_mode: promptlens_core::swarm::SwarmSelectionMode,
    pub attachments: Vec<SavedAttachment>,
    /// Menções `@` efêmeras anexadas apenas ao prompt atual (nunca persistidas em `always_include`).
    pub ephemeral_mentions: Vec<EphemeralMention>,
    /// Cache em memória (com TTL) de páginas web buscadas para menções `@url`.
    pub url_mention_cache: HashMap<String, UrlMentionState>,
    /// Cliente HTTP compartilhado para busca assíncrona de menções `@url`.
    pub(super) url_mention_fetcher: Option<promptlens_core::context::url::UrlMentionFetcher>,
    pub context: Vec<CtxEntry>,
    pub omitted_context: Vec<OmittedItem>,
    pub excluded: HashSet<String>,
    /// Revisão monotônica incrementada sempre que `context` ou `excluded` muda.
    pub context_revision: u64,
    pub context_export_format: ContextFormat,
    pub context_export_line_numbers: bool,
    pub context_compress_code: bool,
    pub custom_token_budget: Option<usize>,
    pub capabilities: Vec<Capability>,
    pub ignore_files: IgnoreFilesInfo,
    pub project_files: Vec<String>,
    pub project_accessible: bool,
    pub origins_preview_open: bool,
    previewed_origins: Option<(Option<String>, Vec<InstructionOrigin>)>,
    pub project_mention_index: ProjectMentionIndex,
    pub project_files_status: ProjectFilesLoadStatus,
    project_files_gen: u64,
    project_files_cancel: Option<CancellationToken>,
    pub context_busy: bool,
    preview: Option<(String, ContextBlock)>,
    ctx_gen: u64,
    ctx_cancel: Option<CancellationToken>,

    pub phase: Phase,
    pub stream: Option<StreamingState>,
    stream_continuation: Option<(String, String)>,
    pub result: Option<Enhanced>,
    pub fidelity: Option<Fidelity>,
    pub fresh_reader: FreshReaderUiState,
    pub clarify: ClarifyState,
    pub scope_preview: Option<ScopePreviewState>,
    pub undo: VecDeque<UndoEntry>,
    pub(crate) enhance_gen: u64,
    enhance_active_turn: Option<ActiveTurnHandle>,
    cancel: Option<CancellationToken>,

    pub history: Vec<EntrySummary>,
    pub history_rows: Vec<HistoryRowMeta>,
    pub history_list: ListState,
    pub history_detail: Option<Entry>,
    pub history_detail_error: Option<(i64, String)>,
    pub history_query: String,
    pub history_project: Option<String>,
    pub history_model: Option<String>,
    pub history_style: Option<String>,
    pub history_pinned_only: bool,
    pub history_projects: Vec<String>,
    pub history_models: Vec<String>,
    pub history_styles: Vec<String>,
    pub history_selected: Option<i64>,
    pub history_has_more: bool,
    pub history_loading_more: bool,
    pub history_match_count: i64,
    pub history_error: Option<HistoryError>,
    pub pending_history_clear: Option<PendingHistoryClear>,
    inflight_history_clear: Option<HistoryClearBarrier>,
    history_clear_gen: u64,
    history_gen: u64,
    history_detail_gen: u64,
    history_filters_dirty: bool,
    history_filters_gen: u64,

    projects_gen: u64,
    pub synced_gen: u64,
    pub sync_ui: SyncUiState,
    profiles_gen: u64,
    settings_gen: u64,
    prefs_gen: u64,
    project_filters_gen: u64,

    pub conn: HashMap<String, Conn>,
    /// Cache em memória (apenas na sessão atual) de catálogos por `(perfil, preset, base_url)`, com a data e hora da consulta.
    pub model_catalog_cache: HashMap<(String, String, String), (Vec<ModelInfo>, String)>,
    /// Revisão monotônica por catálogo em `model_catalog_cache` para invalidar caches de UI.
    pub model_catalog_revisions: HashMap<(String, String, String), u64>,
    pub draft: Option<ProviderDraft>,
    draft_test_cancel: Option<CancellationToken>,
    draft_test_gen: u64,
    profile_test_cancels: HashMap<String, (u64, CancellationToken)>,
    profile_test_gen: u64,
    /// Variáveis vivas (`{{branch}}`, `{{workspace}}`) do projeto atual, sem o clipboard.
    pub live_vars: Variables,
    live_vars_gen: u64,
    mcp_discovery_gen: u64,
    mcp_config_gen: u64,
    mcp_connect_gens: BTreeMap<String, u64>,
    /// Última seleção capturada de outra janela para expandir `{{selection}}`.
    pub captured_selection: Option<String>,
    /// Marca quando a sessão em memória já restaurou projeto/nível/modo rápido antes do `load()` terminar.
    pub session_hydrated: bool,
    /// Banner persistente exibido quando a janela é reaberta após falha ao colar de volta.
    pub paste_recovery: Option<PasteFailureReason>,
    /// Banner persistente exibido na aba Quick Prompts quando a última importação gerou avisos.
    pub quick_import_warnings: Option<QuickImportWarningSummary>,
    /// Impede loops automáticos de reabertura: sessão reaberta só tenta colar por ação manual.
    pub paste_manual_retry_only: bool,
    /// Perfil escolhido inline no seletor de modelos (`Pop::Model`) para a próxima execução.
    pub active_profile_override: Option<String>,
    /// Eixo e seleções da comparação A/B inline no Workbench (Modelos, Estilo ou Estrutura).
    pub ab_mode: AbCompareMode,
    pub ab_model_a: Option<String>,
    pub ab_model_b: Option<String>,
    pub ab_style_a: Option<Style>,
    pub ab_style_b: Option<Style>,
    pub ab_struct_a: Option<String>,
    pub ab_struct_b: Option<String>,
    /// Estado da comparação A/B ativa (dois slots paralelos com cancelamento independente).
    pub ab_compare: Option<AbCompareState>,
    /// Asserções determinísticas de saída ativas para a próxima comparação A/B.
    pub ab_assertions: OutputAssertions,
    /// ID de um `EvalCase` selecionado como preset de asserções no A/B (`None` = manual/nenhum).
    pub ab_assertions_case_id: Option<String>,
    /// Entradas do histórico SQLite com o mesmo prompt original para o seletor de base de comparação.
    pub compare_history_matches: Vec<Entry>,
    pub compare_history_for: Option<String>,
    compare_history_gen: u64,
    /// Base ativa no painel "Ver alterações".
    pub compare_base: CompareBase,
    /// Estruturas selecionadas para avaliação em Regras & Estruturas -> Estruturas.
    pub eval_mode: EvalMode,
    pub eval_profile_id: Option<String>,
    pub eval_struct_a: Option<String>,
    pub eval_struct_b: Option<String>,
    pub eval_cases: Vec<EvalCase>,
    eval_cases_gen: u64,
    pub eval_report: Option<(StructureEvalReport, StructureEvalReport)>,
    pub eval_live_run: Option<LiveEvalRunState>,
    eval_live_gen: u64,
}

/// Estado do carregamento assíncrono da lista de arquivos do projeto para `@`-menções.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProjectFilesLoadStatus {
    #[default]
    Idle,
    Loading,
    Loaded,
}

/// Parâmetros de uma varredura assíncrona de arquivos do projeto iniciada por `begin_project_files_scan`.
pub(crate) struct ProjectFilesScanRequest {
    pub(crate) generation: u64,
    pub(crate) cancel: CancellationToken,
    pub(crate) root: PathBuf,
    pub(crate) expected_key: Option<String>,
    pub(crate) excludes: Vec<String>,
}

/// Pasta ancestral pré-normalizada para autocomplete de `@`-menções.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionFolderEntry {
    pub path: String,
    pub lower: String,
}

/// Arquivo do workspace pré-normalizado para autocomplete de `@`-menções.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionFileEntry {
    pub path: String,
    pub lower: String,
    pub basename_offset: usize,
}

/// Índice pré-normalizado de pastas e arquivos do projeto para busca rápida de `@`-menções.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectMentionIndex {
    pub version: u64,
    pub folders: Vec<MentionFolderEntry>,
    pub files: Vec<MentionFileEntry>,
}

impl ProjectMentionIndex {
    pub fn from_files(files: &[String], version: u64) -> Self {
        let mut folder_set = std::collections::BTreeSet::new();
        let mut indexed_files = Vec::with_capacity(files.len());
        for file in files {
            let mut rest = file.as_str();
            while let Some((dir, _)) = rest.rsplit_once('/') {
                if !dir.is_empty() {
                    folder_set.insert(dir);
                }
                rest = dir;
            }
            let basename_offset = file.rfind('/').map_or(0, |idx| idx + 1);
            indexed_files.push(MentionFileEntry {
                path: file.clone(),
                lower: file.to_ascii_lowercase(),
                basename_offset,
            });
        }
        let folders = folder_set
            .into_iter()
            .map(|dir| MentionFolderEntry {
                path: dir.to_owned(),
                lower: dir.to_ascii_lowercase(),
            })
            .collect();
        Self {
            version,
            folders,
            files: indexed_files,
        }
    }
}

/// Overscan vertical (px) usado pela lista virtualizada do Histórico.
pub const HISTORY_LIST_OVERDRAW: f32 = 240.;
/// Altura estimada por linha do Histórico para dimensionar a barra de rolagem e revelar itens fora da tela.
pub const HISTORY_ROW_HEIGHT_HINT: f32 = 76.;
/// Número máximo de escalares Unicode na prévia de cada linha do Histórico.
pub const HISTORY_PREVIEW_MAX_CHARS: usize = 90;

/// Metadados de exibição pré-computados por entrada do histórico (evita trabalho por frame).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRowMeta {
    pub preview: SharedString,
    pub project_label: SharedString,
    pub model: SharedString,
    pub pinned: bool,
}

impl HistoryRowMeta {
    pub fn from_entry(entry: &EntrySummary, no_project_label: &SharedString) -> Self {
        let project_label = match &entry.project {
            Some(_) => SharedString::from(crate::views::history::project_name(
                &entry.project,
                no_project_label.as_ref(),
            )),
            None => no_project_label.clone(),
        };
        Self {
            preview: SharedString::from(crate::views::history::short(
                &entry.original_preview,
                HISTORY_PREVIEW_MAX_CHARS,
            )),
            project_label,
            model: SharedString::from(entry.model.clone()),
            pinned: entry.pinned,
        }
    }
}

/// Formato de exportação standalone de Quick Prompts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickExportFormat {
    Json,
    Yaml,
}

/// O que o botão de sync faz.
#[derive(Debug, Clone)]
pub enum SyncAction {
    /// Puxa e empurra o arquivo configurado.
    Now,
    /// Grava o estado local num arquivo escolhido.
    Export(PathBuf),
    /// Traz os itens mais novos de um arquivo escolhido.
    Import(PathBuf),
}

/// `{{clipboard}}` aparece no texto? (só então o clipboard é lido)
/// O que fazer com a semeadura automática da cadeia ao carregar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedPlan {
    /// Nada a fazer.
    Skip,
    /// Já há perfis: só registra que a cadeia existe.
    MarkSeeded,
    /// Cadeia vazia e CLIs detectadas: adiciona-as.
    Seed,
}

pub fn seed_plan(
    has_profiles: bool,
    has_clis: bool,
    already_seeded: bool,
    user_emptied: bool,
) -> SeedPlan {
    if has_profiles {
        return if already_seeded {
            SeedPlan::Skip
        } else {
            SeedPlan::MarkSeeded
        };
    }
    // `already_seeded` sozinho não basta para pular: pode ter sido gravado por uma execução que
    // não achou nenhuma CLI.
    if has_clis && !user_emptied {
        SeedPlan::Seed
    } else {
        SeedPlan::Skip
    }
}

pub fn mentions_clipboard(text: &str) -> bool {
    text.contains("{{")
        && text
            .to_ascii_lowercase()
            .replace(' ', "")
            .contains("{{clipboard}}")
}

/// Eventos para a view raiz (efeitos que precisam de `Window`).
#[derive(Debug, Clone, PartialEq)]
pub enum StateEvent {
    /// Texto novo para o composer (reutilizar do histórico, desfazer...).
    SetComposer(String),
    /// O tema ou o idioma mudaram (reaplicar tema do gpui-component).
    Appearance,
    /// Configurações lidas do disco (preencher os campos de texto da aba Configurações).
    Loaded,
    /// Uma melhoria começou: a view raiz reconcilia o foco quando o composer é desmontado.
    EnhanceStarted,
    /// Uma melhoria terminou (sucesso, erro ou cancelamento): o Modo Mini pode reavaliar o auto-ocultar.
    EnhanceFinished,
    /// Usuário tentou melhorar sem nenhum provedor ativo: abrir o Workbench em Modelos com o modal aberto.
    OpenProviderSetup,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SyncDomain {
    Rules,
    Structures,
    Quick,
    ProjectFilters,
}

impl SyncDomain {
    fn is_enabled(self, scope: SyncScope) -> bool {
        match self {
            Self::Rules => scope.rules,
            Self::Structures => scope.structures,
            Self::Quick => scope.quick_prompts,
            Self::ProjectFilters => scope.any(),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct RevalidationEffects {
    changed: bool,
    appearance_changed: bool,
    inputs_changed: bool,
    clis_changed: bool,
    context_filters_changed: bool,
}

#[derive(Clone, Copy)]
struct RevalidationGens {
    settings: u64,
    prefs: u64,
    projects: u64,
    project_filters: u64,
    profiles: u64,
    synced: u64,
    eval_cases: u64,
    mcp_config: u64,
}

impl EventEmitter<StateEvent> for AppState {}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
impl AppState {
    pub fn new() -> Self {
        Self {
            lang: Lang::PtBr,
            theme: ThemePref::Dark,
            mode: Mode::Floating,
            mini_collapsed: false,
            mini_review_pending: false,
            tab: Tab::Improve,
            rules_tab: RulesTab::Rules,
            agent: AgentHubState::new(),
            agents: None,
            agents_failed: false,
            shared_rules: Arc::new(std::sync::RwLock::new(Vec::new())),
            backend: None,
            loaded: false,
            notice: None,
            notice_gen: 0,
            settings: Settings::default(),
            prefs: Prefs::default(),
            projects: Vec::new(),
            project: None,
            project_filters: HashMap::new(),
            profiles: Vec::new(),
            key_sources: HashMap::new(),
            detected_env_vars: Vec::new(),
            clis: Vec::new(),
            telemetry: Telemetry::default(),
            rules: Vec::new(),
            structures: Vec::new(),
            quick_lib: QuickLibrary::default(),
            quick_search_index: QuickSearchIndex::default(),
            quick_grid: true,
            quick_library_scope: QuickScopeFilter::All,
            append_mode: false,
            history_count: 0,
            level: Level::Standard,
            quick: QuickSel::Auto,
            improve_skill_mode: promptlens_core::skills::enhance::SkillSelectionMode::Off,
            improve_swarm_mode: promptlens_core::swarm::SwarmSelectionMode::Off,
            attachments: Vec::new(),
            ephemeral_mentions: Vec::new(),
            url_mention_cache: HashMap::new(),
            url_mention_fetcher: None,
            context: Vec::new(),
            omitted_context: Vec::new(),
            excluded: HashSet::new(),
            context_revision: 0,
            context_export_format: ContextFormat::Xml,
            context_export_line_numbers: false,
            context_compress_code: false,
            custom_token_budget: None,
            capabilities: Vec::new(),
            ignore_files: IgnoreFilesInfo::default(),
            project_files: Vec::new(),
            project_accessible: true,
            origins_preview_open: false,
            previewed_origins: None,
            project_mention_index: ProjectMentionIndex::default(),
            project_files_status: ProjectFilesLoadStatus::Idle,
            project_files_gen: 0,
            project_files_cancel: None,
            context_busy: false,
            preview: None,
            ctx_gen: 0,
            ctx_cancel: None,
            phase: Phase::Idle,
            stream: None,
            stream_continuation: None,
            result: None,
            fidelity: None,
            fresh_reader: FreshReaderUiState::default(),
            clarify: ClarifyState::default(),
            scope_preview: None,
            undo: VecDeque::new(),
            enhance_gen: 0,
            enhance_active_turn: None,
            cancel: None,
            history: Vec::new(),
            history_rows: Vec::new(),
            history_list: ListState::new(0, ListAlignment::Top, px(HISTORY_LIST_OVERDRAW))
                .with_uniform_item_height(px(HISTORY_ROW_HEIGHT_HINT)),
            history_detail: None,
            history_detail_error: None,
            history_query: String::new(),
            history_project: None,
            history_model: None,
            history_style: None,
            history_pinned_only: false,
            history_projects: Vec::new(),
            history_models: Vec::new(),
            history_styles: Vec::new(),
            history_selected: None,
            history_has_more: false,
            history_loading_more: false,
            history_match_count: 0,
            history_error: None,
            pending_history_clear: None,
            inflight_history_clear: None,
            history_clear_gen: 0,
            history_gen: 0,
            history_detail_gen: 0,
            history_filters_dirty: true,
            history_filters_gen: 0,
            projects_gen: 0,
            synced_gen: 0,
            sync_ui: SyncUiState::default(),
            profiles_gen: 0,
            settings_gen: 0,
            prefs_gen: 0,
            project_filters_gen: 0,
            conn: HashMap::new(),
            model_catalog_cache: HashMap::new(),
            model_catalog_revisions: HashMap::new(),
            draft: None,
            draft_test_cancel: None,
            draft_test_gen: 0,
            profile_test_cancels: HashMap::new(),
            profile_test_gen: 0,
            live_vars: Variables::default(),
            live_vars_gen: 0,
            mcp_discovery_gen: 0,
            mcp_config_gen: 0,
            mcp_connect_gens: BTreeMap::new(),
            captured_selection: None,
            session_hydrated: false,
            paste_recovery: None,
            quick_import_warnings: None,
            paste_manual_retry_only: false,
            active_profile_override: None,
            ab_mode: AbCompareMode::Models,
            ab_model_a: None,
            ab_model_b: None,
            ab_style_a: None,
            ab_style_b: None,
            ab_struct_a: None,
            ab_struct_b: None,
            ab_compare: None,
            ab_assertions: OutputAssertions::default(),
            ab_assertions_case_id: None,
            compare_history_matches: Vec::new(),
            compare_history_for: None,
            compare_history_gen: 0,
            compare_base: CompareBase::Original,
            eval_mode: EvalMode::Offline,
            eval_profile_id: None,
            eval_struct_a: None,
            eval_struct_b: None,
            eval_cases: default_eval_cases(),
            eval_cases_gen: 0,
            eval_report: None,
            eval_live_run: None,
            eval_live_gen: 0,
        }
    }

    /// Geração atual do ciclo de melhoria (incrementada a cada nova requisição ou cancelamento).
    pub fn enhance_gen(&self) -> u64 {
        self.enhance_gen
    }

    /// `true` quando há resultado pronto para exibição (incluindo resultado anterior restaurado após cancelar).
    pub fn has_visible_result(&self) -> bool {
        self.result.is_some() && matches!(self.phase, Phase::Done | Phase::Cancelled)
    }

    /// Classificação unificada da fase para o auto-scroll do modo empilhado (< 960px).
    pub(crate) fn stacked_phase_kind(&self) -> crate::views::improve::StackedPhaseKind {
        crate::views::improve::StackedPhaseKind::from_state(
            &self.phase,
            self.has_visible_result(),
            self.ab_compare.as_ref(),
        )
    }

    /// Resultado visível para exibição ou entrega (`None` em `Phase::Failed`, `Idle`, etc.).
    pub fn visible_result(&self) -> Option<&Enhanced> {
        self.result.as_ref().filter(|_| self.has_visible_result())
    }

    /// Volta do resultado visível para o composer sem destruir `result` nem `undo`.
    pub fn return_to_input_state(&mut self) -> bool {
        if !self.has_visible_result() {
            return false;
        }
        self.mini_review_pending = false;
        self.phase = Phase::Idle;
        true
    }

    /// Perfil ativo selecionado (override da sessão ou preferido salvo nas configurações).
    pub fn active_profile_id(&self) -> Option<&str> {
        self.active_profile_override
            .as_deref()
            .or(self.settings.preferred_profile_id.as_deref())
    }

    /// Atualiza o perfil ativo selecionado no popover sem disparar uma melhoria imediata.
    pub fn set_active_profile_override(
        &mut self,
        profile_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.active_profile_override == profile_id {
            return;
        }
        self.active_profile_override = profile_id;
        cx.notify();
    }

    /// Sai de `Phase::Failed`: restaura `Phase::Done` quando há resultado anterior ou `Phase::Idle`.
    pub fn dismiss_error_state(&mut self) -> bool {
        if !matches!(self.phase, Phase::Failed { .. }) {
            return false;
        }
        self.mini_review_pending = false;
        self.phase = if self.result.is_some() {
            Phase::Done
        } else {
            Phase::Idle
        };
        true
    }

    pub fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        if self.dismiss_error_state() {
            cx.notify();
        }
    }

    /// Limpa o alerta persistente de recuperação de colagem.
    pub fn clear_paste_recovery(&mut self) -> bool {
        let had = self.paste_recovery.is_some() || self.paste_manual_retry_only;
        self.paste_recovery = None;
        self.paste_manual_retry_only = false;
        had
    }

    pub fn l(&self) -> L {
        L(self.lang)
    }

    pub fn project_name(&self) -> String {
        self.project.as_ref().map_or_else(
            || tx(self.lang, "context.no_project").to_string(),
            |p| p.name.clone(),
        )
    }

    pub fn project_path(&self) -> Option<PathBuf> {
        self.project.as_ref().map(|p| PathBuf::from(&p.path))
    }

    pub fn project_key(&self) -> Option<String> {
        self.project.as_ref().map(|p| {
            if !p.key.is_empty() {
                p.key.clone()
            } else {
                normalize_project_key(Path::new(&p.path))
            }
        })
    }

    pub fn bump_context_revision(&mut self) {
        self.context_revision = self.context_revision.wrapping_add(1);
    }

    // ------------------------------------------------------------------------------------
    // Segundo plano
}

fn should_reuse_cached_preview(
    prior_result: Option<&str>,
    refinement: Option<&str>,
    continuation: bool,
) -> bool {
    prior_result.is_some() && (refinement.is_some() || continuation)
}

fn ingest_attachment_paths(
    storage: &Storage,
    paths: &[PathBuf],
    existing_images: usize,
) -> Result<Vec<SavedAttachment>, AttachmentError> {
    let store = AttachmentStore::new(storage);
    let mut files = Vec::new();
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let name = path
            .file_name()
            .map_or_else(|| "attachment".into(), |n| n.to_string_lossy().into_owned());
        let bytes = read_attachment_file(path)?;
        files.push((name, bytes));
    }
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    store.save_all_with_existing_images(&refs, existing_images)
}

fn ingest_attachment_bytes(
    storage: &Storage,
    name: &str,
    bytes: &[u8],
    existing_images: usize,
) -> Result<Vec<SavedAttachment>, AttachmentError> {
    AttachmentStore::new(storage)
        .save_with_existing_images(name, bytes, existing_images)
        .map(|a| vec![a])
}

fn remove_rejected_attachments(storage: &Storage, rejected: &[SavedAttachment]) {
    let store = AttachmentStore::new(storage);
    for item in rejected {
        store.remove(item);
    }
}

pub const MIN_TIMEOUT_SECONDS: u64 = 5;
pub const MAX_TIMEOUT_SECONDS: u64 = 600;

pub fn clamp_timeout_seconds(seconds: u64) -> u64 {
    seconds.clamp(MIN_TIMEOUT_SECONDS, MAX_TIMEOUT_SECONDS)
}

/// Monta o prompt de continuação preservando o pedido original e o rascunho parcial gerado.
#[cfg(test)]
pub fn build_continuation_prompt(lang: Lang, original: &str, partial: &str) -> String {
    match lang {
        Lang::PtBr => format!(
            "Continue e conclua o prompt estruturado abaixo a partir de onde ele foi interrompido pelo limite de tokens, preservando todo o conteúdo já produzido e mantendo a mesma estrutura.\n\nPedido original:\n{original}\n\nRascunho parcial preservado:\n{partial}"
        ),
        Lang::En => format!(
            "Continue and finish the structured prompt below from where it stopped at the token limit, preserving all content already produced and keeping the same structure.\n\nOriginal request:\n{original}\n\nPreserved partial draft:\n{partial}"
        ),
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.fresh_reader.clear();
        let _ = self.flush_pending_history_clear();
    }
}

/// Estado de busca assíncrona de uma menção `@url` no cache em memória.
#[derive(Debug, Clone)]
pub enum UrlMentionState {
    Loading,
    Ready {
        item: promptlens_core::context::Item,
        fetched_at: Instant,
    },
    Failed(String),
}

fn filter_preview(block: &mut ContextBlock, excluded: &HashSet<String>) {
    block.items.retain(|item| !excluded.contains(&item.id));
    block.secrets_masked = block.items.iter().map(|item| item.secrets_masked).sum();
}

#[cfg(test)]
mod tests;
