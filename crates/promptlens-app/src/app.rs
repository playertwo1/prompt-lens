//! View raiz do PromptLens: uma janela, um `AppState`, dois layouts (flutuante e completo).
//!
//! Alternar o modo só redimensiona a janela e troca a função de desenho: o composer, os anexos,
//! o contexto marcado, o desfazer e o resultado vivem em `AppState`/`Inputs` e não são recriados.

use crate::i18n::{L, Lang, trx, tx};
use crate::markdown::{self, IncrementalMarkdown, ParsedMarkdown};
use crate::prefs::MiniCorner;
use crate::state::{
    AppState, CompareBase, Enhanced, Mode, PasteFailureReason, Phase, QuickSel, RulesTab,
    StateEvent, Tab, UndoEntry,
};
use crate::theme::{
    self, FLOATING_MAX_HEIGHT, FLOATING_SIZE, Fonts, MINI_PEEK_SIZE, MINI_SIZE, Palette,
    WORKBENCH_MIN_SIZE, WORKBENCH_SIZE,
};
use crate::views::improve::comparison::{self, DiffResult};
use crate::widgets::Ui;
use crate::windows::{floating, mini, workbench};
use gpui::{
    AnyElement, App, AppContext, ClipboardEntry, ClipboardItem, Context, Entity, ExternalPaths,
    FocusHandle, Focusable, IntoElement, KeyBinding, KeyDownEvent, ListAlignment, ListState,
    ParentElement, PathPromptOptions, Pixels, Point, Render, ScrollHandle, SharedString, Size,
    Styled, Subscription, Task, Window, actions, div, point, prelude::*, px, size,
};
use gpui_component::input::{Input, InputEvent, InputState, TextareaState};
use promptlens_core::attachments::{RedactedFileGuard, SavedAttachment};
use promptlens_core::cli_runner::CliKind;
use promptlens_core::context::Level;
use promptlens_core::quick::{QuickScopeFilter, match_inline_triggers};
use promptlens_core::storage::{
    Project, SecretGuardTarget, SessionDraft, Storage, StorageError, clear_session_draft,
    load_session_draft, save_session_draft,
};
use promptlens_platform::geometry::point_in_rect;
use promptlens_platform::terminal::{LaunchRequest, LaunchTarget};
use promptlens_platform::traits::{
    HotkeyError, HotkeyParseError, HotkeySpec, Notifier as _, PasteError, PasteMode,
    TerminalLauncher as _,
};
use promptlens_platform::windows::{
    ClipboardSnapshot, SnapshotCapture, TrayLabels, WindowsNotifier, WindowsPasteBack,
    WindowsTerminalLauncher, activate_editor, active_monitor, capture_clipboard_snapshot,
    center_window, clipboard_sequence_number, copy_to_clipboard, cursor_pos,
    logical_to_physical_size, paste_keys_released, position_window_corner,
    restore_clipboard_snapshot_if_unchanged, set_window_min_size, should_restore_clipboard,
    trim_working_set, window_rect,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Registro persistente de `FocusHandle`s indexados por chave estável entre re-renders.
///
/// Reutiliza o mesmo `FocusHandle` para cada chave enquanto o elemento estiver montado e
/// descarta chaves obsoletas ao final de cada frame (`prune`) para manter o uso de memória limitado.
///
/// Mantém uma janela de carência de 1 frame (`last_seen >= frame - 1`) para que listas
/// virtualizadas (`gpui::list`, cujos itens são construídos durante layout/prepaint depois de
/// `PromptLens::render`) e foco disparado por navegação de teclado sobrevivam ao `prune()` do
/// próximo frame, sem acumular handles de linhas fora da viewport.
#[derive(Clone, Default)]
pub struct FocusRegistry {
    inner: Rc<RefCell<FocusRegistryInner<FocusHandle>>>,
}

struct FocusRegistryInner<H> {
    frame: u64,
    handles: HashMap<String, (H, u64)>,
}

impl<H> Default for FocusRegistryInner<H> {
    fn default() -> Self {
        Self {
            frame: 0,
            handles: HashMap::new(),
        }
    }
}

impl<H: Clone> FocusRegistryInner<H> {
    fn begin_frame(&mut self) {
        self.frame = self.frame.saturating_add(1);
    }

    fn get_or_insert_with(&mut self, key: String, make: impl FnOnce() -> H) -> H {
        let frame = self.frame;
        let entry = self.handles.entry(key).or_insert_with(|| (make(), frame));
        entry.1 = frame;
        entry.0.clone()
    }

    #[cfg(test)]
    fn lookup(&self, key: &str) -> Option<H> {
        self.handles.get(key).map(|(handle, _)| handle.clone())
    }

    fn prune(&mut self) {
        let min_frame = self.frame.saturating_sub(1);
        self.handles
            .retain(|_, (_, last_seen)| *last_seen >= min_frame);
    }
}

impl FocusRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inicia um frame de renderização, avançando o contador de frame.
    pub fn begin_frame(&self) {
        self.inner.borrow_mut().begin_frame();
    }

    /// Obtém ou aloca um `FocusHandle` com `tab_stop(true)` para `key`.
    pub fn get(&self, key: impl Into<String>, cx: &App) -> FocusHandle {
        self.inner
            .borrow_mut()
            .get_or_insert_with(key.into(), || cx.focus_handle().tab_stop(true))
    }

    /// Obtém ou aloca um `FocusHandle` com `tab_stop(false)` (contêineres de modal/overlay).
    pub fn get_non_tab(&self, key: impl Into<String>, cx: &App) -> FocusHandle {
        self.inner
            .borrow_mut()
            .get_or_insert_with(key.into(), || cx.focus_handle().tab_stop(false))
    }

    /// Remove chaves dinâmicas que não foram renderizadas no frame atual nem no prepaint anterior.
    pub fn prune(&self) {
        self.inner.borrow_mut().prune();
    }
}

actions!(
    promptlens,
    [
        CloseToTray,
        PasteToPrevious,
        ToggleSkills,
        ToggleProjects,
        ToggleQuickPrompts,
        ToggleLevel,
        ToggleStyles,
        AddFolder,
        OpenTerminal,
        ToggleMode,
        RetryEnhance,
        SwitchModel
    ]
);

// Slots fixos 1–8 do Quick Prompts (`Ctrl+1..8` e `Ctrl+Shift+1..8` para Append).
actions!(
    promptlens_quick,
    [
        Slot1,
        Slot2,
        Slot3,
        Slot4,
        Slot5,
        Slot6,
        Slot7,
        Slot8,
        SlotAppend1,
        SlotAppend2,
        SlotAppend3,
        SlotAppend4,
        SlotAppend5,
        SlotAppend6,
        SlotAppend7,
        SlotAppend8
    ]
);

// Abas do Workbench (`Alt+1..6`), sem conflito com `Ctrl+1..8`.
actions!(promptlens_tabs, [Tab1, Tab2, Tab3, Tab4, Tab5, Tab6]);

pub fn mode_size(mode: Mode) -> Size<Pixels> {
    let (w, h) = match mode {
        Mode::Floating => FLOATING_SIZE,
        Mode::Workbench => WORKBENCH_SIZE,
        Mode::Mini => MINI_SIZE,
    };
    size(px(w), px(h))
}

/// Piso de redimensionamento em pixels lógicos; `(0, 0)` = sem piso (a aba do Mini tem 44×36).
fn mode_min_size(mode: Mode) -> (f32, f32) {
    match mode {
        Mode::Floating => FLOATING_SIZE,
        Mode::Workbench => WORKBENCH_MIN_SIZE,
        Mode::Mini => (0.0, 0.0),
    }
}

/// Aplica o piso do modo atual. A mesma janela troca de modo, e o `window_min_size` do GPUI só
/// vale na criação.
fn apply_min_size(mode: Mode, window: &Window) {
    let (w, h) = mode_min_size(mode);
    if let Some(hwnd) = hwnd_of(window)
        && let Err(error) = set_window_min_size(hwnd, w as u16, h as u16)
    {
        eprintln!("PromptLens: {error}");
    }
}

/// Altura alvo do Modo Flutuante (460–560 px) conforme os blocos visíveis no momento e as
/// linhas do composer (que cresce sozinho de 3 a 6).
pub fn floating_height(s: &AppState, composer_lines: usize) -> f32 {
    if s.has_visible_result() || s.phase.busy() || matches!(s.phase, Phase::Failed { .. }) {
        return FLOATING_MAX_HEIGHT;
    }
    let mut h = FLOATING_SIZE.1;
    h += composer_lines.saturating_sub(3).min(3) as f32 * 20.0;
    // Cartão de configuração no lugar dos chips de contexto.
    if s.loaded && s.primary_model_line(s.lang).is_none() {
        h += 68.0;
    }
    let has_slots =
        promptlens_core::quick::resolve_slots(&s.quick_lib.prompts, s.project_key().as_deref())
            .iter()
            .any(|slot| slot.is_some());
    if has_slots {
        h += 36.0;
    }
    if !s.attachments.is_empty() {
        h += 30.0;
    }
    if s.paste_recovery.is_some() {
        h += 52.0;
    }
    if s.context.len() > 3 {
        h += 28.0;
    }
    h.clamp(FLOATING_SIZE.1, FLOATING_MAX_HEIGHT)
}

pub fn bind_keys(cx: &mut App) {
    let both = ["PromptLens", "PromptLens > Input"];
    for ctx in both {
        cx.bind_keys([
            KeyBinding::new("escape", CloseToTray, Some(ctx)),
            KeyBinding::new("ctrl-enter", PasteToPrevious, Some(ctx)),
            KeyBinding::new("ctrl-/", ToggleSkills, Some(ctx)),
            KeyBinding::new("ctrl-o", AddFolder, Some(ctx)),
            KeyBinding::new("ctrl-t", OpenTerminal, Some(ctx)),
            KeyBinding::new("ctrl-p", ToggleProjects, Some(ctx)),
            KeyBinding::new("ctrl-k", ToggleQuickPrompts, Some(ctx)),
            KeyBinding::new("ctrl-shift-s", ToggleStyles, Some(ctx)),
            KeyBinding::new("ctrl-l", ToggleLevel, Some(ctx)),
            KeyBinding::new("ctrl-shift-e", ToggleMode, Some(ctx)),
            KeyBinding::new("ctrl-r", RetryEnhance, Some(ctx)),
            KeyBinding::new("ctrl-shift-r", SwitchModel, Some(ctx)),
            KeyBinding::new("ctrl-1", Slot1, Some(ctx)),
            KeyBinding::new("ctrl-2", Slot2, Some(ctx)),
            KeyBinding::new("ctrl-3", Slot3, Some(ctx)),
            KeyBinding::new("ctrl-4", Slot4, Some(ctx)),
            KeyBinding::new("ctrl-5", Slot5, Some(ctx)),
            KeyBinding::new("ctrl-6", Slot6, Some(ctx)),
            KeyBinding::new("ctrl-7", Slot7, Some(ctx)),
            KeyBinding::new("ctrl-8", Slot8, Some(ctx)),
            KeyBinding::new("ctrl-shift-1", SlotAppend1, Some(ctx)),
            KeyBinding::new("ctrl-shift-2", SlotAppend2, Some(ctx)),
            KeyBinding::new("ctrl-shift-3", SlotAppend3, Some(ctx)),
            KeyBinding::new("ctrl-shift-4", SlotAppend4, Some(ctx)),
            KeyBinding::new("ctrl-shift-5", SlotAppend5, Some(ctx)),
            KeyBinding::new("ctrl-shift-6", SlotAppend6, Some(ctx)),
            KeyBinding::new("ctrl-shift-7", SlotAppend7, Some(ctx)),
            KeyBinding::new("ctrl-shift-8", SlotAppend8, Some(ctx)),
            KeyBinding::new("alt-1", Tab1, Some(ctx)),
            KeyBinding::new("alt-2", Tab2, Some(ctx)),
            KeyBinding::new("alt-3", Tab3, Some(ctx)),
            KeyBinding::new("alt-4", Tab4, Some(ctx)),
            KeyBinding::new("alt-5", Tab5, Some(ctx)),
            KeyBinding::new("alt-6", Tab6, Some(ctx)),
        ]);
    }
}

/// Escopo de foco ativo para rotear atalhos globais de teclado sem conflitos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusScope {
    HotkeyRecorder,
    QuickForm,
    ProviderModal,
    Popover,
    EditingDraft,
    Busy,
    Main,
}

impl FocusScope {
    /// `false` atrás de modais, popovers e do gravador de atalho: os atalhos raiz não disparam.
    pub fn allows_window_shortcuts(self) -> bool {
        matches!(self, Self::Main | Self::EditingDraft | Self::Busy)
    }

    /// `true` quando eventos de ciclo de vida podem reconciliar o foco sem roubá-lo de overlays
    /// ou da edição de rascunho.
    pub fn allows_focus_reconciliation(self) -> bool {
        matches!(self, Self::Main | Self::Busy)
    }
}

pub fn resolve_focus_scope(
    hotkey_rec: bool,
    quick_form: bool,
    provider_modal: bool,
    pop: bool,
    editing_draft: bool,
    busy: bool,
) -> FocusScope {
    if hotkey_rec {
        FocusScope::HotkeyRecorder
    } else if quick_form {
        FocusScope::QuickForm
    } else if provider_modal {
        FocusScope::ProviderModal
    } else if pop {
        FocusScope::Popover
    } else if editing_draft {
        FocusScope::EditingDraft
    } else if busy {
        FocusScope::Busy
    } else {
        FocusScope::Main
    }
}

/// Escolhe o texto fonte da entrega: rascunho em edição, resultado ou composer.
pub fn resolve_delivery_source<'a>(
    editing_draft: bool,
    draft_text: &'a str,
    result_text: Option<&'a str>,
    composer_text: &'a str,
) -> &'a str {
    if editing_draft {
        draft_text
    } else if let Some(result) = result_text {
        result
    } else {
        composer_text
    }
}

/// Indica se o editor de rascunho possui alterações ainda não confirmadas.
pub fn has_unsaved_draft_edits(
    editing_draft: bool,
    draft_text: &str,
    result_text: Option<&str>,
) -> bool {
    editing_draft && result_text != Some(draft_text)
}

/// `true` quando o modo e a aba atuais podem exibir o editor de rascunho do resultado.
pub fn draft_editor_visible_in(mode: Mode, tab: Tab) -> bool {
    match mode {
        Mode::Floating => true,
        Mode::Workbench => tab == Tab::Improve,
        Mode::Mini => false,
    }
}

/// `true` quando `editing_draft` está efetivamente ativo e visível no modo e na aba atuais.
pub fn is_draft_editing_active(
    editing_draft: bool,
    mode: Mode,
    tab: Tab,
    has_visible_result: bool,
) -> bool {
    editing_draft && has_visible_result && draft_editor_visible_in(mode, tab)
}

/// `true` quando `Ctrl+Enter` (`PasteToPrevious`) pode entregar o texto atual na janela anterior.
/// No Workbench só se aplica à aba Melhorar, evitando colar ou commitar rascunhos ocultos.
pub fn can_paste_to_previous(scope: FocusScope, mode: Mode, tab: Tab) -> bool {
    matches!(scope, FocusScope::Main | FocusScope::EditingDraft)
        && (mode != Mode::Workbench || tab == Tab::Improve)
}

/// Ação a tomar sobre o editor de rascunho ao trocar de aba ou modo da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftNavigationAction {
    /// Mantém a edição ativa (ou não havia edição em curso).
    KeepEditing,
    /// Sai da edição sem aviso (nenhuma alteração não salva no rascunho).
    ExitSilently,
    /// Salva as alterações no resultado atual, sai da edição e exibe aviso não-bloqueante.
    CommitAndNotify,
}

/// Decide como encerrar `editing_draft` ao navegar para `(destination_mode, destination_tab)`.
pub fn draft_action_on_navigation(
    editing_draft: bool,
    destination_mode: Mode,
    destination_tab: Tab,
    mode_changed: bool,
    draft_text: &str,
    result_text: Option<&str>,
) -> DraftNavigationAction {
    if !editing_draft {
        return DraftNavigationAction::KeepEditing;
    }
    let should_exit = mode_changed || !draft_editor_visible_in(destination_mode, destination_tab);
    if !should_exit {
        return DraftNavigationAction::KeepEditing;
    }
    if has_unsaved_draft_edits(true, draft_text, result_text) {
        DraftNavigationAction::CommitAndNotify
    } else {
        DraftNavigationAction::ExitSilently
    }
}

/// Snapshot volátil em memória preservado ao fechar sem entrega (`PasteKind::None`)
/// ou durante o fechamento de `PasteKind::Paste` até a confirmação da colagem.
#[derive(Debug, Clone)]
pub struct SessionSnapshot {
    pub composer: String,
    pub attachments: Vec<SavedAttachment>,
    pub excluded: HashSet<String>,
    pub project: Option<Project>,
    pub level: Level,
    pub quick: QuickSel,
    pub result: Option<Enhanced>,
    pub phase: Phase,
    pub undo: VecDeque<UndoEntry>,
    pub paste_recovery: Option<PasteFailureReason>,
    pub manual_retry_only: bool,
}

static SESSION_SNAPSHOT: std::sync::Mutex<Option<SessionSnapshot>> = std::sync::Mutex::new(None);

pub fn save_session_snapshot(snapshot: SessionSnapshot) {
    if let Ok(mut slot) = SESSION_SNAPSHOT.lock() {
        *slot = Some(snapshot);
    }
}

pub fn mark_session_snapshot_paste_failure(reason: PasteFailureReason) {
    if let Ok(mut slot) = SESSION_SNAPSHOT.lock()
        && let Some(snap) = slot.as_mut()
    {
        snap.paste_recovery = Some(reason);
        snap.manual_retry_only = true;
    }
}

pub fn take_session_snapshot() -> Option<SessionSnapshot> {
    SESSION_SNAPSHOT.lock().ok()?.take()
}

pub fn clear_session_snapshot() {
    if let Ok(mut slot) = SESSION_SNAPSHOT.lock() {
        *slot = None;
    }
}

fn build_session_snapshot(
    s: &AppState,
    composer: String,
    draft_override: Option<String>,
) -> SessionSnapshot {
    let mut result = s.result.clone();
    if let Some(draft_text) = draft_override
        && let Some(res) = result.as_mut()
    {
        res.text = draft_text;
    }
    let phase = if s.phase.busy() {
        if result.is_some() {
            Phase::Cancelled
        } else {
            Phase::Idle
        }
    } else {
        s.phase.clone()
    };
    SessionSnapshot {
        composer,
        attachments: s.attachments.clone(),
        excluded: s.excluded.clone(),
        project: s.project.clone(),
        level: s.level,
        quick: s.quick.clone(),
        result,
        phase,
        undo: VecDeque::new(),
        paste_recovery: s.paste_recovery.clone(),
        manual_retry_only: s.paste_manual_retry_only,
    }
}

fn session_draft_from_snapshot(snap: &SessionSnapshot) -> SessionDraft {
    SessionDraft {
        composer: snap.composer.clone(),
        project: snap.project.clone(),
        context_level: snap.level.as_str().to_string(),
        quick_mode: snap.quick.to_draft_str(),
    }
}

fn disk_draft_for_snapshot(draft_delivered: bool, snap: &SessionSnapshot) -> Option<SessionDraft> {
    (!draft_delivered && !snap.composer.trim().is_empty())
        .then(|| session_draft_from_snapshot(snap))
}

fn persist_session_draft_in_background(
    dir: std::path::PathBuf,
    draft: Option<SessionDraft>,
    cx: &App,
) {
    cx.background_executor()
        .spawn(async move {
            let result = match draft {
                Some(draft) => save_session_draft(&dir, &draft),
                None => clear_session_draft(&dir),
            };
            match result {
                Ok(()) | Err(StorageError::SecretDetected(SecretGuardTarget::SessionDraft)) => {}
                Err(error) => {
                    eprintln!("PromptLens: failed to persist session draft: {error}");
                }
            }
        })
        .detach();
}

static DELIVERED_REDACTED_FILES: std::sync::Mutex<Vec<Arc<RedactedFileGuard>>> =
    std::sync::Mutex::new(Vec::new());

pub fn retain_delivered_redacted_files(guards: Vec<Arc<RedactedFileGuard>>) {
    if let Ok(mut slot) = DELIVERED_REDACTED_FILES.lock() {
        *slot = guards;
    }
}

pub fn clear_delivered_redacted_files() {
    if let Ok(mut slot) = DELIVERED_REDACTED_FILES.lock() {
        slot.clear();
    }
}

/// Popover aberto (no máximo um por vez).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pop {
    Projects,
    QuickPrompts,
    Level,
    Skills,
    Cli,
    Style,
    Output,
    Structure,
    HistoryProject,
    HistoryModel,
    HistoryStyle,
    PinFile,
    Model,
    AbModelA,
    AbModelB,
    CompareBase,
    EvalStructureA,
    EvalStructureB,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleEdit {
    pub id: Option<String>,
    pub project_only: bool,
    pub error: Option<&'static str>,
    pub initial_text: String,
    pub initial_project_only: bool,
}

impl RuleEdit {
    pub fn is_dirty(&self, text: &str) -> bool {
        text != self.initial_text || self.project_only != self.initial_project_only
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructEdit {
    pub id: Option<String>,
    pub label_error: Option<&'static str>,
    pub sections_error: Option<&'static str>,
    pub initial_label: String,
    pub initial_sections: String,
}

impl StructEdit {
    pub fn is_dirty(&self, label: &str, sections: &str) -> bool {
        label != self.initial_label || sections != self.initial_sections
    }
}

/// Estado do autocomplete inline de gatilhos no composer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InlineTriggerState {
    /// Token ativo detectado no final do rascunho (ex.: `":rev"`), ou `None` quando fechado.
    pub token: Option<String>,
    /// Faixa de bytes no composer correspondente ao token ativo.
    pub range: Option<std::ops::Range<usize>>,
    /// Índice selecionado na lista de correspondências.
    pub selected: usize,
    /// Rascunho para o qual o usuário dispensou o popover com `Esc` (evita reabrir sem editar).
    pub dismissed_draft: Option<String>,
}

/// Snapshot inicial dos campos de `QuickEdit` para detectar alterações não salvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickEditSnapshot {
    pub title: String,
    pub trigger: String,
    pub text: String,
    pub folder_id: Option<String>,
    pub slot: Option<u8>,
    pub icon: String,
    pub color: String,
    pub project_only: bool,
    pub confirm_2_clicks: bool,
    pub send: bool,
}

/// Editor de Quick Prompt aberto (título, gatilho e texto vivem nos campos de `Inputs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickEdit {
    pub id: Option<String>,
    pub folder_id: Option<String>,
    pub slot: Option<u8>,
    pub icon: String,
    pub color: String,
    pub project_only: bool,
    pub confirm_2_clicks: bool,
    pub send: bool,
    pub error: Option<&'static str>,
    pub trigger_error: Option<&'static str>,
    pub initial: QuickEditSnapshot,
}

impl QuickEdit {
    pub fn is_dirty(&self, title: &str, trigger: &str, text: &str) -> bool {
        title != self.initial.title
            || trigger != self.initial.trigger
            || text != self.initial.text
            || self.folder_id != self.initial.folder_id
            || self.slot != self.initial.slot
            || self.icon != self.initial.icon
            || self.color != self.initial.color
            || self.project_only != self.initial.project_only
            || self.confirm_2_clicks != self.initial.confirm_2_clicks
            || self.send != self.initial.send
    }
}

