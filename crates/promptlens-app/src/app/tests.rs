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

    // As perguntas antes de Melhorar precisam caber na janela compacta.
    s.clarify.questions =
        promptlens_core::clarify::clarify_questions("adiciona um botão", false, "pt-BR");
    assert!(!s.clarify.questions.is_empty());
    assert_eq!(floating_height(&s, 3), FLOATING_MAX_HEIGHT);
    s.clarify.questions.clear();

    s.phase = Phase::Calling;
    assert_eq!(floating_height(&s, 3), FLOATING_MAX_HEIGHT);
}

#[test]
fn clarify_only_asks_where_the_card_is_drawn() {
    use crate::state::ClarifyState;
    assert!(ClarifyState::card_visible(Mode::Mini, Tab::Improve));
    assert!(ClarifyState::card_visible(Mode::Floating, Tab::Improve));
    assert!(ClarifyState::card_visible(Mode::Workbench, Tab::Improve));
    assert!(!ClarifyState::card_visible(Mode::Workbench, Tab::History));
}

#[test]
fn account_model_picker_cache_reuses_rc_and_invalidates_on_limit_or_revision() {
    use crate::views::models::{
        ModelPickerCache, cached_ranked_models_with_limit_in, model_matches_id,
    };
    use promptlens_core::providers::ModelInfo;

    let models = vec![
        ModelInfo {
            id: "alpha".into(),
            name: "Alpha".into(),
        },
        ModelInfo {
            id: "beta:latest".into(),
            name: "Beta".into(),
        },
        ModelInfo {
            id: "gamma".into(),
            name: "Gamma".into(),
        },
    ];
    let cache = ModelPickerCache::default();
    let first = cached_ranked_models_with_limit_in(&cache, 1, &models, "", "alpha", "", 2);
    let second = cached_ranked_models_with_limit_in(&cache, 1, &models, "", "alpha", "", 2);
    assert!(std::rc::Rc::ptr_eq(&first, &second));
    assert_eq!(first.visible.len(), 2);
    assert_eq!(first.remaining_count, 1);

    let expanded = cached_ranked_models_with_limit_in(&cache, 1, &models, "", "alpha", "", 3);
    assert!(!std::rc::Rc::ptr_eq(&first, &expanded));
    assert_eq!(expanded.visible.len(), 3);

    let zero = cached_ranked_models_with_limit_in(&cache, 1, &models, "", "alpha", "", 0);
    assert!(zero.visible.is_empty());
    assert_eq!(zero.matched_count, 3);
    assert_eq!(zero.remaining_count, 3);

    let rev2 = cached_ranked_models_with_limit_in(&cache, 2, &models, "", "alpha", "", 2);
    assert!(!std::rc::Rc::ptr_eq(&first, &rev2));

    assert!(model_matches_id("alpha", "alpha"));
    assert!(model_matches_id("models/alpha", "alpha"));
    assert!(model_matches_id("beta", "beta:latest"));
    assert!(!model_matches_id("gamma", "beta:latest"));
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

    let pt_off = tray_labels_for(Lang::PtBr, false, false);
    let pt_active = tray_labels_for(Lang::PtBr, true, false);
    let pt_paused = tray_labels_for(Lang::PtBr, true, true);
    assert!(!pt_off.expander_enabled);
    assert!(pt_active.expander_enabled);
    assert!(pt_paused.expander_enabled);
    assert_ne!(pt_active.toggle_expander, pt_paused.toggle_expander);
    assert_ne!(pt_active.toggle_expander, pt_off.toggle_expander);

    let en_active = tray_labels_for(Lang::En, true, false);
    let en_paused = tray_labels_for(Lang::En, true, true);
    assert_ne!(en_active.toggle_expander, en_paused.toggle_expander);
    assert_ne!(pt_active.toggle_expander, en_active.toggle_expander);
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
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Mini,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Workbench,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Mini,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Workbench,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Workbench,
            Tab::Rules,
        ),
        EscapeAction::CloseInlineEdit
    );
}

#[test]
fn escape_cancels_then_dismisses_ab_compare_with_overlay_precedence() {
    // Open popover dismisses before cancelling or closing A/B compare.
    assert_eq!(
        escape_action(
            false,
            true,
            false,
            false,
            false,
            false,
            false,
            true,
            true,
            false,
            false,
            Mode::Workbench,
            Tab::Improve,
        ),
        EscapeAction::ClosePop
    );
    // First Escape while A/B streams run cancels both slots without closing the panel.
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
            true,
            false,
            true,
            Mode::Workbench,
            Tab::Improve,
        ),
        EscapeAction::CancelAbCompare
    );
    // Second Escape once A/B is idle dismisses the A/B comparison panel.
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
            true,
            false,
            true,
            Mode::Workbench,
            Tab::Improve,
        ),
        EscapeAction::DismissAbCompare
    );
}

#[test]
fn visible_inline_edit_scopes_to_active_mode_tab_and_rules_subtab() {
    let all_open = InlineEditPresence {
        rule: true,
        structure: true,
        eval_case: true,
        quick: true,
        folder: true,
        custom_style: true,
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
                eval_case: true,
                quick: true,
                folder: true,
                custom_style: true,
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
                eval_case: true,
                quick: true,
                folder: true,
                custom_style: true,
                ..InlineEditPresence::default()
            },
        ),
        Some(VisibleInlineEdit::EvalCase)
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
                custom_style: true,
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
                eval_case: true,
                custom_style: true,
                ..InlineEditPresence::default()
            },
        ),
        None
    );

    // Workbench Settings tab exposes custom_style_edit only.
    for rules_tab in [RulesTab::Rules, RulesTab::Structures] {
        assert_eq!(
            visible_inline_edit(Mode::Workbench, Tab::Settings, rules_tab, all_open),
            Some(VisibleInlineEdit::CustomStyle)
        );
        assert_eq!(
            visible_inline_edit(
                Mode::Workbench,
                Tab::Settings,
                rules_tab,
                InlineEditPresence {
                    rule: true,
                    structure: true,
                    eval_case: true,
                    quick: true,
                    folder: true,
                    custom_style: false,
                },
            ),
            None
        );
    }

    // Other Workbench tabs never expose inline editors.
    for tab in [Tab::Improve, Tab::Models, Tab::History] {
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
        eval_case: true,
        quick: true,
        folder: true,
        custom_style: true,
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
                false,
                false,
                false,
                mode,
                Tab::Rules,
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
                false,
                false,
                false,
                mode,
                Tab::Rules,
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
            false,
            false,
            false,
            true,
            Mode::Mini,
            Tab::Improve,
        ),
        EscapeAction::CloseWindow
    );

    // Non-Improve Workbench tabs without visible editors ignore hidden inline editors,
    // hidden draft, and hidden Improve-tab work.
    for tab in [
        Tab::Quick,
        Tab::Models,
        Tab::Rules,
        Tab::History,
        Tab::Settings,
    ] {
        let visible_edit = visible_inline_edit(
            Mode::Workbench,
            tab,
            RulesTab::Rules,
            InlineEditPresence::default(),
        );
        let visible_draft = is_editing_draft_visible(true, Mode::Workbench, tab, true, false);
        assert_eq!(dirty_inline_confirm_id(visible_edit, true), None);
        for (busy, ab_busy, ab_open, comparing) in [
            (true, false, false, false),
            (false, true, false, false),
            (false, false, true, false),
            (false, false, false, true),
            (false, false, false, false),
        ] {
            assert_eq!(
                escape_action(
                    false,
                    false,
                    false,
                    visible_draft,
                    visible_edit.is_some(),
                    busy,
                    false,
                    ab_busy,
                    ab_open,
                    comparing,
                    true,
                    Mode::Workbench,
                    tab,
                ),
                EscapeAction::None
            );
        }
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
            false,
            false,
            false,
            Mode::Workbench,
            Tab::Rules,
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
            false,
            false,
            false,
            true,
            Mode::Workbench,
            Tab::Improve,
        ),
        EscapeAction::StopEditingDraft
    );
}

#[test]
fn dirty_confirm_ids_cover_every_visible_inline_editor() {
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
        dirty_inline_confirm_id(Some(VisibleInlineEdit::EvalCase), true),
        Some("discard-eval-case-edit")
    );
    assert_eq!(
        dirty_inline_confirm_id(Some(VisibleInlineEdit::EvalCase), false),
        None
    );
    assert_eq!(
        dirty_inline_confirm_id(Some(VisibleInlineEdit::Quick), true),
        Some("discard-quick-edit")
    );
    assert_eq!(
        dirty_inline_confirm_id(Some(VisibleInlineEdit::Folder), true),
        Some("discard-folder-edit")
    );
    assert_eq!(
        dirty_inline_confirm_id(Some(VisibleInlineEdit::CustomStyle), true),
        Some("discard-custom-style-edit")
    );
    assert_eq!(
        dirty_inline_confirm_id(Some(VisibleInlineEdit::CustomStyle), false),
        None
    );
    assert_eq!(dirty_inline_confirm_id(None, true), None);
}

#[test]
fn focus_scope_ignores_hidden_editing_draft() {
    let hidden_on_quick = is_editing_draft_visible(true, Mode::Workbench, Tab::Quick, true, false);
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
            false,
            false,
            false,
            true,
            true,
            Mode::Floating,
            Tab::Improve,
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
            false,
            false,
            false,
            true,
            Mode::Floating,
            Tab::Improve,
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
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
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
            false,
            true,
            true,
            Mode::Workbench,
            Tab::Improve,
        ),
        EscapeAction::ExitCompare
    );
}

