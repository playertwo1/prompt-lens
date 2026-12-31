use super::*;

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
    AbSlotRecoveryModel(crate::state::AbSlotId),
    CompareBase,
    EvalStructureA,
    EvalStructureB,
    EvalProfile,
    AbAssertionCase,
    Attachments,
    MiniAnchor,
    Scope,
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

/// Editor inline de preset de estilo personalizado na aba Configurações.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomStyleEdit {
    pub id: Option<String>,
    pub color: promptlens_core::storage::CustomStyleColor,
    pub name_error: Option<&'static str>,
    pub instructions_error: Option<&'static str>,
    pub initial_name: String,
    pub initial_instructions: String,
    pub initial_color: promptlens_core::storage::CustomStyleColor,
}

impl CustomStyleEdit {
    pub fn is_dirty(&self, name: &str, instructions: &str) -> bool {
        name != self.initial_name
            || instructions != self.initial_instructions
            || self.color != self.initial_color
    }
}

/// Snapshot inicial dos campos de `EvalCaseEdit` para detectar alterações não salvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalCaseEditSnapshot {
    pub request: String,
    pub must_keep: String,
    pub forbidden: String,
    pub lead_cmd: String,
    pub language: String,
    pub max_chars: String,
    pub out_contains: String,
    pub out_forbidden: String,
    pub out_sections: String,
    pub out_max_chars: String,
    pub out_max_latency: String,
    pub out_must_be_json: bool,
}

/// Estado do editor inline de caso de teste na avaliação de estruturas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvalCaseEdit {
    pub id: Option<String>,
    pub name: String,
    pub enabled: bool,
    pub out_must_be_json: bool,
    pub request_error: Option<&'static str>,
    pub regex_error: Option<String>,
    pub max_chars_error: Option<&'static str>,
    pub out_regex_error: Option<String>,
    pub out_max_chars_error: Option<&'static str>,
    pub out_max_latency_error: Option<&'static str>,
    pub initial: EvalCaseEditSnapshot,
}

impl EvalCaseEdit {
    #[expect(
        clippy::too_many_arguments,
        reason = "Verifica alterações não salvas em todos os campos do editor de caso de avaliação."
    )]
    pub fn is_dirty(
        &self,
        request: &str,
        must_keep: &str,
        forbidden: &str,
        lead_cmd: &str,
        language: &str,
        max_chars: &str,
        out_contains: &str,
        out_forbidden: &str,
        out_sections: &str,
        out_max_chars: &str,
        out_max_latency: &str,
    ) -> bool {
        request != self.initial.request
            || must_keep != self.initial.must_keep
            || forbidden != self.initial.forbidden
            || lead_cmd != self.initial.lead_cmd
            || language != self.initial.language
            || max_chars != self.initial.max_chars
            || out_contains != self.initial.out_contains
            || out_forbidden != self.initial.out_forbidden
            || out_sections != self.initial.out_sections
            || out_max_chars != self.initial.out_max_chars
            || out_max_latency != self.initial.out_max_latency
            || self.out_must_be_json != self.initial.out_must_be_json
    }
}

/// Tipo de gatilho inline ativo no composer (`QuickPrompt` para `:gatilho`, `Mention` para `@contexto`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InlineTriggerKind {
    #[default]
    QuickPrompt,
    Mention,
}

/// Estado do autocomplete inline de gatilhos no composer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InlineTriggerState {
    /// Tipo do popover inline ativo.
    pub kind: InlineTriggerKind,
    /// Token ativo detectado no cursor do rascunho (ex.: `":rev"` ou `"@src/"`), ou `None` quando fechado.
    pub token: Option<String>,
    /// Faixa de bytes no composer correspondente ao token ativo.
    pub range: Option<std::ops::Range<usize>>,
    /// Índice selecionado na lista de correspondências.
    pub selected: usize,
    /// Rascunho e posição do cursor para os quais o usuário dispensou o popover com `Esc`
    /// (mover o cursor ou editar o texto reabilita o autocomplete).
    pub dismissed: Option<(String, usize)>,
    /// Resultado em cache da última busca de `@`-menções (reutilizado no render e na navegação).
    pub(crate) cached_mention: Option<crate::app::MentionLookup>,
    /// Versão de `ProjectMentionIndex` usada para calcular `cached_mention`.
    pub(crate) cached_mention_index_version: u64,
    /// Chave `(draft, cursor, has_project)` correspondente a `cached_mention`.
    pub(crate) cached_mention_key: Option<(String, usize, bool)>,
}

impl InlineTriggerState {
    pub fn is_dismissed(&self, draft: &str, cursor: usize) -> bool {
        self.dismissed
            .as_ref()
            .is_some_and(|(d, c)| d == draft && *c == cursor)
    }