/// Snapshot inicial dos campos de `FolderEdit` para detectar alterações não salvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderEditSnapshot {
    pub name: String,
    pub icon: String,
    pub color: String,
    pub project_only: bool,
}

/// Editor de pasta aberto (o nome vive em `Inputs::quick_folder`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderEdit {
    pub id: Option<String>,
    pub icon: String,
    pub color: String,
    pub project_only: bool,
    pub error: Option<&'static str>,
    pub initial: FolderEditSnapshot,
}

impl FolderEdit {
    pub fn is_dirty(&self, name: &str) -> bool {
        name != self.initial.name
            || self.icon != self.initial.icon
            || self.color != self.initial.color
            || self.project_only != self.initial.project_only
    }
}

/// Todos os campos de texto da janela (criados uma vez, com a janela).
pub struct Inputs {
    pub composer: Entity<TextareaState>,
    pub draft: Entity<TextareaState>,
    pub followup: Entity<InputState>,
    pub project_filter: Entity<InputState>,
    pub pin_file_query: Entity<InputState>,
    pub exclude_glob: Entity<InputState>,
    pub quick_search: Entity<InputState>,
    pub quick_library_search: Entity<InputState>,
    pub history_search: Entity<InputState>,
    pub rule_body: Entity<TextareaState>,
    pub struct_label: Entity<InputState>,
    pub struct_sections: Entity<TextareaState>,
    pub quick_title: Entity<InputState>,
    pub quick_trigger: Entity<InputState>,
    pub quick_text: Entity<TextareaState>,
    pub quick_folder: Entity<InputState>,
    pub prov_label: Entity<InputState>,
    pub prov_key: Entity<InputState>,
    pub prov_model: Entity<InputState>,
    pub prov_model_search: Entity<InputState>,
    pub prov_url: Entity<InputState>,
    pub prov_cmd: Entity<InputState>,
    pub prov_args: Entity<InputState>,
    pub prov_max_tokens: Entity<InputState>,
    pub terminal: Entity<InputState>,
    pub editor: Entity<InputState>,
    pub sync_path: Entity<InputState>,
    pub cli_template: Entity<InputState>,
    pub timeout_secs: Entity<InputState>,
}

/// Campo inicial focado ao abrir o modal de provedor via ações de recuperação inline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalFocusTarget {
    Default,
    ApiKey,
    MaxTokens,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardBackup {
    pub snapshot: ClipboardSnapshot,
    pub expected_sequence: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteKind {
    None,
    Paste {
        mode: PasteMode,
        window_mode: Mode,
        lang: Lang,
        backup: Option<ClipboardBackup>,
    },
}

const CLIPBOARD_RESTORE_DELAY: Duration = Duration::from_millis(250);

fn clipboard_restore_snapshot(
    backup: Option<&ClipboardBackup>,
    current_sequence: u32,
) -> Option<&ClipboardSnapshot> {
    let backup = backup?;
    should_restore_clipboard(backup.expected_sequence, current_sequence).then_some(&backup.snapshot)
}

fn begin_paste_in_flight(in_flight: &mut bool) -> bool {
    if *in_flight {
        return false;
    }
    *in_flight = true;
    true
}

fn prepare_paste_clipboard_with(
    elevated: bool,
    preserve_clipboard: bool,
    capture_snapshot: impl FnOnce() -> Option<ClipboardSnapshot>,
    copy_clipboard: impl FnOnce() -> Result<(), promptlens_platform::traits::ClipboardError>,
    sequence_number: impl FnOnce() -> u32,
) -> Result<(bool, Option<ClipboardBackup>), promptlens_platform::traits::ClipboardError> {
    let snapshot = (preserve_clipboard && !elevated)
        .then(capture_snapshot)
        .flatten()
        .filter(|snap| !snap.is_empty());
    copy_clipboard()?;
    let backup = snapshot.map(|snapshot| ClipboardBackup {
        snapshot,
        expected_sequence: sequence_number(),
    });
    Ok((elevated, backup))
}

fn prepare_paste_clipboard(
    previous: WindowsPasteBack,
    owner: isize,
    text: &str,
    preserve_clipboard: bool,
) -> Result<(bool, Option<ClipboardBackup>), PasteError> {
    prepare_paste_clipboard_with(
        previous.is_target_elevated(),
        preserve_clipboard,
        || match capture_clipboard_snapshot() {
            SnapshotCapture::Captured(snap) if !snap.is_empty() => Some(snap),
            _ => None,
        },
        || copy_to_clipboard(owner, text),
        clipboard_sequence_number,
    )
    .map_err(PasteError::from)
}

fn restore_clipboard_with(
    backup: &ClipboardBackup,
    current_sequence: u32,
    restore_snapshot: impl FnOnce(
        &ClipboardSnapshot,
        u32,
    ) -> Result<bool, promptlens_platform::traits::ClipboardError>,
) -> Result<(), promptlens_platform::traits::ClipboardError> {
    if let Some(snapshot) = clipboard_restore_snapshot(Some(backup), current_sequence) {
        let _ = restore_snapshot(snapshot, backup.expected_sequence)?;
    }
    Ok(())
}

fn restore_clipboard_if_unchanged(
    backup: &ClipboardBackup,
) -> Result<(), promptlens_platform::traits::ClipboardError> {
    restore_clipboard_with(
        backup,
        clipboard_sequence_number(),
        |snapshot, expected_sequence| {
            restore_clipboard_snapshot_if_unchanged(0, snapshot, expected_sequence)
        },
    )
}

/// Pedido para reabrir a janela com a sessão salva quando a colagem pós-fechamento falha.
#[derive(Clone)]
pub struct PasteReopenRequest {
    pub mode: Mode,
    pub previous: WindowsPasteBack,
    pub reason: PasteFailureReason,
}

static PASTE_REOPEN_TX: std::sync::Mutex<Option<async_channel::Sender<PasteReopenRequest>>> =
    std::sync::Mutex::new(None);

/// Abre o canal de reabertura por falha de colagem; chamado uma vez por `desktop()`.
pub fn install_paste_reopen_channel() -> async_channel::Receiver<PasteReopenRequest> {
    let (send, receive) = async_channel::unbounded();
    if let Ok(mut slot) = PASTE_REOPEN_TX.lock() {
        *slot = Some(send);
    }
    receive
}

/// Solicita ao loop principal a reabertura da janela com a sessão salva.
pub fn request_paste_reopen(request: PasteReopenRequest) -> bool {
    PASTE_REOPEN_TX
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().cloned())
        .is_some_and(|sender| sender.try_send(request).is_ok())
}

/// Avisos que nascem fora da janela (antes do idioma salvo carregar) e são formatados após `Loaded`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupWarning {
    InvalidHotkey {
        error: HotkeyParseError,
        fallback: String,
    },
    HotkeyFallback {
        requested: String,
        active: String,
        error: HotkeyError,
    },
    HotkeyFailed {
        error: HotkeyError,
    },
    ClipboardRestoreFailed {
        error: String,
    },
}

impl StartupWarning {
    pub fn format(&self, lang: Lang) -> String {
        match self {
            Self::InvalidHotkey { error, fallback } => {
                crate::i18n::format_startup_hotkey_invalid(lang, error, fallback)
            }
            Self::HotkeyFallback {
                requested,
                active,
                error,
            } => crate::i18n::format_startup_hotkey_fallback(lang, requested, active, error),
            Self::HotkeyFailed { error } => crate::i18n::format_startup_hotkey_failed(lang, error),
            Self::ClipboardRestoreFailed { error } => trx(
                lang,
                "ui.warn_clipboard_restore_failed",
                &[("error", error)],
            ),
        }
    }
}

static STARTUP_WARNINGS: std::sync::Mutex<Vec<StartupWarning>> = std::sync::Mutex::new(Vec::new());
/// Atalho global realmente registrado (pode ser o de reserva).
static ACTIVE_HOTKEY: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// Espelho em memória de `Prefs::capture_selection` para o loop de atalho global não ler o disco.
static CAPTURE_SELECTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn push_startup_warning(warning: StartupWarning) {
    if let Ok(mut list) = STARTUP_WARNINGS.lock() {
        list.push(warning);
    }
}

pub fn take_startup_warnings() -> Vec<StartupWarning> {
    STARTUP_WARNINGS
        .lock()
        .map(|mut list| list.drain(..).collect())
        .unwrap_or_default()
}

pub fn tray_labels(lang: Lang) -> TrayLabels {
    TrayLabels {
        open: tx(lang, "ui.tray_open").to_string(),
        toggle: tx(lang, "ui.tray_toggle").to_string(),
        mini: tx(lang, "ui.tray_mini").to_string(),
        exit: tx(lang, "ui.tray_exit").to_string(),
    }
}

static TRAY_LABELS_TX: std::sync::OnceLock<async_channel::Sender<TrayLabels>> =
    std::sync::OnceLock::new();

pub fn install_tray_label_channel() -> async_channel::Receiver<TrayLabels> {
    let (send, receive) = async_channel::unbounded();
    let _ = TRAY_LABELS_TX.set(send);
    receive
}

pub fn update_tray_labels(lang: Lang) {
    if let Some(sender) = TRAY_LABELS_TX.get() {
        let _ = sender.try_send(tray_labels(lang));
    }
}

pub fn set_active_hotkey(text: String) {
    if let Ok(mut slot) = ACTIVE_HOTKEY.lock() {
        *slot = text;
    }
}

pub fn active_hotkey() -> Option<String> {
    ACTIVE_HOTKEY
        .lock()
        .ok()
        .map(|s| s.clone())
        .filter(|s| !s.is_empty())
}

pub fn set_capture_selection(enabled: bool) {
    CAPTURE_SELECTION.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub fn capture_selection_enabled() -> bool {
    CAPTURE_SELECTION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Falha estruturada ao solicitar ou processar a troca de atalho global ao vivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyRebindError {
    Unavailable,
    ChannelClosed,
    Platform(HotkeyError),
    Parse(HotkeyParseError),
}

impl std::fmt::Display for HotkeyRebindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => write!(f, "global hotkey rebind channel unavailable"),
            Self::ChannelClosed => write!(f, "global hotkey rebind channel closed"),
            Self::Platform(e) => write!(f, "{e}"),
            Self::Parse(e) => write!(f, "{e}"),
        }
    }
}

/// Pedido para trocar o atalho global ao vivo. Quem registra é a tarefa `desktop()` (a thread dona
/// do gerenciador de atalhos); a resposta traz o atalho ativo ou o motivo da recusa.
pub struct HotkeyRebind {
    pub spec: HotkeySpec,
    pub reply: async_channel::Sender<Result<String, HotkeyError>>,
}

static REBIND_TX: std::sync::OnceLock<async_channel::Sender<HotkeyRebind>> =
    std::sync::OnceLock::new();

/// Abre o canal de pedidos de troca; chamado uma vez por `desktop()`.
pub fn install_rebind_channel() -> async_channel::Receiver<HotkeyRebind> {
    let (send, receive) = async_channel::unbounded();
    let _ = REBIND_TX.set(send);
    receive
}

/// Pede a troca do atalho global e devolve o canal da resposta.
pub fn request_rebind(
    spec: HotkeySpec,
) -> Result<async_channel::Receiver<Result<String, HotkeyError>>, HotkeyRebindError> {
    let sender = REBIND_TX.get().ok_or(HotkeyRebindError::Unavailable)?;
    let (reply, answer) = async_channel::bounded(1);
    sender
        .try_send(HotkeyRebind { spec, reply })
        .map_err(|_| HotkeyRebindError::ChannelClosed)?;
    Ok(answer)
}

/// O que as Configurações mostram sobre o atalho global depois de uma tentativa de troca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyStatus {
    /// Registrado e valendo agora.
    Active(String),
    /// O Windows recusou (ocupado por outro programa); o atalho anterior continua ativo.
    Taken { wanted: String, reason: HotkeyError },
    /// Faltou Ctrl, Alt ou Win na combinação gravada.
    NeedsModifier,
    /// Tecla fora de A–Z, 0–9, Espaço e F1–F12.
    BadKey(String),
    /// Não houve como falar com o registro de atalhos.
    Failed(HotkeyRebindError),
}

const STREAM_LIST_OVERDRAW: f32 = 240.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StreamListSync {
    enhance_gen: u64,
    block_count: usize,
    text_len: usize,
}

type MarkdownCache = RefCell<IncrementalMarkdown>;
type DiffCache = RefCell<Option<(String, String, Rc<DiffResult>)>>;

pub struct PromptLens {
    pub st: Entity<AppState>,
    pub inp: Inputs,
    pub previous: WindowsPasteBack,
    pub pop: Option<Pop>,
    pub pop_anchor: Option<Point<Pixels>>,
    pub style_query: String,
    pub quick_pop_scope: QuickScopeFilter,
    pub quick_form: Option<crate::views::quick::PendingForm>,
    pub inline_triggers: InlineTriggerState,
    pub comparing: bool,
    pub ab_show_diff: bool,
    pub history_diff: bool,
    pub filters_open: bool,
    pub context_strip_expanded: bool,
    pub preview_context_id: Option<String>,
    pub preview_context_payload: bool,
    pub inspect_pre_send_secrets: bool,
    pub pop_sel: usize,
    pub overlay_focus: FocusHandle,
    pub root_focus: FocusHandle,
    pub focus: FocusRegistry,
    pub editing_draft: bool,
    pub inspect: bool,
    pub inspect_dropped: bool,
    pub rule_edit: Option<RuleEdit>,
    pub struct_edit: Option<StructEdit>,
    pub show_prompt_preview: bool,
    pub quick_edit: Option<QuickEdit>,
    pub folder_edit: Option<FolderEdit>,
    pub rules_scroll: ScrollHandle,
    pub quick_scroll: ScrollHandle,
    pub settings_scroll: ScrollHandle,
    /// Chave i18n do erro inline do campo de timeout nas Configurações (`None` = válido).
    pub timeout_error: Option<&'static str>,
    pub improve_scroll: ScrollHandle,
    improve_scroll_tracker: crate::views::improve::StackedScrollTracker,
    /// Resultado da última tentativa de trocar o atalho global (`None` = mostra o que está ativo).
    pub hotkey_status: Option<HotkeyStatus>,
    /// Enquanto existe, o gravador de atalho consome as teclas (ver `views::settings`).
    pub hotkey_rec: Option<Subscription>,
    /// Ação de alto impacto "armada" pelo 1º clique (trava de 2 cliques, D13).
    pub armed: Option<String>,
    /// Modo Mini: último `is_window_hovered` visto no desenho (detecta entrada e saída do cursor).
    mini_hovered: bool,
    /// Modo Mini: timer único (one-shot) agendado quando o cursor sai da janela; zero polling em repouso.
    mini_collapse_task: Option<Task<()>>,
    /// Última digitação no composer (o auto-ocultar espera ~1,5 s de silêncio).
    last_typed: Option<Instant>,
    /// Última altura aplicada ao Modo Flutuante (evita redimensionamentos repetidos).
    last_floating_height: f32,
    /// Evita colagens concorrentes enquanto leitura/escrita de clipboard roda em background.
    paste_in_flight: bool,
    /// Marca quando o prompt atual já foi entregue (copiado/disparado), evitando regravar o rascunho ao fechar.
    draft_delivered: bool,
    /// Cache do markdown já analisado do resultado atual (independe de tema).
    markdown_cache: MarkdownCache,
    /// Lista virtualizada dos blocos de markdown durante o streaming ativo.
    pub stream_list: ListState,
    /// Último estado sincronizado em `stream_list` para splices incrementais ou reset.
    stream_list_sync: Cell<Option<StreamListSync>>,
    /// Lista virtualizada dos blocos de markdown do resultado concluído.
    pub result_list: ListState,
    /// Última contagem de blocos sincronizada em `result_list`.
    result_list_sync: Cell<Option<usize>>,
    /// Último estado não vazio do campo de refinamento para evitar redesenhos redundantes.
    followup_has_text: bool,
    /// Cache do diff LCS do painel de comparação.
    diff_cache: DiffCache,
    /// Handle persistente do `result-scroll` para medir overflow real do preview.
    pub result_scroll: ScrollHandle,
    /// Último texto de resultado renderizado (reseta rolagem quando muda).
    last_result_text: Option<String>,
    /// Último contexto de layout do `result-scroll` para atualizar o indicador após o prepaint.
    result_scroll_layout_key: Option<(Mode, bool, i32, i32)>,
    /// Handle persistente do streaming (`#stream-scroll` / `#mini-status`).
    pub stream_scroll: ScrollHandle,
    /// Segue automaticamente novos tokens enquanto o usuário não rolar para cima.
    pub stream_auto_follow: bool,
    /// Geração do último streaming acompanhado (reseta rolagem ao iniciar novo pedido).
    last_stream_gen: u64,
    /// Tamanho do último texto de streaming renderizado (detecta novos deltas e `Reset`).
    last_stream_len: usize,
    /// Último `offset().y` observado no `stream_scroll` para distinguir rolagem do usuário.
    last_stream_scroll_y: f32,
    pub fonts: Fonts,
    _subs: Vec<Subscription>,
}

