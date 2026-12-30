//! Coordenador em segundo plano do hook de teclado do Windows (`WH_KEYBOARD_LL`) para
//! expansão automática de gatilhos de Quick Prompts em aplicativos externos.
//!
//! - Só instala o hook quando `enabled && !paused`.
//! - Desinstala o hook imediatamente ao desativar, pausar ou encerrar o app.
//! - Nunca grava, registra ou envia teclas digitadas; todo estado do buffer vive só em RAM.

use crate::app::{CLIPBOARD_RESTORE_DELAY, ExpanderSync, refresh_tray_expander_labels};
use promptlens_core::quick::QuickLibrary;
use promptlens_core::trigger_expander::{
    HookKeyInput, PendingExpansionUndo, TriggerExpansionMatch, TriggerRollingBuffer,
    TriggerSnapshot, plan_direct_expansion_with_library,
};
use promptlens_core::variables::{Variables, mentions_clipboard_with_snippets};
use promptlens_platform::traits::{PastePolicy, is_trigger_app_blocked, resolve_paste_mode_with};
use promptlens_platform::windows::{
    SnapshotCapture, TranslatedKeyKind, WindowsKeyboardHook, WindowsPasteBack, backspace_released,
    capture_clipboard_snapshot, clipboard_sequence_number, copy_to_clipboard, paste_keys_released,
    pointer_press_epoch, read_clipboard_text, restore_clipboard_snapshot_if_unchanged,
    translate_raw_key_event,
};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

const MODIFIER_RELEASE_WAIT: Duration = Duration::from_millis(150);
/// Abaixo do menor atraso de repetição do Windows (250 ms): um toque normal termina antes disso.
const BACKSPACE_RELEASE_WAIT: Duration = Duration::from_millis(200);
const MODIFIER_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Pedido enviado ao loop GPUI quando um gatilho externo exige formulário ou confirmação.
#[derive(Clone)]
pub struct ExternalTriggerOverlay {
    pub prompt_id: String,
    pub target: WindowsPasteBack,
    pub backspace_count: usize,
}

#[derive(Clone)]
struct SharedExpanderState {
    paste_shortcut: String,
    paste_ctrl_shift_apps: Vec<String>,
    preserve_clipboard: bool,
    trigger_blocked_apps: Vec<String>,
    trigger_undo_backspace: bool,
    library: QuickLibrary,
    project_key: Option<String>,
    snapshot: TriggerSnapshot,
    live_vars: Variables,
}

impl SharedExpanderState {
    fn rebuild_snapshot(&mut self) {
        self.snapshot = TriggerSnapshot::from_library_with_folders(
            &self.library.folders,
            &self.library.prompts,
            self.project_key.as_deref(),
        );
    }

    fn match_buffer_for_target(
        &self,
        buffer: &TriggerRollingBuffer,
        target_exe: Option<&str>,
    ) -> Option<TriggerExpansionMatch> {
        // Bloqueio global de segurança (gerenciadores de senha + lista do usuário) sempre tem
        // precedência sobre qualquer filtro de pasta ou snippet.
        if is_trigger_app_blocked(target_exe, &self.trigger_blocked_apps) {
            return None;
        }
        self.snapshot.match_buffer(buffer, target_exe)
    }
}

struct ActiveHookWorker {
    hook: WindowsKeyboardHook,
    consumer: Option<std::thread::JoinHandle<()>>,
}

impl ActiveHookWorker {
    fn stop(mut self) {
        // Encerra o hook primeiro (fecha o canal `event_tx`), o que faz a thread consumidora sair.
        self.hook.stop();
        if let Some(handle) = self.consumer.take() {
            let _ = handle.join();
        }
    }
}

/// Controla o ciclo de vida do hook `WH_KEYBOARD_LL` e mantém o estado sincronizado com a UI.
pub struct SystemTriggerExpander {
    enabled: bool,
    paused: bool,
    shared: Arc<RwLock<SharedExpanderState>>,
    on_overlay: Arc<dyn Fn(ExternalTriggerOverlay) + Send + Sync + 'static>,
    active: Option<ActiveHookWorker>,
}

