//! Estado reativo compartilhado entre o Modo Flutuante e a Janela Completa.
//!
//! Há **um** `AppState` por janela: alternar de modo só muda a forma de desenhá-lo, então texto,
//! anexos, contexto marcado, histórico de desfazer e resultado sobrevivem à troca. Disco, git,
//! Credential Manager e HTTP rodam em segundo plano (`background_executor` / runtime do núcleo),
//! sempre com `CancellationToken`, e a UI nunca espera por eles.

use crate::backend::Backend;
use crate::engine::{DroppedAttachment, RedactionGroup};
use crate::i18n::{L, Lang, tx};
use crate::prefs::Prefs;
use crate::theme::ThemePref;
use gpui::{Context, EventEmitter, ListAlignment, ListState, SharedString, px};
use promptlens_core::attachments::{RedactedFileGuard, SavedAttachment};
use promptlens_core::cli_runner::DetectedCli;
use promptlens_core::context::secrets::RedactionEntry;
use promptlens_core::context::{
    CancellationToken, Capability, ContextBlock, IgnoreFilesInfo, Level,
};
use promptlens_core::fallback::{ErrorClass, StreamEvent, Telemetry};
use promptlens_core::presets::{KeySource, Profile};
use promptlens_core::prompts::Style;
use promptlens_core::providers::ModelInfo;
use promptlens_core::quick::{QuickLibrary, QuickScopeFilter, QuickSearchIndex};
use promptlens_core::rules::{Rule, Structure};
use promptlens_core::storage::history::{Entry, EntrySummary, Query};
use promptlens_core::storage::{
    Project, ProjectFilters, Settings, StorageError, SyncScope, normalize_project_key,
};
use promptlens_core::variables::Variables;
use promptlens_platform::traits::{FileOpener as _, PasteError, SecretError};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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
    filters: Option<(Vec<String>, Vec<String>)>,
}

/// Limpeza confirmada aguardando o fim da janela de desfazer antes de gravar no SQLite.
#[derive(Debug, Clone)]
pub struct PendingHistoryClear {
    pub id: u64,
    pub query: Query,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Floating,
    Workbench,
    /// Janela pequena, sempre por cima, encaixada num canto (recolhe numa aba com auto-ocultar).
    Mini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Improve,
    Quick,
    Models,
    Rules,
    History,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::Improve,
        Tab::Quick,
        Tab::Models,
        Tab::Rules,
        Tab::History,
        Tab::Settings,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Tab::Improve => "ui.nav_improve",
            Tab::Quick => "ui.nav_quick",
            Tab::Models => "ui.nav_models",
            Tab::Rules => "ui.nav_rules",
            Tab::History => "ui.nav_history",
            Tab::Settings => "ui.nav_settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesTab {
    Rules,
    Structures,
}

/// Modo rápido escolhido nas pills (`Auto`, `Bug Fix`...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickSel {
    Auto,
    Style(Style),
    Structure(String),
}

impl QuickSel {
    pub fn label_key(&self) -> &'static str {
        match self {
            QuickSel::Auto => "ui.mode_auto",
            QuickSel::Style(Style::Bugfix) => "ui.mode_bugfix",
            QuickSel::Style(Style::Refactor) => "ui.mode_refactor",
            QuickSel::Style(Style::Review) => "ui.mode_review",
            QuickSel::Structure(id) if id == "spec" => "ui.mode_sdd",
            _ => "ui.mode_auto",
        }
    }

    pub fn to_draft_str(&self) -> String {
        match self {
            QuickSel::Auto => "auto".to_string(),
            QuickSel::Style(style) => format!("style:{}", style.as_str()),
            QuickSel::Structure(id) => format!("structure:{id}"),
        }
    }

    pub fn from_draft_str(raw: &str) -> Self {
        let trimmed = raw.trim();
        if let Some(style) = trimmed.strip_prefix("style:") {
            Style::parse(style).map_or(QuickSel::Auto, QuickSel::Style)
        } else if let Some(id) = trimmed.strip_prefix("structure:")
            && !id.is_empty()
        {
            QuickSel::Structure(id.to_string())
        } else {
            QuickSel::Auto
        }
    }
}

