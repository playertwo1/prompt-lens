use super::window::*;
use crate::state::{AppState, Enhanced, Mode, PasteFailureReason, Phase, QuickSel, Tab, UndoEntry};
use crate::theme::{
    FLOATING_MAX_HEIGHT, FLOATING_SIZE, MINI_SIZE, WORKBENCH_MIN_SIZE, WORKBENCH_SIZE,
};
use gpui::{App, FocusHandle, KeyBinding, Pixels, Size, Window, actions, px, size};
use promptlens_core::attachments::{RedactedFileGuard, SavedAttachment};
use promptlens_core::context::Level;
use promptlens_core::storage::{
    Project, SecretGuardTarget, SessionDraft, StorageError, clear_session_draft, save_session_draft,
};
use promptlens_platform::windows::set_window_min_size;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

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

pub(super) struct FocusRegistryInner<H> {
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
    pub(super) fn begin_frame(&mut self) {
        self.frame = self.frame.saturating_add(1);
    }

    pub(super) fn get_or_insert_with(&mut self, key: String, make: impl FnOnce() -> H) -> H {
        let frame = self.frame;
        let entry = self.handles.entry(key).or_insert_with(|| (make(), frame));
        entry.1 = frame;
        entry.0.clone()
    }

    #[cfg(test)]
    pub(super) fn lookup(&self, key: &str) -> Option<H> {
        self.handles.get(key).map(|(handle, _)| handle.clone())
    }

    pub(super) fn prune(&mut self) {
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
pub(super) fn mode_min_size(mode: Mode) -> (f32, f32) {
    match mode {
        Mode::Floating => FLOATING_SIZE,
        Mode::Workbench => WORKBENCH_MIN_SIZE,
        Mode::Mini => (0.0, 0.0),
    }
}

/// Aplica o piso do modo atual. A mesma janela troca de modo, e o `window_min_size` do GPUI só
/// vale na criação.
pub(super) fn apply_min_size(mode: Mode, window: &Window) {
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
pub fn is_draft_editing_active(editing_draft: bool, mode: Mode, tab: Tab) -> bool {
    editing_draft && draft_editor_visible_in(mode, tab)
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
    pub undo: Vec<UndoEntry>,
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

pub(super) fn session_draft_from_snapshot(snap: &SessionSnapshot) -> SessionDraft {
    SessionDraft {
        composer: snap.composer.clone(),
        project: snap.project.clone(),
        context_level: snap.level.as_str().to_string(),
        quick_mode: snap.quick.to_draft_str(),
    }
}

pub(super) fn persist_session_draft_in_background(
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