impl SystemTriggerExpander {
    #[expect(
        clippy::too_many_arguments,
        reason = "initializes system trigger expander from startup prefs, quick library, project scope, and overlay callback"
    )]
    pub fn new(
        enabled: bool,
        paste_shortcut: String,
        paste_ctrl_shift_apps: Vec<String>,
        preserve_clipboard: bool,
        trigger_blocked_apps: Vec<String>,
        trigger_undo_backspace: bool,
        library: QuickLibrary,
        project_key: Option<String>,
        live_vars: Variables,
        on_overlay: impl Fn(ExternalTriggerOverlay) + Send + Sync + 'static,
    ) -> Self {
        let snapshot = TriggerSnapshot::from_library_with_folders(
            &library.folders,
            &library.prompts,
            project_key.as_deref(),
        );
        let shared = Arc::new(RwLock::new(SharedExpanderState {
            paste_shortcut,
            paste_ctrl_shift_apps,
            preserve_clipboard,
            trigger_blocked_apps,
            trigger_undo_backspace,
            library,
            project_key,
            snapshot,
            live_vars,
        }));
        let mut expander = Self {
            enabled,
            paused: false,
            shared,
            on_overlay: Arc::new(on_overlay),
            active: None,
        };
        expander.reconcile_hook();
        expander
    }

    #[cfg(test)]
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[cfg(test)]
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn apply_sync(&mut self, msg: ExpanderSync) {
        let mut should_reconcile = false;
        match msg {
            ExpanderSync::Prefs {
                enabled,
                paste_shortcut,
                paste_ctrl_shift_apps,
                preserve_clipboard,
                trigger_blocked_apps,
                trigger_undo_backspace,
            } => {
                if let Ok(mut state) = self.shared.write() {
                    state.paste_shortcut = paste_shortcut;
                    state.paste_ctrl_shift_apps = paste_ctrl_shift_apps;
                    state.preserve_clipboard = preserve_clipboard;
                    state.trigger_blocked_apps = trigger_blocked_apps;
                    state.trigger_undo_backspace = trigger_undo_backspace;
                }
                if self.enabled != enabled {
                    self.enabled = enabled;
                    if !enabled {
                        self.paused = false;
                    }
                    should_reconcile = true;
                }
            }
            ExpanderSync::QuickLibrary(library) => {
                if let Ok(mut state) = self.shared.write() {
                    state.library = library;
                    state.rebuild_snapshot();
                }
            }
            ExpanderSync::ProjectScope { project_key } => {
                if let Ok(mut state) = self.shared.write()
                    && state.project_key != project_key
                {
                    state.project_key = project_key;
                    state.rebuild_snapshot();
                }
            }
            ExpanderSync::LiveVars(live_vars) => {
                if let Ok(mut state) = self.shared.write() {
                    state.live_vars = live_vars;
                }
            }
        }
        if should_reconcile {
            self.reconcile_hook();
        }
    }

    pub fn toggle_pause(&mut self) {
        if !self.enabled {
            return;
        }
        self.paused = !self.paused;
        self.reconcile_hook();
    }

    pub fn stop(&mut self) {
        if let Some(worker) = self.active.take() {
            worker.stop();
        }
    }

    fn reconcile_hook(&mut self) {
        let want_active = self.enabled && !self.paused;
        if want_active && self.active.is_none() {
            match WindowsKeyboardHook::start() {
                Ok((hook, rx)) => {
                    let shared = self.shared.clone();
                    let on_overlay = self.on_overlay.clone();
                    let consumer = std::thread::Builder::new()
                        .name("promptlens-trigger-expander".into())
                        .spawn(move || {
                            run_consumer_loop(rx, shared, on_overlay);
                        })
                        .ok();
                    self.active = Some(ActiveHookWorker { hook, consumer });
                }
                Err(error) => {
                    eprintln!("PromptLens: keyboard hook failed to start: {error}");
                }
            }
        } else if !want_active {
            self.stop();
        }
        refresh_tray_expander_labels(self.enabled, self.paused);
    }
}