/// As pills da barra flutuante, na ordem do Stitch.
pub fn quick_choices() -> Vec<QuickSel> {
    vec![
        QuickSel::Auto,
        QuickSel::Style(Style::Bugfix),
        QuickSel::Structure("spec".into()),
        QuickSel::Style(Style::Refactor),
        QuickSel::Style(Style::Review),
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    Gathering,
    Calling,
    Done,
    Failed {
        message: String,
        primary_class: Option<ErrorClass>,
        failed_profile_id: Option<String>,
    },
    Cancelled,
}

impl Phase {
    pub fn failed(message: impl Into<String>) -> Self {
        Self::Failed {
            message: message.into(),
            primary_class: None,
            failed_profile_id: None,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, Phase::Gathering | Phase::Calling)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Conn {
    Testing,
    Ok(u64),
    AuthRequired(String),
    Failed(String),
}

/// Um item do preview de contexto (com caixa de seleção).
#[derive(Debug, Clone, PartialEq)]
pub struct CtxEntry {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub note: Option<String>,
    pub chars: usize,
    pub pinned: bool,
    pub masked: bool,
    pub secrets_masked: usize,
    pub masked_secrets: Vec<RedactionEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FallbackLine {
    pub profile_id: String,
    pub from: String,
    pub reason: String,
    pub next_target: String,
}

/// Cadência de agrupamento de deltas de streaming para limitar repaints no GPUI.
pub const STREAM_BATCH_CADENCE: Duration = Duration::from_millis(30);

/// Cadência grossa para atualizar o cronômetro decorrido quando o stream está ocioso.
pub const STREAM_IDLE_CLOCK_CADENCE: Duration = Duration::from_millis(200);

/// Estado efêmero da resposta em transmissão ao vivo.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamingState {
    pub profile_id: String,
    pub model: String,
    pub text: String,
    pub started_at: std::time::Instant,
    pub truncated: bool,
}

/// Agrupa deltas em rajadas de 30 ms, liberando imediatamente `Started`, `Reset` e `Truncated`.
#[derive(Debug, Default)]
pub struct StreamBatcher {
    events: Vec<StreamEvent>,
    pending_delta: String,
    last_flush: Option<std::time::Instant>,
}

impl StreamBatcher {
    pub fn push(&mut self, event: StreamEvent, now: std::time::Instant) -> bool {
        match event {
            StreamEvent::Delta(chunk) => {
                self.pending_delta.push_str(&chunk);
                self.last_flush
                    .is_none_or(|t| now.saturating_duration_since(t) >= STREAM_BATCH_CADENCE)
            }
            StreamEvent::Reset => {
                self.pending_delta.clear();
                self.events.push(StreamEvent::Reset);
                true
            }
            other @ (StreamEvent::Started { .. } | StreamEvent::Truncated) => {
                self.flush_pending_delta();
                self.events.push(other);
                true
            }
        }
    }

    fn flush_pending_delta(&mut self) {
        if !self.pending_delta.is_empty() {
            let text = std::mem::take(&mut self.pending_delta);
            self.events.push(StreamEvent::Delta(text));
        }
    }

    pub fn has_pending(&self) -> bool {
        !self.events.is_empty() || !self.pending_delta.is_empty()
    }

    pub fn take_batch(&mut self, now: std::time::Instant) -> Vec<StreamEvent> {
        self.flush_pending_delta();
        if !self.events.is_empty() {
            self.last_flush = Some(now);
        }
        std::mem::take(&mut self.events)
    }
}

enum Race2<A, B> {
    First(A),
    Second(B),
}

async fn race2<A, B>(
    first: impl std::future::Future<Output = A>,
    second: impl std::future::Future<Output = B>,
) -> Race2<A, B> {
    let mut first = std::pin::pin!(first);
    let mut second = std::pin::pin!(second);
    std::future::poll_fn(|cx| {
        if let std::task::Poll::Ready(a) = first.as_mut().poll(cx) {
            return std::task::Poll::Ready(Race2::First(a));
        }
        if let std::task::Poll::Ready(b) = second.as_mut().poll(cx) {
            return std::task::Poll::Ready(Race2::Second(b));
        }
        std::task::Poll::Pending
    })
    .await
}

enum StreamConsumerAction {
    Batch(Vec<StreamEvent>),
    IdleTick,
}

async fn drive_stream_consumer<FTimer, TimerFut, FAction>(
    mut stream_rx: promptlens_core::stream::StreamReceiver,
    cancel: CancellationToken,
    mut make_timer: FTimer,
    mut on_action: FAction,
) where
    FTimer: FnMut(Duration) -> TimerFut,
    TimerFut: std::future::Future<Output = ()>,
    FAction: FnMut(StreamConsumerAction) -> bool,
{
    let mut batcher = StreamBatcher::default();
    loop {
        if cancel.is_cancelled() {
            break;
        }
        let timer_duration = if batcher.has_pending() {
            STREAM_BATCH_CADENCE
        } else {
            STREAM_IDLE_CLOCK_CADENCE
        };
        match race2(
            cancel.cancelled(),
            race2(stream_rx.recv(), make_timer(timer_duration)),
        )
        .await
        {
            Race2::First(()) => break,
            Race2::Second(Race2::First(None)) => {
                if batcher.has_pending() {
                    let batch = batcher.take_batch(std::time::Instant::now());
                    if !batch.is_empty() {
                        let _ = on_action(StreamConsumerAction::Batch(batch));
                    }
                }
                break;
            }
            Race2::Second(Race2::First(Some(first_ev))) => {
                let now = std::time::Instant::now();
                let mut flush_now = batcher.push(first_ev, now);
                let mut disconnected = false;
                loop {
                    match stream_rx.try_recv() {
                        Ok(ev) => {
                            if batcher.push(ev, now) {
                                flush_now = true;
                            }
                        }
                        Err(promptlens_core::stream::TryRecvError::Empty) => break,
                        Err(promptlens_core::stream::TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                if flush_now || (disconnected && batcher.has_pending()) {
                    let batch = batcher.take_batch(now);
                    if !batch.is_empty() && !on_action(StreamConsumerAction::Batch(batch)) {
                        break;
                    }
                }
                if disconnected || cancel.is_cancelled() {
                    break;
                }
            }
            Race2::Second(Race2::Second(())) => {
                if cancel.is_cancelled() {
                    break;
                }
                if batcher.has_pending() {
                    let batch = batcher.take_batch(std::time::Instant::now());
                    if !batch.is_empty() && !on_action(StreamConsumerAction::Batch(batch)) {
                        break;
                    }
                } else if !on_action(StreamConsumerAction::IdleTick) {
                    break;
                }
            }
        }
    }
}

/// Erro estruturado ao salvar dados locais ou segredos do sistema.
#[derive(Debug)]
pub enum SaveError {
    Storage(StorageError),
    Secret(SecretError),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Storage(e) => write!(f, "{e}"),
            Self::Secret(e) => write!(f, "{e}"),
        }
    }
}

impl From<StorageError> for SaveError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<SecretError> for SaveError {
    fn from(error: SecretError) -> Self {
        Self::Secret(error)
    }
}

/// Motivo de falha pós-fechamento no fluxo de colar de volta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteFailureReason {
    RestoreFocus(PasteError),
    FocusTimeout,
    KeysStillPressed,
    PasteCommand(PasteError),
}

impl PasteFailureReason {
    pub fn message(&self, lang: Lang) -> String {
        match self {
            Self::RestoreFocus(error) => {
                crate::i18n::format_paste_recovery_restore_focus(lang, error)
            }
            Self::FocusTimeout => tx(lang, "ui.paste_recovery_focus_timeout").to_string(),
            Self::KeysStillPressed => tx(lang, "ui.paste_recovery_keys_held").to_string(),
            Self::PasteCommand(error) => {
                crate::i18n::format_paste_recovery_paste_failed(lang, error)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Enhanced {
    pub text: String,
    pub original: String,
    pub model: String,
    pub profile_id: Option<String>,
    pub ms: u64,
    pub bypassed: bool,
    /// `true` quando o provedor parou por limite de tokens e o texto parcial foi preservado.
    pub truncated: bool,
    pub quick: QuickSel,
    /// `Some` quando outro modelo da cadeia respondeu depois de falhas.
    pub fell_back: Option<(Vec<FallbackLine>, String)>,
    pub secrets: usize,
    pub masked_labels: Vec<String>,
    pub redactions: Vec<RedactionGroup>,
    pub notes: Vec<String>,
    pub redacted_files: Vec<Arc<RedactedFileGuard>>,
    pub dropped_attachments: Vec<DroppedAttachment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UndoEntry {
    pub text: String,
    pub result: Option<Enhanced>,
}

struct EnhanceRun {
    backend: Arc<Backend>,
    generation: u64,
    cancel: CancellationToken,
    prompt: String,
    /// Texto exibido/registrado como original (difere de `prompt` ao continuar uma resposta truncada).
    original_prompt: String,
    profile_override: Option<String>,
    prior_result: Option<String>,
    refinement: Option<String>,
}

/// Snapshot inicial dos campos do modal de provedor para detectar alterações não salvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderDraftSnapshot {
    pub preset: String,
    pub label: String,
    pub model: String,
    pub base_url: String,
    pub command: String,
    pub custom_args: String,
    pub max_tokens: String,
    pub effort: Option<String>,
}

/// Rascunho do modal "Adicionar Provedor de IA" (os campos de texto vivem nas views).
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderDraft {
    pub editing: Option<String>,
    pub original_preset: Option<String>,
    pub preset: String,
    pub effort: Option<String>,
    pub conn: Option<Conn>,
    pub models: Vec<ModelInfo>,
    /// Chaves i18n da validação inline do modal (`None` = campo sem erro).
    pub url_error: Option<&'static str>,
    pub key_error: Option<&'static str>,
    pub model_error: Option<&'static str>,
    pub command_error: Option<&'static str>,
    pub max_tokens_error: Option<&'static str>,
    pub initial: ProviderDraftSnapshot,
}

impl ProviderDraft {
    /// Indica se algum campo do modal foi alterado em relação ao estado inicial.
    #[expect(
        clippy::too_many_arguments,
        reason = "compares all provider modal input fields against the initial snapshot"
    )]
    pub fn is_dirty(
        &self,
        label: &str,
        model: &str,
        base_url: &str,
        api_key: &str,
        command: &str,
        custom_args: &str,
        max_tokens: &str,
    ) -> bool {
        !api_key.is_empty()
            || self.preset != self.initial.preset
            || self.effort != self.initial.effort
            || label != self.initial.label
            || model != self.initial.model
            || base_url != self.initial.base_url
            || command != self.initial.command
            || custom_args != self.initial.custom_args
            || max_tokens != self.initial.max_tokens
    }
}

impl ProviderDraft {
    /// Só reaproveita segredo/chave do perfil editado enquanto o preset não mudou.
    pub fn keeps_original_preset(&self) -> bool {
        self.editing.is_some() && self.original_preset.as_deref() == Some(self.preset.as_str())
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
    pub attachments: Vec<SavedAttachment>,
    pub context: Vec<CtxEntry>,
    pub excluded: HashSet<String>,
    pub capabilities: Vec<Capability>,
    pub ignore_files: IgnoreFilesInfo,
    pub project_files: Vec<String>,
    pub context_busy: bool,
    preview: Option<(String, ContextBlock)>,
    ctx_gen: u64,
    ctx_cancel: Option<CancellationToken>,

    pub phase: Phase,
    pub stream: Option<StreamingState>,
    pub result: Option<Enhanced>,
    pub undo: Vec<UndoEntry>,
    pub(crate) enhance_gen: u64,
    cancel: Option<CancellationToken>,

    pub history: Vec<EntrySummary>,
    pub history_rows: Vec<HistoryRowMeta>,
    pub history_list: ListState,
    pub history_detail: Option<Entry>,
    pub history_query: String,
    pub history_project: Option<String>,
    pub history_model: Option<String>,
    pub history_projects: Vec<String>,
    pub history_models: Vec<String>,
    pub history_selected: Option<i64>,
    pub history_has_more: bool,
    pub history_loading_more: bool,
    pub history_match_count: i64,
    pub history_error: Option<HistoryError>,
    pub pending_history_clear: Option<PendingHistoryClear>,
    history_clear_gen: u64,
    history_gen: u64,
    history_detail_gen: u64,
    history_filters_dirty: bool,
    history_filters_gen: u64,

    projects_gen: u64,
    synced_gen: u64,
    profiles_gen: u64,
    settings_gen: u64,
    prefs_gen: u64,
    project_filters_gen: u64,

    pub conn: HashMap<String, Conn>,
    pub draft: Option<ProviderDraft>,
    draft_test_cancel: Option<CancellationToken>,
    draft_test_gen: u64,
    profile_test_cancels: HashMap<String, (u64, CancellationToken)>,
    profile_test_gen: u64,
    /// Variáveis vivas (`{{branch}}`, `{{workspace}}`) do projeto atual, sem o clipboard.
    pub live_vars: Variables,
    live_vars_gen: u64,
    /// Última seleção capturada de outra janela para expandir `{{selection}}`.
    pub captured_selection: Option<String>,
    /// Marca quando a sessão em memória já restaurou projeto/nível/modo rápido antes do `load()` terminar.
    pub session_hydrated: bool,
    /// Banner persistente exibido quando a janela é reaberta após falha ao colar de volta.
    pub paste_recovery: Option<PasteFailureReason>,
    /// Impede loops automáticos de reabertura: sessão reaberta só tenta colar por ação manual.
    pub paste_manual_retry_only: bool,
    /// Perfil escolhido inline no seletor de modelos (`Pop::Model`) para a próxima execução.
    pub active_profile_override: Option<String>,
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
        }
    }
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
}

impl SyncDomain {
    fn is_enabled(self, scope: SyncScope) -> bool {
        match self {
            Self::Rules => scope.rules,
            Self::Structures => scope.structures,
            Self::Quick => scope.quick_prompts,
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
            attachments: Vec::new(),
            context: Vec::new(),
            excluded: HashSet::new(),
            capabilities: Vec::new(),
            ignore_files: IgnoreFilesInfo::default(),
            project_files: Vec::new(),
            context_busy: false,
            preview: None,
            ctx_gen: 0,
            ctx_cancel: None,
            phase: Phase::Idle,
            stream: None,
            result: None,
            undo: Vec::new(),
            enhance_gen: 0,
            cancel: None,
            history: Vec::new(),
            history_rows: Vec::new(),
            history_list: ListState::new(0, ListAlignment::Top, px(HISTORY_LIST_OVERDRAW))
                .with_uniform_item_height(px(HISTORY_ROW_HEIGHT_HINT)),
            history_detail: None,
            history_query: String::new(),
            history_project: None,
            history_model: None,
            history_projects: Vec::new(),
            history_models: Vec::new(),
            history_selected: None,
            history_has_more: false,
            history_loading_more: false,
            history_match_count: 0,
            history_error: None,
            pending_history_clear: None,
            history_clear_gen: 0,
            history_gen: 0,
            history_detail_gen: 0,
            history_filters_dirty: true,
            history_filters_gen: 0,
            projects_gen: 0,
            synced_gen: 0,
            profiles_gen: 0,
            settings_gen: 0,
            prefs_gen: 0,
            project_filters_gen: 0,
            conn: HashMap::new(),
            draft: None,
            draft_test_cancel: None,
            draft_test_gen: 0,
            profile_test_cancels: HashMap::new(),
            profile_test_gen: 0,
            live_vars: Variables::default(),
            live_vars_gen: 0,
            captured_selection: None,
            session_hydrated: false,
            paste_recovery: None,
            paste_manual_retry_only: false,
            active_profile_override: None,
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
}

mod attachments;
mod background;
mod bootstrap;
mod context_preview;
mod enhance;
mod history;
mod models;
mod prefs;
mod project;
mod quick_prompts;
mod rules;
mod sync;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use enhance::build_continuation_prompt;
#[cfg(test)]
pub use models::{MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS, model_line};
pub use models::{ago, clamp_timeout_seconds, format_warnings};

use context_preview::filter_preview;
use models::attempt_reason;

impl Drop for AppState {
    fn drop(&mut self) {
        let _ = self.flush_pending_history_clear();
    }
}
