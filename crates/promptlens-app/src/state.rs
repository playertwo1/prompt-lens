//! Estado reativo compartilhado entre o Modo Flutuante e a Janela Completa.
//!
//! Há **um** `AppState` por janela: alternar de modo só muda a forma de desenhá-lo, então texto,
//! anexos, contexto marcado, histórico de desfazer e resultado sobrevivem à troca. Disco, git,
//! Credential Manager e HTTP rodam em segundo plano (`background_executor` / runtime do núcleo),
//! sempre com `CancellationToken`, e a UI nunca espera por eles.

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
    AbRunJob, DroppedAttachment, DroppedAttachmentReason, RedactionGroup, RedactionSource, RunJob,
    RunOutcome, prepare_ab_job, run_ab_slot, run_job, test_connection,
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
    CancellationToken, Capability, ContextBlock, DEFAULT_EXCLUDES, IgnoreFilesInfo, Level, Request,
};
use promptlens_core::eval_structure::{StructureEvalReport, compare_structures};
use promptlens_core::fallback::{
    Attempt, ErrorClass, FallbackOn, StreamEvent, Telemetry, classify_error,
};
use promptlens_core::pipeline::EnhanceOutput;
use promptlens_core::presets::{
    KeySource, PRESETS, Profile, ProviderKind, detect_present_env_vars, preset_or_custom,
    secret_key_name,
};
use promptlens_core::prompts::{Style, stitch_continuation};
use promptlens_core::providers::ModelInfo;
use promptlens_core::quick::{
    QuickFolder, QuickLibrary, QuickPrompt, QuickScopeFilter, QuickSearchIndex, SLOT_COUNT,
    assign_slot, export_espanso_yaml, export_quick_library_json, merge_imported_library,
    merge_starter_pack, parse_imported_snippets, resolve_slots, sanitize_library, starter_pack,
};
use promptlens_core::rules::{
    Rule, Structure, applicable_rules, built_in_structures, find_structure, project_scope,
};
use promptlens_core::storage::history::{Entry, EntrySummary, History, NewEntry, Query};
use promptlens_core::storage::{
    Project, ProjectFilters, SecretGuardTarget, Settings, Storage, StorageError, SyncScope, new_id,
    normalize_project_key, now_ms, sanitize_project_filters, write_text_atomic,
};
use promptlens_core::stream::stream_channel;
use promptlens_core::variables::{Variables, expand, expand_all, expand_structure};
use promptlens_platform::autostart::{AutostartError, is_autostart_enabled, set_autostart};
use promptlens_platform::opener::OpenRequest;
use promptlens_platform::traits::{FileOpener as _, PasteError, SecretError, SecretStore};
use promptlens_platform::windows::{RegistryRunKey, WindowsFileOpener};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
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
    OnlineModelsDisabled,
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
    pub content: String,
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

impl Enhanced {
    /// Estimativa aproximada de memória (stack + heap) usada por este resultado.
    pub(crate) fn approx_bytes(&self) -> usize {
        let mut bytes = std::mem::size_of::<Self>()
            .saturating_add(self.text.len())
            .saturating_add(self.original.len())
            .saturating_add(self.model.len())
            .saturating_add(self.profile_id.as_ref().map_or(0, String::len));
        if let QuickSel::Structure(id) = &self.quick {
            bytes = bytes.saturating_add(id.len());
        }
        if let Some((lines, winner)) = &self.fell_back {
            bytes = bytes.saturating_add(winner.len());
            for line in lines {
                bytes = bytes
                    .saturating_add(std::mem::size_of::<FallbackLine>())
                    .saturating_add(line.profile_id.len())
                    .saturating_add(line.from.len())
                    .saturating_add(line.reason.len())
                    .saturating_add(line.next_target.len());
            }
        }
        for label in &self.masked_labels {
            bytes = bytes
                .saturating_add(std::mem::size_of::<String>())
                .saturating_add(label.len());
        }
        for group in &self.redactions {
            bytes = bytes
                .saturating_add(std::mem::size_of::<RedactionGroup>())
                .saturating_add(match &group.source {
                    RedactionSource::Attachment(s) | RedactionSource::Context(s) => s.len(),
                    _ => 0,
                })
                .saturating_add(
                    group
                        .entries
                        .len()
                        .saturating_mul(std::mem::size_of::<RedactionEntry>()),
                );
        }
        for note in &self.notes {
            bytes = bytes
                .saturating_add(std::mem::size_of::<String>())
                .saturating_add(note.len());
        }
        for dropped in &self.dropped_attachments {
            bytes = bytes
                .saturating_add(std::mem::size_of::<DroppedAttachment>())
                .saturating_add(dropped.name.len())
                .saturating_add(dropped.path.len())
                .saturating_add(match &dropped.reason {
                    DroppedAttachmentReason::Io(msg) => msg.len(),
                    _ => 0,
                });
        }
        bytes
    }
}

impl UndoEntry {
    /// Estimativa aproximada de memória (stack + heap) usada por esta entrada de desfazer.
    pub(crate) fn approx_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            .saturating_add(self.text.len())
            .saturating_add(self.result.as_ref().map_or(0, Enhanced::approx_bytes))
    }
}

/// Base selecionada no painel "Ver alterações" (Original, versão da sessão ou histórico SQLite).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CompareBase {
    #[default]
    Original,
    Undo(usize),
    History(i64),
}

/// Identificador de slot na comparação A/B inline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbSlotId {
    A,
    B,
}

/// Fase individual de cada modelo em uma comparação A/B paralela.
#[derive(Debug, Clone, PartialEq)]
pub enum AbSlotPhase {
    Gathering,
    Streaming(StreamingState),
    Done(Box<Enhanced>),
    Failed(String),
    Cancelled,
}

impl AbSlotPhase {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Gathering | Self::Streaming(_))
    }
}

/// Estado de um dos dois modelos (A ou B) em execução paralela.
#[derive(Debug, Clone)]
pub struct AbSlot {
    pub slot: AbSlotId,
    pub profile_id: String,
    pub label: String,
    pub phase: AbSlotPhase,
    pub cancel: CancellationToken,
}

/// Estado completo de uma execução A/B ativa no Workbench (Melhorar).
#[derive(Debug, Clone)]
pub struct AbCompareState {
    pub generation: u64,
    pub original_prompt: String,
    pub sent_prompt: String,
    pub slot_a: AbSlot,
    pub slot_b: AbSlot,
    pub adopted: Option<AbSlotId>,
    pub secrets: usize,
    pub masked_labels: Vec<String>,
    pub redactions: Vec<RedactionGroup>,
    pub dropped_attachments: Vec<DroppedAttachment>,
    pub gather_cancel: CancellationToken,
}

impl AbCompareState {
    pub fn is_busy(&self) -> bool {
        self.slot_a.phase.busy() || self.slot_b.phase.busy()
    }

    pub fn slot(&self, id: AbSlotId) -> &AbSlot {
        match id {
            AbSlotId::A => &self.slot_a,
            AbSlotId::B => &self.slot_b,
        }
    }