impl Drop for SystemTriggerExpander {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_consumer_loop(
    rx: std::sync::mpsc::Receiver<promptlens_platform::windows::RawKeyboardEvent>,
    shared: Arc<RwLock<SharedExpanderState>>,
    on_overlay: Arc<dyn Fn(ExternalTriggerOverlay) + Send + Sync + 'static>,
) {
    let mut buffer = TriggerRollingBuffer::default();
    let mut pending_undo: Option<PendingExpansionUndo> = None;
    let mut cached_exe: Option<(isize, Option<String>)> = None;
    while let Ok(raw_event) = rx.recv() {
        let Some(translated) = translate_raw_key_event(raw_event) else {
            // Foco no próprio PromptLens ou janela inválida: limpa o buffer, o cache de alvo e qualquer undo pendente.
            buffer.clear();
            pending_undo = None;
            cached_exe = None;
            continue;
        };

        let window_id = translated.target.previous().0 as isize;
        let now = Instant::now();
        if pending_undo
            .as_ref()
            .is_some_and(|undo| undo.window_id != window_id)
        {
            pending_undo = None;
        }
        let pushed_char = match translated.kind {
            TranslatedKeyKind::Text(text) => {
                pending_undo = None;
                let mut any = false;
                for ch in text.chars() {
                    buffer.push(window_id, HookKeyInput::Char(ch), now);
                    any = true;
                }
                any
            }
            TranslatedKeyKind::Backspace => {
                if let Some(undo) = pending_undo.take() {
                    let undo_enabled = shared
                        .read()
                        .ok()
                        .is_some_and(|state| state.trigger_undo_backspace);
                    if undo_enabled && undo.is_valid_default(window_id, pointer_press_epoch(), now)
                    {
                        buffer.clear();
                        if !translated.target.is_target_elevated() {
                            let target_exe = translated.target.target_executable_name();
                            let settings = shared.read().ok().map(|state| {
                                let blocked = is_trigger_app_blocked(
                                    target_exe.as_deref(),
                                    &state.trigger_blocked_apps,
                                );
                                (
                                    PastePolicy::from_pref(&state.paste_shortcut),
                                    state.paste_ctrl_shift_apps.clone(),
                                    state.preserve_clipboard,
                                    blocked,
                                )
                            });
                            if let Some((
                                paste_policy,
                                paste_ctrl_shift_apps,
                                preserve_clipboard,
                                blocked,
                            )) = settings
                                && !blocked
                            {
                                // Backspace segurado apaga repetidamente no app: não é um pedido de undo.
                                if !wait_for_backspace_release() {
                                    continue;
                                }
                                wait_briefly_for_modifiers();
                                execute_expansion_undo(
                                    translated.target,
                                    target_exe.as_deref(),
                                    &undo,
                                    paste_policy,
                                    &paste_ctrl_shift_apps,
                                    preserve_clipboard,
                                );
                            }
                        }
                        continue;
                    }
                }
                buffer.push(window_id, HookKeyInput::Backspace, now);
                false
            }
            TranslatedKeyKind::Clear => {
                pending_undo = None;
                buffer.push(window_id, HookKeyInput::Clear, now);
                false
            }
            TranslatedKeyKind::Ignore => {
                buffer.push(window_id, HookKeyInput::Ignore, now);
                false
            }
        };
        if !pushed_char {
            continue;
        }

        // Resolve e faz cache do nome do executável por HWND em foco para evitar consultas Win32
        // repetidas a cada tecla digitada.
        let target_exe: Option<String> = match &cached_exe {
            Some((cached_hwnd, exe)) if *cached_hwnd == window_id => exe.clone(),
            _ => {
                let exe = translated.target.target_executable_name();
                cached_exe = Some((window_id, exe.clone()));
                exe
            }
        };

        let matched_state = {
            let Ok(state) = shared.read() else {
                continue;
            };
            state
                .match_buffer_for_target(&buffer, target_exe.as_deref())
                .map(|matched| {
                    (
                        matched,
                        PastePolicy::from_pref(&state.paste_shortcut),
                        state.paste_ctrl_shift_apps.clone(),
                        state.preserve_clipboard,
                        state.live_vars.clone(),
                        state.library.clone(),
                    )
                })
        };
        let Some((
            matched,
            paste_policy,
            paste_ctrl_shift_apps,
            preserve_clipboard,
            live_vars,
            library,
        )) = matched_state
        else {
            continue;
        };

        // Limpa o buffer imediatamente ao casar o gatilho.
        buffer.clear();

        // Verifica UIPI antes de qualquer injeção.
        if translated.target.is_target_elevated() {
            continue;
        }

        wait_briefly_for_modifiers();

        if matched.requires_overlay {
            if translated.target.validate_target().is_ok() && translated.target.is_foreground() {
                on_overlay(ExternalTriggerOverlay {
                    prompt_id: matched.prompt.id,
                    target: translated.target,
                    backspace_count: matched.backspace_count,
                });
            }
        } else {
            pending_undo = execute_direct_expansion(
                translated.target,
                target_exe.as_deref(),
                &matched,
                &library,
                paste_policy,
                &paste_ctrl_shift_apps,
                preserve_clipboard,
                live_vars,
            );
        }
    }
}

fn wait_for_backspace_release() -> bool {
    let deadline = Instant::now() + BACKSPACE_RELEASE_WAIT;
    while !backspace_released() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(MODIFIER_POLL_INTERVAL);
    }
    true
}

