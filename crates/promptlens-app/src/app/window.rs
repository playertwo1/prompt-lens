use super::*;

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
pub(super) fn finalize_paste_outcome(
    outcome: Result<(), PasteFailureReason>,
    window_mode: Mode,
    previous: WindowsPasteBack,
) -> bool {
    finalize_paste_outcome_with_notifier(outcome, window_mode, previous, Lang::PtBr, |_, _| {})
}

pub(super) fn finalize_paste_outcome_with_notifier(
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

pub(super) fn handle_clipboard_restore_failure_with_notifier(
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
                cursor_rewind,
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
                                        .paste_clipboard_with_rewind(mode, cursor_rewind)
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

pub(super) static IDLE_PRUNE_GEN: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

pub(super) fn schedule_idle_context_prune(cx: &mut gpui::AsyncApp) {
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
    ui.field_frame()
        .child(crate::widgets::reveal_input(state))
        .child(Input::new(state).appearance(false).bordered(false))
}

/// Campo de texto com o nome lido pelo leitor de tela (o rótulo visível, já que o texto de apoio
/// costuma ser só um exemplo) e destaque de erro quando `invalid` é verdadeiro.
pub fn framed_input_state(
    ui: &Ui,
    label: impl Into<SharedString>,
    state: &Entity<InputState>,
    invalid: bool,
) -> impl IntoElement {
    ui.field_frame_state(invalid)
        .child(crate::widgets::reveal_input(state))
        .child(
            Input::new(state)
                .appearance(false)
                .bordered(false)
                .aria_label(label),
        )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VisibleInlineEdit {
    Rule,
    Struct,
    EvalCase,
    Quick,
    Folder,
    CustomStyle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct InlineEditPresence {
    pub(super) rule: bool,
    pub(super) structure: bool,
    pub(super) eval_case: bool,
    pub(super) quick: bool,
    pub(super) folder: bool,
    pub(super) custom_style: bool,
}

pub(super) fn visible_inline_edit(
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
            RulesTab::Structures if open.eval_case => Some(VisibleInlineEdit::EvalCase),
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
        Tab::Settings if open.custom_style => Some(VisibleInlineEdit::CustomStyle),
        _ => None,
    }
}

pub(super) fn is_editing_draft_visible(
    editing_draft: bool,
    mode: Mode,
    tab: Tab,
    has_visible_result: bool,
    comparing: bool,
) -> bool {
    is_draft_editing_active(editing_draft, mode, tab, has_visible_result)
        && !(mode == Mode::Workbench && comparing)
}

pub(super) fn dirty_inline_confirm_id(
    visible_edit: Option<VisibleInlineEdit>,
    is_dirty: bool,
) -> Option<&'static str> {
    if !is_dirty {
        return None;
    }
    match visible_edit? {
        VisibleInlineEdit::Rule => Some("discard-rule-edit"),
        VisibleInlineEdit::Struct => Some("discard-struct-edit"),
        VisibleInlineEdit::EvalCase => Some("discard-eval-case-edit"),
        VisibleInlineEdit::Quick => Some("discard-quick-edit"),
        VisibleInlineEdit::Folder => Some("discard-folder-edit"),
        VisibleInlineEdit::CustomStyle => Some("discard-custom-style-edit"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EscapeAction {
    CloseQuickForm,
    ClosePop,
    CloseDraft,
    StopEditingDraft,
    CloseInlineEdit,
    CancelEnhance,
    DismissClarify,
    CancelAbCompare,
    DismissAbCompare,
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
pub(super) fn escape_action(
    quick_form_open: bool,
    pop_open: bool,
    draft_open: bool,
    editing_draft: bool,
    inline_edit_open: bool,
    busy: bool,
    clarify_open: bool,
    ab_busy: bool,
    ab_open: bool,
    comparing: bool,
    has_visible_result: bool,
    mode: Mode,
    tab: Tab,
) -> EscapeAction {
    let improve_surface_active = mode != Mode::Workbench || tab == Tab::Improve;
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
    } else if improve_surface_active && busy {
        EscapeAction::CancelEnhance
    } else if improve_surface_active && clarify_open {
        EscapeAction::DismissClarify
    } else if improve_surface_active && ab_busy {
        EscapeAction::CancelAbCompare
    } else if improve_surface_active && ab_open {
        EscapeAction::DismissAbCompare
    } else if improve_surface_active && comparing && has_visible_result {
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
pub(super) fn can_auto_collapse_mini(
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

pub(super) fn should_capture_popover_enter(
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
