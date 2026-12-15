use crate::i18n::{L, Lang};
use crate::state::{AppState, Enhanced, Mode, PasteFailureReason, Phase, QuickSel, Tab};
use crate::theme::{FLOATING_MAX_HEIGHT, FLOATING_SIZE};
use promptlens_core::attachments::SavedAttachment;
use promptlens_core::context::Level;
use promptlens_platform::traits::HotkeyError;
use promptlens_platform::windows::{SnapshotCapture, WindowsPasteBack};
use std::collections::HashSet;
use std::sync::Arc;

use super::platform::{
    ClipboardBackup, begin_paste_in_flight, clipboard_restore_snapshot,
    prepare_paste_clipboard_with, restore_clipboard_with,
};
use super::popover_keys::reconcile_stream_follow;
use super::window::{
    EscapeAction, can_auto_collapse_mini, escape_action, finalize_paste_outcome,
    finalize_paste_outcome_with_notifier, handle_clipboard_restore_failure_with_notifier,
    should_capture_popover_enter,
};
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
        undo: Vec::new(),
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
        undo: Vec::new(),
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
        undo: Vec::new(),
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
        undo: Vec::new(),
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
    let src = concat!(
        include_str!("confirm_lock.rs"),
        "\n",
        include_str!("window.rs")
    );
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
        initial: quick_initial,
    };
    assert!(!quick.is_dirty("Review", "Review {{file}}"));
    assert!(quick.is_dirty("Review PR", "Review {{file}}"));
    assert!(quick.is_dirty("Review", "Review {{file}} carefully"));
    quick.folder_id = None;
    assert!(quick.is_dirty("Review", "Review {{file}}"));
    quick.folder_id = Some("f1".into());
    quick.slot = Some(2);
    assert!(quick.is_dirty("Review", "Review {{file}}"));
    quick.slot = Some(1);
    quick.icon = "⚡".into();
    assert!(quick.is_dirty("Review", "Review {{file}}"));
    quick.icon = "★".into();
    quick.color = "green".into();
    assert!(quick.is_dirty("Review", "Review {{file}}"));
    quick.color = "blue".into();
    quick.project_only = true;
    assert!(quick.is_dirty("Review", "Review {{file}}"));
    quick.project_only = false;
    quick.confirm_2_clicks = true;
    assert!(quick.is_dirty("Review", "Review {{file}}"));
    quick.confirm_2_clicks = false;
    quick.send = true;
    assert!(quick.is_dirty("Review", "Review {{file}}"));
    quick.send = false;
    assert!(!quick.is_dirty("Review", "Review {{file}}"));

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
    // Visible in Floating and Workbench/Improve.
    assert!(is_draft_editing_active(true, Mode::Floating, Tab::Settings));
    assert!(is_draft_editing_active(true, Mode::Workbench, Tab::Improve));
    assert!(!is_draft_editing_active(
        false,
        Mode::Workbench,
        Tab::Improve
    ));

    // Hidden on all non-Improve Workbench tabs and in Mini mode.
    for tab in [
        Tab::Quick,
        Tab::Models,
        Tab::Rules,
        Tab::History,
        Tab::Settings,
    ] {
        assert!(
            !is_draft_editing_active(true, Mode::Workbench, tab),
            "draft editor must not be active on {tab:?}"
        );
        let scope = resolve_focus_scope(
            false,
            false,
            false,
            false,
            is_draft_editing_active(true, Mode::Workbench, tab),
            false,
        );
        assert_eq!(scope, FocusScope::Main);
        let esc = escape_action(
            false,
            false,
            false,
            is_draft_editing_active(true, Mode::Workbench, tab),
            false,
            false,
            false,
            false,
            Mode::Workbench,
        );
        assert_eq!(esc, EscapeAction::None);
    }

    assert!(!is_draft_editing_active(true, Mode::Mini, Tab::Improve));
    let mini_scope = resolve_focus_scope(
        false,
        false,
        false,
        false,
        is_draft_editing_active(true, Mode::Mini, Tab::Improve),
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
    let src = include_str!("focus_mode.rs");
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