fn wait_briefly_for_modifiers() {
    let deadline = Instant::now() + MODIFIER_RELEASE_WAIT;
    while !paste_keys_released() && Instant::now() < deadline {
        std::thread::sleep(MODIFIER_POLL_INTERVAL);
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "executes direct trigger expansion with target context, library prompts, paste policy, and live variables"
)]
fn execute_direct_expansion(
    target: WindowsPasteBack,
    target_exe: Option<&str>,
    matched: &TriggerExpansionMatch,
    library: &QuickLibrary,
    paste_policy: PastePolicy,
    paste_ctrl_shift_apps: &[String],
    preserve_clipboard: bool,
    mut live_vars: Variables,
) -> Option<PendingExpansionUndo> {
    if target.validate_target().is_err() || target.is_target_elevated() || !target.is_foreground() {
        return None;
    }
    let pointer_epoch = pointer_press_epoch();

    let snapshot = if preserve_clipboard {
        match capture_clipboard_snapshot() {
            SnapshotCapture::Captured(snap) if !snap.is_empty() => Some(snap),
            _ => None,
        }
    } else {
        None
    };

    let lookup = |wanted: &str| -> Option<&str> {
        let wanted = wanted.trim();
        library
            .prompts
            .iter()
            .find(|p| {
                p.title.eq_ignore_ascii_case(wanted)
                    || p.trigger
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case(wanted))
                    || p.id.eq_ignore_ascii_case(wanted)
            })
            .map(|p| p.text.as_str())
    };
    if mentions_clipboard_with_snippets(&matched.prompt.text, &lookup) {
        live_vars.clipboard = read_clipboard_text();
    }

    let plan = plan_direct_expansion_with_library(matched, library, &live_vars);

    if copy_to_clipboard(0, &plan.text).is_err() {
        return None;
    }
    let expected_sequence = clipboard_sequence_number();

    if target.erase_typed_chars(plan.backspace_count).is_err() {
        if let Some(snap) = snapshot {
            let _ = restore_clipboard_snapshot_if_unchanged(0, &snap, expected_sequence);
        }
        return None;
    }

    let mode = resolve_paste_mode_with(paste_policy, paste_ctrl_shift_apps, || {
        target_exe.map(str::to_string)
    });
    let pasted = target
        .paste_clipboard_with_rewind(mode, plan.cursor_rewind)
        .is_ok();

    if let Some(snap) = snapshot {
        std::thread::sleep(CLIPBOARD_RESTORE_DELAY);
        let _ = restore_clipboard_snapshot_if_unchanged(0, &snap, expected_sequence);
    }

    if pasted {
        PendingExpansionUndo::from_plan(
            target.previous().0 as isize,
            pointer_epoch?,
            &plan,
            Instant::now(),
        )
    } else {
        None
    }
}