    pub fn dismiss(&mut self, draft: String, cursor: usize) {
        self.dismissed = Some((draft, cursor));
        self.kind = InlineTriggerKind::QuickPrompt;
        self.token = None;
        self.range = None;
        self.selected = 0;
        self.cached_mention = None;
        self.cached_mention_key = None;
    }
}

/// Snapshot inicial dos campos de `QuickEdit` para detectar alterações não salvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickEditSnapshot {
    pub title: String,
    pub trigger: String,
    pub trigger_mode: promptlens_core::quick::QuickTriggerMode,
    pub text: String,
    pub include_apps: String,
    pub exclude_apps: String,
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
    pub trigger_mode: promptlens_core::quick::QuickTriggerMode,
    pub project_only: bool,
    pub confirm_2_clicks: bool,
    pub send: bool,
    pub error: Option<&'static str>,
    pub trigger_error: Option<&'static str>,
    pub history_open: bool,
    pub selected_revision: Option<usize>,
    pub initial: QuickEditSnapshot,
}

impl QuickEdit {
    pub fn is_dirty(
        &self,
        title: &str,
        trigger: &str,
        text: &str,
        include_apps: &str,
        exclude_apps: &str,
    ) -> bool {
        title != self.initial.title
            || trigger != self.initial.trigger
            || self.trigger_mode != self.initial.trigger_mode
            || text != self.initial.text
            || include_apps != self.initial.include_apps
            || exclude_apps != self.initial.exclude_apps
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
    pub include_apps: String,
    pub exclude_apps: String,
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
    pub filter_error: Option<String>,
    pub initial: FolderEditSnapshot,
}

impl FolderEdit {
    pub fn is_dirty(&self, name: &str, include_apps: &str, exclude_apps: &str) -> bool {
        name != self.initial.name
            || include_apps != self.initial.include_apps
            || exclude_apps != self.initial.exclude_apps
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
    pub custom_token_budget: Entity<InputState>,
    pub quick_search: Entity<InputState>,
    pub quick_library_search: Entity<InputState>,
    pub history_search: Entity<InputState>,
    pub rule_body: Entity<TextareaState>,
    pub struct_label: Entity<InputState>,
    pub struct_sections: Entity<TextareaState>,
    pub eval_case_request: Entity<InputState>,
    pub eval_case_must_keep: Entity<InputState>,
    pub eval_case_forbidden: Entity<TextareaState>,
    pub eval_case_lead_cmd: Entity<InputState>,
    pub eval_case_language: Entity<InputState>,
    pub eval_case_max_chars: Entity<InputState>,
    pub eval_case_out_contains: Entity<InputState>,
    pub eval_case_out_forbidden: Entity<TextareaState>,
    pub eval_case_out_sections: Entity<InputState>,
    pub eval_case_out_max_chars: Entity<InputState>,
    pub eval_case_out_max_latency: Entity<InputState>,
    pub ab_assert_contains: Entity<InputState>,
    pub ab_assert_forbidden: Entity<TextareaState>,
    pub ab_assert_max_chars: Entity<InputState>,
    pub ab_assert_max_latency: Entity<InputState>,
    pub clarify_answers: [Entity<InputState>; 3],
    pub quick_title: Entity<InputState>,
    pub quick_trigger: Entity<InputState>,
    pub quick_text: Entity<TextareaState>,
    pub quick_include_apps: Entity<InputState>,
    pub quick_exclude_apps: Entity<InputState>,
    pub quick_folder: Entity<InputState>,
    pub quick_folder_include_apps: Entity<InputState>,
    pub quick_folder_exclude_apps: Entity<InputState>,
    pub prov_label: Entity<InputState>,
    pub prov_key: Entity<InputState>,
    pub prov_model: Entity<InputState>,
    pub prov_model_search: Entity<InputState>,
    pub account_model_search: Entity<InputState>,
    pub prov_url: Entity<InputState>,
    pub prov_cmd: Entity<InputState>,
    pub prov_args: Entity<InputState>,
    pub prov_max_tokens: Entity<InputState>,
    pub terminal: Entity<InputState>,
    pub editor: Entity<InputState>,
    pub sync_path: Entity<InputState>,
    pub cli_template: Entity<InputState>,
    pub paste_ctrl_shift_apps: Entity<InputState>,
    pub trigger_blocked_apps: Entity<InputState>,
    pub timeout_secs: Entity<InputState>,
    pub custom_style_name: Entity<InputState>,
    pub custom_style_instructions: Entity<TextareaState>,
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
        cursor_rewind: usize,
    },
}

pub const CLIPBOARD_RESTORE_DELAY: Duration = Duration::from_millis(250);

pub(super) fn clipboard_restore_snapshot(
    backup: Option<&ClipboardBackup>,
    current_sequence: u32,
) -> Option<&ClipboardSnapshot> {
    let backup = backup?;
    should_restore_clipboard(backup.expected_sequence, current_sequence).then_some(&backup.snapshot)
}

pub(super) fn begin_paste_in_flight(in_flight: &mut bool) -> bool {
    if *in_flight {
        return false;
    }
    *in_flight = true;
    true
}

pub(super) fn prepare_paste_clipboard_with(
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

pub(super) fn prepare_paste_clipboard(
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

pub(super) fn restore_clipboard_with(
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

pub(super) fn restore_clipboard_if_unchanged(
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

pub(super) static PASTE_REOPEN_TX: std::sync::Mutex<
    Option<async_channel::Sender<PasteReopenRequest>>,
> = std::sync::Mutex::new(None);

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

pub(super) static STARTUP_WARNINGS: std::sync::Mutex<Vec<StartupWarning>> =
    std::sync::Mutex::new(Vec::new());
/// Atalho global realmente registrado (pode ser o de reserva).
pub(super) static ACTIVE_HOTKEY: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
/// Espelho em memória de `Prefs::capture_selection` para o loop de atalho global não ler o disco.
pub(super) static CAPTURE_SELECTION: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
/// Espelho em memória do estado da expansão automática para rótulos da bandeja.
pub(super) static EXPANDER_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
pub(super) static EXPANDER_PAUSED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
pub(super) static TRAY_LANG: std::sync::Mutex<Lang> = std::sync::Mutex::new(Lang::PtBr);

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

pub fn tray_labels_for(lang: Lang, expander_enabled: bool, expander_paused: bool) -> TrayLabels {
    let toggle_expander = if !expander_enabled {
        tx(lang, "ui.tray_expander_off")
    } else if expander_paused {
        tx(lang, "ui.tray_resume_expander")
    } else {
        tx(lang, "ui.tray_pause_expander")
    };
    TrayLabels {
        open: tx(lang, "ui.tray_open").to_string(),
        toggle: tx(lang, "ui.tray_toggle").to_string(),
        mini: tx(lang, "ui.tray_mini").to_string(),
        toggle_expander: toggle_expander.to_string(),
        expander_enabled,
        exit: tx(lang, "ui.tray_exit").to_string(),
    }
}

pub fn tray_labels(lang: Lang) -> TrayLabels {
    tray_labels_for(
        lang,
        EXPANDER_ENABLED.load(std::sync::atomic::Ordering::Relaxed),
        EXPANDER_PAUSED.load(std::sync::atomic::Ordering::Relaxed),
    )
}

pub(super) static TRAY_LABELS_TX: std::sync::OnceLock<async_channel::Sender<TrayLabels>> =
    std::sync::OnceLock::new();

pub fn install_tray_label_channel() -> async_channel::Receiver<TrayLabels> {
    let (send, receive) = async_channel::unbounded();
    let _ = TRAY_LABELS_TX.set(send);
    receive
}

pub fn update_tray_labels(lang: Lang) {
    if let Ok(mut slot) = TRAY_LANG.lock() {
        *slot = lang;
    }
    if let Some(sender) = TRAY_LABELS_TX.get() {
        let _ = sender.try_send(tray_labels(lang));
    }
}

pub fn refresh_tray_expander_labels(enabled: bool, paused: bool) {
    EXPANDER_ENABLED.store(enabled, std::sync::atomic::Ordering::Relaxed);
    EXPANDER_PAUSED.store(paused, std::sync::atomic::Ordering::Relaxed);
    let lang = TRAY_LANG.lock().map(|g| *g).unwrap_or(Lang::PtBr);
    if let Some(sender) = TRAY_LABELS_TX.get() {
        let _ = sender.try_send(tray_labels_for(lang, enabled, paused));
    }
}

/// Atualizações incrementais enviadas pela UI ao coordenador do hook de teclado em background.
#[derive(Debug, Clone)]
pub enum ExpanderSync {
    Prefs {
        enabled: bool,
        paste_shortcut: String,
        paste_ctrl_shift_apps: Vec<String>,
        preserve_clipboard: bool,
        trigger_blocked_apps: Vec<String>,
        trigger_undo_backspace: bool,
    },
    QuickLibrary(promptlens_core::quick::QuickLibrary),
    ProjectScope {
        project_key: Option<String>,
    },
    LiveVars(promptlens_core::variables::Variables),
}

pub(super) static EXPANDER_SYNC_TX: std::sync::Mutex<Option<async_channel::Sender<ExpanderSync>>> =
    std::sync::Mutex::new(None);

pub fn install_expander_sync_channel() -> async_channel::Receiver<ExpanderSync> {
    let (send, receive) = async_channel::unbounded();
    if let Ok(mut slot) = EXPANDER_SYNC_TX.lock() {
        *slot = Some(send);
    }
    receive
}

pub fn sync_expander(msg: ExpanderSync) {
    if let Ok(slot) = EXPANDER_SYNC_TX.lock()
        && let Some(sender) = slot.as_ref()
    {
        let _ = sender.try_send(msg);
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

pub(super) static REBIND_TX: std::sync::OnceLock<async_channel::Sender<HotkeyRebind>> =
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