#[test]
fn escape_dismisses_clarify_before_closing_floating_or_idle_workbench() {
    assert_eq!(
        escape_action(
            false,
            false,
            false,
            false,
            false,
            false,
            true,
            false,
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
        ),
        EscapeAction::DismissClarify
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
            false,
            false,
            false,
            false,
            Mode::Workbench,
            Tab::Improve,
        ),
        EscapeAction::DismissClarify
    );
    // Non-Improve Workbench tab does not dismiss hidden clarify panel.
    assert_eq!(
        escape_action(
            false,
            false,
            false,
            false,
            false,
            false,
            true,
            false,
            false,
            false,
            false,
            Mode::Workbench,
            Tab::Settings,
        ),
        EscapeAction::None
    );
    // Open popover still takes precedence over clarify.
    assert_eq!(
        escape_action(
            false,
            true,
            false,
            false,
            false,
            false,
            true,
            false,
            false,
            false,
            false,
            Mode::Floating,
            Tab::Improve,
        ),
        EscapeAction::ClosePop
    );
}

#[test]
fn floating_height_expands_for_active_clarify_questions_up_to_cap() {
    let mut s = AppState::new();
    let baseline = floating_height(&s, 3);
    s.clarify
        .questions
        .push(promptlens_core::clarify::ClarifyQuestion {
            kind: promptlens_core::clarify::ClarifyKind::Target,
            prompt: "Which file?".into(),
        });
    let with_one = floating_height(&s, 3);
    assert!(with_one > baseline);
    assert!(with_one <= FLOATING_MAX_HEIGHT);
    assert_eq!(with_one, FLOATING_MAX_HEIGHT);
}

#[test]
fn fresh_reader_error_localizes_in_en_and_pt_without_portuguese_leaks() {
    use crate::engine::FreshReaderError;
    use crate::i18n::{L, Lang};

    let en = L(Lang::En);
    let pt = L(Lang::PtBr);

    for err in [
        FreshReaderError::NoProvider,
        FreshReaderError::Cancelled,
        FreshReaderError::EmptyResponse,
        FreshReaderError::Unexpected,
        FreshReaderError::Provider(String::new()),
    ] {
        let en_msg = en.fresh_reader_error(&err);
        let pt_msg = pt.fresh_reader_error(&err);
        assert!(!en_msg.is_empty());
        assert!(!pt_msg.is_empty());
        assert_ne!(en_msg, pt_msg, "EN and PT should differ for {err:?}");
        assert!(
            !en_msg.contains("Nenhum")
                && !en_msg.contains("Cancelado")
                && !en_msg.contains("Resposta vazia")
                && !en_msg.contains("leitor novo"),
            "Portuguese leaked into EN message: {en_msg}"
        );
    }
    assert_eq!(
        en.fresh_reader_error(&FreshReaderError::Provider("HTTP 429".into())),
        "HTTP 429"
    );
}

#[test]
fn fresh_reader_clear_cancels_stored_token() {
    use promptlens_core::context::CancellationToken;

    let token = CancellationToken::new();
    let mut fr = crate::state::FreshReaderUiState {
        busy: true,
        output: None,
        error: None,
        for_text: "prompt".into(),
        generation: 1,
        cancel: Some(token.clone()),
    };
    assert!(!token.is_cancelled());
    fr.clear();
    assert!(token.is_cancelled());
    assert!(!fr.busy);
    assert!(!fr.has_content());
    assert_eq!(fr.generation, 2);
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
        trigger: ":rev".into(),
        text: "Review {{file}}".into(),
        include_apps: "code.exe".into(),
        exclude_apps: String::new(),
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
        history_open: false,
        selected_revision: None,
        initial: quick_initial,
    };
    assert!(!quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));
    assert!(quick.is_dirty("Review PR", ":rev", "Review {{file}}", "code.exe", ""));
    assert!(quick.is_dirty("Review", ":review", "Review {{file}}", "code.exe", ""));
    assert!(quick.is_dirty(
        "Review",
        ":rev",
        "Review {{file}} carefully",
        "code.exe",
        ""
    ));
    assert!(quick.is_dirty(
        "Review",
        ":rev",
        "Review {{file}}",
        "code.exe, windowsterminal.exe",
        ""
    ));
    assert!(quick.is_dirty(
        "Review",
        ":rev",
        "Review {{file}}",
        "code.exe",
        "chrome.exe"
    ));
    quick.folder_id = None;
    assert!(quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));
    quick.folder_id = Some("f1".into());
    quick.slot = Some(2);
    assert!(quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));
    quick.slot = Some(1);
    quick.icon = "⚡".into();
    assert!(quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));
    quick.icon = "★".into();
    quick.color = "green".into();
    assert!(quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));
    quick.color = "blue".into();
    quick.project_only = true;
    assert!(quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));
    quick.project_only = false;
    quick.confirm_2_clicks = true;
    assert!(quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));
    quick.confirm_2_clicks = false;
    quick.send = true;
    assert!(quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));
    quick.send = false;
    assert!(!quick.is_dirty("Review", ":rev", "Review {{file}}", "code.exe", ""));

    assert!(should_dismiss_inline_trigger_on_escape(false, false, true));
    assert!(!should_dismiss_inline_trigger_on_escape(true, false, true));
    assert!(!should_dismiss_inline_trigger_on_escape(false, true, true));
    assert!(!should_dismiss_inline_trigger_on_escape(
        false, false, false
    ));

    let mut trigger_state = InlineTriggerState {
        kind: InlineTriggerKind::QuickPrompt,
        token: Some(":rev".into()),
        range: Some(6..10),
        selected: 1,
        dismissed: None,
        ..InlineTriggerState::default()
    };
    trigger_state.dismiss("Check :rev before merge".into(), 10);
    assert_eq!(trigger_state.token, None);
    assert_eq!(trigger_state.range, None);
    assert_eq!(trigger_state.selected, 0);
    assert!(trigger_state.is_dismissed("Check :rev before merge", 10));
    assert!(
        !trigger_state.is_dismissed("Check :rev before merge", 11),
        "moving the caret should re-enable inline trigger matching"
    );
    assert!(
        !trigger_state.is_dismissed("Check :review before merge", 10),
        "editing the draft should re-enable inline trigger matching"
    );

    let folder_initial = FolderEditSnapshot {
        name: "Daily".into(),
        include_apps: String::new(),
        exclude_apps: "chrome.exe".into(),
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
        filter_error: None,
        initial: folder_initial,
    };
    assert!(!folder.is_dirty("Daily", "", "chrome.exe"));
    assert!(folder.is_dirty("Daily Ops", "", "chrome.exe"));
    assert!(folder.is_dirty("Daily", "code.exe", "chrome.exe"));
    assert!(folder.is_dirty("Daily", "", "chrome.exe, msedge.exe"));
    folder.icon = "★".into();
    assert!(folder.is_dirty("Daily", "", "chrome.exe"));
    folder.icon = "▣".into();
    folder.color = "amber".into();
    assert!(folder.is_dirty("Daily", "", "chrome.exe"));
    folder.color = String::new();
    folder.project_only = true;
    assert!(folder.is_dirty("Daily", "", "chrome.exe"));
    folder.project_only = false;
    assert!(!folder.is_dirty("Daily", "", "chrome.exe"));
}