fn input(
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    placeholder: &str,
) -> Entity<InputState> {
    let placeholder: SharedString = placeholder.to_string().into();
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

fn textarea(
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    placeholder: &str,
    rows: (usize, usize),
) -> Entity<TextareaState> {
    let placeholder: SharedString = placeholder.to_string().into();
    cx.new(|cx| {
        TextareaState::new(window, cx)
            .auto_grow(rows.0, rows.1)
            .placeholder(placeholder)
    })
}

impl PromptLens {
    pub fn new(
        mode: Mode,
        previous: WindowsPasteBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let st = cx.new(|_| {
            let mut s = AppState::new();
            s.mode = mode;
            s
        });
        let lang = L(st.read(cx).lang);
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 6)
                .submit_on_enter(true)
                .placeholder(lang.t("improve.placeholder"))
        });
        let inp = Inputs {
            composer,
            draft: textarea(window, cx, "", (8, 16)),
            followup: input(window, cx, &lang.t("ui.refine_placeholder")),
            project_filter: input(window, cx, &lang.t("ui.projects_search")),
            pin_file_query: input(window, cx, &lang.t("ui.pin_file_placeholder")),
            exclude_glob: input(window, cx, &lang.t("ui.exclude_glob_placeholder")),
            quick_search: input(window, cx, &lang.t("ui.quick_search_placeholder")),
            quick_library_search: input(window, cx, &lang.t("ui.quick_search_placeholder")),
            history_search: input(window, cx, &lang.t("ui.search_history")),
            rule_body: textarea(window, cx, &lang.t("rules.placeholder"), (6, 12)),
            struct_label: input(window, cx, &lang.t("ui.struct_name")),
            struct_sections: textarea(window, cx, "", (6, 12)),
            quick_title: input(window, cx, &lang.t("ui.quick_title_label")),
            quick_trigger: input(window, cx, &lang.t("ui.quick_trigger_placeholder")),
            quick_text: textarea(window, cx, "", (6, 12)),
            quick_folder: input(window, cx, &lang.t("ui.quick_folder_name")),
            prov_label: input(window, cx, &lang.t("ui.display_name_placeholder")),
            prov_key: cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("sk-…")),
            prov_model: input(window, cx, ""),
            prov_model_search: input(window, cx, &lang.t("ui.model_search_placeholder")),
            prov_url: input(window, cx, "https://"),
            prov_cmd: input(window, cx, "claude"),
            prov_args: input(window, cx, "--model ..."),
            prov_max_tokens: input(window, cx, "8000"),
            terminal: input(window, cx, "Windows Terminal"),
            editor: input(window, cx, "VS Code"),
            sync_path: input(window, cx, &lang.t("ui.sync_path_placeholder")),
            cli_template: input(window, cx, "aider --message {{prompt}}"),
            timeout_secs: input(window, cx, "60"),
        };
        let fonts = Fonts::cached(cx);
        let mut subs = Vec::new();
        subs.push(cx.observe(&st, |this, st, cx| {
            let s = st.read(cx);
            if let Some(id) = this.preview_context_id.as_deref()
                && !s.context.iter().any(|c| c.id == id)
            {
                this.preview_context_id = None;
            }
            if s.active_context_secrets() == 0 {
                this.inspect_pre_send_secrets = false;
            }
            if s.context.is_empty() {
                this.preview_context_payload = false;
            }
            cx.notify();
        }));
        subs.push(cx.subscribe_in(
            &st,
            window,
            |this, _, event: &StateEvent, window, cx| match event {
                StateEvent::SetComposer(text) => {
                    this.set_composer(text, window, cx);
                    this.reconcile_focus(window, cx);
                }
                StateEvent::Appearance => {
                    this.sync_theme(window, cx);
                    this.sync_placeholders(window, cx);
                }
                StateEvent::Loaded => {
                    this.fill_settings_inputs(window, cx);
                    this.sync_placeholders(window, cx);
                    this.reconcile_mini_collapse(window, cx);
                }
                StateEvent::EnhanceStarted => this.reconcile_focus(window, cx),
                StateEvent::EnhanceFinished => {
                    let succeeded = this.st.read(cx).phase == Phase::Done;
                    if succeeded {
                        this.followup_has_text = false;
                        this.inp
                            .followup
                            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                    }
                    this.st.update(cx, |s, _| {
                        if matches!(s.phase, Phase::Done | Phase::Failed { .. }) {
                            s.mini_review_pending = true;
                        }
                    });
                    this.reconcile_mini_collapse(window, cx);
                    this.reconcile_focus(window, cx);
                }
                StateEvent::OpenProviderSetup => {
                    this.open_provider_setup(window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.composer,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.draft_delivered = false;
                    this.last_typed = Some(Instant::now());
                    let text = this.composer_text(cx);
                    this.st.update(cx, |s, cx| {
                        if !s.phase.busy() {
                            s.mini_review_pending = false;
                        }
                        s.refresh_context(text, cx);
                    });
                    this.sync_inline_triggers(cx);
                    if !this.mini_hovered {
                        this.reconcile_mini_collapse(window, cx);
                    }
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } => {
                    if this.has_active_inline_triggers(cx) {
                        this.confirm_inline_trigger(this.inline_triggers.selected, window, cx);
                    } else {
                        this.enhance(window, cx);
                    }
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.followup,
            window,
            |this, state, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => {
                    let has_text = !state.read(cx).value().trim().is_empty();
                    if should_notify_followup_change(&mut this.followup_has_text, has_text) {
                        cx.notify();
                    }
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } => this.refine(cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.history_search,
            window,
            |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    this.st.update(cx, |s, cx| {
                        s.history_query = text;
                        s.search_history_debounced(cx);
                    });
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.project_filter,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.pin_file_query,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.quick_search,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.exclude_glob,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(
                    event,
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    }
                ) {
                    let pattern = state.read(cx).value().to_string();
                    if !pattern.trim().is_empty() {
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.add_exclude_pattern(pattern, prompt, cx));
                        state.update(cx, |i, cx| i.set_value(String::new(), window, cx));
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.quick_library_search,
            window,
            |_this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.prov_model_search,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.st.update(cx, |s, _| {
                        if let Some(d) = &mut s.draft {
                            d.model_highlight = 0;
                        }
                    });
                    cx.notify();
                }
            },
        ));
        // Digitar em um campo apaga o erro inline dele.
        for (field, entity) in [
            ("struct_label", &inp.struct_label),
            ("quick_trigger", &inp.quick_trigger),
            ("quick_folder", &inp.quick_folder),
            ("prov_url", &inp.prov_url),
            ("prov_key", &inp.prov_key),
            ("prov_model", &inp.prov_model),
            ("prov_cmd", &inp.prov_cmd),
            ("prov_args", &inp.prov_args),
            ("prov_max_tokens", &inp.prov_max_tokens),
        ] {
            subs.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.clear_field_error(field, cx);
                        if matches!(field, "prov_cmd" | "prov_args") {
                            cx.notify();
                        }
                    }
                },
            ));
        }
        subs.push(cx.subscribe_in(
            &inp.timeout_secs,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if crate::views::settings::clear_timeout_error(&mut this.timeout_error) {
                        cx.notify();
                    }
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } => this.apply_timeout_input(window, cx),
                _ => {}
            },
        ));
        for (field, entity) in [
            ("rule_body", &inp.rule_body),
            ("struct_sections", &inp.struct_sections),
            ("quick_text", &inp.quick_text),
        ] {
            subs.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.clear_field_error(field, cx);
                    }
                },
            ));
        }
        subs.push(
            cx.observe_window_appearance(window, |this, window, cx| this.sync_theme(window, cx)),
        );

        let result_list = ListState::new(0, ListAlignment::Top, px(STREAM_LIST_OVERDRAW));
        let mut this = Self {
            st: st.clone(),
            inp,
            previous,
            pop: None,
            pop_anchor: None,
            style_query: String::new(),
            quick_pop_scope: QuickScopeFilter::All,
            quick_form: None,
            inline_triggers: InlineTriggerState::default(),
            comparing: false,
            ab_show_diff: true,
            history_diff: false,
            filters_open: false,
            context_strip_expanded: false,
            preview_context_id: None,
            preview_context_payload: false,
            inspect_pre_send_secrets: false,
            pop_sel: 0,
            overlay_focus: cx.focus_handle(),
            root_focus: cx.focus_handle(),
            focus: FocusRegistry::new(),
            editing_draft: false,
            inspect: false,
            inspect_dropped: false,
            rule_edit: None,
            struct_edit: None,
            show_prompt_preview: false,
            quick_edit: None,
            folder_edit: None,
            rules_scroll: ScrollHandle::new(),
            quick_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            timeout_error: None,
            improve_scroll: ScrollHandle::new(),
            improve_scroll_tracker: crate::views::improve::StackedScrollTracker::default(),
            hotkey_status: None,
            hotkey_rec: None,
            armed: None,
            mini_hovered: false,
            mini_collapse_task: None,
            last_typed: None,
            last_floating_height: FLOATING_SIZE.1,
            paste_in_flight: false,
            draft_delivered: false,
            markdown_cache: RefCell::new(IncrementalMarkdown::new()),
            stream_list: ListState::new(0, ListAlignment::Top, px(STREAM_LIST_OVERDRAW)),
            stream_list_sync: Cell::new(None),
            result_list,
            result_list_sync: Cell::new(None),
            followup_has_text: false,
            diff_cache: RefCell::new(None),
            result_scroll: ScrollHandle::new(),
            last_result_text: None,
            result_scroll_layout_key: None,
            stream_scroll: ScrollHandle::new(),
            stream_auto_follow: true,
            last_stream_gen: 0,
            last_stream_len: 0,
            last_stream_scroll_y: 0.0,
            fonts,
            _subs: subs,
        };
        if let Some(snap) = take_session_snapshot() {
            let composer = snap.composer.clone();
            this.inp
                .composer
                .update(cx, |input, cx| input.set_value(composer, window, cx));
            st.update(cx, |s, _| {
                s.session_hydrated = true;
                s.attachments = snap.attachments;
                s.excluded = snap.excluded;
                s.project = snap.project;
                s.level = snap.level;
                s.quick = snap.quick;
                s.result = snap.result;
                s.phase = snap.phase;
                s.undo = snap.undo;
                s.paste_recovery = snap.paste_recovery;
                s.paste_manual_retry_only = snap.manual_retry_only;
            });
        } else if let Ok(Some(draft)) = load_session_draft(&Storage::default_dir())
            && !draft.composer.trim().is_empty()
        {
            let composer = draft.composer.clone();
            this.inp
                .composer
                .update(cx, |input, cx| input.set_value(composer, window, cx));
            st.update(cx, |s, _| {
                s.session_hydrated = true;
                s.project = draft.project;
                s.level = crate::backend::level_from_str(&draft.context_level);
                s.quick = QuickSel::from_draft_str(&draft.quick_mode);
            });
        }
        let initial_prompt = this.composer_text(cx);
        st.update(cx, |s, cx| s.load(initial_prompt, cx));
        if st.read(cx).loaded {
            this.fill_settings_inputs(window, cx);
            this.sync_placeholders(window, cx);
        }
        this.sync_theme(window, cx);
        apply_min_size(mode, window);
        if mode == Mode::Mini {
            this.enter_mini(window, cx);
        }
        this
    }

    pub fn cached_markdown(&self, text: &str) -> Rc<ParsedMarkdown> {
        self.markdown_cache.borrow_mut().update(text)
    }

    /// Sincroniza `stream_list` com os blocos atuais do streaming (`block_count` + barra do cursor).
    ///
    /// Faz `splice` incremental quando o streaming cresce dentro da mesma geração e `reset` quando
    /// `enhance_gen` muda, o texto é reiniciado (`StreamEvent::Reset`) ou o número de blocos diminui.
    pub fn sync_stream_list(&self, enhance_gen: u64, block_count: usize, text_len: usize) {
        let expected_items = block_count + 1;
        let next = StreamListSync {
            enhance_gen,
            block_count,
            text_len,
        };
        let current_items = self.stream_list.item_count();
        if let Some(prev) = self.stream_list_sync.get() {
            if prev == next && current_items == expected_items {
                return;
            }
            if prev.enhance_gen == enhance_gen
                && block_count >= prev.block_count
                && text_len >= prev.text_len
                && current_items == prev.block_count + 1
            {
                let old_start = prev.block_count.saturating_sub(1);
                self.stream_list
                    .splice(old_start..current_items, expected_items - old_start);
                self.stream_list_sync.set(Some(next));
                return;
            }
        }
        self.stream_list.reset(expected_items);
        self.stream_list_sync.set(Some(next));
    }

    /// Sincroniza `result_list` com a contagem atual de blocos do resultado concluído.
    pub fn sync_result_list(&self, block_count: usize) {
        sync_result_list_state(&self.result_list, &self.result_list_sync, block_count);
    }

    /// Indica se a lista virtualizada do resultado tem conteúdo abaixo da dobra visível.
    pub fn result_list_has_scroll_more(&self) -> bool {
        let max_y = f32::from(self.result_list.max_offset_for_scrollbar().y);
        let offset_y = f32::from(self.result_list.scroll_px_offset_for_scrollbar().y);
        markdown::has_vertical_scroll_more(max_y, offset_y)
    }

    /// Indica se o contêiner de streaming tem conteúdo abaixo da dobra visível.
    pub fn stream_has_scroll_more(&self) -> bool {
        let max_y = f32::from(self.stream_scroll.max_offset().y);
        let offset_y = f32::from(self.stream_scroll.offset().y);
        markdown::has_vertical_scroll_more(max_y, offset_y)
    }

    /// Volta ao final do streaming e retoma o acompanhamento automático de novos tokens.
    pub fn jump_stream_to_latest(&mut self, cx: &mut Context<Self>) {
        self.stream_auto_follow = true;
        let max_y = f32::from(self.stream_scroll.max_offset().y);
        if max_y > 0.0 {
            self.stream_scroll.set_offset(point(px(0.), px(-max_y)));
            self.last_stream_scroll_y = -max_y;
        } else {
            self.last_stream_scroll_y = f32::from(self.stream_scroll.offset().y);
        }
        cx.notify();
    }

    pub fn cached_diff(&self, base: &str, text: &str) -> Rc<DiffResult> {
        if let Some((cached_base, cached_text, diff)) = self.diff_cache.borrow().as_ref()
            && cached_base == base
            && cached_text == text
        {
            return diff.clone();
        }
        let diff = Rc::new(comparison::changes(base, text));
        *self.diff_cache.borrow_mut() = Some((base.to_string(), text.to_string(), diff.clone()));
        diff
    }

    /// Atualiza os placeholders dos campos localizados ao carregar ou trocar o idioma.
    pub fn sync_placeholders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = self.st.read(cx).l();
        self.inp.composer.update(cx, |i, cx| {
            i.set_placeholder(l.t("improve.placeholder"), window, cx)
        });
        self.inp.followup.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.refine_placeholder"), window, cx)
        });
        self.inp.project_filter.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.projects_search"), window, cx)
        });
        self.inp.pin_file_query.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.pin_file_placeholder"), window, cx)
        });
        self.inp.exclude_glob.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.exclude_glob_placeholder"), window, cx)
        });
        self.inp.quick_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_search_placeholder"), window, cx)
        });
        self.inp.quick_library_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_search_placeholder"), window, cx)
        });
        self.inp.history_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.search_history"), window, cx)
        });
        self.inp.rule_body.update(cx, |i, cx| {
            i.set_placeholder(l.t("rules.placeholder"), window, cx)
        });
        self.inp.struct_label.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.struct_name"), window, cx)
        });
        self.inp.quick_title.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_title_label"), window, cx)
        });
        self.inp.quick_trigger.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_trigger_placeholder"), window, cx)
        });
        self.inp.quick_folder.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.quick_folder_name"), window, cx)
        });
        self.inp.prov_label.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.display_name_placeholder"), window, cx)
        });
        self.inp.prov_model_search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.model_search_placeholder"), window, cx)
        });
        self.inp.sync_path.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.sync_path_placeholder"), window, cx)
        });
    }

    // ---------------------------------------------------------------------------------------
    // Tema
    // ---------------------------------------------------------------------------------------

    pub fn palette(&self, window: &Window, cx: &App) -> &'static Palette {
        self.st.read(cx).theme.resolve(window.appearance())
    }

    pub fn ui(&self, window: &Window, cx: &App) -> Ui {
        Ui {
            p: self.palette(window, cx),
            fonts: self.fonts.clone(),
            l: self.st.read(cx).l(),
        }
    }

    pub fn sync_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.palette(window, cx);
        theme::apply_component_theme(cx, p, &self.fonts);
        cx.notify();
    }

    // ---------------------------------------------------------------------------------------
    // Foco e modo
    // ---------------------------------------------------------------------------------------

    pub fn focus_scope(&self, cx: &App) -> FocusScope {
        let s = self.st.read(cx);
        resolve_focus_scope(
            self.hotkey_rec.is_some(),
            self.quick_form.is_some(),
            s.draft.is_some(),
            self.pop.is_some(),
            is_editing_draft_visible(
                self.editing_draft,
                s.mode,
                s.tab,
                s.has_visible_result(),
                self.comparing,
            ),
            s.phase.busy(),
        )
    }

    fn visible_inline_edit(&self, cx: &App) -> Option<VisibleInlineEdit> {
        let s = self.st.read(cx);
        visible_inline_edit(
            s.mode,
            s.tab,
            s.rules_tab,
            InlineEditPresence {
                rule: self.rule_edit.is_some(),
                structure: self.struct_edit.is_some(),
                quick: self.quick_edit.is_some(),
                folder: self.folder_edit.is_some(),
            },
        )
    }

    /// Apaga o erro de validação do campo `field` (o erro vive no editor aberto).
    fn clear_field_error(&mut self, field: &str, cx: &mut Context<Self>) {
        let cleared = match field {
            "rule_body" => self.rule_edit.as_mut().and_then(|e| e.error.take()),
            "struct_label" => self.struct_edit.as_mut().and_then(|e| e.label_error.take()),
            "struct_sections" => self
                .struct_edit
                .as_mut()
                .and_then(|e| e.sections_error.take()),
            "quick_text" => self.quick_edit.as_mut().and_then(|e| e.error.take()),
            "quick_trigger" => self
                .quick_edit
                .as_mut()
                .and_then(|e| e.trigger_error.take()),
            "quick_folder" => self.folder_edit.as_mut().and_then(|e| e.error.take()),
            provider => self.st.update(cx, |s, _| {
                let draft = s.draft.as_mut()?;
                crate::views::models::clear_provider_field_error(draft, provider)
            }),
        };
        if cleared.is_some() || crate::views::models::should_notify_on_field_change(field) {
            cx.notify();
        }
    }

    pub fn capture_session_snapshot(&self, cx: &App) -> SessionSnapshot {
        let s = self.st.read(cx);
        let draft_override = self
            .editing_draft
            .then(|| self.inp.draft.read(cx).value().to_string());
        build_session_snapshot(s, self.composer_text(cx), draft_override)
    }

    fn storage_dir(&self, cx: &App) -> std::path::PathBuf {
        self.st
            .read(cx)
            .backend
            .as_ref()
            .map(|b| b.storage.dir().to_path_buf())
            .unwrap_or_else(Storage::default_dir)
    }

    pub fn capture_disk_draft_for_exit(
        &self,
        cx: &App,
    ) -> (std::path::PathBuf, Option<SessionDraft>) {
        let snapshot = self.capture_session_snapshot(cx);
        let draft = disk_draft_for_snapshot(self.draft_delivered, &snapshot);
        (self.storage_dir(cx), draft)
    }

    pub fn save_session(&self, cx: &App) {
        let snapshot = self.capture_session_snapshot(cx);
        let disk_draft = disk_draft_for_snapshot(self.draft_delivered, &snapshot);
        save_session_snapshot(snapshot);
        persist_session_draft_in_background(self.storage_dir(cx), disk_draft, cx);
    }

    pub fn flush_pending_history_clear(&self, cx: &mut Context<Self>) {
        let task = self
            .st
            .update(cx, |s, cx| s.flush_pending_history_clear_async(cx));
        if let Some(task) = task {
            crate::cache::track_history_clear_flush(cx, task);
        }
    }

    pub fn sync_process_cache(&self, cx: &mut App) {
        let snapshot = {
            let s = self.st.read(cx);
            (s.loaded && s.backend.is_some()).then(|| s.capture_snapshot())
        };
        if let Some(snapshot) = snapshot {
            crate::cache::sync_cached_snapshot(cx, snapshot);
        }
    }

    pub fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.inp
            .composer
            .update(cx, |input, cx| input.focus(window, cx));
    }

    /// Devolve o foco ao composer (ou à raiz quando a aba/tela atual não tem composer visível).
    pub fn refocus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (mode, tab, floating_non_composer) = {
            let s = self.st.read(cx);
            (
                s.mode,
                s.tab,
                s.mode == Mode::Floating && (s.phase.busy() || s.has_visible_result()),
            )
        };
        if floating_non_composer {
            self.root_focus.focus(window, cx);
        } else if mode != Mode::Workbench || tab == Tab::Improve {
            self.focus_composer(window, cx);
        } else {
            self.root_focus.focus(window, cx);
        }
    }

    /// Reconcilia o foco após transições de ciclo de vida sem roubá-lo de overlays ou rascunho.
    pub fn reconcile_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_scope(cx).allows_focus_reconciliation() {
            self.refocus(window, cx);
        }
    }

    /// `Ctrl+Shift+E`: Flutuante ⇄ Workbench (do Modo Mini volta para o Flutuante).
    pub fn toggle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if self.st.read(cx).mode == Mode::Floating {
            Mode::Workbench
        } else {
            Mode::Floating
        };
        self.set_mode(next, window, cx);
    }

    /// Encerra a edição de rascunho ao trocar de aba ou modo, salvando automaticamente alterações
    /// pendentes no resultado (preservando `s.undo` via `set_result_text`) com aviso não-bloqueante.
    fn exit_draft_on_navigation(
        &mut self,
        destination_mode: Mode,
        destination_tab: Tab,
        mode_changed: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.editing_draft {
            return;
        }
        let draft_text = self.inp.draft.read(cx).value().to_string();
        let (action, lang) = {
            let s = self.st.read(cx);
            let result_text = s.result.as_ref().map(|r| r.text.as_str());
            (
                draft_action_on_navigation(
                    self.editing_draft,
                    destination_mode,
                    destination_tab,
                    mode_changed,
                    &draft_text,
                    result_text,
                ),
                s.lang,
            )
        };
        match action {
            DraftNavigationAction::KeepEditing => {}
            DraftNavigationAction::ExitSilently => {
                self.editing_draft = false;
            }
            DraftNavigationAction::CommitAndNotify => {
                self.commit_draft(cx);
                let msg = L(lang).t("ui.draft_saved_on_navigation").to_string();
                self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            }
        }
    }

    /// Troca o modo da janela. Entrar no Mini encaixa no canto e liga o "sempre por cima"; sair
    /// dele cancela o timer de recolhimento e o "sempre por cima" e recentraliza a janela.
    pub fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let (previous, tab) = {
            let s = self.st.read(cx);
            (s.mode, s.tab)
        };
        self.exit_draft_on_navigation(mode, tab, mode != previous, cx);
        self.st.update(cx, |s, cx| {
            s.mode = mode;
            s.mini_collapsed = false;
            cx.notify();
        });
        self.pop = None;
        // Antes de qualquer redimensionamento, para o piso antigo não prender o novo tamanho.
        apply_min_size(mode, window);
        if mode == Mode::Mini {
            self.enter_mini(window, cx);
        } else {
            if previous == Mode::Mini {
                self.mini_collapse_task = None;
                self.mini_hovered = false;
            }
            if mode == Mode::Floating {
                self.last_floating_height = self.current_floating_height(cx);
            }
            self.apply_mode_geometry(mode, window, cx);
        }
        self.refocus(window, cx);
        cx.notify();
    }

    /// Atalho do Modo Flutuante: expande para o Workbench já na aba `tab`.
    pub fn open_workbench_at(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.st.read(cx).mode;
        self.exit_draft_on_navigation(Mode::Workbench, tab, previous != Mode::Workbench, cx);
        self.st.update(cx, |s, cx| {
            s.tab = tab;
            s.on_tab_entered(tab, cx);
            cx.notify();
        });
        if tab == Tab::Settings {
            self.fill_settings_inputs(window, cx);
        }
        self.set_mode(Mode::Workbench, window, cx);
    }

    /// Abre o Workbench na aba Modelos e, se houver perfil correspondente, abre o modal focado em `focus`.
    pub fn open_profile_modal_in_workbench(
        &mut self,
        profile_id: Option<&str>,
        focus: ModalFocusTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let profile = {
            let s = self.st.read(cx);
            let target_id = profile_id
                .or_else(|| s.result.as_ref().and_then(|r| r.profile_id.as_deref()))
                .or(s.settings.preferred_profile_id.as_deref());
            target_id
                .and_then(|id| s.profiles.iter().find(|p| p.id == id).cloned())
                .or_else(|| s.profiles.iter().find(|p| p.enabled).cloned())
                .or_else(|| s.profiles.first().cloned())
        };
        self.open_workbench_at(Tab::Models, window, cx);
        if let Some(profile) = profile {
            self.open_provider_modal_focused(Some(profile), focus, window, cx);
        }
    }

    /// Abre o Workbench na aba Configurações e foca o campo de timeout.
    pub fn open_timeout_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_workbench_at(Tab::Settings, window, cx);
        self.settings_scroll.set_offset(Point::default());
        self.inp
            .timeout_secs
            .update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    /// Valida e salva o valor digitado no campo de timeout das Configurações.
    pub fn apply_timeout_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.inp.timeout_secs.read(cx).value().to_string();
        match crate::views::settings::apply_timeout_value(&raw, &mut self.timeout_error) {
            Ok(secs) => {
                self.inp
                    .timeout_secs
                    .update(cx, |i, cx| i.set_value(secs.to_string(), window, cx));
                self.st.update(cx, |s, cx| {
                    s.set_timeout_seconds(secs, cx);
                    let msg = s.l().f("ui.timeout_saved", &[("secs", &secs.to_string())]);
                    s.notify_user(msg, cx);
                });
                cx.notify();
            }
            Err(key) => {
                let msg = self.st.read(cx).l().t(key).to_string();
                self.st.update(cx, |s, cx| s.notify_user(msg, cx));
                cx.notify();
            }
        }
    }

    /// Abre o Workbench na aba Modelos e imediatamente exibe o modal "Adicionar Provedor de IA".
    pub fn open_provider_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_workbench_at(Tab::Models, window, cx);
        self.open_provider_modal(None, window, cx);
    }

    // ---------------------------------------------------------------------------------------
    // Modo Mini: canto, sempre por cima, recolher/expandir guiado por eventos (zero polling)
    // ---------------------------------------------------------------------------------------

    fn enter_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mini_hovered = false;
        self.mini_collapse_task = None;
        self.apply_mode_geometry(Mode::Mini, window, cx);
        // Antes de `Loaded` as preferências ainda são as padrão; o evento reavalia depois.
        if self.st.read(cx).loaded {
            self.schedule_mini_collapse(window, cx);
        }
    }

    pub fn reposition_on_active_monitor(&self, mode: Mode, window: &Window, cx: &App) {
        self.apply_mode_geometry(mode, window, cx);
    }

    fn apply_mode_geometry(&self, mode: Mode, window: &Window, cx: &App) {
        let state = self.st.clone();
        let composer_lines = self.composer_lines(cx);
        let previous_hwnd = self.previous.previous().0 as isize;
        window
            .spawn(cx, async move |cx| {
                let Ok(Some((hwnd, size, corner))) = cx.update(|window, cx| {
                    let state = state.read(cx);
                    if state.mode != mode {
                        return None;
                    }
                    let size = if mode == Mode::Mini && state.mini_collapsed {
                        size(px(MINI_PEEK_SIZE.0), px(MINI_PEEK_SIZE.1))
                    } else if mode == Mode::Floating {
                        size(
                            px(FLOATING_SIZE.0),
                            px(floating_height(state, composer_lines)),
                        )
                    } else {
                        mode_size(mode)
                    };
                    let corner = (mode == Mode::Mini).then(|| state.prefs.mini_corner.platform());
                    Some((hwnd_of(window)?, size, corner))
                }) else {
                    return;
                };
                let monitor = match active_monitor(previous_hwnd, hwnd) {
                    Ok(monitor) => monitor,
                    Err(error) => {
                        eprintln!("PromptLens: {error}");
                        let _ = cx.update(|window, _| window.resize(size));
                        return;
                    }
                };
                let (width, height) = logical_to_physical_size(
                    f32::from(size.width),
                    f32::from(size.height),
                    monitor.dpi,
                );

                // SetWindowPos chama WM_SIZE/WM_MOVE de forma síncrona. Fora de cx.update, o
                // callback do GPUI pode acessar a janela e atualizar o viewport antes de desenhar.
                let result = if let Some(corner) = corner {
                    position_window_corner(hwnd, monitor.work_area, corner, width, height, 0, true)
                } else {
                    center_window(hwnd, monitor.work_area, width, height)
                };
                if let Err(error) = result {
                    eprintln!("PromptLens: {error}");
                    let _ = cx.update(|window, _| window.resize(size));
                }
            })
            .detach();
    }

    pub fn mini_expand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mini_collapse_task = None;
        if self.st.read(cx).mini_collapsed {
            self.st.update(cx, |s, cx| {
                s.mini_collapsed = false;
                cx.notify();
            });
            self.apply_mode_geometry(Mode::Mini, window, cx);
            self.focus_composer(window, cx);
            // Aberto pelo atalho com o cursor longe: volta a recolher, como antes.
            self.reconcile_mini_collapse(window, cx);
            cx.notify();
        }
    }

    fn mini_collapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mini_collapse_task = None;
        self.mini_hovered = false;
        self.st.update(cx, |s, cx| {
            s.mini_collapsed = true;
            cx.notify();
        });
        self.pop = None;
        self.apply_mode_geometry(Mode::Mini, window, cx);
        cx.notify();
    }

    /// Entrada/saída do cursor na janela Mini: entrar cancela o recolhimento; sair agenda um único timer.
    pub fn on_mini_hover(&mut self, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.mini_hovered = hovered;
        if hovered {
            self.mini_collapse_task = None;
        } else {
            self.schedule_mini_collapse(window, cx);
        }
    }

    /// Reavalia o auto-ocultar do Modo Mini quando um bloqueador termina (popover, form, melhoria).
    pub fn reconcile_mini_collapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_hovered {
            self.mini_collapse_task = None;
            return;
        }
        self.schedule_mini_collapse(window, cx);
    }

    fn schedule_mini_collapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const HOVER_EXIT_DELAY: Duration = Duration::from_millis(400);
        const TYPING_GRACE: Duration = Duration::from_millis(1500);

        if !can_auto_collapse_mini(
            self.st.read(cx),
            self.mini_hovered,
            self.pop.is_some(),
            self.quick_form.is_some(),
        ) {
            self.mini_collapse_task = None;
            return;
        }

        let typing_wait = self
            .last_typed
            .and_then(|t| TYPING_GRACE.checked_sub(t.elapsed()))
            .unwrap_or(Duration::ZERO);
        let delay = HOVER_EXIT_DELAY.max(typing_wait);

        self.mini_collapse_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !can_auto_collapse_mini(
                    this.st.read(cx),
                    this.mini_hovered,
                    this.pop.is_some(),
                    this.quick_form.is_some(),
                ) {
                    this.mini_collapse_task = None;
                    return;
                }
                if let Some(remaining) = this
                    .last_typed
                    .and_then(|t| TYPING_GRACE.checked_sub(t.elapsed()))
                    && !remaining.is_zero()
                {
                    this.schedule_mini_collapse(window, cx);
                    return;
                }
                // Verificação pontual (one-shot): se o cursor estiver na `drag_region()` do cabeçalho,
                // o GPUI pode não disparar hover, mas o cursor ainda está dentro da janela.
                if let (Some(hwnd), Some((cx_px, cy_px))) = (hwnd_of(window), cursor_pos())
                    && window_rect(hwnd).is_some_and(|rect| point_in_rect(cx_px, cy_px, rect))
                {
                    // Sair direto da `drag_region()` para fora não gera novo evento de hover,
                    // então reagenda em vez de desistir.
                    this.schedule_mini_collapse(window, cx);
                    return;
                }
                this.mini_collapse(window, cx);
            });
        }));
    }

    pub fn set_mini_corner(
        &mut self,
        corner: MiniCorner,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.st.update(cx, |s, cx| {
            s.prefs.mini_corner = corner;
            s.save_prefs(cx);
            cx.notify();
        });
        if self.st.read(cx).mode == Mode::Mini {
            self.apply_mode_geometry(Mode::Mini, window, cx);
        }
        cx.notify();
    }

    pub fn set_mini_auto_hide(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| {
            s.prefs.mini_auto_hide = on;
            s.save_prefs(cx);
            cx.notify();
        });
        if !on {
            self.mini_expand(window, cx);
        } else {
            self.reconcile_mini_collapse(window, cx);
        }
        cx.notify();
    }

    pub fn switch_workbench_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_scope(cx).allows_window_shortcuts() {
            return;
        }
        if self.st.read(cx).mode == Mode::Workbench {
            self.set_tab(tab, window, cx);
        }
    }

    /// `Ctrl+1..8` (`append = false`) e `Ctrl+Shift+1..8` (`append = true`) só disparam na tela
    /// principal (nunca durante uma edição ou melhoria).
    pub fn run_slot_shortcut(
        &mut self,
        n: usize,
        append: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.focus_scope(cx) == FocusScope::Main {
            self.run_slot(n, append, window, cx);
        }
    }

    pub fn set_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.st.read(cx).mode;
        self.exit_draft_on_navigation(mode, tab, false, cx);
        self.st.update(cx, |s, cx| {
            s.tab = tab;
            s.on_tab_entered(tab, cx);
            cx.notify();
        });
        if tab == Tab::Settings {
            self.fill_settings_inputs(window, cx);
        }
        self.pop = None;
        self.refocus(window, cx);
        cx.notify();
    }

    pub fn open_pop(&mut self, pop: Pop, window: &mut Window, cx: &mut Context<Self>) {
        self.open_pop_at(pop, None, window, cx);
    }

    pub fn open_pop_at(
        &mut self,
        pop: Pop,
        anchor: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hotkey_rec.is_some()
            || self.quick_form.is_some()
            || self.st.read(cx).draft.is_some()
        {
            return;
        }
        if self.pop == Some(pop) {
            return self.close_pop(window, cx);
        }
        self.style_query.clear();
        self.clear_inline_triggers();
        self.pop = Some(pop);
        self.pop_anchor = anchor;
        self.pop_sel = 0;
        self.mini_collapse_task = None;
        if pop == Pop::Level {
            let rank = self.st.read(cx).level.rank() as usize;
            self.pop_sel = rank;
        }
        if pop == Pop::PinFile {
            self.st
                .update(cx, |s, cx| s.load_project_files_if_needed(cx));
            self.inp
                .pin_file_query
                .update(cx, |input, cx| input.set_value(String::new(), window, cx));
        }
        if pop == Pop::Model {
            let s = self.st.read(cx);
            if let Some(active_id) = s.active_profile_id()
                && let Some(pos) = s.profiles.iter().position(|p| p.id == active_id)
            {
                self.pop_sel = pos;
            }
        }
        if pop == Pop::QuickPrompts {
            self.inp
                .quick_search
                .update(cx, |input, cx| input.set_value(String::new(), window, cx));
        }
        self.focus_pop_container(pop, window, cx);
        cx.notify();
    }

    fn focus_pop_container(&mut self, pop: Pop, window: &mut Window, cx: &mut Context<Self>) {
        if pop == Pop::Projects {
            if !self
                .inp
                .project_filter
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            {
                self.inp
                    .project_filter
                    .update(cx, |input, cx| input.focus(window, cx));
            }
        } else if pop == Pop::PinFile {
            if !self
                .inp
                .pin_file_query
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            {
                self.inp
                    .pin_file_query
                    .update(cx, |input, cx| input.focus(window, cx));
            }
        } else if pop == Pop::QuickPrompts {
            if !self
                .inp
                .quick_search
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            {
                self.inp
                    .quick_search
                    .update(cx, |input, cx| input.focus(window, cx));
            }
        } else if !self.overlay_focus.is_focused(window) {
            self.overlay_focus.focus(window, cx);
        }
    }

    pub fn close_pop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pop.take().is_some() {
            self.pop_anchor = None;
            self.inspect = false;
            self.refocus(window, cx);
            self.reconcile_mini_collapse(window, cx);
            cx.notify();
        }
    }

    pub fn on_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hotkey_rec.is_some() {
            return;
        }
        if should_dismiss_inline_trigger_on_escape(
            self.quick_form.is_some(),
            self.pop.is_some(),
            self.has_active_inline_triggers(cx),
        ) {
            self.dismiss_inline_triggers(cx);
            return;
        }
        let (draft_open, mode, tab, rules_tab, has_visible_result, busy) = {
            let s = self.st.read(cx);
            (
                s.draft.is_some(),
                s.mode,
                s.tab,
                s.rules_tab,
                s.has_visible_result(),
                s.phase.busy(),
            )
        };
        let editing_draft_visible = is_editing_draft_visible(
            self.editing_draft,
            mode,
            tab,
            has_visible_result,
            self.comparing,
        );
        let active_inline_edit = visible_inline_edit(
            mode,
            tab,
            rules_tab,
            InlineEditPresence {
                rule: self.rule_edit.is_some(),
                structure: self.struct_edit.is_some(),
                quick: self.quick_edit.is_some(),
                folder: self.folder_edit.is_some(),
            },
        );
        match escape_action(
            self.quick_form.is_some(),
            self.pop.is_some(),
            draft_open,
            editing_draft_visible,
            active_inline_edit.is_some(),
            busy,
            self.comparing,
            has_visible_result,
            mode,
        ) {
            EscapeAction::CloseQuickForm => {
                self.quick_form = None;
                self.refocus(window, cx);
                self.reconcile_mini_collapse(window, cx);
                cx.notify();
            }
            EscapeAction::ClosePop => self.close_pop(window, cx),
            EscapeAction::CloseDraft => self.close_provider_modal(window, cx),
            EscapeAction::StopEditingDraft => {
                // Rascunho alterado só é descartado no 2º `Esc`.
                if !self.confirm_discard_if_dirty(
                    self.is_draft_dirty(cx),
                    "discard-draft",
                    "ui.confirm_discard_draft",
                    cx,
                ) {
                    return;
                }
                self.editing_draft = false;
                self.refocus(window, cx);
                cx.notify();
            }
            EscapeAction::CloseInlineEdit => {
                if let Some(confirm_id) = self.active_dirty_inline_confirm_id(cx)
                    && !self.confirm_discard_if_dirty(
                        true,
                        confirm_id,
                        "ui.confirm_discard_edit",
                        cx,
                    )
                {
                    return;
                }
                clear_visible_inline_edit(
                    active_inline_edit,
                    &mut self.rule_edit,
                    &mut self.struct_edit,
                    &mut self.quick_edit,
                    &mut self.folder_edit,
                );
                self.refocus(window, cx);
                cx.notify();
            }
            EscapeAction::CancelEnhance => {
                self.st.update(cx, |s, cx| s.cancel_enhance(cx));
                self.refocus(window, cx);
            }
            EscapeAction::ExitCompare => {
                self.comparing = false;
                self.st.update(cx, |s, _| {
                    s.compare_base = CompareBase::Original;
                });
                self.refocus(window, cx);
                cx.notify();
            }
            EscapeAction::ReturnToInput => self.return_to_input(window, cx),
            EscapeAction::CloseWindow => {
                self.flush_pending_history_clear(cx);
                self.save_session(cx);
                self.sync_process_cache(cx);
                close_window(window, cx, self.previous, PasteKind::None)
            }
            EscapeAction::None => {}
        }
    }

    // ---------------------------------------------------------------------------------------
    // Composer e ações
    // ---------------------------------------------------------------------------------------

    pub fn composer_text(&self, cx: &App) -> String {
        self.inp.composer.read(cx).value().to_string()
    }

    pub fn composer_lines(&self, cx: &App) -> usize {
        self.inp.composer.read(cx).value().split('\n').count()
    }

    fn current_floating_height(&self, cx: &App) -> f32 {
        floating_height(self.st.read(cx), self.composer_lines(cx))
    }

    pub fn set_composer(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.inp
            .composer
            .update(cx, |input, cx| input.set_value(text.clone(), window, cx));
        self.st.update(cx, |s, cx| s.refresh_context(text, cx));
    }

    /// Texto capturado da seleção da janela anterior: substitui o composer e descarta o
    /// resultado de uma sessão restaurada, para que ele não esconda nem seja colado no lugar do
    /// texto novo.
    pub fn set_captured_selection(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_draft = false;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, _| {
            s.result = None;
            s.phase = Phase::Idle;
            s.mini_review_pending = false;
            s.captured_selection = (!text.is_empty()).then(|| text.to_string());
        });
        self.set_composer(text, window, cx);
        if !self.mini_hovered {
            self.reconcile_mini_collapse(window, cx);
        }
    }

    /// Volta do cartão de resultado do Modo Flutuante para o composer preservando `result` e `undo`.
    pub fn return_to_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.comparing = false;
        self.st.update(cx, |s, _| {
            s.compare_base = CompareBase::Original;
        });
        if self.composer_text(cx).trim().is_empty()
            && let Some(original) = self
                .st
                .read(cx)
                .result
                .as_ref()
                .map(|r| r.original.clone())
                .filter(|text| !text.trim().is_empty())
        {
            self.set_composer(&original, window, cx);
        }
        self.st.update(cx, |s, cx| {
            if s.return_to_input_state() {
                cx.notify();
            }
        });
        self.focus_composer(window, cx);
        cx.notify();
    }

    pub fn scroll_improve_to_composer(&mut self, cx: &mut Context<Self>) {
        let y = self.improve_scroll_tracker.mark_jump_to_composer();
        self.improve_scroll.set_offset(point(px(0.), px(y)));
        cx.notify();
    }

    pub fn scroll_improve_to_result(&mut self, cx: &mut Context<Self>) {
        let max_y = f32::from(self.improve_scroll.max_offset().y);
        let (y, _pending) = self.improve_scroll_tracker.mark_jump_to_result(max_y);
        self.improve_scroll.set_offset(point(px(0.), px(y)));
        cx.notify();
    }

    pub fn enhance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer_text(cx);
        let unconfigured = {
            let s = self.st.read(cx);
            s.loaded && s.primary_model_line(s.lang).is_none()
        };
        if unconfigured {
            self.pop = None;
            self.st.update(cx, |s, cx| {
                s.mini_review_pending = false;
                let msg = s.l().t("ui.setup_required_notice").to_string();
                s.notify_user(msg, cx);
            });
            self.open_provider_setup(window, cx);
            return;
        }
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.enhance(text, cx);
        });
    }

    pub fn enhance_with_profile(&mut self, profile_id: String, cx: &mut Context<Self>) {
        let composer = self.composer_text(cx);
        let text = if !composer.trim().is_empty() {
            composer
        } else {
            self.st
                .read(cx)
                .visible_result()
                .map(|r| r.original.clone())
                .unwrap_or(composer)
        };
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.enhance_with_profile(text, profile_id, cx);
        });
    }

    pub fn copy_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.copy_text(message, cx);
    }

    pub fn dismiss_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| s.dismiss_error(cx));
        self.refocus(window, cx);
        self.reconcile_mini_collapse(window, cx);
    }

    pub fn regenerate(&mut self, cx: &mut Context<Self>) {
        let original = self
            .st
            .read(cx)
            .visible_result()
            .map(|r| r.original.clone());
        let text = original.unwrap_or_else(|| self.composer_text(cx));
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            // `enhance` empilha o resultado atual no desfazer: regenerar também pode ser desfeito.
            s.enhance(text, cx);
        });
    }

    pub fn refine(&mut self, cx: &mut Context<Self>) {
        let instruction = self.inp.followup.read(cx).value().to_string();
        if instruction.trim().is_empty() {
            return;
        }
        // Comita edições do rascunho antes de enviar o refinamento para o modelo partir do texto editado.
        self.commit_draft(cx);
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.refine(instruction, cx);
        });
    }

    /// Continua uma resposta truncada com o rascunho preservado na pilha de desfazer.
    pub fn continue_truncated(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.continue_truncated(cx);
        });
    }

    /// Inicia uma comparação A/B paralela a partir do texto atual do composer.
    pub fn start_ab_compare(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        let text = self.composer_text(cx);
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.start_ab_compare(text, cx);
        });
        cx.notify();
    }

    /// Alterna o painel "Ver alterações" e dispara o carregamento assíncrono do histórico SQLite.
    pub fn toggle_comparing(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.comparing = !self.comparing;
        let opening = self.comparing;
        self.st.update(cx, |s, cx| {
            s.compare_base = CompareBase::Original;
            if opening && let Some(original) = s.result.as_ref().map(|r| r.original.clone()) {
                s.load_compare_history(original, cx);
            }
        });
        cx.notify();
    }

    /// Texto que será entregue: o rascunho em edição, o resultado visível ou, sem resultado, o composer.
    pub fn delivery_text(&self, cx: &App) -> String {
        let state = self.st.read(cx);
        let draft = self.inp.draft.read(cx).value();
        let composer = self.inp.composer.read(cx).value();
        let result = state.visible_result().map(|r| r.text.as_str());
        let editing_draft = is_draft_editing_active(
            self.editing_draft,
            state.mode,
            state.tab,
            state.has_visible_result(),
        );
        let text = resolve_delivery_source(editing_draft, &draft, result, &composer);
        state.expand_for_delivery(text, cx)
    }

    /// `true` quando há texto não vazio pronto para entrega (sem ler a área de transferência).
    pub fn has_delivery_text(&self, cx: &App) -> bool {
        let state = self.st.read(cx);
        let draft = self.inp.draft.read(cx).value();
        let composer = self.inp.composer.read(cx).value();
        let result = state.visible_result().map(|r| r.text.as_str());
        let editing_draft = is_draft_editing_active(
            self.editing_draft,
            state.mode,
            state.tab,
            state.has_visible_result(),
        );
        !resolve_delivery_source(editing_draft, &draft, result, &composer)
            .trim()
            .is_empty()
    }

    /// Mostra nos campos de texto das Configurações os valores salvos.
    pub fn fill_settings_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (terminal, editor, sync, template, timeout) = {
            let s = self.st.read(cx);
            (
                s.prefs.external_terminal.clone(),
                s.prefs.editor.clone(),
                s.settings.sync_file_path.clone().unwrap_or_default(),
                s.prefs.cli_template.clone(),
                s.settings.timeout_seconds.to_string(),
            )
        };
        for (input, value) in [
            (&self.inp.terminal, terminal),
            (&self.inp.editor, editor),
            (&self.inp.sync_path, sync),
            (&self.inp.cli_template, template),
            (&self.inp.timeout_secs, timeout),
        ] {
            input.update(cx, |i, cx| i.set_value(value, window, cx));
        }
        if crate::views::settings::clear_timeout_error(&mut self.timeout_error) {
            cx.notify();
        }
    }

    // ---------------------------------------------------------------------------------------
    // Trava de 2 cliques (D13): o 1º clique arma (destaque vermelho), o 2º executa
    // ---------------------------------------------------------------------------------------

    /// `true` no 2º clique (executa); no 1º só arma e some sozinho depois de 4 s.
    pub fn confirm_click(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.armed.as_deref() == Some(id) {
            self.armed = None;
            cx.notify();
            return true;
        }
        self.armed = Some(id.to_string());
        let armed = id.to_string();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |this, cx| {
                if this.armed.as_deref() == Some(armed.as_str()) {
                    this.armed = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
        false
    }

    pub(crate) fn confirm_discard_if_dirty(
        &mut self,
        dirty: bool,
        confirm_id: &str,
        i18n_key: &'static str,
        cx: &mut Context<Self>,
    ) -> bool {
        if dirty && !self.confirm_click(confirm_id, cx) {
            let msg = self.st.read(cx).l().t(i18n_key).to_string();
            self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            return false;
        }
        true
    }

    pub(crate) fn cancel_inline_edit(
        &mut self,
        dirty: bool,
        confirm_id: &str,
        clear: impl FnOnce(&mut Self),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.confirm_discard_if_dirty(dirty, confirm_id, "ui.confirm_discard_edit", cx) {
            return;
        }
        clear(self);
        self.refocus(window, cx);
        cx.notify();
    }

    pub fn is_armed(&self, id: &str) -> bool {
        self.armed.as_deref() == Some(id)
    }

    pub(crate) fn is_draft_dirty(&self, cx: &App) -> bool {
        if !self.editing_draft {
            return false;
        }
        let s = self.st.read(cx);
        let Some(result) = s.visible_result() else {
            return false;
        };
        let draft = self.inp.draft.read(cx).value();
        has_unsaved_draft_edits(true, &draft, Some(result.text.as_str()))
    }

    pub fn is_provider_draft_dirty(&self, cx: &App) -> bool {
        let s = self.st.read(cx);
        let Some(draft) = s.draft.as_ref() else {
            return false;
        };
        let label = self.inp.prov_label.read(cx).value();
        let model = self.inp.prov_model.read(cx).value();
        let base_url = self.inp.prov_url.read(cx).value();
        let api_key = self.inp.prov_key.read(cx).value();
        let command = self.inp.prov_cmd.read(cx).value();
        let custom_args = self.inp.prov_args.read(cx).value();
        let max_tokens = self.inp.prov_max_tokens.read(cx).value();
        draft.is_dirty(
            &label,
            &model,
            &base_url,
            &api_key,
            &command,
            &custom_args,
            &max_tokens,
        )
    }

    pub fn is_rule_edit_dirty(&self, cx: &App) -> bool {
        self.rule_edit
            .as_ref()
            .is_some_and(|edit| edit.is_dirty(&self.inp.rule_body.read(cx).value()))
    }

    pub fn is_struct_edit_dirty(&self, cx: &App) -> bool {
        self.struct_edit.as_ref().is_some_and(|edit| {
            edit.is_dirty(
                &self.inp.struct_label.read(cx).value(),
                &self.inp.struct_sections.read(cx).value(),
            )
        })
    }

    pub fn sync_inline_triggers(&mut self, cx: &mut Context<Self>) {
        if self.pop.is_some() || self.quick_form.is_some() {
            self.clear_inline_triggers();
            return;
        }
        let text = self.composer_text(cx);
        if self.inline_triggers.dismissed_draft.as_deref() == Some(text.as_str()) {
            self.inline_triggers.token = None;
            self.inline_triggers.range = None;
            self.inline_triggers.selected = 0;
            return;
        }
        self.inline_triggers.dismissed_draft = None;
        let matched = {
            let s = self.st.read(cx);
            match_inline_triggers(&s.quick_lib.prompts, s.project_key().as_deref(), &text)
                .map(|lookup| (lookup.token.to_string(), lookup.range, lookup.matches.len()))
        };
        match matched {
            Some((token, range, count)) => {
                if self.inline_triggers.token.as_deref() != Some(token.as_str())
                    || self.inline_triggers.selected >= count
                {
                    self.inline_triggers.selected = 0;
                }
                self.inline_triggers.token = Some(token);
                self.inline_triggers.range = Some(range);
            }
            None => {
                self.inline_triggers.token = None;
                self.inline_triggers.range = None;
                self.inline_triggers.selected = 0;
            }
        }
        cx.notify();
    }

    pub fn inline_trigger_count(&self, cx: &App) -> usize {
        if self.pop.is_some() || self.quick_form.is_some() || self.inline_triggers.token.is_none() {
            return 0;
        }
        let text = self.composer_text(cx);
        if self.inline_triggers.dismissed_draft.as_deref() == Some(text.as_str()) {
            return 0;
        }
        let s = self.st.read(cx);
        match_inline_triggers(&s.quick_lib.prompts, s.project_key().as_deref(), &text)
            .map_or(0, |lookup| lookup.matches.len())
    }

    pub fn has_active_inline_triggers(&self, cx: &App) -> bool {
        self.inline_trigger_count(cx) > 0
    }

    pub fn dismiss_inline_triggers(&mut self, cx: &mut Context<Self>) {
        self.inline_triggers.dismissed_draft = Some(self.composer_text(cx));
        self.inline_triggers.token = None;
        self.inline_triggers.range = None;
        self.inline_triggers.selected = 0;
        cx.notify();
    }

    pub fn clear_inline_triggers(&mut self) {
        self.inline_triggers.token = None;
        self.inline_triggers.range = None;
        self.inline_triggers.selected = 0;
    }

    pub fn select_inline_trigger_delta(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.inline_trigger_count(cx);
        if count == 0 {
            return;
        }
        let next = (self.inline_triggers.selected as isize + delta).rem_euclid(count as isize);
        self.inline_triggers.selected = next as usize;
        cx.notify();
    }

    pub fn confirm_inline_trigger(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.composer_text(cx);
        let picked = {
            let s = self.st.read(cx);
            match_inline_triggers(&s.quick_lib.prompts, s.project_key().as_deref(), &text).and_then(
                |lookup| {
                    let chosen = lookup.matches.get(index)?;
                    Some((chosen.prompt.id.clone(), lookup.range))
                },
            )
        };
        let Some((id, range)) = picked else {
            self.clear_inline_triggers();
            cx.notify();
            return;
        };
        self.run_quick_inline_trigger(&id, range, window, cx);
    }

    pub fn is_quick_edit_dirty(&self, cx: &App) -> bool {
        self.quick_edit.as_ref().is_some_and(|edit| {
            edit.is_dirty(
                &self.inp.quick_title.read(cx).value(),
                &self.inp.quick_trigger.read(cx).value(),
                &self.inp.quick_text.read(cx).value(),
            )
        })
    }

    pub fn is_folder_edit_dirty(&self, cx: &App) -> bool {
        self.folder_edit
            .as_ref()
            .is_some_and(|edit| edit.is_dirty(&self.inp.quick_folder.read(cx).value()))
    }

    pub fn active_dirty_inline_confirm_id(&self, cx: &App) -> Option<&'static str> {
        let visible_edit = self.visible_inline_edit(cx);
        let is_dirty = match visible_edit {
            Some(VisibleInlineEdit::Rule) => self.is_rule_edit_dirty(cx),
            Some(VisibleInlineEdit::Struct) => self.is_struct_edit_dirty(cx),
            Some(VisibleInlineEdit::Quick) => self.is_quick_edit_dirty(cx),
            Some(VisibleInlineEdit::Folder) => self.is_folder_edit_dirty(cx),
            None => false,
        };
        dirty_inline_confirm_id(visible_edit, is_dirty)
    }

    pub fn undo_result(&mut self, cx: &mut Context<Self>) {
        if self.st.read(cx).undo.is_empty() {
            return;
        }
        if !self.confirm_discard_if_dirty(
            self.is_draft_dirty(cx),
            "undo-discard-draft",
            "ui.confirm_undo_discard_draft",
            cx,
        ) {
            return;
        }
        self.editing_draft = false;
        self.comparing = false;
        self.st.update(cx, |s, cx| s.undo(cx));
        cx.notify();
    }

    pub fn start_editing_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .st
            .read(cx)
            .result
            .as_ref()
            .map(|r| r.text.clone())
            .unwrap_or_default();
        self.inp.draft.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
        });
        self.comparing = false;
        self.editing_draft = true;
        cx.notify();
    }

    pub fn commit_draft(&mut self, cx: &mut Context<Self>) {
        if !self.editing_draft {
            return;
        }
        let text = self.inp.draft.read(cx).value().to_string();
        self.st.update(cx, |s, cx| s.set_result_text(text, cx));
        self.editing_draft = false;
        cx.notify();
    }

    pub fn finish_editing_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.refocus(window, cx);
    }

    pub fn copy_text(&mut self, text: String, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let msg = self.st.read(cx).l().t("ui.copied").to_string();
        self.st.update(cx, |s, cx| s.notify_user(msg, cx));
    }

    pub fn copy_delivery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, _| s.mini_review_pending = false);
        self.commit_draft(cx);
        let text = self.delivery_text(cx);
        let has_text = !text.trim().is_empty();
        if has_text {
            self.draft_delivered = true;
            persist_session_draft_in_background(self.storage_dir(cx), None, cx);
        }
        self.copy_text(text, cx);
        if has_text {
            self.st.update(cx, |s, cx| {
                if s.clear_paste_recovery() {
                    cx.notify();
                }
            });
        }
        self.reconcile_mini_collapse(window, cx);
    }

    pub fn dismiss_paste_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| {
            if s.clear_paste_recovery() {
                cx.notify();
            }
        });
        self.refocus(window, cx);
        self.reconcile_mini_collapse(window, cx);
    }

    pub fn paste_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, _| s.mini_review_pending = false);
        self.commit_draft(cx);
        let text = self.delivery_text(cx);
        self.paste_text(text, window, cx);
        self.reconcile_mini_collapse(window, cx);
    }

    fn report_paste_error(&mut self, error: &PasteError, text: String, cx: &mut Context<Self>) {
        eprintln!("PromptLens: paste failed: {error}");
        let msg = crate::i18n::format_paste_error(self.st.read(cx).lang, error);
        // O texto continua no composer/resultado; só avisamos e deixamos copiar.
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.st.update(cx, |s, cx| s.notify_user(msg, cx));
    }

    pub fn paste_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        if text.trim().is_empty() || !begin_paste_in_flight(&mut self.paste_in_flight) {
            return;
        }
        self.commit_draft(cx);
        let (mode, preserve_clipboard, lang) = {
            let s = self.st.read(cx);
            (
                PasteMode::from_pref(&s.prefs.paste_shortcut),
                s.prefs.preserve_clipboard,
                s.lang,
            )
        };
        let previous = self.previous;
        let owner = previous.validate_target().and_then(|()| {
            let handle =
                window
                    .window_handle()
                    .map_err(|e| PasteError::WindowHandleUnavailable {
                        detail: Some(e.to_string()),
                    })?;
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return Err(PasteError::WindowHandleUnavailable { detail: None });
            };
            Ok(handle.hwnd.get())
        });
        let owner = match owner {
            Ok(owner) => owner,
            Err(error) => {
                self.paste_in_flight = false;
                self.report_paste_error(&error, text, cx);
                return;
            }
        };
        let paste_payload = text.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    prepare_paste_clipboard(previous, owner, &paste_payload, preserve_clipboard)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.paste_in_flight = false;
                match result {
                    // Janela elevada (UIPI): o Windows descartaria o Ctrl+V. O texto fica no clipboard
                    // e a janela do PromptLens continua aberta com o aviso, sem fingir que colou.
                    Ok((true, _)) => {
                        let msg = L(this.st.read(cx).lang).t("ui.paste_elevated").to_string();
                        this.st.update(cx, |s, cx| s.notify_user(msg, cx));
                    }
                    Ok((false, backup)) => {
                        let (window_mode, guards) = this.st.update(cx, |s, _| {
                            s.paste_recovery = None;
                            s.paste_manual_retry_only = false;
                            let guards = s
                                .result
                                .as_ref()
                                .map(|r| r.redacted_files.clone())
                                .unwrap_or_default();
                            (s.mode, guards)
                        });
                        this.flush_pending_history_clear(cx);
                        this.save_session(cx);
                        retain_delivered_redacted_files(guards);
                        this.sync_process_cache(cx);
                        close_window(
                            window,
                            cx,
                            previous,
                            PasteKind::Paste {
                                mode,
                                window_mode,
                                lang,
                                backup,
                            },
                        );
                    }
                    Err(error) => {
                        this.report_paste_error(&error, text, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// `Disparar CLI`: copia o prompt (reserva) e abre o terminal externo na pasta do projeto com
    /// o agente escolhido. Nunca pressiona Enter por você.
    pub fn launch_cli(&mut self, kind: Option<CliKind>, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        let text = self.delivery_text(cx);
        if !text.trim().is_empty() {
            self.draft_delivered = true;
            persist_session_draft_in_background(self.storage_dir(cx), None, cx);
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        let (dir, lang, terminal, template) = {
            let s = self.st.read(cx);
            (
                s.project_path(),
                s.lang,
                s.prefs.external_terminal.clone(),
                s.prefs.cli_template.clone(),
            )
        };
        let target = kind
            .and_then(|k| {
                k.binary().map(|binary| LaunchTarget::Binary {
                    binary: binary.to_string(),
                    prompt_flag: k.interactive_prompt_flag().map(str::to_string),
                })
            })
            .or_else(|| {
                (!template.trim().is_empty())
                    .then(|| LaunchTarget::CustomTemplate(template.clone()))
            });
        // Sem CLI escolhida e sem template: só abre o terminal (o prompt está no clipboard).
        let request = LaunchRequest {
            dir,
            target,
            terminal,
            prompt: text,
            messages: crate::i18n::terminal_messages(lang),
        };
        self.pop = None;
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { WindowsTerminalLauncher.launch(&request) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let msg = match outcome {
                    Ok(()) => L(lang).t("ui.cli_copied_note").to_string(),
                    Err(error) => {
                        eprintln!("PromptLens: terminal launch failed: {error}");
                        crate::i18n::format_terminal_launch_error(lang, &error)
                    }
                };
                this.st.update(cx, |s, cx| s.notify_user(msg, cx));
            });
        })
        .detach();
        cx.notify();
    }

    pub fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        if self.pop.take().is_some() {
            self.reconcile_mini_collapse(window, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| {
                    let text = this.composer_text(cx);
                    this.st.update(cx, |s, cx| s.add_project(path, text, cx));
                    this.refocus(window, cx);
                });
            }
        })
        .detach();
    }

    pub fn pick_attachments(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.st
                        .update(cx, |s, cx| s.add_attachment_paths(paths, cx))
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_single_file(
        &mut self,
        cx: &mut Context<Self>,
        on_pick: impl FnOnce(&mut AppState, PathBuf, &mut Context<AppState>) + 'static,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.st.update(cx, |s, cx| on_pick(s, path, cx));
                });
            }
        })
        .detach();
    }

    pub fn on_drop_paths(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let list = paths.paths().to_vec();
        if !list.is_empty() {
            self.st.update(cx, |s, cx| s.add_attachment_paths(list, cx));
        }
    }

    // ---------------------------------------------------------------------------------------
    // Teclado dos popovers (o foco fica no `overlay_focus` enquanto um popover está aberto)
    // ---------------------------------------------------------------------------------------

    pub fn on_overlay_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pop) = self.pop else { return };
        let key = event.keystroke.key.as_str();
        let no_mods = !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && !event.keystroke.modifiers.platform;
        if pop == Pop::Style && !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt
        {
            if key == "backspace" {
                self.style_query.pop();
                self.pop_sel = 0;
                cx.stop_propagation();
            } else if key == "space" {
                self.style_query.push(' ');
                self.pop_sel = 0;
                cx.stop_propagation();
            } else if key.chars().count() == 1 && key.chars().all(char::is_alphanumeric) {
                self.style_query.push_str(key);
                self.pop_sel = 0;
                cx.stop_propagation();
            }
        }
        let count = crate::views::shared::pop_len(self, pop, cx);
        if count > 0 && self.pop_sel >= count {
            self.pop_sel = 0;
        }
        match key {
            "down" if count > 0 && no_mods => {
                self.pop_sel = (self.pop_sel + 1) % count;
                self.focus_pop_container(pop, window, cx);
                cx.stop_propagation();
            }
            "up" if count > 0 && no_mods => {
                self.pop_sel = (self.pop_sel + count - 1) % count;
                self.focus_pop_container(pop, window, cx);
                cx.stop_propagation();
            }
            "enter"
                if no_mods
                    && should_capture_popover_enter(
                        pop,
                        self.overlay_focus.is_focused(window),
                        self.inp
                            .project_filter
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                        self.inp
                            .pin_file_query
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                        self.inp
                            .quick_search
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                    ) =>
            {
                cx.stop_propagation();
                if count > 0 {
                    crate::views::shared::pop_apply_with_shift(
                        self,
                        pop,
                        self.pop_sel,
                        event.keystroke.modifiers.shift,
                        window,
                        cx,
                    );
                }
            }
            "1" | "2" | "3" | "4" | "5" if pop == Pop::Level && no_mods => {
                let index = key.parse::<usize>().unwrap_or(1) - 1;
                cx.stop_propagation();
                crate::views::shared::pop_apply(self, pop, index, window, cx);
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"
                if matches!(pop, Pop::Cli | Pop::Model) && no_mods =>
            {
                let index = key.parse::<usize>().unwrap_or(1) - 1;
                let max = match pop {
                    Pop::Cli => self.st.read(cx).clis.len(),
                    Pop::Model => self.st.read(cx).profiles.len(),
                    _ => 0,
                };
                if index < max {
                    cx.stop_propagation();
                    crate::views::shared::pop_apply(self, pop, index, window, cx);
                }
            }
            "escape" => {
                cx.stop_propagation();
                self.close_pop(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

/// Tolerância vertical em px para considerar o streaming colado ao final.
const STREAM_FOLLOW_THRESHOLD: f32 = 16.0;

/// Reconcilia o estado de auto-follow do streaming com as métricas atuais do `ScrollHandle`.
///
/// Retorna `(novo_auto_follow, novo_offset_y_opcional)`. No GPUI, `max_offset().y >= 0` e rolar
/// para baixo torna `offset().y` negativo até `-max_offset().y`.
pub(crate) fn reconcile_stream_follow(
    auto_follow: bool,
    max_offset_y: f32,
    offset_y: f32,
    prev_offset_y: f32,
) -> (bool, Option<f32>) {
    let distance_from_bottom = max_offset_y + offset_y;
    if auto_follow {
        if offset_y > prev_offset_y + 1.0 && distance_from_bottom > STREAM_FOLLOW_THRESHOLD {
            (false, None)
        } else if max_offset_y > 0.0 && distance_from_bottom > 1.0 {
            (true, Some(-max_offset_y))
        } else {
            (true, None)
        }
    } else if max_offset_y > 1.0 && distance_from_bottom <= STREAM_FOLLOW_THRESHOLD {
        (true, None)
    } else {
        (false, None)
    }
}

fn sync_result_list_state(list: &ListState, sync: &Cell<Option<usize>>, block_count: usize) {
    if sync.get() == Some(block_count) && list.item_count() == block_count {
        return;
    }
    list.reset(block_count);
    sync.set(Some(block_count));
}

fn should_notify_followup_change(previous: &mut bool, has_text: bool) -> bool {
    if *previous == has_text {
        return false;
    }
    *previous = has_text;
    true
}

impl Focusable for PromptLens {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for PromptLens {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame();
        let ui = self.ui(window, cx);
        let (
            mode,
            tab,
            enhance_gen,
            stacked_kind,
            notice,
            target_floating_h,
            result_changed,
            stream_info,
        ) = {
            let s = self.st.read(cx);
            let current_result = s.result.as_ref().map(|r| r.text.as_str());
            let changed = if current_result != self.last_result_text.as_deref() {
                self.last_result_text = current_result.map(str::to_string);
                self.result_scroll.set_offset(point(px(0.), px(0.)));
                self.result_list.reset(0);
                self.result_list_sync.set(None);
                true
            } else {
                false
            };
            let stream_info = (s.phase == Phase::Calling)
                .then(|| s.stream.as_ref().map(|st| (s.enhance_gen, st.text.len())))
                .flatten();
            let stacked_kind = crate::views::improve::StackedPhaseKind::from_state(
                &s.phase,
                s.has_visible_result(),
            );
            (
                s.mode,
                s.tab,
                s.enhance_gen,
                stacked_kind,
                s.notice.clone(),
                (s.mode == Mode::Floating).then(|| {
                    let base = floating_height(s, self.composer_lines(cx));
                    if self.has_active_inline_triggers(cx) {
                        (base + 140.0).min(FLOATING_MAX_HEIGHT)
                    } else {
                        base
                    }
                }),
                changed,
                stream_info,
            )
        };
        let mut schedule_next_frame = false;
        let is_stacked_improve = mode == Mode::Workbench
            && tab == Tab::Improve
            && f32::from(window.viewport_size().width) < crate::views::improve::STACKED_BREAKPOINT;
        let improve_offset_y = f32::from(self.improve_scroll.offset().y);
        let improve_max_y = f32::from(self.improve_scroll.max_offset().y);
        let (improve_target_y, improve_next_frame) = self.improve_scroll_tracker.reconcile(
            is_stacked_improve,
            enhance_gen,
            stacked_kind,
            result_changed,
            improve_offset_y,
            improve_max_y,
        );
        if let Some(y) = improve_target_y {
            self.improve_scroll.set_offset(point(px(0.), px(y)));
        }
        if improve_next_frame {
            schedule_next_frame = true;
        }
        if let Some((stream_gen, stream_len)) = stream_info {
            if stream_gen != self.last_stream_gen || stream_len < self.last_stream_len {
                self.last_stream_gen = stream_gen;
                self.last_stream_len = stream_len;
                self.stream_auto_follow = true;
                self.stream_scroll.set_offset(point(px(0.), px(0.)));
                self.last_stream_scroll_y = 0.0;
                if stream_len > 0 {
                    schedule_next_frame = true;
                }
            } else {
                let text_grew = stream_len > self.last_stream_len;
                self.last_stream_len = stream_len;
                let max_y = f32::from(self.stream_scroll.max_offset().y);
                let offset_y = f32::from(self.stream_scroll.offset().y);
                let (next_follow, target_y) = reconcile_stream_follow(
                    self.stream_auto_follow,
                    max_y,
                    offset_y,
                    self.last_stream_scroll_y,
                );
                self.stream_auto_follow = next_follow;
                if let Some(y) = target_y {
                    self.stream_scroll.set_offset(point(px(0.), px(y)));
                    self.last_stream_scroll_y = y;
                } else {
                    self.last_stream_scroll_y = offset_y;
                }
                if text_grew && self.stream_auto_follow {
                    schedule_next_frame = true;
                }
            }
        } else {
            self.stream_auto_follow = true;
            self.last_stream_len = 0;
            self.last_stream_scroll_y = 0.0;
        }
        let bounds = window.bounds().size;
        let layout_key = (
            mode,
            self.editing_draft,
            f32::from(bounds.width).round() as i32,
            f32::from(bounds.height).round() as i32,
        );
        if result_changed
            || schedule_next_frame
            || self.result_scroll_layout_key != Some(layout_key)
        {
            self.result_scroll_layout_key = Some(layout_key);
            let view_id = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(view_id));
        }
        if let Some(h) = target_floating_h
            && (h - self.last_floating_height).abs() >= 1.0
        {
            self.last_floating_height = h;
            window.resize(size(px(FLOATING_SIZE.0), px(h)));
        }
        // No Windows o GPUI não emite `MouseExited` ao sair da janela, então `on_hover(false)` não
        // dispara; `WM_MOUSELEAVE` só atualiza `is_window_hovered` e redesenha.
        if mode == Mode::Mini {
            let hovered = window.is_window_hovered();
            if hovered != self.mini_hovered {
                self.on_mini_hover(hovered, window, cx);
            }
        }
        let p = ui.p;
        let body: AnyElement = match mode {
            Mode::Floating => floating::render(self, &ui, window, cx),
            Mode::Workbench => workbench::render(self, &ui, window, cx),
            Mode::Mini => mini::render(self, &ui, window, cx),
        };
        let quick_form = crate::views::quick::form_overlay(self, &ui, window.viewport_size(), cx);
        self.focus.prune();
        div()
            .id("promptlens-root")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(p.surface())
            .text_color(p.text())
            .font_family(self.fonts.ui.clone())
            .text_size(px(theme::TEXT_BODY))
            .key_context("PromptLens")
            .track_focus(&self.root_focus)
            .capture_action(cx.listener(|this, _: &CloseToTray, window, cx| {
                if this.focus_scope(cx) != FocusScope::HotkeyRecorder {
                    this.on_escape(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &PasteToPrevious, window, cx| {
                let (mode, tab) = {
                    let s = this.st.read(cx);
                    (s.mode, s.tab)
                };
                if can_paste_to_previous(this.focus_scope(cx), mode, tab) {
                    this.paste_back(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleSkills, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Skills, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleProjects, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Projects, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleQuickPrompts, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    if this.st.read(cx).mini_collapsed {
                        this.mini_expand(window, cx);
                    }
                    this.open_pop(Pop::QuickPrompts, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleStyles, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Style, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleLevel, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Level, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &AddFolder, window, cx| {
                if this.focus_scope(cx).allows_window_shortcuts() {
                    this.pick_folder(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &OpenTerminal, _window, cx| {
                if !this.focus_scope(cx).allows_window_shortcuts() {
                    return;
                }
                if this.confirm_click("cli-key", cx) {
                    this.launch_cli(None, cx);
                } else {
                    let text = L(this.st.read(cx).lang)
                        .t("ui.confirm_launch_key")
                        .to_string();
                    this.st.update(cx, |s, cx| s.notify_user(text, cx));
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleMode, window, cx| {
                if this.focus_scope(cx).allows_window_shortcuts() {
                    this.toggle_mode(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &RetryEnhance, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    let s = this.st.read(cx);
                    if s.phase.busy() {
                        return;
                    }
                    let has_visible = s.has_visible_result();
                    if has_visible {
                        this.regenerate(cx);
                    } else {
                        this.enhance(window, cx);
                    }
                }
            }))
            .capture_action(cx.listener(|this, _: &SwitchModel, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Model, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &Slot1, window, cx| {
                this.run_slot_shortcut(1, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot2, window, cx| {
                this.run_slot_shortcut(2, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot3, window, cx| {
                this.run_slot_shortcut(3, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot4, window, cx| {
                this.run_slot_shortcut(4, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot5, window, cx| {
                this.run_slot_shortcut(5, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot6, window, cx| {
                this.run_slot_shortcut(6, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot7, window, cx| {
                this.run_slot_shortcut(7, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot8, window, cx| {
                this.run_slot_shortcut(8, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend1, window, cx| {
                this.run_slot_shortcut(1, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend2, window, cx| {
                this.run_slot_shortcut(2, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend3, window, cx| {
                this.run_slot_shortcut(3, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend4, window, cx| {
                this.run_slot_shortcut(4, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend5, window, cx| {
                this.run_slot_shortcut(5, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend6, window, cx| {
                this.run_slot_shortcut(6, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend7, window, cx| {
                this.run_slot_shortcut(7, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend8, window, cx| {
                this.run_slot_shortcut(8, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab1, window, cx| {
                this.switch_workbench_tab(Tab::Improve, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab2, window, cx| {
                this.switch_workbench_tab(Tab::Quick, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab3, window, cx| {
                this.switch_workbench_tab(Tab::Models, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab4, window, cx| {
                this.switch_workbench_tab(Tab::Rules, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab5, window, cx| {
                this.switch_workbench_tab(Tab::History, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab6, window, cx| {
                this.switch_workbench_tab(Tab::Settings, window, cx)
            }))
            .child(body)
            .children(quick_form)
            .when_some(notice, |root, text| {
                root.child(
                    div()
                        .absolute()
                        .bottom(px(14.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px(560.))
                                .px(px(12.))
                                .py(px(7.))
                                .rounded(px(theme::RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.card())
                                .shadow_lg()
                                .text_size(px(theme::TEXT_SMALL))
                                .text_color(p.text())
                                .child(text),
                        ),
                )
            })
    }
}

// -------------------------------------------------------------------------------------------
// Janela: foco, fechar e colar de volta (P0, preservado)
// -------------------------------------------------------------------------------------------

/// `HWND` da janela nativa (como número, para cruzar para as chamadas Win32 da plataforma).
pub fn hwnd_of(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

pub fn focus_editor(window: &Window, cx: &mut App) {
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        let hwnd = handle.hwnd.get();
        cx.spawn(async move |_| {
            if let Err(error) = activate_editor(hwnd) {
                eprintln!("PromptLens: {error}");
            }
        })
        .detach();
    }
}

#[cfg(test)]
fn finalize_paste_outcome(
    outcome: Result<(), PasteFailureReason>,
    window_mode: Mode,
    previous: WindowsPasteBack,
) -> bool {
    finalize_paste_outcome_with_notifier(outcome, window_mode, previous, Lang::PtBr, |_, _| {})
}

fn finalize_paste_outcome_with_notifier(
    outcome: Result<(), PasteFailureReason>,
    window_mode: Mode,
    previous: WindowsPasteBack,
    lang: Lang,
    notify: impl FnOnce(String, String),
) -> bool {
    match outcome {
        Ok(()) => {
            clear_session_snapshot();
            true
        }
        Err(reason) => {
            let body = reason.message(lang);
            let title = tx(lang, "ui.paste_notify_title").to_string();
            eprintln!("PromptLens: {body}");
            mark_session_snapshot_paste_failure(reason.clone());
            notify(title, body);
            let _ = request_paste_reopen(PasteReopenRequest {
                mode: window_mode,
                previous,
                reason,
            });
            false
        }
    }
}

fn handle_clipboard_restore_failure_with_notifier(
    error: String,
    lang: Lang,
    notify: impl FnOnce(String, String),
) {
    let warning = StartupWarning::ClipboardRestoreFailed { error };
    let body = warning.format(lang);
    let title = tx(lang, "ui.clipboard_restore_notify_title").to_string();
    eprintln!("PromptLens: {body}");
    push_startup_warning(warning);
    notify(title, body);
}

pub fn close_window(
    window: &mut Window,
    cx: &mut App,
    previous: WindowsPasteBack,
    paste: PasteKind,
) {
    window.remove_window();
    cx.spawn(async move |cx| {
        // Resume after GPUI has removed the native window.
        let mut reopened = false;
        match paste {
            PasteKind::None => {
                let _ = previous.restore_focus();
            }
            PasteKind::Paste {
                mode,
                window_mode,
                lang,
                backup,
            } => {
                let outcome = cx
                    .background_executor()
                    .spawn(async move {
                        match previous.restore_focus() {
                            Err(error) => Err(PasteFailureReason::RestoreFocus(error)),
                            Ok(()) => {
                                // Wait for Win32 activation and for the physical Ctrl+Enter to be released.
                                let deadline = Instant::now() + Duration::from_secs(2);
                                while !(previous.is_foreground() && paste_keys_released())
                                    && Instant::now() < deadline
                                {
                                    std::thread::sleep(Duration::from_millis(10));
                                }
                                // An external GUI thread can receive WM_SETFOCUS after Win32 reports
                                // its top-level HWND as foreground. Let activation finish before pasting.
                                std::thread::sleep(Duration::from_millis(40));
                                if !previous.is_foreground() {
                                    Err(PasteFailureReason::FocusTimeout)
                                } else if !paste_keys_released() {
                                    Err(PasteFailureReason::KeysStillPressed)
                                } else {
                                    previous
                                        .paste_clipboard_with(mode)
                                        .map_err(PasteFailureReason::PasteCommand)
                                }
                            }
                        }
                    })
                    .await;
                let bg = cx.background_executor().clone();
                if finalize_paste_outcome_with_notifier(
                    outcome,
                    window_mode,
                    previous,
                    lang,
                    |title, body| {
                        bg.spawn(async move {
                            if let Err(error) = WindowsNotifier.notify(&title, &body) {
                                eprintln!("PromptLens: falha ao enviar notificação: {error}");
                            }
                        })
                        .detach();
                    },
                ) {
                    cx.background_executor()
                        .spawn(async move {
                            let _ = clear_session_draft(&Storage::default_dir());
                        })
                        .detach();
                    if let Some(backup) = backup {
                        cx.background_executor()
                            .timer(CLIPBOARD_RESTORE_DELAY)
                            .await;
                        let restore_result = cx
                            .background_executor()
                            .spawn(async move { restore_clipboard_if_unchanged(&backup) })
                            .await;
                        if let Err(error) = restore_result {
                            let bg = cx.background_executor().clone();
                            handle_clipboard_restore_failure_with_notifier(
                                error.to_string(),
                                lang,
                                |title, body| {
                                    bg.spawn(async move {
                                        if let Err(notify_err) =
                                            WindowsNotifier.notify(&title, &body)
                                        {
                                            eprintln!(
                                                "PromptLens: falha ao enviar notificação: {notify_err}"
                                            );
                                        }
                                    })
                                    .detach();
                                },
                            );
                        }
                    }
                } else {
                    reopened = true;
                }
            }
        }
        if !reopened {
            trim_when_idle(cx).await;
        }
    })
    .detach();
}

static IDLE_PRUNE_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn schedule_idle_context_prune(cx: &mut gpui::AsyncApp) {
    let generation = IDLE_PRUNE_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(promptlens_core::context::STATIC_KEEP)
            .await;
        if IDLE_PRUNE_GEN.load(std::sync::atomic::Ordering::SeqCst) != generation {
            return;
        }
        let engine = cx.update(|cx| {
            if cx.windows().is_empty() {
                crate::cache::warm_backend(cx).map(|backend| backend.engine.clone())
            } else {
                None
            }
        });
        if let Some(engine) = engine {
            let pruned = cx
                .background_executor()
                .spawn(async move { engine.prune_expired() })
                .await;
            if pruned > 0 {
                cx.update(|cx| {
                    if cx.windows().is_empty() {
                        trim_working_set();
                    }
                });
            }
        }
    })
    .detach();
}

pub async fn trim_when_idle(cx: &mut gpui::AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    let engine = cx.update(|cx| {
        if cx.windows().is_empty() {
            trim_working_set();
            crate::cache::warm_backend(cx).map(|backend| backend.engine.clone())
        } else {
            None
        }
    });
    if let Some(engine) = engine {
        cx.background_executor()
            .spawn(async move {
                engine.prune_expired();
            })
            .await;
        schedule_idle_context_prune(cx);
    }
}

/// Imagem colada (`Ctrl+V` com um print na área de transferência) vira anexo.
pub fn clipboard_image(item: &ClipboardItem) -> Option<(String, Vec<u8>)> {
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::Image(image) => {
            let ext = format!("{:?}", image.format).to_lowercase();
            Some((format!("clipboard.{ext}"), image.bytes.clone()))
        }
        _ => None,
    })
}

/// Campo de texto simples com a moldura do tema.
pub fn framed_input(ui: &Ui, state: &Entity<InputState>) -> impl IntoElement {
    framed_input_state(ui, state, false)
}

/// Campo de texto simples com destaque de erro quando `invalid` é verdadeiro.
pub fn framed_input_state(ui: &Ui, state: &Entity<InputState>, invalid: bool) -> impl IntoElement {
    ui.field_frame_state(invalid)
        .child(Input::new(state).appearance(false).bordered(false))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisibleInlineEdit {
    Rule,
    Struct,
    Quick,
    Folder,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct InlineEditPresence {
    rule: bool,
    structure: bool,
    quick: bool,
    folder: bool,
}

fn visible_inline_edit(
    mode: Mode,
    tab: Tab,
    rules_tab: RulesTab,
    open: InlineEditPresence,
) -> Option<VisibleInlineEdit> {
    if mode != Mode::Workbench {
        return None;
    }
    match tab {
        Tab::Rules => match rules_tab {
            RulesTab::Rules if open.rule => Some(VisibleInlineEdit::Rule),
            RulesTab::Structures if open.structure => Some(VisibleInlineEdit::Struct),
            _ => None,
        },
        Tab::Quick => {
            if open.quick {
                Some(VisibleInlineEdit::Quick)
            } else if open.folder {
                Some(VisibleInlineEdit::Folder)
            } else {
                None
            }
        }
        Tab::Improve | Tab::Models | Tab::History | Tab::Settings => None,
    }
}

fn is_editing_draft_visible(
    editing_draft: bool,
    mode: Mode,
    tab: Tab,
    has_visible_result: bool,
    comparing: bool,
) -> bool {
    is_draft_editing_active(editing_draft, mode, tab, has_visible_result)
        && !(mode == Mode::Workbench && comparing)
}

fn dirty_inline_confirm_id(
    visible_edit: Option<VisibleInlineEdit>,
    is_dirty: bool,
) -> Option<&'static str> {
    if !is_dirty {
        return None;
    }
    match visible_edit? {
        VisibleInlineEdit::Rule => Some("discard-rule-edit"),
        VisibleInlineEdit::Struct => Some("discard-struct-edit"),
        VisibleInlineEdit::Quick => Some("discard-quick-edit"),
        VisibleInlineEdit::Folder => Some("discard-folder-edit"),
    }
}

fn clear_visible_inline_edit<R, S, Q, F>(
    visible_edit: Option<VisibleInlineEdit>,
    rule_edit: &mut Option<R>,
    struct_edit: &mut Option<S>,
    quick_edit: &mut Option<Q>,
    folder_edit: &mut Option<F>,
) {
    match visible_edit {
        Some(VisibleInlineEdit::Rule) => *rule_edit = None,
        Some(VisibleInlineEdit::Struct) => *struct_edit = None,
        Some(VisibleInlineEdit::Quick) => *quick_edit = None,
        Some(VisibleInlineEdit::Folder) => *folder_edit = None,
        None => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EscapeAction {
    CloseQuickForm,
    ClosePop,
    CloseDraft,
    StopEditingDraft,
    CloseInlineEdit,
    CancelEnhance,
    ExitCompare,
    ReturnToInput,
    CloseWindow,
    None,
}

/// `true` quando `Esc` deve dispensar o popover inline de gatilhos sem fechar a janela
/// nem interferir com modais (`PendingForm`) ou popovers explícitos (`Pop`).
pub(crate) fn should_dismiss_inline_trigger_on_escape(
    quick_form_open: bool,
    pop_open: bool,
    inline_trigger_open: bool,
) -> bool {
    !quick_form_open && !pop_open && inline_trigger_open
}

#[expect(
    clippy::too_many_arguments,
    reason = "pure decision table for escape key precedence"
)]
fn escape_action(
    quick_form_open: bool,
    pop_open: bool,
    draft_open: bool,
    editing_draft: bool,
    inline_edit_open: bool,
    busy: bool,
    comparing: bool,
    has_visible_result: bool,
    mode: Mode,
) -> EscapeAction {
    if quick_form_open {
        EscapeAction::CloseQuickForm
    } else if pop_open {
        EscapeAction::ClosePop
    } else if draft_open {
        EscapeAction::CloseDraft
    } else if editing_draft {
        EscapeAction::StopEditingDraft
    } else if inline_edit_open {
        EscapeAction::CloseInlineEdit
    } else if busy {
        EscapeAction::CancelEnhance
    } else if comparing && has_visible_result {
        EscapeAction::ExitCompare
    } else if mode == Mode::Floating && has_visible_result {
        EscapeAction::ReturnToInput
    } else if mode != Mode::Workbench {
        EscapeAction::CloseWindow
    } else {
        EscapeAction::None
    }
}

/// `true` quando o Modo Mini pode agendar/executar o auto-ocultar sem esconder trabalho ativo,
/// resultados/erros ainda não revisados ou popovers abertos.
fn can_auto_collapse_mini(
    state: &AppState,
    hovered: bool,
    pop_open: bool,
    quick_form_open: bool,
) -> bool {
    state.mode == Mode::Mini
        && !state.mini_collapsed
        && state.prefs.mini_auto_hide
        && !state.phase.busy()
        && !state.mini_review_pending
        && !hovered
        && !pop_open
        && !quick_form_open
}

fn should_capture_popover_enter(
    pop: Pop,
    overlay_focused: bool,
    project_filter_focused: bool,
    pin_file_query_focused: bool,
    quick_search_focused: bool,
) -> bool {
    overlay_focused
        || (pop == Pop::Projects && project_filter_focused)
        || (pop == Pop::PinFile && pin_file_query_focused)
        || (pop == Pop::QuickPrompts && quick_search_focused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::quick::{QuickPrompt, QuickScope};

    // `SESSION_SNAPSHOT` é global. Estes testes correm no mesmo processo.
    static SNAPSHOT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn floating_height_scales_with_content_and_clamps_to_max() {
        let mut s = AppState::new();
        assert_eq!(floating_height(&s, 1), FLOATING_SIZE.1);
        assert_eq!(floating_height(&s, 3), FLOATING_SIZE.1);
        assert_eq!(floating_height(&s, 5), FLOATING_SIZE.1 + 40.0);
        assert_eq!(floating_height(&s, 40), FLOATING_SIZE.1 + 60.0);

        // Sem modelo configurado o cartão de configuração pede mais altura.
        s.loaded = true;
        assert_eq!(floating_height(&s, 3), FLOATING_SIZE.1 + 68.0);
        s.loaded = false;

        s.quick_lib.prompts.push(QuickPrompt {
            pin_slot: Some(1),
            scope: QuickScope::Global,
            ..QuickPrompt::new("p1", "Fix", "body", 1)
        });
        let with_slot = floating_height(&s, 3);
        assert!(with_slot > FLOATING_SIZE.1 && with_slot <= FLOATING_MAX_HEIGHT);

        s.phase = Phase::Calling;
        assert_eq!(floating_height(&s, 3), FLOATING_MAX_HEIGHT);
    }

    #[test]
    fn startup_warnings_and_tray_labels_localize_in_both_languages() {
        let w = StartupWarning::HotkeyFallback {
            requested: "Ctrl+Shift+P".into(),
            active: "Ctrl+Alt+P".into(),
            error: HotkeyError::RegistrationFailed {
                detail: Some("busy".into()),
            },
        };
        let pt = w.format(Lang::PtBr);
        let en = w.format(Lang::En);
        assert!(pt.contains("Ctrl+Shift+P") && pt.contains("Ctrl+Alt+P"));
        assert!(en.contains("Ctrl+Shift+P") && en.contains("Ctrl+Alt+P"));
        assert_ne!(pt, en);

        let pt_tray = tray_labels(Lang::PtBr);
        let en_tray = tray_labels(Lang::En);
        assert_eq!(pt_tray.exit, "Sair");
        assert_eq!(en_tray.exit, "Exit");
        assert_ne!(pt_tray.open, en_tray.open);
    }

    #[test]
    fn escape_cancels_active_enhance_before_closing_floating_or_mini() {
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                true,
                false,
                false,
                Mode::Floating
            ),
            EscapeAction::CancelEnhance
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                true,
                false,
                false,
                Mode::Mini
            ),
            EscapeAction::CancelEnhance
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                true,
                false,
                false,
                Mode::Workbench
            ),
            EscapeAction::CancelEnhance
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                Mode::Floating
            ),
            EscapeAction::CloseWindow
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                Mode::Mini
            ),
            EscapeAction::CloseWindow
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                Mode::Workbench
            ),
            EscapeAction::None
        );
        // Overlays still dismiss before cancelling enhancement
        assert_eq!(
            escape_action(
                true,
                false,
                false,
                false,
                false,
                true,
                false,
                false,
                Mode::Floating
            ),
            EscapeAction::CloseQuickForm
        );
        assert_eq!(
            escape_action(
                false,
                true,
                false,
                false,
                false,
                true,
                false,
                false,
                Mode::Floating
            ),
            EscapeAction::ClosePop
        );
        assert_eq!(
            escape_action(
                false,
                false,
                true,
                false,
                false,
                true,
                false,
                false,
                Mode::Floating
            ),
            EscapeAction::CloseDraft
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                true,
                false,
                true,
                false,
                false,
                Mode::Floating
            ),
            EscapeAction::StopEditingDraft
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                true,
                true,
                false,
                false,
                Mode::Workbench
            ),
            EscapeAction::CloseInlineEdit
        );
    }

    #[test]
    fn visible_inline_edit_scopes_to_active_mode_tab_and_rules_subtab() {
        let all_open = InlineEditPresence {
            rule: true,
            structure: true,
            quick: true,
            folder: true,
        };

        // Floating and Mini modes never expose Workbench inline editors.
        for mode in [Mode::Floating, Mode::Mini] {
            for tab in Tab::ALL {
                for rules_tab in [RulesTab::Rules, RulesTab::Structures] {
                    assert_eq!(visible_inline_edit(mode, tab, rules_tab, all_open), None);
                }
            }
        }

        // Workbench Rules tab distinguishes between Rules and Structures subtabs.
        assert_eq!(
            visible_inline_edit(Mode::Workbench, Tab::Rules, RulesTab::Rules, all_open),
            Some(VisibleInlineEdit::Rule)
        );
        assert_eq!(
            visible_inline_edit(
                Mode::Workbench,
                Tab::Rules,
                RulesTab::Rules,
                InlineEditPresence {
                    structure: true,
                    quick: true,
                    folder: true,
                    ..InlineEditPresence::default()
                },
            ),
            None
        );
        assert_eq!(
            visible_inline_edit(Mode::Workbench, Tab::Rules, RulesTab::Structures, all_open),
            Some(VisibleInlineEdit::Struct)
        );
        assert_eq!(
            visible_inline_edit(
                Mode::Workbench,
                Tab::Rules,
                RulesTab::Structures,
                InlineEditPresence {
                    rule: true,
                    quick: true,
                    folder: true,
                    ..InlineEditPresence::default()
                },
            ),
            None
        );

        // Workbench Quick tab exposes quick_edit or folder_edit only.
        assert_eq!(
            visible_inline_edit(
                Mode::Workbench,
                Tab::Quick,
                RulesTab::Rules,
                InlineEditPresence {
                    rule: true,
                    quick: true,
                    ..InlineEditPresence::default()
                },
            ),
            Some(VisibleInlineEdit::Quick)
        );
        assert_eq!(
            visible_inline_edit(
                Mode::Workbench,
                Tab::Quick,
                RulesTab::Rules,
                InlineEditPresence {
                    rule: true,
                    folder: true,
                    ..InlineEditPresence::default()
                },
            ),
            Some(VisibleInlineEdit::Folder)
        );
        assert_eq!(
            visible_inline_edit(
                Mode::Workbench,
                Tab::Quick,
                RulesTab::Rules,
                InlineEditPresence {
                    rule: true,
                    structure: true,
                    ..InlineEditPresence::default()
                },
            ),
            None
        );

        // Other Workbench tabs never expose inline editors.
        for tab in [Tab::Improve, Tab::Models, Tab::History, Tab::Settings] {
            for rules_tab in [RulesTab::Rules, RulesTab::Structures] {
                assert_eq!(
                    visible_inline_edit(Mode::Workbench, tab, rules_tab, all_open),
                    None
                );
            }
        }
    }

    #[test]
    fn editing_draft_visibility_matches_result_card_render_conditions() {
        // Floating renders result_card only when a result is visible.
        assert!(is_editing_draft_visible(
            true,
            Mode::Floating,
            Tab::History,
            true,
            true
        ));
        assert!(!is_editing_draft_visible(
            true,
            Mode::Floating,
            Tab::Improve,
            false,
            false
        ));
        assert!(!is_editing_draft_visible(
            false,
            Mode::Floating,
            Tab::Improve,
            true,
            false
        ));

        // Mini mode never renders result_card.
        assert!(!is_editing_draft_visible(
            true,
            Mode::Mini,
            Tab::Improve,
            true,
            false
        ));

        // Workbench renders result_card only on Tab::Improve with a visible result and !comparing.
        assert!(is_editing_draft_visible(
            true,
            Mode::Workbench,
            Tab::Improve,
            true,
            false
        ));
        assert!(!is_editing_draft_visible(
            true,
            Mode::Workbench,
            Tab::Improve,
            true,
            true
        ));
        assert!(!is_editing_draft_visible(
            true,
            Mode::Workbench,
            Tab::Improve,
            false,
            false
        ));
        for tab in [
            Tab::Quick,
            Tab::Models,
            Tab::Rules,
            Tab::History,
            Tab::Settings,
        ] {
            assert!(!is_editing_draft_visible(
                true,
                Mode::Workbench,
                tab,
                true,
                false
            ));
        }
    }

    #[test]
    fn escape_ignores_hidden_editors_across_modes_tabs_and_rules_subtabs() {
        let all_open = InlineEditPresence {
            rule: true,
            structure: true,
            quick: true,
            folder: true,
        };

        // Floating and Mini ignore hidden Workbench editors: cancel when busy, close when idle.
        for mode in [Mode::Floating, Mode::Mini] {
            let visible_edit = visible_inline_edit(mode, Tab::Rules, RulesTab::Rules, all_open);
            let visible_draft = is_editing_draft_visible(true, mode, Tab::Rules, false, false);
            assert_eq!(
                escape_action(
                    false,
                    false,
                    false,
                    visible_draft,
                    visible_edit.is_some(),
                    true,
                    false,
                    false,
                    mode,
                ),
                EscapeAction::CancelEnhance
            );
            assert_eq!(
                escape_action(
                    false,
                    false,
                    false,
                    visible_draft,
                    visible_edit.is_some(),
                    false,
                    false,
                    false,
                    mode,
                ),
                EscapeAction::CloseWindow
            );
        }

        // Hidden draft in Mini mode does not hijack Escape even when a result exists.
        let mini_draft = is_editing_draft_visible(true, Mode::Mini, Tab::Improve, true, false);
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                mini_draft,
                false,
                false,
                false,
                true,
                Mode::Mini
            ),
            EscapeAction::CloseWindow
        );

        // Workbench tabs without visible editors ignore hidden inline editors and hidden draft.
        for tab in [Tab::History, Tab::Models, Tab::Settings] {
            let visible_edit = visible_inline_edit(Mode::Workbench, tab, RulesTab::Rules, all_open);
            let visible_draft = is_editing_draft_visible(true, Mode::Workbench, tab, true, false);
            assert_eq!(dirty_inline_confirm_id(visible_edit, true), None);
            assert_eq!(
                escape_action(
                    false,
                    false,
                    false,
                    visible_draft,
                    visible_edit.is_some(),
                    true,
                    false,
                    false,
                    Mode::Workbench,
                ),
                EscapeAction::CancelEnhance
            );
            assert_eq!(
                escape_action(
                    false,
                    false,
                    false,
                    visible_draft,
                    visible_edit.is_some(),
                    false,
                    false,
                    false,
                    Mode::Workbench,
                ),
                EscapeAction::None
            );
        }

        // Rules subtabs ignore the other subtab's open editor.
        let hidden_rule_on_structs = visible_inline_edit(
            Mode::Workbench,
            Tab::Rules,
            RulesTab::Structures,
            InlineEditPresence {
                rule: true,
                ..InlineEditPresence::default()
            },
        );
        assert_eq!(hidden_rule_on_structs, None);
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                hidden_rule_on_structs.is_some(),
                false,
                false,
                false,
                Mode::Workbench,
            ),
            EscapeAction::None
        );

        // Visible draft on Workbench Improve (not comparing) still triggers StopEditingDraft.
        let visible_improve_draft =
            is_editing_draft_visible(true, Mode::Workbench, Tab::Improve, true, false);
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                visible_improve_draft,
                false,
                false,
                false,
                true,
                Mode::Workbench,
            ),
            EscapeAction::StopEditingDraft
        );
    }

    #[test]
    fn dirty_confirm_and_clear_only_affect_the_visible_inline_editor() {
        assert_eq!(
            dirty_inline_confirm_id(Some(VisibleInlineEdit::Rule), true),
            Some("discard-rule-edit")
        );
        assert_eq!(
            dirty_inline_confirm_id(Some(VisibleInlineEdit::Rule), false),
            None
        );
        assert_eq!(
            dirty_inline_confirm_id(Some(VisibleInlineEdit::Struct), true),
            Some("discard-struct-edit")
        );
        assert_eq!(
            dirty_inline_confirm_id(Some(VisibleInlineEdit::Quick), true),
            Some("discard-quick-edit")
        );
        assert_eq!(
            dirty_inline_confirm_id(Some(VisibleInlineEdit::Folder), true),
            Some("discard-folder-edit")
        );
        assert_eq!(dirty_inline_confirm_id(None, true), None);

        // Closing Quick editor leaves Rule, Struct, and Folder intact.
        let mut rule = Some("rule");
        let mut structure = Some("struct");
        let mut quick = Some("quick");
        let mut folder = Some("folder");
        clear_visible_inline_edit(
            Some(VisibleInlineEdit::Quick),
            &mut rule,
            &mut structure,
            &mut quick,
            &mut folder,
        );
        assert_eq!(rule, Some("rule"));
        assert_eq!(structure, Some("struct"));
        assert_eq!(quick, None);
        assert_eq!(folder, Some("folder"));

        // Closing Rule editor leaves Struct and Folder intact.
        clear_visible_inline_edit(
            Some(VisibleInlineEdit::Rule),
            &mut rule,
            &mut structure,
            &mut quick,
            &mut folder,
        );
        assert_eq!(rule, None);
        assert_eq!(structure, Some("struct"));
        assert_eq!(folder, Some("folder"));

        // Closing Struct editor leaves Folder intact.
        clear_visible_inline_edit(
            Some(VisibleInlineEdit::Struct),
            &mut rule,
            &mut structure,
            &mut quick,
            &mut folder,
        );
        assert_eq!(structure, None);
        assert_eq!(folder, Some("folder"));

        // Closing Folder editor clears Folder.
        clear_visible_inline_edit(
            Some(VisibleInlineEdit::Folder),
            &mut rule,
            &mut structure,
            &mut quick,
            &mut folder,
        );
        assert_eq!(folder, None);
    }

    #[test]
    fn focus_scope_ignores_hidden_editing_draft() {
        let hidden_on_quick =
            is_editing_draft_visible(true, Mode::Workbench, Tab::Quick, true, false);
        assert_eq!(
            resolve_focus_scope(false, false, false, false, hidden_on_quick, false),
            FocusScope::Main
        );

        let hidden_comparing =
            is_editing_draft_visible(true, Mode::Workbench, Tab::Improve, true, true);
        assert_eq!(
            resolve_focus_scope(false, false, false, false, hidden_comparing, false),
            FocusScope::Main
        );

        let visible_on_improve =
            is_editing_draft_visible(true, Mode::Workbench, Tab::Improve, true, false);
        assert_eq!(
            resolve_focus_scope(false, false, false, false, visible_on_improve, false),
            FocusScope::EditingDraft
        );
    }

    #[test]
    fn escape_steps_back_from_compare_and_floating_result_before_closing() {
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                false,
                true,
                true,
                Mode::Floating
            ),
            EscapeAction::ExitCompare
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                true,
                Mode::Floating
            ),
            EscapeAction::ReturnToInput
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                false,
                Mode::Floating
            ),
            EscapeAction::CloseWindow
        );
        assert_eq!(
            escape_action(
                false,
                false,
                false,
                false,
                false,
                false,
                true,
                true,
                Mode::Workbench
            ),
            EscapeAction::ExitCompare
        );
    }

    #[test]
    fn resolve_delivery_source_prefers_active_draft_edits() {
        assert_eq!(
            resolve_delivery_source(true, "edited draft", Some("old result"), "composer"),
            "edited draft"
        );
        assert_eq!(
            resolve_delivery_source(false, "stale draft", Some("committed result"), "composer"),
            "committed result"
        );
        assert_eq!(
            resolve_delivery_source(false, "", None, "composer idea"),
            "composer idea"
        );
    }

    #[test]
    fn delivery_text_never_uses_hidden_result_during_phase_failed() {
        let mut state = AppState::new();
        state.result = Some(Enhanced {
            text: "hidden old result".into(),
            original: "orig".into(),
            model: "m".into(),
            profile_id: Some("p".into()),
            ms: 10,
            bypassed: false,
            quick: QuickSel::Auto,
            fell_back: None,
            secrets: 0,
            masked_labels: Vec::new(),
            redactions: Vec::new(),
            notes: Vec::new(),
            redacted_files: Vec::new(),
            truncated: false,
            dropped_attachments: Vec::new(),
        });
        state.phase = Phase::failed("HTTP 429");
        let visible = state.visible_result().map(|r| r.text.as_str());
        assert_eq!(visible, None);
        assert_eq!(
            resolve_delivery_source(false, "", visible, "composer draft"),
            "composer draft"
        );
        assert_eq!(resolve_delivery_source(false, "", visible, ""), "");

        // After dismissing the error, the prior result becomes visible and deliverable again.
        assert!(state.dismiss_error_state());
        let visible_after = state.visible_result().map(|r| r.text.as_str());
        assert_eq!(visible_after, Some("hidden old result"));
        assert_eq!(
            resolve_delivery_source(false, "", visible_after, "composer draft"),
            "hidden old result"
        );
    }

    #[test]
    fn has_unsaved_draft_edits_detects_dirty_vs_clean_state() {
        assert!(!has_unsaved_draft_edits(false, "changed", Some("orig")));
        assert!(!has_unsaved_draft_edits(true, "same", Some("same")));
        assert!(has_unsaved_draft_edits(true, "edited", Some("orig")));
        assert!(has_unsaved_draft_edits(true, "edited", None));
    }

    #[test]
    fn focus_scope_precedence_matches_overlay_hierarchy() {
        assert_eq!(
            resolve_focus_scope(true, true, true, true, true, true),
            FocusScope::HotkeyRecorder
        );
        assert_eq!(
            resolve_focus_scope(false, true, true, true, true, true),
            FocusScope::QuickForm
        );
        assert_eq!(
            resolve_focus_scope(false, false, true, true, true, true),
            FocusScope::ProviderModal
        );
        assert_eq!(
            resolve_focus_scope(false, false, false, true, true, true),
            FocusScope::Popover
        );
        assert_eq!(
            resolve_focus_scope(false, false, false, false, true, true),
            FocusScope::EditingDraft
        );
        assert_eq!(
            resolve_focus_scope(false, false, false, false, false, true),
            FocusScope::Busy
        );
        assert_eq!(
            resolve_focus_scope(false, false, false, false, false, false),
            FocusScope::Main
        );
    }

    #[test]
    fn focus_reconciliation_skips_overlays_and_draft_editing() {
        assert!(!FocusScope::HotkeyRecorder.allows_focus_reconciliation());
        assert!(!FocusScope::QuickForm.allows_focus_reconciliation());
        assert!(!FocusScope::ProviderModal.allows_focus_reconciliation());
        assert!(!FocusScope::Popover.allows_focus_reconciliation());
        assert!(!FocusScope::EditingDraft.allows_focus_reconciliation());
        assert!(FocusScope::Busy.allows_focus_reconciliation());
        assert!(FocusScope::Main.allows_focus_reconciliation());
    }

    #[test]
    fn session_snapshot_roundtrip_and_clear() {
        let _guard = SNAPSHOT_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        clear_session_snapshot();
        assert!(take_session_snapshot().is_none());
        save_session_snapshot(SessionSnapshot {
            composer: "draft idea".into(),
            attachments: Vec::new(),
            excluded: HashSet::from(["ctx-1".into()]),
            project: None,
            level: Level::Standard,
            quick: QuickSel::Auto,
            result: None,
            phase: Phase::Idle,
            undo: VecDeque::new(),
            paste_recovery: None,
            manual_retry_only: false,
        });
        let taken = take_session_snapshot().expect("snapshot should be stored");
        assert_eq!(taken.composer, "draft idea");
        assert!(taken.excluded.contains("ctx-1"));
        assert!(taken.paste_recovery.is_none());
        assert!(!taken.manual_retry_only);
        assert!(take_session_snapshot().is_none());
    }

    #[test]
    fn build_session_snapshot_clears_undo_history_on_tray_hide() {
        let mut state = AppState::new();
        state.result = Some(Enhanced {
            text: "active enhanced".into(),
            original: "original prompt".into(),
            model: "Claude".into(),
            profile_id: None,
            ms: 42,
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
        for i in 0..5 {
            state.push_undo(UndoEntry {
                text: format!("prompt-{i}"),
                result: state.result.clone(),
            });
        }
        assert_eq!(state.undo.len(), 5);

        let snap = build_session_snapshot(
            &state,
            "current composer".into(),
            Some("edited draft".into()),
        );
        assert!(
            snap.undo.is_empty(),
            "hiding to tray should release undo history from SessionSnapshot"
        );
        assert_eq!(snap.composer, "current composer");
        assert_eq!(
            snap.result.as_ref().map(|r| r.text.as_str()),
            Some("edited draft")
        );
        assert_eq!(snap.phase, Phase::Done);
    }

    #[test]
    fn popover_capture_enter_only_runs_for_overlay_or_filter_focus() {
        assert!(should_capture_popover_enter(
            Pop::Projects,
            false,
            true,
            false,
            false
        ));
        assert!(should_capture_popover_enter(
            Pop::Projects,
            true,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::Projects,
            false,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::Projects,
            false,
            false,
            true,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::Projects,
            false,
            false,
            false,
            true
        ));

        assert!(should_capture_popover_enter(
            Pop::PinFile,
            false,
            false,
            true,
            false
        ));
        assert!(should_capture_popover_enter(
            Pop::PinFile,
            true,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::PinFile,
            false,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::PinFile,
            false,
            true,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::PinFile,
            false,
            false,
            false,
            true
        ));

        assert!(should_capture_popover_enter(
            Pop::QuickPrompts,
            false,
            false,
            false,
            true
        ));
        assert!(should_capture_popover_enter(
            Pop::QuickPrompts,
            true,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::QuickPrompts,
            false,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::QuickPrompts,
            false,
            true,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::QuickPrompts,
            false,
            false,
            true,
            false
        ));

        assert!(should_capture_popover_enter(
            Pop::Level,
            true,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::Level,
            false,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::Level,
            false,
            true,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::Level,
            false,
            false,
            true,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::Level,
            false,
            false,
            false,
            true
        ));

        assert!(should_capture_popover_enter(
            Pop::Cli,
            true,
            false,
            false,
            false
        ));
        assert!(!should_capture_popover_enter(
            Pop::Cli,
            false,
            false,
            false,
            false
        ));
    }

    #[test]
    fn paste_failure_preserves_snapshot_and_requests_reopen_while_success_clears() {
        let _guard = SNAPSHOT_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let rx = install_paste_reopen_channel();
        let sample_snapshot = || SessionSnapshot {
            composer: "draft idea".into(),
            attachments: Vec::new(),
            excluded: HashSet::new(),
            project: None,
            level: Level::Standard,
            quick: QuickSel::Auto,
            result: Some(Enhanced {
                text: "enhanced output".into(),
                original: "draft idea".into(),
                model: "Claude".into(),
                profile_id: None,
                ms: 100,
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
            }),
            phase: Phase::Done,
            undo: VecDeque::new(),
            paste_recovery: None,
            manual_retry_only: false,
        };

        // Failure path: snapshot stays intact, marked manual_retry_only with reason, and emits reopen.
        save_session_snapshot(sample_snapshot());
        assert!(!finalize_paste_outcome(
            Err(PasteFailureReason::FocusTimeout),
            Mode::Floating,
            WindowsPasteBack::capture(),
        ));
        let req = rx.try_recv().expect("reopen request should be queued");
        assert_eq!(req.mode, Mode::Floating);
        assert_eq!(req.reason, PasteFailureReason::FocusTimeout);
        let restored = take_session_snapshot().expect("snapshot must remain intact after failure");
        assert_eq!(
            restored.paste_recovery,
            Some(PasteFailureReason::FocusTimeout)
        );
        assert!(restored.manual_retry_only);
        assert_eq!(
            restored.result.as_ref().map(|r| r.text.as_str()),
            Some("enhanced output")
        );

        // Success path: clears snapshot and emits no reopen request.
        save_session_snapshot(sample_snapshot());
        assert!(finalize_paste_outcome(
            Ok(()),
            Mode::Workbench,
            WindowsPasteBack::capture(),
        ));
        assert!(take_session_snapshot().is_none());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn paste_failure_notifies_and_clipboard_restore_failure_queues_warning() {
        let _guard = SNAPSHOT_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let _rx = install_paste_reopen_channel();
        let _ = take_startup_warnings();

        let mut sent = Vec::new();
        save_session_snapshot(SessionSnapshot {
            composer: "draft".into(),
            attachments: Vec::new(),
            excluded: HashSet::new(),
            project: None,
            level: Level::Standard,
            quick: QuickSel::Auto,
            result: None,
            phase: Phase::Idle,
            undo: VecDeque::new(),
            paste_recovery: None,
            manual_retry_only: false,
        });
        assert!(!finalize_paste_outcome_with_notifier(
            Err(PasteFailureReason::KeysStillPressed),
            Mode::Floating,
            WindowsPasteBack::capture(),
            Lang::En,
            |title, body| sent.push((title, body)),
        ));
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "PromptLens — Paste failed");
        assert!(sent[0].1.contains("shortcut keys remained pressed"));
        assert!(take_session_snapshot().is_some());

        // Success sends no notification and clears snapshot.
        sent.clear();
        save_session_snapshot(SessionSnapshot {
            composer: "draft".into(),
            attachments: Vec::new(),
            excluded: HashSet::new(),
            project: None,
            level: Level::Standard,
            quick: QuickSel::Auto,
            result: None,
            phase: Phase::Idle,
            undo: VecDeque::new(),
            paste_recovery: None,
            manual_retry_only: false,
        });
        assert!(finalize_paste_outcome_with_notifier(
            Ok(()),
            Mode::Floating,
            WindowsPasteBack::capture(),
            Lang::PtBr,
            |title, body| sent.push((title, body)),
        ));
        assert!(sent.is_empty());
        assert!(take_session_snapshot().is_none());

        // Clipboard restore failure queues a localized StartupWarning and sends a notification.
        handle_clipboard_restore_failure_with_notifier(
            "OpenClipboard: busy".into(),
            Lang::PtBr,
            |title, body| sent.push((title, body)),
        );
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, "PromptLens — Área de transferência");
        assert!(sent[0].1.contains("OpenClipboard: busy"));
        let warnings = take_startup_warnings();
        assert_eq!(
            warnings,
            vec![StartupWarning::ClipboardRestoreFailed {
                error: "OpenClipboard: busy".into()
            }]
        );
        assert!(warnings[0].format(Lang::En).contains("OpenClipboard: busy"));
    }

    #[test]
    fn clipboard_restore_snapshot_requires_matching_sequence_number() {
        use promptlens_platform::clipboard::{
            CF_UNICODETEXT, CLIPBOARD_SNAPSHOT_MAX_BYTES, ClipboardSnapshotBuilder,
        };

        let mut builder = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
        assert!(builder.push_entry(CF_UNICODETEXT, b"o\0r\0i\0g\0\0\0".to_vec()));
        let SnapshotCapture::Captured(snapshot) = builder.finish() else {
            panic!("expected captured snapshot");
        };
        let backup = ClipboardBackup {
            snapshot: snapshot.clone(),
            expected_sequence: 17,
        };
        assert_eq!(
            clipboard_restore_snapshot(Some(&backup), 17),
            Some(&snapshot)
        );
        assert_eq!(clipboard_restore_snapshot(Some(&backup), 18), None);
        assert_eq!(clipboard_restore_snapshot(None, 17), None);
    }

    #[test]
    fn begin_paste_in_flight_blocks_duplicate_concurrent_requests() {
        let mut in_flight = false;
        assert!(begin_paste_in_flight(&mut in_flight));
        assert!(in_flight);
        assert!(
            !begin_paste_in_flight(&mut in_flight),
            "second concurrent paste request must be ignored while first is in flight"
        );
        in_flight = false;
        assert!(begin_paste_in_flight(&mut in_flight));
    }

    #[test]
    fn prepare_paste_clipboard_preserves_elevated_and_backup_invariants() {
        use promptlens_platform::clipboard::{
            CF_UNICODETEXT, CLIPBOARD_SNAPSHOT_MAX_BYTES, ClipboardSnapshotBuilder,
        };

        let make_snapshot = |bytes: &[u8]| {
            let mut builder = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
            assert!(builder.push_entry(CF_UNICODETEXT, bytes.to_vec()));
            let SnapshotCapture::Captured(snapshot) = builder.finish() else {
                panic!("expected captured snapshot");
            };
            snapshot
        };
        let prior_snapshot = make_snapshot(b"p\0r\0i\0o\0r\0\0\0");

        let mut read_called = false;
        let elevated = prepare_paste_clipboard_with(
            true,
            true,
            || {
                read_called = true;
                Some(prior_snapshot.clone())
            },
            || Ok(()),
            || 99,
        );
        assert_eq!(elevated, Ok((true, None)));
        assert!(
            !read_called,
            "elevated targets must not read previous clipboard for restore"
        );

        let preserved = prepare_paste_clipboard_with(
            false,
            true,
            || Some(prior_snapshot.clone()),
            || Ok(()),
            || 42,
        );
        assert_eq!(
            preserved,
            Ok((
                false,
                Some(ClipboardBackup {
                    snapshot: prior_snapshot.clone(),
                    expected_sequence: 42,
                })
            ))
        );

        let mut read_when_disabled = false;
        let not_preserved = prepare_paste_clipboard_with(
            false,
            false,
            || {
                read_when_disabled = true;
                Some(prior_snapshot)
            },
            || Ok(()),
            || 43,
        );
        assert_eq!(not_preserved, Ok((false, None)));
        assert!(!read_when_disabled);
    }

    #[test]
    fn restore_clipboard_with_only_writes_when_sequence_matches() {
        use promptlens_platform::clipboard::{
            CF_UNICODETEXT, CLIPBOARD_SNAPSHOT_MAX_BYTES, ClipboardSnapshotBuilder,
        };

        let mut builder = ClipboardSnapshotBuilder::new(CLIPBOARD_SNAPSHOT_MAX_BYTES);
        assert!(builder.push_entry(CF_UNICODETEXT, b"s\0a\0v\0e\0d\0\0\0".to_vec()));
        let SnapshotCapture::Captured(snapshot) = builder.finish() else {
            panic!("expected captured snapshot");
        };
        let backup = ClipboardBackup {
            snapshot: snapshot.clone(),
            expected_sequence: 55,
        };
        let mut restored = None;
        assert_eq!(
            restore_clipboard_with(&backup, 56, |snap, seq| {
                restored = Some((snap.clone(), seq));
                Ok(true)
            }),
            Ok(())
        );
        assert_eq!(restored, None);

        assert_eq!(
            restore_clipboard_with(&backup, 55, |snap, seq| {
                restored = Some((snap.clone(), seq));
                Ok(true)
            }),
            Ok(())
        );
        assert_eq!(restored, Some((snapshot, 55)));
    }

    #[test]
    fn paste_text_and_close_window_keep_blocking_clipboard_io_off_ui_thread() {
        let src = include_str!("app.rs");
        let extract_fn = |signature: &str| -> &str {
            let start = src
                .find(signature)
                .unwrap_or_else(|| panic!("missing function {signature}"));
            let rest = &src[start..];
            let end = rest
                .find("\n    /// `Disparar CLI`")
                .or_else(|| rest.find("\npub async fn trim_when_idle"))
                .expect("function delimiter not found");
            &rest[..end]
        };

        let paste_fn = extract_fn("    pub fn paste_text(");
        assert!(
            paste_fn.contains("background_executor()"),
            "paste_text must offload clipboard I/O to background_executor"
        );
        assert!(
            !paste_fn.contains("read_clipboard_text") && !paste_fn.contains("copy_to_clipboard"),
            "paste_text must not invoke synchronous clipboard retry helpers on the UI thread"
        );

        let close_fn = extract_fn("pub fn close_window(");
        assert!(
            close_fn.contains("background_executor()")
                && close_fn.contains("restore_clipboard_if_unchanged"),
            "close_window must offload clipboard restoration to background_executor"
        );
        assert!(
            !close_fn.contains("copy_to_clipboard"),
            "close_window must not call copy_to_clipboard directly on the foreground executor"
        );
    }

    #[test]
    fn delivered_redacted_files_replace_previous_and_clear_on_exit() {
        use promptlens_core::attachments::{AttachmentKind, RedactedAttachment};

        let dir = std::env::temp_dir().join(format!(
            "promptlens-app-guard-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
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

        clear_delivered_redacted_files();
        let (first_path, first_guard) = make_guard("first.env");
        retain_delivered_redacted_files(vec![first_guard]);
        assert!(first_path.exists());

        let (second_path, second_guard) = make_guard("second.env");
        retain_delivered_redacted_files(vec![second_guard]);
        assert!(
            !first_path.exists(),
            "replacing delivered slot should delete previous delivered temp file"
        );
        assert!(second_path.exists());

        clear_delivered_redacted_files();
        assert!(
            !second_path.exists(),
            "clearing delivered slot should delete current delivered temp file"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn focus_registry_keeps_virtualized_and_pending_handles_then_prunes_offscreen() {
        let mut reg = FocusRegistryInner::<usize>::default();
        let mut next_id = 0usize;
        let mut alloc = || {
            next_id += 1;
            next_id
        };

        // Frame 1: render non-virtualized widgets, prune, then prepaint virtualized rows.
        reg.begin_frame();
        let h_clear = reg.get_or_insert_with("h-clear".into(), &mut alloc);
        reg.prune();
        // Prepaint of gpui::list runs after render()'s prune():
        let h_row0 = reg.get_or_insert_with("hist:10".into(), &mut alloc);
        let h_row1 = reg.get_or_insert_with("hist:11".into(), &mut alloc);
        // Between frames: arrow navigation focuses an off-screen row before next render.
        let h_target = reg.get_or_insert_with("hist:999".into(), &mut alloc);

        // Frame 2: prune must keep Frame 1's prepaint rows and arrow-key target alive.
        reg.begin_frame();
        assert_eq!(
            reg.get_or_insert_with("h-clear".into(), &mut alloc),
            h_clear
        );
        reg.prune();
        assert_eq!(reg.lookup("hist:10"), Some(h_row0));
        assert_eq!(reg.lookup("hist:11"), Some(h_row1));
        assert_eq!(reg.lookup("hist:999"), Some(h_target));
        // Frame 2 prepaint scrolls to hist:999, so hist:10 and hist:11 are now off-screen.
        assert_eq!(
            reg.get_or_insert_with("hist:999".into(), &mut alloc),
            h_target
        );

        // Frame 3: off-screen rows from Frame 1 must now be pruned (no leaks), while hist:999 stays.
        reg.begin_frame();
        assert_eq!(
            reg.get_or_insert_with("h-clear".into(), &mut alloc),
            h_clear
        );
        reg.prune();
        assert_eq!(reg.lookup("hist:10"), None);
        assert_eq!(reg.lookup("hist:11"), None);
        assert_eq!(reg.lookup("hist:999"), Some(h_target));

        // Frame 4: after leaving the History tab (no prepaint for hist:999 in Frame 3), hist:999 is pruned.
        reg.begin_frame();
        reg.prune();
        assert_eq!(reg.lookup("hist:999"), None);
    }

    #[test]
    fn rule_and_struct_edit_dirty_checks() {
        let mut rule = RuleEdit {
            id: Some("r1".into()),
            project_only: false,
            error: None,
            initial_text: "Always explain".into(),
            initial_project_only: false,
        };
        assert!(!rule.is_dirty("Always explain"));
        assert!(rule.is_dirty("Always explain clearly"));
        rule.project_only = true;
        assert!(rule.is_dirty("Always explain"));
        rule.project_only = false;
        assert!(!rule.is_dirty("Always explain"));

        let structure = StructEdit {
            id: Some("s1".into()),
            label_error: None,
            sections_error: None,
            initial_label: "Spec".into(),
            initial_sections: "Context\nPlan".into(),
        };
        assert!(!structure.is_dirty("Spec", "Context\nPlan"));
        assert!(structure.is_dirty("Spec v2", "Context\nPlan"));
        assert!(structure.is_dirty("Spec", "Context\nPlan\nRisks"));
    }

    #[test]
    fn quick_and_folder_edit_dirty_checks() {
        let quick_initial = QuickEditSnapshot {
            title: "Review".into(),
            trigger: ":rev".into(),
            text: "Review {{file}}".into(),
            folder_id: Some("f1".into()),
            slot: Some(1),
            icon: "★".into(),
            color: "blue".into(),
            project_only: false,
            confirm_2_clicks: false,
            send: false,
        };
        let mut quick = QuickEdit {
            id: Some("q1".into()),
            folder_id: quick_initial.folder_id.clone(),
            slot: quick_initial.slot,
            icon: quick_initial.icon.clone(),
            color: quick_initial.color.clone(),
            project_only: quick_initial.project_only,
            confirm_2_clicks: quick_initial.confirm_2_clicks,
            send: quick_initial.send,
            error: None,
            trigger_error: None,
            initial: quick_initial,
        };
        assert!(!quick.is_dirty("Review", ":rev", "Review {{file}}"));
        assert!(quick.is_dirty("Review PR", ":rev", "Review {{file}}"));
        assert!(quick.is_dirty("Review", ":review", "Review {{file}}"));
        assert!(quick.is_dirty("Review", ":rev", "Review {{file}} carefully"));
        quick.folder_id = None;
        assert!(quick.is_dirty("Review", ":rev", "Review {{file}}"));
        quick.folder_id = Some("f1".into());
        quick.slot = Some(2);
        assert!(quick.is_dirty("Review", ":rev", "Review {{file}}"));
        quick.slot = Some(1);
        quick.icon = "⚡".into();
        assert!(quick.is_dirty("Review", ":rev", "Review {{file}}"));
        quick.icon = "★".into();
        quick.color = "green".into();
        assert!(quick.is_dirty("Review", ":rev", "Review {{file}}"));
        quick.color = "blue".into();
        quick.project_only = true;
        assert!(quick.is_dirty("Review", ":rev", "Review {{file}}"));
        quick.project_only = false;
        quick.confirm_2_clicks = true;
        assert!(quick.is_dirty("Review", ":rev", "Review {{file}}"));
        quick.confirm_2_clicks = false;
        quick.send = true;
        assert!(quick.is_dirty("Review", ":rev", "Review {{file}}"));
        quick.send = false;
        assert!(!quick.is_dirty("Review", ":rev", "Review {{file}}"));

        assert!(should_dismiss_inline_trigger_on_escape(false, false, true));
        assert!(!should_dismiss_inline_trigger_on_escape(true, false, true));
        assert!(!should_dismiss_inline_trigger_on_escape(false, true, true));
        assert!(!should_dismiss_inline_trigger_on_escape(
            false, false, false
        ));

        let folder_initial = FolderEditSnapshot {
            name: "Daily".into(),
            icon: "▣".into(),
            color: String::new(),
            project_only: false,
        };
        let mut folder = FolderEdit {
            id: Some("f1".into()),
            icon: folder_initial.icon.clone(),
            color: folder_initial.color.clone(),
            project_only: folder_initial.project_only,
            error: None,
            initial: folder_initial,
        };
        assert!(!folder.is_dirty("Daily"));
        assert!(folder.is_dirty("Daily Ops"));
        folder.icon = "★".into();
        assert!(folder.is_dirty("Daily"));
        folder.icon = "▣".into();
        folder.color = "amber".into();
        assert!(folder.is_dirty("Daily"));
        folder.color = String::new();
        folder.project_only = true;
        assert!(folder.is_dirty("Daily"));
        folder.project_only = false;
        assert!(!folder.is_dirty("Daily"));
    }

    #[test]
    fn mini_auto_collapse_blocks_unread_outcomes_and_open_popovers() {
        let mut s = AppState::new();
        s.mode = Mode::Mini;
        s.prefs.mini_auto_hide = true;

        // Idle Mini Mode with cursor outside allows auto-collapse.
        assert!(can_auto_collapse_mini(&s, false, false, false));

        // Unread result blocks auto-collapse until the user acts.
        s.phase = Phase::Done;
        s.mini_review_pending = true;
        assert!(!can_auto_collapse_mini(&s, false, false, false));

        // Unread error also blocks auto-collapse until dismissed/retried/edited.
        s.phase = Phase::failed("HTTP 429");
        assert!(!can_auto_collapse_mini(&s, false, false, false));

        // Dismissing the error clears the pending flag and resumes idle auto-collapse.
        assert!(s.dismiss_error_state());
        assert!(!s.mini_review_pending);
        assert!(can_auto_collapse_mini(&s, false, false, false));

        // Open Pop::Projects or Pop::Level overlay keeps Mini Mode expanded until closed.
        assert!(!can_auto_collapse_mini(&s, false, true, false));
        // Hovering, auto-hide disabled, busy, or non-Mini mode also block auto-collapse.
        assert!(!can_auto_collapse_mini(&s, true, false, false));
        s.phase = Phase::Calling;
        assert!(!can_auto_collapse_mini(&s, false, false, false));
        s.phase = Phase::Idle;
        s.prefs.mini_auto_hide = false;
        assert!(!can_auto_collapse_mini(&s, false, false, false));
    }

    #[test]
    fn editing_draft_focus_scope_and_escape_are_scoped_to_visible_draft_editor() {
        // Visible in Floating and Workbench/Improve when a result is visible.
        assert!(is_draft_editing_active(
            true,
            Mode::Floating,
            Tab::Settings,
            true
        ));
        assert!(is_draft_editing_active(
            true,
            Mode::Workbench,
            Tab::Improve,
            true
        ));
        assert!(!is_draft_editing_active(
            false,
            Mode::Workbench,
            Tab::Improve,
            true
        ));

        // Inactive when no result is visible, even in Floating or Workbench/Improve.
        for (mode, expected_escape) in [
            (Mode::Floating, EscapeAction::CloseWindow),
            (Mode::Workbench, EscapeAction::None),
        ] {
            let active = is_draft_editing_active(true, mode, Tab::Improve, false);
            assert!(
                !active,
                "draft editor must not be active without a visible result in {mode:?}"
            );
            let scope = resolve_focus_scope(false, false, false, false, active, false);
            assert_eq!(scope, FocusScope::Main);
            let esc = escape_action(false, false, false, active, false, false, true, false, mode);
            assert_eq!(esc, expected_escape);
            assert_eq!(
                resolve_delivery_source(active, "stale draft", None, "composer prompt"),
                "composer prompt"
            );
            assert_eq!(resolve_delivery_source(active, "stale draft", None, ""), "");
        }

        // Hidden on all non-Improve Workbench tabs and in Mini mode.
        for tab in [
            Tab::Quick,
            Tab::Models,
            Tab::Rules,
            Tab::History,
            Tab::Settings,
        ] {
            assert!(
                !is_draft_editing_active(true, Mode::Workbench, tab, true),
                "draft editor must not be active on {tab:?}"
            );
            let scope = resolve_focus_scope(
                false,
                false,
                false,
                false,
                is_draft_editing_active(true, Mode::Workbench, tab, true),
                false,
            );
            assert_eq!(scope, FocusScope::Main);
            let esc = escape_action(
                false,
                false,
                false,
                is_draft_editing_active(true, Mode::Workbench, tab, true),
                false,
                false,
                false,
                false,
                Mode::Workbench,
            );
            assert_eq!(esc, EscapeAction::None);
        }

        assert!(!is_draft_editing_active(
            true,
            Mode::Mini,
            Tab::Improve,
            true
        ));
        let mini_scope = resolve_focus_scope(
            false,
            false,
            false,
            false,
            is_draft_editing_active(true, Mode::Mini, Tab::Improve, true),
            false,
        );
        assert_eq!(mini_scope, FocusScope::Main);
    }

    #[test]
    fn paste_to_previous_blocks_non_improve_workbench_tabs() {
        assert!(can_paste_to_previous(
            FocusScope::Main,
            Mode::Floating,
            Tab::Settings
        ));
        assert!(can_paste_to_previous(
            FocusScope::EditingDraft,
            Mode::Floating,
            Tab::Improve
        ));
        assert!(can_paste_to_previous(
            FocusScope::Main,
            Mode::Mini,
            Tab::Settings
        ));
        assert!(can_paste_to_previous(
            FocusScope::Main,
            Mode::Workbench,
            Tab::Improve
        ));
        assert!(can_paste_to_previous(
            FocusScope::EditingDraft,
            Mode::Workbench,
            Tab::Improve
        ));

        for tab in [
            Tab::Quick,
            Tab::Models,
            Tab::Rules,
            Tab::History,
            Tab::Settings,
        ] {
            assert!(!can_paste_to_previous(
                FocusScope::Main,
                Mode::Workbench,
                tab
            ));
            assert!(!can_paste_to_previous(
                FocusScope::EditingDraft,
                Mode::Workbench,
                tab
            ));
        }

        assert!(!can_paste_to_previous(
            FocusScope::Popover,
            Mode::Workbench,
            Tab::Improve
        ));
        assert!(!can_paste_to_previous(
            FocusScope::Busy,
            Mode::Floating,
            Tab::Improve
        ));
    }

    #[test]
    fn draft_navigation_auto_commits_dirty_edits_and_exits_cleanly() {
        // Not editing -> no-op.
        assert_eq!(
            draft_action_on_navigation(
                false,
                Mode::Workbench,
                Tab::Settings,
                false,
                "edited",
                Some("orig")
            ),
            DraftNavigationAction::KeepEditing
        );

        // Staying on Workbench Improve without mode change -> keep editing.
        assert_eq!(
            draft_action_on_navigation(
                true,
                Mode::Workbench,
                Tab::Improve,
                false,
                "edited",
                Some("orig")
            ),
            DraftNavigationAction::KeepEditing
        );

        // Switching to Settings with dirty edits -> commit and notify.
        assert_eq!(
            draft_action_on_navigation(
                true,
                Mode::Workbench,
                Tab::Settings,
                false,
                "edited",
                Some("orig")
            ),
            DraftNavigationAction::CommitAndNotify
        );

        // Switching to Settings with unmodified draft -> exit silently without toast.
        assert_eq!(
            draft_action_on_navigation(
                true,
                Mode::Workbench,
                Tab::Settings,
                false,
                "orig",
                Some("orig")
            ),
            DraftNavigationAction::ExitSilently
        );

        // Switching mode (e.g. Ctrl+Shift+E Workbench -> Floating) with dirty edits -> commit and notify.
        assert_eq!(
            draft_action_on_navigation(
                true,
                Mode::Floating,
                Tab::Improve,
                true,
                "edited",
                Some("orig")
            ),
            DraftNavigationAction::CommitAndNotify
        );

        // Switching mode to Mini with clean draft -> exit silently.
        assert_eq!(
            draft_action_on_navigation(true, Mode::Mini, Tab::Improve, true, "orig", Some("orig")),
            DraftNavigationAction::ExitSilently
        );

        // Notice string is localized in both PT-BR and EN.
        let pt = L(Lang::PtBr).t("ui.draft_saved_on_navigation");
        let en = L(Lang::En).t("ui.draft_saved_on_navigation");
        assert_ne!(pt, "ui.draft_saved_on_navigation");
        assert_ne!(en, "ui.draft_saved_on_navigation");
        assert_ne!(pt, en);
    }

    #[test]
    fn set_mode_routes_non_mini_transitions_through_apply_mode_geometry() {
        let src = include_str!("app.rs");
        let start = src
            .find("    pub fn set_mode(")
            .expect("missing set_mode function");
        let rest = &src[start..];
        let end = rest
            .find("\n    /// Atalho do Modo Flutuante")
            .expect("set_mode delimiter not found");
        let set_mode_fn = &rest[..end];
        assert!(
            set_mode_fn.contains("self.apply_mode_geometry(mode, window, cx);"),
            "set_mode must route non-Mini transitions through apply_mode_geometry"
        );
        assert!(
            !set_mode_fn.contains("window.resize("),
            "set_mode must not bypass apply_mode_geometry with direct window.resize"
        );
    }

    #[test]
    fn stream_follow_pins_growth_pauses_on_scroll_up_and_resumes_at_bottom() {
        // Short content: stays in auto-follow without scrolling.
        assert_eq!(reconcile_stream_follow(true, 0.0, 0.0, 0.0), (true, None));

        // Content grows while auto-following: offset didn't move upward, so pin to bottom.
        assert_eq!(
            reconcile_stream_follow(true, 120.0, 0.0, 0.0),
            (true, Some(-120.0))
        );
        assert_eq!(
            reconcile_stream_follow(true, 200.0, -120.0, -120.0),
            (true, Some(-200.0))
        );

        // User scrolls upward above bottom threshold: auto-follow pauses immediately.
        assert_eq!(
            reconcile_stream_follow(true, 200.0, -140.0, -200.0),
            (false, None)
        );

        // Additional deltas while paused do not force scrolling back down.
        assert_eq!(
            reconcile_stream_follow(false, 280.0, -140.0, -140.0),
            (false, None)
        );

        // User manually scrolls back within bottom threshold: auto-follow resumes.
        assert_eq!(
            reconcile_stream_follow(false, 280.0, -270.0, -140.0),
            (true, None)
        );

        // Viewport grows and GPUI clamps offset_y upward to -new_max_y: stays pinned.
        assert_eq!(
            reconcile_stream_follow(true, 100.0, -100.0, -280.0),
            (true, None)
        );
    }

    #[test]
    fn clearing_paste_recovery_shrinks_idle_floating_height_by_52px() {
        let mut s = AppState::new();
        let baseline = floating_height(&s, 3);
        s.paste_recovery = Some(PasteFailureReason::FocusTimeout);
        s.paste_manual_retry_only = true;
        let with_banner = floating_height(&s, 3);
        assert_eq!(with_banner, baseline + 52.0);

        assert!(s.clear_paste_recovery());
        assert_eq!(floating_height(&s, 3), baseline);
    }

    #[test]
    fn refine_and_continue_truncated_reset_draft_delivered_for_disk_persistence() {
        let snap = SessionSnapshot {
            composer: "improve parser error handling".into(),
            attachments: Vec::new(),
            excluded: HashSet::new(),
            project: None,
            level: Level::Standard,
            quick: QuickSel::Auto,
            result: None,
            phase: Phase::Done,
            undo: VecDeque::new(),
            paste_recovery: None,
            manual_retry_only: false,
        };
        assert!(disk_draft_for_snapshot(true, &snap).is_none());
        let saved = disk_draft_for_snapshot(false, &snap).expect("unsaved draft persisted");
        assert_eq!(saved.composer, "improve parser error handling");

        let empty_snap = SessionSnapshot {
            composer: "   ".into(),
            ..snap
        };
        assert!(disk_draft_for_snapshot(false, &empty_snap).is_none());

        let src = include_str!("app.rs");
        for (sig, end_marker) in [
            (
                "    pub fn refine(&mut self, cx: &mut Context<Self>) {",
                "\n    /// Continua uma resposta truncada",
            ),
            (
                "    pub fn continue_truncated(&mut self, cx: &mut Context<Self>) {",
                "\n    /// Texto que será entregue:",
            ),
        ] {
            let start = src.find(sig).expect("missing prompt entrypoint");
            let rest = &src[start..];
            let end = rest.find(end_marker).expect("missing delimiter");
            let body = &rest[..end];
            assert!(
                body.contains("self.draft_delivered = false;"),
                "{sig} must reset self.draft_delivered = false"
            );
        }
    }

    #[test]
    fn clone_structure_prefill_uses_localized_copy_suffix_and_clears_id() {
        use promptlens_core::rules::{Structure, built_in_structures};

        let brief = built_in_structures()
            .into_iter()
            .find(|s| s.id == "brief")
            .expect("built-in brief structure");

        let (label_en, sections_en, edit_en) =
            crate::views::rules::cloned_structure_prefill(Lang::En, &brief);
        assert_eq!(edit_en.id, None);
        assert_eq!(label_en, "Task brief (copy)");
        assert_eq!(sections_en, brief.sections.join("\n"));
        assert!(!edit_en.is_dirty(&label_en, &sections_en));

        let (label_pt, sections_pt, edit_pt) =
            crate::views::rules::cloned_structure_prefill(Lang::PtBr, &brief);
        assert_eq!(edit_pt.id, None);
        assert_eq!(label_pt, "Resumo da tarefa (cópia)");
        assert_eq!(sections_pt, brief.sections.join("\n"));

        let custom = Structure {
            id: "custom-123".into(),
            label: "API RFC".into(),
            sections: vec!["Summary".into(), "Endpoints".into()],
        };
        let (custom_label, custom_sections, custom_edit) =
            crate::views::rules::cloned_structure_prefill(Lang::En, &custom);
        assert_eq!(custom_edit.id, None);
        assert_eq!(custom_label, "API RFC (copy)");
        assert_eq!(custom_sections, "Summary\nEndpoints");
    }

    #[test]
    fn rules_prompt_preview_assembles_synchronously_with_scoped_rules_and_no_project_fallback() {
        use promptlens_core::prompts::Style;
        use promptlens_core::rules::{Rule, project_scope};

        let mut state = AppState::new();
        state.quick = QuickSel::Structure("steps".into());
        state.settings.structure_id = Some("steps".into());
        state.settings.output_language = "en".into();
        state.settings.custom_instructions = "Be concise.".into();
        state.project = Some(Project {
            key: "c:/work/demo".into(),
            name: "demo".into(),
            path: "C:/Work/demo".into(),
            pinned: false,
            last_used_ms: 0,
        });
        state.rules = vec![
            Rule {
                id: "r1".into(),
                text: "First global rule".into(),
                scope: String::new(),
                enabled: true,
            },
            Rule {
                id: "r2".into(),
                text: "Disabled rule".into(),
                scope: String::new(),
                enabled: false,
            },
            Rule {
                id: "r3".into(),
                text: "Demo project rule".into(),
                scope: project_scope("c:/work/demo"),
                enabled: true,
            },
            Rule {
                id: "r4".into(),
                text: "Other project rule".into(),
                scope: project_scope("c:/work/other"),
                enabled: true,
            },
        ];

        let with_project = crate::views::rules::build_rules_prompt_preview(&state);
        assert_eq!(with_project.project_name.as_deref(), Some("demo"));
        assert_eq!(with_project.active_rules_count, 2);
        assert_eq!(with_project.structure_id.as_deref(), Some("steps"));
        assert!(with_project.prompt.contains("1. Goal\n2. Steps\n3. Verify"));
        assert!(with_project.prompt.contains("Be concise."));
        let idx_global = with_project
            .prompt
            .find("- First global rule")
            .expect("global rule in preview");
        let idx_proj = with_project
            .prompt
            .find("- Demo project rule")
            .expect("project rule in preview");
        assert!(idx_global < idx_proj, "rules must preserve order");
        assert!(!with_project.prompt.contains("Disabled rule"));
        assert!(!with_project.prompt.contains("Other project rule"));

        // With no active project and style mode, preview uses global rules only.
        state.project = None;
        state.quick = QuickSel::Style(Style::Concise);
        state.settings.structure_id = None;
        let global_only = crate::views::rules::build_rules_prompt_preview(&state);
        assert_eq!(global_only.project_name, None);
        assert_eq!(global_only.structure_id, None);
        assert_eq!(global_only.style, Style::Concise);
        assert_eq!(global_only.active_rules_count, 1);
        assert!(global_only.prompt.contains("- First global rule"));
        assert!(!global_only.prompt.contains("Demo project rule"));
    }

    #[test]
    fn refine_and_continue_truncated_reset_draft_delivered_for_exit_persistence() {
        let src = include_str!("app.rs");
        let refine_start = src
            .find("    pub fn refine(&mut self, cx: &mut Context<Self>) {")
            .expect("missing refine method");
        let continue_start = src
            .find("    pub fn continue_truncated(&mut self, cx: &mut Context<Self>) {")
            .expect("missing continue_truncated method");
        let delivery_start = src
            .find("    pub fn delivery_text(&self, cx: &App) -> String {")
            .expect("missing delivery_text method");
        let refine_fn = &src[refine_start..continue_start];
        let continue_fn = &src[continue_start..delivery_start];
        assert!(
            refine_fn.contains("self.draft_delivered = false;"),
            "refine must reset draft_delivered so exit persistence saves updated drafts"
        );
        assert!(
            continue_fn.contains("self.draft_delivered = false;"),
            "continue_truncated must reset draft_delivered so exit persistence saves updated drafts"
        );
    }

    #[test]
    fn result_list_sync_transitions_handle_growth_empty_and_reset() {
        let list = ListState::new(0, ListAlignment::Top, px(STREAM_LIST_OVERDRAW));
        let sync = Cell::new(None);

        // Initial sync populates item count and records sync state.
        sync_result_list_state(&list, &sync, 5);
        assert_eq!(list.item_count(), 5);
        assert_eq!(sync.get(), Some(5));

        // Same block count is a no-op.
        sync_result_list_state(&list, &sync, 5);
        assert_eq!(list.item_count(), 5);
        assert_eq!(sync.get(), Some(5));

        // Changing block count resets list to new length.
        sync_result_list_state(&list, &sync, 12);
        assert_eq!(list.item_count(), 12);
        assert_eq!(sync.get(), Some(12));

        // Empty parsed blocks are handled safely.
        sync_result_list_state(&list, &sync, 0);
        assert_eq!(list.item_count(), 0);
        assert_eq!(sync.get(), Some(0));

        // Resetting on new result (same block count as before) forces a fresh reset.
        sync_result_list_state(&list, &sync, 5);
        list.reset(0);
        sync.set(None);
        sync_result_list_state(&list, &sync, 5);
        assert_eq!(list.item_count(), 5);
        assert_eq!(sync.get(), Some(5));
    }

    #[test]
    fn followup_change_notifies_only_when_non_empty_state_toggles() {
        let mut has_text = false;

        // Whitespace-only input keeps button disabled without notifying.
        assert!(!should_notify_followup_change(&mut has_text, false));
        assert!(!has_text);

        // Transition empty -> non-empty notifies once.
        assert!(should_notify_followup_change(&mut has_text, true));
        assert!(has_text);

        // Subsequent keystrokes while non-empty skip root notifications.
        assert!(!should_notify_followup_change(&mut has_text, true));
        assert!(!should_notify_followup_change(&mut has_text, true));
        assert!(has_text);

        // Transition non-empty -> empty notifies once.
        assert!(should_notify_followup_change(&mut has_text, false));
        assert!(!has_text);

        // Clearing an already-empty input does not notify.
        assert!(!should_notify_followup_change(&mut has_text, false));
        assert!(!has_text);
    }
}