fn execute_expansion_undo(
    target: WindowsPasteBack,
    target_exe: Option<&str>,
    undo: &PendingExpansionUndo,
    paste_policy: PastePolicy,
    paste_ctrl_shift_apps: &[String],
    preserve_clipboard: bool,
) {
    if target.validate_target().is_err() || target.is_target_elevated() || !target.is_foreground() {
        return;
    }

    let snapshot = if preserve_clipboard {
        match capture_clipboard_snapshot() {
            SnapshotCapture::Captured(snap) if !snap.is_empty() => Some(snap),
            _ => None,
        }
    } else {
        None
    };

    if copy_to_clipboard(0, undo.original_text()).is_err() {
        return;
    }
    let expected_sequence = clipboard_sequence_number();

    // Um clique durante a preparação também pode ter movido o cursor: não apaga nada.
    if !undo.cursor_untouched(pointer_press_epoch()) {
        if let Some(snap) = snapshot {
            let _ = restore_clipboard_snapshot_if_unchanged(0, &snap, expected_sequence);
        }
        return;
    }

    if target
        .erase_forward_chars(undo.forward_delete_count())
        .is_err()
    {
        if let Some(snap) = snapshot {
            let _ = restore_clipboard_snapshot_if_unchanged(0, &snap, expected_sequence);
        }
        return;
    }

    if target
        .erase_typed_chars(undo.backward_delete_count())
        .is_err()
    {
        if let Some(snap) = snapshot {
            let _ = restore_clipboard_snapshot_if_unchanged(0, &snap, expected_sequence);
        }
        return;
    }

    let mode = resolve_paste_mode_with(paste_policy, paste_ctrl_shift_apps, || {
        target_exe.map(str::to_string)
    });
    let _ = target.paste_clipboard_with(mode);

    if let Some(snap) = snapshot {
        std::thread::sleep(CLIPBOARD_RESTORE_DELAY);
        let _ = restore_clipboard_snapshot_if_unchanged(0, &snap, expected_sequence);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::quick::{AppFilter, QuickFolder, QuickPrompt, QuickScope};

    #[test]
    fn disabled_expander_stays_unhooked_and_ignores_pause_toggle() {
        let mut expander = SystemTriggerExpander::new(
            false,
            "auto".into(),
            Vec::new(),
            true,
            Vec::new(),
            true,
            QuickLibrary::default(),
            None,
            Variables::default(),
            |_| {},
        );
        assert!(!expander.is_enabled());
        assert!(!expander.is_paused());
        assert!(expander.active.is_none());
        assert!(expander.shared.read().unwrap().trigger_undo_backspace);

        expander.apply_sync(ExpanderSync::Prefs {
            enabled: false,
            paste_shortcut: "auto".into(),
            paste_ctrl_shift_apps: Vec::new(),
            preserve_clipboard: true,
            trigger_blocked_apps: Vec::new(),
            trigger_undo_backspace: false,
        });
        assert!(!expander.shared.read().unwrap().trigger_undo_backspace);

        // Pausar quando desativado não altera estado nem instala hook.
        expander.toggle_pause();
        assert!(!expander.is_paused());
        assert!(expander.active.is_none());

        // Sincronizar pastas + prompts e escopo de projeto reconstrói o snapshot em memória.
        let mut folder = QuickFolder::new("f-term", "Terminal", 1);
        folder.app_filter = AppFilter::new(vec!["windowsterminal.exe".into()], Vec::new());

        let mut prompt = QuickPrompt::new("p1", "Saudação", "Olá {{workspace}}", 1);
        prompt.folder_id = Some("f-term".into());
        prompt.trigger = Some(";ola".into());
        prompt.scope = QuickScope::Project("proj-a".into());

        let mut blocked_snippet = QuickPrompt::new("p2", "Password", "should never expand", 1);
        blocked_snippet.trigger = Some(";pw".into());
        blocked_snippet.app_filter = AppFilter::new(vec!["1password.exe".into()], Vec::new());

        expander.apply_sync(ExpanderSync::QuickLibrary(QuickLibrary {
            folders: vec![folder],
            prompts: vec![prompt, blocked_snippet],
        }));
        // `;pw` está presente no escopo global, mas `;ola` só no projeto `proj-a`.
        let mut buf = TriggerRollingBuffer::default();
        let now = Instant::now();
        for ch in ";ola".chars() {
            buf.push(1, HookKeyInput::Char(ch), now);
        }
        assert!(
            expander
                .shared
                .read()
                .unwrap()
                .match_buffer_for_target(&buf, Some("windowsterminal.exe"))
                .is_none()
        );

        expander.apply_sync(ExpanderSync::ProjectScope {
            project_key: Some("proj-a".into()),
        });
        assert!(
            expander
                .shared
                .read()
                .unwrap()
                .match_buffer_for_target(&buf, Some("windowsterminal.exe"))
                .is_some()
        );
        assert!(
            expander
                .shared
                .read()
                .unwrap()
                .match_buffer_for_target(&buf, Some("chrome.exe"))
                .is_none()
        );

        // Global security blocklist (`BUILTIN_TRIGGER_BLOCKED_APPS`) always beats allowlists.
        let mut pw_buf = TriggerRollingBuffer::default();
        for ch in ";pw".chars() {
            pw_buf.push(2, HookKeyInput::Char(ch), now);
        }
        assert!(
            expander
                .shared
                .read()
                .unwrap()
                .match_buffer_for_target(&pw_buf, Some("1password.exe"))
                .is_none()
        );
    }
}