#[test]
fn custom_style_and_eval_case_edit_dirty_checks() {
    use promptlens_core::storage::CustomStyleColor;

    let mut style = CustomStyleEdit {
        id: Some("cs1".into()),
        color: CustomStyleColor::Amber,
        name_error: None,
        instructions_error: None,
        initial_name: "Concise".into(),
        initial_instructions: "Keep answers brief".into(),
        initial_color: CustomStyleColor::Amber,
    };
    assert!(!style.is_dirty("Concise", "Keep answers brief"));
    assert!(style.is_dirty("Concise v2", "Keep answers brief"));
    assert!(style.is_dirty("Concise", "Keep answers very brief"));
    style.color = CustomStyleColor::Emerald;
    assert!(style.is_dirty("Concise", "Keep answers brief"));
    style.color = CustomStyleColor::Amber;
    assert!(!style.is_dirty("Concise", "Keep answers brief"));

    let mut eval_case = EvalCaseEdit {
        id: Some("ec1".into()),
        name: "Case 1".into(),
        enabled: true,
        out_must_be_json: false,
        request_error: None,
        regex_error: None,
        max_chars_error: None,
        out_regex_error: None,
        out_max_chars_error: None,
        out_max_latency_error: None,
        initial: EvalCaseEditSnapshot {
            request: "Fix login bug".into(),
            must_keep: "OAuth, token".into(),
            forbidden: "TODO".into(),
            lead_cmd: "/fix".into(),
            language: "en".into(),
            max_chars: "1200".into(),
            out_contains: "steps".into(),
            out_forbidden: "TBD".into(),
            out_sections: "Plan".into(),
            out_max_chars: "800".into(),
            out_max_latency: "2500".into(),
            out_must_be_json: false,
        },
    };
    assert!(!eval_case.is_dirty(
        "Fix login bug",
        "OAuth, token",
        "TODO",
        "/fix",
        "en",
        "1200",
        "steps",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
    assert!(eval_case.is_dirty(
        "Fix signup bug",
        "OAuth, token",
        "TODO",
        "/fix",
        "en",
        "1200",
        "steps",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
    assert!(eval_case.is_dirty(
        "Fix login bug",
        "OAuth",
        "TODO",
        "/fix",
        "en",
        "1200",
        "steps",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
    assert!(eval_case.is_dirty(
        "Fix login bug",
        "OAuth, token",
        "FIXME",
        "/fix",
        "en",
        "1200",
        "steps",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
    assert!(eval_case.is_dirty(
        "Fix login bug",
        "OAuth, token",
        "TODO",
        "/debug",
        "en",
        "1200",
        "steps",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
    assert!(eval_case.is_dirty(
        "Fix login bug",
        "OAuth, token",
        "TODO",
        "/fix",
        "pt-BR",
        "1200",
        "steps",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
    assert!(eval_case.is_dirty(
        "Fix login bug",
        "OAuth, token",
        "TODO",
        "/fix",
        "en",
        "800",
        "steps",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
    assert!(eval_case.is_dirty(
        "Fix login bug",
        "OAuth, token",
        "TODO",
        "/fix",
        "en",
        "1200",
        "other",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
    eval_case.out_must_be_json = true;
    assert!(eval_case.is_dirty(
        "Fix login bug",
        "OAuth, token",
        "TODO",
        "/fix",
        "en",
        "1200",
        "steps",
        "TBD",
        "Plan",
        "800",
        "2500",
    ));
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
        let esc = escape_action(
            false,
            false,
            false,
            active,
            false,
            false,
            false,
            false,
            false,
            true,
            false,
            mode,
            Tab::Improve,
        );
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
            false,
            false,
            false,
            Mode::Workbench,
            tab,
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
    assert!(
        set_mode_fn.contains(
            "if previous == Mode::Mini {\n                self.reenter_mini(window, cx);"
        ),
        "set_mode must preserve the current monitor when re-entering Mode::Mini"
    );
}

#[test]
fn state_loaded_reapplies_mini_dock_geometry_on_window_monitor() {
    let src = include_str!("types.rs");
    let start = src
        .find("StateEvent::Loaded => {")
        .expect("missing StateEvent::Loaded arm");
    let rest = &src[start..];
    let end = rest
        .find("StateEvent::EnhanceStarted =>")
        .expect("StateEvent::Loaded delimiter not found");
    let loaded_arm = &rest[..end];
    assert!(
        loaded_arm.contains("this.reconcile_mini_collapse(window, cx);"),
        "StateEvent::Loaded must keep reconciling mini collapse timers"
    );
    assert!(
        loaded_arm.contains("if this.st.read(cx).mode == Mode::Mini")
            && loaded_arm.contains("this.apply_mini_window_geometry(window, cx);"),
        "StateEvent::Loaded must reapply saved mini dock geometry when in Mode::Mini"
    );
}

#[test]
fn mini_dock_updates_preserve_window_monitor() {
    let src = include_str!("mini_mode.rs");
    for (fn_sig, next_sig) in [
        ("pub fn mini_expand(", "pub(super) fn mini_collapse("),
        ("pub(super) fn mini_collapse(", "pub fn on_mini_hover("),
        ("pub fn set_mini_anchor(", "pub fn set_mini_auto_hide("),
    ] {
        let start = src
            .find(fn_sig)
            .unwrap_or_else(|| panic!("missing {fn_sig}"));
        let rest = &src[start..];
        let end = rest
            .find(next_sig)
            .unwrap_or_else(|| panic!("missing delimiter {next_sig}"));
        let body = &rest[..end];
        assert!(
            body.contains("self.apply_mini_window_geometry(window, cx);"),
            "{fn_sig} must preserve the docked monitor via apply_mini_window_geometry"
        );
        assert!(
            !body.contains("self.apply_mode_geometry("),
            "{fn_sig} must not jump monitors via apply_mode_geometry"
        );
    }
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
    assert!(disk_draft_for_snapshot(true, false, &snap).is_none());
    assert!(disk_draft_for_snapshot(false, true, &snap).is_none());
    assert!(disk_draft_for_snapshot(true, true, &snap).is_none());
    let saved = disk_draft_for_snapshot(false, false, &snap).expect("unsaved draft persisted");
    assert_eq!(saved.composer, "improve parser error handling");

    let empty_snap = SessionSnapshot {
        composer: "   ".into(),
        ..snap
    };
    assert!(disk_draft_for_snapshot(false, false, &empty_snap).is_none());
    assert!(disk_draft_for_snapshot(false, true, &empty_snap).is_none());

    let src = include_str!("composer.rs");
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
    let src = include_str!("composer.rs");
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

#[test]
fn cached_diff_retains_alternating_ab_pairs_and_bounds_capacity_to_four() {
    let cache: DiffCache = RefCell::new(VecDeque::with_capacity(DIFF_CACHE_CAPACITY));
    let base = "Original prompt text for comparison";
    let slot_a = "Enhanced prompt text from model A";
    let slot_b = "Enhanced prompt text from model B";

    // Alternating slot A and slot B hits must reuse the exact same Rc<DiffResult> pointers.
    let a1 = cached_diff_in(&cache, base, slot_a);
    let b1 = cached_diff_in(&cache, base, slot_b);
    let a2 = cached_diff_in(&cache, base, slot_a);
    let b2 = cached_diff_in(&cache, base, slot_b);
    assert!(Rc::ptr_eq(&a1, &a2));
    assert!(Rc::ptr_eq(&b1, &b2));
    assert_eq!(cache.borrow().len(), 2);

    // Filling to 4 entries keeps all 4 resident.
    let c1 = cached_diff_in(&cache, base, "Variant C");
    let d1 = cached_diff_in(&cache, base, "Variant D");
    assert_eq!(cache.borrow().len(), DIFF_CACHE_CAPACITY);
    assert!(Rc::ptr_eq(&a1, &cached_diff_in(&cache, base, slot_a)));
    assert!(Rc::ptr_eq(&b1, &cached_diff_in(&cache, base, slot_b)));

    // Adding a 5th entry evicts the least-recently-used entry ("Variant C"), keeping A, B, D, E.
    let e1 = cached_diff_in(&cache, base, "Variant E");
    assert_eq!(cache.borrow().len(), DIFF_CACHE_CAPACITY);
    assert!(Rc::ptr_eq(&a1, &cached_diff_in(&cache, base, slot_a)));
    assert!(Rc::ptr_eq(&b1, &cached_diff_in(&cache, base, slot_b)));
    assert!(Rc::ptr_eq(&d1, &cached_diff_in(&cache, base, "Variant D")));
    assert!(Rc::ptr_eq(&e1, &cached_diff_in(&cache, base, "Variant E")));
    assert!(!Rc::ptr_eq(&c1, &cached_diff_in(&cache, base, "Variant C")));
}

#[test]
fn cached_line_diff_reuses_rc_matches_uncached_and_evicts_lru_entries() {
    let cache: LineDiffCache = RefCell::new(VecDeque::with_capacity(LINE_DIFF_CACHE_CAPACITY));
    let calls = Cell::new(0usize);
    let compute = |before: &str, after: &str| {
        calls.set(calls.get() + 1);
        line_diff(before, after)
    };

    let before = "line 1\nline 2\nline 3";
    let after_a = "line 1\nline 2 updated\nline 3";
    let after_b = "line 1\nline 2\nline 3\nline 4";

    // First lookup computes once and matches uncached line_diff byte for byte.
    let a1 = cached_line_diff_with(&cache, before, after_a, compute);
    assert_eq!(calls.get(), 1);
    assert_eq!(*a1, line_diff(before, after_a));

    // Repeated lookup with identical inputs reuses the exact Rc without recomputing.
    let a2 = cached_line_diff_with(&cache, before, after_a, compute);
    assert!(Rc::ptr_eq(&a1, &a2));
    assert_eq!(calls.get(), 1);

    // Changing either input misses the cache and computes immediately.
    let b1 = cached_line_diff_with(&cache, before, after_b, compute);
    assert_eq!(calls.get(), 2);
    assert!(!Rc::ptr_eq(&a1, &b1));
    assert_eq!(*b1, line_diff(before, after_b));

    let before_changed = cached_line_diff_with(&cache, "other\nline 2", after_a, compute);
    assert_eq!(calls.get(), 3);
    assert!(!Rc::ptr_eq(&a1, &before_changed));

    // Fill cache to capacity (8 entries) while keeping A hot via LRU touch.
    for i in 0..(LINE_DIFF_CACHE_CAPACITY - 3) {
        let variant = format!("variant {i}");
        let _ = cached_line_diff_with(&cache, before, &variant, compute);
    }
    assert_eq!(cache.borrow().len(), LINE_DIFF_CACHE_CAPACITY);
    let calls_before_touch = calls.get();

    // Touching A promotes it to most-recently-used without recomputation.
    assert!(Rc::ptr_eq(
        &a1,
        &cached_line_diff_with(&cache, before, after_a, compute)
    ));
    assert_eq!(calls.get(), calls_before_touch);

    // Inserting one more entry evicts the least-recently-used entry (after_b), while A stays resident.
    let overflow = cached_line_diff_with(&cache, before, "overflow variant", compute);
    assert_eq!(cache.borrow().len(), LINE_DIFF_CACHE_CAPACITY);
    assert_eq!(calls.get(), calls_before_touch + 1);
    assert!(Rc::ptr_eq(
        &a1,
        &cached_line_diff_with(&cache, before, after_a, compute)
    ));
    assert!(Rc::ptr_eq(
        &overflow,
        &cached_line_diff_with(&cache, before, "overflow variant", compute)
    ));
    assert_eq!(calls.get(), calls_before_touch + 1);

    // Looking up evicted after_b recomputes and returns a fresh Rc.
    let b2 = cached_line_diff_with(&cache, before, after_b, compute);
    assert!(!Rc::ptr_eq(&b1, &b2));
    assert_eq!(calls.get(), calls_before_touch + 2);
}

#[test]
fn inline_triggers_are_gated_in_mini_mode_and_when_overlays_are_open() {
    // Collapsed Mini Mode never allows invisible inline trigger matching or confirmation.
    assert!(!inline_triggers_allowed(Mode::Mini, true, false, false));
    assert!(!inline_triggers_allowed(Mode::Mini, true, true, false));
    assert!(!inline_triggers_allowed(Mode::Mini, true, false, true));

    // Expanded Mini Mode renders the inline trigger popover (#151), so triggers are allowed
    // only while no popover (e.g. Pop::Attachments) or dynamic form is open.
    assert!(inline_triggers_allowed(Mode::Mini, false, false, false));
    assert!(!inline_triggers_allowed(Mode::Mini, false, true, false));
    assert!(!inline_triggers_allowed(Mode::Mini, false, false, true));

    // Floating and Workbench allow inline triggers only when no popover or form is open.
    assert!(inline_triggers_allowed(Mode::Floating, false, false, false));
    assert!(inline_triggers_allowed(
        Mode::Workbench,
        false,
        false,
        false
    ));
    assert!(!inline_triggers_allowed(Mode::Floating, false, true, false));
    assert!(!inline_triggers_allowed(Mode::Floating, false, false, true));
    assert!(!inline_triggers_allowed(
        Mode::Workbench,
        false,
        true,
        false
    ));
    assert!(!inline_triggers_allowed(
        Mode::Workbench,
        false,
        false,
        true
    ));
}

#[test]
fn copy_packed_context_writes_clipboard_directly_and_copy_buttons_use_secondary_styling() {
    let confirm_lock_src = include_str!("confirm_lock.rs");
    let start = confirm_lock_src
        .find("pub fn copy_packed_context(")
        .expect("copy_packed_context definition");
    let rest = &confirm_lock_src[start..];
    let end = rest
        .find("pub fn copy_delivery(")
        .expect("copy_delivery delimiter");
    let body = &rest[..end];
    assert!(
        body.contains("cx.write_to_clipboard(ClipboardItem::new_string(xml))"),
        "copy_packed_context should write XML directly to the clipboard"
    );
    assert!(
        !body.contains("self.copy_text("),
        "copy_packed_context must not invoke copy_text (which triggers a duplicate ui.copied toast)"
    );
    assert_eq!(
        body.matches("notify_user(").count(),
        1,
        "copy_packed_context must invoke notify_user exactly once"
    );

    let ctx_preview_src = include_str!("../views/shared/context_preview.rs");
    let floating_start = ctx_preview_src
        .find(".id(\"ctx-strip-copy-btn\")")
        .expect("ctx-strip-copy-btn");
    let floating_block = &ctx_preview_src[floating_start..floating_start + 500];
    assert!(floating_block.contains("p.border_control()"));
    assert!(floating_block.contains("p.surface()"));
    assert!(!floating_block.contains("p.primary()"));
    assert!(!floating_block.contains("p.on_primary()"));

    let improve_src = include_str!("../views/improve.rs");
    let wb_start = improve_src
        .find(".id(\"workbench-copy-context-btn\")")
        .expect("workbench-copy-context-btn");
    let wb_block = &improve_src[wb_start..wb_start + 500];
    assert!(wb_block.contains("p.border_control()"));
    assert!(wb_block.contains("p.surface()"));
    assert!(!wb_block.contains("p.primary()"));
    assert!(!wb_block.contains("p.on_primary()"));
}

#[test]
fn invalidate_inline_editors_clears_matching_ids_and_preserves_other_or_new_drafts() {
    use promptlens_core::storage::CustomStyleColor;

    // RuleEdit
    let mut rule_edit = Some(RuleEdit {
        id: Some("r1".into()),
        project_only: false,
        error: None,
        initial_text: "Always explain".into(),
        initial_project_only: false,
    });
    assert!(!invalidate_rule_edit(&mut rule_edit, "r2"));
    assert!(rule_edit.is_some());
    assert!(invalidate_rule_edit(&mut rule_edit, "r1"));
    assert!(rule_edit.is_none());
    assert!(!invalidate_rule_edit(&mut rule_edit, "r1"));

    let mut new_rule = Some(RuleEdit {
        id: None,
        project_only: false,
        error: None,
        initial_text: String::new(),
        initial_project_only: false,
    });
    assert!(!invalidate_rule_edit(&mut new_rule, "r1"));
    assert!(new_rule.is_some());

    // StructEdit
    let mut struct_edit = Some(StructEdit {
        id: Some("s1".into()),
        label_error: None,
        sections_error: None,
        initial_label: "Spec".into(),
        initial_sections: "Context\nPlan".into(),
    });
    assert!(!invalidate_struct_edit(&mut struct_edit, "s2"));
    assert!(struct_edit.is_some());
    assert!(invalidate_struct_edit(&mut struct_edit, "s1"));
    assert!(struct_edit.is_none());

    let mut new_struct = Some(StructEdit {
        id: None,
        label_error: None,
        sections_error: None,
        initial_label: String::new(),
        initial_sections: String::new(),
    });
    assert!(!invalidate_struct_edit(&mut new_struct, "s1"));
    assert!(new_struct.is_some());

    // EvalCaseEdit
    let eval_snapshot = EvalCaseEditSnapshot {
        request: "Fix login bug".into(),
        must_keep: "OAuth".into(),
        forbidden: "TODO".into(),
        lead_cmd: "/fix".into(),
        language: "en".into(),
        max_chars: "1200".into(),
        out_contains: String::new(),
        out_forbidden: String::new(),
        out_sections: String::new(),
        out_max_chars: String::new(),
        out_max_latency: String::new(),
        out_must_be_json: false,
    };
    let mut eval_edit = Some(EvalCaseEdit {
        id: Some("ec1".into()),
        name: "Case 1".into(),
        enabled: true,
        out_must_be_json: false,
        request_error: None,
        regex_error: None,
        max_chars_error: None,
        out_regex_error: None,
        out_max_chars_error: None,
        out_max_latency_error: None,
        initial: eval_snapshot.clone(),
    });
    assert!(!invalidate_eval_case_edit(&mut eval_edit, "ec2"));
    assert!(eval_edit.is_some());
    assert!(invalidate_eval_case_edit(&mut eval_edit, "ec1"));
    assert!(eval_edit.is_none());

    let mut new_eval = Some(EvalCaseEdit {
        id: None,
        name: String::new(),
        enabled: true,
        out_must_be_json: false,
        request_error: None,
        regex_error: None,
        max_chars_error: None,
        out_regex_error: None,
        out_max_chars_error: None,
        out_max_latency_error: None,
        initial: eval_snapshot,
    });
    assert!(!invalidate_eval_case_edit(&mut new_eval, "ec1"));
    assert!(new_eval.is_some());

    // QuickEdit
    let quick_snapshot = QuickEditSnapshot {
        title: "Review".into(),
        trigger: ":rev".into(),
        text: "Review {{file}}".into(),
        include_apps: String::new(),
        exclude_apps: String::new(),
        folder_id: Some("f1".into()),
        slot: Some(1),
        icon: "★".into(),
        color: "blue".into(),
        project_only: false,
        confirm_2_clicks: false,
        send: false,
    };
    let mut quick_edit = Some(QuickEdit {
        id: Some("q1".into()),
        folder_id: quick_snapshot.folder_id.clone(),
        slot: quick_snapshot.slot,
        icon: quick_snapshot.icon.clone(),
        color: quick_snapshot.color.clone(),
        project_only: quick_snapshot.project_only,
        confirm_2_clicks: quick_snapshot.confirm_2_clicks,
        send: quick_snapshot.send,
        error: None,
        trigger_error: None,
        history_open: false,
        selected_revision: None,
        initial: quick_snapshot.clone(),
    });
    assert!(!invalidate_quick_edit(&mut quick_edit, "q2"));
    assert!(quick_edit.is_some());
    assert!(invalidate_quick_edit(&mut quick_edit, "q1"));
    assert!(quick_edit.is_none());

    let mut new_quick = Some(QuickEdit {
        id: None,
        folder_id: None,
        slot: None,
        icon: String::new(),
        color: String::new(),
        project_only: false,
        confirm_2_clicks: false,
        send: false,
        error: None,
        trigger_error: None,
        history_open: false,
        selected_revision: None,
        initial: quick_snapshot,
    });
    assert!(!invalidate_quick_edit(&mut new_quick, "q1"));
    assert!(new_quick.is_some());

    // FolderEdit
    let folder_snapshot = FolderEditSnapshot {
        name: "Daily".into(),
        include_apps: String::new(),
        exclude_apps: String::new(),
        icon: "▣".into(),
        color: String::new(),
        project_only: false,
    };
    let mut folder_edit = Some(FolderEdit {
        id: Some("f1".into()),
        icon: folder_snapshot.icon.clone(),
        color: folder_snapshot.color.clone(),
        project_only: folder_snapshot.project_only,
        error: None,
        filter_error: None,
        initial: folder_snapshot.clone(),
    });
    let mut no_quick_edit: Option<QuickEdit> = None;
    assert!(!invalidate_folder_edit(
        &mut folder_edit,
        &mut no_quick_edit,
        "f2"
    ));
    assert!(folder_edit.is_some());
    assert!(invalidate_folder_edit(
        &mut folder_edit,
        &mut no_quick_edit,
        "f1"
    ));
    assert!(folder_edit.is_none());

    let mut new_folder = Some(FolderEdit {
        id: None,
        icon: String::new(),
        color: String::new(),
        project_only: false,
        error: None,
        filter_error: None,
        initial: folder_snapshot,
    });
    assert!(!invalidate_folder_edit(
        &mut new_folder,
        &mut no_quick_edit,
        "f1"
    ));
    assert!(new_folder.is_some());

    // CustomStyleEdit
    let mut style_edit = Some(CustomStyleEdit {
        id: Some("cs1".into()),
        color: CustomStyleColor::Amber,
        name_error: None,
        instructions_error: None,
        initial_name: "Concise".into(),
        initial_instructions: "Keep answers brief".into(),
        initial_color: CustomStyleColor::Amber,
    });
    assert!(!invalidate_custom_style_edit(&mut style_edit, "cs2"));
    assert!(style_edit.is_some());
    assert!(invalidate_custom_style_edit(&mut style_edit, "cs1"));
    assert!(style_edit.is_none());

    let mut new_style = Some(CustomStyleEdit {
        id: None,
        color: CustomStyleColor::Amber,
        name_error: None,
        instructions_error: None,
        initial_name: String::new(),
        initial_instructions: String::new(),
        initial_color: CustomStyleColor::Amber,
    });
    assert!(!invalidate_custom_style_edit(&mut new_style, "cs1"));
    assert!(new_style.is_some());
}

#[test]
fn invalidate_folder_edit_clears_matching_quick_edit_folder_id_without_closing_editor() {
    let make_quick =
        |id: Option<&str>, folder_id: Option<&str>, initial_folder_id: Option<&str>| {
            let initial = QuickEditSnapshot {
                title: "Review".into(),
                trigger: ":rev".into(),
                text: "Review {{file}}".into(),
                include_apps: String::new(),
                exclude_apps: String::new(),
                folder_id: initial_folder_id.map(str::to_string),
                slot: None,
                icon: "★".into(),
                color: "blue".into(),
                project_only: false,
                confirm_2_clicks: false,
                send: false,
            };
            QuickEdit {
                id: id.map(str::to_string),
                folder_id: folder_id.map(str::to_string),
                slot: initial.slot,
                icon: initial.icon.clone(),
                color: initial.color.clone(),
                project_only: initial.project_only,
                confirm_2_clicks: initial.confirm_2_clicks,
                send: initial.send,
                error: None,
                trigger_error: None,
                history_open: false,
                selected_revision: None,
                initial,
            }
        };

    // Deleting an unrelated folder leaves quick_edit.folder_id untouched.
    let mut folder_edit: Option<FolderEdit> = None;
    let mut quick_edit = Some(make_quick(Some("q1"), Some("f1"), Some("f1")));
    assert!(!invalidate_folder_edit(
        &mut folder_edit,
        &mut quick_edit,
        "f2"
    ));
    assert_eq!(
        quick_edit.as_ref().and_then(|e| e.folder_id.as_deref()),
        Some("f1")
    );

    // Deleting the referenced folder clears both folder_id and initial.folder_id while keeping
    // the Quick Prompt editor open and clean.
    assert!(invalidate_folder_edit(
        &mut folder_edit,
        &mut quick_edit,
        "f1"
    ));
    let edit = quick_edit
        .as_ref()
        .expect("quick_edit should remain open when its folder is deleted");
    assert_eq!(edit.folder_id, None);
    assert_eq!(edit.initial.folder_id, None);
    assert!(!edit.is_dirty("Review", ":rev", "Review {{file}}", "", ""));

    // Deleting the folder referenced by a new Quick Prompt draft (id: None) also clears folder_id.
    let mut new_quick = Some(make_quick(None, Some("f1"), Some("f1")));
    assert!(invalidate_folder_edit(
        &mut folder_edit,
        &mut new_quick,
        "f1"
    ));
    let draft = new_quick
        .as_ref()
        .expect("new quick draft should stay open");
    assert_eq!(draft.id, None);
    assert_eq!(draft.folder_id, None);
    assert_eq!(draft.initial.folder_id, None);

    // When the user had reassigned the prompt from f2 to f1 and then deletes f1, folder_id resets
    // to None while initial.folder_id remains f2 so unsaved-changes detection stays accurate.
    let mut reassigned = Some(make_quick(Some("q2"), Some("f1"), Some("f2")));
    assert!(invalidate_folder_edit(
        &mut folder_edit,
        &mut reassigned,
        "f1"
    ));
    let reassigned_ref = reassigned.as_ref().expect("quick_edit should stay open");
    assert_eq!(reassigned_ref.folder_id, None);
    assert_eq!(reassigned_ref.initial.folder_id.as_deref(), Some("f2"));
    assert!(reassigned_ref.is_dirty("Review", ":rev", "Review {{file}}", "", ""));

    // Deleting f1 while both folder_edit(f1) and quick_edit(folder=f1) are open clears both.
    let mut open_folder = Some(FolderEdit {
        id: Some("f1".into()),
        icon: "▣".into(),
        color: String::new(),
        project_only: false,
        error: None,
        filter_error: None,
        initial: FolderEditSnapshot {
            name: "Daily".into(),
            include_apps: String::new(),
            exclude_apps: String::new(),
            icon: "▣".into(),
            color: String::new(),
            project_only: false,
        },
    });
    let mut linked_quick = Some(make_quick(Some("q3"), Some("f1"), Some("f1")));
    assert!(invalidate_folder_edit(
        &mut open_folder,
        &mut linked_quick,
        "f1"
    ));
    assert!(open_folder.is_none());
    assert_eq!(
        linked_quick.as_ref().and_then(|e| e.folder_id.as_deref()),
        None
    );
}

#[test]
fn persistent_entity_deletes_use_confirm_buttons_and_centralized_helpers() {
    let settings_src = include_str!("../views/settings.rs");
    assert!(settings_src.contains("this.is_armed(&del_key)"));
    assert!(settings_src.contains("this.delete_custom_style_confirmed(&id_for_delete, cx)"));
    assert!(!settings_src.contains("s.delete_custom_style("));

    let rules_src = include_str!("../views/rules.rs");
    assert!(rules_src.contains("this.is_armed(&format!(\"eval-case-del:{id_delete}\"))"));
    assert!(rules_src.contains("this.delete_rule_confirmed(&id_delete, cx)"));
    assert!(rules_src.contains("this.delete_structure_confirmed(&id_delete, cx)"));
    assert!(rules_src.contains("this.delete_eval_case_confirmed(&id_delete, cx)"));
    assert!(!rules_src.contains("s.delete_rule("));
    assert!(!rules_src.contains("s.delete_structure("));
    assert!(!rules_src.contains("s.delete_eval_case("));

    let quick_src = include_str!("../views/quick.rs");
    assert!(quick_src.contains("this.delete_quick_prompt_confirmed(&del_id, cx)"));
    assert!(quick_src.contains("this.delete_quick_folder_confirmed(&id_del, cx)"));
    assert!(!quick_src.contains("s.delete_quick_prompt("));
    assert!(!quick_src.contains("s.delete_quick_folder("));

    let agent_src = include_str!("../views/agent.rs");
    assert!(agent_src.contains("this.remove_mcp_server_confirmed(&server_id, cx)"));
    assert!(agent_src.contains("s.toggle_workspace_mcp_server(&id, cx)"));
    assert!(agent_src.contains("ui.agent_mcp_reload_no_project_tip"));
    assert!(!agent_src.contains("s.remove_mcp_server("));
}

#[test]
fn local_stdio_mcp_connect_requires_explicit_confirmation() {
    let agent_src = include_str!("../views/agent.rs");
    assert!(agent_src.contains("this.connect_local_mcp_server_confirmed(&connect_id, cx)"));
    assert!(agent_src.contains("ui.agent_mcp_confirm_launch"));
    assert!(agent_src.contains("ui.agent_mcp_stdio_confirm_tip"));
}

fn make_ctx_entry(
    id: &str,
    kind: &str,
    label: &str,
    note: Option<&str>,
    content: &str,
) -> crate::state::CtxEntry {
    crate::state::CtxEntry {
        id: id.to_string(),
        kind: kind.to_string(),
        label: label.to_string(),
        note: note.map(str::to_string),
        content: content.to_string(),
        chars: content.len(),
        tokens: promptlens_core::tokens::count_tokens_default(content),
        pinned: false,
        masked: false,
        secrets_masked: 0,
        masked_secrets: Vec::new(),
    }
}

#[test]
fn packed_context_preview_cache_reuses_snapshot_and_invalidates_on_context_mutations() {
    let cache: PackedPreviewCache = RefCell::new(None);
    let mut s = AppState::new();
    s.context = vec![
        make_ctx_entry(
            "file:src/main.rs",
            "file",
            "src/main.rs",
            None,
            "let key = \"[REDACTED_API_KEY]\";\nfn main() {}",
        ),
        make_ctx_entry(
            "git:diff",
            "git",
            "git diff",
            Some("trimmed"),
            "+let x = 1;",
        ),
    ];

    let mut builds = 0usize;
    let build = |state: &AppState, counter: &mut usize| {
        *counter += 1;
        let xml = state.packed_context_preview();
        let preview = parse_code_preview(&xml);
        let encoding = state.token_encoding();
        let tokens = promptlens_core::tokens::count_tokens(&xml, encoding);
        let token_tree =
            promptlens_core::context::build_token_tree(&state.active_context_items(), encoding, 0);
        CachedPackedContextPreview {
            xml,
            preview,
            tokens,
            token_tree,
        }
    };

    let first = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    let second = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 1);
    assert!(Rc::ptr_eq(&first, &second));
    assert_eq!(first.xml, s.packed_context_preview());
    assert_eq!(first.preview.total_lines, first.xml.lines().count());

    // Excluding an item invalidates the cache on the next render.
    s.excluded.insert("git:diff".into());
    let after_exclude = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 2);
    assert!(!Rc::ptr_eq(&first, &after_exclude));
    assert_eq!(after_exclude.xml, s.packed_context_preview());
    assert!(!after_exclude.xml.contains("git diff"));

    // Restoring excluded set (as SessionSnapshot restore does) invalidates again.
    s.excluded = HashSet::new();
    let after_restore = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 3);
    assert_eq!(after_restore.xml, s.packed_context_preview());
    assert!(after_restore.xml.contains("git diff"));

    // Mutating each serialized field invalidates the fingerprint.
    s.context[0].note = Some("pinned".into());
    let after_note = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 4);
    assert_eq!(after_note.xml, s.packed_context_preview());

    s.context[0].label = "src/lib.rs".into();
    let after_label = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 5);
    assert_eq!(after_label.xml, s.packed_context_preview());

    s.context[0].kind = "spec".into();
    let after_kind = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 6);
    assert_eq!(after_kind.xml, s.packed_context_preview());

    s.context[0].content.push_str("\n// updated");
    let after_content = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 7);
    assert_eq!(after_content.xml, s.packed_context_preview());

    s.context[0].id = "spec:src/lib.rs".into();
    let after_id = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 8);
    assert_eq!(after_id.xml, s.packed_context_preview());

    // Excluding all active items caches the empty XML snapshot cleanly.
    s.excluded.insert("spec:src/lib.rs".into());
    s.excluded.insert("git:diff".into());
    let empty_one = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    let empty_two = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 9);
    assert!(Rc::ptr_eq(&empty_one, &empty_two));
    assert!(empty_one.xml.is_empty());
    assert_eq!(empty_one.preview.total_lines, 0);
}

#[test]
fn packed_context_xml_reuses_warm_cache_and_falls_back_without_populating_cold_cache() {
    let cache: PackedPreviewCache = RefCell::new(None);
    let mut s = AppState::new();
    s.context = vec![make_ctx_entry(
        "file:a.rs",
        "file",
        "a.rs",
        None,
        "pub fn alpha() {}",
    )];

    // Cold cache falls back to AppState::packed_context_preview without populating parsed preview rows.
    let cold_xml = packed_context_xml_in(&cache, &s);
    assert_eq!(cold_xml, s.packed_context_preview());
    assert!(cache.borrow().is_none());

    // Warm cache returns the cached XML string when fingerprint matches.
    let warmed = cached_packed_context_preview_in(&cache, &s);
    let warm_xml = packed_context_xml_in(&cache, &s);
    assert_eq!(warm_xml, warmed.xml);

    // Mutating context invalidates warm XML reuse and falls back to exact current XML.
    s.context[0].content = "pub fn beta() {}".into();
    let stale_fallback = packed_context_xml_in(&cache, &s);
    assert_eq!(stale_fallback, s.packed_context_preview());
    assert!(stale_fallback.contains("beta"));
}

#[test]
fn packed_context_preview_cache_busts_on_format_and_line_number_toggles() {
    let cache: PackedPreviewCache = RefCell::new(None);
    let mut s = AppState::new();
    s.context = vec![make_ctx_entry(
        "file:src/main.rs",
        "file",
        "src/main.rs",
        Some("keyword match"),
        "fn main() {\n    let k = \"[REDACTED_API_KEY]\";\n}",
    )];

    let mut builds = 0usize;
    let build = |state: &AppState, counter: &mut usize| {
        *counter += 1;
        let xml = state.packed_context_preview();
        let preview = parse_code_preview(&xml);
        let encoding = state.token_encoding();
        let tokens = promptlens_core::tokens::count_tokens(&xml, encoding);
        let token_tree =
            promptlens_core::context::build_token_tree(&state.active_context_items(), encoding, 0);
        CachedPackedContextPreview {
            xml,
            preview,
            tokens,
            token_tree,
        }
    };

    // Default: unnumbered XML.
    let xml_plain = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 1);
    assert!(xml_plain.xml.starts_with("<project_context>"));
    assert!(!xml_plain.xml.contains("1: fn main()"));
    assert_eq!(packed_context_xml_in(&cache, &s), xml_plain.xml);

    // Enabling line numbers busts the cache and updates both preview and copied payload.
    s.context_export_line_numbers = true;
    let xml_numbered = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 2);
    assert!(!Rc::ptr_eq(&xml_plain, &xml_numbered));
    assert!(xml_numbered.xml.contains("1: fn main() {"));
    assert!(
        xml_numbered
            .xml
            .contains("2:     let k = \"[REDACTED_API_KEY]\";")
    );
    assert_eq!(packed_context_xml_in(&cache, &s), xml_numbered.xml);

    // Switching to Markdown busts the cache and emits fenced Markdown with line numbers.
    s.context_export_format = ContextFormat::Markdown;
    let md_numbered = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 3);
    assert!(!Rc::ptr_eq(&xml_numbered, &md_numbered));
    assert!(md_numbered.xml.starts_with("# Project Context"));
    assert!(
        md_numbered
            .xml
            .contains("## [file] src/main.rs (keyword match)")
    );
    assert!(md_numbered.xml.contains("```rust\n1: fn main() {"));
    assert_eq!(packed_context_xml_in(&cache, &s), md_numbered.xml);

    // Disabling line numbers in Markdown busts the cache again; warm lookup reuses snapshot.
    s.context_export_line_numbers = false;
    let md_plain = cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    let md_plain_again =
        cached_packed_context_preview_with(&cache, &s, |st| build(st, &mut builds));
    assert_eq!(builds, 4);
    assert!(Rc::ptr_eq(&md_plain, &md_plain_again));
    assert!(!md_plain.xml.contains("1: fn main()"));
    assert!(md_plain.xml.contains("```rust\nfn main() {"));
    assert_eq!(packed_context_xml_in(&cache, &s), md_plain.xml);
}

#[test]
fn item_code_preview_cache_reuses_rows_and_invalidates_on_id_or_content_change() {
    let cache: ItemPreviewCache = RefCell::new(None);
    let mut builds = 0usize;
    let build = |content: &str, counter: &mut usize| {
        *counter += 1;
        parse_code_preview(content)
    };

    let p1 = cached_item_code_preview_with(&cache, "file:a.rs", "let a = [REDACTED];", |c| {
        build(c, &mut builds)
    });
    let p2 = cached_item_code_preview_with(&cache, "file:a.rs", "let a = [REDACTED];", |c| {
        build(c, &mut builds)
    });
    assert_eq!(builds, 1);
    assert!(Rc::ptr_eq(&p1, &p2));

    let p3 =
        cached_item_code_preview_with(&cache, "file:a.rs", "let a = 2;", |c| build(c, &mut builds));
    assert_eq!(builds, 2);
    assert!(!Rc::ptr_eq(&p1, &p3));

    let p4 =
        cached_item_code_preview_with(&cache, "file:b.rs", "let a = 2;", |c| build(c, &mut builds));
    assert_eq!(builds, 3);
    assert!(!Rc::ptr_eq(&p3, &p4));
}

#[test]
fn packed_context_preview_cache_reduces_repeated_frame_work_at_level_max_budget() {
    let budget = Level::Max.budget();
    assert_eq!(budget, 11_250);

    let target_chars = budget * 4;
    let line = "pub fn handler(token: &str) { /* [REDACTED_API_KEY] <item> payload */ }\n";
    let mut content = String::with_capacity(target_chars + line.len());
    while content.len() < target_chars {
        content.push_str(line);
    }
    content.truncate(target_chars);

    let mut s = AppState::new();
    s.context = vec![make_ctx_entry(
        "file:src/large.rs",
        "file",
        "src/large.rs",
        None,
        &content,
    )];

    const FRAMES: usize = 60;
    let uncached_start = Instant::now();
    let mut uncached_lines = 0usize;
    for _ in 0..FRAMES {
        let xml = s.packed_context_preview();
        let parsed = parse_code_preview(&xml);
        uncached_lines = parsed.total_lines;
    }
    let uncached_elapsed = uncached_start.elapsed();

    let cache: PackedPreviewCache = RefCell::new(None);
    let mut builds = 0usize;
    let cached_start = Instant::now();
    let mut cached_lines = 0usize;
    for _ in 0..FRAMES {
        let snap = cached_packed_context_preview_with(&cache, &s, |state| {
            builds += 1;
            let xml = state.packed_context_preview();
            let preview = parse_code_preview(&xml);
            let encoding = state.token_encoding();
            let tokens = promptlens_core::tokens::count_tokens(&xml, encoding);
            let token_tree = promptlens_core::context::build_token_tree(
                &state.active_context_items(),
                encoding,
                0,
            );
            CachedPackedContextPreview {
                xml,
                preview,
                tokens,
                token_tree,
            }
        });
        cached_lines = snap.preview.total_lines;
    }
    let cached_elapsed = cached_start.elapsed();

    assert_eq!(builds, 1);
    assert_eq!(cached_lines, uncached_lines);
    assert!(
        cached_elapsed < uncached_elapsed,
        "expected cached 60-frame preview prep ({cached_elapsed:?}) to be faster than uncached ({uncached_elapsed:?})"
    );
    eprintln!(
        "Level::Max (45,000 chars) x {FRAMES} frames: uncached={uncached_elapsed:?}, cached={cached_elapsed:?} (builds={builds}, lines={cached_lines})"
    );
}

#[test]
fn provider_model_picker_cache_reduces_repeated_frame_work_for_500_models() {
    use crate::views::models::{ModelPickerCache, cached_ranked_models_in, filter_and_rank_models};
    use promptlens_core::providers::ModelInfo;

    let models: Vec<ModelInfo> = (0..500)
        .map(|i| ModelInfo {
            id: format!("provider/model-{i:03}"),
            name: format!("Provider Model {i:03}"),
        })
        .collect();

    const FRAMES: usize = 60;
    let uncached_start = Instant::now();
    let mut uncached_matched = 0usize;
    for _ in 0..FRAMES {
        let ranked = filter_and_rank_models(
            &models,
            "model-",
            "provider/model-420",
            "provider/model-010",
        );
        uncached_matched = ranked.matched_count;
    }
    let uncached_elapsed = uncached_start.elapsed();

    let cache: ModelPickerCache = RefCell::new(None);
    let rev = crate::state::next_models_revision();
    let cached_start = Instant::now();
    let mut cached_matched = 0usize;
    for _ in 0..FRAMES {
        let ranked = cached_ranked_models_in(
            &cache,
            rev,
            &models,
            "model-",
            "provider/model-420",
            "provider/model-010",
        );
        cached_matched = ranked.matched_count;
    }
    let cached_elapsed = cached_start.elapsed();

    assert_eq!(cached_matched, uncached_matched);
    assert!(
        cached_elapsed < uncached_elapsed,
        "expected cached 60-frame model ranking ({cached_elapsed:?}) to be faster than uncached ({uncached_elapsed:?})"
    );
    eprintln!(
        "ModelPicker (500 models) x {FRAMES} frames: uncached={uncached_elapsed:?}, cached={cached_elapsed:?}"
    );
}

#[test]
fn edit_quick_prefill_body_initializes_clean_snapshot_and_tracks_edits() {
    let prefill = "Review the diff and list any edge cases.".to_string();
    let mut init = crate::views::quick::build_quick_edit_state(None, None, Some(prefill.clone()));
    assert!(init.title.is_empty());
    assert!(init.trigger.is_empty());
    assert_eq!(init.text, prefill);
    assert!(init.include_apps.is_empty());
    assert!(init.exclude_apps.is_empty());
    assert_eq!(init.edit.id, None);
    assert_eq!(init.edit.folder_id, None);
    assert_eq!(init.edit.initial.text, prefill);
    assert!(
        !init.edit.is_dirty(
            &init.title,
            &init.trigger,
            &init.text,
            &init.include_apps,
            &init.exclude_apps,
        ),
        "untouched prefilled quick prompt should start clean so Cancel closes in one click"
    );

    assert!(init.edit.is_dirty(
        "Diff review",
        &init.trigger,
        &init.text,
        &init.include_apps,
        &init.exclude_apps,
    ));
    assert!(init.edit.is_dirty(
        &init.title,
        ":diff",
        &init.text,
        &init.include_apps,
        &init.exclude_apps,
    ));
    assert!(init.edit.is_dirty(
        &init.title,
        &init.trigger,
        "Edited prefill body",
        &init.include_apps,
        &init.exclude_apps,
    ));
    assert!(init.edit.is_dirty(
        &init.title,
        &init.trigger,
        &init.text,
        "code.exe",
        &init.exclude_apps,
    ));
    init.edit.folder_id = Some("f1".into());
    assert!(init.edit.is_dirty(
        &init.title,
        &init.trigger,
        &init.text,
        &init.include_apps,
        &init.exclude_apps,
    ));
    init.edit.folder_id = None;
    assert!(!init.edit.is_dirty(
        &init.title,
        &init.trigger,
        &init.text,
        &init.include_apps,
        &init.exclude_apps,
    ));

    let empty = crate::views::quick::build_quick_edit_state(None, Some("f1".into()), None);
    assert!(empty.title.is_empty());
    assert!(empty.trigger.is_empty());
    assert!(empty.text.is_empty());
    assert_eq!(empty.edit.folder_id.as_deref(), Some("f1"));
    assert_eq!(empty.edit.initial.text, "");
    assert!(!empty.edit.is_dirty(
        &empty.title,
        &empty.trigger,
        &empty.text,
        &empty.include_apps,
        &empty.exclude_apps,
    ));

    let existing = QuickPrompt::new("q1", "Fix", "Original body", 1);
    let ex = crate::views::quick::build_quick_edit_state(
        Some(&existing),
        None,
        Some("Ignored prefill".into()),
    );
    assert_eq!(ex.edit.id.as_deref(), Some("q1"));
    assert_eq!(ex.title, "Fix");
    assert_eq!(ex.trigger, "");
    assert_eq!(ex.text, "Original body");
    assert_eq!(ex.edit.initial.text, "Original body");
    assert!(!ex.edit.is_dirty(
        &ex.title,
        &ex.trigger,
        &ex.text,
        &ex.include_apps,
        &ex.exclude_apps,
    ));
}

#[test]
fn cross_tab_save_quick_passes_prefill_after_dirty_guard() {
    let quick_src = include_str!("../views/quick.rs");
    let edit_quick_start = quick_src
        .find("    pub fn edit_quick(")
        .expect("edit_quick should exist in views/quick.rs");
    let edit_quick_end = quick_src[edit_quick_start..]
        .find("    pub fn cancel_quick_edit(")
        .expect("cancel_quick_edit should follow edit_quick");
    let edit_quick_fn = &quick_src[edit_quick_start..edit_quick_start + edit_quick_end];

    assert!(edit_quick_fn.contains("prefill_body: Option<String>"));
    assert!(edit_quick_fn.contains(") -> bool {"));

    let folder_guard_pos = edit_quick_fn
        .find("\"discard-folder-edit\"")
        .expect("edit_quick should guard dirty folder_edit");
    let quick_guard_pos = edit_quick_fn
        .find("\"discard-quick-edit\"")
        .expect("edit_quick should guard dirty quick_edit");
    let mutate_state_pos = edit_quick_fn
        .find("self.folder_edit = None;")
        .expect("edit_quick should clear folder_edit after dirty guards");
    let mutate_text_pos = edit_quick_fn
        .find(".quick_text")
        .expect("edit_quick should update quick_text after dirty guards");

    assert!(folder_guard_pos < mutate_state_pos);
    assert!(quick_guard_pos < mutate_state_pos);
    assert!(mutate_state_pos < mutate_text_pos);
    assert_eq!(
        edit_quick_fn.matches("return false;").count(),
        2,
        "both folder_edit and quick_edit dirty guards should return false"
    );
    assert!(
        edit_quick_fn.contains("self.inp.quick_title.update(cx, |i, cx| i.focus(window, cx));")
    );
    assert!(edit_quick_fn.contains("\n        true\n    }"));

    let improve_src = include_str!("../views/improve.rs");
    let improve_start = improve_src
        .find("\"save-result-quick\"")
        .expect("save-result-quick button should exist in views/improve.rs");
    let improve_end = improve_src[improve_start..]
        .find("comparison::panel")
        .expect("comparison::panel should follow save-result-quick");
    let improve_block = &improve_src[improve_start..improve_start + improve_end];
    assert!(improve_block.contains("this.set_tab(crate::state::Tab::Quick, window, cx);"));
    assert!(improve_block.contains("this.edit_quick(None, None, Some(text), window, cx);"));
    assert!(
        !improve_block.contains("quick_text"),
        "save-result-quick must not mutate inp.quick_text directly"
    );

    let history_src = include_str!("../views/history.rs");
    let history_start = history_src
        .find("\"h-save-quick\"")
        .expect("h-save-quick button should exist in views/history.rs");
    let history_end = history_src[history_start..]
        .find("\"h-export-item\"")
        .expect("h-export-item should follow h-save-quick");
    let history_block = &history_src[history_start..history_start + history_end];
    assert!(history_block.contains("this.set_tab(Tab::Quick, window, cx);"));
    assert!(
        history_block
            .contains("this.edit_quick(None, None, Some(quick_text.clone()), window, cx);")
    );
    assert!(
        !history_block.contains("this.inp"),
        "h-save-quick must not mutate inp.quick_text directly"
    );
}

#[test]
fn match_mention_triggers_at_requires_project_ignores_emails_and_matches_providers() {
    use promptlens_core::context::EphemeralMention;

    let files = vec![
        "src/main.rs".to_owned(),
        "src/app/mod.rs".to_owned(),
        "docs/guide.md".to_owned(),
    ];

    // Sem projeto selecionado, nunca ativa o picker `@`.
    assert!(match_mention_triggers_at(&files, false, "review @src", 11).is_none());

    // E-mails e `@` no meio de uma palavra não disparam menção.
    assert!(match_mention_triggers_at(&files, true, "mail user@example.com", 21).is_none());

    // `@git` seleciona `GitDiff`.
    let git_lookup =
        match_mention_triggers_at(&files, true, "check @git", 10).expect("@git should match");
    assert_eq!(git_lookup.token, "@git");
    assert_eq!(git_lookup.range, 6..10);
    assert_eq!(git_lookup.matches.len(), 1);
    assert_eq!(git_lookup.matches[0].mention, EphemeralMention::GitDiff);

    // `@src/` retorna pasta e arquivos dentro de `src/`.
    let src_lookup =
        match_mention_triggers_at(&files, true, "inspect @src/", 13).expect("@src/ should match");
    assert_eq!(src_lookup.token, "@src/");
    assert_eq!(src_lookup.range, 8..13);
    assert!(
        src_lookup
            .matches
            .iter()
            .any(|m| m.mention == EphemeralMention::File("src/main.rs".to_owned()))
    );
    assert!(
        src_lookup
            .matches
            .iter()
            .any(|m| m.mention == EphemeralMention::File("src/app/mod.rs".to_owned()))
    );

    // `@src` também sugere a pasta `src`.
    let folder_lookup =
        match_mention_triggers_at(&files, true, "@src", 4).expect("@src should match");
    assert!(
        folder_lookup
            .matches
            .iter()
            .any(|m| m.mention == EphemeralMention::Folder("src".to_owned()))
    );
}

#[test]
fn project_files_scan_deduplicates_inflight_and_empty_repo_and_cancels_on_switch() {
    use crate::state::ProjectFilesLoadStatus;
    use promptlens_core::storage::Project;

    let mut state = AppState::new();
    let proj_a = Project {
        key: "c:/work/alpha".into(),
        name: "alpha".into(),
        path: "C:/Work/alpha".into(),
        pinned: false,
        last_used_ms: 0,
    };
    let proj_b = Project {
        key: "c:/work/beta".into(),
        name: "beta".into(),
        path: "C:/Work/beta".into(),
        pinned: false,
        last_used_ms: 0,
    };
    state.project = Some(proj_a);

    // First scan begins and marks Loading; repeated calls while in-flight return None.
    let scan1 = state
        .begin_project_files_scan()
        .expect("initial scan should start");
    assert_eq!(state.project_files_status, ProjectFilesLoadStatus::Loading);
    assert!(state.begin_project_files_scan().is_none());
    assert!(!scan1.cancel.is_cancelled());

    // Completing with empty files records Loaded and prevents redundant rescans.
    assert!(state.finish_project_files_scan(
        scan1.generation,
        scan1.expected_key.as_deref(),
        Vec::new()
    ));
    assert_eq!(state.project_files_status, ProjectFilesLoadStatus::Loaded);
    assert!(state.begin_project_files_scan().is_none());

    // Resetting (e.g., filter edit or project switch) allows a fresh scan and cancels active tokens.
    state.reset_project_files_scan();
    let scan2 = state
        .begin_project_files_scan()
        .expect("scan after reset should start");
    state.apply_select_project_state(Some(proj_b));
    assert!(scan2.cancel.is_cancelled());
    assert_eq!(state.project_files_status, ProjectFilesLoadStatus::Idle);
    assert!(
        !state.finish_project_files_scan(
            scan2.generation,
            scan2.expected_key.as_deref(),
            vec!["stale.rs".into()]
        ),
        "stale scan results from previous project must be ignored"
    );
    assert!(state.project_files.is_empty());
}

#[test]
fn indexed_mention_matching_preserves_ranking_and_handles_8000_files_fast() {
    use crate::state::ProjectMentionIndex;
    use promptlens_core::context::EphemeralMention;

    let mut files = Vec::with_capacity(8_000);
    for dir in 0..80 {
        for i in 0..100 {
            files.push(format!("crates/mod_{dir:02}/src/file_{i:03}.rs"));
        }
    }
    let index = ProjectMentionIndex::from_files(&files, 1);

    // Verify queries: empty, prefix, basename, substring, trailing-slash folder.
    for (text, cursor) in [
        ("@", 1),
        ("@crates/mod_0", 13),
        ("@file_042", 9),
        ("@mod_15/src/", 12),
        ("@099.rs", 7),
    ] {
        let indexed = match_mention_triggers_indexed(&index, true, text, cursor);
        let direct = match_mention_triggers_at(&files, true, text, cursor);
        assert_eq!(indexed, direct, "mismatch for query {text}");
    }

    let trailing = match_mention_triggers_indexed(&index, true, "@crates/", 8)
        .expect("trailing slash query should match");
    let folder_count = trailing
        .matches
        .iter()
        .filter(|m| matches!(m.mention, EphemeralMention::Folder(_)))
        .count();
    assert_eq!(folder_count, 6);
    assert!(trailing.matches.len() <= 12);

    let start = Instant::now();
    for _ in 0..20 {
        let lookup = match_mention_triggers_indexed(&index, true, "@file_04", 8)
            .expect("indexed 8000-file lookup should match");
        assert!(lookup.matches.len() <= 12);
    }
    let elapsed = start.elapsed();
    eprintln!("Indexed mention lookup (8,000 files x 20): {elapsed:?}");
}

#[test]
fn folder_trigger_conflict_validation_and_error_localization() {
    use promptlens_core::quick::{
        AppFilter, QuickFolder, QuickLibrary, QuickPrompt, folder_delete_trigger_conflicts,
        folder_save_trigger_conflicts,
    };

    // Localized conflict messages render in both languages without leftover placeholders.
    for lang in [Lang::PtBr, Lang::En] {
        let l = L(lang);
        for key in [
            "ui.err_folder_filter_trigger_conflict",
            "ui.err_folder_delete_trigger_conflict",
        ] {
            let formatted = l.f(key, &[("triggers", ":rev, :sig")]);
            assert!(
                formatted.contains(":rev, :sig"),
                "{key} in {lang:?}: {formatted}"
            );
            assert!(
                !formatted.contains('{') && !formatted.contains('}'),
                "unexpanded placeholder in {key} ({lang:?}): {formatted}"
            );
        }
    }

    // Disjoint allowlists + fallback do not conflict; widening, filter removal, or deletion to
    // root with a colliding fallback trigger are blocked.
    let mut f_code = QuickFolder::new("f-code", "Code", 1);
    f_code.app_filter = AppFilter::new(vec!["code.exe".into()], Vec::new());

    let mut f_slack = QuickFolder::new("f-slack", "Slack", 2);
    f_slack.app_filter = AppFilter::new(vec!["slack.exe".into()], Vec::new());

    let mut p_root = QuickPrompt::new("p-root", "Default", "Default review", 1);
    p_root.trigger = Some(":rev".into());

    let mut p_code = QuickPrompt::new("p-code", "Code", "Code review", 2);
    p_code.folder_id = Some("f-code".into());
    p_code.trigger = Some(":rev".into());

    let mut p_slack = QuickPrompt::new("p-slack", "Slack", "Slack review", 3);
    p_slack.folder_id = Some("f-slack".into());
    p_slack.trigger = Some(":rev".into());

    let lib = QuickLibrary {
        folders: vec![f_code.clone(), f_slack],
        prompts: vec![p_root, p_code, p_slack],
    };

    let mut widened = f_code.clone();
    widened.app_filter = AppFilter::new(vec!["code.exe".into(), "slack.exe".into()], Vec::new());
    assert_eq!(folder_save_trigger_conflicts(&lib, &widened), vec![":rev"]);

    let mut cleared = f_code.clone();
    cleared.app_filter = AppFilter::default();
    assert_eq!(folder_save_trigger_conflicts(&lib, &cleared), vec![":rev"]);

    assert_eq!(
        folder_delete_trigger_conflicts(&lib, "f-code"),
        vec![":rev"]
    );

    // Disjoint allowlist update still succeeds without conflicts.
    let mut disjoint = f_code;
    disjoint.app_filter = AppFilter::new(vec!["code.exe".into(), "zed.exe".into()], Vec::new());
    assert!(folder_save_trigger_conflicts(&lib, &disjoint).is_empty());

    // Confirm UI wiring checks: save_folder_edit keeps editor open with filter_error and focuses
    // quick_folder_include_apps; delete_quick_folder_confirmed checks delete_quick_folder before
    // invalidate_folder_edit.
    let quick_src = include_str!("../views/quick.rs");
    assert!(quick_src.contains("edit.filter_error = Some(msg)"));
    assert!(quick_src.contains("ui.err_folder_filter_trigger_conflict"));

    let confirm_src = include_str!("confirm_lock.rs");
    let del_pos = confirm_src
        .find("s.delete_quick_folder(id, cx)")
        .expect("delete_quick_folder call");
    let inv_pos = confirm_src
        .find("invalidate_folder_edit(&mut self.folder_edit, &mut self.quick_edit, id)")
        .expect("invalidate_folder_edit call");
    assert!(
        del_pos < inv_pos,
        "delete_quick_folder must validate before invalidate_folder_edit"
    );
}