    pub fn slot_mut(&mut self, id: AbSlotId) -> &mut AbSlot {
        match id {
            AbSlotId::A => &mut self.slot_a,
            AbSlotId::B => &mut self.slot_b,
        }
    }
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
    continuation: bool,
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

/// Chave normalizada `(preset_id, base_url)` para cache em memória do catálogo de modelos.
pub fn model_catalog_cache_key(preset: &str, base_url: &str) -> (String, String) {
    let raw = if base_url.trim().is_empty() {
        preset_or_custom(preset).base_url
    } else {
        base_url.trim()
    };
    let trimmed = raw.trim().trim_end_matches('/');
    let normalized = if let Some((scheme, rest)) = trimmed.split_once("://") {
        if let Some((host, path)) = rest.split_once('/') {
            format!(
                "{}://{}/{}",
                scheme.to_ascii_lowercase(),
                host.to_ascii_lowercase(),
                path.trim_end_matches('/')
            )
        } else {
            format!(
                "{}://{}",
                scheme.to_ascii_lowercase(),
                rest.to_ascii_lowercase()
            )
        }
    } else {
        trimmed.to_string()
    };
    (preset.to_string(), normalized)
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
    pub model_highlight: usize,
    /// Chaves i18n da validação inline do modal (`None` = campo sem erro).
    pub url_error: Option<&'static str>,
    pub key_error: Option<&'static str>,
    pub model_error: Option<&'static str>,
    pub command_error: Option<&'static str>,
    pub args_error: Option<&'static str>,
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
    stream_continuation: Option<(String, String)>,
    pub result: Option<Enhanced>,
    pub undo: VecDeque<UndoEntry>,
    pub(crate) enhance_gen: u64,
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
    synced_gen: u64,
    profiles_gen: u64,
    settings_gen: u64,
    prefs_gen: u64,
    project_filters_gen: u64,

    pub conn: HashMap<String, Conn>,
    /// Cache em memória (apenas na sessão atual) de catálogos de modelos por `(preset, base_url)`.
    pub model_catalog_cache: HashMap<(String, String), Vec<ModelInfo>>,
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
    /// Modelos selecionados para comparação A/B inline no Workbench.
    pub ab_model_a: Option<String>,
    pub ab_model_b: Option<String>,
    /// Estado da comparação A/B ativa (dois slots paralelos com cancelamento independente).
    pub ab_compare: Option<AbCompareState>,
    /// Entradas do histórico SQLite com o mesmo prompt original para o seletor de base de comparação.
    pub compare_history_matches: Vec<Entry>,
    pub compare_history_for: Option<String>,
    compare_history_gen: u64,
    /// Base ativa no painel "Ver alterações".
    pub compare_base: CompareBase,
    /// Estruturas selecionadas para avaliação offline em Regras & Estruturas -> Estruturas.
    pub eval_struct_a: Option<String>,
    pub eval_struct_b: Option<String>,
    pub eval_report: Option<(StructureEvalReport, StructureEvalReport)>,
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
            stream_continuation: None,
            result: None,
            undo: VecDeque::new(),
            enhance_gen: 0,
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
            profiles_gen: 0,
            settings_gen: 0,
            prefs_gen: 0,
            project_filters_gen: 0,
            conn: HashMap::new(),
            model_catalog_cache: HashMap::new(),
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
            ab_model_a: None,
            ab_model_b: None,
            ab_compare: None,
            compare_history_matches: Vec::new(),
            compare_history_for: None,
            compare_history_gen: 0,
            compare_base: CompareBase::Original,
            eval_struct_a: None,
            eval_struct_b: None,
            eval_report: None,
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

    // ------------------------------------------------------------------------------------
    // Segundo plano
    // ------------------------------------------------------------------------------------

    /// Roda `work` fora da thread de UI e entrega o resultado a `done` já na thread de UI.
    pub fn run_bg<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(Arc<Backend>) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let out = cx
                .background_executor()
                .spawn(async move { work(backend) })
                .await;
            let _ = this.update(cx, |state, cx| done(state, out, cx));
        })
        .detach();
    }

    /// Avisa o usuário por alguns segundos (toast simples).
    pub fn notify_user(&mut self, text: String, cx: &mut Context<Self>) {
        self.notice = Some(text);
        self.notice_gen += 1;
        let generation = self.notice_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(6)).await;
            let _ = this.update(cx, |state, cx| {
                if state.notice_gen == generation {
                    state.notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn report_save(&mut self, result: Result<(), SaveError>, cx: &mut Context<Self>) {
        if let Err(error) = result {
            eprintln!("PromptLens: save failed: {error}");
            let text = crate::i18n::format_save_error(self.lang, &error);
            self.notify_user(text, cx);
        }
    }

    fn notify_warnings(&mut self, warnings: &[String], cx: &mut Context<Self>) {
        if let Some(text) = format_warnings(self.lang, warnings) {
            self.notify_user(text, cx);
        }
    }

    pub fn set_quick_lib(&mut self, lib: QuickLibrary) {
        self.quick_search_index = QuickSearchIndex::new(&lib);
        self.quick_lib = lib;
    }

    fn apply_synced_domains(&mut self, domains: SyncedDomains, cx: &mut Context<Self>) {
        self.synced_gen += 1;
        if let Some(rules) = domains.rules {
            self.rules = rules;
        }
        if let Some(structures) = domains.structures {
            self.structures = structures;
        }
        if let Some(quick) = domains.quick {
            self.set_quick_lib(quick);
        }
        if let Some(project_filters) = domains.project_filters {
            self.project_filters_gen += 1;
            self.project_filters = project_filters.into_iter().collect();
        }
        self.sync_process_cache(cx);
        let warnings: Vec<String> = domains
            .warnings
            .into_iter()
            .map(|w| crate::i18n::format_storage_warning(self.lang, w))
            .collect();
        self.notify_warnings(&warnings, cx);
    }

    fn sync_warm_stamps(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut StorageFileStamps),
    ) {
        mutate_cached_stamps(cx, update);
    }

    /// Salva um domínio sincronizado (`rules`, `structures` ou `quick`), executa `auto_sync`
    /// apenas quando o domínio está ativo em `settings.sync_scope`, reporta erros de gravação/sync
    /// e recarrega somente os domínios sincronizados (ou o domínio cuja gravação falhou) para não
    /// sobrescrever domínios desativados em memória.
    fn persist_and_sync(
        &mut self,
        domain: SyncDomain,
        cx: &mut Context<Self>,
        save: impl FnOnce(&Backend) -> Result<(), StorageError> + Send + 'static,
    ) {
        self.sync_process_cache(cx);
        self.synced_gen += 1;
        let generation = self.synced_gen;
        let lang = self.lang;
        let scope = self.settings.sync_scope;
        let domain_enabled = domain.is_enabled(scope);
        let Some(backend) = self.backend.clone() else {
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let (saved, sync, domains, (rules_s, structures_s, quick_s, filters_s)) = cx
                .background_executor()
                .spawn(async move {
                    let saved = save(&backend);
                    let sync = domain_enabled.then(|| backend.auto_sync(scope)).flatten();
                    let reload_scope = SyncScope {
                        rules: (saved.is_err() && domain == SyncDomain::Rules)
                            || (sync.is_some() && scope.rules),
                        structures: (saved.is_err() && domain == SyncDomain::Structures)
                            || (sync.is_some() && scope.structures),
                        quick_prompts: (saved.is_err() && domain == SyncDomain::Quick)
                            || (sync.is_some() && scope.quick_prompts),
                    };
                    let domains = reload_scope
                        .any()
                        .then(|| backend.synced_domains_for_scope(reload_scope));
                    let dir = backend.storage.dir();
                    let stamps = (
                        (domain == SyncDomain::Rules || (sync.is_some() && scope.rules))
                            .then(|| FileStamp::read(&dir.join("rules.json"))),
                        (domain == SyncDomain::Structures || (sync.is_some() && scope.structures))
                            .then(|| FileStamp::read(&dir.join("structures.json"))),
                        (domain == SyncDomain::Quick || (sync.is_some() && scope.quick_prompts))
                            .then(|| FileStamp::read(&dir.join("quick.json"))),
                        (sync.is_some() && scope.any())
                            .then(|| FileStamp::read(&dir.join("project_filters.json"))),
                    );
                    (saved, sync, domains, stamps)
                })
                .await;
            let updated = this.update(cx, |state, cx| {
                if let Err(err) = saved {
                    state.report_save(Err(err.into()), cx);
                }
                if let Some(Err(err)) = sync {
                    eprintln!("PromptLens: sync failed: {err}");
                    let text = crate::i18n::format_sync_error(lang, &err);
                    state.notify_user(text, cx);
                }
                state.sync_warm_stamps(cx, |stamps| {
                    if let Some(s) = rules_s {
                        stamps.rules = s;
                    }
                    if let Some(s) = structures_s {
                        stamps.structures = s;
                    }
                    if let Some(s) = quick_s {
                        stamps.quick = s;
                    }
                    if let Some(s) = filters_s {
                        stamps.project_filters = s;
                    }
                });
                if state.synced_gen == generation
                    && let Some(domains) = domains.clone()
                {
                    state.apply_synced_domains(domains, cx);
                }
                cx.notify();
            });
            if updated.is_err() {
                cx.update(|cx| {
                    mutate_cached_stamps(cx, |stamps| {
                        if let Some(s) = rules_s {
                            stamps.rules = s;
                        }
                        if let Some(s) = structures_s {
                            stamps.structures = s;
                        }
                        if let Some(s) = quick_s {
                            stamps.quick = s;
                        }
                        if let Some(s) = filters_s {
                            stamps.project_filters = s;
                        }
                    });
                    if let Some(domains) = domains {
                        mutate_cached_snapshot(cx, |snap| {
                            if let Some(rules) = domains.rules {
                                snap.rules = rules;
                            }
                            if let Some(structures) = domains.structures {
                                snap.structures = structures;
                            }
                            if let Some(quick) = domains.quick {
                                snap.quick = quick;
                            }
                            if let Some(project_filters) = domains.project_filters {
                                snap.project_filters = project_filters;
                            }
                        });
                    }
                });
            }
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------------------------------
    // Carga inicial e cache de processo
    // ------------------------------------------------------------------------------------

    /// Monta um `Snapshot` atualizado a partir do estado atual em memória (sem avisos antigos).
    pub fn capture_snapshot(&self) -> Snapshot {
        Snapshot {
            settings: self.settings.clone(),
            prefs: self.prefs.clone(),
            projects: self.projects.clone(),
            profiles: self.profiles.clone(),
            rules: self.rules.clone(),
            structures: self.structures.clone(),
            quick: self.quick_lib.clone(),
            clis: self.clis.clone(),
            telemetry: self.telemetry.clone(),
            project_filters: self
                .project_filters
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            key_sources: self.key_sources.clone(),
            detected_env_vars: self.detected_env_vars.clone(),
            history_count: self.history_count,
            warnings: Vec::new(),
        }
    }

    /// Grava o `Snapshot` mais recente no cache de processo para que a próxima reabertura da
    /// bandeja reflita todas as mutações feitas nesta janela.
    pub fn sync_process_cache(&self, cx: &mut gpui::App) {
        if self.loaded && self.backend.is_some() {
            sync_cached_snapshot(cx, self.capture_snapshot());
        }
    }

    pub fn load(&mut self, initial_prompt: String, cx: &mut Context<Self>) {
        match request_backend(cx) {
            BackendLoad::Warm(backend, snapshot) => {
                let file_stamps = cached_file_stamps(cx);
                self.hydrate_loaded(backend, *snapshot, initial_prompt, cx);
                if let Some(stamps) = file_stamps {
                    self.revalidate_warm(stamps, cx);
                }
            }
            BackendLoad::Pending(rx) => {
                cx.spawn(async move |this, cx| {
                    let opened = rx.recv().await;
                    let _ = this.update(cx, |state, cx| match opened {
                        Ok(Ok((backend, snapshot))) => {
                            state.hydrate_loaded(backend, snapshot, initial_prompt, cx);
                        }
                        Ok(Err(error)) => {
                            state.apply_load_error(Some(&error), cx);
                        }
                        Err(_) => {
                            state.apply_load_error(None, cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    fn hydrate_loaded(
        &mut self,
        backend: Arc<Backend>,
        snapshot: Snapshot,
        initial_prompt: String,
        cx: &mut Context<Self>,
    ) {
        self.backend = Some(backend);
        self.apply_snapshot(snapshot, cx);
        self.loaded = true;
        self.seed_chain_from_clis(cx);
        self.seed_quick_starters(cx);
        self.sync_process_cache(cx);
        self.refresh_context(initial_prompt, cx);
        self.refresh_live_vars(cx);
        self.startup_sync(cx);
        cx.notify();
    }

    fn apply_load_error(&mut self, error: Option<&StorageError>, cx: &mut Context<Self>) {
        self.loaded = true;
        let storage_msg = match error {
            Some(error) => {
                eprintln!("PromptLens: storage open failed: {error}");
                crate::i18n::format_storage_open_error(self.lang, error)
            }
            None => {
                eprintln!("PromptLens: backend warmup cancelled");
                crate::i18n::format_storage_open_cancelled(self.lang)
            }
        };
        let mut parts = vec![storage_msg];
        for warning in crate::app::take_startup_warnings() {
            parts.push(warning.format(self.lang));
        }
        self.notify_user(parts.join(" "), cx);
    }

    /// Reage à entrada em uma aba do Workbench (sondas externas rodam sob demanda, fora da UI).
    pub fn on_tab_entered(&mut self, tab: Tab, cx: &mut Context<Self>) {
        match tab {
            Tab::History => self.search_history(cx),
            Tab::Settings => self.refresh_autostart_status(cx),
            Tab::Models => self.refresh_provider_probes(cx),
            _ => {}
        }
    }

    /// Revalida o estado de "Iniciar com o Windows" no Registro fora da thread de UI.
    pub fn refresh_autostart_status(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let enabled = cx
                .background_executor()
                .spawn(async move {
                    std::env::current_exe()
                        .ok()
                        .and_then(|exe| is_autostart_enabled(&RegistryRunKey::default(), &exe).ok())
                })
                .await;
            if let Some(on) = enabled {
                let _ = this.update(cx, |state, cx| {
                    if state.prefs.start_with_windows != on {
                        state.prefs.start_with_windows = on;
                        state.sync_process_cache(cx);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Revalida CLIs instaladas, origens das chaves e variáveis de ambiente fora da thread de UI.
    pub fn refresh_provider_probes(&mut self, cx: &mut Context<Self>) {
        let profiles = self.profiles.clone();
        let allow_env = self.settings.allow_env_keys;
        let generation = self.profiles_gen;
        self.run_bg(
            cx,
            move |b| {
                let clis = promptlens_core::cli_runner::detect_installed_clis();
                let key_sources = b.key_sources(&profiles, allow_env);
                let detected_env_vars = detect_present_env_vars();
                (clis, key_sources, detected_env_vars)
            },
            move |state, (clis, key_sources, detected_env_vars), cx| {
                let mut changed = false;
                if state.clis != clis {
                    state.clis = clis;
                    changed = true;
                }
                if state.profiles_gen == generation && state.key_sources != key_sources {
                    state.key_sources = key_sources;
                    changed = true;
                }
                if state.detected_env_vars != detected_env_vars {
                    state.detected_env_vars = detected_env_vars;
                    changed = true;
                }
                if changed {
                    state.sync_process_cache(cx);
                    cx.notify();
                }
            },
        );
    }

    fn revalidation_gens(&self) -> RevalidationGens {
        RevalidationGens {
            settings: self.settings_gen,
            prefs: self.prefs_gen,
            projects: self.projects_gen,
            project_filters: self.project_filters_gen,
            profiles: self.profiles_gen,
            synced: self.synced_gen,
        }
    }

    /// Revalida em segundo plano o estado de autostart, CLIs instaladas e arquivos JSON alterados
    /// externamente, sem atrasar a primeira pintura da reabertura quente.
    fn revalidate_warm(&mut self, prev_stamps: StorageFileStamps, cx: &mut Context<Self>) {
        let gens = self.revalidation_gens();
        let current_settings = self.settings.clone();
        let current_profiles = self.profiles.clone();
        self.run_bg(
            cx,
            move |b| b.revalidate(&prev_stamps, &current_settings, &current_profiles),
            move |state, delta, cx| {
                let (effects, warnings, new_stamps) = state.apply_revalidation_delta(gens, delta);
                state.sync_process_cache(cx);
                sync_cached_stamps(cx, new_stamps);
                let warnings: Vec<String> = warnings
                    .into_iter()
                    .map(|w| crate::i18n::format_storage_warning(state.lang, w))
                    .collect();
                state.notify_warnings(&warnings, cx);
                if effects.appearance_changed {
                    crate::app::update_tray_labels(state.lang);
                    cx.emit(StateEvent::Appearance);
                }
                if effects.inputs_changed {
                    set_capture_selection(state.prefs.capture_selection);
                    cx.emit(StateEvent::Loaded);
                }
                if effects.clis_changed {
                    state.seed_chain_from_clis(cx);
                }
                if effects.context_filters_changed {
                    state.refresh_context(String::new(), cx);
                }
                if effects.changed {
                    cx.notify();
                }
            },
        );
    }

    fn apply_revalidation_delta(
        &mut self,
        gens: RevalidationGens,
        delta: RevalidationDelta,
    ) -> (
        RevalidationEffects,
        Vec<StorageLoadWarning>,
        StorageFileStamps,
    ) {
        let mut effects = RevalidationEffects::default();
        if let Some(settings) = delta.settings
            && self.settings_gen == gens.settings
            && settings != self.settings
        {
            if settings.ui_language != self.settings.ui_language {
                self.lang = Lang::from_tag(&settings.ui_language);
                effects.appearance_changed = true;
            }
            self.settings = settings;
            effects.inputs_changed = true;
            effects.changed = true;
        }
        if let Some(prefs) = delta.prefs {
            if self.prefs_gen == gens.prefs && prefs != self.prefs {
                if prefs.theme != self.prefs.theme {
                    self.theme = ThemePref::parse(&prefs.theme);
                    effects.appearance_changed = true;
                }
                self.prefs = prefs;
                effects.inputs_changed = true;
                effects.changed = true;
            }
        } else if let Some(on) = delta.autostart
            && self.prefs_gen == gens.prefs
            && self.prefs.start_with_windows != on
        {
            self.prefs.start_with_windows = on;
            effects.changed = true;
        }
        if let Some(projects) = delta.projects
            && self.projects_gen == gens.projects
            && projects != self.projects
        {
            self.projects = projects;
            effects.changed = true;
        }
        if let Some(project_filters) = delta.project_filters
            && self.project_filters_gen == gens.project_filters
        {
            let filters: HashMap<String, ProjectFilters> = project_filters.into_iter().collect();
            if filters != self.project_filters {
                self.project_filters = filters;
                effects.context_filters_changed = true;
                effects.changed = true;
            }
        }
        if let Some(profiles) = delta.profiles
            && self.profiles_gen == gens.profiles
            && profiles != self.profiles
        {
            self.profiles = profiles;
            effects.changed = true;
        }
        if let Some(key_sources) = delta.key_sources
            && self.profiles_gen == gens.profiles
            && key_sources != self.key_sources
        {
            self.key_sources = key_sources;
            effects.changed = true;
        }
        if let Some(env_vars) = delta.detected_env_vars
            && env_vars != self.detected_env_vars
        {
            self.detected_env_vars = env_vars;
            effects.changed = true;
        }
        if self.synced_gen == gens.synced {
            if let Some(rules) = delta.rules
                && rules != self.rules
            {
                self.rules = rules;
                effects.changed = true;
            }
            if let Some(structures) = delta.structures
                && structures != self.structures
            {
                self.structures = structures;
                effects.changed = true;
            }
            if let Some(quick) = delta.quick
                && quick != self.quick_lib
            {
                self.set_quick_lib(quick);
                effects.changed = true;
            }
        }
        if let Some(telemetry) = delta.telemetry
            && telemetry != self.telemetry
        {
            self.telemetry = telemetry;
            effects.changed = true;
        }
        if delta.clis != self.clis {
            self.clis = delta.clis;
            effects.clis_changed = true;
            effects.changed = true;
        }
        (effects, delta.warnings, delta.file_stamps)
    }

    fn apply_snapshot_fields(&mut self, snap: Snapshot) -> Vec<StorageLoadWarning> {
        self.lang = Lang::from_tag(&snap.settings.ui_language);
        self.refresh_history_no_project_labels();
        self.theme = ThemePref::parse(&snap.prefs.theme);
        if !self.session_hydrated {
            self.level = level_from_str(&snap.settings.context_level);
            self.quick = match (
                &snap.settings.structure_id,
                Style::parse(&snap.settings.style),
            ) {
                (Some(id), _) if find_structure(id, &snap.structures).is_some() => {
                    QuickSel::Structure(id.clone())
                }
                (_, Some(s @ (Style::Bugfix | Style::Refactor | Style::Review))) => {
                    QuickSel::Style(s)
                }
                _ => QuickSel::Auto,
            };
            self.project = snap
                .prefs
                .last_project
                .as_ref()
                .and_then(|path| snap.projects.iter().find(|p| &p.path == path).cloned());
        }
        self.settings = snap.settings;
        self.prefs = snap.prefs;
        self.projects = snap.projects;
        self.project_filters = snap.project_filters.into_iter().collect();
        self.profiles = snap.profiles;
        self.key_sources = snap.key_sources;
        self.detected_env_vars = snap.detected_env_vars;
        self.clis = snap.clis;
        self.telemetry = snap.telemetry;
        self.rules = snap.rules;
        self.structures = snap.structures;
        self.set_quick_lib(snap.quick);
        self.history_count = snap.history_count;
        self.history_match_count = snap.history_count;
        snap.warnings
    }

    fn apply_snapshot(&mut self, snap: Snapshot, cx: &mut Context<Self>) {
        let snap_warnings = self.apply_snapshot_fields(snap);
        crate::app::update_tray_labels(self.lang);
        set_capture_selection(self.prefs.capture_selection);
        let mut warnings: Vec<String> = crate::app::take_startup_warnings()
            .into_iter()
            .map(|w| w.format(self.lang))
            .collect();
        warnings.extend(
            snap_warnings
                .into_iter()
                .map(|w| crate::i18n::format_storage_warning(self.lang, w)),
        );
        self.notify_warnings(&warnings, cx);
        cx.emit(StateEvent::Appearance);
        cx.emit(StateEvent::Loaded);
    }

    // ------------------------------------------------------------------------------------
    // Tema, idioma e preferências
    // ------------------------------------------------------------------------------------

    pub fn set_lang(&mut self, lang: Lang, cx: &mut Context<Self>) {
        self.lang = lang;
        self.refresh_history_no_project_labels();
        self.settings.ui_language = lang.tag().to_string();
        self.save_settings(cx);
        crate::app::update_tray_labels(lang);
        cx.emit(StateEvent::Appearance);
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: ThemePref, cx: &mut Context<Self>) {
        self.theme = theme;
        self.prefs.theme = theme.tag().to_string();
        self.save_prefs(cx);
        cx.emit(StateEvent::Appearance);
        cx.notify();
    }

    pub fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_gen += 1;
        self.sync_process_cache(cx);
        let settings = self.settings.clone();
        self.run_bg(
            cx,
            move |b| {
                let res = b.storage.save_settings(&settings).map_err(SaveError::from);
                let stamp = FileStamp::read(&b.storage.dir().join("settings.json"));
                (res, stamp)
            },
            |state, (result, stamp), cx| {
                state.sync_warm_stamps(cx, |stamps| stamps.settings = stamp);
                state.report_save(result, cx);
            },
        );
    }

    pub fn save_prefs(&mut self, cx: &mut Context<Self>) {
        self.prefs_gen += 1;
        set_capture_selection(self.prefs.capture_selection);
        self.sync_process_cache(cx);
        let prefs = self.prefs.clone();
        self.run_bg(
            cx,
            move |b| {
                let res = prefs.save(b.storage.dir()).map_err(SaveError::from);
                let stamp = FileStamp::read(&b.storage.dir().join(Prefs::FILE));
                (res, stamp)
            },
            |state, (result, stamp), cx| {
                state.sync_warm_stamps(cx, |stamps| stamps.prefs = stamp);
                state.report_save(result, cx);
            },
        );
    }

    /// "Iniciar com o Windows": valor em `HKCU\...\Run` (ver `promptlens_platform::autostart`).
    pub fn set_start_with_windows(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.start_with_windows = on;
        self.save_prefs(cx);
        let lang = self.lang;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let exe = std::env::current_exe().map_err(|e| {
                        AutostartError::ExecutablePathUnavailable {
                            detail: Some(e.to_string()),
                        }
                    })?;
                    set_autostart(&RegistryRunKey::default(), on, &exe)
                })
                .await;
            if let Err(error) = result {
                eprintln!("PromptLens: autostart update failed: {error}");
                let _ = this.update(cx, |state, cx| {
                    // O registro recusou: o toggle volta ao estado real.
                    state.prefs.start_with_windows = !on;
                    state.save_prefs(cx);
                    let text = crate::i18n::format_autostart_error(lang, &error);
                    state.notify_user(text, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------------------------------
    // Variáveis vivas, sync JSON e arquivos de contexto (P4.3 / P4.4)
    // ------------------------------------------------------------------------------------

    /// Relê branch e workspace do projeto atual em segundo plano.
    pub fn refresh_live_vars(&mut self, cx: &mut Context<Self>) {
        self.live_vars_gen = self.live_vars_gen.wrapping_add(1);
        let generation = self.live_vars_gen;
        let root = self.project_path();
        let name = self.project_name_raw();
        cx.spawn(async move |this, cx| {
            let vars = cx
                .background_executor()
                .spawn(async move { Variables::from_project(root.as_deref(), &name, None) })
                .await;
            let _ = this.update(cx, |state, cx| {
                if state.apply_live_vars(generation, vars) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn apply_live_vars(&mut self, generation: u64, vars: Variables) -> bool {
        if self.live_vars_gen != generation {
            return false;
        }
        self.live_vars = vars;
        true
    }

    fn project_name_raw(&self) -> String {
        self.project
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_default()
    }

    /// Expande variáveis vivas (`{{branch}}`, `{{workspace}}`, `{{clipboard}}`, `{{date}}`,
    /// `{{time}}`, `{{datetime}}`, `{{selection}}`) no texto que vai ser entregue.
    pub fn expand_for_delivery(&self, text: &str, cx: &gpui::App) -> String {
        if !text.contains("{{") {
            return text.to_string();
        }
        let clipboard = if mentions_clipboard(text) {
            cx.read_from_clipboard().and_then(|item| item.text())
        } else {
            None
        };
        let vars = self.quick_vars_with_clipboard(clipboard);
        expand(text, &vars)
    }

    pub fn set_sync_path(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        self.settings.sync_file_path = path.filter(|p| !p.trim().is_empty());
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_sync_scope(&mut self, scope: SyncScope, cx: &mut Context<Self>) {
        if self.settings.sync_scope == scope {
            return;
        }
        self.settings.sync_scope = scope;
        self.save_settings(cx);
        cx.notify();
    }

    /// Sync ao abrir: puxa o que as outras máquinas mudaram (silencioso se nada mudou).
    fn startup_sync(&mut self, cx: &mut Context<Self>) {
        if !self.settings.sync_scope.any()
            || self
                .settings
                .sync_file_path
                .as_deref()
                .is_none_or(|p| p.trim().is_empty())
        {
            return;
        }
        self.run_sync(SyncAction::Now, false, cx);
    }

    pub fn run_sync(&mut self, action: SyncAction, announce: bool, cx: &mut Context<Self>) {
        let configured = self
            .settings
            .sync_file_path
            .clone()
            .filter(|p| !p.trim().is_empty());
        if matches!(action, SyncAction::Now) && configured.is_none() {
            let text = tx(self.lang, "ui.sync_no_path").to_string();
            self.notify_user(text, cx);
            return;
        }
        let lang = self.lang;
        let scope = self.settings.sync_scope;
        self.synced_gen += 1;
        let generation = self.synced_gen;
        let Some(backend) = self.backend.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let is_export = matches!(&action, SyncAction::Export(_));
                    let result = match (&action, &configured) {
                        (SyncAction::Now, Some(path)) => backend
                            .storage
                            .sync_with_file_with_scope(Path::new(path), scope),
                        (SyncAction::Export(path), _) => {
                            backend.storage.export_json_with_scope(path, scope)
                        }
                        (SyncAction::Import(path), _) => {
                            backend.storage.import_json_with_scope(path, scope)
                        }
                        (SyncAction::Now, None) => return Err(StorageError::NotFound),
                    };
                    let report = result?;
                    let reload_scope = SyncScope {
                        rules: !is_export && scope.rules && report.rules.pulled > 0,
                        structures: !is_export && scope.structures && report.structures.pulled > 0,
                        quick_prompts: !is_export
                            && scope.quick_prompts
                            && report.quick_prompts.pulled > 0,
                    };
                    let domains = reload_scope
                        .any()
                        .then(|| backend.synced_domains_for_scope(reload_scope));
                    Ok::<_, StorageError>((report, domains))
                })
                .await;
            let cached_domains = result.as_ref().ok().and_then(|(_, d)| d.clone());
            let updated = this.update(cx, |state, cx| match result {
                Ok((report, domains)) => {
                    if announce || report.pulled > 0 {
                        let rules_status =
                            crate::i18n::format_sync_domain_status(lang, report.rules, scope.rules);
                        let structures_status = crate::i18n::format_sync_domain_status(
                            lang,
                            report.structures,
                            scope.structures,
                        );
                        let quick_status = crate::i18n::format_sync_domain_status(
                            lang,
                            report.quick_prompts,
                            scope.quick_prompts,
                        );
                        let text = trx(
                            lang,
                            "ui.sync_done",
                            &[
                                ("rules", &rules_status),
                                ("structures", &structures_status),
                                ("quick", &quick_status),
                                ("skipped", &report.skipped_secrets.to_string()),
                            ],
                        );
                        state.notify_user(text, cx);
                    }
                    if state.synced_gen == generation
                        && let Some(domains) = domains
                    {
                        state.apply_synced_domains(domains, cx);
                        state.sync_process_cache(cx);
                    }
                    cx.notify();
                }
                Err(error) => {
                    eprintln!("PromptLens: sync failed: {error}");
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            });
            if updated.is_err()
                && let Some(domains) = cached_domains
            {
                cx.update(|cx| {
                    mutate_cached_snapshot(cx, |snap| {
                        if let Some(rules) = domains.rules {
                            snap.rules = rules;
                        }
                        if let Some(structures) = domains.structures {
                            snap.structures = structures;
                        }
                        if let Some(quick) = domains.quick {
                            snap.quick = quick;
                        }
                        if let Some(project_filters) = domains.project_filters {
                            snap.project_filters = project_filters;
                        }
                    });
                });
            }
        })
        .detach();
    }

    /// Abre um arquivo do contexto (caminho relativo ao projeto) no editor configurado.
    pub fn open_context_file(&mut self, relative: String, cx: &mut Context<Self>) {
        let rel = Path::new(&relative);
        let unsafe_path = rel.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        });
        let Some(root) = self.project_path().filter(|_| !unsafe_path) else {
            return;
        };
        let path = root.join(rel);
        let editor = self.prefs.editor.clone();
        let lang = self.lang;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    WindowsFileOpener.open(&OpenRequest {
                        path,
                        line: None,
                        editor,
                    })
                })
                .await;
            if let Err(error) = result {
                eprintln!("PromptLens: open context file failed: {error}");
                let _ = this.update(cx, |state, cx| {
                    let text = crate::i18n::format_file_open_error(lang, &error);
                    state.notify_user(text, cx);
                });
            }
        })
        .detach();
    }

    // ------------------------------------------------------------------------------------
    // Projeto, nível e modo rápido
    // ------------------------------------------------------------------------------------

    fn apply_select_project_state(&mut self, project: Option<Project>) {
        self.live_vars_gen = self.live_vars_gen.wrapping_add(1);
        self.live_vars = Variables::default();
        self.prefs.last_project = project.as_ref().map(|p| p.path.clone());
        self.project = project;
        self.excluded.clear();
        self.project_files.clear();
        self.ignore_files = IgnoreFilesInfo::default();
        self.undo.clear();
    }

    pub fn select_project(
        &mut self,
        project: Option<Project>,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        self.apply_select_project_state(project.clone());
        self.save_prefs(cx);
        if let Some(p) = project {
            self.projects_gen += 1;
            let generation = self.projects_gen;
            let selected_path = p.path.clone();
            let path = PathBuf::from(p.path);
            self.run_bg(
                cx,
                move |b| {
                    let touched = b.storage.touch_project(&path).ok();
                    let list = b.storage.projects().map_err(|e| e.to_string());
                    let stamp = FileStamp::read(&b.storage.dir().join("projects.json"));
                    (touched, list, stamp)
                },
                move |state, (touched, list, stamp), cx| {
                    state.sync_warm_stamps(cx, |stamps| stamps.projects = stamp);
                    if state.projects_gen != generation {
                        return;
                    }
                    if let Some(refreshed) = touched
                        && state
                            .project
                            .as_ref()
                            .is_some_and(|cur| cur.path == selected_path)
                    {
                        state.project = Some(refreshed);
                    }
                    if let Ok(projects) = list {
                        state.projects = projects;
                        state.sync_process_cache(cx);
                    }
                    cx.notify();
                },
            );
        }
        self.refresh_context(prompt, cx);
        self.refresh_live_vars(cx);
        cx.notify();
    }

    pub fn add_project(&mut self, path: PathBuf, prompt: String, cx: &mut Context<Self>) {
        self.run_bg(
            cx,
            move |b| b.storage.touch_project(&path),
            move |state, result, cx| match result {
                Ok(project) => {
                    if !state.projects.iter().any(|p| p.key == project.key) {
                        state.projects.push(project.clone());
                        state.sync_process_cache(cx);
                    }
                    state.select_project(Some(project), prompt, cx);
                }
                Err(error) => state.report_save(Err(error.into()), cx),
            },
        );
    }

    pub fn toggle_pin(&mut self, project: &Project, cx: &mut Context<Self>) {
        let path = PathBuf::from(&project.path);
        let pinned = !project.pinned;
        if let Some(p) = self.projects.iter_mut().find(|p| p.key == project.key) {
            p.pinned = pinned;
        }
        self.sync_process_cache(cx);
        self.projects_gen += 1;
        let generation = self.projects_gen;
        self.run_bg(
            cx,
            move |b| {
                let res = b
                    .storage
                    .set_project_pinned(&path, pinned)
                    .and_then(|()| b.storage.projects());
                let stamp = FileStamp::read(&b.storage.dir().join("projects.json"));
                (res, stamp)
            },
            move |state, (result, stamp), cx| {
                state.sync_warm_stamps(cx, |stamps| stamps.projects = stamp);
                match result {
                    Ok(projects) if state.projects_gen == generation => {
                        state.projects = projects;
                        state.sync_process_cache(cx);
                    }
                    Ok(_) => {}
                    Err(error) => state.report_save(Err(error.into()), cx),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    pub fn set_level(&mut self, level: Level, prompt: String, cx: &mut Context<Self>) {
        self.level = level;
        self.settings.context_level = level.as_str().to_string();
        self.save_settings(cx);
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn set_quick(&mut self, quick: QuickSel, cx: &mut Context<Self>) {
        self.quick = quick;
        match &self.quick {
            QuickSel::Auto => {
                self.settings.style = Style::Balanced.as_str().into();
                self.settings.structure_id = None;
            }
            QuickSel::Style(s) => {
                self.settings.style = s.as_str().into();
                self.settings.structure_id = None;
            }
            QuickSel::Structure(id) => self.settings.structure_id = Some(id.clone()),
        }
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_style(&mut self, style: Style, cx: &mut Context<Self>) {
        self.set_quick(
            if style == Style::Balanced {
                QuickSel::Auto
            } else {
                QuickSel::Style(style)
            },
            cx,
        );
    }

    pub fn set_output_language(&mut self, code: &str, cx: &mut Context<Self>) {
        self.settings.output_language = code.to_string();
        self.save_settings(cx);
        cx.notify();
    }

    /// Lista de perfis habilitados (ou CLIs detectadas), com o perfil ativo selecionado em 1º lugar.
    fn ordered_enabled_profiles(&self) -> Vec<Profile> {
        let mut source: Vec<Profile> = if self.profiles.is_empty() {
            crate::backend::profiles_from_clis(&self.clis)
        } else {
            self.profiles
                .iter()
                .filter(|p| p.enabled)
                .cloned()
                .collect()
        };
        if let Some(active_id) = self.active_profile_id() {
            if let Some(pos) = source.iter().position(|p| p.id == active_id) {
                if pos > 0 {
                    let chosen = source.remove(pos);
                    source.insert(0, chosen);
                }
            } else if let Some(chosen) = self.profiles.iter().find(|p| p.id == active_id).cloned() {
                source.insert(0, chosen);
            }
        }
        source
    }

    /// Rótulos da cadeia de modelos (a salva, ou as CLIs detectadas enquanto nada foi salvo).
    pub fn chain_labels(&self) -> Vec<String> {
        self.ordered_enabled_profiles()
            .into_iter()
            .map(|p| p.label)
            .collect()
    }

    // ------------------------------------------------------------------------------------
    // Contexto (preview com checkboxes)
    // ------------------------------------------------------------------------------------

    pub fn active_project_filters(&self) -> ProjectFilters {
        self.project_key()
            .and_then(|k| self.project_filters.get(&k))
            .cloned()
            .unwrap_or_default()
    }

    pub fn effective_exclude_patterns(&self) -> Vec<String> {
        let filters = self.active_project_filters();
        let mut out = Vec::new();
        if filters.use_default_excludes {
            for pat in DEFAULT_EXCLUDES.lines() {
                let s = pat.to_string();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        for pat in filters.exclude_patterns {
            if !out.contains(&pat) {
                out.push(pat);
            }
        }
        out
    }

    fn save_active_project_filters(
        &mut self,
        filters: ProjectFilters,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.project_key() else {
            return;
        };
        self.project_filters_gen += 1;
        let clean = sanitize_project_filters(filters);
        if clean.is_default() {
            self.project_filters.remove(&key);
        } else {
            self.project_filters.insert(key.clone(), clean.clone());
        }
        self.sync_process_cache(cx);
        self.run_bg(
            cx,
            move |b| {
                let res = b
                    .storage
                    .save_project_filters_by_key(&key, clean)
                    .map_err(SaveError::from);
                let stamp = FileStamp::read(&b.storage.dir().join("project_filters.json"));
                (res, stamp)
            },
            |state, (result, stamp), cx| {
                state.sync_warm_stamps(cx, |stamps| stamps.project_filters = stamp);
                state.report_save(result, cx);
            },
        );
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn pin_context_pattern(&mut self, pattern: String, prompt: String, cx: &mut Context<Self>) {
        let trimmed = pattern.trim().replace('\\', "/");
        let trimmed = trimmed.trim_start_matches("./").trim_start_matches('/');
        if trimmed.is_empty() || self.project.is_none() {
            return;
        }
        if trimmed.contains("..")
            || promptlens_core::context::files::is_sensitive(trimmed)
            || promptlens_core::context::files::is_agent_config(trimmed)
            || promptlens_core::context::files::is_personal_notes(trimmed)
            || promptlens_core::context::files::is_binary_path(trimmed)
        {
            let msg = self.l().t("ui.pin_file_blocked").to_string();
            self.notify_user(msg, cx);
            return;
        }
        let mut filters = self.active_project_filters();
        if !filters.always_include.iter().any(|p| p == trimmed) {
            filters.always_include.push(trimmed.to_string());
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn unpin_context_item(
        &mut self,
        path_or_pattern: &str,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        if self.project.is_none() {
            return;
        }
        let mut filters = self.active_project_filters();
        let before = filters.always_include.len();
        filters.always_include.retain(|p| p != path_or_pattern);
        if filters.always_include.len() == before {
            // Se o item veio de um glob, remove os globs que casam com esse caminho.
            filters.always_include.retain(|pat| {
                !promptlens_core::context::instructions::matches_extra_pattern(pat, path_or_pattern)
            });
        }
        if filters.always_include.len() != before {
            self.excluded.remove(&format!("extra:{path_or_pattern}"));
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn add_exclude_pattern(&mut self, pattern: String, prompt: String, cx: &mut Context<Self>) {
        let trimmed = pattern.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || self.project.is_none() {
            return;
        }
        let mut filters = self.active_project_filters();
        if filters.use_default_excludes && DEFAULT_EXCLUDES.lines().any(|d| d == trimmed) {
            return;
        }
        if !filters.exclude_patterns.iter().any(|p| p == trimmed) {
            filters.exclude_patterns.push(trimmed.to_string());
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn remove_exclude_pattern(
        &mut self,
        pattern: &str,
        prompt: String,
        cx: &mut Context<Self>,
    ) {
        if self.project.is_none() {
            return;
        }
        let mut filters = self.active_project_filters();
        if filters.use_default_excludes && DEFAULT_EXCLUDES.lines().any(|d| d == pattern) {
            let mut next: Vec<String> = DEFAULT_EXCLUDES
                .lines()
                .filter(|d| *d != pattern)
                .map(str::to_string)
                .collect();
            for custom in filters.exclude_patterns {
                if custom != pattern && !next.contains(&custom) {
                    next.push(custom);
                }
            }
            filters.use_default_excludes = false;
            filters.exclude_patterns = next;
            self.save_active_project_filters(filters, prompt, cx);
            return;
        }
        let before = filters.exclude_patterns.len();
        filters.exclude_patterns.retain(|p| p != pattern);
        if filters.exclude_patterns.len() != before {
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn restore_default_excludes(&mut self, prompt: String, cx: &mut Context<Self>) {
        if self.project.is_none() {
            return;
        }
        let mut filters = self.active_project_filters();
        if !filters.use_default_excludes || !filters.exclude_patterns.is_empty() {
            filters.use_default_excludes = true;
            filters.exclude_patterns.clear();
            self.save_active_project_filters(filters, prompt, cx);
        }
    }

    pub fn load_project_files_if_needed(&mut self, cx: &mut Context<Self>) {
        if !self.project_files.is_empty() {
            return;
        }
        let Some(root) = self.project_path() else {
            return;
        };
        let expected_key = self.project_key();
        let excludes = self.effective_exclude_patterns();
        self.run_bg(
            cx,
            move |_b| {
                let cancel = CancellationToken::new();
                let compiled = promptlens_core::context::files::Excludes::compile(&excludes);
                let listed = promptlens_core::context::files::walk_files(
                    &root,
                    promptlens_core::context::files::MAX_WALK_FILES,
                    promptlens_core::context::files::MAX_WALK_DEPTH,
                    &cancel,
                )
                .unwrap_or_default();
                listed
                    .into_iter()
                    .filter(|f| {
                        !promptlens_core::context::files::is_sensitive(f)
                            && !promptlens_core::context::files::is_agent_config(f)
                            && !promptlens_core::context::files::is_personal_notes(f)
                            && !promptlens_core::context::files::is_binary_path(f)
                            && compiled.allows(f)
                    })
                    .collect::<Vec<_>>()
            },
            move |state, files, cx| {
                if state.project_key() == expected_key && state.project_files.is_empty() {
                    state.project_files = files;
                    cx.notify();
                }
            },
        );
    }

    fn context_request(&self, prompt: &str) -> Request {
        let mut req = Request::new(prompt, self.level);
        req.root = self.project_path();
        req.workspace_name = self
            .project
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_default();
        req.agent = self.settings.agent.clone();
        req.options.mask_secrets = self.prefs.mask_secrets;
        let filters = self.active_project_filters();
        req.options.always_include = filters.always_include;
        req.options.exclude_patterns = self.effective_exclude_patterns();
        req.options.exclude_ids = self.excluded.clone();

        req
    }

    pub fn set_mask_secrets(&mut self, on: bool, prompt: String, cx: &mut Context<Self>) {
        self.prefs.mask_secrets = on;
        self.save_prefs(cx);
        if let Some(backend) = &self.backend {
            backend.engine.clear_cache();
        }
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    /// Recoleta o contexto em segundo plano (cancela a coleta anterior).
    pub fn refresh_context(&mut self, prompt: String, cx: &mut Context<Self>) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if let Some(old) = self.ctx_cancel.take() {
            old.cancel();
        }
        let cancel = CancellationToken::new();
        self.ctx_cancel = Some(cancel.clone());
        self.ctx_gen += 1;
        let generation = self.ctx_gen;
        self.preview = None;
        let request = self.context_request(&prompt);
        cx.spawn(async move |this, cx| {
            // Pequena espera: digitar rápido não dispara uma coleta nem redesenha por tecla.
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let alive = this
                .update(cx, |state, cx| {
                    if state.ctx_gen != generation || cancel.is_cancelled() {
                        return false;
                    }
                    let should_notify = !state.context_busy && state.context.is_empty();
                    state.context_busy = true;
                    if should_notify {
                        cx.notify();
                    }
                    true
                })
                .unwrap_or(false);
            if !alive {
                return;
            }
            let outcome = backend.engine.gather_async(request, cancel).await;
            let _ = this.update(cx, |state, cx| {
                if state.ctx_gen != generation {
                    return;
                }
                state.context_busy = false;
                if let Ok(block) = outcome {
                    state.apply_block(&block);
                    state.preview = Some((prompt, block));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn apply_block(&mut self, block: &ContextBlock) {
        let mut entries: Vec<CtxEntry> = block
            .items
            .iter()
            .map(|i| CtxEntry {
                id: i.id.clone(),
                kind: i.kind.clone(),
                label: i.label.clone(),
                note: if i.content.ends_with("…(diff truncated)")
                    || i.content.lines().any(|line| line == "…")
                {
                    Some("trimmed".into())
                } else {
                    i.note.clone()
                },
                content: i.content.clone(),
                chars: i.chars,
                pinned: i.id.starts_with("extra:"),
                masked: i.secrets_masked > 0
                    || promptlens_core::context::secrets::contains_redaction_marker(&i.content),
                secrets_masked: i.secrets_masked,
                masked_secrets: i.masked_secrets.clone(),
            })
            .collect();
        if self.level != Level::Off && block.level != Some(Level::Off) {
            let present: HashSet<String> = entries.iter().map(|e| e.id.clone()).collect();
            for prev in self.context.drain(..) {
                if self.excluded.contains(&prev.id) && !present.contains(&prev.id) {
                    entries.push(prev);
                }
            }
        }
        // Itens fixados (`always_include`) vêm sempre no topo da lista e dos chips.
        entries.sort_by_key(|e| !e.pinned);
        self.context = entries;
        self.capabilities = block.capabilities.clone();
        self.ignore_files = block.ignore_files.clone();
        if !block.files.is_empty() || self.project.is_none() {
            self.project_files = block.files.clone();
        }
    }

    pub fn toggle_context(&mut self, id: &str, prompt: String, cx: &mut Context<Self>) {
        if self.phase.busy() {
            return;
        }
        if !self.excluded.remove(id) {
            self.excluded.insert(id.to_string());
        }
        self.preview = None;
        self.refresh_context(prompt, cx);
        cx.notify();
    }

    pub fn context_chars(&self) -> usize {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .map(|c| c.chars)
            .sum()
    }

    pub fn active_context_count(&self) -> usize {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .count()
    }

    // ------------------------------------------------------------------------------------
    // Anexos
    // ------------------------------------------------------------------------------------

    fn attached_image_count(&self) -> usize {
        self.attachments.iter().filter(|a| a.is_image()).count()
    }

    pub fn add_attachment_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let existing_images = self.attached_image_count();
        self.run_bg(
            cx,
            move |b| ingest_attachment_paths(&b.storage, &paths, existing_images),
            |state, result, cx| state.finish_attach(result, cx),
        );
    }

    pub fn add_attachment_bytes(&mut self, name: String, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let existing_images = self.attached_image_count();
        self.run_bg(
            cx,
            move |b| ingest_attachment_bytes(&b.storage, &name, &bytes, existing_images),
            |state, result, cx| state.finish_attach(result, cx),
        );
    }

    fn apply_attach_result(
        &mut self,
        result: Result<Vec<SavedAttachment>, AttachmentError>,
    ) -> Result<(), (AttachmentError, Vec<SavedAttachment>)> {
        match result {
            Ok(saved) => {
                let incoming_images = saved.iter().filter(|a| a.is_image()).count();
                if incoming_images > 0
                    && self.attached_image_count().saturating_add(incoming_images) > MAX_IMAGES
                {
                    return Err((AttachmentError::TooManyImages, saved));
                }
                self.attachments.extend(saved);
                Ok(())
            }
            Err(error) => Err((error, Vec::new())),
        }
    }

    fn finish_attach(
        &mut self,
        result: Result<Vec<SavedAttachment>, AttachmentError>,
        cx: &mut Context<Self>,
    ) {
        match self.apply_attach_result(result) {
            Ok(()) => {
                cx.notify();
            }
            Err((error, rejected)) => {
                if !rejected.is_empty() {
                    self.run_bg(
                        cx,
                        move |b| remove_rejected_attachments(&b.storage, &rejected),
                        |_, (), _| {},
                    );
                }
                eprintln!("PromptLens: attachment failed: {error}");
                let text = crate::i18n::format_attachment_error(self.lang, &error);
                self.notify_user(text, cx);
            }
        }
    }

    pub fn remove_attachment(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.attachments.len() {
            let removed = self.attachments.remove(index);
            self.run_bg(
                cx,
                move |b| AttachmentStore::new(&b.storage).remove(&removed),
                |_, _, _| {},
            );
            cx.notify();
        }
    }

    // ------------------------------------------------------------------------------------
    // Melhorar
    // ------------------------------------------------------------------------------------

    pub fn cancel_enhance(&mut self, cx: &mut Context<Self>) {
        self.begin_cancel_enhance();
        cx.emit(StateEvent::EnhanceFinished);
        cx.notify();
    }

    fn begin_cancel_enhance(&mut self) {
        self.enhance_gen = self.enhance_gen.wrapping_add(1);
        if let Some(token) = self.cancel.take() {
            token.cancel();
        }
        self.stream = None;
        self.stream_continuation = None;
        if self.phase.busy() {
            self.phase = Phase::Cancelled;
            if let Some(entry) = self.undo.pop_back() {
                self.result = entry.result;
            }
        }
    }

    fn finish_cancelled_for_gen(&mut self, generation: u64) -> bool {
        if self.enhance_gen != generation {
            return false;
        }
        self.cancel = None;
        self.stream = None;
        self.stream_continuation = None;
        if self.phase.busy() {
            self.phase = Phase::Cancelled;
            if let Some(entry) = self.undo.pop_back() {
                self.result = entry.result;
            }
        }
        true
    }

    fn advance_gathered_for_gen(&mut self, generation: u64, block: &ContextBlock) -> bool {
        if self.enhance_gen != generation || self.phase != Phase::Gathering {
            return false;
        }
        self.apply_block(block);
        self.phase = Phase::Calling;
        true
    }

    /// Aplica um lote de eventos de streaming pertencentes a `generation`.
    pub fn apply_stream_events(&mut self, generation: u64, events: &[StreamEvent]) -> bool {
        if self.enhance_gen != generation || self.phase != Phase::Calling || events.is_empty() {
            return false;
        }
        let mut changed = false;
        for ev in events {
            match ev {
                StreamEvent::Started { profile_id, model } => {
                    let display = self.streaming_model_label(profile_id, model);
                    let text = if let Some((prefix, suffix)) = &mut self.stream_continuation {
                        suffix.clear();
                        prefix.clone()
                    } else {
                        String::new()
                    };
                    self.stream = Some(StreamingState {
                        profile_id: profile_id.clone(),
                        model: display,
                        text,
                        started_at: std::time::Instant::now(),
                        truncated: false,
                    });
                    changed = true;
                }
                StreamEvent::Delta(chunk) => {
                    if !chunk.is_empty() {
                        if self.stream.is_none() {
                            let model = self
                                .chain_labels()
                                .first()
                                .cloned()
                                .unwrap_or_else(|| "…".into());
                            let text = self
                                .stream_continuation
                                .as_ref()
                                .map(|(prefix, _)| prefix.clone())
                                .unwrap_or_default();
                            self.stream = Some(StreamingState {
                                profile_id: String::new(),
                                model,
                                text,
                                started_at: std::time::Instant::now(),
                                truncated: false,
                            });
                        }
                        if let Some(st) = &mut self.stream {
                            if let Some((prefix, suffix)) = &mut self.stream_continuation {
                                suffix.push_str(chunk);
                                st.text = stitch_continuation(prefix, suffix);
                            } else {
                                st.text.push_str(chunk);
                            }
                        }
                        changed = true;
                    }
                }
                StreamEvent::Reset => {
                    if let Some(st) = &mut self.stream {
                        if let Some((prefix, suffix)) = &mut self.stream_continuation {
                            suffix.clear();
                            st.text = prefix.clone();
                        } else {
                            st.text.clear();
                        }
                        st.truncated = false;
                        changed = true;
                    }
                }
                StreamEvent::Truncated => {
                    if let Some(st) = &mut self.stream {
                        st.truncated = true;
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    fn streaming_model_label(&self, profile_id: &str, model: &str) -> String {
        let profile_label = self
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .map(|p| p.label.trim())
            .filter(|l| !l.is_empty());
        let model_trimmed = model.trim();
        match (profile_label, model_trimmed.is_empty()) {
            (Some(label), false) if !label.eq_ignore_ascii_case(model_trimmed) => {
                format!("{label} · {model_trimmed}")
            }
            (Some(label), _) => label.to_string(),
            (None, false) => model_trimmed.to_string(),
            (None, true) => profile_id.to_string(),
        }
    }

    fn apply_join_error_for_gen(&mut self, generation: u64, error: String) -> bool {
        if self.enhance_gen != generation {
            return false;
        }
        self.cancel = None;
        self.stream = None;
        self.stream_continuation = None;
        self.phase = Phase::failed(error);
        self.mini_review_pending = true;
        if let Some(entry) = self.undo.pop_back() {
            self.result = entry.result;
        }
        true
    }

    pub fn enhance(&mut self, prompt: String, cx: &mut Context<Self>) {
        self.enhance_inner(prompt, None, cx);
    }

    pub fn enhance_with_profile(
        &mut self,
        prompt: String,
        profile_id: String,
        cx: &mut Context<Self>,
    ) {
        self.enhance_inner(prompt, Some(profile_id), cx);
    }

    /// Continua uma resposta truncada preservando o rascunho atual na pilha de desfazer.
    pub fn continue_truncated(&mut self, cx: &mut Context<Self>) {
        if self.phase.busy() || self.visible_result().is_none() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };
        if !self.guard_provider_setup(cx) {
            return;
        }
        let Some((generation, original, partial, profile_id, cancel)) = self.begin_continue_state()
        else {
            return;
        };
        self.spawn_enhance_job(
            EnhanceRun {
                backend,
                generation,
                cancel,
                original_prompt: original.clone(),
                prompt: original,
                profile_override: profile_id,
                prior_result: Some(partial),
                refinement: None,
                continuation: true,
            },
            cx,
        );
    }

    pub fn refine(&mut self, instruction: String, cx: &mut Context<Self>) {
        if self.phase.busy() || instruction.trim().is_empty() || self.result.is_none() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };
        if !self.guard_provider_setup(cx) {
            return;
        }
        let Some((generation, original, prior_result, instruction, cancel)) =
            self.begin_refine_state(instruction)
        else {
            return;
        };
        self.spawn_enhance_job(
            EnhanceRun {
                backend,
                generation,
                cancel,
                prompt: original.clone(),
                original_prompt: original,
                profile_override: None,
                prior_result: Some(prior_result),
                refinement: Some(instruction),
                continuation: false,
            },
            cx,
        );
    }

    fn begin_enhance_state(&mut self, prompt: String) -> (u64, CancellationToken) {
        if let Some(ab) = self.ab_compare.take() {
            ab.gather_cancel.cancel();
            ab.slot_a.cancel.cancel();
            ab.slot_b.cancel.cancel();
        }
        self.enhance_gen = self.enhance_gen.wrapping_add(1);
        let generation = self.enhance_gen;
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());
        let previous = self.result.take();
        self.push_undo(UndoEntry {
            text: prompt,
            result: previous,
        });
        self.stream = None;
        self.stream_continuation = None;
        self.paste_recovery = None;
        self.paste_manual_retry_only = false;
        self.mini_review_pending = false;
        self.phase = Phase::Gathering;
        (generation, cancel)
    }

    fn begin_continue_state(
        &mut self,
    ) -> Option<(u64, String, String, Option<String>, CancellationToken)> {
        if self.phase.busy() {
            return None;
        }
        let current = self.visible_result()?;
        let original = current.original.clone();
        let partial = current.text.clone();
        if partial.trim().is_empty() {
            return None;
        }
        let profile_id = current.profile_id.clone();
        let model = if current.model.trim().is_empty() {
            self.chain_labels()
                .first()
                .cloned()
                .unwrap_or_else(|| "…".into())
        } else {
            current.model.clone()
        };
        let (generation, cancel) = self.begin_enhance_state(original.clone());
        self.stream_continuation = Some((partial.clone(), String::new()));
        self.stream = Some(StreamingState {
            profile_id: profile_id.clone().unwrap_or_default(),
            model,
            text: partial.clone(),
            started_at: std::time::Instant::now(),
            truncated: false,
        });
        Some((generation, original, partial, profile_id, cancel))
    }

    /// Resolve o par efetivo `(Modelo A, Modelo B)` para comparação A/B inline.
    pub fn effective_ab_models(&self) -> (Option<String>, Option<String>) {
        let valid = |id: &Option<String>| {
            id.as_deref()
                .filter(|target| self.profiles.iter().any(|p| p.id == *target))
                .map(str::to_string)
        };
        let model_a = valid(&self.ab_model_a)
            .or_else(|| {
                self.active_profile_id()
                    .filter(|target| self.profiles.iter().any(|p| p.id == *target))
                    .map(str::to_string)
            })
            .or_else(|| self.profiles.first().map(|p| p.id.clone()));
        let model_b = valid(&self.ab_model_b).or_else(|| {
            self.profiles
                .iter()
                .find(|p| Some(p.id.as_str()) != model_a.as_deref())
                .map(|p| p.id.clone())
        });
        (model_a, model_b)
    }

    /// Rótulo curto de um perfil pelo ID (para exibir nos seletores de Modelo A / Modelo B).
    pub fn ab_model_label(&self, profile_id: Option<&str>) -> Option<String> {
        let id = profile_id?;
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.label.split(" (").next().unwrap_or(&p.label).to_string())
    }

    /// Atualiza o modelo escolhido para o slot A ou B.
    pub fn set_ab_model(&mut self, slot: AbSlotId, profile_id: String, cx: &mut Context<Self>) {
        match slot {
            AbSlotId::A => self.ab_model_a = Some(profile_id),
            AbSlotId::B => self.ab_model_b = Some(profile_id),
        }
        cx.notify();
    }

    /// `true` quando há uma comparação A/B em execução (coleta ou streaming).
    pub fn ab_compare_busy(&self) -> bool {
        self.ab_compare
            .as_ref()
            .is_some_and(AbCompareState::is_busy)
    }

    /// `true` quando dois modelos configurados estão prontos para disparar uma comparação A/B.
    pub fn can_start_ab_compare(&self) -> bool {
        if self.phase.busy() || self.ab_compare_busy() {
            return false;
        }
        let (a, b) = self.effective_ab_models();
        a.is_some() && b.is_some()
    }

    /// Inicia comparação A/B paralela: coleta contexto e mascara segredos uma única vez,
    /// depois dispara Modelo A e Modelo B em paralelo no runtime Tokio compartilhado.
    pub fn start_ab_compare(&mut self, prompt: String, cx: &mut Context<Self>) {
        if self.phase.busy() || self.ab_compare_busy() {
            return;
        }
        if prompt.trim().is_empty() {
            let text = tx(self.lang, "ui.empty_prompt").to_string();
            self.notify_user(text, cx);
            return;
        }
        let Some(backend) = self.backend.clone() else {
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };
        let (Some(model_a), Some(model_b)) = self.effective_ab_models() else {
            let text = tx(self.lang, "improve.ab_need_two_models").to_string();
            self.notify_user(text, cx);
            return;
        };

        let label_a = self
            .profiles
            .iter()
            .find(|p| p.id == model_a)
            .map_or_else(|| model_a.clone(), |p| p.label.clone());
        let label_b = self
            .profiles
            .iter()
            .find(|p| p.id == model_b)
            .map_or_else(|| model_b.clone(), |p| p.label.clone());

        self.enhance_gen = self.enhance_gen.wrapping_add(1);
        let generation = self.enhance_gen;
        let gather_cancel = CancellationToken::new();
        let cancel_a = CancellationToken::new();
        let cancel_b = CancellationToken::new();

        self.ab_compare = Some(AbCompareState {
            generation,
            original_prompt: prompt.clone(),
            sent_prompt: prompt.clone(),
            slot_a: AbSlot {
                slot: AbSlotId::A,
                profile_id: model_a.clone(),
                label: label_a,
                phase: AbSlotPhase::Gathering,
                cancel: cancel_a.clone(),
            },
            slot_b: AbSlot {
                slot: AbSlotId::B,
                profile_id: model_b.clone(),
                label: label_b,
                phase: AbSlotPhase::Gathering,
                cancel: cancel_b.clone(),
            },
            adopted: None,
            secrets: 0,
            masked_labels: Vec::new(),
            redactions: Vec::new(),
            dropped_attachments: Vec::new(),
            gather_cancel: gather_cancel.clone(),
        });

        let live_vars_gen = self.live_vars_gen;
        let request = self.context_request(&prompt);
        let preview = self.cached_preview_for(&prompt, request.root.as_deref(), false);
        let excluded = self.excluded.clone();
        let quick = self.quick.clone();
        let structure = match &quick {
            QuickSel::Structure(id) => find_structure(id, &self.structures),
            _ => None,
        };
        let style = match &quick {
            QuickSel::Style(s) => *s,
            _ => Style::parse(&self.settings.style).unwrap_or(Style::Balanced),
        };
        let project_key = self.project_key();
        let rules = applicable_rules(&self.rules, &request.workspace_name, project_key.as_deref());
        let (var_root, var_workspace) = (request.root.clone(), request.workspace_name.clone());
        let (settings, prefs, profiles, clis, attachments) = (
            self.settings.clone(),
            self.prefs.clone(),
            self.profiles.clone(),
            self.clis.clone(),
            self.attachments.clone(),
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let gathered = match preview {
                Some(block) => Ok(block),
                None => {
                    backend
                        .engine
                        .gather_async(request, gather_cancel.clone())
                        .await
                }
            };
            let Ok(mut block) = gathered else {
                let _ = this.update(cx, |state, cx| {
                    if let Some(ab) = &mut state.ab_compare
                        && ab.generation == generation
                    {
                        if ab.slot_a.phase.busy() {
                            ab.slot_a.phase = AbSlotPhase::Cancelled;
                        }
                        if ab.slot_b.phase.busy() {
                            ab.slot_b.phase = AbSlotPhase::Cancelled;
                        }
                        cx.notify();
                    }
                });
                return;
            };

            filter_preview(&mut block, &excluded);

            let wants_clipboard = mentions_clipboard(&prompt)
                || rules.iter().any(|r| mentions_clipboard(r))
                || structure.as_ref().is_some_and(|s| {
                    mentions_clipboard(&s.label) || s.sections.iter().any(|t| mentions_clipboard(t))
                });
            let clipboard = if wants_clipboard {
                this.update(cx, |_, cx| {
                    cx.read_from_clipboard().and_then(|item| item.text())
                })
                .ok()
                .flatten()
            } else {
                None
            };
            let captured_selection = this
                .update(cx, |state, _| state.captured_selection.clone())
                .ok()
                .flatten();
            let base_vars = cx
                .background_executor()
                .spawn(async move {
                    Variables::from_project(var_root.as_deref(), &var_workspace, clipboard)
                })
                .await;
            let live = Variables {
                clipboard: None,
                ..base_vars.clone()
            };
            let mut vars = base_vars.with_now();
            vars.selection = captured_selection;

            let still_active = this
                .update(cx, |state, _| {
                    let Some(ab) = &state.ab_compare else {
                        return false;
                    };
                    if ab.generation != generation {
                        return false;
                    }
                    state.apply_live_vars(live_vars_gen, live);
                    true
                })
                .unwrap_or(false);
            if !still_active {
                return;
            }

            let rules = expand_all(&rules, &vars);
            let structure = structure.map(|s| expand_structure(&s, &vars));
            let ab_job = AbRunJob {
                backend: backend.clone(),
                prompt: expand(&prompt, &vars),
                context: block.clone(),
                style,
                structure,
                agent: settings.agent.clone(),
                output_language: settings.output_language.clone(),
                custom_instructions: settings.custom_instructions.clone(),
                rules,
                attachments,
                mask_secrets: prefs.mask_secrets,
                profiles,
                clis,
                model_a: model_a.clone(),
                model_b: model_b.clone(),
                fallback_on: settings.fallback_on,
                timeout_s: settings.timeout_seconds,
                allow_env: settings.allow_env_keys,
            };

            let runtime = promptlens_core::runtime::shared();
            let prepared_res = runtime
                .spawn(prepare_ab_job(ab_job, gather_cancel.clone()))
                .await;
            let prepared = match prepared_res {
                Ok(Ok(prepared)) => Arc::new(prepared),
                Ok(Err(_cancelled)) => {
                    let _ = this.update(cx, |state, cx| {
                        if let Some(ab) = &mut state.ab_compare
                            && ab.generation == generation
                        {
                            if ab.slot_a.phase.busy() {
                                ab.slot_a.phase = AbSlotPhase::Cancelled;
                            }
                            if ab.slot_b.phase.busy() {
                                ab.slot_b.phase = AbSlotPhase::Cancelled;
                            }
                            cx.notify();
                        }
                    });
                    return;
                }
                Err(error) => {
                    let msg = error.to_string();
                    let _ = this.update(cx, |state, cx| {
                        if let Some(ab) = &mut state.ab_compare
                            && ab.generation == generation
                        {
                            if ab.slot_a.phase.busy() {
                                ab.slot_a.phase = AbSlotPhase::Failed(msg.clone());
                            }
                            if ab.slot_b.phase.busy() {
                                ab.slot_b.phase = AbSlotPhase::Failed(msg.clone());
                            }
                            cx.notify();
                        }
                    });
                    return;
                }
            };

            let (total_secrets, masked_labels, redactions) = AppState::collect_redactions_summary(
                &block,
                prepared.prompt_secrets,
                &prepared.redactions,
            );

            let should_dispatch = this
                .update(cx, |state, cx| {
                    let Some(ab) = &mut state.ab_compare else {
                        return false;
                    };
                    if ab.generation != generation {
                        return false;
                    }
                    ab.sent_prompt = prepared.sent_prompt.clone();
                    ab.secrets = total_secrets;
                    ab.masked_labels = masked_labels;
                    ab.redactions = redactions;
                    ab.dropped_attachments = prepared.dropped_attachments.clone();
                    let now = std::time::Instant::now();
                    if !ab.slot_a.cancel.is_cancelled() {
                        ab.slot_a.phase = AbSlotPhase::Streaming(StreamingState {
                            profile_id: ab.slot_a.profile_id.clone(),
                            model: ab.slot_a.label.clone(),
                            text: String::new(),
                            started_at: now,
                            truncated: false,
                        });
                    }
                    if !ab.slot_b.cancel.is_cancelled() {
                        ab.slot_b.phase = AbSlotPhase::Streaming(StreamingState {
                            profile_id: ab.slot_b.profile_id.clone(),
                            model: ab.slot_b.label.clone(),
                            text: String::new(),
                            started_at: now,
                            truncated: false,
                        });
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !should_dispatch {
                return;
            }

            for (slot_id, use_slot_b, slot_cancel) in [
                (AbSlotId::A, false, cancel_a),
                (AbSlotId::B, true, cancel_b),
            ] {
                let (stream_tx, stream_rx) = stream_channel();
                let handle = runtime.spawn(run_ab_slot(
                    prepared.clone(),
                    use_slot_b,
                    slot_cancel.clone(),
                    Some(stream_tx),
                ));

                let stream_this = this.clone();
                let stream_cancel = slot_cancel.clone();
                cx.spawn(async move |cx| {
                    let executor = cx.background_executor().clone();
                    drive_stream_consumer(
                        stream_rx,
                        stream_cancel,
                        |dur| executor.timer(dur),
                        |action| match action {
                            StreamConsumerAction::Batch(batch) => stream_this
                                .update(cx, |state, cx| {
                                    if state.apply_ab_stream_events(generation, slot_id, &batch) {
                                        cx.notify();
                                    }
                                    state
                                        .ab_compare
                                        .as_ref()
                                        .is_some_and(|ab| ab.generation == generation)
                                })
                                .unwrap_or(false),
                            StreamConsumerAction::IdleTick => stream_this
                                .update(cx, |state, cx| {
                                    let active = state.ab_compare.as_ref().is_some_and(|ab| {
                                        ab.generation == generation
                                            && matches!(
                                                ab.slot(slot_id).phase,
                                                AbSlotPhase::Streaming(_)
                                            )
                                    });
                                    if active {
                                        cx.notify();
                                    }
                                    active
                                })
                                .unwrap_or(false),
                        },
                    )
                    .await;
                })
                .detach();

                let finish_this = this.clone();
                let block_for_slot = block.clone();
                let original_for_slot = prompt.clone();
                let quick_for_slot = quick.clone();
                cx.spawn(async move |cx| {
                    let outcome = handle.await;
                    let _ = finish_this.update(cx, |state, cx| match outcome {
                        Ok(outcome) => state.finish_ab_slot(
                            generation,
                            slot_id,
                            outcome,
                            &block_for_slot,
                            original_for_slot,
                            quick_for_slot,
                            cx,
                        ),
                        Err(error) => {
                            if let Some(ab) = &mut state.ab_compare
                                && ab.generation == generation
                            {
                                ab.slot_mut(slot_id).phase = AbSlotPhase::Failed(error.to_string());
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            }
        })
        .detach();
    }

    fn apply_ab_stream_events(
        &mut self,
        generation: u64,
        slot_id: AbSlotId,
        events: &[StreamEvent],
    ) -> bool {
        let Some(ab) = &mut self.ab_compare else {
            return false;
        };
        if ab.generation != generation {
            return false;
        }
        let slot = ab.slot_mut(slot_id);
        let AbSlotPhase::Streaming(st) = &mut slot.phase else {
            return false;
        };
        let mut changed = false;
        for ev in events {
            match ev {
                StreamEvent::Started { profile_id, model } => {
                    st.profile_id = profile_id.clone();
                    if !model.is_empty() {
                        st.model = model.clone();
                    }
                    changed = true;
                }
                StreamEvent::Delta(chunk) => {
                    st.text.push_str(chunk);
                    changed = true;
                }
                StreamEvent::Reset => {
                    st.text.clear();
                    changed = true;
                }
                StreamEvent::Truncated => {
                    st.truncated = true;
                    changed = true;
                }
            }
        }
        changed
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Finaliza um slot A/B com resultado, contexto, prompt original e modo rápido."
    )]
    fn finish_ab_slot(
        &mut self,
        generation: u64,
        slot_id: AbSlotId,
        outcome: RunOutcome,
        block: &ContextBlock,
        original: String,
        quick: QuickSel,
        cx: &mut Context<Self>,
    ) {
        if let Some(telemetry) = outcome.telemetry.clone() {
            self.telemetry = telemetry;
            self.sync_process_cache(cx);
        }
        let lang = self.lang;
        let built = match &outcome.result {
            Ok(out) => {
                if let Some(pid) = &out.profile_id {
                    self.conn.insert(pid.clone(), Conn::Ok(out.ms));
                }
                let enhanced = self.build_enhanced(out, block, &outcome, original, quick, lang);
                AbSlotPhase::Done(Box::new(enhanced))
            }
            Err(error) => {
                if error.error.code == promptlens_core::error::ErrorCode::Cancelled {
                    AbSlotPhase::Cancelled
                } else {
                    let mut text = promptlens_core::i18n::error_text(lang, &error.error);
                    for a in error.attempts.iter().filter(|a| !a.ok) {
                        let raw = a.error.as_deref().unwrap_or("");
                        if a.error.is_some() || a.error_key.is_some() || a.class.is_some() {
                            let name = outcome
                                .labels
                                .get(&a.profile_id)
                                .cloned()
                                .unwrap_or_else(|| a.profile_id.clone());
                            text.push_str(&format!("\n{name} — {}", attempt_reason(lang, a, raw)));
                        }
                    }
                    AbSlotPhase::Failed(text)
                }
            }
        };
        if let Some(ab) = &mut self.ab_compare
            && ab.generation == generation
            && ab.slot(slot_id).phase != AbSlotPhase::Cancelled
        {
            ab.slot_mut(slot_id).phase = built;
            cx.notify();
        }
    }

    /// Cancela apenas um dos dois slots A/B sem interromper o outro.
    pub fn cancel_ab_slot(&mut self, slot_id: AbSlotId, cx: &mut Context<Self>) {
        if let Some(ab) = &mut self.ab_compare {
            let slot = ab.slot_mut(slot_id);
            slot.cancel.cancel();
            if slot.phase.busy() {
                slot.phase = AbSlotPhase::Cancelled;
            }
            if !ab.is_busy() {
                ab.gather_cancel.cancel();
            }
            cx.notify();
        }
    }

    /// Cancela ambos os slots A/B.
    pub fn cancel_ab_compare(&mut self, cx: &mut Context<Self>) {
        if let Some(ab) = &mut self.ab_compare {
            ab.gather_cancel.cancel();
            ab.slot_a.cancel.cancel();
            ab.slot_b.cancel.cancel();
            if ab.slot_a.phase.busy() {
                ab.slot_a.phase = AbSlotPhase::Cancelled;
            }
            if ab.slot_b.phase.busy() {
                ab.slot_b.phase = AbSlotPhase::Cancelled;
            }
            cx.notify();
        }
    }

    /// Adota o resultado de um slot A/B como resultado ativo e salva no histórico SQLite.
    pub fn adopt_ab_slot(&mut self, slot_id: AbSlotId, cx: &mut Context<Self>) -> bool {
        let Some((enhanced, sent_prompt)) = self.ab_compare.as_ref().and_then(|ab| {
            if let AbSlotPhase::Done(enhanced) = &ab.slot(slot_id).phase {
                Some(((**enhanced).clone(), ab.sent_prompt.clone()))
            } else {
                None
            }
        }) else {
            return false;
        };
        if let Some(current) = self.result.replace(enhanced.clone()) {
            self.push_undo_entry(UndoEntry {
                text: current.original.clone(),
                result: Some(current),
            });
        }
        self.phase = Phase::Done;
        self.mini_review_pending = true;
        if let Some(ab) = &mut self.ab_compare {
            ab.adopted = Some(slot_id);
        }
        let out = EnhanceOutput {
            text: enhanced.text.clone(),
            truncated: enhanced.truncated,
            profile_id: enhanced.profile_id.clone(),
            model: Some(enhanced.model.clone()),
            bypassed: enhanced.bypassed,
            attempts: Vec::new(),
            ms: enhanced.ms,
        };
        self.save_history_entry(&out, &sent_prompt, cx);
        cx.notify();
        true
    }

    /// Fecha o painel de comparação A/B, cancelando eventuais slots ainda em execução.
    pub fn dismiss_ab_compare(&mut self, cx: &mut Context<Self>) {
        if self.ab_compare.is_some() {
            self.cancel_ab_compare(cx);
            self.ab_compare = None;
            cx.notify();
        }
    }

    /// Todas as estruturas disponíveis (embutidas + personalizadas).
    pub fn all_structures(&self) -> Vec<Structure> {
        built_in_structures()
            .into_iter()
            .chain(self.structures.iter().cloned())
            .collect()
    }

    /// Resolve o par efetivo `(Estrutura A, Estrutura B)` para a avaliação offline.
    pub fn effective_eval_structures(&self) -> (Option<Structure>, Option<Structure>) {
        let all = self.all_structures();
        let find = |id: &Option<String>| {
            id.as_deref()
                .and_then(|target| all.iter().find(|s| s.id == target).cloned())
        };
        let struct_a = find(&self.eval_struct_a)
            .or_else(|| find(&self.settings.structure_id))
            .or_else(|| all.first().cloned());
        let struct_b = find(&self.eval_struct_b)
            .or_else(|| {
                all.iter()
                    .find(|s| Some(s.id.as_str()) != struct_a.as_ref().map(|a| a.id.as_str()))
                    .cloned()
            })
            .or_else(|| struct_a.clone());
        (struct_a, struct_b)
    }

    /// Executa a avaliação determinística offline (zero chamadas de rede) para as duas estruturas escolhidas.
    pub fn run_structure_eval(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(b)) = self.effective_eval_structures() else {
            self.eval_report = None;
            cx.notify();
            return;
        };
        self.eval_report = Some(compare_structures(&a, &b));
        cx.notify();
    }

    /// Carrega entradas salvas no SQLite com o mesmo prompt original para o seletor de comparação.
    pub fn load_compare_history(&mut self, original: String, cx: &mut Context<Self>) {
        if original.trim().is_empty() {
            self.compare_history_matches.clear();
            self.compare_history_for = None;
            return;
        }
        if self.compare_history_for.as_deref() == Some(original.as_str()) {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        self.compare_history_gen = self.compare_history_gen.wrapping_add(1);
        let generation = self.compare_history_gen;
        let query_original = original.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    backend
                        .storage
                        .history()
                        .and_then(|h| h.find_by_original(&query_original, 20))
                })
                .await;
            if let Ok(entries) = result {
                let _ = this.update(cx, |state, cx| {
                    if state.compare_history_gen != generation {
                        return;
                    }
                    state.compare_history_for = Some(original);
                    state.compare_history_matches = entries;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn begin_refine_state(
        &mut self,
        instruction: String,
    ) -> Option<(u64, String, String, String, CancellationToken)> {
        if self.phase.busy() || instruction.trim().is_empty() {
            return None;
        }
        let current = self.result.as_ref()?;
        let original = current.original.clone();
        let prior_result = current.text.clone();
        let (generation, cancel) = self.begin_enhance_state(original.clone());
        Some((generation, original, prior_result, instruction, cancel))
    }

    fn cached_preview_for(
        &self,
        prompt: &str,
        root: Option<&std::path::Path>,
        is_refinement: bool,
    ) -> Option<ContextBlock> {
        let expected_root = root.map(|p| p.display().to_string());
        self.preview
            .as_ref()
            .filter(|(text, block)| {
                (is_refinement || text == prompt)
                    && block.level == Some(self.level)
                    && block.root == expected_root
            })
            .map(|(_, block)| block.clone())
    }

    fn needs_provider_setup(&self) -> bool {
        self.backend.is_some() && self.loaded && self.primary_model_line(self.lang).is_none()
    }

    fn guard_provider_setup(&mut self, cx: &mut Context<Self>) -> bool {
        if self.needs_provider_setup() {
            let text = tx(self.lang, "ui.setup_required_notice").to_string();
            self.notify_user(text, cx);
            cx.emit(StateEvent::OpenProviderSetup);
            return false;
        }
        true
    }

    fn prepare_enhance_context(
        &self,
        original_prompt: &str,
        is_refinement: bool,
    ) -> (Request, Option<ContextBlock>) {
        let request = self.context_request(original_prompt);
        let preview =
            self.cached_preview_for(original_prompt, request.root.as_deref(), is_refinement);
        (request, preview)
    }

    fn enhance_inner(
        &mut self,
        prompt: String,
        profile_override: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.phase.busy() {
            return;
        }
        if prompt.trim().is_empty() {
            let text = tx(self.lang, "ui.empty_prompt").to_string();
            self.notify_user(text, cx);
            return;
        }
        let Some(backend) = self.backend.clone() else {
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };
        if !self.guard_provider_setup(cx) {
            return;
        }
        let original_prompt = prompt.clone();
        let (generation, cancel) = self.begin_enhance_state(original_prompt.clone());
        self.spawn_enhance_job(
            EnhanceRun {
                backend,
                generation,
                cancel,
                prompt,
                original_prompt,
                profile_override,
                prior_result: None,
                refinement: None,
                continuation: false,
            },
            cx,
        );
    }

    fn spawn_enhance_job(&mut self, run: EnhanceRun, cx: &mut Context<Self>) {
        let EnhanceRun {
            backend,
            generation,
            cancel,
            prompt,
            original_prompt,
            profile_override,
            prior_result,
            refinement,
            continuation,
        } = run;
        let live_vars_gen = self.live_vars_gen;
        let is_refinement = should_reuse_cached_preview(
            prior_result.as_deref(),
            refinement.as_deref(),
            continuation,
        );
        let (request, preview) = self.prepare_enhance_context(&original_prompt, is_refinement);
        let excluded = self.excluded.clone();
        let quick = self.quick.clone();
        let structure = match &quick {
            QuickSel::Structure(id) => find_structure(id, &self.structures),
            _ => None,
        };
        let style = match &quick {
            QuickSel::Style(s) => *s,
            _ => Style::parse(&self.settings.style).unwrap_or(Style::Balanced),
        };
        let project_key = self.project_key();
        let rules = applicable_rules(&self.rules, &request.workspace_name, project_key.as_deref());
        let (var_root, var_workspace) = (request.root.clone(), request.workspace_name.clone());
        let (settings, prefs, profiles, clis, attachments) = (
            self.settings.clone(),
            self.prefs.clone(),
            self.profiles.clone(),
            self.clis.clone(),
            self.attachments.clone(),
        );
        let effective_profile_override =
            profile_override.or_else(|| self.active_profile_override.clone());
        cx.emit(StateEvent::EnhanceStarted);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let gathered = match preview {
                Some(block) => Ok(block),
                None => backend.engine.gather_async(request, cancel.clone()).await,
            };
            let Ok(mut block) = gathered else {
                let _ = this.update(cx, |state, cx| {
                    if state.finish_cancelled_for_gen(generation) {
                        cx.emit(StateEvent::EnhanceFinished);
                        cx.notify();
                    }
                });
                return;
            };
            let active = this
                .update(cx, |state, cx| {
                    if !state.advance_gathered_for_gen(generation, &block) {
                        return false;
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !active {
                return;
            }
            // Excluir depois do orçamento evita enviar material que ficou fora da prévia.
            filter_preview(&mut block, &excluded);
            // Variáveis vivas: expandidas em regras, estrutura, prompt e instrução de refinamento.
            let wants_clipboard = mentions_clipboard(&prompt)
                || refinement.as_deref().is_some_and(mentions_clipboard)
                || rules.iter().any(|r| mentions_clipboard(r))
                || structure.as_ref().is_some_and(|s| {
                    mentions_clipboard(&s.label) || s.sections.iter().any(|t| mentions_clipboard(t))
                });
            let clipboard = if wants_clipboard {
                this.update(cx, |_, cx| {
                    cx.read_from_clipboard().and_then(|item| item.text())
                })
                .ok()
                .flatten()
            } else {
                None
            };
            let captured_selection = this
                .update(cx, |state, _| state.captured_selection.clone())
                .ok()
                .flatten();
            let base_vars = cx
                .background_executor()
                .spawn(async move {
                    Variables::from_project(var_root.as_deref(), &var_workspace, clipboard)
                })
                .await;
            let live = Variables {
                clipboard: None,
                ..base_vars.clone()
            };
            let mut vars = base_vars.with_now();
            vars.selection = captured_selection;
            let still_active = this
                .update(cx, |state, _| {
                    if state.enhance_gen != generation {
                        return false;
                    }
                    state.apply_live_vars(live_vars_gen, live);
                    true
                })
                .unwrap_or(false);
            if !still_active {
                return;
            }
            let rules = expand_all(&rules, &vars);
            let structure = structure.map(|s| expand_structure(&s, &vars));
            let expanded_refinement = refinement.map(|instr| expand(&instr, &vars));
            let job = RunJob {
                backend: backend.clone(),
                prompt: expand(&prompt, &vars),
                prior_result,
                refinement: expanded_refinement,
                continuation,
                context: block.clone(),
                style,
                structure,
                agent: settings.agent.clone(),
                output_language: settings.output_language.clone(),
                custom_instructions: settings.custom_instructions.clone(),
                rules,
                attachments,
                mask_secrets: prefs.mask_secrets,
                profiles,
                clis,
                preferred: effective_profile_override
                    .or_else(|| settings.preferred_profile_id.clone()),
                fallback: settings.fallback_enabled,
                fallback_on: settings.fallback_on,
                timeout_s: settings.timeout_seconds,
                allow_env: settings.allow_env_keys,
            };
            let (stream_tx, stream_rx) = stream_channel();
            let handle = promptlens_core::runtime::shared().spawn(run_job(
                job,
                cancel.clone(),
                Some(stream_tx),
            ));
            let stream_this = this.clone();
            let stream_cancel = cancel.clone();
            cx.spawn(async move |cx| {
                let executor = cx.background_executor().clone();
                drive_stream_consumer(
                    stream_rx,
                    stream_cancel,
                    |dur| executor.timer(dur),
                    |action| match action {
                        StreamConsumerAction::Batch(batch) => stream_this
                            .update(cx, |state, cx| {
                                if state.enhance_gen != generation {
                                    return false;
                                }
                                if state.apply_stream_events(generation, &batch) {
                                    cx.notify();
                                }
                                true
                            })
                            .unwrap_or(false),
                        StreamConsumerAction::IdleTick => stream_this
                            .update(cx, |state, cx| {
                                if state.enhance_gen != generation || state.phase != Phase::Calling
                                {
                                    return false;
                                }
                                cx.notify();
                                true
                            })
                            .unwrap_or(false),
                    },
                )
                .await;
            })
            .detach();
            let outcome = handle.await;
            let _ = this.update(cx, |state, cx| match outcome {
                Ok(outcome) => {
                    state.finish_enhance(generation, outcome, block, original_prompt, quick, cx)
                }
                Err(error) => {
                    if state.apply_join_error_for_gen(generation, error.to_string()) {
                        cx.emit(StateEvent::EnhanceFinished);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn apply_enhance_outcome(
        &mut self,
        generation: u64,
        outcome: &RunOutcome,
        block: &ContextBlock,
        original: String,
        quick: QuickSel,
        lang: Lang,
    ) -> Option<EnhanceOutput> {
        if self.enhance_gen != generation || self.phase == Phase::Cancelled {
            return None;
        }
        self.cancel = None;
        self.stream = None;
        self.stream_continuation = None;
        match &outcome.result {
            Ok(out) => {
                if let Some(pid) = &out.profile_id {
                    self.conn.insert(pid.clone(), Conn::Ok(out.ms));
                }
                let enhanced = self.build_enhanced(out, block, outcome, original, quick, lang);
                self.result = Some(enhanced);
                self.phase = Phase::Done;
                self.mini_review_pending = true;
                Some(out.clone())
            }
            Err(error) => {
                let mut text = promptlens_core::i18n::error_text(lang, &error.error);
                if error.error.code == promptlens_core::error::ErrorCode::Cancelled {
                    self.phase = Phase::Cancelled;
                } else {
                    let primary_attempt = error
                        .attempts
                        .iter()
                        .find(|a| !a.ok && a.class.is_some())
                        .or_else(|| error.attempts.iter().find(|a| !a.ok));
                    let primary_class = primary_attempt
                        .and_then(|a| a.class)
                        .or_else(|| Some(classify_error(&error.error)));
                    let failed_profile_id = primary_attempt.map(|a| a.profile_id.clone());
                    for a in error.attempts.iter().filter(|a| !a.ok) {
                        let raw = a.error.as_deref().unwrap_or("");
                        if a.error.is_some() || a.error_key.is_some() || a.class.is_some() {
                            let name = outcome
                                .labels
                                .get(&a.profile_id)
                                .cloned()
                                .unwrap_or_else(|| a.profile_id.clone());
                            text.push_str(&format!("\n{name} — {}", attempt_reason(lang, a, raw)));
                        }
                    }
                    self.phase = Phase::Failed {
                        message: text,
                        primary_class,
                        failed_profile_id,
                    };
                    self.mini_review_pending = true;
                }
                if let Some(entry) = self.undo.pop_back() {
                    self.result = entry.result;
                }
                None
            }
        }
    }

    fn finish_enhance(
        &mut self,
        generation: u64,
        outcome: RunOutcome,
        block: ContextBlock,
        original: String,
        quick: QuickSel,
        cx: &mut Context<Self>,
    ) {
        if self.enhance_gen != generation || self.phase == Phase::Cancelled {
            return;
        }
        if let Some(telemetry) = outcome.telemetry.clone() {
            self.telemetry = telemetry;
            self.sync_process_cache(cx);
        }
        if let Some(out) =
            self.apply_enhance_outcome(generation, &outcome, &block, original, quick, self.lang)
        {
            self.save_history_entry(&out, &outcome.sent_prompt, cx);
            if let Some(summary) = crate::engine::summarize_dropped_attachments(
                self.lang,
                &outcome.dropped_attachments,
            ) {
                self.notify_user(summary, cx);
            }
        }
        cx.emit(StateEvent::EnhanceFinished);
        cx.notify();
    }

    fn build_enhanced(
        &self,
        out: &EnhanceOutput,
        block: &ContextBlock,
        outcome: &RunOutcome,
        original: String,
        quick: QuickSel,
        lang: Lang,
    ) -> Enhanced {
        let label_of = |id: &str| {
            outcome
                .labels
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.to_string())
        };
        let model = out.profile_id.as_deref().map(label_of).unwrap_or_default();
        let failed: Vec<FallbackLine> = out
            .attempts
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.ok)
            .map(|(idx, a)| {
                let next_target = out
                    .attempts
                    .get(idx + 1)
                    .map(|next| label_of(&next.profile_id))
                    .unwrap_or_else(|| model.clone());
                FallbackLine {
                    profile_id: a.profile_id.clone(),
                    from: label_of(&a.profile_id),
                    reason: a
                        .error
                        .as_deref()
                        .map(|e| attempt_reason(lang, a, e))
                        .unwrap_or_default(),
                    next_target,
                }
            })
            .collect();
        let fell_back =
            (!failed.is_empty() && out.profile_id.is_some()).then(|| (failed, model.clone()));
        let masked_labels = self.active_context_masked_labels();
        let mut redactions = outcome.redactions.clone();
        for item in &block.items {
            if !item.masked_secrets.is_empty() {
                redactions.push(RedactionGroup {
                    source: RedactionSource::Context(item.label.clone()),
                    entries: item.masked_secrets.clone(),
                });
            }
        }
        Enhanced {
            text: out.text.clone(),
            original,
            model,
            profile_id: out.profile_id.clone(),
            ms: out.ms,
            bypassed: out.bypassed,
            truncated: out.truncated,
            quick,
            fell_back,
            secrets: block.secrets_masked + outcome.prompt_secrets,
            masked_labels,
            redactions,
            notes: block.notes.clone(),
            redacted_files: outcome.redacted_files.clone(),
            dropped_attachments: outcome.dropped_attachments.clone(),
        }
    }

    fn collect_redactions_summary(
        block: &ContextBlock,
        prompt_secrets: usize,
        base_redactions: &[RedactionGroup],
    ) -> (usize, Vec<String>, Vec<RedactionGroup>) {
        let mut redactions = base_redactions.to_vec();
        let mut masked_labels = Vec::new();
        for item in &block.items {
            if !item.masked_secrets.is_empty() {
                masked_labels.push(item.label.clone());
                redactions.push(RedactionGroup {
                    source: RedactionSource::Context(item.label.clone()),
                    entries: item.masked_secrets.clone(),
                });
            }
        }
        (
            block.secrets_masked + prompt_secrets,
            masked_labels,
            redactions,
        )
    }

    fn save_history_entry(
        &mut self,
        out: &EnhanceOutput,
        sent_prompt: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.prefs.save_history || out.bypassed {
            return;
        }
        self.flush_pending_history_clear_and_sync(cx);
        let entry = NewEntry {
            project: self.project_key(),
            model: out.model.clone().unwrap_or_default(),
            profile_id: out.profile_id.clone().unwrap_or_default(),
            style: self.settings.style.clone(),
            original: sent_prompt.to_string(),
            enhanced: out.text.clone(),
            duration_ms: i64::try_from(out.ms).unwrap_or(i64::MAX),
        };
        let Some(backend) = self.backend.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { backend.storage.history().and_then(|h| h.add(&entry)) })
                .await;
            let added = result.is_ok();
            let updated = this.update(cx, |state, cx| match result {
                Ok(_) => {
                    state.history_count += 1;
                    if !state.has_history_filters() {
                        state.history_match_count += 1;
                    }
                    state.history_filters_dirty = true;
                    state.history_filters_gen += 1;
                    state.compare_history_for = None;
                    state.sync_process_cache(cx);
                    cx.notify();
                }
                Err(error) => state.report_save(Err(error.into()), cx),
            });
            if updated.is_err() && added {
                cx.update(|cx| {
                    mutate_cached_snapshot(cx, |snap| snap.history_count += 1);
                });
            }
        })
        .detach();
    }

    /// Limite padrão de entradas retidas na pilha de desfazer.
    pub const UNDO_MAX_ENTRIES: usize = 20;
    /// Orçamento padrão de memória aproximada (2 MiB) para a pilha de desfazer.
    pub const UNDO_MAX_BYTES: usize = 2 * 1024 * 1024;

    pub(crate) fn undo_bytes(&self) -> usize {
        self.undo.iter().fold(0usize, |acc, entry| {
            acc.saturating_add(entry.approx_bytes())
        })
    }

    /// Empilha uma entrada de desfazer removendo `redacted_files` do snapshot e
    /// descartando as entradas mais antigas quando os limites de quantidade ou bytes forem excedidos.
    pub(crate) fn push_undo(&mut self, mut entry: UndoEntry) {
        if let Some(result) = &mut entry.result {
            result.redacted_files.clear();
        }
        self.undo.push_back(entry);
        while self.undo.len() > Self::UNDO_MAX_ENTRIES {
            self.undo.pop_front();
        }
        let mut total_bytes = self.undo_bytes();
        while self.undo.len() > 1 && total_bytes > Self::UNDO_MAX_BYTES {
            if let Some(evicted) = self.undo.pop_front() {
                total_bytes = total_bytes.saturating_sub(evicted.approx_bytes());
            }
        }
    }

    fn undo_state(&mut self) -> Option<String> {
        let entry = self.undo.pop_back()?;
        self.result = entry.result;
        self.phase = if self.result.is_some() {
            Phase::Done
        } else {
            Phase::Idle
        };
        Some(entry.text)
    }

    /// `Desfazer`: volta ao texto e ao resultado anteriores ao último "Melhorar".
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.undo_state() {
            cx.emit(StateEvent::SetComposer(text));
            cx.notify();
        }
    }

    /// Edição do rascunho: o texto do resultado muda, o original e o desfazer continuam.
    pub fn set_result_text(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(result) = &mut self.result {
            result.text = text;
            cx.notify();
        }
    }

    pub fn active_context_secrets(&self) -> usize {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .map(|c| c.secrets_masked)
            .sum()
    }

    /// Substitui o resultado ativo por uma versão anterior empilhando o estado atual em `undo`.
    pub fn switch_result_version_undoable(&mut self, next: Enhanced, cx: &mut Context<Self>) {
        self.switch_result_version_state(next);
        cx.notify();
    }

    pub(crate) fn switch_result_version_state(&mut self, next: Enhanced) {
        if let Some(current) = self.result.replace(next) {
            self.push_undo(UndoEntry {
                text: current.original.clone(),
                result: Some(current),
            });
        }
    }

    /// Itens de contexto ativos (não excluídos), prontos para empacotamento em `<project_context>`.
    pub fn active_context_items(&self) -> Vec<promptlens_core::context::Item> {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .map(|c| promptlens_core::context::Item {
                id: c.id.clone(),
                kind: c.kind.clone(),
                label: c.label.clone(),
                note: c.note.clone(),
                content: c.content.clone(),
                chars: c.chars,
                secrets_masked: c.secrets_masked,
                masked_secrets: c.masked_secrets.clone(),
            })
            .collect()
    }

    /// Payload XML `<project_context>` empacotado com os itens ativos atuais (já redigidos).
    pub fn packed_context_preview(&self) -> String {
        let items = self.active_context_items();
        promptlens_core::context::format_project_context(&items)
    }

    /// Entradas nomeadas de segredos mascarados nos itens de contexto ativos (pré-envio).
    pub fn active_context_redactions(&self) -> Vec<RedactionGroup> {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id) && !c.masked_secrets.is_empty())
            .map(|c| RedactionGroup {
                source: RedactionSource::Context(c.label.clone()),
                entries: c.masked_secrets.clone(),
            })
            .collect()
    }

    /// Rótulos dos itens de contexto ativos que tiveram segredos mascarados.
    pub fn active_context_masked_labels(&self) -> Vec<String> {
        self.context
            .iter()
            .filter(|c| c.masked && !self.excluded.contains(&c.id))
            .map(|c| c.label.clone())
            .collect()
    }

    /// Substitui o texto do resultado empilhando o estado atual em `undo` (usado por reversões do diff).
    pub fn replace_result_text_undoable(&mut self, text: String, cx: &mut Context<Self>) {
        if self.push_result_undo_and_replace(text) {
            cx.notify();
        }
    }

    fn push_result_undo_and_replace(&mut self, text: String) -> bool {
        let Some(current) = self.result.clone() else {
            return false;
        };
        if current.text == text {
            return false;
        }
        self.push_undo(UndoEntry {
            text: current.original.clone(),
            result: Some(current),
        });
        if let Some(result) = &mut self.result {
            result.text = text;
        }
        true
    }

    pub fn secrets_total(&self) -> usize {
        self.result
            .as_ref()
            .map_or_else(|| self.active_context_secrets(), |r| r.secrets)
    }

    // ------------------------------------------------------------------------------------
    // Histórico
    // ------------------------------------------------------------------------------------

    pub const HISTORY_PAGE_SIZE: usize = 100;

    fn history_page_truncate<T>(list: &mut Vec<T>, page_size: usize) -> bool {
        if list.len() > page_size {
            list.truncate(page_size);
            true
        } else {
            false
        }
    }

    pub fn history_list_item_count(&self) -> usize {
        self.history.len() + usize::from(self.history_has_more)
    }

    fn history_no_project_label(&self) -> SharedString {
        L(self.lang).t("ui.no_project_short")
    }

    fn refresh_history_no_project_labels(&mut self) {
        let label = self.history_no_project_label();
        for (entry, meta) in self.history.iter().zip(self.history_rows.iter_mut()) {
            if entry.project.is_none() {
                meta.project_label = label.clone();
            }
        }
    }

    fn sync_history_list_tail(&self) {
        let expected = self.history_list_item_count();
        let current = self.history_list.item_count();
        if current == expected {
            return;
        }
        let len = self.history.len();
        if len <= current {
            self.history_list
                .splice(len..current, usize::from(self.history_has_more));
        } else {
            self.history_list
                .reset_with_uniform_height(expected, px(HISTORY_ROW_HEIGHT_HINT));
        }
    }

    pub(crate) fn replace_history_page(&mut self, list: Vec<EntrySummary>, has_more: bool) {
        let none = self.history_no_project_label();
        self.history_rows = list
            .iter()
            .map(|entry| HistoryRowMeta::from_entry(entry, &none))
            .collect();
        self.history = list;
        self.history_has_more = has_more;
        self.history_list
            .reset_with_uniform_height(self.history_list_item_count(), px(HISTORY_ROW_HEIGHT_HINT));
    }

    pub(crate) fn append_history_page(&mut self, page: Vec<EntrySummary>, has_more: bool) {
        let old_len = self.history.len();
        let old_total = self.history_list.item_count();
        let none = self.history_no_project_label();
        self.history_rows.extend(
            page.iter()
                .map(|entry| HistoryRowMeta::from_entry(entry, &none)),
        );
        let added = page.len();
        self.history.extend(page);
        self.history_has_more = has_more;
        let new_tail = added + usize::from(has_more);
        if old_len <= old_total {
            self.history_list.splice(old_len..old_total, new_tail);
        } else {
            self.history_list.reset_with_uniform_height(
                self.history_list_item_count(),
                px(HISTORY_ROW_HEIGHT_HINT),
            );
        }
    }

    fn remove_history_entry(&mut self, id: i64) -> Option<(usize, EntrySummary, HistoryRowMeta)> {
        let idx = self.history.iter().position(|e| e.id == id)?;
        let entry = self.history.remove(idx);
        let meta = if idx < self.history_rows.len() {
            self.history_rows.remove(idx)
        } else {
            let none = self.history_no_project_label();
            HistoryRowMeta::from_entry(&entry, &none)
        };
        if idx < self.history_list.item_count() {
            self.history_list.splice(idx..idx + 1, 0);
        } else {
            self.history_list.reset_with_uniform_height(
                self.history_list_item_count(),
                px(HISTORY_ROW_HEIGHT_HINT),
            );
        }
        Some((idx, entry, meta))
    }

    fn restore_history_entry(&mut self, idx: usize, entry: EntrySummary, meta: HistoryRowMeta) {
        let pos = idx.min(self.history.len());
        self.history.insert(pos, entry);
        let meta_pos = pos.min(self.history_rows.len());
        self.history_rows.insert(meta_pos, meta);
        if pos <= self.history_list.item_count() {
            self.history_list.splice(pos..pos, 1);
        } else {
            self.history_list.reset_with_uniform_height(
                self.history_list_item_count(),
                px(HISTORY_ROW_HEIGHT_HINT),
            );
        }
    }

    pub fn current_history_query(&self) -> Query {
        Query {
            text: Some(self.history_query.clone()).filter(|t| !t.trim().is_empty()),
            project: self.history_project.clone(),
            model: self.history_model.clone(),
            style: self.history_style.clone(),
            pinned_only: self.history_pinned_only,
            before: None,
            limit: 0,
            offset: 0,
        }
    }

    pub fn has_history_filters(&self) -> bool {
        self.current_history_query().has_filters()
    }

    pub fn scoped_history_count(&self) -> i64 {
        if self.has_history_filters() {
            self.history_match_count
        } else {
            self.history_count
        }
    }

    pub fn history_empty_state(&self) -> HistoryEmptyState {
        classify_history_empty_state(
            self.history_error.is_some(),
            self.has_history_filters(),
            self.prefs.save_history,
        )
    }

    fn next_history_page_query(&self) -> Query {
        let text = Some(self.history_query.clone()).filter(|t| !t.trim().is_empty());
        let (before, offset) = if text.is_some() {
            (None, self.history.len())
        } else {
            (
                self.history.last().map(|e| (e.pinned, e.created_ms, e.id)),
                0,
            )
        };
        Query {
            text,
            project: self.history_project.clone(),
            model: self.history_model.clone(),
            style: self.history_style.clone(),
            pinned_only: self.history_pinned_only,
            before,
            limit: Self::HISTORY_PAGE_SIZE + 1,
            offset,
        }
    }

    #[cfg(test)]
    fn apply_history_detail_for_gen(&mut self, generation: u64, entry: Entry) -> bool {
        let id = entry.id;
        matches!(
            self.apply_history_detail_result_for_gen(generation, id, Ok(entry)),
            HistoryDetailOutcome::Loaded
        )
    }

    fn apply_history_detail_result_for_gen(
        &mut self,
        generation: u64,
        id: i64,
        result: Result<Entry, HistoryDetailError>,
    ) -> HistoryDetailOutcome {
        if self.history_detail_gen != generation || self.history_selected != Some(id) {
            return HistoryDetailOutcome::Ignored;
        }
        match result {
            Ok(entry) => {
                if entry.id != id {
                    return HistoryDetailOutcome::Ignored;
                }
                self.history_detail = Some(entry);
                self.history_detail_error = None;
                HistoryDetailOutcome::Loaded
            }
            Err(HistoryDetailError::NotFound) => {
                let removed = self.remove_history_entry(id);
                let next = if let Some((idx, _, _)) = removed {
                    self.history_count = (self.history_count - 1).max(0);
                    self.history_match_count = (self.history_match_count - 1).max(0);
                    self.history
                        .get(idx)
                        .or_else(|| idx.checked_sub(1).and_then(|prev| self.history.get(prev)))
                        .or_else(|| self.history.first())
                        .map(|e| e.id)
                } else {
                    self.history.first().map(|e| e.id)
                };
                self.history_selected = next;
                self.history_detail = None;
                self.history_detail_error = None;
                self.history_detail_gen += 1;
                self.history_filters_dirty = true;
                self.history_filters_gen += 1;
                HistoryDetailOutcome::Evicted { next }
            }
            Err(HistoryDetailError::Storage(msg)) => {
                self.history_detail = None;
                self.history_detail_error = Some((id, msg));
                HistoryDetailOutcome::Error
            }
        }
    }

    fn load_history_detail(&mut self, id: i64, reuse_in_composer: bool, cx: &mut Context<Self>) {
        self.history_selected = Some(id);
        self.history_detail_gen += 1;
        self.history_detail_error = None;
        let generation = self.history_detail_gen;
        if let Some(entry) = self.history_detail.as_ref().filter(|e| e.id == id) {
            if reuse_in_composer {
                let text = entry.original.clone();
                self.tab = Tab::Improve;
                cx.emit(StateEvent::SetComposer(text));
            }
            cx.notify();
            return;
        }
        self.history_detail = None;
        let wait_clear = self.inflight_history_clear.clone();
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                if let Some(barrier) = wait_clear {
                    let _ = barrier.wait();
                }
                b.storage
                    .history()
                    .and_then(|h| h.get(id))
                    .map_err(HistoryDetailError::from)
            },
            move |state, result, cx| {
                match state.apply_history_detail_result_for_gen(generation, id, result) {
                    HistoryDetailOutcome::Ignored => return,
                    HistoryDetailOutcome::Loaded => {
                        if reuse_in_composer
                            && let Some(text) =
                                state.history_detail.as_ref().map(|e| e.original.clone())
                        {
                            state.tab = Tab::Improve;
                            cx.emit(StateEvent::SetComposer(text));
                        }
                    }
                    HistoryDetailOutcome::Evicted { next } => {
                        state.sync_process_cache(cx);
                        if let Some(next_id) = next {
                            state.select_history(Some(next_id), cx);
                            return;
                        }
                    }
                    HistoryDetailOutcome::Error => {}
                }
                cx.notify();
            },
        );
    }

    pub fn select_history(&mut self, id: Option<i64>, cx: &mut Context<Self>) {
        let Some(id) = id else {
            self.history_selected = None;
            self.history_detail_gen += 1;
            self.history_detail = None;
            cx.notify();
            return;
        };
        self.load_history_detail(id, false, cx);
    }

    pub fn reuse_history(&mut self, id: i64, cx: &mut Context<Self>) {
        self.load_history_detail(id, true, cx);
    }

    fn apply_history_search_result(
        &mut self,
        generation: u64,
        filters_gen: u64,
        result: Result<HistorySearchPage, String>,
    ) -> bool {
        if self.history_gen != generation {
            return false;
        }
        match result {
            Ok(mut page) => {
                self.history_error = None;
                let has_more =
                    Self::history_page_truncate(&mut page.entries, Self::HISTORY_PAGE_SIZE);
                self.replace_history_page(page.entries, has_more);
                self.history_count = page.total_count;
                self.history_match_count = page.matched_count;
                if let Some((projects, models, styles)) = page.filters {
                    self.history_projects = projects;
                    self.history_models = models;
                    self.history_styles = styles;
                    if self.history_filters_gen == filters_gen {
                        self.history_filters_dirty = false;
                    }
                }
                if self
                    .history_selected
                    .is_none_or(|id| !self.history.iter().any(|e| e.id == id))
                {
                    self.history_selected = self.history.first().map(|e| e.id);
                }
                if self.history_selected.is_none()
                    || self
                        .history_detail
                        .as_ref()
                        .is_some_and(|e| Some(e.id) != self.history_selected)
                {
                    self.history_detail = None;
                    self.history_detail_error = None;
                    self.history_detail_gen += 1;
                } else if self
                    .history_detail_error
                    .as_ref()
                    .is_some_and(|(id, _)| Some(*id) != self.history_selected)
                {
                    self.history_detail_error = None;
                }
            }
            Err(error) => {
                self.replace_history_page(Vec::new(), false);
                self.history_selected = None;
                self.history_detail = None;
                self.history_detail_error = None;
                self.history_detail_gen += 1;
                self.history_loading_more = false;
                self.history_match_count = 0;
                self.history_error = Some(HistoryError::Search(error));
            }
        }
        true
    }

    fn apply_history_load_more_result(
        &mut self,
        generation: u64,
        result: Result<Vec<EntrySummary>, String>,
    ) -> bool {
        if self.history_gen != generation {
            return false;
        }
        self.history_loading_more = false;
        match result {
            Ok(mut page) => {
                self.history_error = None;
                let has_more = Self::history_page_truncate(&mut page, Self::HISTORY_PAGE_SIZE);
                self.append_history_page(page, has_more);
            }
            Err(error) => {
                self.history_error = Some(HistoryError::LoadMore(error));
            }
        }
        true
    }

    pub fn search_history(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        self.history_gen += 1;
        let generation = self.history_gen;
        self.spawn_history_search(generation, None, cx);
    }

    pub fn search_history_debounced(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        self.history_gen += 1;
        let generation = self.history_gen;
        self.spawn_history_search(generation, Some(Duration::from_millis(120)), cx);
    }

    pub fn retry_history(&mut self, cx: &mut Context<Self>) {
        if matches!(self.history_error, Some(HistoryError::LoadMore(_))) && !self.history.is_empty()
        {
            self.load_more_history(cx);
        } else {
            self.search_history(cx);
        }
    }

    fn execute_history_search(
        history: &History,
        query: &Query,
        fetch_filters: bool,
    ) -> Result<HistorySearchPage, String> {
        let list = history.search_summaries(query).map_err(|e| e.to_string())?;
        let total = history.count().map_err(|e| e.to_string())?;
        let matched = if query.has_filters() {
            history.count_matching(query).map_err(|e| e.to_string())?
        } else {
            total
        };
        let filters = if fetch_filters {
            let projects = history.projects().unwrap_or_default();
            let models = history.models().unwrap_or_default();
            let styles = history.styles().unwrap_or_default();
            Some((projects, models, styles))
        } else {
            None
        };
        Ok(HistorySearchPage {
            entries: list,
            total_count: total,
            matched_count: matched,
            filters,
        })
    }

    fn spawn_history_search(
        &mut self,
        generation: u64,
        delay: Option<Duration>,
        cx: &mut Context<Self>,
    ) {
        self.flush_pending_history_clear_and_sync(cx);
        // "Carregar mais" fica indisponível até a página 1 da nova busca chegar.
        self.history_has_more = false;
        self.history_loading_more = false;
        self.sync_history_list_tail();
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let query = Query {
            before: None,
            limit: Self::HISTORY_PAGE_SIZE + 1,
            offset: 0,
            ..self.current_history_query()
        };
        let fetch_filters = self.history_filters_dirty;
        let filters_gen = self.history_filters_gen;
        let wait_clear = self.inflight_history_clear.clone();
        cx.spawn(async move |this, cx| {
            if let Some(wait) = delay {
                cx.background_executor().timer(wait).await;
                let alive = this
                    .update(cx, |state, _| state.history_gen == generation)
                    .unwrap_or(false);
                if !alive {
                    return;
                }
            }
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(barrier) = wait_clear
                        && !barrier.wait()
                    {
                        return None;
                    }
                    let res = backend
                        .storage
                        .history()
                        .map_err(|e| e.to_string())
                        .and_then(|history| {
                            Self::execute_history_search(&history, &query, fetch_filters)
                        });
                    Some(res)
                })
                .await;
            let Some(result) = result else {
                return;
            };
            let _ = this.update(cx, |state, cx| {
                if state.apply_history_search_result(generation, filters_gen, result) {
                    if let Some(id) = state.history_selected
                        && state.history_detail.as_ref().is_none_or(|e| e.id != id)
                    {
                        state.select_history(Some(id), cx);
                    } else {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn load_more_history(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        if self.history_loading_more || !self.history_has_more {
            return;
        }
        let generation = self.history_gen;
        self.history_loading_more = true;
        let query = self.next_history_page_query();
        let wait_clear = self.inflight_history_clear.clone();
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                if let Some(barrier) = wait_clear
                    && !barrier.wait()
                {
                    return None;
                }
                let res = b
                    .storage
                    .history()
                    .map_err(|e| e.to_string())
                    .and_then(|history| {
                        history.search_summaries(&query).map_err(|e| e.to_string())
                    });
                Some(res)
            },
            move |state, result, cx| {
                let Some(result) = result else {
                    if state.history_gen == generation {
                        state.history_loading_more = false;
                        cx.notify();
                    }
                    return;
                };
                if state.apply_history_load_more_result(generation, result) {
                    cx.notify();
                }
            },
        );
    }

    pub fn set_history_pinned(&mut self, id: i64, pinned: bool, cx: &mut Context<Self>) {
        if let Some(detail) = self.history_detail.as_mut().filter(|e| e.id == id) {
            detail.pinned = pinned;
        }
        if let Some(idx) = self.history.iter().position(|e| e.id == id) {
            self.history[idx].pinned = pinned;
            if let Some(meta) = self.history_rows.get_mut(idx) {
                meta.pinned = pinned;
            }
        }
        cx.notify();
        self.run_bg(
            cx,
            move |b| {
                let history = b.storage.history()?;
                history.set_pinned(id, pinned)
            },
            move |state, result, cx| match result {
                Ok(true) => {
                    state.search_history(cx);
                }
                Ok(false) => {
                    cx.notify();
                }
                Err(error) => {
                    state.report_save(Err(error.into()), cx);
                    state.search_history(cx);
                }
            },
        );
    }

    pub fn export_history(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let query = self.current_history_query();
        let is_json = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.run_bg(
            cx,
            move |b| {
                let history = b.storage.history()?;
                if is_json {
                    history.export_json(&query, &path)
                } else {
                    history.export_markdown(&query, &path)
                }
            },
            move |state, result, cx| match result {
                Ok(count) => {
                    let n = count.to_string();
                    let msg = state
                        .l()
                        .f("ui.history_exported", &[("n", &n), ("name", &file_name)]);
                    state.notify_user(msg, cx);
                }
                Err(error) => {
                    state.report_save(Err(error.into()), cx);
                }
            },
        );
    }

    pub fn export_history_entry(&mut self, entry: Entry, path: PathBuf, cx: &mut Context<Self>) {
        let is_json = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.run_bg(
            cx,
            move |_| {
                let entries = [entry];
                let content = if is_json {
                    promptlens_core::storage::history::format_entries_json(&entries)?
                } else {
                    promptlens_core::storage::history::format_entries_markdown(&entries)
                };
                std::fs::write(&path, content)?;
                Ok::<(), StorageError>(())
            },
            move |state, result, cx| match result {
                Ok(()) => {
                    let msg = state
                        .l()
                        .f("ui.history_exported_one", &[("name", &file_name)]);
                    state.notify_user(msg, cx);
                }
                Err(error) => {
                    state.report_save(Err(error.into()), cx);
                }
            },
        );
    }

    pub fn delete_history(&mut self, id: i64, cx: &mut Context<Self>) {
        let pending_clear = self.pending_history_clear.take();
        let pending_query = pending_clear.as_ref().map(|p| p.query.clone());
        let had_pending_clear = pending_clear.is_some();
        let removed = self.remove_history_entry(id);
        let prev_selected = self.history_selected;
        let prev_detail = self.history_detail.clone();
        if self.history_selected == Some(id) {
            let next = self.history.first().map(|e| e.id);
            self.select_history(next, cx);
        } else if self.history_detail.as_ref().is_some_and(|e| e.id == id) {
            self.history_detail = None;
            self.history_detail_error = None;
            self.history_detail_gen += 1;
        } else if self
            .history_detail_error
            .as_ref()
            .is_some_and(|(err_id, _)| *err_id == id)
        {
            self.history_detail_error = None;
        }
        let Some(backend) = self.backend.clone() else {
            cx.notify();
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            let (clear_result, delete_result, total_after) = cx
                .background_executor()
                .spawn(async move {
                    let history = match backend.storage.history() {
                        Ok(h) => h,
                        Err(error) => {
                            let clear_err = pending_query.map(|_| {
                                Err(StorageError::Io(std::io::Error::other(error.to_string())))
                            });
                            return (clear_err, Err(error), None);
                        }
                    };
                    let clear_result =
                        pending_query.map(|query| history.clear_matching(&query).map(|_| ()));
                    let delete_result = history.delete(id);
                    let total_after = if clear_result.as_ref().is_some_and(Result::is_ok) {
                        history.count().ok()
                    } else {
                        None
                    };
                    (clear_result, delete_result, total_after)
                })
                .await;
            let deleted = matches!(delete_result, Ok(true));
            let clear_succeeded = clear_result.as_ref().is_some_and(Result::is_ok);
            let clear_err_msg = clear_result
                .as_ref()
                .and_then(|r| r.as_ref().err())
                .map(ToString::to_string);
            let updated = this.update(cx, |state, cx| {
                let mut rolled_back_clear = false;
                if let Some(Err(error)) = clear_result {
                    if let Some(pending) = pending_clear
                        && state.pending_history_clear.is_none()
                    {
                        state.rollback_pending_history_clear(pending);
                        state.sync_process_cache(cx);
                        rolled_back_clear = true;
                    }
                    state.report_save(Err(error.into()), cx);
                } else if clear_succeeded {
                    if let Some(total) = total_after {
                        state.apply_committed_history_total(total);
                    }
                    state.history_filters_dirty = true;
                    state.history_filters_gen += 1;
                }

                match delete_result {
                    Ok(true) => {
                        if rolled_back_clear {
                            let _ = state.remove_history_entry(id);
                        }
                        if total_after.is_none() {
                            state.history_count = (state.history_count - 1).max(0);
                            state.history_match_count = (state.history_match_count - 1).max(0);
                        } else if state.has_history_filters() {
                            state.history_match_count = (state.history_match_count - 1).max(0);
                        }
                        state.history_filters_dirty = true;
                        state.history_filters_gen += 1;
                        state.sync_process_cache(cx);
                    }
                    Ok(false) => {
                        if clear_succeeded {
                            state.sync_process_cache(cx);
                        }
                    }
                    Err(error) => {
                        if !rolled_back_clear {
                            if let Some((idx, entry, meta)) = removed {
                                state.restore_history_entry(idx, entry, meta);
                            }
                            state.history_selected = prev_selected;
                            state.history_detail = prev_detail;
                            state.history_detail_error = None;
                            state.history_detail_gen += 1;
                            if let Some(sel) = state.history_selected
                                && state.history_detail.as_ref().is_none_or(|e| e.id != sel)
                            {
                                state.select_history(Some(sel), cx);
                            }
                        }
                        state.report_save(Err(error.into()), cx);
                    }
                }
                cx.notify();
            });
            if updated.is_err() {
                if let Some(error) = clear_err_msg {
                    eprintln!("PromptLens: failed to flush pending history clear: {error}");
                }
                if let Some(total) = total_after {
                    cx.update(|cx| {
                        mutate_cached_snapshot(cx, |snap| {
                            snap.history_count = total;
                        });
                    });
                } else if deleted {
                    cx.update(|cx| {
                        mutate_cached_snapshot(cx, |snap| {
                            snap.history_count = (snap.history_count - 1).max(0);
                        });
                    });
                }
            }
        });
        if had_pending_clear {
            track_history_clear_flush(cx, task);
        } else {
            task.detach();
        }
        cx.notify();
    }

    fn stage_history_clear(&mut self) -> Option<u64> {
        let query = self.current_history_query();
        if query.pinned_only {
            return None;
        }
        let scoped = query.has_filters();
        let scoped_count = self.scoped_history_count();
        let pinned_in_view = self.history.iter().filter(|e| e.pinned).count() as i64;
        let affected_count = (scoped_count - pinned_in_view).max(0);
        if affected_count <= 0 {
            return None;
        }
        let max_id = self
            .backend
            .as_ref()
            .and_then(|b| b.storage.history().ok())
            .and_then(|h| h.max_id().ok().flatten())
            .or_else(|| self.history.iter().map(|e| e.id).max());
        self.history_clear_gen = self.history_clear_gen.wrapping_add(1);
        let clear_id = self.history_clear_gen;
        self.history_gen = self.history_gen.wrapping_add(1);
        let prev_history = std::mem::take(&mut self.history);
        let prev_rows = std::mem::take(&mut self.history_rows);
        let prev_selected = self.history_selected.take();
        let prev_has_more = self.history_has_more;
        let prev_detail = self.history_detail.take();
        self.history_detail_error = None;
        self.history_detail_gen += 1;
        let prev_count = self.history_count;
        let prev_match_count = self.history_match_count;

        let mut kept_history = Vec::new();
        let mut kept_rows = Vec::new();
        for (i, entry) in prev_history.iter().enumerate() {
            if entry.pinned {
                kept_history.push(entry.clone());
                if let Some(meta) = prev_rows.get(i) {
                    kept_rows.push(meta.clone());
                }
            }
        }
        if let Some(sel) = prev_selected
            && kept_history.iter().any(|e| e.id == sel)
        {
            self.history_selected = Some(sel);
            self.history_detail = prev_detail.clone();
        } else {
            self.history_selected = kept_history.first().map(|e| e.id);
        }
        self.history = kept_history;
        self.history_rows = kept_rows;
        self.history_has_more = false;
        self.history_list
            .reset_with_uniform_height(self.history_list_item_count(), px(HISTORY_ROW_HEIGHT_HINT));
        self.history_loading_more = false;
        self.history_error = None;
        self.history_count = (prev_count - affected_count).max(0);
        self.history_match_count = pinned_in_view;
        self.pending_history_clear = Some(PendingHistoryClear {
            id: clear_id,
            query,
            max_id,
            scoped,
            affected_count,
            prev_history,
            prev_rows,
            prev_selected,
            prev_detail,
            prev_has_more,
            prev_count,
            prev_match_count,
            prev_query: self.history_query.clone(),
            prev_project: self.history_project.clone(),
            prev_model: self.history_model.clone(),
            prev_style: self.history_style.clone(),
            prev_pinned_only: self.history_pinned_only,
        });
        Some(clear_id)
    }

    fn restore_pending_history_clear(&mut self) -> Option<String> {
        let pending = self.pending_history_clear.take()?;
        self.history_gen = self.history_gen.wrapping_add(1);
        self.history = pending.prev_history;
        self.history_rows = pending.prev_rows;
        self.history_selected = pending.prev_selected;
        self.history_detail = pending.prev_detail;
        self.history_detail_error = None;
        self.history_detail_gen += 1;
        self.history_has_more = pending.prev_has_more;
        self.history_list
            .reset_with_uniform_height(self.history_list_item_count(), px(HISTORY_ROW_HEIGHT_HINT));
        self.history_loading_more = false;
        self.history_count = pending.prev_count;
        self.history_match_count = pending.prev_match_count;
        self.history_query = pending.prev_query;
        self.history_project = pending.prev_project;
        self.history_model = pending.prev_model;
        self.history_style = pending.prev_style;
        self.history_pinned_only = pending.prev_pinned_only;
        self.history_error = None;
        Some(self.history_query.clone())
    }

    pub fn clear_history(&mut self, cx: &mut Context<Self>) {
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        let Some(clear_id) = self.stage_history_clear() else {
            cx.notify();
            return;
        };
        self.sync_process_cache(cx);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(HISTORY_CLEAR_UNDO_SECS))
                .await;
            let _ = this.update(cx, |state, cx| {
                state.commit_pending_history_clear(clear_id, cx);
            });
        })
        .detach();
    }

    pub fn undo_pending_history_clear(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let restored = self.restore_pending_history_clear();
        if restored.is_some() {
            self.sync_process_cache(cx);
            if let Some(id) = self.history_selected
                && self.history_detail.as_ref().is_none_or(|e| e.id != id)
            {
                self.select_history(Some(id), cx);
            } else {
                cx.notify();
            }
        }
        restored
    }

    fn entry_matches_pending_clear(
        entry: &EntrySummary,
        pending: &PendingHistoryClear,
        prev_ids: &HashSet<i64>,
    ) -> bool {
        if !pending.scoped || prev_ids.contains(&entry.id) {
            return true;
        }
        if pending.query.text.is_some() {
            return false;
        }
        let project_ok = pending
            .query
            .project
            .as_deref()
            .is_none_or(|p| entry.project.as_deref() == Some(p));
        let model_ok = pending
            .query
            .model
            .as_deref()
            .is_none_or(|m| entry.model == m);
        project_ok && model_ok
    }

    fn apply_committed_history_clear(
        &mut self,
        pending: &PendingHistoryClear,
        deleted: usize,
        total: i64,
    ) -> CommittedHistoryClearEffects {
        self.apply_committed_history_total(total);
        self.history_filters_dirty = true;
        self.history_filters_gen += 1;

        if deleted == 0 || self.history.is_empty() {
            return CommittedHistoryClearEffects {
                needs_refresh: false,
                needs_detail: None,
            };
        }

        let prev_ids: HashSet<i64> = pending.prev_history.iter().map(|e| e.id).collect();
        let prev_selected = self.history_selected;
        let mut kept_entries = Vec::with_capacity(self.history.len());
        let mut kept_rows = Vec::with_capacity(self.history_rows.len());
        let mut removed_count = 0usize;

        for (idx, entry) in std::mem::take(&mut self.history).into_iter().enumerate() {
            let row = self.history_rows.get(idx).cloned();
            if Self::entry_matches_pending_clear(&entry, pending, &prev_ids) {
                removed_count += 1;
            } else {
                kept_entries.push(entry);
                if let Some(meta) = row {
                    kept_rows.push(meta);
                }
            }
        }

        if removed_count > 0 {
            if kept_rows.len() == kept_entries.len() {
                self.history = kept_entries;
                self.history_rows = kept_rows;
                if self.history.is_empty() {
                    self.history_has_more = false;
                }
                self.history_list.reset_with_uniform_height(
                    self.history_list_item_count(),
                    px(HISTORY_ROW_HEIGHT_HINT),
                );
            } else {
                let has_more = !kept_entries.is_empty() && self.history_has_more;
                self.replace_history_page(kept_entries, has_more);
            }
            if self.has_history_filters() {
                self.history_match_count = (self.history_match_count - removed_count as i64).max(0);
            }
        } else {
            self.history = kept_entries;
        }

        let mut selection_changed = false;
        if self
            .history_selected
            .is_some_and(|id| !self.history.iter().any(|e| e.id == id))
        {
            self.history_selected = self.history.first().map(|e| e.id);
            selection_changed = self.history_selected != prev_selected;
        }
        if self.history_selected.is_none()
            || self
                .history_detail
                .as_ref()
                .is_some_and(|e| Some(e.id) != self.history_selected)
        {
            self.history_detail = None;
            self.history_detail_error = None;
            self.history_detail_gen += 1;
        } else if self
            .history_detail_error
            .as_ref()
            .is_some_and(|(id, _)| Some(*id) != self.history_selected)
        {
            self.history_detail_error = None;
        }

        let needs_refresh = pending.query.text.is_some() && !self.history.is_empty();
        let needs_detail = if !needs_refresh && selection_changed {
            self.history_selected
                .filter(|&id| self.history_detail.as_ref().is_none_or(|e| e.id != id))
        } else {
            None
        };

        CommittedHistoryClearEffects {
            needs_refresh,
            needs_detail,
        }
    }

    fn rollback_pending_history_clear(&mut self, pending: PendingHistoryClear) {
        self.restore_failed_history_clear(pending);
    }

    fn restore_failed_history_clear(&mut self, pending: PendingHistoryClear) {
        self.history_gen = self.history_gen.wrapping_add(1);
        self.history = pending.prev_history;
        self.history_rows = pending.prev_rows;
        self.history_selected = pending.prev_selected;
        self.history_detail = pending.prev_detail;
        self.history_detail_error = None;
        self.history_detail_gen += 1;
        self.history_has_more = pending.prev_has_more;
        self.history_list
            .reset_with_uniform_height(self.history_list_item_count(), px(HISTORY_ROW_HEIGHT_HINT));
        self.history_loading_more = false;
        self.history_count = pending.prev_count;
        self.history_match_count = pending.prev_match_count;
    }

    fn apply_committed_history_total(&mut self, total: i64) {
        if let Some(pending) = &mut self.pending_history_clear {
            pending.prev_count = total;
            self.history_count = (total - pending.affected_count).max(0);
        } else {
            self.history_count = total;
            if !self.has_history_filters() {
                self.history_match_count = total;
            }
        }
    }

    fn start_pending_history_clear_commit(
        &mut self,
        pending: PendingHistoryClear,
        reconcile_in_memory: bool,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        self.history_filters_dirty = true;
        self.history_filters_gen += 1;
        let Some(backend) = self.backend.clone() else {
            cx.notify();
            return None;
        };
        let prev_barrier = self.inflight_history_clear.clone();
        let barrier = HistoryClearBarrier::new();
        self.inflight_history_clear = Some(barrier.clone());
        let bg_barrier = barrier.clone();
        let query = pending.query.clone();
        let max_id = pending.max_id;
        let task = cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let guard = HistoryClearGuard::new(bg_barrier);
                    if let Some(prev) = prev_barrier {
                        let _ = prev.wait();
                    }
                    let res = (|| {
                        let h = backend.storage.history()?;
                        let deleted = h.clear_matching_up_to(&query, max_id)?;
                        let total = h.count()?;
                        Ok::<_, StorageError>((deleted, total))
                    })();
                    guard.complete(res.is_ok());
                    res
                })
                .await;
            let committed_total = result.as_ref().ok().map(|(_, total)| *total);
            let error_msg = result.as_ref().err().map(ToString::to_string);
            let updated = this.update(cx, |state, cx| {
                if state
                    .inflight_history_clear
                    .as_ref()
                    .is_some_and(|cur| cur.ptr_eq(&barrier))
                {
                    state.inflight_history_clear = None;
                }
                match result {
                    Ok((deleted, total)) => {
                        if reconcile_in_memory {
                            let effects =
                                state.apply_committed_history_clear(&pending, deleted, total);
                            state.sync_process_cache(cx);
                            if effects.needs_refresh {
                                state.search_history(cx);
                                return;
                            }
                            if let Some(next_id) = effects.needs_detail {
                                state.select_history(Some(next_id), cx);
                                return;
                            }
                        } else {
                            state.apply_committed_history_total(total);
                            state.history_filters_dirty = true;
                            state.history_filters_gen += 1;
                            state.sync_process_cache(cx);
                        }
                    }
                    Err(error) => {
                        if state.pending_history_clear.is_none() {
                            state.restore_failed_history_clear(pending);
                            state.sync_process_cache(cx);
                        }
                        state.report_save(Err(error.into()), cx);
                    }
                }
                cx.notify();
            });
            if updated.is_err() {
                if let Some(total) = committed_total {
                    cx.update(|cx| {
                        mutate_cached_snapshot(cx, |snap| {
                            snap.history_count = total;
                        });
                    });
                } else if let Some(error) = error_msg {
                    eprintln!("PromptLens: failed to flush pending history clear: {error}");
                }
            }
        });
        cx.notify();
        Some(task)
    }

    fn commit_pending_history_clear(&mut self, clear_id: u64, cx: &mut Context<Self>) {
        if self
            .pending_history_clear
            .as_ref()
            .is_none_or(|p| p.id != clear_id)
        {
            return;
        }
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
    }

    /// Confirma no SQLite qualquer limpeza adiada ainda pendente fora da thread de UI.
    /// Retorna `None` se não houver limpeza pendente ou backend carregado.
    pub fn flush_pending_history_clear_async(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        let pending = self.pending_history_clear.take()?;
        self.start_pending_history_clear_commit(pending, true, cx)
    }

    fn flush_pending_history_clear_and_sync(&mut self, cx: &mut Context<Self>) {
        if self.pending_history_clear.is_none() {
            return;
        }
        match self.flush_pending_history_clear() {
            Ok(_) => {
                self.sync_process_cache(cx);
                cx.notify();
            }
            Err(error) => {
                self.sync_process_cache(cx);
                self.report_save(Err(error.into()), cx);
            }
        }
    }

    /// Confirma no SQLite qualquer limpeza adiada ainda pendente (idempotente).
    pub fn flush_pending_history_clear(&mut self) -> Result<usize, StorageError> {
        if self.pending_history_clear.is_none() {
            return Ok(0);
        }
        let Some(backend) = self.backend.clone() else {
            self.pending_history_clear = None;
            return Ok(0);
        };
        let history = backend.storage.history()?;
        self.flush_pending_history_clear_with(&history)
    }

    fn flush_pending_history_clear_with(
        &mut self,
        history: &History,
    ) -> Result<usize, StorageError> {
        let Some(pending) = self.pending_history_clear.take() else {
            return Ok(0);
        };
        match history.clear_matching_up_to(&pending.query, pending.max_id) {
            Ok(deleted) => {
                if let Ok(total) = history.count() {
                    let _ = self.apply_committed_history_clear(&pending, deleted, total);
                } else {
                    self.history_filters_dirty = true;
                    self.history_filters_gen += 1;
                }
                Ok(deleted)
            }
            Err(error) => {
                self.restore_failed_history_clear(pending);
                Err(error)
            }
        }
    }

    // ------------------------------------------------------------------------------------
    // Regras e estruturas
    // ------------------------------------------------------------------------------------

    /// Grava uma regra (nova ou existente). `project_only` vale só para o projeto atual.
    pub fn save_rule(
        &mut self,
        id: Option<String>,
        text: String,
        project_only: bool,
        cx: &mut Context<Self>,
    ) {
        let scope = if project_only {
            self.project_key()
                .map(|k| project_scope(&k))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut rules = self.rules.clone();
        match id
            .as_ref()
            .and_then(|id| rules.iter_mut().find(|r| &r.id == id))
        {
            Some(rule) => {
                rule.text = text;
                rule.scope = scope;
            }
            None => rules.push(Rule {
                id: new_id(),
                text,
                scope,
                enabled: true,
            }),
        }
        self.persist_rules(rules, cx);
    }

    pub fn delete_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        let rules: Vec<Rule> = self.rules.iter().filter(|r| r.id != id).cloned().collect();
        self.persist_rules(rules, cx);
    }

    pub fn toggle_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut rules = self.rules.clone();
        if let Some(r) = rules.iter_mut().find(|r| r.id == id) {
            r.enabled = !r.enabled;
        }
        self.persist_rules(rules, cx);
    }

    /// Reordena uma regra visível no escopo do projeto atual trocando-a com a vizinha visível.
    /// Retorna `true` quando a ordem efetivamente muda.
    pub fn move_rule_in_scope(&mut self, id: &str, delta: isize) -> bool {
        if delta == 0 {
            return false;
        }
        let scope_key = self.project_key().map(|k| project_scope(&k));
        let visible_indices: Vec<usize> = self
            .rules
            .iter()
            .enumerate()
            .filter_map(|(idx, r)| {
                (r.scope.is_empty() || scope_key.as_deref() == Some(r.scope.as_str()))
                    .then_some(idx)
            })
            .collect();
        let Some(pos) = visible_indices
            .iter()
            .position(|&idx| self.rules[idx].id == id)
        else {
            return false;
        };
        let target_pos = pos as isize + delta;
        if target_pos < 0 || target_pos as usize >= visible_indices.len() {
            return false;
        }
        let from = visible_indices[pos];
        let to = visible_indices[target_pos as usize];
        self.rules.swap(from, to);
        true
    }

    pub fn move_rule(&mut self, id: &str, delta: isize, cx: &mut Context<Self>) {
        if self.move_rule_in_scope(id, delta) {
            let rules = self.rules.clone();
            self.persist_rules(rules, cx);
        }
    }

    fn persist_rules(&mut self, rules: Vec<Rule>, cx: &mut Context<Self>) {
        self.rules = rules.clone();
        self.persist_and_sync(SyncDomain::Rules, cx, move |b| b.storage.save_rules(rules));
    }

    /// Exporta apenas as regras para um arquivo JSON em segundo plano.
    pub fn export_rules_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("promptlens-rules.json")
            .to_string();
        self.run_bg(
            cx,
            move |b| b.storage.export_rules_json(&path),
            move |state, result, cx| match result {
                Ok(report) if report.pushed == 0 && report.skipped_secrets > 0 => {
                    let skipped = report.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.rules_export_all_secrets",
                        &[("skipped", &skipped)],
                    );
                    state.notify_user(text, cx);
                }
                Ok(report) if report.pushed == 0 => {
                    let text = tx(lang, "ui.rules_export_empty").to_string();
                    state.notify_user(text, cx);
                }
                Ok(report) if report.skipped_secrets > 0 => {
                    let count = report.pushed.to_string();
                    let skipped = report.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.rules_exported_skipped",
                        &[
                            ("count", &count),
                            ("file", &file_label),
                            ("skipped", &skipped),
                        ],
                    );
                    state.notify_user(text, cx);
                }
                Ok(report) => {
                    let count = report.pushed.to_string();
                    let text = trx(
                        lang,
                        "ui.rules_exported",
                        &[("count", &count), ("file", &file_label)],
                    );
                    state.notify_user(text, cx);
                }
                Err(error) => {
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Importa apenas regras de um arquivo JSON em segundo plano.
    pub fn import_rules_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        self.synced_gen += 1;
        let generation = self.synced_gen;
        self.run_bg(
            cx,
            move |b| {
                let report = b.storage.import_rules_json(&path)?;
                let domains = (report.pulled > 0).then(|| b.synced_domains());
                Ok::<_, StorageError>((report, domains))
            },
            move |state, result, cx| match result {
                Ok((report, domains)) => {
                    if state.synced_gen == generation
                        && let Some(domains) = domains
                    {
                        state.apply_synced_domains(domains, cx);
                    }
                    let text = if report.pulled == 0 {
                        tx(lang, "ui.rules_import_empty").to_string()
                    } else if report.skipped_secrets > 0 {
                        let count = report.pulled.to_string();
                        let skipped = report.skipped_secrets.to_string();
                        trx(
                            lang,
                            "ui.rules_imported_skipped",
                            &[("count", &count), ("skipped", &skipped)],
                        )
                    } else {
                        let count = report.pulled.to_string();
                        trx(lang, "ui.rules_imported", &[("count", &count)])
                    };
                    state.notify_user(text, cx);
                    cx.notify();
                }
                Err(error) => {
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Exporta apenas as estruturas personalizadas para um arquivo JSON em segundo plano.
    pub fn export_structures_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("promptlens-structures.json")
            .to_string();
        self.run_bg(
            cx,
            move |b| b.storage.export_structures_json(&path),
            move |state, result, cx| match result {
                Ok(report) if report.pushed == 0 && report.skipped_secrets > 0 => {
                    let skipped = report.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.structures_export_all_secrets",
                        &[("skipped", &skipped)],
                    );
                    state.notify_user(text, cx);
                }
                Ok(report) if report.pushed == 0 => {
                    let text = tx(lang, "ui.structures_export_empty").to_string();
                    state.notify_user(text, cx);
                }
                Ok(report) if report.skipped_secrets > 0 => {
                    let count = report.pushed.to_string();
                    let skipped = report.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.structures_exported_skipped",
                        &[
                            ("count", &count),
                            ("file", &file_label),
                            ("skipped", &skipped),
                        ],
                    );
                    state.notify_user(text, cx);
                }
                Ok(report) => {
                    let count = report.pushed.to_string();
                    let text = trx(
                        lang,
                        "ui.structures_exported",
                        &[("count", &count), ("file", &file_label)],
                    );
                    state.notify_user(text, cx);
                }
                Err(error) => {
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Importa apenas estruturas personalizadas de um arquivo JSON em segundo plano.
    pub fn import_structures_json(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        self.synced_gen += 1;
        let generation = self.synced_gen;
        self.run_bg(
            cx,
            move |b| {
                let report = b.storage.import_structures_json(&path)?;
                let domains = (report.pulled > 0).then(|| b.synced_domains());
                Ok::<_, StorageError>((report, domains))
            },
            move |state, result, cx| match result {
                Ok((report, domains)) => {
                    if state.synced_gen == generation
                        && let Some(domains) = domains
                    {
                        state.apply_synced_domains(domains, cx);
                    }
                    let text = if report.pulled == 0 {
                        tx(lang, "ui.structures_import_empty").to_string()
                    } else if report.skipped_secrets > 0 {
                        let count = report.pulled.to_string();
                        let skipped = report.skipped_secrets.to_string();
                        trx(
                            lang,
                            "ui.structures_imported_skipped",
                            &[("count", &count), ("skipped", &skipped)],
                        )
                    } else {
                        let count = report.pulled.to_string();
                        trx(lang, "ui.structures_imported", &[("count", &count)])
                    };
                    state.notify_user(text, cx);
                    cx.notify();
                }
                Err(error) => {
                    let text = crate::i18n::format_sync_error(lang, &error);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    pub fn save_structure(
        &mut self,
        id: Option<String>,
        label: String,
        sections: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let mut list = self.structures.clone();
        match id
            .as_ref()
            .and_then(|id| list.iter_mut().find(|s| &s.id == id))
        {
            Some(s) => {
                s.label = label;
                s.sections = sections;
            }
            None => list.push(Structure {
                id: format!("custom-{}", new_id()),
                label,
                sections,
            }),
        }
        self.persist_structures(list, cx);
    }

    pub fn delete_structure(&mut self, id: &str, cx: &mut Context<Self>) {
        let list: Vec<Structure> = self
            .structures
            .iter()
            .filter(|s| s.id != id)
            .cloned()
            .collect();
        if self.settings.structure_id.as_deref() == Some(id) {
            self.settings.structure_id = None;
            self.quick = QuickSel::Auto;
            self.save_settings(cx);
        }
        self.persist_structures(list, cx);
    }

    fn persist_structures(&mut self, list: Vec<Structure>, cx: &mut Context<Self>) {
        self.structures = list.clone();
        self.persist_and_sync(SyncDomain::Structures, cx, move |b| {
            b.storage.save_structures(list)
        });
    }

    pub fn set_default_structure(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.quick = id.clone().map_or(QuickSel::Auto, QuickSel::Structure);
        self.settings.structure_id = id;
        self.save_settings(cx);
        cx.notify();
    }

    // ------------------------------------------------------------------------------------
    // Quick Prompts, pastas e slots fixos 1–8 (P5)
    // ------------------------------------------------------------------------------------

    pub fn find_quick(&self, id: &str) -> Option<QuickPrompt> {
        self.quick_lib.prompts.iter().find(|p| p.id == id).cloned()
    }

    /// Os 8 slots fixos do projeto atual (posicionais: um slot vazio nunca desloca os outros).
    pub fn quick_slots(&self) -> [Option<QuickPrompt>; SLOT_COUNT] {
        let key = self.project_key();
        resolve_slots(&self.quick_lib.prompts, key.as_deref()).map(|p| p.cloned())
    }

    /// Escopo para um item novo: o projeto atual (se `project_only` e houver um) ou global.
    pub fn quick_scope(&self, project_only: bool) -> promptlens_core::quick::QuickScope {
        match (project_only, self.project_key()) {
            (true, Some(key)) => promptlens_core::quick::QuickScope::project(&key),
            _ => promptlens_core::quick::QuickScope::Global,
        }
    }

    /// Variáveis vivas para disparar um Quick Prompt: lê `branch`/`workspace` de `live_vars` em
    /// memória (zero I/O de disco ou git na thread de UI) e o clipboard só se o texto o mencionar.
    pub fn quick_vars(&self, text: &str, cx: &gpui::App) -> Variables {
        let clipboard = if mentions_clipboard(text) {
            cx.read_from_clipboard().and_then(|item| item.text())
        } else {
            None
        };
        self.quick_vars_with_clipboard(clipboard)
    }

    /// Snapshot local das variáveis vivas para pré-visualização do formulário, sem ler o clipboard.
    pub fn quick_preview_vars(&self) -> Variables {
        self.quick_vars_with_clipboard(None)
    }

    fn quick_vars_with_clipboard(&self, clipboard: Option<String>) -> Variables {
        let mut vars = self.live_vars.clone().with_now();
        if vars.workspace.is_none() {
            vars.workspace = self.project.as_ref().map(|p| p.name.clone());
        }
        vars.clipboard = clipboard;
        vars.selection = self.captured_selection.clone();
        vars
    }

    /// Cria ou atualiza um snippet. Pedir um slot ocupado (no mesmo escopo) desafixa o ocupante.
    pub fn save_quick_prompt(&mut self, mut prompt: QuickPrompt, cx: &mut Context<Self>) {
        let now = now_ms();
        if prompt.id.is_empty() {
            prompt.id = new_id();
        }
        prompt.updated_at = now;
        let (id, slot) = (prompt.id.clone(), prompt.pin_slot);
        let mut lib = self.quick_lib.clone();
        match lib.prompts.iter_mut().find(|p| p.id == prompt.id) {
            Some(existing) => *existing = prompt,
            None => lib.prompts.push(prompt),
        }
        assign_slot(&mut lib.prompts, &id, slot, now);
        self.persist_quick(lib, cx);
    }

    pub fn delete_quick_prompt(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut lib = self.quick_lib.clone();
        lib.prompts.retain(|p| p.id != id);
        self.persist_quick(lib, cx);
    }

    pub fn save_quick_folder(&mut self, mut folder: QuickFolder, cx: &mut Context<Self>) {
        if folder.id.is_empty() {
            folder.id = new_id();
        }
        folder.updated_at = now_ms();
        let mut lib = self.quick_lib.clone();
        match lib.folders.iter_mut().find(|f| f.id == folder.id) {
            Some(existing) => *existing = folder,
            None => lib.folders.push(folder),
        }
        self.persist_quick(lib, cx);
    }

    /// Exclui a pasta; os snippets dela vão para a raiz (nunca são apagados junto).
    pub fn delete_quick_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        let now = now_ms();
        let mut lib = self.quick_lib.clone();
        lib.folders.retain(|f| f.id != id);
        for p in lib
            .prompts
            .iter_mut()
            .filter(|p| p.folder_id.as_deref() == Some(id))
        {
            p.folder_id = None;
            p.updated_at = now;
        }
        self.persist_quick(lib, cx);
    }

    pub fn toggle_quick_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(folder) = self.quick_lib.folders.iter_mut().find(|f| f.id == id) else {
            return;
        };
        folder.collapsed = !folder.collapsed;
        let lib = self.quick_lib.clone();
        self.run_bg(
            cx,
            move |b| b.storage.save_quick(lib).map_err(SaveError::from),
            |state, result, cx| state.report_save(result, cx),
        );
        cx.notify();
    }

    /// Reordena uma pasta (`delta` = -1 sobe, +1 desce) entre as pastas.
    pub fn move_quick_folder(&mut self, id: &str, delta: isize, cx: &mut Context<Self>) {
        let mut lib = self.quick_lib.clone();
        let Some(from) = lib.folders.iter().position(|f| f.id == id) else {
            return;
        };
        let to = from.saturating_add_signed(delta).min(lib.folders.len() - 1);
        if to != from {
            let folder = lib.folders.remove(from);
            lib.folders.insert(to, folder);
            self.persist_quick(lib, cx);
        }
    }

    fn persist_quick(&mut self, lib: QuickLibrary, cx: &mut Context<Self>) {
        let lib = sanitize_library(lib);
        let emptied = lib.prompts.is_empty();
        if emptied != self.prefs.quick_user_emptied {
            self.prefs.quick_user_emptied = emptied;
            self.save_prefs(cx);
        }
        self.set_quick_lib(lib.clone());
        self.persist_and_sync(SyncDomain::Quick, cx, move |b| b.storage.save_quick(lib));
    }

    /// Semeia o pacote inicial de Quick Prompts no primeiro uso, respeitando exclusão do usuário.
    fn seed_quick_starters(&mut self, cx: &mut Context<Self>) {
        let has_quick = !self.quick_lib.prompts.is_empty() || !self.quick_lib.folders.is_empty();
        let plan = seed_plan(
            has_quick,
            true,
            self.prefs.quick_auto_seeded,
            self.prefs.quick_user_emptied,
        );
        match plan {
            SeedPlan::Skip => {}
            SeedPlan::MarkSeeded => {
                self.prefs.quick_auto_seeded = true;
                self.save_prefs(cx);
            }
            SeedPlan::Seed => {
                let lib = starter_pack(self.lang, now_ms());
                self.prefs.quick_auto_seeded = true;
                self.prefs.quick_user_emptied = false;
                self.save_prefs(cx);
                self.persist_quick(lib, cx);
            }
        }
    }

    /// Restaura o pacote inicial de Quick Prompts sem duplicar IDs nem sobrescrever itens existentes.
    pub fn restore_starter_quick_prompts(&mut self, cx: &mut Context<Self>) {
        let lib = merge_starter_pack(self.quick_lib.clone(), self.lang, now_ms());
        self.prefs.quick_auto_seeded = true;
        self.prefs.quick_user_emptied = false;
        self.save_prefs(cx);
        self.persist_quick(lib, cx);
        let text = tx(self.lang, "ui.quick_restored").to_string();
        self.notify_user(text, cx);
    }

    /// Importa snippets de um arquivo JSON (Sync/QuickLibrary) ou YAML (Espanso) em segundo plano.
    pub fn import_quick_snippets(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let lang = self.lang;
        let now = now_ms();
        self.run_bg(
            cx,
            move |_| {
                let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                let hint = path.file_name().and_then(|n| n.to_str());
                parse_imported_snippets(&raw, hint, now)
            },
            move |state, result, cx| match result {
                Ok(imported) => {
                    let (merged, added) = merge_imported_library(state.quick_lib.clone(), imported);
                    if added == 0 {
                        let text = tx(lang, "ui.quick_import_empty").to_string();
                        state.notify_user(text, cx);
                    } else {
                        state.prefs.quick_auto_seeded = true;
                        state.persist_quick(merged, cx);
                        let count = added.to_string();
                        let text = trx(lang, "ui.quick_imported", &[("count", &count)]);
                        state.notify_user(text, cx);
                    }
                }
                Err(error) => {
                    let text = trx(lang, "ui.quick_import_error", &[("error", &error)]);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    /// Exporta Quick Prompts para JSON (`QuickLibrary`) ou YAML (Espanso) em segundo plano.
    pub fn export_quick_snippets(
        &mut self,
        path: PathBuf,
        format: QuickExportFormat,
        cx: &mut Context<Self>,
    ) {
        let lang = self.lang;
        let lib = self.quick_lib.clone();
        let file_label = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(match format {
                QuickExportFormat::Json => "promptlens-snippets.json",
                QuickExportFormat::Yaml => "promptlens-snippets.yaml",
            })
            .to_string();
        self.run_bg(
            cx,
            move |_| {
                let res = match format {
                    QuickExportFormat::Json => export_quick_library_json(&lib),
                    QuickExportFormat::Yaml => export_espanso_yaml(&lib),
                };
                if res.exported > 0 {
                    write_text_atomic(&path, &res.content, Some(SecretGuardTarget::SyncFile))
                        .map_err(|e| e.to_string())?;
                }
                Ok::<_, String>(res)
            },
            move |state, result, cx| match result {
                Ok(res) if res.exported == 0 && res.skipped_secrets > 0 => {
                    let skipped = res.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.quick_export_all_secrets",
                        &[("skipped", &skipped)],
                    );
                    state.notify_user(text, cx);
                }
                Ok(res) if res.exported == 0 => {
                    let text = tx(lang, "ui.quick_export_empty").to_string();
                    state.notify_user(text, cx);
                }
                Ok(res) if res.skipped_secrets > 0 => {
                    let count = res.exported.to_string();
                    let skipped = res.skipped_secrets.to_string();
                    let text = trx(
                        lang,
                        "ui.quick_exported_skipped",
                        &[
                            ("count", &count),
                            ("file", &file_label),
                            ("skipped", &skipped),
                        ],
                    );
                    state.notify_user(text, cx);
                }
                Ok(res) => {
                    let count = res.exported.to_string();
                    let text = trx(
                        lang,
                        "ui.quick_exported",
                        &[("count", &count), ("file", &file_label)],
                    );
                    state.notify_user(text, cx);
                }
                Err(error) => {
                    let text = trx(lang, "ui.quick_export_error", &[("error", &error)]);
                    state.notify_user(text, cx);
                }
            },
        );
    }

    // ------------------------------------------------------------------------------------
    // Modelos e fallback
    // ------------------------------------------------------------------------------------

    pub fn detect_clis(&mut self, cx: &mut Context<Self>) {
        self.run_bg(
            cx,
            |_| promptlens_core::cli_runner::detect_installed_clis(),
            |state, clis, cx| {
                state.clis = clis;
                state.sync_process_cache(cx);
                cx.notify();
            },
        );
    }

    /// Sem perfis salvos e com CLIs detectadas, monta a cadeia (Claude → Codex → Agy) para o app
    /// abrir pronto para melhorar prompts. `chain_auto_seeded` só vira `true` quando alguma CLI foi
    /// de fato adicionada: uma execução anterior que não achou nenhuma (PATH incompleto) não impede
    /// a semeadura quando as CLIs aparecem.
    fn seed_chain_from_clis(&mut self, cx: &mut Context<Self>) {
        let plan = seed_plan(
            !self.profiles.is_empty(),
            !self.clis.is_empty(),
            self.prefs.chain_auto_seeded,
            self.prefs.chain_user_emptied,
        );
        let seeded = match plan {
            SeedPlan::Skip => return,
            SeedPlan::MarkSeeded => true,
            SeedPlan::Seed => self.add_detected_clis(None, cx) > 0,
        };
        if seeded {
            self.prefs.chain_auto_seeded = true;
            self.save_prefs(cx);
        }
    }

    /// Resumo do 1º modelo da cadeia para o rodapé: `Claude Code · haiku · Medium`.
    /// `None` quando não há nada configurado nem detectado.
    pub fn primary_model_line(&self, lang: Lang) -> Option<String> {
        let source = self.ordered_enabled_profiles();
        let first = source.first()?;
        Some(model_line(lang, first))
    }

    /// Adiciona à cadeia as CLIs detectadas que ainda não estão nela; devolve quantas entraram.
    pub fn add_detected_clis(&mut self, only: Option<CliKind>, cx: &mut Context<Self>) -> usize {
        let mut profiles = self.profiles.clone();
        let before = profiles.len();
        for cli in &self.clis {
            if only.is_some_and(|k| k != cli.kind)
                || profiles.iter().any(|p| p.preset == cli.kind.preset_id())
            {
                continue;
            }
            profiles.push(Profile::from_preset(&new_id(), cli.kind.preset_id()));
        }
        let added = profiles.len() - before;
        if added > 0 {
            self.persist_profiles(profiles, cx);
        }
        added
    }

    pub fn move_profile(&mut self, index: usize, delta: isize, cx: &mut Context<Self>) {
        let target = index as isize + delta;
        if target < 0 || target as usize >= self.profiles.len() {
            return;
        }
        let mut profiles = self.profiles.clone();
        profiles.swap(index, target as usize);
        self.persist_profiles(profiles, cx);
    }

    pub fn toggle_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut profiles = self.profiles.clone();
        if let Some(p) = profiles.iter_mut().find(|p| p.id == id) {
            p.enabled = !p.enabled;
        }
        self.persist_profiles(profiles, cx);
    }

    /// Troca o modelo de um perfil (vazio = padrão do CLI) e salva na hora.
    pub fn set_profile_model(&mut self, id: &str, model: String, cx: &mut Context<Self>) {
        let mut profiles = self.profiles.clone();
        if let Some(p) = profiles.iter_mut().find(|p| p.id == id) {
            p.model = model;
        }
        self.persist_profiles(profiles, cx);
    }

    /// Troca o esforço de um perfil (`None` = Auto) e salva na hora.
    pub fn set_profile_effort(&mut self, id: &str, effort: Option<String>, cx: &mut Context<Self>) {
        let mut profiles = self.profiles.clone();
        if let Some(p) = profiles.iter_mut().find(|p| p.id == id) {
            p.effort = effort;
        }
        self.persist_profiles(profiles, cx);
    }

    fn cleanup_removed_profile_state(&mut self, id: &str) {
        if let Some((_, cancel)) = self.profile_test_cancels.remove(id) {
            cancel.cancel();
        }
        self.conn.remove(id);
        if self.active_profile_override.as_deref() == Some(id) {
            self.active_profile_override = None;
        }
    }

    pub fn remove_profile(&mut self, id: &str, cx: &mut Context<Self>) {
        self.cleanup_removed_profile_state(id);
        let profiles: Vec<Profile> = self
            .profiles
            .iter()
            .filter(|p| p.id != id)
            .cloned()
            .collect();
        let key = secret_key_name(id);
        self.run_bg(cx, move |b| b.secrets.delete(&key).ok(), |_, _, _| {});
        self.persist_profiles(profiles, cx);
    }

    fn sync_chain_user_emptied(&mut self, is_empty: bool) -> bool {
        if is_empty == self.prefs.chain_user_emptied {
            return false;
        }
        self.prefs.chain_user_emptied = is_empty;
        true
    }

    fn set_profiles_and_sync_emptied(&mut self, profiles: Vec<Profile>, cx: &mut Context<Self>) {
        // Esvaziar a cadeia é escolha do usuário: lembrar para não semeá-la de novo no próximo start.
        if self.sync_chain_user_emptied(profiles.is_empty()) {
            self.save_prefs(cx);
        }
        self.profiles = profiles;
        self.sync_process_cache(cx);
    }

    fn apply_key_sources(&mut self, generation: u64, sources: HashMap<String, KeySource>) -> bool {
        if self.profiles_gen != generation {
            return false;
        }
        self.key_sources = sources;
        true
    }

    fn run_key_sources_refresh(
        &mut self,
        cx: &mut Context<Self>,
        save_settings: bool,
        save_profiles: bool,
        persist: impl FnOnce(&Backend, &[Profile]) -> Result<(), SaveError> + Send + 'static,
        on_applied: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        self.profiles_gen += 1;
        let generation = self.profiles_gen;
        let profiles = self.profiles.clone();
        let allow_env = self.settings.allow_env_keys;
        self.run_bg(
            cx,
            move |b| {
                let res = persist(&b, &profiles).map(|()| b.key_sources(&profiles, allow_env));
                let dir = b.storage.dir();
                let settings_stamp =
                    save_settings.then(|| FileStamp::read(&dir.join("settings.json")));
                let profiles_stamp =
                    save_profiles.then(|| FileStamp::read(&dir.join("profiles.json")));
                (res, settings_stamp, profiles_stamp)
            },
            move |state, (result, settings_stamp, profiles_stamp), cx| {
                if settings_stamp.is_some() || profiles_stamp.is_some() {
                    state.sync_warm_stamps(cx, |stamps| {
                        if let Some(s) = settings_stamp {
                            stamps.settings = s;
                        }
                        if let Some(p) = profiles_stamp {
                            stamps.profiles = p;
                        }
                    });
                }
                match result {
                    Ok(sources) => {
                        if state.apply_key_sources(generation, sources) {
                            state.sync_process_cache(cx);
                            on_applied(state, cx);
                        }
                    }
                    Err(error) => state.report_save(Err(error), cx),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    pub fn persist_profiles(&mut self, profiles: Vec<Profile>, cx: &mut Context<Self>) {
        self.set_profiles_and_sync_emptied(profiles, cx);
        self.run_key_sources_refresh(
            cx,
            false,
            true,
            |b, profiles| {
                b.storage
                    .save_profiles(profiles.to_vec())
                    .map_err(SaveError::from)
            },
            |_, _| {},
        );
    }

    /// Salva o perfil do modal; a chave, se digitada, vai para o Credential Manager antes de
    /// recalcular `key_sources` na mesma tarefa de segundo plano (sem corrida de leitura/gravação).
    pub fn save_provider(
        &mut self,
        profile: Profile,
        key: Option<String>,
        clear_saved_secret: bool,
        cx: &mut Context<Self>,
    ) {
        let mut profiles = self.profiles.clone();
        match profiles.iter_mut().find(|p| p.id == profile.id) {
            Some(existing) => *existing = profile.clone(),
            None => profiles.push(profile.clone()),
        }
        self.set_profiles_and_sync_emptied(profiles, cx);
        self.cancel_draft_test();
        self.draft = None;
        let secret = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        let profile_id = profile.id;
        self.run_key_sources_refresh(
            cx,
            false,
            true,
            move |b, profiles| {
                let name = secret_key_name(&profile_id);
                if let Some(secret) = secret {
                    b.secrets.set(&name, &secret)?;
                } else if clear_saved_secret {
                    b.secrets.delete(&name)?;
                }
                b.storage
                    .save_profiles(profiles.to_vec())
                    .map_err(SaveError::from)
            },
            |_, _| {},
        );
    }

    /// Cancela qualquer teste de conexão em andamento no modal de provedor e invalida resultados antigos.
    pub fn cancel_draft_test(&mut self) {
        self.draft_test_gen = self.draft_test_gen.wrapping_add(1);
        if let Some(cancel) = self.draft_test_cancel.take() {
            cancel.cancel();
        }
    }

    pub fn test_profile(
        &mut self,
        profile: Profile,
        key: Option<String>,
        for_draft: bool,
        allow_saved_secret: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let id = profile.id.clone();
        let cancel = CancellationToken::new();
        let generation = if for_draft {
            self.cancel_draft_test();
            self.draft_test_cancel = Some(cancel.clone());
            if let Some(d) = &mut self.draft {
                d.conn = Some(Conn::Testing);
            }
            self.draft_test_gen
        } else {
            self.profile_test_gen = self.profile_test_gen.wrapping_add(1);
            let generation = self.profile_test_gen;
            if let Some((_, prev)) = self
                .profile_test_cancels
                .insert(id.clone(), (generation, cancel.clone()))
            {
                prev.cancel();
            }
            self.conn.insert(id.clone(), Conn::Testing);
            generation
        };
        let allow_env = self.settings.allow_env_keys;
        let online_models = self.prefs.online_models;
        let lang = self.lang;
        let cache_preset = profile.preset.clone();
        let cache_base_url = profile.base_url.clone();
        let is_cli_profile = profile.provider == ProviderKind::Cli;
        cx.notify();
        let cancel_for_task = cancel.clone();
        cx.spawn(async move |this, cx| {
            let handle = promptlens_core::runtime::shared().spawn(test_connection(
                backend,
                profile,
                key,
                allow_env,
                allow_saved_secret,
                online_models,
                cancel_for_task,
            ));
            let outcome = handle.await;
            let _ = this.update(cx, |state, cx| {
                if for_draft {
                    if state.draft_test_gen != generation || cancel.is_cancelled() {
                        return;
                    }
                    state.draft_test_cancel = None;
                } else {
                    let is_current = state
                        .profile_test_cancels
                        .get(&id)
                        .is_some_and(|(g, _)| *g == generation);
                    if !is_current || cancel.is_cancelled() {
                        return;
                    }
                    state.profile_test_cancels.remove(&id);
                }
                let conn = match &outcome {
                    Ok(Ok(res)) if res.online_models_skipped => Conn::OnlineModelsDisabled,
                    Ok(Ok(res)) => Conn::Ok(res.ms),
                    Ok(Err(e)) if e.message == "error.cli_sign_in" => {
                        Conn::AuthRequired(promptlens_core::i18n::error_text(lang, e))
                    }
                    Ok(Err(e)) => Conn::Failed(promptlens_core::i18n::error_text(lang, e)),
                    Err(e) => Conn::Failed(e.to_string()),
                };
                if let Ok(Ok(res)) = &outcome
                    && !res.online_models_skipped
                    && !is_cli_profile
                    && !res.models.is_empty()
                {
                    state.cache_models(&cache_preset, &cache_base_url, res.models.clone());
                }
                if for_draft {
                    if let Some(d) = &mut state.draft {
                        d.conn = Some(conn.clone());
                        if let Ok(Ok(res)) = &outcome {
                            if res.online_models_skipped {
                                d.models.clear();
                            } else {
                                d.models = res.models.clone();
                            }
                            d.model_highlight = 0;
                        }
                        if d.editing.is_some() {
                            state.conn.insert(id, conn);
                        }
                    }
                } else {
                    state.conn.insert(id, conn);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cached_models(&self, preset: &str, base_url: &str) -> Vec<ModelInfo> {
        self.model_catalog_cache
            .get(&model_catalog_cache_key(preset, base_url))
            .cloned()
            .unwrap_or_default()
    }

    pub fn cache_models(&mut self, preset: &str, base_url: &str, models: Vec<ModelInfo>) {
        if !models.is_empty() {
            self.model_catalog_cache
                .insert(model_catalog_cache_key(preset, base_url), models);
        }
    }

    pub fn average_ms(&self, profile_id: &str) -> Option<u64> {
        self.telemetry
            .stats(profile_id)
            .filter(|s| s.runs > 0)
            .map(|s| s.average_ms())
    }

    pub fn set_fallback_on(&mut self, on: FallbackOn, cx: &mut Context<Self>) {
        self.settings.fallback_on = on;
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_fallback_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.fallback_enabled = on;
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_timeout_seconds(&mut self, seconds: u64, cx: &mut Context<Self>) {
        self.settings.timeout_seconds = clamp_timeout_seconds(seconds);
        self.save_settings(cx);
        cx.notify();
    }

    pub fn set_allow_env_keys(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.allow_env_keys = on;
        self.settings_gen += 1;
        self.sync_process_cache(cx);
        let settings = self.settings.clone();
        self.run_key_sources_refresh(
            cx,
            true,
            false,
            move |b, _| b.storage.save_settings(&settings).map_err(SaveError::from),
            |_, _| {},
        );
    }

    /// Ativa `allow_env_keys` mediante confirmação explícita do usuário e adiciona provedores
    /// correspondentes às variáveis de ambiente detectadas que ainda não estejam na cadeia.
    pub fn enable_env_keys_and_seed_profiles(&mut self, cx: &mut Context<Self>) {
        self.settings.allow_env_keys = true;
        self.settings_gen += 1;
        let mut profiles = self.profiles.clone();
        for preset in PRESETS.iter().filter(|p| !p.env.is_empty()) {
            if self.detected_env_vars.contains(&preset.env)
                && !profiles.iter().any(|p| p.preset == preset.id)
            {
                profiles.push(Profile::from_preset(&new_id(), preset.id));
            }
        }
        self.set_profiles_and_sync_emptied(profiles, cx);
        let settings = self.settings.clone();
        let lang = self.lang;
        self.run_key_sources_refresh(
            cx,
            true,
            true,
            move |b, profiles| {
                b.storage.save_settings(&settings)?;
                b.storage
                    .save_profiles(profiles.to_vec())
                    .map_err(SaveError::from)
            },
            move |state, cx| {
                let text = tx(lang, "ui.env_keys_enabled").to_string();
                state.notify_user(text, cx);
            },
        );
    }
}

pub fn format_warnings(lang: Lang, warnings: &[String]) -> Option<String> {
    let first = warnings.first()?;
    if warnings.len() == 1 {
        Some(first.clone())
    } else {
        let more = (warnings.len() - 1).to_string();
        Some(trx(
            lang,
            "ui.warnings_summary",
            &[("first", first), ("more", &more)],
        ))
    }
}

/// Motivo curto e localizado de uma tentativa que falhou, usando os campos estruturados de `Attempt`.
fn attempt_reason(lang: Lang, attempt: &Attempt, raw: &str) -> String {
    let base = if let Some(key) = attempt
        .error_key
        .as_deref()
        .filter(|k| promptlens_core::i18n::has_key(k))
    {
        promptlens_core::i18n::t(lang, key).to_string()
    } else if promptlens_core::i18n::has_key(raw) {
        promptlens_core::i18n::t(lang, raw).to_string()
    } else if let Some(class) = attempt.class {
        promptlens_core::i18n::t(lang, error_class_key(class)).to_string()
    } else {
        raw.to_string()
    };
    let base = base.trim_end_matches('.');
    let mut meta = Vec::new();
    if let Some(status) = attempt.status {
        meta.push(status.to_string());
    }
    if let Some(secs) = attempt.retry_after_secs {
        meta.push(trx(lang, "error.wait_secs", &[("secs", &secs.to_string())]));
    }
    let meta_str = (!meta.is_empty()).then(|| meta.join(" · "));
    let detail = attempt.detail.as_deref().filter(|d| !d.trim().is_empty());
    match (meta_str, detail) {
        (Some(m), Some(d)) => format!("{base} ({m}: {d})"),
        (Some(m), None) => format!("{base} ({m})"),
        (None, Some(d)) => format!("{base} ({d})"),
        (None, None) => base.to_string(),
    }
}

fn error_class_key(class: promptlens_core::fallback::ErrorClass) -> &'static str {
    use promptlens_core::fallback::ErrorClass;
    match class {
        ErrorClass::Timeout => "error.class_timeout",
        ErrorClass::RateLimited => "error.class_rate_limited",
        ErrorClass::ServerError => "error.class_server",
        ErrorClass::Auth => "error.class_auth",
        ErrorClass::Cancelled => "error.class_cancelled",
        ErrorClass::Other => "error.class_other",
    }
}

/// `há 5 min`, `há 2 h`... sem depender de fuso horário.
/// `<agente> · <modelo> · <esforço>` de um perfil (`—`/`Auto` quando não definido).
pub fn model_line(lang: Lang, profile: &Profile) -> String {
    let model = promptlens_core::presets::effective_model(profile);
    let model = if model.is_empty() {
        trx(lang, "ui.model_default", &[])
    } else {
        model
    };
    let effort = match profile.effort.as_deref() {
        Some("low") => "Low",
        Some("medium") => "Medium",
        Some("high") => "High",
        _ => "Auto",
    };
    let name = profile.label.split(" (").next().unwrap_or(&profile.label);
    format!("{name} · {model} · {effort}")
}

pub fn ago(lang: Lang, created_ms: i64) -> String {
    let now = promptlens_core::storage::now_ms();
    let secs = ((now - created_ms) / 1000).max(0);
    let (key, n) = match secs {
        0..=59 => return tx(lang, "ui.ago_now").to_string(),
        60..=3599 => ("ui.ago_min", secs / 60),
        3600..=86399 => ("ui.ago_hour", secs / 3600),
        _ => ("ui.ago_day", secs / 86400),
    };
    trx(lang, key, &[("n", &n.to_string())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext as _;

    #[test]
    fn quick_choices_match_the_stitch_pills() {
        let labels: Vec<_> = quick_choices().iter().map(QuickSel::label_key).collect();
        assert_eq!(
            labels,
            [
                "ui.mode_auto",
                "ui.mode_bugfix",
                "ui.mode_sdd",
                "ui.mode_refactor",
                "ui.mode_review"
            ]
        );
    }

    #[test]
    fn seed_plan_retries_after_a_run_that_found_no_clis() {
        // 1ª execução sem CLIs (flag gravada por engano) e depois com CLIs: semeia.
        assert_eq!(seed_plan(false, false, false, false), SeedPlan::Skip);
        assert_eq!(seed_plan(false, true, true, false), SeedPlan::Seed);
        assert_eq!(seed_plan(false, true, false, false), SeedPlan::Seed);
        // Usuário esvaziou a cadeia de propósito: respeita.
        assert_eq!(seed_plan(false, true, true, true), SeedPlan::Skip);
        // Já tem perfis: só marca (uma vez).
        assert_eq!(seed_plan(true, true, false, false), SeedPlan::MarkSeeded);
        assert_eq!(seed_plan(true, true, true, false), SeedPlan::Skip);
        assert_eq!(seed_plan(true, false, false, false), SeedPlan::MarkSeeded);
    }

    #[test]
    fn clipboard_is_only_read_when_a_template_asks_for_it() {
        assert!(mentions_clipboard("cole {{clipboard}} aqui"));
        assert!(mentions_clipboard("{{ Clipboard }}"));
        assert!(!mentions_clipboard("branch {{branch}}"));
        assert!(!mentions_clipboard("sem variáveis"));
    }

    #[test]
    fn busy_phases_block_a_second_enhance() {
        assert!(Phase::Gathering.busy() && Phase::Calling.busy());
        assert!(!Phase::Idle.busy() && !Phase::Done.busy() && !Phase::Cancelled.busy());
    }

    #[test]
    fn footer_line_shows_agent_model_and_effort() {
        let mut cc = Profile::from_preset("cc", "claude-code");
        assert_eq!(model_line(Lang::En, &cc), "Claude Code · default · Auto");
        cc.model = "sonnet".into();
        cc.effort = Some("high".into());
        assert_eq!(model_line(Lang::En, &cc), "Claude Code · sonnet · High");
        let cx = Profile::from_preset("cx", "codex");
        assert_eq!(model_line(Lang::PtBr, &cx), "Codex CLI · padrão · Auto");

        let mut state = AppState::new();
        assert_eq!(state.primary_model_line(Lang::En), None);
        state.profiles = vec![cc];
        assert_eq!(
            state.primary_model_line(Lang::En).as_deref(),
            Some("Claude Code · sonnet · High")
        );
    }

    #[test]
    fn ago_is_relative_and_localised() {
        let now = promptlens_core::storage::now_ms();
        assert_eq!(ago(Lang::PtBr, now), "agora");
        assert_eq!(ago(Lang::PtBr, now - 5 * 60_000), "há 5 min");
        assert_eq!(ago(Lang::En, now - 3 * 3_600_000), "3 h ago");
        assert_eq!(ago(Lang::En, now - 2 * 86_400_000), "2 d ago");
    }

    #[test]
    fn quick_tab_follows_improve_and_slots_stay_positional_per_project() {
        use promptlens_core::quick::{QuickPrompt, QuickScope};
        assert_eq!(Tab::ALL[1], Tab::Quick);
        assert_eq!(Tab::Quick.label_key(), "ui.nav_quick");

        let mut state = AppState::new();
        let pin = |id: &str, slot: u8, scope: QuickScope| QuickPrompt {
            pin_slot: Some(slot),
            scope,
            ..QuickPrompt::new(id, id, "x", 1)
        };
        state.quick_lib.prompts = vec![
            pin("g4", 4, QuickScope::Global),
            pin("g5", 5, QuickScope::Global),
            pin("other", 1, QuickScope::project("c:/other")),
        ];
        let ids = |s: &AppState| {
            s.quick_slots()
                .iter()
                .map(|p| p.as_ref().map_or("-".to_string(), |p| p.id.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&state),
            ["-", "-", "-", "g4", "g5", "-", "-", "-"],
            "projeto alheio não aparece"
        );
        state.quick_lib.prompts.retain(|p| p.id != "g4");
        assert_eq!(
            ids(&state),
            ["-", "-", "-", "-", "g5", "-", "-", "-"],
            "desfixar o 4 não desloca o 5"
        );
    }

    #[test]
    fn app_state_starts_in_floating_mode_with_the_improve_tab() {
        let state = AppState::new();
        assert_eq!(state.mode, Mode::Floating);
        assert_eq!(state.tab, Tab::Improve);
        assert_eq!(state.quick, QuickSel::Auto);
        assert!(state.result.is_none() && state.undo.is_empty());
    }

    #[test]
    fn stale_enhance_events_are_ignored_across_generations() {
        let mut state = AppState::new();
        // Run 1 starts
        state.enhance_gen = 1;
        state.cancel = Some(CancellationToken::new());
        state.push_undo(UndoEntry {
            text: "first".into(),
            result: None,
        });
        state.phase = Phase::Gathering;

        // User cancels Run 1 -> gen becomes 2, token is taken & cancelled, undo restored
        let tok1 = state.cancel.clone().unwrap();
        state.begin_cancel_enhance();
        assert!(tok1.is_cancelled());
        assert!(state.cancel.is_none());
        assert_eq!(state.phase, Phase::Cancelled);
        assert!(state.undo.is_empty());

        // Run 2 starts immediately -> gen becomes 3
        state.enhance_gen = 3;
        state.cancel = Some(CancellationToken::new());
        state.push_undo(UndoEntry {
            text: "second".into(),
            result: None,
        });
        state.phase = Phase::Gathering;

        // Stale gather failure from Run 1 must not cancel Run 2 or pop its undo
        assert!(!state.finish_cancelled_for_gen(1));
        assert_eq!(state.phase, Phase::Gathering);
        assert_eq!(state.undo.len(), 1);

        // Stale gather completion from Run 1 must not advance Run 2
        assert!(!state.advance_gathered_for_gen(1, &ContextBlock::default()));
        assert_eq!(state.phase, Phase::Gathering);

        // Stale JoinError from Run 1 must not fail Run 2 or pop its undo
        assert!(!state.apply_join_error_for_gen(1, "boom".into()));
        assert_eq!(state.phase, Phase::Gathering);
        assert_eq!(state.undo.len(), 1);

        // Stale RunOutcome from Run 1 must not overwrite Run 2 result or phase
        let stale_outcome = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "stale result".into(),
                truncated: false,
                profile_id: Some("p1".into()),
                model: Some("m1".into()),
                ms: 42,
                bypassed: false,
                attempts: Vec::new(),
            }),
            labels: HashMap::new(),
            prompt_secrets: 0,
            sent_prompt: "first".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };
        assert!(
            state
                .apply_enhance_outcome(
                    1,
                    &stale_outcome,
                    &ContextBlock::default(),
                    "first".into(),
                    QuickSel::Auto,
                    Lang::En
                )
                .is_none()
        );
        assert_eq!(state.phase, Phase::Gathering);
        assert!(state.result.is_none());

        // Current generation (3) succeeds and records Conn::Ok
        assert!(state.advance_gathered_for_gen(3, &ContextBlock::default()));
        assert_eq!(state.phase, Phase::Calling);
        let fresh_outcome = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "fresh result".into(),
                truncated: false,
                profile_id: Some("p2".into()),
                model: Some("m2".into()),
                ms: 120,
                bypassed: false,
                attempts: Vec::new(),
            }),
            labels: HashMap::new(),
            prompt_secrets: 0,
            sent_prompt: "second".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };
        let out = state.apply_enhance_outcome(
            3,
            &fresh_outcome,
            &ContextBlock::default(),
            "second".into(),
            QuickSel::Auto,
            Lang::En,
        );
        assert!(out.is_some());
        assert_eq!(state.phase, Phase::Done);
        assert_eq!(state.result.as_ref().unwrap().text, "fresh result");
        assert_eq!(state.conn.get("p2"), Some(&Conn::Ok(120)));
    }

    #[test]
    fn out_of_order_live_vars_are_dropped() {
        let mut state = AppState::new();
        state.live_vars_gen = 1;
        let gen1 = state.live_vars_gen;
        // Project switched -> gen advances to 2
        state.live_vars_gen = 2;
        let gen2 = state.live_vars_gen;

        let vars2 = Variables {
            branch: Some("main".into()),
            workspace: Some("repo-b".into()),
            clipboard: None,
            ..Default::default()
        };
        assert!(state.apply_live_vars(gen2, vars2.clone()));
        assert_eq!(state.live_vars, vars2);

        // Stale gen1 delivery arrives late -> ignored
        let vars1 = Variables {
            branch: Some("old".into()),
            workspace: Some("repo-a".into()),
            clipboard: None,
            ..Default::default()
        };
        assert!(!state.apply_live_vars(gen1, vars1));
        assert_eq!(state.live_vars, vars2);
    }

    #[test]
    fn out_of_order_key_sources_are_dropped() {
        let mut state = AppState::new();
        state.profiles_gen = 1;
        let gen1 = state.profiles_gen;
        state.profiles_gen = 2;
        let gen2 = state.profiles_gen;

        let sources2 = HashMap::from([("p1".to_string(), KeySource::Secret)]);
        assert!(state.apply_key_sources(gen2, sources2.clone()));
        assert_eq!(state.key_sources, sources2);

        let sources1 = HashMap::from([("p1".to_string(), KeySource::Env)]);
        assert!(!state.apply_key_sources(gen1, sources1));
        assert_eq!(state.key_sources, sources2);
    }

    #[test]
    fn sync_chain_user_emptied_reports_only_transitions() {
        let mut state = AppState::new();
        assert!(!state.prefs.chain_user_emptied);

        assert!(!state.sync_chain_user_emptied(false));
        assert!(!state.prefs.chain_user_emptied);

        assert!(state.sync_chain_user_emptied(true));
        assert!(state.prefs.chain_user_emptied);

        assert!(!state.sync_chain_user_emptied(true));
        assert!(state.prefs.chain_user_emptied);

        assert!(state.sync_chain_user_emptied(false));
        assert!(!state.prefs.chain_user_emptied);
    }

    #[test]
    fn project_key_uses_cached_key_without_disk_io_and_falls_back_to_normalize() {
        let mut state = AppState::new();
        assert_eq!(state.project_key(), None);

        // Regression test: pre-set key is returned verbatim even for a nonexistent path
        state.project = Some(Project {
            key: "cached/canonical/key".into(),
            name: "ghost".into(),
            path: "/nonexistent/path/that/cannot/be/canonicalized/".into(),
            pinned: false,
            last_used_ms: 0,
        });
        assert_eq!(state.project_key().as_deref(), Some("cached/canonical/key"));

        // Empty legacy key falls back to pure normalize_project_key without touching disk
        state.project = Some(Project {
            key: String::new(),
            name: "legacy".into(),
            path: r"\\?\C:\Work\Legacy\".into(),
            pinned: false,
            last_used_ms: 0,
        });
        assert_eq!(
            state.project_key().as_deref(),
            Some(if cfg!(windows) {
                "c:/work/legacy"
            } else {
                "C:/Work/Legacy"
            })
        );
    }

    #[test]
    fn quick_vars_uses_cached_live_vars_without_git_io() {
        let mut state = AppState::new();
        state.project = Some(Project {
            key: "k".into(),
            name: "demo-app".into(),
            path: "/nonexistent/repo".into(),
            pinned: false,
            last_used_ms: 0,
        });
        state.live_vars = Variables {
            branch: Some("feat/cached".into()),
            workspace: None,
            clipboard: None,
            ..Default::default()
        };
        state.captured_selection = Some("selected code".into());
        let vars = state.quick_vars_with_clipboard(Some("clip".into()));
        assert_eq!(vars.branch.as_deref(), Some("feat/cached"));
        assert_eq!(vars.workspace.as_deref(), Some("demo-app"));
        assert_eq!(vars.clipboard.as_deref(), Some("clip"));
        assert_eq!(vars.selection.as_deref(), Some("selected code"));
        assert!(vars.date.is_some());
        assert!(vars.time.is_some());
        assert!(vars.datetime.is_some());
    }

    #[test]
    fn format_warnings_summarizes_multiple_entries() {
        assert_eq!(format_warnings(Lang::En, &[]), None);
        assert_eq!(
            format_warnings(Lang::En, &["rules: invalid".into()]).as_deref(),
            Some("rules: invalid")
        );
        assert_eq!(
            format_warnings(
                Lang::En,
                &[
                    "rules: invalid".into(),
                    "quick: invalid".into(),
                    "projects: invalid".into()
                ]
            )
            .as_deref(),
            Some("rules: invalid (+2 more warnings)")
        );
    }

    fn sample_enhanced(text: &str, original: &str) -> Enhanced {
        Enhanced {
            text: text.into(),
            original: original.into(),
            model: "Claude Code".into(),
            profile_id: None,
            ms: 250,
            bypassed: false,
            truncated: false,
            quick: QuickSel::Auto,
            fell_back: None,
            secrets: 0,
            masked_labels: Vec::new(),
            redactions: Vec::new(),
            notes: Vec::new(),
            redacted_files: Vec::new(),
            dropped_attachments: Vec::new(),
        }
    }

    #[test]
    fn has_visible_result_handles_done_and_cancelled_restoration() {
        let mut state = AppState::new();
        assert!(!state.has_visible_result());

        state.result = Some(sample_enhanced("enhanced", "original"));
        state.phase = Phase::Done;
        assert!(state.has_visible_result());

        // Simula cancelamento de regeneração com resultado anterior restaurado.
        state.phase = Phase::Cancelled;
        assert!(state.has_visible_result());

        for hidden in [
            Phase::Idle,
            Phase::Gathering,
            Phase::Calling,
            Phase::failed("err"),
        ] {
            state.phase = hidden;
            assert!(!state.has_visible_result());
        }

        // Cancelar primeira melhoria sem resultado anterior continua oculto.
        state.result = None;
        state.phase = Phase::Cancelled;
        assert!(!state.has_visible_result());
    }

    #[test]
    fn dismiss_error_restores_done_when_prior_result_exists_or_idle_otherwise() {
        let mut state = AppState::new();
        state.phase = Phase::failed("boom");
        assert!(state.dismiss_error_state());
        assert_eq!(state.phase, Phase::Idle);
        assert!(!state.dismiss_error_state());

        state.result = Some(sample_enhanced("previous", "orig"));
        state.phase = Phase::failed("boom");
        assert!(!state.has_visible_result());
        assert!(state.visible_result().is_none());
        assert!(state.dismiss_error_state());
        assert_eq!(state.phase, Phase::Done);
        assert!(state.has_visible_result());
        assert_eq!(
            state.visible_result().map(|r| r.text.as_str()),
            Some("previous")
        );
    }

    #[test]
    fn attempt_reason_uses_structured_fields_and_localized_error_class() {
        use promptlens_core::fallback::ErrorClass;

        let rate_attempt = Attempt {
            profile_id: "claude".into(),
            ok: false,
            error: Some("error.http_rate_limited: quota".into()),
            error_key: Some("error.http_rate_limited".into()),
            detail: Some("quota".into()),
            status: Some(429),
            retry_after_secs: Some(15),
            class: Some(ErrorClass::RateLimited),
            ms: 120,
        };
        let en_reason = attempt_reason(Lang::En, &rate_attempt, "error.http_rate_limited: quota");
        assert!(en_reason.contains("Rate limit reached"));
        assert!(en_reason.contains("429 · wait 15s: quota"));
        assert!(!en_reason.contains("ratelimited"));

        let pt_reason = attempt_reason(Lang::PtBr, &rate_attempt, "error.http_rate_limited: quota");
        assert!(pt_reason.contains("Limite de requisições atingido"));
        assert!(pt_reason.contains("429 · aguarde 15s: quota"));

        let fallback_class = Attempt {
            profile_id: "openai".into(),
            ok: false,
            error: Some("custom error".into()),
            error_key: None,
            detail: None,
            status: None,
            retry_after_secs: None,
            class: Some(ErrorClass::ServerError),
            ms: 50,
        };
        assert_eq!(
            attempt_reason(Lang::En, &fallback_class, "custom error"),
            "Provider server error"
        );
        assert_eq!(
            attempt_reason(Lang::PtBr, &fallback_class, "custom error"),
            "Erro no servidor do provedor"
        );
    }

    #[test]
    fn replace_result_text_undoable_pushes_undo_snapshot() {
        let mut state = AppState::new();
        state.result = Some(sample_enhanced("v2", "v1"));
        assert!(state.push_result_undo_and_replace("v1".into()));
        assert_eq!(state.result.as_ref().unwrap().text, "v1");
        assert_eq!(state.undo.len(), 1);
        assert_eq!(state.undo[0].result.as_ref().unwrap().text, "v2");
        // Mesmo texto não empilha entrada redundante.
        assert!(!state.push_result_undo_and_replace("v1".into()));
        assert_eq!(state.undo.len(), 1);
    }

    #[test]
    fn history_pagination_truncates_and_sets_has_more() {
        let mk = |id| EntrySummary {
            id,
            created_ms: id,
            project: None,
            model: "m".into(),
            original_preview: "o".into(),
            pinned: false,
        };
        let mut exact: Vec<EntrySummary> = (0..100).map(mk).collect();
        assert!(!AppState::history_page_truncate(
            &mut exact,
            AppState::HISTORY_PAGE_SIZE
        ));
        assert_eq!(exact.len(), 100);

        let mut extra: Vec<EntrySummary> = (0..101).map(mk).collect();
        assert!(AppState::history_page_truncate(
            &mut extra,
            AppState::HISTORY_PAGE_SIZE
        ));
        assert_eq!(extra.len(), 100);
    }

    #[test]
    fn history_list_state_and_row_metadata_stay_synchronized() {
        let mk = |id, project: Option<&str>, original_preview: &str| EntrySummary {
            id,
            created_ms: id,
            project: project.map(String::from),
            model: format!("model-{id}"),
            original_preview: original_preview.into(),
            pinned: false,
        };

        let mut state = AppState::new();
        state.lang = Lang::En;

        // Replace page with has_more = true -> item_count = entries + 1 trailing load-more row.
        state.replace_history_page(
            vec![
                mk(1, Some("/repo/prompt-lens"), "  hello\n\tworld  "),
                mk(2, None, &"x".repeat(120)),
            ],
            true,
        );
        assert_eq!(state.history.len(), 2);
        assert_eq!(state.history_rows.len(), 2);
        assert_eq!(state.history_list.item_count(), 3);
        assert_eq!(state.history_rows[0].project_label.as_ref(), "prompt-lens");
        assert_eq!(state.history_rows[0].preview.as_ref(), "hello world");
        assert_eq!(state.history_rows[0].model.as_ref(), "model-1");
        assert_eq!(state.history_rows[1].project_label.as_ref(), "No project");
        assert_eq!(
            state.history_rows[1].preview.as_ref(),
            format!("{}…", "x".repeat(HISTORY_PREVIEW_MAX_CHARS))
        );

        // Switching language refreshes only None-project labels.
        state.lang = Lang::PtBr;
        state.refresh_history_no_project_labels();
        assert_eq!(state.history_rows[0].project_label.as_ref(), "prompt-lens");
        assert_eq!(state.history_rows[1].project_label.as_ref(), "Sem projeto");

        // Append page with has_more = false -> replaces trailing load-more with new items.
        state.append_history_page(vec![mk(3, None, "third")], false);
        assert_eq!(state.history.len(), 3);
        assert_eq!(state.history_rows.len(), 3);
        assert_eq!(state.history_list.item_count(), 3);

        // Delete middle entry and then roll back.
        let removed = state.remove_history_entry(2).expect("entry 2 exists");
        assert_eq!(state.history.len(), 2);
        assert_eq!(state.history_rows.len(), 2);
        assert_eq!(state.history_list.item_count(), 2);

        state.restore_history_entry(removed.0, removed.1, removed.2);
        assert_eq!(state.history.len(), 3);
        assert_eq!(state.history_rows.len(), 3);
        assert_eq!(state.history_list.item_count(), 3);
        assert_eq!(state.history[1].id, 2);

        // Search start clears has_more and syncs tail count without panicking.
        state.history_has_more = true;
        state.sync_history_list_tail();
        assert_eq!(state.history_list.item_count(), 4);
        state.history_has_more = false;
        state.sync_history_list_tail();
        assert_eq!(state.history_list.item_count(), 3);

        // Scroll to item 2 then replace page -> resets scroll position to top.
        state.history_list.scroll_to_reveal_item(2);
        state.replace_history_page(vec![mk(10, None, "fresh")], false);
        assert_eq!(state.history_list.item_count(), 1);
        assert_eq!(state.history_list.logical_scroll_top().item_ix, 0);
    }

    #[test]
    fn next_history_page_query_uses_keyset_for_chronological_and_offset_for_fts() {
        let mut state = AppState::new();
        state.history = vec![
            EntrySummary {
                id: 10,
                created_ms: 2000,
                project: Some("c:/work/app".into()),
                model: "gpt-4.1-mini".into(),
                original_preview: "first".into(),
                pinned: false,
            },
            EntrySummary {
                id: 9,
                created_ms: 1500,
                project: Some("c:/work/app".into()),
                model: "gpt-4.1-mini".into(),
                original_preview: "second".into(),
                pinned: false,
            },
        ];
        state.history_project = Some("c:/work/app".into());
        state.history_model = Some("gpt-4.1-mini".into());

        let chronological = state.next_history_page_query();
        assert_eq!(chronological.before, Some((false, 1500, 9)));
        assert_eq!(chronological.offset, 0);
        assert_eq!(chronological.limit, AppState::HISTORY_PAGE_SIZE + 1);
        assert_eq!(chronological.text, None);

        state.history_query = "login".into();
        let fts = state.next_history_page_query();
        assert_eq!(fts.before, None);
        assert_eq!(fts.offset, 2);
        assert_eq!(fts.text.as_deref(), Some("login"));
    }

    #[test]
    fn history_detail_gen_discards_stale_responses() {
        let mut state = AppState::new();
        state.history_selected = Some(2);
        state.history_detail_gen = 5;

        let stale = Entry {
            id: 2,
            created_ms: 100,
            project: None,
            model: "m".into(),
            profile_id: "p".into(),
            style: "balanced".into(),
            original: "old".into(),
            enhanced: "enh".into(),
            duration_ms: 10,
            pinned: false,
        };
        assert!(!state.apply_history_detail_for_gen(4, stale.clone()));
        assert!(state.history_detail.is_none());

        let wrong_id = Entry {
            id: 1,
            ..stale.clone()
        };
        assert!(!state.apply_history_detail_for_gen(5, wrong_id));
        assert!(state.history_detail.is_none());

        assert!(state.apply_history_detail_for_gen(5, stale.clone()));
        assert_eq!(state.history_detail, Some(stale));
    }

    #[test]
    fn stream_batcher_coalesces_deltas_within_30ms_and_resets_immediately() {
        let mut batcher = StreamBatcher::default();
        let t0 = std::time::Instant::now();
        // Primeiro delta libera imediatamente.
        assert!(batcher.push(StreamEvent::Delta("A".into()), t0));
        assert_eq!(batcher.take_batch(t0), vec![StreamEvent::Delta("A".into())]);

        // Rajada dentro da janela de 30 ms é acumulada em um único delta.
        let t1 = t0 + Duration::from_millis(5);
        assert!(!batcher.push(StreamEvent::Delta("B".into()), t1));
        assert!(!batcher.push(StreamEvent::Delta("C".into()), t1));
        let t2 = t0 + Duration::from_millis(31);
        assert!(batcher.push(StreamEvent::Delta("D".into()), t2));
        assert_eq!(
            batcher.take_batch(t2),
            vec![StreamEvent::Delta("BCD".into())]
        );

        // Reset descarta delta pendente e sinaliza flush imediato.
        assert!(!batcher.push(StreamEvent::Delta("lixo".into()), t2));
        assert!(batcher.push(StreamEvent::Reset, t2));
        assert_eq!(batcher.take_batch(t2), vec![StreamEvent::Reset]);

        // Started e Truncated liberam imediatamente, preservando delta pendente antes deles.
        assert!(batcher.push(
            StreamEvent::Started {
                profile_id: "p1".into(),
                model: "m1".into(),
            },
            t2,
        ));
        assert_eq!(
            batcher.take_batch(t2),
            vec![StreamEvent::Started {
                profile_id: "p1".into(),
                model: "m1".into(),
            }]
        );
        assert!(!batcher.push(StreamEvent::Delta("fim".into()), t2));
        assert!(batcher.push(StreamEvent::Truncated, t2));
        assert_eq!(
            batcher.take_batch(t2),
            vec![StreamEvent::Delta("fim".into()), StreamEvent::Truncated]
        );
    }

    #[test]
    fn stream_consumer_does_not_wake_at_30ms_when_idle_and_flushes_pending_deltas() {
        let rt = promptlens_core::runtime::shared();
        rt.block_on(async {
            let (tx, rx) = stream_channel();
            let cancel = CancellationToken::new();
            let armed_timers = Arc::new(std::sync::Mutex::new(Vec::<Duration>::new()));
            let batches = Arc::new(std::sync::Mutex::new(Vec::<Vec<StreamEvent>>::new()));
            let idle_ticks = Arc::new(std::sync::atomic::AtomicUsize::new(0));

            let armed_timers_bg = Arc::clone(&armed_timers);
            let batches_bg = Arc::clone(&batches);
            let idle_ticks_bg = Arc::clone(&idle_ticks);

            let consumer = rt.spawn(async move {
                drive_stream_consumer(
                    rx,
                    cancel,
                    |dur| {
                        armed_timers_bg.lock().unwrap().push(dur);
                        async move {
                            // Use an async sleep via channel timeout on the shared runtime.
                            let (done_tx, done_rx) = async_channel::bounded::<()>(1);
                            std::thread::spawn(move || {
                                std::thread::sleep(dur);
                                let _ = done_tx.try_send(());
                            });
                            let _ = done_rx.recv().await;
                        }
                    },
                    |action| {
                        match action {
                            StreamConsumerAction::Batch(batch) => {
                                batches_bg.lock().unwrap().push(batch);
                            }
                            StreamConsumerAction::IdleTick => {
                                idle_ticks_bg.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            }
                        }
                        true
                    },
                )
                .await;
            });

            // Wait 140 ms with no stream events: should arm only the 200 ms idle timer, never 30 ms.
            std::thread::sleep(Duration::from_millis(140));
            {
                let timers = armed_timers.lock().unwrap();
                assert!(
                    !timers.contains(&STREAM_BATCH_CADENCE),
                    "idle consumer must not arm 30 ms polling timers: {timers:?}"
                );
                assert_eq!(timers.as_slice(), &[STREAM_IDLE_CLOCK_CADENCE]);
            }

            // Wait past the 200 ms idle cadence to confirm the coarse elapsed-clock tick fires once.
            std::thread::sleep(Duration::from_millis(120));
            assert!(
                idle_ticks.load(std::sync::atomic::Ordering::SeqCst) >= 1,
                "expected coarse 200 ms idle clock tick"
            );
            assert!(
                !armed_timers.lock().unwrap().contains(&STREAM_BATCH_CADENCE),
                "idle consumer still must not arm 30 ms timers"
            );

            // Emit Started (flushes immediately), then two rapid Deltas (coalesced via 30 ms timer).
            tx.send(StreamEvent::Started {
                profile_id: "p1".into(),
                model: "m1".into(),
            })
            .unwrap();
            std::thread::sleep(Duration::from_millis(5));
            tx.send(StreamEvent::Delta("Hel".into())).unwrap();
            tx.send(StreamEvent::Delta("lo".into())).unwrap();
            std::thread::sleep(Duration::from_millis(60));
            drop(tx);
            consumer.await.unwrap();

            assert!(
                armed_timers.lock().unwrap().contains(&STREAM_BATCH_CADENCE),
                "pending deltas should arm the 30 ms flush timer"
            );
            let received = batches.lock().unwrap();
            assert_eq!(
                received.as_slice(),
                &[
                    vec![StreamEvent::Started {
                        profile_id: "p1".into(),
                        model: "m1".into(),
                    }],
                    vec![StreamEvent::Delta("Hello".into())],
                ]
            );
        });
    }

    #[test]
    fn streaming_state_handles_deltas_fallback_reset_and_cancel_restoration() {
        let mut state = AppState::new();
        let previous = sample_enhanced("anterior", "orig");
        state.push_undo(UndoEntry {
            text: "novo".into(),
            result: Some(previous.clone()),
        });
        state.enhance_gen = 7;
        state.phase = Phase::Calling;

        assert!(state.apply_stream_events(
            7,
            &[
                StreamEvent::Started {
                    profile_id: "p1".into(),
                    model: "sonnet".into(),
                },
                StreamEvent::Delta("parcial".into()),
            ]
        ));
        assert_eq!(state.stream.as_ref().unwrap().text, "parcial");

        // Fallback reseta buffer e atualiza modelo.
        assert!(state.apply_stream_events(
            7,
            &[
                StreamEvent::Reset,
                StreamEvent::Started {
                    profile_id: "p2".into(),
                    model: "gpt-4.1".into(),
                },
                StreamEvent::Delta("limpo".into()),
            ]
        ));
        assert_eq!(state.stream.as_ref().unwrap().model, "gpt-4.1");
        assert_eq!(state.stream.as_ref().unwrap().text, "limpo");

        // Cancelar limpa o stream e restaura o resultado anterior do undo.
        state.begin_cancel_enhance();
        assert!(state.stream.is_none());
        assert_eq!(state.phase, Phase::Cancelled);
        assert_eq!(state.result, Some(previous));
    }

    #[test]
    fn truncated_outcome_preserves_visible_result_with_flag() {
        let mut state = AppState::new();
        state.enhance_gen = 3;
        state.phase = Phase::Calling;
        let outcome = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "Texto parcial salvo".into(),
                truncated: true,
                profile_id: Some("p1".into()),
                model: Some("sonnet".into()),
                bypassed: false,
                attempts: Vec::new(),
                ms: 420,
            }),
            labels: HashMap::from([("p1".into(), "Claude".into())]),
            prompt_secrets: 0,
            sent_prompt: "orig".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            dropped_attachments: Vec::new(),
            telemetry: None,
        };
        let out = state.apply_enhance_outcome(
            3,
            &outcome,
            &ContextBlock::default(),
            "orig".into(),
            QuickSel::Auto,
            Lang::PtBr,
        );
        assert!(out.is_some());
        assert_eq!(state.phase, Phase::Done);
        assert!(state.has_visible_result());
        assert!(state.result.as_ref().unwrap().truncated);
        assert_eq!(state.result.as_ref().unwrap().text, "Texto parcial salvo");
    }

    #[test]
    fn redacted_files_follow_result_undo_and_stale_generation_lifecycle() {
        use promptlens_core::attachments::{AttachmentKind, RedactedAttachment};

        let dir = std::env::temp_dir().join(format!(
            "promptlens-state-guard-{}-{}",
            std::process::id(),
            new_id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let make_guard = |name: &str| {
            let path = dir.join(name);
            let secret = "OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456";
            std::fs::write(&path, secret).unwrap();
            let saved = SavedAttachment {
                path,
                name: name.into(),
                bytes: secret.len() as u64,
                kind: AttachmentKind::Text,
            };
            let prepared = RedactedAttachment::prepare(&saved).unwrap();
            let temp_path = prepared.path.clone();
            let guard = Arc::new(prepared.into_guard().unwrap());
            (temp_path, guard)
        };

        let mut state = AppState::new();
        state.enhance_gen = 2;
        state.phase = Phase::Calling;

        // Stale-generation outcome is ignored and drops its guard immediately.
        let (stale_path, stale_guard) = make_guard("stale.env");
        let stale_outcome = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "stale".into(),
                truncated: false,
                profile_id: None,
                model: None,
                ms: 10,
                bypassed: false,
                attempts: Vec::new(),
            }),
            labels: HashMap::new(),
            prompt_secrets: 1,
            sent_prompt: "stale".into(),
            redactions: Vec::new(),
            redacted_files: vec![stale_guard],
            telemetry: None,
            dropped_attachments: Vec::new(),
        };
        assert!(
            state
                .apply_enhance_outcome(
                    1,
                    &stale_outcome,
                    &ContextBlock::default(),
                    "stale".into(),
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_none()
        );
        drop(stale_outcome);
        assert!(
            !stale_path.exists(),
            "stale-generation redacted file should be deleted immediately"
        );

        // Current-generation outcome transfers guard into AppState.result.
        let (live_path, live_guard) = make_guard("live.env");
        let fresh_outcome = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "fresh".into(),
                truncated: false,
                profile_id: None,
                model: None,
                ms: 20,
                bypassed: false,
                attempts: Vec::new(),
            }),
            labels: HashMap::new(),
            prompt_secrets: 1,
            sent_prompt: "fresh".into(),
            redactions: Vec::new(),
            redacted_files: vec![live_guard],
            telemetry: None,
            dropped_attachments: Vec::new(),
        };
        assert!(
            state
                .apply_enhance_outcome(
                    2,
                    &fresh_outcome,
                    &ContextBlock::default(),
                    "fresh".into(),
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_some()
        );
        drop(fresh_outcome);
        assert!(
            live_path.exists(),
            "redacted file should stay alive while held by AppState.result"
        );

        // Pushing to undo strips redacted_files from the undo snapshot while the active result
        // keeps its guard alive.
        assert!(state.push_result_undo_and_replace("edited".into()));
        assert!(
            state
                .undo
                .back()
                .and_then(|entry| entry.result.as_ref())
                .is_some_and(|res| res.redacted_files.is_empty()),
            "undo snapshot should strip redacted_files guards"
        );
        assert!(
            live_path.exists(),
            "redacted file should stay alive while held by active AppState.result"
        );

        // Replacing/clearing the active result deletes the temp file immediately without
        // requiring undo.clear().
        state.result = None;
        assert!(
            !live_path.exists(),
            "redacted file should be deleted as soon as no active or delivered reference remains"
        );

        // Undoing restores text and metadata without recreating the deleted temp file.
        assert_eq!(state.undo_state().as_deref(), Some("fresh"));
        assert_eq!(state.result.as_ref().unwrap().text, "fresh");
        assert!(state.result.as_ref().unwrap().redacted_files.is_empty());
        assert!(
            !live_path.exists(),
            "undoing should not recreate stripped temporary redacted files"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn provider_draft_dirty_check_tracks_all_fields() {
        let initial = ProviderDraftSnapshot {
            preset: "anthropic".into(),
            label: "Anthropic".into(),
            model: "claude-sonnet".into(),
            base_url: String::new(),
            command: String::new(),
            custom_args: String::new(),
            max_tokens: "8000".into(),
            effort: None,
        };
        let mut draft = ProviderDraft {
            editing: Some("p1".into()),
            original_preset: Some("anthropic".into()),
            preset: initial.preset.clone(),
            effort: initial.effort.clone(),
            conn: None,
            models: Vec::new(),
            model_highlight: 0,
            url_error: None,
            key_error: None,
            model_error: None,
            command_error: None,
            args_error: None,
            max_tokens_error: None,
            initial,
        };
        assert!(!draft.is_dirty("Anthropic", "claude-sonnet", "", "", "", "", "8000"));
        assert!(draft.is_dirty("Work Claude", "claude-sonnet", "", "", "", "", "8000"));
        assert!(draft.is_dirty("Anthropic", "claude-sonnet", "", "sk-new", "", "", "8000"));
        assert!(draft.is_dirty("Anthropic", "claude-opus", "", "", "", "", "8000"));
        assert!(draft.is_dirty(
            "Anthropic",
            "claude-sonnet",
            "https://api.example.com",
            "",
            "",
            "",
            "8000"
        ));
        assert!(draft.is_dirty("Anthropic", "claude-sonnet", "", "", "claude", "", "8000"));
        assert!(draft.is_dirty(
            "Anthropic",
            "claude-sonnet",
            "",
            "",
            "",
            "--verbose",
            "8000"
        ));
        assert!(draft.is_dirty("Anthropic", "claude-sonnet", "", "", "", "", "16000"));

        draft.preset = "openai".into();
        assert!(draft.is_dirty("Anthropic", "claude-sonnet", "", "", "", "", "8000"));
        draft.preset = "anthropic".into();
        assert!(!draft.is_dirty("Anthropic", "claude-sonnet", "", "", "", "", "8000"));

        draft.effort = Some("high".into());
        assert!(draft.is_dirty("Anthropic", "claude-sonnet", "", "", "", "", "8000"));
        draft.effort = None;
        assert!(!draft.is_dirty("Anthropic", "claude-sonnet", "", "", "", "", "8000"));
    }

    #[test]
    fn history_empty_state_follows_priority_order() {
        assert_eq!(
            classify_history_empty_state(true, true, false),
            HistoryEmptyState::StorageError
        );
        assert_eq!(
            classify_history_empty_state(true, false, true),
            HistoryEmptyState::StorageError
        );
        assert_eq!(
            classify_history_empty_state(false, true, false),
            HistoryEmptyState::NoFilterMatches
        );
        assert_eq!(
            classify_history_empty_state(false, true, true),
            HistoryEmptyState::NoFilterMatches
        );
        assert_eq!(
            classify_history_empty_state(false, false, false),
            HistoryEmptyState::SavingDisabled
        );
        assert_eq!(
            classify_history_empty_state(false, false, true),
            HistoryEmptyState::Empty
        );
    }

    #[test]
    fn history_search_and_pagination_errors_are_stored_and_cleared_on_success() {
        let mut state = AppState::new();
        state.history_gen = 1;
        state.history_count = 3;
        state.history_match_count = 3;

        assert!(state.apply_history_search_result(1, 0, Err("disk I/O error".into())));
        assert_eq!(
            state.history_error,
            Some(HistoryError::Search("disk I/O error".into()))
        );
        assert_eq!(state.history_empty_state(), HistoryEmptyState::StorageError);
        assert_eq!(state.history_match_count, 0);

        let entry = EntrySummary {
            id: 1,
            created_ms: 100,
            project: Some("c:/work/app".into()),
            model: "gpt-4.1-mini".into(),
            original_preview: "fix login".into(),
            pinned: false,
        };
        assert!(state.apply_history_search_result(
            1,
            0,
            Ok(HistorySearchPage {
                entries: vec![entry.clone()],
                total_count: 2,
                matched_count: 2,
                filters: None,
            }),
        ));
        assert_eq!(state.history_error, None);
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history_count, 2);
        assert_eq!(state.history_match_count, 2);

        state.history_loading_more = true;
        assert!(state.apply_history_load_more_result(1, Err("database locked".into())));
        assert!(!state.history_loading_more);
        assert_eq!(
            state.history_error,
            Some(HistoryError::LoadMore("database locked".into()))
        );
        assert_eq!(state.history.len(), 1);

        state.history_loading_more = true;
        assert!(state.apply_history_load_more_result(1, Ok(vec![entry])));
        assert_eq!(state.history_error, None);
        assert_eq!(state.history.len(), 2);
    }

    #[test]
    fn deferred_history_clear_undo_cancels_with_zero_db_writes_and_flush_commits_scoped_delete() {
        let h = History::open_in_memory().unwrap();
        h.add_at(
            &NewEntry {
                project: Some("c:/work/app".into()),
                model: "gpt-4.1-mini".into(),
                profile_id: "p1".into(),
                style: "balanced".into(),
                original: "app prompt".into(),
                enhanced: "App prompt.".into(),
                duration_ms: 10,
            },
            100,
        )
        .unwrap();
        h.add_at(
            &NewEntry {
                project: Some("c:/work/api".into()),
                model: "gpt-4.1-mini".into(),
                profile_id: "p1".into(),
                style: "balanced".into(),
                original: "api prompt".into(),
                enhanced: "Api prompt.".into(),
                duration_ms: 10,
            },
            200,
        )
        .unwrap();

        let mut state = AppState::new();
        state.history_project = Some("c:/work/app".into());
        let q = state.current_history_query();
        let initial = h.search_summaries(&q).unwrap();
        state.history = initial.clone();
        state.history_selected = initial.first().map(|e| e.id);
        state.history_detail = state.history_selected.and_then(|id| h.get(id).ok());
        state.history_count = h.count().unwrap();
        state.history_match_count = h.count_matching(&q).unwrap();

        // Stage clear: hides entries in memory, zero DB writes yet.
        assert!(state.stage_history_clear().is_some());
        assert!(state.history.is_empty());
        assert!(state.history_detail.is_none());
        assert_eq!(state.history_match_count, 0);
        assert_eq!(state.history_count, 1);
        assert!(state.pending_history_clear.is_some());
        assert_eq!(
            h.count().unwrap(),
            2,
            "DB must remain untouched while undo window is open"
        );

        // Undo: restores entries, detail, and counts immediately with zero DB writes.
        assert!(state.restore_pending_history_clear().is_some());
        assert!(state.pending_history_clear.is_none());
        assert_eq!(state.history.len(), 1);
        assert!(state.history_detail.is_some());
        assert_eq!(state.history_count, 2);
        assert_eq!(state.history_match_count, 1);
        assert_eq!(h.count().unwrap(), 2);

        // Stage again and flush: commits only the filtered project rows to SQLite.
        assert!(state.stage_history_clear().is_some());
        assert_eq!(state.flush_pending_history_clear_with(&h).unwrap(), 1);
        assert!(state.pending_history_clear.is_none());
        assert_eq!(h.count().unwrap(), 1);
        assert!(
            h.search_summaries(&Query {
                text: Some("app".into()),
                ..Default::default()
            })
            .unwrap()
            .is_empty()
        );
        let remaining = h.search_summaries(&Query::default()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].project.as_deref(), Some("c:/work/api"));
    }

    #[test]
    fn deferred_history_clear_preserves_entries_saved_after_staging_and_concurrent_commit() {
        let h = History::open_in_memory().unwrap();
        let old_id = h
            .add_at(
                &NewEntry {
                    project: Some("c:/work/app".into()),
                    model: "gpt-4.1-mini".into(),
                    profile_id: "p1".into(),
                    style: "balanced".into(),
                    original: "old prompt".into(),
                    enhanced: "Old prompt.".into(),
                    duration_ms: 10,
                },
                100,
            )
            .unwrap();

        let mut state = AppState::new();
        let initial = h.search_summaries(&Query::default()).unwrap();
        state.history = initial;
        state.history_count = h.count().unwrap();
        state.history_match_count = state.history_count;

        // Stage unfiltered clear; cutoff captures old_id.
        assert!(state.stage_history_clear().is_some());
        assert_eq!(
            state.pending_history_clear.as_ref().and_then(|p| p.max_id),
            Some(old_id)
        );

        // Simulate a concurrent save_history_entry writing to SQLite before the staged
        // commit executes (e.g. background commit racing with an insert).
        let new_id = h
            .add_at(
                &NewEntry {
                    project: Some("c:/work/app".into()),
                    model: "gpt-4.1-mini".into(),
                    profile_id: "p1".into(),
                    style: "balanced".into(),
                    original: "new prompt during undo window".into(),
                    enhanced: "New prompt during undo window.".into(),
                    duration_ms: 10,
                },
                200,
            )
            .unwrap();
        assert!(new_id > old_id);

        // Committing the staged clear deletes only old_id and preserves new_id.
        assert_eq!(state.flush_pending_history_clear_with(&h).unwrap(), 1);
        assert!(state.pending_history_clear.is_none());
        assert_eq!(state.history_count, 1);
        assert_eq!(state.history_match_count, 1);
        assert!(state.history_filters_dirty);
        let remaining = h.search_summaries(&Query::default()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, new_id);
        assert_eq!(
            h.get(new_id).unwrap().original,
            "new prompt during undo window"
        );
    }

    #[test]
    fn deferred_history_clear_flush_before_filter_reset_prevents_ghost_resurrection() {
        let h = History::open_in_memory().unwrap();
        let app_id = h
            .add_at(
                &NewEntry {
                    project: Some("c:/work/app".into()),
                    model: "gpt-4.1-mini".into(),
                    profile_id: "p1".into(),
                    style: "balanced".into(),
                    original: "app prompt".into(),
                    enhanced: "App prompt.".into(),
                    duration_ms: 10,
                },
                100,
            )
            .unwrap();
        let api_id = h
            .add_at(
                &NewEntry {
                    project: Some("c:/work/api".into()),
                    model: "claude-haiku-4-5".into(),
                    profile_id: "p1".into(),
                    style: "balanced".into(),
                    original: "api prompt".into(),
                    enhanced: "Api prompt.".into(),
                    duration_ms: 10,
                },
                200,
            )
            .unwrap();

        let mut state = AppState::new();
        state.history_project = Some("c:/work/app".into());
        let scoped_q = state.current_history_query();
        state.history = h.search_summaries(&scoped_q).unwrap();
        state.history_count = h.count().unwrap();
        state.history_match_count = h.count_matching(&scoped_q).unwrap();
        state.history_filters_dirty = false;

        // Stage scoped clear for project "c:/work/app".
        assert!(state.stage_history_clear().is_some());
        assert_eq!(
            state.pending_history_clear.as_ref().and_then(|p| p.max_id),
            Some(app_id)
        );

        // User clears filters / resets search during the undo window:
        // flush commits the staged delete before querying SQLite.
        state.history_query.clear();
        state.history_project = None;
        state.history_model = None;
        assert_eq!(state.flush_pending_history_clear_with(&h).unwrap(), 1);
        assert!(state.pending_history_clear.is_none());
        assert!(state.history_filters_dirty);

        // Querying SQLite after the flush returns only api_id — app_id is not resurrected.
        let after_reset = h.search_summaries(&state.current_history_query()).unwrap();
        assert_eq!(after_reset.len(), 1);
        assert_eq!(after_reset[0].id, api_id);
        assert_eq!(h.projects().unwrap(), vec!["c:/work/api".to_string()]);
    }

    #[test]
    fn revalidation_applies_external_updates_and_respects_user_generations() {
        let mut state = AppState::new();
        let gens = state.revalidation_gens();

        // Simulate a concurrent user edit to rules before revalidation returns.
        state.rules.push(Rule {
            id: "user-rule".into(),
            text: "User edit".into(),
            scope: String::new(),
            enabled: true,
        });
        state.synced_gen += 1;

        let ext_settings = Settings {
            ui_language: "en".into(),
            ..Settings::default()
        };
        let delta = RevalidationDelta {
            settings: Some(ext_settings),
            autostart: Some(true),
            rules: Some(vec![Rule {
                id: "stale-ext-rule".into(),
                text: "Should be skipped".into(),
                scope: String::new(),
                enabled: true,
            }]),
            clis: vec![DetectedCli {
                kind: CliKind::ClaudeCode,
                binary: "claude".into(),
                path: "C:/bin/claude.exe".into(),
            }],
            ..Default::default()
        };

        let (effects, warnings, _) = state.apply_revalidation_delta(gens, delta);
        assert!(effects.changed);
        assert!(effects.appearance_changed);
        assert!(effects.inputs_changed);
        assert!(effects.clis_changed);
        assert!(warnings.is_empty());
        assert_eq!(state.lang, Lang::En);
        assert!(state.prefs.start_with_windows);
        assert_eq!(state.clis.len(), 1);
        // User's concurrent rule edit was NOT clobbered by stale revalidation.
        assert_eq!(state.rules.len(), 1);
        assert_eq!(state.rules[0].id, "user-rule");
    }

    #[test]
    fn mini_review_pending_sets_on_done_or_failed_and_clears_on_dismiss() {
        use promptlens_core::error::{ErrorCode, LlmError};
        use promptlens_core::pipeline::EnhanceError;

        let mut state = AppState::new();
        assert!(!state.mini_review_pending);

        // Cancelled enhancement does not block auto-hide.
        state.enhance_gen = 1;
        state.phase = Phase::Calling;
        let cancelled = RunOutcome {
            result: Err(EnhanceError {
                error: LlmError::new(ErrorCode::Cancelled, "cancelled"),
                attempts: Vec::new(),
            }),
            labels: HashMap::new(),
            prompt_secrets: 0,
            sent_prompt: "orig".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };
        assert!(
            state
                .apply_enhance_outcome(
                    1,
                    &cancelled,
                    &ContextBlock::default(),
                    "orig".into(),
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_none()
        );
        assert_eq!(state.phase, Phase::Cancelled);
        assert!(!state.mini_review_pending);

        // Successful enhancement marks review pending.
        state.enhance_gen = 2;
        state.phase = Phase::Calling;
        let ok = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "Improved prompt".into(),
                truncated: false,
                profile_id: Some("p1".into()),
                model: Some("sonnet".into()),
                bypassed: false,
                attempts: Vec::new(),
                ms: 120,
            }),
            labels: HashMap::from([("p1".into(), "Claude".into())]),
            prompt_secrets: 0,
            sent_prompt: "orig".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };
        assert!(
            state
                .apply_enhance_outcome(
                    2,
                    &ok,
                    &ContextBlock::default(),
                    "orig".into(),
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_some()
        );
        assert_eq!(state.phase, Phase::Done);
        assert!(state.mini_review_pending);

        // Join error transitions to Failed and marks review pending; dismissing clears it.
        state.mini_review_pending = false;
        state.enhance_gen = 3;
        state.phase = Phase::Calling;
        assert!(state.apply_join_error_for_gen(3, "task panicked".into()));
        assert!(matches!(state.phase, Phase::Failed { .. }));
        assert!(state.mini_review_pending);
        assert!(state.dismiss_error_state());
        assert!(!state.mini_review_pending);
    }

    #[test]
    fn active_context_count_excludes_unchecked_items() {
        use promptlens_core::context::Item;

        let block = ContextBlock {
            items: vec![
                Item::new("git:diff", "git", "Diff", "diff".into()),
                Item::new("file:a", "file", "a.rs", "fn a() {}".into()),
            ],
            ..Default::default()
        };
        let mut state = AppState::new();
        state.apply_block(&block);
        assert_eq!(state.active_context_count(), 2);
        state.excluded.insert("git:diff".into());
        assert_eq!(state.active_context_count(), 1);
        state.excluded.insert("file:a".into());
        assert_eq!(state.active_context_count(), 0);
    }

    #[test]
    fn capture_snapshot_and_apply_snapshot_fields_round_trip_mutations() {
        let mut state = AppState::new();
        state.settings.ui_language = "en".into();
        state.settings.context_level = "deep".into();
        state.prefs.theme = "light".into();
        state.prefs.last_project = Some("C:/Work/Demo".into());
        state.projects = vec![Project {
            key: "c:/work/demo".into(),
            name: "Demo".into(),
            path: "C:/Work/Demo".into(),
            pinned: true,
            last_used_ms: 42,
        }];
        state.profiles = vec![Profile::from_preset("p1", "claude-code")];
        state.rules = vec![Rule {
            id: "r1".into(),
            text: "Always add tests".into(),
            scope: String::new(),
            enabled: true,
        }];
        state.structures = vec![Structure {
            id: "custom-1".into(),
            label: "Custom".into(),
            sections: vec!["Goal".into()],
        }];
        state
            .quick_lib
            .prompts
            .push(QuickPrompt::new("q1", "Fix", "Fix bug", 1));
        state.history_count = 17;

        let captured = state.capture_snapshot();
        assert!(
            captured.warnings.is_empty(),
            "captured snapshot must not carry stale startup warnings"
        );

        let mut restored = AppState::new();
        let warnings = restored.apply_snapshot_fields(captured);
        assert!(warnings.is_empty());
        assert_eq!(restored.lang, Lang::En);
        assert_eq!(restored.theme, ThemePref::Light);
        assert_eq!(restored.level, Level::Deep);
        assert_eq!(
            restored.project.as_ref().map(|p| p.path.as_str()),
            Some("C:/Work/Demo")
        );
        assert_eq!(restored.projects.len(), 1);
        assert_eq!(restored.profiles.len(), 1);
        assert_eq!(restored.rules.len(), 1);
        assert_eq!(restored.structures.len(), 1);
        assert_eq!(restored.quick_lib.prompts.len(), 1);
        assert_eq!(restored.history_count, 17);
    }

    #[test]
    fn apply_snapshot_fields_preserves_session_hydrated_fields() {
        let mut state = AppState::new();
        state.settings.context_level = "basic".into();
        let snap = state.capture_snapshot();

        let mut restored = AppState::new();
        restored.session_hydrated = true;
        restored.level = Level::Max;
        restored.quick = QuickSel::Style(Style::Review);
        restored.apply_snapshot_fields(snap);

        assert_eq!(restored.level, Level::Max);
        assert_eq!(restored.quick, QuickSel::Style(Style::Review));
    }

    #[test]
    fn flush_before_search_commits_pending_clear_and_excludes_deleted_rows() {
        let h = History::open_in_memory().unwrap();
        let id_app = h
            .add_at(
                &NewEntry {
                    project: Some("c:/work/app".into()),
                    model: "gpt-4o".into(),
                    profile_id: "p1".into(),
                    style: "balanced".into(),
                    original: "app prompt".into(),
                    enhanced: "App prompt.".into(),
                    duration_ms: 10,
                },
                100,
            )
            .unwrap();
        let id_api = h
            .add_at(
                &NewEntry {
                    project: Some("c:/work/api".into()),
                    model: "claude-sonnet-4".into(),
                    profile_id: "p2".into(),
                    style: "balanced".into(),
                    original: "api prompt".into(),
                    enhanced: "Api prompt.".into(),
                    duration_ms: 12,
                },
                200,
            )
            .unwrap();

        let mut state = AppState::new();
        state.history_project = Some("c:/work/app".into());
        let scoped_q = state.current_history_query();
        let initial = h.search_summaries(&scoped_q).unwrap();
        state.replace_history_page(initial, false);
        state.history_selected = Some(id_app);
        state.history_count = h.count().unwrap();
        state.history_match_count = h.count_matching(&scoped_q).unwrap();

        // Stage filtered clear (undo window open).
        assert!(state.stage_history_clear().is_some());
        assert!(state.pending_history_clear.is_some());

        // Reset filters and flush-before-search: deleted row must not reappear.
        state.history_project = None;
        assert_eq!(state.flush_pending_history_clear_with(&h).unwrap(), 1);
        assert!(state.pending_history_clear.is_none());

        state.history_gen += 1;
        let generation = state.history_gen;
        let filters_gen = state.history_filters_gen;
        let page = AppState::execute_history_search(
            &h,
            &Query {
                before: None,
                limit: AppState::HISTORY_PAGE_SIZE + 1,
                offset: 0,
                ..state.current_history_query()
            },
            state.history_filters_dirty,
        );
        assert!(state.apply_history_search_result(generation, filters_gen, page));
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history[0].id, id_api);
        assert_eq!(state.history_count, 1);
        assert_eq!(state.history_match_count, 1);
        assert_eq!(state.history_selected, Some(id_api));
        assert_eq!(state.history_projects, vec!["c:/work/api".to_string()]);
    }

    #[test]
    fn async_commit_reconciles_in_memory_history_rows_and_selection() {
        let mut state = AppState::new();
        let app_row = EntrySummary {
            id: 1,
            created_ms: 100,
            project: Some("c:/work/app".into()),
            model: "gpt-4o".into(),
            original_preview: "app prompt".into(),
            pinned: false,
        };
        let api_row = EntrySummary {
            id: 2,
            created_ms: 200,
            project: Some("c:/work/api".into()),
            model: "claude-sonnet-4".into(),
            original_preview: "api prompt".into(),
            pinned: false,
        };
        state.history_project = Some("c:/work/app".into());
        state.replace_history_page(vec![app_row.clone()], false);
        state.history_selected = Some(1);
        state.history_count = 2;
        state.history_match_count = 1;

        assert!(state.stage_history_clear().is_some());
        let pending = state.pending_history_clear.take().unwrap();

        // Simulate in-memory list holding both rows when async commit finishes.
        state.history_project = None;
        state.replace_history_page(vec![app_row, api_row.clone()], false);
        state.history_selected = Some(1);
        state.history_detail = Some(Entry {
            id: 1,
            created_ms: 100,
            project: Some("c:/work/app".into()),
            model: "gpt-4o".into(),
            profile_id: "p1".into(),
            style: "balanced".into(),
            original: "app prompt".into(),
            enhanced: "App prompt.".into(),
            duration_ms: 10,
            pinned: false,
        });

        let effects = state.apply_committed_history_clear(&pending, 1, 1);
        assert!(!effects.needs_refresh);
        assert_eq!(effects.needs_detail, Some(2));
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history_rows.len(), 1);
        assert_eq!(state.history[0].id, 2);
        assert_eq!(state.history_selected, Some(2));
        assert!(state.history_detail.is_none());
        assert_eq!(state.history_count, 1);
        assert_eq!(state.history_match_count, 1);
    }

    #[test]
    fn detail_not_found_evicts_missing_row_and_advances_selection() {
        let mut state = AppState::new();
        let rows = vec![
            EntrySummary {
                id: 10,
                created_ms: 300,
                project: Some("c:/work/a".into()),
                model: "gpt-4o".into(),
                original_preview: "first".into(),
                pinned: false,
            },
            EntrySummary {
                id: 20,
                created_ms: 200,
                project: Some("c:/work/b".into()),
                model: "gpt-4o".into(),
                original_preview: "second".into(),
                pinned: false,
            },
        ];
        state.replace_history_page(rows, false);
        state.history_count = 2;
        state.history_match_count = 2;
        state.history_selected = Some(10);
        state.history_detail_gen = 3;

        let outcome =
            state.apply_history_detail_result_for_gen(3, 10, Err(HistoryDetailError::NotFound));
        assert_eq!(outcome, HistoryDetailOutcome::Evicted { next: Some(20) });
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history_rows.len(), 1);
        assert_eq!(state.history[0].id, 20);
        assert_eq!(state.history_selected, Some(20));
        assert!(state.history_detail.is_none());
        assert!(state.history_detail_error.is_none());
        assert_eq!(state.history_count, 1);
        assert_eq!(state.history_match_count, 1);
        assert_eq!(state.history_detail_gen, 4);

        // Evicting the final remaining row leaves selection as None (not stuck loading).
        let outcome =
            state.apply_history_detail_result_for_gen(4, 20, Err(HistoryDetailError::NotFound));
        assert_eq!(outcome, HistoryDetailOutcome::Evicted { next: None });
        assert!(state.history.is_empty());
        assert!(state.history_rows.is_empty());
        assert_eq!(state.history_selected, None);
        assert!(state.history_detail.is_none());
        assert!(state.history_detail_error.is_none());
        assert_eq!(state.history_count, 0);
        assert_eq!(state.history_match_count, 0);
    }

    #[test]
    fn detail_storage_error_records_error_and_clears_on_recovery() {
        let mut state = AppState::new();
        state.history_selected = Some(7);
        state.history_detail_gen = 2;

        let err_outcome = state.apply_history_detail_result_for_gen(
            2,
            7,
            Err(HistoryDetailError::Storage("database is locked".into())),
        );
        assert_eq!(err_outcome, HistoryDetailOutcome::Error);
        assert!(state.history_detail.is_none());
        assert_eq!(
            state.history_detail_error,
            Some((7, "database is locked".to_string()))
        );

        let entry = Entry {
            id: 7,
            created_ms: 100,
            project: None,
            model: "gpt-4o".into(),
            profile_id: "p1".into(),
            style: "balanced".into(),
            original: "hello".into(),
            enhanced: "Hello!".into(),
            duration_ms: 25,
            pinned: false,
        };
        let ok_outcome = state.apply_history_detail_result_for_gen(2, 7, Ok(entry.clone()));
        assert_eq!(ok_outcome, HistoryDetailOutcome::Loaded);
        assert_eq!(state.history_detail, Some(entry));
        assert_eq!(state.history_detail_error, None);
    }

    #[test]
    fn detail_result_generation_guard_ignores_stale_ok_not_found_and_storage_errors() {
        let mut state = AppState::new();
        state.replace_history_page(
            vec![EntrySummary {
                id: 5,
                created_ms: 100,
                project: None,
                model: "gpt-4o".into(),
                original_preview: "keep me".into(),
                pinned: false,
            }],
            false,
        );
        state.history_selected = Some(5);
        state.history_detail_gen = 10;

        // Stale generation NotFound must NOT evict the current row.
        assert_eq!(
            state.apply_history_detail_result_for_gen(9, 5, Err(HistoryDetailError::NotFound)),
            HistoryDetailOutcome::Ignored
        );
        assert_eq!(state.history.len(), 1);
        assert_eq!(state.history_selected, Some(5));

        // Stale generation Storage error must NOT set history_detail_error.
        assert_eq!(
            state.apply_history_detail_result_for_gen(
                9,
                5,
                Err(HistoryDetailError::Storage("busy".into()))
            ),
            HistoryDetailOutcome::Ignored
        );
        assert_eq!(state.history_detail_error, None);

        // Wrong ID on current generation must be ignored.
        assert_eq!(
            state.apply_history_detail_result_for_gen(
                10,
                99,
                Err(HistoryDetailError::Storage("busy".into()))
            ),
            HistoryDetailOutcome::Ignored
        );
        assert_eq!(state.history_detail_error, None);
    }

    #[test]
    fn sequential_and_racing_attachments_enforce_max_images_and_clean_up_rejected_files() {
        const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];

        let dir = std::env::temp_dir().join(format!(
            "promptlens-state-attach-{}-{}",
            std::process::id(),
            new_id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(dir.join("data")).unwrap();
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();

        let p1 = src.join("1.png");
        let p2 = src.join("2.png");
        let p3 = src.join("3.png");
        let p4 = src.join("4.png");
        let txt = src.join("notes.txt");
        for p in [&p1, &p2, &p3, &p4] {
            std::fs::write(p, PNG).unwrap();
        }
        std::fs::write(&txt, b"hello").unwrap();

        let mut state = AppState::new();

        // Sequential: 2 images via paths.
        let batch1 =
            ingest_attachment_paths(&storage, &[p1, p2], state.attached_image_count()).unwrap();
        assert!(state.apply_attach_result(Ok(batch1)).is_ok());
        assert_eq!(state.attached_image_count(), 2);

        // Sequential: 1 image via bytes (clipboard paste) -> total 3.
        let batch2 =
            ingest_attachment_bytes(&storage, "paste.png", PNG, state.attached_image_count())
                .unwrap();
        assert!(state.apply_attach_result(Ok(batch2)).is_ok());
        assert_eq!(state.attached_image_count(), 3);

        // Sequential: 2 more images via paths exceeds MAX_IMAGES (3 + 2 > 4) -> rejected, 0 files written.
        let files_before = std::fs::read_dir(storage.attachments_dir())
            .unwrap()
            .count();
        let overflow = ingest_attachment_paths(
            &storage,
            &[p3.clone(), p4.clone()],
            state.attached_image_count(),
        );
        assert!(matches!(overflow, Err(AttachmentError::TooManyImages)));
        assert_eq!(
            std::fs::read_dir(storage.attachments_dir())
                .unwrap()
                .count(),
            files_before
        );

        // Racing completions: two background tasks both start when attached_image_count() == 3.
        let existing_at_start = state.attached_image_count();
        let race_a = ingest_attachment_paths(&storage, &[p3], existing_at_start).unwrap();
        let race_b =
            ingest_attachment_paths(&storage, &[txt.clone(), p4], existing_at_start).unwrap();
        let race_b_paths: Vec<PathBuf> = race_b.iter().map(|a| a.path.clone()).collect();
        assert!(race_b_paths.iter().all(|p| p.exists()));

        // First completion succeeds (3 + 1 == 4).
        assert!(state.apply_attach_result(Ok(race_a)).is_ok());
        assert_eq!(state.attached_image_count(), MAX_IMAGES);

        // Second completion races past MAX_IMAGES (4 + 1 > 4) -> rejected and cleaned up on disk.
        let (err, rejected) = state.apply_attach_result(Ok(race_b)).unwrap_err();
        assert!(matches!(err, AttachmentError::TooManyImages));
        assert_eq!(state.attached_image_count(), MAX_IMAGES);
        assert_eq!(rejected.len(), 2);
        remove_rejected_attachments(&storage, &rejected);
        for path in &race_b_paths {
            assert!(
                !path.exists(),
                "rejected racing attachment must be removed from disk: {}",
                path.display()
            );
        }

        // Text-only attachment is still permitted when 4 images are already attached.
        let text_batch =
            ingest_attachment_paths(&storage, &[txt], state.attached_image_count()).unwrap();
        assert!(state.apply_attach_result(Ok(text_batch)).is_ok());
        assert_eq!(state.attached_image_count(), MAX_IMAGES);
        assert_eq!(state.attachments.len(), MAX_IMAGES + 1);

        // Oversized file via path ingestion fails fast with TooLarge without saving anything.
        let oversized = src.join("huge.bin");
        let f = std::fs::File::create(&oversized).unwrap();
        f.set_len((promptlens_core::attachments::MAX_ATTACHMENT_BYTES + 1) as u64)
            .unwrap();
        drop(f);
        let count_before = std::fs::read_dir(storage.attachments_dir())
            .unwrap()
            .count();
        let big_err = ingest_attachment_paths(&storage, &[oversized], state.attached_image_count())
            .unwrap_err();
        assert!(matches!(big_err, AttachmentError::TooLarge { .. }));
        assert_eq!(
            std::fs::read_dir(storage.attachments_dir())
                .unwrap()
                .count(),
            count_before
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn run_headless_gpui_test<F, Fut>(f: F)
    where
        F: FnOnce(gpui::AsyncApp) -> Fut + 'static,
        Fut: std::future::Future<Output = ()> + 'static,
    {
        use std::sync::{Arc, Mutex, OnceLock};
        static GPUI_TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        let _guard = GPUI_TEST_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done_flag = done.clone();
        let f_cell = std::rc::Rc::new(std::cell::RefCell::new(Some(f)));
        gpui_platform::headless()
            .with_quit_mode(gpui::QuitMode::Explicit)
            .run(move |cx| {
                let f = f_cell.borrow_mut().take().expect("headless test runs once");
                cx.spawn(async move |cx| {
                    f(cx.clone()).await;
                    done_flag.store(true, std::sync::atomic::Ordering::SeqCst);
                    cx.update(|cx| {
                        crate::cache::clear_process_cache(cx);
                        cx.quit();
                    });
                })
                .detach();
            });
        assert!(done.load(std::sync::atomic::Ordering::SeqCst));
    }

    fn make_test_storage(tag: &str) -> (PathBuf, promptlens_core::storage::Storage) {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-state-async-flush-{tag}-{}-{}",
            std::process::id(),
            now_ms()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = promptlens_core::storage::Storage::open(&dir).unwrap();
        (dir, storage)
    }

    fn seed_history_entry(h: &History, project: Option<&str>, original: &str, at: i64) -> i64 {
        h.add_at(
            &NewEntry {
                project: project.map(ToOwned::to_owned),
                model: "gpt-4.1-mini".into(),
                profile_id: "p1".into(),
                style: "balanced".into(),
                original: original.into(),
                enhanced: format!("{original} enhanced."),
                duration_ms: 10,
            },
            at,
        )
        .unwrap()
    }

    #[test]
    fn flush_pending_history_clear_async_commits_off_ui_thread() {
        let (dir, storage) = make_test_storage("off-ui");
        let h = storage.history().unwrap();
        seed_history_entry(&h, Some("c:/work/app"), "app prompt", 100);
        seed_history_entry(&h, Some("c:/work/api"), "api prompt", 200);
        drop(h);

        let backend = Backend::new_for_test(storage);
        let backend_check = backend.clone();
        run_headless_gpui_test(move |cx| async move {
            let entity = cx.update(|cx| {
                cx.new(|_| {
                    let h = backend.storage.history().unwrap();
                    let mut state = AppState::new();
                    state.loaded = true;
                    state.backend = Some(backend.clone());
                    state.history_project = Some("c:/work/app".into());
                    let q = state.current_history_query();
                    state.history = h.search_summaries(&q).unwrap();
                    state.history_count = h.count().unwrap();
                    state.history_match_count = h.count_matching(&q).unwrap();
                    assert!(state.stage_history_clear().is_some());
                    state
                })
            });

            let task =
                cx.update(|cx| entity.update(cx, |s, cx| s.flush_pending_history_clear_async(cx)));
            assert!(task.is_some(), "staged clear must return a background task");

            // Regression check: synchronous SQLite calls on the UI thread would already have
            // deleted the row here before the background task has been polled.
            cx.update(|cx| {
                assert!(entity.read(cx).pending_history_clear.is_none());
            });
            assert_eq!(
                backend_check.storage.history().unwrap().count().unwrap(),
                2,
                "flush_pending_history_clear_async must not run SQLite synchronously on caller thread"
            );

            task.unwrap().await;

            assert_eq!(backend_check.storage.history().unwrap().count().unwrap(), 1);
            cx.update(|cx| {
                let s = entity.read(cx);
                assert_eq!(s.history_count, 1);
                assert!(s.history_filters_dirty);
            });
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_history_serializes_pending_clear_before_delete() {
        let (dir, storage) = make_test_storage("delete-order");
        let h = storage.history().unwrap();
        let _id_a = seed_history_entry(&h, Some("c:/work/app"), "app prompt", 100);
        let id_b = seed_history_entry(&h, Some("c:/work/api"), "api prompt 1", 200);
        let id_c = seed_history_entry(&h, Some("c:/work/api"), "api prompt 2", 300);
        drop(h);

        let backend = Backend::new_for_test(storage);
        let backend_check = backend.clone();
        run_headless_gpui_test(move |mut cx| async move {
            let entity = cx.update(|cx| {
                cx.new(|_| {
                    let h = backend.storage.history().unwrap();
                    let mut state = AppState::new();
                    state.loaded = true;
                    state.backend = Some(backend.clone());
                    state.history_project = Some("c:/work/app".into());
                    let q_app = state.current_history_query();
                    state.history = h.search_summaries(&q_app).unwrap();
                    state.history_count = h.count().unwrap();
                    state.history_match_count = h.count_matching(&q_app).unwrap();
                    assert!(state.stage_history_clear().is_some());

                    // Switch visible list to api entries while app clear is still pending.
                    state.history_project = Some("c:/work/api".into());
                    let q_api = state.current_history_query();
                    state.history = h.search_summaries(&q_api).unwrap();
                    state.history_match_count = state.history.len() as i64;
                    state
                })
            });

            cx.update(|cx| {
                entity.update(cx, |s, cx| s.delete_history(id_b, cx));
                assert!(entity.read(cx).pending_history_clear.is_none());
            });
            assert_eq!(
                backend_check.storage.history().unwrap().count().unwrap(),
                3,
                "delete_history must not execute SQLite synchronously on UI thread"
            );

            crate::cache::await_history_clear_flushes(&mut cx).await;

            let h = backend_check.storage.history().unwrap();
            let remaining = h.search_summaries(&Query::default()).unwrap();
            assert_eq!(remaining.len(), 1);
            assert_eq!(remaining[0].id, id_c);
            cx.update(|cx| {
                let s = entity.read(cx);
                assert_eq!(s.history_count, 1);
                assert_eq!(s.history_match_count, 1);
            });
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flush_pending_history_clear_async_rolls_back_on_error_only_when_no_newer_clear() {
        let (dir, storage) = make_test_storage("rollback");
        let h = storage.history().unwrap();
        let id_1 = seed_history_entry(&h, Some("c:/work/app"), "app prompt", 100);
        let initial_summaries = h.search_summaries(&Query::default()).unwrap();
        drop(h);
        let db_path = storage.history_path();
        drop(storage);

        // Replace the SQLite database file with a directory and open a fresh Storage so opening
        // SQLite fails deterministically without hitting a cached connection.
        let _ = std::fs::remove_file(&db_path);
        std::fs::create_dir_all(&db_path).unwrap();
        let bad_storage = promptlens_core::storage::Storage::open(&dir).unwrap();

        let backend = Backend::new_for_test(bad_storage);
        run_headless_gpui_test(move |cx| async move {
            // Case 1: no newer clear pending -> rolls back UI state and reports save error.
            let summaries_1 = initial_summaries.clone();
            let backend_1 = backend.clone();
            let entity = cx.update(|cx| {
                cx.new(|_| {
                    let mut state = AppState::new();
                    state.loaded = true;
                    state.backend = Some(backend_1);
                    state.history = summaries_1;
                    state.history_selected = Some(id_1);
                    state.history_count = 1;
                    state.history_match_count = 1;
                    assert!(state.stage_history_clear().is_some());
                    state
                })
            });

            let task =
                cx.update(|cx| entity.update(cx, |s, cx| s.flush_pending_history_clear_async(cx)));
            task.unwrap().await;
            cx.update(|cx| {
                let s = entity.read(cx);
                assert_eq!(
                    s.history.len(),
                    1,
                    "failed flush must restore previous history"
                );
                assert_eq!(s.history_count, 1);
                assert_eq!(s.history_match_count, 1);
                assert_eq!(s.history_selected, Some(id_1));
                assert!(s.notice.is_some(), "failed flush must report save error");
            });

            // Case 2: a newer clear is staged before the older flush fails -> keep newer clear,
            // still report save error.
            let summaries_2 = initial_summaries.clone();
            let task = cx.update(|cx| {
                entity.update(cx, |s, cx| {
                    s.notice = None;
                    assert!(s.stage_history_clear().is_some());
                    let task = s.flush_pending_history_clear_async(cx);
                    // Stage a newer clear before task runs.
                    s.history = summaries_2;
                    s.history_count = 1;
                    s.history_match_count = 1;
                    let newer_id = s.stage_history_clear().expect("stage newer clear");
                    (task, newer_id)
                })
            });
            let (task, newer_id) = task;
            task.unwrap().await;
            cx.update(|cx| {
                let s = entity.read(cx);
                assert_eq!(
                    s.pending_history_clear.as_ref().map(|p| p.id),
                    Some(newer_id),
                    "failed older flush must not clobber newer pending clear"
                );
                assert!(s.history.is_empty());
                assert!(
                    s.notice.is_some(),
                    "failed older flush must still report save error"
                );
            });
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flush_pending_history_clear_async_updates_cached_snapshot_after_entity_drop() {
        let (dir, storage) = make_test_storage("cache-drop");
        let h = storage.history().unwrap();
        seed_history_entry(&h, Some("c:/work/app"), "app 1", 100);
        seed_history_entry(&h, Some("c:/work/app"), "app 2", 200);
        seed_history_entry(&h, Some("c:/work/api"), "api 1", 300);
        drop(h);

        let backend = Backend::new_for_test(storage);
        let backend_check = backend.clone();
        run_headless_gpui_test(move |cx| async move {
            let task = cx.update(|cx| {
                let mut snap = AppState::new().capture_snapshot();
                snap.history_count = 3;
                crate::cache::seed_warm_cache_for_test(cx, backend.clone(), snap);

                let entity = cx.new(|_| {
                    let h = backend.storage.history().unwrap();
                    let mut state = AppState::new();
                    state.loaded = true;
                    state.backend = Some(backend.clone());
                    state.history_project = Some("c:/work/app".into());
                    let q = state.current_history_query();
                    state.history = h.search_summaries(&q).unwrap();
                    state.history_count = h.count().unwrap();
                    state.history_match_count = h.count_matching(&q).unwrap();
                    assert!(state.stage_history_clear().is_some());
                    state
                });
                let task = entity.update(cx, |s, cx| s.flush_pending_history_clear_async(cx));
                drop(entity);
                task
            });

            task.unwrap().await;

            assert_eq!(backend_check.storage.history().unwrap().count().unwrap(), 1);
            let cached_count = cx.update(crate::cache::cached_history_count_for_test);
            assert_eq!(
                cached_count,
                Some(1),
                "dropped entity flush must update WarmCache snapshot history_count"
            );
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exit_awaits_tracked_inflight_history_clear_flushes() {
        let (dir, storage) = make_test_storage("exit-await");
        let h = storage.history().unwrap();
        seed_history_entry(&h, Some("c:/work/app"), "app 1", 100);
        seed_history_entry(&h, Some("c:/work/app"), "app 2", 200);
        drop(h);

        let backend = Backend::new_for_test(storage);
        let backend_check = backend.clone();
        run_headless_gpui_test(move |mut cx| async move {
            cx.update(|cx| {
                let entity = cx.new(|_| {
                    let h = backend.storage.history().unwrap();
                    let mut state = AppState::new();
                    state.loaded = true;
                    state.backend = Some(backend.clone());
                    let q = state.current_history_query();
                    state.history = h.search_summaries(&q).unwrap();
                    state.history_count = h.count().unwrap();
                    state.history_match_count = h.count_matching(&q).unwrap();
                    assert!(state.stage_history_clear().is_some());
                    state
                });
                if let Some(task) =
                    entity.update(cx, |s, cx| s.flush_pending_history_clear_async(cx))
                {
                    track_history_clear_flush(cx, task);
                }
                // Simulate window close dropping AppState before DesktopEvent::Exit.
                drop(entity);
            });

            assert_eq!(
                backend_check.storage.history().unwrap().count().unwrap(),
                2,
                "tracked flush should still be pending before awaiting"
            );

            crate::cache::await_history_clear_flushes(&mut cx).await;

            assert_eq!(
                backend_check.storage.history().unwrap().count().unwrap(),
                0,
                "await_history_clear_flushes must wait for tracked SQLite commits before exit"
            );
        });

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn context_request_forwards_excluded_ids_pre_budget() {
        let mut state = AppState::new();
        state.excluded.insert("git:diff".into());
        state.excluded.insert("file:src/main.rs".into());

        let req = state.context_request("refactor context");
        assert!(req.options.exclude_ids.contains("git:diff"));
        assert!(req.options.exclude_ids.contains("file:src/main.rs"));
        assert_eq!(req.options.exclude_ids.len(), 2);
    }

    #[test]
    fn apply_block_retains_excluded_entries_for_reenabling() {
        use promptlens_core::context::Item;

        let initial = ContextBlock {
            items: vec![
                Item::new("extra:AGENTS.md", "file", "AGENTS.md", "a".repeat(400)),
                Item::new("git:diff", "git", "git diff", "d".repeat(1200)),
                Item::new("file:src/lib.rs", "file", "src/lib.rs", "l".repeat(200)),
            ],
            ..Default::default()
        };
        let mut state = AppState::new();
        state.apply_block(&initial);
        state.excluded.insert("git:diff".into());

        // Simula recoleta pós-exclusão em que `git:diff` foi descartado antes de `fit_budget`
        // e liberou orçamento para `file:README.md`.
        let refreshed = ContextBlock {
            items: vec![
                Item::new("file:src/lib.rs", "file", "src/lib.rs", "l".repeat(200)),
                Item::new("file:README.md", "file", "README.md", "r".repeat(600)),
                Item::new("extra:AGENTS.md", "file", "AGENTS.md", "a".repeat(400)),
            ],
            ..Default::default()
        };
        state.apply_block(&refreshed);

        let ids: Vec<&str> = state.context.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids[0], "extra:AGENTS.md");
        assert!(ids.contains(&"git:diff"));
        assert!(ids.contains(&"file:src/lib.rs"));
        assert!(ids.contains(&"file:README.md"));
        assert_eq!(state.active_context_count(), 3);
        assert_eq!(state.context_chars(), 1200);

        // Limpar exclusões (como ao trocar de projeto) remove linhas antigas na próxima coleta.
        state.excluded.clear();
        state.apply_block(&refreshed);
        assert!(!state.context.iter().any(|c| c.id == "git:diff"));
    }

    #[test]
    fn apply_block_retains_redacted_content_and_packed_preview_matches_sent_xml() {
        use promptlens_core::context::secrets::RedactionEntry;
        use promptlens_core::context::{Item, format_project_context};

        let config_item = Item::new(
            "file:src/auth/config.rs",
            "file",
            "src/auth/config.rs",
            "pub const KEY: &str = \"[REDACTED_OPENAI_API_KEY]\";\n".into(),
        )
        .with_redactions(
            1,
            vec![RedactionEntry {
                label: "OPENAI_API_KEY".into(),
                placeholder: "[REDACTED_OPENAI_API_KEY]".into(),
                count: 1,
            }],
        );
        let diff_item = Item::new(
            "git:diff",
            "git",
            "git diff",
            "+ let token = \"[REDACTED_GITHUB_TOKEN]\";\n".into(),
        )
        .with_redactions(
            1,
            vec![RedactionEntry {
                label: "GITHUB_TOKEN".into(),
                placeholder: "[REDACTED_GITHUB_TOKEN]".into(),
                count: 1,
            }],
        );
        let block = ContextBlock {
            items: vec![config_item.clone(), diff_item.clone()],
            ..Default::default()
        };

        let mut state = AppState::new();
        state.apply_block(&block);

        assert_eq!(state.context.len(), 2);
        assert_eq!(state.context[0].content, config_item.content);
        assert_eq!(state.context[1].content, diff_item.content);
        assert_eq!(
            state.packed_context_preview(),
            format_project_context(&[config_item.clone(), diff_item.clone()])
        );
        assert_eq!(state.active_context_secrets(), 2);
        assert_eq!(state.active_context_redactions().len(), 2);

        // Excluir `git:diff` deve omiti-lo tanto do XML empacotado quanto do resumo de segredos.
        state.excluded.insert("git:diff".into());
        assert_eq!(
            state.packed_context_preview(),
            format_project_context(&[config_item])
        );
        assert!(!state.packed_context_preview().contains("git diff"));
        assert_eq!(state.active_context_secrets(), 1);

        let redactions = state.active_context_redactions();
        assert_eq!(redactions.len(), 1);
        assert_eq!(
            redactions[0].source,
            RedactionSource::Context("src/auth/config.rs".into())
        );
        assert_eq!(redactions[0].entries.len(), 1);
        assert_eq!(
            redactions[0].entries[0].placeholder,
            "[REDACTED_OPENAI_API_KEY]"
        );
    }

    #[test]
    fn refine_pushes_undo_preserves_original_and_restores_on_error_or_cancel() {
        use promptlens_core::error::{ErrorCode, LlmError};
        use promptlens_core::pipeline::EnhanceError;

        let ok_outcome = |text: &str| RunOutcome {
            result: Ok(EnhanceOutput {
                text: text.into(),
                truncated: false,
                profile_id: Some("p1".into()),
                model: Some("sonnet".into()),
                bypassed: false,
                attempts: Vec::new(),
                ms: 90,
            }),
            labels: HashMap::from([("p1".into(), "Claude".into())]),
            prompt_secrets: 0,
            sent_prompt: "fix login timeout".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };

        let mut state = AppState::new();
        // Initial enhancement produces v1.
        let (gen1, _) = state.begin_enhance_state("fix login timeout".into());
        state.phase = Phase::Calling;
        assert!(
            state
                .apply_enhance_outcome(
                    gen1,
                    &ok_outcome("v1 enhanced"),
                    &ContextBlock::default(),
                    "fix login timeout".into(),
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_some()
        );
        assert_eq!(state.result.as_ref().unwrap().text, "v1 enhanced");
        assert_eq!(state.result.as_ref().unwrap().original, "fix login timeout");
        assert_eq!(state.undo.len(), 1);

        // First refinement pushes v1 onto undo and preserves original.
        let (gen2, original2, prior2, instr2, _) =
            state.begin_refine_state("make it shorter".into()).unwrap();
        assert_eq!(original2, "fix login timeout");
        assert_eq!(prior2, "v1 enhanced");
        assert_eq!(instr2, "make it shorter");
        assert!(state.result.is_none());
        assert_eq!(state.undo.len(), 2);
        assert_eq!(
            state.undo.back().unwrap().result.as_ref().unwrap().text,
            "v1 enhanced"
        );

        state.phase = Phase::Calling;
        assert!(
            state
                .apply_enhance_outcome(
                    gen2,
                    &ok_outcome("v2 shorter"),
                    &ContextBlock::default(),
                    original2,
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_some()
        );
        assert_eq!(state.result.as_ref().unwrap().text, "v2 shorter");
        assert_eq!(state.result.as_ref().unwrap().original, "fix login timeout");

        // Failed refinement restores v2 and pops undo.
        let (gen3, original3, _, _, _) = state.begin_refine_state("add tests".into()).unwrap();
        assert_eq!(state.undo.len(), 3);
        let err_outcome = RunOutcome {
            result: Err(EnhanceError {
                error: LlmError::new(ErrorCode::ActionFailed, "error.network"),
                attempts: Vec::new(),
            }),
            labels: HashMap::new(),
            prompt_secrets: 0,
            sent_prompt: original3.clone(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };
        state.phase = Phase::Calling;
        assert!(
            state
                .apply_enhance_outcome(
                    gen3,
                    &err_outcome,
                    &ContextBlock::default(),
                    original3,
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_none()
        );
        assert!(matches!(state.phase, Phase::Failed { .. }));
        assert_eq!(state.result.as_ref().unwrap().text, "v2 shorter");
        assert_eq!(state.undo.len(), 2);

        // Cancelled refinement restores v2 and pops undo.
        let _ = state
            .begin_refine_state("use bullet points".into())
            .unwrap();
        assert_eq!(state.undo.len(), 3);
        state.begin_cancel_enhance();
        assert_eq!(state.phase, Phase::Cancelled);
        assert_eq!(state.result.as_ref().unwrap().text, "v2 shorter");
        assert_eq!(state.undo.len(), 2);

        // Sequential undo restores v1, then None (idle).
        assert_eq!(state.undo_state().as_deref(), Some("fix login timeout"));
        assert_eq!(state.phase, Phase::Done);
        assert_eq!(state.result.as_ref().unwrap().text, "v1 enhanced");
        assert_eq!(state.undo_state().as_deref(), Some("fix login timeout"));
        assert_eq!(state.phase, Phase::Idle);
        assert!(state.result.is_none());
    }

    #[test]
    fn cached_preview_reused_for_refinement_when_root_and_level_match() {
        let mut state = AppState::new();
        state.level = Level::Deep;
        let root = std::path::PathBuf::from("C:/Work/Demo");
        let cached = ContextBlock {
            level: Some(Level::Deep),
            root: Some(root.display().to_string()),
            ..Default::default()
        };
        state.preview = Some(("different composer text".into(), cached));

        // Normal enhance requires matching prompt text.
        assert!(
            state
                .cached_preview_for("original prompt", Some(&root), false)
                .is_none()
        );
        // Refinement reuses the cached block when root and level match.
        assert!(
            state
                .cached_preview_for("original prompt", Some(&root), true)
                .is_some()
        );
        // Changing level invalidates the cache for refinement.
        state.level = Level::Standard;
        assert!(
            state
                .cached_preview_for("original prompt", Some(&root), true)
                .is_none()
        );
        // Changing root invalidates the cache for refinement.
        state.level = Level::Deep;
        let other_root = std::path::PathBuf::from("C:/Work/Other");
        assert!(
            state
                .cached_preview_for("original prompt", Some(&other_root), true)
                .is_none()
        );
        // Continuation with prior_result (and no refinement instruction) reuses the cache.
        assert!(should_reuse_cached_preview(
            Some("partial draft"),
            None,
            true
        ));
        assert!(!should_reuse_cached_preview(None, None, false));
        assert!(!should_reuse_cached_preview(
            Some("partial draft"),
            None,
            false
        ));
        assert!(
            state
                .cached_preview_for(
                    "original prompt",
                    Some(&root),
                    should_reuse_cached_preview(Some("partial draft"), None, true),
                )
                .is_some()
        );
    }

    #[test]
    fn apply_enhance_outcome_preserves_error_class_and_failed_profile() {
        use promptlens_core::error::{ErrorCode, LlmError};
        use promptlens_core::pipeline::EnhanceError;

        let mut state = AppState::new();
        state.enhance_gen = 1;
        state.phase = Phase::Calling;

        let auth_outcome = RunOutcome {
            result: Err(EnhanceError {
                error: LlmError::new(ErrorCode::ActionFailed, "error.http_unauthorized")
                    .with_status(401),
                attempts: vec![Attempt {
                    profile_id: "anthropic-1".into(),
                    ok: false,
                    error: Some("401 unauthorized".into()),
                    error_key: Some("error.http_unauthorized".into()),
                    detail: None,
                    status: Some(401),
                    retry_after_secs: None,
                    class: Some(ErrorClass::Auth),
                    ms: 95,
                }],
            }),
            labels: HashMap::from([("anthropic-1".into(), "Anthropic".into())]),
            prompt_secrets: 0,
            sent_prompt: "fix bug".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };

        assert!(
            state
                .apply_enhance_outcome(
                    1,
                    &auth_outcome,
                    &ContextBlock::default(),
                    "fix bug".into(),
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_none()
        );
        assert!(matches!(
            &state.phase,
            Phase::Failed {
                primary_class: Some(ErrorClass::Auth),
                failed_profile_id: Some(id),
                ..
            } if id == "anthropic-1"
        ));

        state.enhance_gen = 2;
        state.phase = Phase::Calling;
        let timeout_outcome = RunOutcome {
            result: Err(EnhanceError {
                error: LlmError::new(ErrorCode::Timeout, "error.model_timeout"),
                attempts: vec![Attempt {
                    profile_id: "ollama-local".into(),
                    ok: false,
                    error: Some("timeout".into()),
                    error_key: Some("error.model_timeout".into()),
                    detail: None,
                    status: None,
                    retry_after_secs: None,
                    class: Some(ErrorClass::Timeout),
                    ms: 60_000,
                }],
            }),
            labels: HashMap::from([("ollama-local".into(), "Ollama".into())]),
            prompt_secrets: 0,
            sent_prompt: "fix bug".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };
        assert!(
            state
                .apply_enhance_outcome(
                    2,
                    &timeout_outcome,
                    &ContextBlock::default(),
                    "fix bug".into(),
                    QuickSel::Auto,
                    Lang::En,
                )
                .is_none()
        );
        assert!(matches!(
            &state.phase,
            Phase::Failed {
                primary_class: Some(ErrorClass::Timeout),
                failed_profile_id: Some(id),
                ..
            } if id == "ollama-local"
        ));
    }

    #[test]
    fn build_enhanced_records_sequential_fallback_hops() {
        let state = AppState::new();
        let out = EnhanceOutput {
            text: "Structured prompt".into(),
            truncated: false,
            profile_id: Some("p-c".into()),
            model: Some("gemini-2.5-pro".into()),
            bypassed: false,
            attempts: vec![
                Attempt {
                    profile_id: "p-a".into(),
                    ok: false,
                    error: Some("timeout".into()),
                    error_key: Some("error.model_timeout".into()),
                    detail: None,
                    status: None,
                    retry_after_secs: None,
                    class: Some(ErrorClass::Timeout),
                    ms: 60_000,
                },
                Attempt {
                    profile_id: "p-b".into(),
                    ok: false,
                    error: Some("429".into()),
                    error_key: Some("error.http_rate_limited".into()),
                    detail: None,
                    status: Some(429),
                    retry_after_secs: None,
                    class: Some(ErrorClass::RateLimited),
                    ms: 140,
                },
                Attempt {
                    profile_id: "p-c".into(),
                    ok: true,
                    error: None,
                    error_key: None,
                    detail: None,
                    status: Some(200),
                    retry_after_secs: None,
                    class: None,
                    ms: 1_200,
                },
            ],
            ms: 1_200,
        };
        let outcome = RunOutcome {
            result: Ok(out.clone()),
            labels: HashMap::from([
                ("p-a".into(), "Claude Code".into()),
                ("p-b".into(), "OpenAI GPT-4o".into()),
                ("p-c".into(), "Gemini 2.5 Pro".into()),
            ]),
            prompt_secrets: 0,
            sent_prompt: "orig".into(),
            redactions: Vec::new(),
            redacted_files: Vec::new(),
            telemetry: None,
            dropped_attachments: Vec::new(),
        };

        let enhanced = state.build_enhanced(
            &out,
            &ContextBlock::default(),
            &outcome,
            "orig".into(),
            QuickSel::Auto,
            Lang::En,
        );
        let (lines, winner) = enhanced.fell_back.expect("fallback chain");
        assert_eq!(winner, "Gemini 2.5 Pro");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].profile_id, "p-a");
        assert_eq!(lines[0].from, "Claude Code");
        assert_eq!(lines[0].next_target, "OpenAI GPT-4o");
        assert_eq!(lines[1].profile_id, "p-b");
        assert_eq!(lines[1].from, "OpenAI GPT-4o");
        assert_eq!(lines[1].next_target, "Gemini 2.5 Pro");
    }

    #[test]
    fn timeout_clamping_and_continuation_state_preserve_inputs_and_stream_seed() {
        assert_eq!(clamp_timeout_seconds(0), MIN_TIMEOUT_SECONDS);
        assert_eq!(clamp_timeout_seconds(60), 60);
        assert_eq!(clamp_timeout_seconds(9999), MAX_TIMEOUT_SECONDS);

        let mut state = AppState::new();
        let mut partial = sample_enhanced("## Goal\nFix login timeout", "/tdd fix login timeout");
        partial.truncated = true;
        partial.profile_id = Some("p1".into());
        partial.model = "Claude".into();
        state.result = Some(partial.clone());
        state.phase = Phase::Done;

        let (generation, original, prior, profile_id, _cancel) =
            state.begin_continue_state().expect("continuation starts");
        assert_eq!(original, "/tdd fix login timeout");
        assert_eq!(prior, "## Goal\nFix login timeout");
        assert_eq!(profile_id.as_deref(), Some("p1"));
        assert_eq!(state.undo.len(), 1);
        assert_eq!(state.undo[0].result.as_ref(), Some(&partial));
        assert_eq!(
            state.stream.as_ref().unwrap().text,
            "## Goal\nFix login timeout"
        );

        // Transition to Calling and receive Started + Delta without flashing blank.
        state.phase = Phase::Calling;
        assert!(state.apply_stream_events(
            generation,
            &[
                StreamEvent::Started {
                    profile_id: "p1".into(),
                    model: "sonnet".into(),
                },
                StreamEvent::Delta("timeout when token expires.".into()),
            ]
        ));
        assert_eq!(
            state.stream.as_ref().unwrap().text,
            "## Goal\nFix login timeout when token expires."
        );

        // Fallback Reset preserves the partial draft instead of clearing to blank.
        assert!(state.apply_stream_events(
            generation,
            &[
                StreamEvent::Reset,
                StreamEvent::Started {
                    profile_id: "p2".into(),
                    model: "gpt-4.1".into(),
                },
                StreamEvent::Delta(" and add unit tests.".into()),
            ]
        ));
        assert_eq!(
            state.stream.as_ref().unwrap().text,
            "## Goal\nFix login timeout and add unit tests."
        );

        // Cancelling restores the partial draft from undo and clears stream state.
        state.begin_cancel_enhance();
        assert!(state.stream.is_none());
        assert!(state.stream_continuation.is_none());
        assert_eq!(state.result, Some(partial));
    }

    #[test]
    fn clear_paste_recovery_resets_banner_and_retry_flag() {
        let mut state = AppState::new();
        assert!(!state.clear_paste_recovery());

        state.paste_recovery = Some(PasteFailureReason::FocusTimeout);
        state.paste_manual_retry_only = true;
        assert!(state.clear_paste_recovery());
        assert!(state.paste_recovery.is_none());
        assert!(!state.paste_manual_retry_only);
        assert!(!state.clear_paste_recovery());
    }
    #[test]
    fn remove_profile_cleans_up_active_probe_conn_and_override() {
        let mut state = AppState::new();
        let deleted_token = CancellationToken::new();
        let other_token = CancellationToken::new();
        state
            .profile_test_cancels
            .insert("p-del".into(), (1, deleted_token.clone()));
        state
            .profile_test_cancels
            .insert("p-keep".into(), (2, other_token.clone()));
        state.conn.insert("p-del".into(), Conn::Testing);
        state.conn.insert("p-keep".into(), Conn::Ok(42));
        state.active_profile_override = Some("p-del".into());

        state.cleanup_removed_profile_state("p-del");

        assert!(deleted_token.is_cancelled());
        assert!(!state.profile_test_cancels.contains_key("p-del"));
        assert!(!state.conn.contains_key("p-del"));
        assert!(state.active_profile_override.is_none());

        // Unrelated profile state remains untouched.
        assert!(!other_token.is_cancelled());
        assert!(state.profile_test_cancels.contains_key("p-keep"));
        assert_eq!(state.conn.get("p-keep"), Some(&Conn::Ok(42)));

        // Deleting a non-matching profile preserves active_profile_override.
        state.active_profile_override = Some("p-keep".into());
        state.cleanup_removed_profile_state("p-other");
        assert_eq!(state.active_profile_override.as_deref(), Some("p-keep"));
    }

    #[test]
    fn provider_setup_guard_fires_when_loaded_without_providers_and_skips_missing_backend() {
        let (dir, storage) = make_test_storage("setup-guard");
        let backend = Backend::new_for_test(storage);
        let setup_events = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let setup_events_check = setup_events.clone();

        run_headless_gpui_test(move |cx| async move {
            let entity = cx.update(|cx| {
                cx.new(|_| {
                    let mut state = AppState::new();
                    state.loaded = true;
                    state.backend = None;
                    state.phase = Phase::Done;
                    state.result = Some(Enhanced {
                        text: "partial".into(),
                        original: "fix parser".into(),
                        model: "sonnet".into(),
                        profile_id: Some("cc".into()),
                        ms: 100,
                        bypassed: false,
                        truncated: true,
                        quick: QuickSel::Auto,
                        fell_back: None,
                        secrets: 0,
                        masked_labels: vec![],
                        redactions: vec![],
                        notes: vec![],
                        redacted_files: vec![],
                        dropped_attachments: vec![],
                    });
                    state
                })
            });

            let events = setup_events.clone();
            let _sub = cx.update(|cx| {
                cx.subscribe(&entity, move |_, event: &StateEvent, _| {
                    if matches!(event, StateEvent::OpenProviderSetup) {
                        events.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                })
            });

            // Storage open failed (`backend == None`, `loaded == true`): must show loading notice,
            // never open provider setup.
            cx.update(|cx| {
                entity.update(cx, |s, cx| {
                    assert!(!s.needs_provider_setup());
                    s.enhance("fix parser".into(), cx);
                    assert_eq!(s.notice.as_deref(), Some(tx(s.lang, "ui.loading")));
                    s.refine("make it shorter".into(), cx);
                    assert_eq!(s.notice.as_deref(), Some(tx(s.lang, "ui.loading")));
                });
            });
            assert_eq!(setup_events.load(std::sync::atomic::Ordering::SeqCst), 0);

            // Loaded with a backend and no configured providers: every prompt action fires setup.
            cx.update(|cx| {
                entity.update(cx, |s, cx| {
                    s.backend = Some(backend.clone());
                    assert!(s.needs_provider_setup());
                    s.enhance("fix parser".into(), cx);
                    s.enhance_with_profile("fix parser".into(), "missing".into(), cx);
                    s.continue_truncated(cx);
                    s.refine("make it shorter".into(), cx);
                    assert_eq!(
                        s.notice.as_deref(),
                        Some(tx(s.lang, "ui.setup_required_notice"))
                    );
                    assert_eq!(s.phase, Phase::Done);
                });
            });
        });

        assert_eq!(
            setup_events_check.load(std::sync::atomic::Ordering::SeqCst),
            4
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn continuation_reuses_cached_preview_for_original_prompt() {
        let mut state = AppState::new();
        state.level = Level::Deep;
        let root = std::path::PathBuf::from("C:/Work/Demo");
        state.project = Some(Project {
            key: "c:/work/demo".into(),
            name: "Demo".into(),
            path: root.display().to_string(),
            pinned: false,
            last_used_ms: 0,
        });
        let cached = ContextBlock {
            level: Some(Level::Deep),
            root: Some(root.display().to_string()),
            ..Default::default()
        };
        let original = "fix parser timeout";
        state.preview = Some((original.into(), cached));

        let continuation = build_continuation_prompt(Lang::En, original, "## Goal\nPartial");
        assert_ne!(continuation, original);
        // Using the composite continuation string misses the cache.
        assert!(
            state
                .cached_preview_for(&continuation, Some(&root), false)
                .is_none()
        );
        // `prepare_enhance_context` uses `original_prompt` so continuation hits the cache.
        let (request, preview) = state.prepare_enhance_context(original, false);
        assert_eq!(request.prompt, original);
        assert!(preview.is_some());
    }

    #[test]
    fn cancel_draft_test_cancels_active_token_and_bumps_generation() {
        let mut state = AppState::new();
        let token = CancellationToken::new();
        state.draft_test_cancel = Some(token.clone());
        let before_gen = state.draft_test_gen;

        state.cancel_draft_test();

        assert!(token.is_cancelled());
        assert!(state.draft_test_cancel.is_none());
        assert_eq!(state.draft_test_gen, before_gen.wrapping_add(1));
    }

    #[test]
    fn primary_model_line_is_none_until_provider_is_active() {
        let mut state = AppState::new();
        assert!(state.primary_model_line(Lang::En).is_none());
        assert!(state.primary_model_line(Lang::PtBr).is_none());

        let mut disabled = Profile::from_preset("p1", "anthropic");
        disabled.enabled = false;
        state.profiles.push(disabled);
        assert!(state.primary_model_line(Lang::En).is_none());

        state.profiles[0].enabled = true;
        assert!(state.primary_model_line(Lang::En).is_some());
    }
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
        let _ = self.flush_pending_history_clear();
    }
}

fn filter_preview(block: &mut ContextBlock, excluded: &HashSet<String>) {
    block.items.retain(|item| !excluded.contains(&item.id));
    block.secrets_masked = block.items.iter().map(|item| item.secrets_masked).sum();
}

#[test]
fn preview_matches_selected_payload_after_exclusion() {
    use promptlens_core::context::Item;
    let mut block = ContextBlock {
        items: vec![
            Item::new(
                "git:diff",
                "git",
                "Diff",
                "x".repeat(4000) + "…(diff truncated)",
            )
            .with_redactions(2, Vec::new()),
            Item::new("file:a", "file", "a", "ação".into()),
        ],
        secrets_masked: 2,
        ..Default::default()
    };
    let mut state = AppState::new();
    state.apply_block(&block);
    assert_eq!(state.context[0].note.as_deref(), Some("trimmed"));
    assert_eq!(state.active_context_secrets(), 2);
    state.excluded.insert("git:diff".into());
    assert_eq!(state.active_context_secrets(), 0);
    filter_preview(&mut block, &state.excluded);
    assert_eq!(block.secrets_masked, 0);
    assert_eq!(state.context_chars(), 4);
    assert_eq!(
        state.context_chars(),
        block.items.iter().map(|item| item.chars).sum::<usize>()
    );
    assert!(!block.to_xml().contains("truncated"));
    assert!(block.to_xml().contains("ação"));
}

#[test]
fn active_profile_override_updates_primary_line_and_chain_order() {
    let mut cc = Profile::from_preset("cc", "claude-code");
    cc.model = "sonnet".into();
    let mut cx_prof = Profile::from_preset("cx", "codex");
    cx_prof.model = "o3-mini".into();

    let mut state = AppState::new();
    state.profiles = vec![cc, cx_prof];
    assert_eq!(
        state.primary_model_line(Lang::En).as_deref(),
        Some("Claude Code · sonnet · Auto")
    );
    assert_eq!(state.chain_labels().len(), 2);

    state.active_profile_override = Some("cx".into());
    assert_eq!(
        state.primary_model_line(Lang::En).as_deref(),
        Some("Codex CLI · o3-mini · Auto")
    );
    assert!(state.chain_labels()[0].starts_with("Codex"));
    assert!(state.chain_labels()[1].starts_with("Claude"));
}

#[test]
fn return_to_input_state_hides_result_without_destroying_result_or_undo() {
    let mut state = AppState::new();
    state.result = Some(Enhanced {
        text: "enhanced".into(),
        original: "raw".into(),
        model: "sonnet".into(),
        profile_id: Some("cc".into()),
        ms: 120,
        bypassed: false,
        truncated: false,
        quick: QuickSel::Auto,
        fell_back: None,
        secrets: 0,
        masked_labels: vec![],
        redactions: vec![],
        notes: vec![],
        redacted_files: vec![],
        dropped_attachments: vec![],
    });
    state.push_undo(UndoEntry {
        text: "older".into(),
        result: None,
    });
    state.phase = Phase::Done;
    assert!(state.has_visible_result());

    assert!(state.return_to_input_state());
    assert_eq!(state.phase, Phase::Idle);
    assert!(!state.has_visible_result());
    assert!(state.result.is_some());
    assert_eq!(state.undo.len(), 1);
    assert!(!state.return_to_input_state());
}

#[test]
fn quick_sel_draft_str_round_trips() {
    for quick in [
        QuickSel::Auto,
        QuickSel::Style(Style::Bugfix),
        QuickSel::Style(Style::Refactor),
        QuickSel::Style(Style::Review),
        QuickSel::Structure("spec".into()),
    ] {
        assert_eq!(QuickSel::from_draft_str(&quick.to_draft_str()), quick);
    }
    assert_eq!(QuickSel::from_draft_str("unknown"), QuickSel::Auto);
}

#[test]
fn undo_ring_buffer_evicts_oldest_entries_above_count_cap_across_all_push_sites() {
    let mut state = AppState::new();
    state.result = Some(Enhanced {
        text: "v0".into(),
        original: "orig".into(),
        model: "m".into(),
        profile_id: None,
        ms: 10,
        bypassed: false,
        truncated: false,
        quick: QuickSel::Auto,
        fell_back: None,
        secrets: 0,
        masked_labels: Vec::new(),
        redactions: Vec::new(),
        notes: Vec::new(),
        redacted_files: Vec::new(),
        dropped_attachments: Vec::new(),
    });

    // Push 10 via begin_enhance_state
    for i in 0..10 {
        let _ = state.begin_enhance_state(format!("enhance-{i}"));
        state.result = Some(Enhanced {
            text: format!("after-enhance-{i}"),
            original: "orig".into(),
            model: "m".into(),
            profile_id: None,
            ms: 10,
            bypassed: false,
            truncated: false,
            quick: QuickSel::Auto,
            fell_back: None,
            secrets: 0,
            masked_labels: Vec::new(),
            redactions: Vec::new(),
            notes: Vec::new(),
            redacted_files: Vec::new(),
            dropped_attachments: Vec::new(),
        });
        state.phase = Phase::Done;
    }

    // Push 10 via push_result_undo_and_replace
    for i in 0..10 {
        assert!(state.push_result_undo_and_replace(format!("replace-{i}")));
    }

    // Push 5 via switch_result_version_state (total 25 pushes -> capped at 20)
    for i in 0..5 {
        state.switch_result_version_state(Enhanced {
            text: format!("switch-{i}"),
            original: "orig".into(),
            model: "m".into(),
            profile_id: None,
            ms: 10,
            bypassed: false,
            truncated: false,
            quick: QuickSel::Auto,
            fell_back: None,
            secrets: 0,
            masked_labels: Vec::new(),
            redactions: Vec::new(),
            notes: Vec::new(),
            redacted_files: Vec::new(),
            dropped_attachments: Vec::new(),
        });
    }

    assert_eq!(state.undo.len(), AppState::UNDO_MAX_ENTRIES);
    // Oldest 5 entries (enhance-0..=4) must have been evicted; front is enhance-5.
    assert_eq!(state.undo.front().unwrap().text, "enhance-5");
    // Most recent entry is the result replaced by switch-4 (which was switch-3).
    assert_eq!(
        state.undo.back().unwrap().result.as_ref().unwrap().text,
        "switch-3"
    );
}

#[test]
fn undo_ring_buffer_evicts_oldest_entries_above_byte_cap_and_keeps_inflight_rollback() {
    let mut state = AppState::new();
    let chunk = "x".repeat(600 * 1024); // ~600 KB per entry

    // 4 entries * ~600 KB = ~2.4 MB -> oldest entry evicted to stay within 2 MB.
    for i in 0..4 {
        state.push_undo(UndoEntry {
            text: format!("p-{i}-{chunk}"),
            result: None,
        });
    }
    assert!(
        state.undo_bytes() <= AppState::UNDO_MAX_BYTES,
        "undo bytes {} should stay within 2 MiB budget",
        state.undo_bytes()
    );
    assert!(state.undo.len() <= 3);
    assert!(state.undo.back().unwrap().text.starts_with("p-3-"));

    // Even when a single active result exceeds the byte budget, begin_enhance_state keeps
    // the single in-flight rollback snapshot intact so cancel/failure restores it cleanly.
    let huge_text = "y".repeat(AppState::UNDO_MAX_BYTES + 1024);
    state.result = Some(Enhanced {
        text: huge_text.clone(),
        original: "huge-orig".into(),
        model: "m".into(),
        profile_id: None,
        ms: 10,
        bypassed: false,
        truncated: false,
        quick: QuickSel::Auto,
        fell_back: None,
        secrets: 0,
        masked_labels: Vec::new(),
        redactions: Vec::new(),
        notes: Vec::new(),
        redacted_files: Vec::new(),
        dropped_attachments: Vec::new(),
    });
    let _ = state.begin_enhance_state("huge-orig".into());
    assert_eq!(state.undo.len(), 1);
    assert!(state.result.is_none());

    state.begin_cancel_enhance();
    assert_eq!(state.phase, Phase::Cancelled);
    assert_eq!(state.result.as_ref().unwrap().text, huge_text);
    assert!(state.undo.is_empty());
}

#[test]
fn select_project_clears_undo_buffer() {
    let mut state = AppState::new();
    state.push_undo(UndoEntry {
        text: "before-switch".into(),
        result: None,
    });
    assert_eq!(state.undo.len(), 1);

    state.apply_select_project_state(Some(Project {
        key: "proj-a".into(),
        path: "C:/Work/ProjA".into(),
        name: "ProjA".into(),
        pinned: false,
        last_used_ms: 1,
    }));
    assert!(
        state.undo.is_empty(),
        "switching projects must clear AppState::undo"
    );
}

#[test]
fn move_rule_swaps_across_interleaved_project_scopes_and_respects_boundaries() {
    let mut state = AppState::new();
    state.project = Some(Project {
        key: "c:/work/alpha".into(),
        name: "alpha".into(),
        path: "C:/Work/alpha".into(),
        pinned: false,
        last_used_ms: 0,
    });
    state.rules = vec![
        Rule {
            id: "g1".into(),
            text: "global one".into(),
            scope: String::new(),
            enabled: true,
        },
        Rule {
            id: "b1".into(),
            text: "beta only".into(),
            scope: project_scope("c:/work/beta"),
            enabled: true,
        },
        Rule {
            id: "a1".into(),
            text: "alpha one".into(),
            scope: project_scope("c:/work/alpha"),
            enabled: true,
        },
        Rule {
            id: "b2".into(),
            text: "beta two".into(),
            scope: project_scope("c:/work/beta"),
            enabled: true,
        },
        Rule {
            id: "a2".into(),
            text: "alpha two".into(),
            scope: project_scope("c:/work/alpha"),
            enabled: true,
        },
    ];

    // Boundary no-ops and invisible/unknown rule ids.
    assert!(!state.move_rule_in_scope("g1", -1));
    assert!(!state.move_rule_in_scope("a2", 1));
    assert!(!state.move_rule_in_scope("a1", 0));
    assert!(!state.move_rule_in_scope("b1", -1));
    assert!(!state.move_rule_in_scope("missing", 1));

    // Moving a1 up swaps with g1 across hidden b1.
    assert!(state.move_rule_in_scope("a1", -1));
    let ids: Vec<&str> = state.rules.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a1", "b1", "g1", "b2", "a2"]);

    // Moving g1 down swaps with a2 across hidden b2.
    assert!(state.move_rule_in_scope("g1", 1));
    let ids: Vec<&str> = state.rules.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a1", "b1", "a2", "b2", "g1"]);

    // With no active project, only global rules are visible and movable.
    state.project = None;
    state.rules.push(Rule {
        id: "g2".into(),
        text: "global two".into(),
        scope: String::new(),
        enabled: true,
    });
    assert!(!state.move_rule_in_scope("a1", 1));
    assert!(state.move_rule_in_scope("g2", -1));
    let global_ids: Vec<&str> = state
        .rules
        .iter()
        .filter(|r| r.scope.is_empty())
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(global_ids, ["g2", "g1"]);
}

#[test]
fn model_catalog_cache_normalizes_base_url_and_reuses_full_list() {
    assert_eq!(
        model_catalog_cache_key("openai", ""),
        model_catalog_cache_key("openai", "  HTTPS://API.OPENAI.COM/v1/  ")
    );
    assert_eq!(
        model_catalog_cache_key("custom", "http://127.0.0.1:11434/v1///"),
        (
            "custom".to_string(),
            "http://127.0.0.1:11434/v1".to_string()
        )
    );

    let mut state = AppState::new();
    let models: Vec<ModelInfo> = (1..=25)
        .map(|i| ModelInfo {
            id: format!("gpt-4.{i}"),
            name: format!("GPT 4.{i}"),
        })
        .collect();
    state.cache_models("openai", "https://api.openai.com/v1/", models.clone());

    assert_eq!(state.cached_models("openai", ""), models);
    assert_eq!(
        state.cached_models("openai", "https://api.openai.com/v1"),
        models
    );
    assert!(state.cached_models("openrouter", "").is_empty());
}

#[test]
fn effective_ab_models_picks_two_distinct_profiles() {
    let mut state = AppState::new();
    let mut profiles = promptlens_core::presets::env_profiles(0, true, |_| Some("k".into()));
    assert!(profiles.len() >= 2);
    profiles[0].id = "model-a".into();
    profiles[0].label = "Model A".into();
    profiles[1].id = "model-b".into();
    profiles[1].label = "Model B".into();
    state.profiles = profiles.into_iter().take(2).collect();

    let (a, b) = state.effective_ab_models();
    assert_eq!(a.as_deref(), Some("model-a"));
    assert_eq!(b.as_deref(), Some("model-b"));
}

#[test]
fn ab_compare_slots_have_independent_cancellation_tokens() {
    let token_a = CancellationToken::new();
    let token_b = CancellationToken::new();
    let mut ab = AbCompareState {
        generation: 1,
        original_prompt: "Original".into(),
        sent_prompt: "Original".into(),
        gather_cancel: CancellationToken::new(),
        slot_a: AbSlot {
            slot: AbSlotId::A,
            profile_id: "a".into(),
            label: "Model A".into(),
            phase: AbSlotPhase::Gathering,
            cancel: token_a.clone(),
        },
        slot_b: AbSlot {
            slot: AbSlotId::B,
            profile_id: "b".into(),
            label: "Model B".into(),
            phase: AbSlotPhase::Gathering,
            cancel: token_b.clone(),
        },
        adopted: None,
        secrets: 1,
        masked_labels: vec!["API key".into()],
        redactions: vec![],
        dropped_attachments: vec![],
    };
    assert!(ab.is_busy());
    ab.slot_mut(AbSlotId::A).cancel.cancel();
    ab.slot_mut(AbSlotId::A).phase = AbSlotPhase::Cancelled;
    assert!(token_a.is_cancelled());
    assert!(!token_b.is_cancelled());
    assert!(ab.slot(AbSlotId::B).phase.busy());
    assert!(ab.is_busy());
}

#[test]
fn effective_eval_structures_picks_two_built_ins_and_evaluates_offline() {
    let state = AppState::new();
    let (a, b) = state.effective_eval_structures();
    let a = a.expect("expected first built-in structure");
    let b = b.expect("expected second built-in structure");
    assert_ne!(a.id, b.id);
    let (rep_a, rep_b) = promptlens_core::eval_structure::compare_structures(&a, &b);
    assert_eq!(
        rep_a.cases.len(),
        promptlens_core::eval_structure::SYNTHETIC_CASES.len()
    );
    assert_eq!(
        rep_b.cases.len(),
        promptlens_core::eval_structure::SYNTHETIC_CASES.len()
    );
    assert!(rep_a.passed());
    assert!(rep_b.passed());
}
