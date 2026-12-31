use super::*;
use crate::i18n::{L, Lang};
use crate::theme::{DARK, Fonts};
use promptlens_core::cli_runner::{CliKind, DetectedCli};

fn test_ui() -> Ui {
    Ui {
        p: &DARK,
        fonts: Fonts {
            ui: "Inter".into(),
            mono: "JetBrains Mono".into(),
        },
        l: L(Lang::PtBr),
    }
}

fn make_project(key: &str, name: &str, pinned: bool) -> Project {
    Project {
        key: key.into(),
        path: format!("C:\\dev\\{name}"),
        name: name.into(),
        pinned,
        last_used_ms: 0,
    }
}

#[test]
fn available_styles_includes_built_ins_and_named_custom_presets() {
    let mut s = AppState::new();
    let initial = available_styles(&s);
    assert_eq!(initial.len(), Style::BUILT_IN.len());
    assert!(initial.iter().all(|c| matches!(c, StyleChoice::BuiltIn(_))));

    let pr = CustomStyle {
        id: "pr-review".into(),
        name: "PR Review Rigoroso".into(),
        instructions: "Liste riscos por severidade.".into(),
        color: CustomStyleColor::Emerald,
    };
    let sql = CustomStyle {
        id: "sql-brief".into(),
        name: "SQL Migration Brief".into(),
        instructions: "Inclua plano de rollback.".into(),
        color: CustomStyleColor::Amber,
    };
    s.settings.custom_styles = vec![pr.clone(), sql.clone()];

    let with_custom = available_styles(&s);
    assert_eq!(with_custom.len(), Style::BUILT_IN.len() + 2);
    assert!(with_custom.contains(&StyleChoice::Custom(pr.clone())));
    assert!(with_custom.contains(&StyleChoice::Custom(sql.clone())));

    let ui = test_ui();
    let filtered = matching_styles(&ui, &s, "sql");
    assert_eq!(filtered, vec![StyleChoice::Custom(sql)]);

    let filtered_pr = matching_styles(&ui, &s, "PR");
    assert!(filtered_pr.contains(&StyleChoice::Custom(pr)));
}

#[test]
fn projects_popover_focus_order_includes_filter_pinned_recent_pins_and_fallbacks() {
    let ui = test_ui();
    let mut s = AppState::new();
    s.projects = vec![
        make_project("rec-1", "thermobook", false),
        make_project("pin-1", "prompt-lens", true),
    ];

    assert_eq!(
        popover_focus_items(Pop::Projects, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::ProjectFilter,
            PopoverFocusItem::Key("pop-proj:pin-1".into()),
            PopoverFocusItem::Key("pop-pin:pin-1".into()),
            PopoverFocusItem::Key("pop-proj:rec-1".into()),
            PopoverFocusItem::Key("pop-pin:rec-1".into()),
            PopoverFocusItem::Key("pop-proj-none".into()),
            PopoverFocusItem::Key("pop-proj-add".into()),
        ]
    );

    assert_eq!(
        popover_focus_items(
            Pop::Projects,
            &ui,
            &s,
            PopoverFocusQueries {
                project_filter: "no-such-project",
                ..Default::default()
            },
        ),
        vec![
            PopoverFocusItem::ProjectFilter,
            PopoverFocusItem::Key("pop-proj-none".into()),
            PopoverFocusItem::Key("pop-proj-add".into()),
        ]
    );
}

#[test]
fn pin_file_popover_focus_order_includes_search_unpin_chips_and_rows() {
    let ui = test_ui();
    let mut s = AppState::new();

    assert_eq!(
        popover_focus_items(Pop::PinFile, &ui, &s, PopoverFocusQueries::default()),
        vec![PopoverFocusItem::PinFileQuery]
    );

    s.project = Some(make_project("proj-1", "prompt-lens", false));
    s.project_filters.insert(
        "proj-1".into(),
        promptlens_core::storage::ProjectFilters {
            always_include: vec!["Cargo.toml".into(), "src/*.rs".into()],
            ..Default::default()
        },
    );

    assert_eq!(
        popover_focus_items(Pop::PinFile, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::PinFileQuery,
            PopoverFocusItem::Key("pop-unpin:0".into()),
            PopoverFocusItem::Key("pop-unpin:1".into()),
        ]
    );

    s.project_files = vec!["Cargo.toml".into(), "src/main.rs".into()];

    assert_eq!(
        popover_focus_items(Pop::PinFile, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::PinFileQuery,
            PopoverFocusItem::Key("pop-unpin:0".into()),
            PopoverFocusItem::Key("pop-unpin:1".into()),
            PopoverFocusItem::Key("pop-pin-file:0".into()),
            PopoverFocusItem::Key("pop-pin-file:1".into()),
        ]
    );

    assert_eq!(
        popover_focus_items(
            Pop::PinFile,
            &ui,
            &s,
            PopoverFocusQueries {
                pin_file_query: "custom/*.md",
                ..Default::default()
            },
        ),
        vec![
            PopoverFocusItem::PinFileQuery,
            PopoverFocusItem::Key("pop-unpin:0".into()),
            PopoverFocusItem::Key("pop-unpin:1".into()),
            PopoverFocusItem::Key("pop-pin-file:0".into()),
        ]
    );
}

#[test]
fn other_popovers_focus_order_matches_visible_controls() {
    let ui = test_ui();
    let mut s = AppState::new();
    s.clis = vec![
        DetectedCli {
            kind: CliKind::ClaudeCode,
            binary: "claude".into(),
            path: std::path::PathBuf::from("claude"),
        },
        DetectedCli {
            kind: CliKind::Codex,
            binary: "codex".into(),
            path: std::path::PathBuf::from("codex"),
        },
    ];
    s.history_projects = vec!["C:/dev/prompt-lens".into()];
    s.history_models = vec!["claude-sonnet".into()];
    s.history_styles = vec!["balanced".into()];

    assert_eq!(
        popover_focus_items(Pop::Level, &ui, &s, PopoverFocusQueries::default()),
        (0..5)
            .map(|i| PopoverFocusItem::Key(format!("pop-level:{i}")))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        popover_focus_items(Pop::Skills, &ui, &s, PopoverFocusQueries::default()),
        (0..skill_entries(&ui, &s).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-skill:{i}")))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        popover_focus_items(Pop::Cli, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::Key("pop-cli:0".into()),
            PopoverFocusItem::Key("pop-cli:1".into()),
            PopoverFocusItem::Key("pop-cli-wt".into()),
        ]
    );
    assert_eq!(
        popover_focus_items(Pop::Model, &ui, &s, PopoverFocusQueries::default()),
        s.profiles
            .iter()
            .map(|profile| PopoverFocusItem::Key(format!("pop-model:{}", profile.id)))
            .chain(std::iter::once(PopoverFocusItem::Key(
                "pop-model-configure".into(),
            )))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        popover_focus_items(Pop::QuickPrompts, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::QuickSearch,
            PopoverFocusItem::Key("qp-scope-all".into()),
            PopoverFocusItem::Key("qp-scope-project".into()),
            PopoverFocusItem::Key("qp-scope-global".into()),
        ]
    );
    let quick_prompt = promptlens_core::quick::QuickPrompt::new("qp-1", "Review", "Check diff", 1);
    let quick_match = [QuickPromptMatch {
        prompt: &quick_prompt,
        folder_name: None,
        score: 120,
    }];
    assert_eq!(
        popover_focus_items(
            Pop::QuickPrompts,
            &ui,
            &s,
            PopoverFocusQueries {
                quick_matches: &quick_match,
                ..Default::default()
            },
        ),
        vec![
            PopoverFocusItem::QuickSearch,
            PopoverFocusItem::Key("qp-scope-all".into()),
            PopoverFocusItem::Key("qp-scope-project".into()),
            PopoverFocusItem::Key("qp-scope-global".into()),
            PopoverFocusItem::Key("pop-quick:qp-1".into()),
        ]
    );
    assert_eq!(
        popover_focus_items(
            Pop::Style,
            &ui,
            &s,
            PopoverFocusQueries {
                style_query: "zzz-no-match",
                ..Default::default()
            },
        ),
        Vec::<PopoverFocusItem>::new()
    );
    assert_eq!(
        popover_focus_items(Pop::Output, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::Key("pop-menu:0".into()),
            PopoverFocusItem::Key("pop-menu:1".into()),
            PopoverFocusItem::Key("pop-menu:2".into()),
        ]
    );
    assert_eq!(
        popover_focus_items(Pop::Structure, &ui, &s, PopoverFocusQueries::default()),
        (0..menu_items(&ui, &s, Pop::Structure).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-menu:{i}")))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        popover_focus_items(Pop::HistoryProject, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::Key("pop-menu:0".into()),
            PopoverFocusItem::Key("pop-menu:1".into()),
        ]
    );
    assert_eq!(
        popover_focus_items(Pop::HistoryModel, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::Key("pop-menu:0".into()),
            PopoverFocusItem::Key("pop-menu:1".into()),
        ]
    );
    assert_eq!(
        popover_focus_items(Pop::HistoryStyle, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::Key("pop-menu:0".into()),
            PopoverFocusItem::Key("pop-menu:1".into()),
        ]
    );
    for pop in [
        Pop::AbModelA,
        Pop::AbModelB,
        Pop::CompareBase,
        Pop::EvalStructureA,
        Pop::EvalStructureB,
        Pop::EvalProfile,
        Pop::AbAssertionCase,
    ] {
        assert_eq!(
            popover_focus_items(pop, &ui, &s, PopoverFocusQueries::default()),
            (0..menu_items(&ui, &s, pop).len())
                .map(|i| PopoverFocusItem::Key(format!("pop-menu:{i}")))
                .collect::<Vec<_>>()
        );
    }

    s.ab_mode = crate::state::AbCompareMode::Style;
    assert_eq!(
        menu_items(&ui, &s, Pop::AbModelA).len(),
        available_styles(&s).len()
    );
    assert_eq!(
        menu_items(&ui, &s, Pop::AbModelB).len(),
        available_styles(&s).len()
    );

    s.ab_mode = crate::state::AbCompareMode::Structure;
    assert_eq!(
        menu_items(&ui, &s, Pop::AbModelA).len(),
        s.all_structures().len()
    );
    assert_eq!(
        menu_items(&ui, &s, Pop::AbModelB).len(),
        s.all_structures().len()
    );
}

#[test]
fn projects_empty_search_state_only_triggers_for_non_empty_query_with_zero_matches() {
    assert!(!show_projects_empty("", true));
    assert!(!show_projects_empty("   ", true));
    assert!(!show_projects_empty("prompt", false));
    assert!(show_projects_empty("prompt", true));
    assert!(show_projects_empty("  prompt  ", true));
}

#[test]
fn dropped_banner_action_switches_or_configures_for_model_unsupported_image() {
    use crate::engine::{DroppedAttachment, DroppedAttachmentReason};
    use promptlens_core::presets::Profile;

    let model_drop = vec![DroppedAttachment {
        name: "screenshot.png".into(),
        path: "C:/tmp/screenshot.png".into(),
        reason: DroppedAttachmentReason::ModelUnsupportedImage,
    }];
    let ollama = Profile::from_preset("ollama-1", "ollama");
    let openai = Profile::from_preset("openai-1", "openai");
    let codex = Profile::from_preset("codex-1", "codex");

    assert_eq!(
        dropped_banner_action(&model_drop, std::slice::from_ref(&ollama)),
        DroppedBannerAction::ConfigureModels
    );
    assert_eq!(
        dropped_banner_action(&model_drop, &[ollama.clone(), openai]),
        DroppedBannerAction::SwitchModel
    );
    assert_eq!(
        dropped_banner_action(&model_drop, &[ollama, codex]),
        DroppedBannerAction::SwitchModel
    );

    for reason in [
        DroppedAttachmentReason::NotFound,
        DroppedAttachmentReason::PermissionDenied,
        DroppedAttachmentReason::Io("disk error".into()),
        DroppedAttachmentReason::TooManyImages,
    ] {
        let dropped = vec![DroppedAttachment {
            name: "file.txt".into(),
            path: "C:/tmp/file.txt".into(),
            reason,
        }];
        assert_eq!(
            dropped_banner_action(&dropped, &[]),
            DroppedBannerAction::Regenerate
        );
    }
}

#[test]
fn model_popover_vision_badge_requires_active_image_attachment_and_vision_profile() {
    use promptlens_core::attachments::{AttachmentKind, ImageType, SavedAttachment};
    use promptlens_core::presets::Profile;
    use std::path::PathBuf;

    let openai = Profile::from_preset("openai-1", "openai");
    let codex = Profile::from_preset("codex-1", "codex");
    let ollama = Profile::from_preset("ollama-1", "ollama");

    let mut s = AppState::new();
    assert!(!profile_shows_vision_badge(&s, &openai));
    assert!(!profile_shows_vision_badge(&s, &codex));
    assert!(!profile_shows_vision_badge(&s, &ollama));

    s.attachments.push(SavedAttachment {
        path: PathBuf::from("notes.txt"),
        name: "notes.txt".into(),
        bytes: 12,
        kind: AttachmentKind::Text,
    });
    assert!(!profile_shows_vision_badge(&s, &openai));

    s.attachments.push(SavedAttachment {
        path: PathBuf::from("screenshot.png"),
        name: "screenshot.png".into(),
        bytes: 128,
        kind: AttachmentKind::Image(ImageType::Png),
    });
    assert!(profile_shows_vision_badge(&s, &openai));
    assert!(profile_shows_vision_badge(&s, &codex));
    assert!(!profile_shows_vision_badge(&s, &ollama));
}

#[test]
fn pre_send_secrets_banner_data_omits_excluded_items_and_formats_placeholders() {
    use crate::state::CtxEntry;
    use promptlens_core::context::secrets::RedactionEntry;

    let mut s = AppState::new();
    assert_eq!(secrets_banner_data(&s), None);

    s.context = vec![
        CtxEntry {
            id: "file:src/auth/config.rs".into(),
            kind: "file".into(),
            label: "src/auth/config.rs".into(),
            note: None,
            content: "pub const KEY: &str = \"[REDACTED_OPENAI_API_KEY]\";".into(),
            chars: 50,
            tokens: 16,
            pinned: false,
            masked: true,
            secrets_masked: 2,
            masked_secrets: vec![
                RedactionEntry {
                    label: "OPENAI_API_KEY".into(),
                    placeholder: "[REDACTED_OPENAI_API_KEY]".into(),
                    count: 1,
                },
                RedactionEntry {
                    label: "GITHUB_TOKEN".into(),
                    placeholder: "[REDACTED_GITHUB_TOKEN]".into(),
                    count: 1,
                },
            ],
        },
        CtxEntry {
            id: "file:.env.local".into(),
            kind: "file".into(),
            label: ".env.local".into(),
            note: None,
            content: "STRIPE_KEY=[REDACTED_STRIPE_KEY]".into(),
            chars: 32,
            tokens: 10,
            pinned: false,
            masked: true,
            secrets_masked: 1,
            masked_secrets: vec![RedactionEntry {
                label: "STRIPE_KEY".into(),
                placeholder: "[REDACTED_STRIPE_KEY]".into(),
                count: 1,
            }],
        },
    ];

    // Excluir `.env.local` deve manter apenas `src/auth/config.rs` no pré-envio.
    s.excluded.insert("file:.env.local".into());
    let data = secrets_banner_data(&s).expect("pre-send secrets banner data");
    assert!(data.pre_send);
    assert_eq!(data.count, 2);
    assert_eq!(data.redactions.len(), 1);

    let formatted = format_redaction_groups(&data.redactions, Lang::PtBr);
    assert_eq!(
        formatted,
        vec![(
            "src/auth/config.rs".into(),
            "OPENAI_API_KEY → [REDACTED_OPENAI_API_KEY] · GITHUB_TOKEN → [REDACTED_GITHUB_TOKEN]"
                .into()
        )]
    );
    assert!(!formatted[0].1.contains("STRIPE_KEY"));

    // Excluir todos os itens com segredos desativa o banner pré-envio.
    s.excluded.insert("file:src/auth/config.rs".into());
    assert_eq!(secrets_banner_data(&s), None);
}

#[test]
fn split_redaction_markers_highlights_typed_and_generic_placeholders() {
    let line = r#"pub key = "[REDACTED_OPENAI_API_KEY]"; // fallback [redacted]"#;
    let parts = split_redaction_markers(line);
    assert_eq!(
        parts,
        vec![
            (r#"pub key = ""#, false),
            ("[REDACTED_OPENAI_API_KEY]", true),
            (r#""; // fallback "#, false),
            ("[redacted]", true),
        ]
    );
    assert_eq!(
        split_redaction_markers("let plain = [1, 2, 3];"),
        vec![("let plain = [1, 2, 3];", false)]
    );
}

#[test]
fn parse_code_preview_counts_all_lines_and_caps_parsed_rows_at_preview_max_lines() {
    let empty = parse_code_preview("");
    assert_eq!(empty.total_lines, 0);
    assert!(empty.lines.is_empty());

    let mut content = String::new();
    content.push_str("let token = \"[REDACTED_API_KEY]\"; // [redacted]\n");
    for idx in 2..=320 {
        content.push_str(&format!("line {idx}: plain payload\n"));
    }

    let parsed = parse_code_preview(&content);
    assert_eq!(parsed.total_lines, 320);
    assert_eq!(parsed.lines.len(), PREVIEW_MAX_LINES);
    assert_eq!(parsed.lines[0].line_no.as_ref(), "  1");
    assert_eq!(
        parsed.lines[0]
            .segments
            .iter()
            .map(|s| (s.text.as_ref(), s.redacted))
            .collect::<Vec<_>>(),
        vec![
            ("let token = \"", false),
            ("[REDACTED_API_KEY]", true),
            ("\"; // ", false),
            ("[redacted]", true),
        ]
    );
    assert_eq!(
        parsed.lines[PREVIEW_MAX_LINES - 1].line_no.as_ref(),
        format!("{:>3}", PREVIEW_MAX_LINES)
    );
    assert_eq!(
        parsed.lines[PREVIEW_MAX_LINES - 1].segments[0]
            .text
            .as_ref(),
        format!("line {PREVIEW_MAX_LINES}: plain payload")
    );

    let ui = test_ui();
    let _ = render_parsed_code_preview(&ui, "test-redacted-preview", &parsed, 180.0);
}

#[test]
fn recovery_actions_map_error_classes_consistently() {
    let auth = recovery_actions_for_error(Some(ErrorClass::Auth), Some("prof-1"));
    assert_eq!(
        auth.iter()
            .map(|a| (&a.kind, a.primary))
            .collect::<Vec<_>>(),
        vec![
            (
                &RecoveryActionKind::EditCredentials {
                    failed_profile_id: Some("prof-1".to_string()),
                },
                true,
            ),
            (&RecoveryActionKind::Retry, false),
            (&RecoveryActionKind::SwitchModel, false),
        ]
    );

    let timeout = recovery_actions_for_error(Some(ErrorClass::Timeout), None);
    assert_eq!(
        timeout
            .iter()
            .map(|a| (&a.kind, a.primary))
            .collect::<Vec<_>>(),
        vec![
            (&RecoveryActionKind::IncreaseTimeout, true),
            (&RecoveryActionKind::Retry, false),
            (&RecoveryActionKind::SwitchModel, false),
        ]
    );

    let limited = recovery_actions_for_error(Some(ErrorClass::RateLimited), None);
    assert_eq!(
        limited
            .iter()
            .map(|a| (&a.kind, a.primary))
            .collect::<Vec<_>>(),
        vec![
            (&RecoveryActionKind::SwitchModel, true),
            (&RecoveryActionKind::Retry, false),
        ]
    );

    let other = recovery_actions_for_error(None, None);
    assert_eq!(
        other
            .iter()
            .map(|a| (&a.kind, a.primary))
            .collect::<Vec<_>>(),
        vec![
            (&RecoveryActionKind::Retry, true),
            (&RecoveryActionKind::SwitchModel, false),
        ]
    );
}

#[test]
fn attachments_popover_focus_order_lists_each_remove_button_then_attach_more() {
    use promptlens_core::attachments::{AttachmentKind, ImageType, SavedAttachment};
    use std::path::PathBuf;

    let ui = test_ui();
    let mut s = AppState::new();

    assert_eq!(
        popover_focus_items(Pop::Attachments, &ui, &s, PopoverFocusQueries::default()),
        vec![PopoverFocusItem::Key("pop-attach-more".into())]
    );

    s.attachments.push(SavedAttachment {
        path: PathBuf::from("prompt.rs"),
        name: "prompt.rs".into(),
        bytes: 42,
        kind: AttachmentKind::Text,
    });
    s.attachments.push(SavedAttachment {
        path: PathBuf::from("error_log.png"),
        name: "error_log.png".into(),
        bytes: 256,
        kind: AttachmentKind::Image(ImageType::Png),
    });

    assert_eq!(
        popover_focus_items(Pop::Attachments, &ui, &s, PopoverFocusQueries::default()),
        vec![
            PopoverFocusItem::Key("pop-rm-attachment:0".into()),
            PopoverFocusItem::Key("pop-rm-attachment:1".into()),
            PopoverFocusItem::Key("pop-attach-more".into()),
        ]
    );
}

#[test]
fn omitted_kind_label_localizes_all_known_kinds_and_unknown_fallback() {
    let all_kinds = [
        "workspace",
        "agent",
        "skill",
        "rules",
        "spec",
        "stack",
        "skills",
        "file",
        "git",
        "tree",
    ];
    for lang in [Lang::PtBr, Lang::En] {
        let l = L(lang);
        for kind in all_kinds {
            let label = omitted_kind_label(l, kind);
            assert!(!label.is_empty(), "empty label for {kind}");
            assert_ne!(
                label.as_ref(),
                kind,
                "raw internal kind {kind} leaked in {lang:?}"
            );
        }
        assert_eq!(
            omitted_kind_label(l, "unknown_future_kind"),
            l.t("ui.omitted_kind_other")
        );
    }
    assert_eq!(omitted_kind_label(L(Lang::PtBr), "file"), "Arquivo");
    assert_eq!(omitted_kind_label(L(Lang::En), "file"), "File");
    assert_eq!(omitted_kind_label(L(Lang::PtBr), "tree"), "Árvore");
    assert_eq!(omitted_kind_label(L(Lang::En), "tree"), "Tree");
}

#[test]
fn next_budget_level_steps_through_all_tiers_and_stops_at_max() {
    assert_eq!(next_budget_level(Level::Off), Some(Level::Basic));
    assert_eq!(next_budget_level(Level::Basic), Some(Level::Standard));
    assert_eq!(next_budget_level(Level::Standard), Some(Level::Deep));
    assert_eq!(next_budget_level(Level::Deep), Some(Level::Max));
    assert_eq!(next_budget_level(Level::Max), None);
}

#[test]
fn omitted_item_pin_path_only_allows_unpinned_files_not_in_always_include() {
    use promptlens_core::context::{OmissionReason, OmittedItem};

    let make_omitted = |id: &str, kind: &str, label: &str| OmittedItem {
        id: id.into(),
        kind: kind.into(),
        label: label.into(),
        chars: 1_200,
        tokens: 300,
        reason: OmissionReason::BudgetExhausted,
    };

    let mut s = AppState::new();
    let regular_file = make_omitted("file:src/auth/login.rs", "file", "src/auth/login.rs");

    // No active project -> cannot pin.
    assert_eq!(omitted_item_pin_path(&regular_file, &s), None);

    s.project = Some(make_project("proj-1", "prompt-lens", false));
    assert_eq!(
        omitted_item_pin_path(&regular_file, &s),
        Some("src/auth/login.rs".into())
    );

    // Windows slashes / leading ./ are normalized consistently with pin_context_pattern.
    let windows_file = make_omitted("file:src/main.rs", "file", ".\\src\\main.rs");
    assert_eq!(
        omitted_item_pin_path(&windows_file, &s),
        Some("src/main.rs".into())
    );

    // Already-pinned extra: items must not show a Pin button.
    let pinned_extra = make_omitted("extra:src/auth/login.rs", "file", "src/auth/login.rs");
    assert_eq!(omitted_item_pin_path(&pinned_extra, &s), None);

    // Files already listed in always_include must not show a Pin button.
    s.project_filters.insert(
        "proj-1".into(),
        promptlens_core::storage::ProjectFilters {
            always_include: vec!["src/auth/login.rs".into()],
            ..Default::default()
        },
    );
    assert_eq!(omitted_item_pin_path(&regular_file, &s), None);

    // Non-file kinds never show a Pin button.
    for kind in [
        "workspace",
        "agent",
        "skill",
        "rules",
        "spec",
        "stack",
        "skills",
        "git",
        "tree",
    ] {
        let non_file = make_omitted(&format!("{kind}:id"), kind, "something");
        assert_eq!(
            omitted_item_pin_path(&non_file, &s),
            None,
            "kind {kind} should not be pinnable"
        );
    }
}

#[test]
fn model_pop_for_target_uses_dedicated_ab_slot_recovery_pop() {
    use crate::state::AbSlotId;

    assert_eq!(model_pop_for_target(RecoveryTarget::Single), Pop::Model);
    assert_eq!(
        model_pop_for_target(RecoveryTarget::AbSlot(AbSlotId::A)),
        Pop::AbSlotRecoveryModel(AbSlotId::A)
    );
    assert_eq!(
        model_pop_for_target(RecoveryTarget::AbSlot(AbSlotId::B)),
        Pop::AbSlotRecoveryModel(AbSlotId::B)
    );
}

#[test]
fn ab_slot_recovery_focus_order_matches_enabled_models_regardless_of_composer_ab_mode() {
    use crate::state::{AbCompareMode, AbSlotId};
    use promptlens_core::presets::Profile;

    let ui = test_ui();
    let mut s = AppState::new();
    let mut disabled = Profile::from_preset("p-off", "gemini");
    disabled.enabled = false;
    let mut first = Profile::from_preset("p-1", "openai");
    first.enabled = true;
    let mut second = Profile::from_preset("p-2", "anthropic");
    second.enabled = true;
    s.profiles = vec![disabled, first, second];

    for composer_mode in [
        AbCompareMode::Models,
        AbCompareMode::Style,
        AbCompareMode::Structure,
    ] {
        s.ab_mode = composer_mode;
        for slot in [AbSlotId::A, AbSlotId::B] {
            let pop = Pop::AbSlotRecoveryModel(slot);
            assert_eq!(
                popover_focus_items(pop, &ui, &s, PopoverFocusQueries::default()),
                vec![
                    PopoverFocusItem::Key("pop-menu:0".into()),
                    PopoverFocusItem::Key("pop-menu:1".into()),
                ]
            );
        }
    }
}

#[test]
fn projects_scroll_child_index_accounts_for_section_headers_and_sticky_footer() {
    let entries = vec![
        make_project("pin-1", "alpha", true),
        make_project("pin-2", "beta", true),
        make_project("rec-1", "gamma", false),
        make_project("rec-2", "delta", false),
    ];

    // Child layout: [Pinned hdr (0), pin-1 (1), pin-2 (2), Recent hdr (3), rec-1 (4), rec-2 (5), proj-none (6)]
    assert_eq!(projects_scroll_child_index(&entries, "", 0), Some(1));
    assert_eq!(projects_scroll_child_index(&entries, "", 1), Some(2));
    assert_eq!(projects_scroll_child_index(&entries, "", 2), Some(4));
    assert_eq!(projects_scroll_child_index(&entries, "", 3), Some(5));
    assert_eq!(projects_scroll_child_index(&entries, "", 4), Some(6)); // proj-none
    assert_eq!(projects_scroll_child_index(&entries, "", 5), None); // sticky footer proj-add
    assert_eq!(projects_scroll_child_index(&entries, "", 6), None); // out of bounds
}

#[test]
fn projects_scroll_child_index_handles_single_section_interleaved_and_empty_states() {
    // Only pinned: [Pinned hdr (0), pin-1 (1), proj-none (2)]
    let pinned_only = vec![make_project("pin-1", "alpha", true)];
    assert_eq!(projects_scroll_child_index(&pinned_only, "", 0), Some(1));
    assert_eq!(projects_scroll_child_index(&pinned_only, "", 1), Some(2));
    assert_eq!(projects_scroll_child_index(&pinned_only, "", 2), None);

    // Only recent: [Recent hdr (0), rec-1 (1), proj-none (2)]
    let recent_only = vec![make_project("rec-1", "beta", false)];
    assert_eq!(projects_scroll_child_index(&recent_only, "", 0), Some(1));
    assert_eq!(projects_scroll_child_index(&recent_only, "", 1), Some(2));
    assert_eq!(projects_scroll_child_index(&recent_only, "", 2), None);

    // Interleaved entries (recent at idx 0, pinned at idx 1):
    // Rendered layout: [Pinned hdr (0), entries[1] (1), Recent hdr (2), entries[0] (3), proj-none (4)]
    let interleaved = vec![
        make_project("rec-1", "thermobook", false),
        make_project("pin-1", "prompt-lens", true),
    ];
    assert_eq!(projects_scroll_child_index(&interleaved, "", 1), Some(1));
    assert_eq!(projects_scroll_child_index(&interleaved, "", 0), Some(3));
    assert_eq!(projects_scroll_child_index(&interleaved, "", 2), Some(4));
    assert_eq!(projects_scroll_child_index(&interleaved, "", 3), None);

    // Empty without filter: [proj-none (0)]
    let empty: Vec<Project> = Vec::new();
    assert_eq!(projects_scroll_child_index(&empty, "", 0), Some(0));
    assert_eq!(projects_scroll_child_index(&empty, "", 1), None);

    // Empty with non-empty filter: [empty-state msg (0), proj-none (1)]
    assert_eq!(projects_scroll_child_index(&empty, "missing", 0), Some(1));
    assert_eq!(projects_scroll_child_index(&empty, "missing", 1), None);
}

#[test]
fn flat_popover_scroll_child_index_skips_sticky_footers_and_respects_bounds() {
    // Sticky-footer popovers: last item (total_count - 1) lives outside the scroll container.
    for pop in [Pop::Cli, Pop::Model, Pop::Attachments] {
        assert_eq!(flat_popover_scroll_child_index(pop, 0, 4), Some(0));
        assert_eq!(flat_popover_scroll_child_index(pop, 2, 4), Some(2));
        assert_eq!(flat_popover_scroll_child_index(pop, 3, 4), None);
        // Empty scrollable list with only sticky footer (total_count == 1).
        assert_eq!(flat_popover_scroll_child_index(pop, 0, 1), None);
        assert_eq!(flat_popover_scroll_child_index(pop, 0, 0), None);
    }

    // Pop::Level has 5 flattened level rows followed by the non-selectable checklist.
    for i in 0..LEVELS.len() {
        assert_eq!(flat_popover_scroll_child_index(Pop::Level, i, 5), Some(i));
    }
    assert_eq!(flat_popover_scroll_child_index(Pop::Level, 5, 5), None);

    // Standard flat pickers without sticky footers.
    for pop in [
        Pop::QuickPrompts,
        Pop::Skills,
        Pop::PinFile,
        Pop::Style,
        Pop::Structure,
        Pop::AbModelA,
    ] {
        assert_eq!(flat_popover_scroll_child_index(pop, 0, 3), Some(0));
        assert_eq!(flat_popover_scroll_child_index(pop, 2, 3), Some(2));
        assert_eq!(flat_popover_scroll_child_index(pop, 3, 3), None);
        assert_eq!(flat_popover_scroll_child_index(pop, 0, 0), None);
    }

    // Non-scrolling 3x3 grid popover has no scroll child index.
    assert_eq!(flat_popover_scroll_child_index(Pop::MiniAnchor, 0, 8), None);
    assert_eq!(flat_popover_scroll_child_index(Pop::MiniAnchor, 7, 8), None);
}

#[test]
fn mini_anchor_popover_focus_order_covers_all_eight_anchors_and_fits_mini_viewport() {
    use crate::prefs::MiniAnchor;
    use crate::theme::MINI_SIZE;

    let ui = test_ui();
    let s = AppState::new();

    assert_eq!(
        popover_focus_items(Pop::MiniAnchor, &ui, &s, PopoverFocusQueries::default()),
        (0..MiniAnchor::ALL.len())
            .map(|i| PopoverFocusItem::Key(format!("pop-mini-anchor:{i}")))
            .collect::<Vec<_>>()
    );

    let placement = clamp_overlay(
        MINI_SIZE.0,
        MINI_SIZE.1,
        MINI_ANCHOR_POP_WIDTH,
        MINI_ANCHOR_POP_MAX_HEIGHT,
        OverlayAnchor {
            left: Some(MINI_ANCHOR_POP_LEFT),
            top: Some(MINI_ANCHOR_POP_TOP),
            right: None,
            bottom: None,
        },
        OVERLAY_MARGIN,
    );
    assert_eq!(placement.width, MINI_ANCHOR_POP_WIDTH);
    assert!(placement.left >= OVERLAY_MARGIN);
    assert!(placement.left + placement.width <= MINI_SIZE.0 - OVERLAY_MARGIN);
    match placement.vertical {
        VerticalEdge::Top(top) => {
            assert!(
                top >= MINI_ANCHOR_POP_TOP,
                "popover top {top}px must stay below the Mini header"
            );
            assert!(
                top + placement.max_height <= MINI_SIZE.1 - OVERLAY_MARGIN,
                "popover bottom {}px exceeds Mini viewport",
                top + placement.max_height
            );
        }
        VerticalEdge::Bottom(_) => panic!("Pop::MiniAnchor should stay top-anchored below header"),
    }
}

#[test]
fn sdd_preview_text_informs_goal_and_missing_inputs_without_side_effects() {
    use crate::state::CtxEntry;
    let ui = test_ui();
    let mut s = AppState::new();

    assert_eq!(sdd_preview_text(ui.l, "melhorar texto comum", &s), None);
    assert_eq!(
        sdd_preview_text(ui.l, "\"/speckit.analyze\" texto citado", &s),
        None
    );

    let analyze = sdd_preview_text(ui.l, "/speckit.analyze revisar fluxo", &s)
        .expect("comando SDD deve gerar prévia");
    assert!(analyze.contains("Análise cruzada (só leitura)"));
    assert!(analyze.contains("spec"));
    assert!(analyze.contains("plano"));
    assert!(analyze.contains("tarefas"));
    assert!(s.context.is_empty());
    assert!(s.attachments.is_empty());

    s.context.push(CtxEntry {
        id: "file:spec.md".into(),
        kind: "file".into(),
        label: "specs/S10/spec.md".into(),
        note: None,
        content: String::new(),
        chars: 0,
        tokens: 0,
        pinned: false,
        masked: false,
        secrets_masked: 0,
        masked_secrets: Vec::new(),
    });
    let plan = sdd_preview_text(ui.l, "/speckit.plan estruturar", &s)
        .expect("comando plan com spec presente");
    assert_eq!(plan, "Plano técnico");
}

#[test]
fn s15_origins_view_model_localizes_all_kinds_and_never_exposes_paths_secrets_or_body() {
    use promptlens_core::context::secrets::redact_secrets;
    use promptlens_core::rules::{Rule, project_scope};
    use promptlens_core::skills::origins::{
        DiscardedOrigin, InstructionOrigin, OriginKind, OriginSource, reason, resolve_rules,
    };

    let secret_token = "sk-proj-1234567890abcdef1234567890abcdef";
    let secret_body = "CORPO_SENSIVEL_TELA_NAO_PODE_VAZAR";
    let win_path = r"C:\Users\pessoa\segredos\meu-projeto";
    let unix_path = "/home/pessoa/privado/regras.md";

    let rules = vec![Rule {
        id: format!("{unix_path}-{secret_token}"),
        text: format!("{secret_body} {secret_token}"),
        scope: project_scope(win_path),
        enabled: true,
    }];
    let resolved = resolve_rules(
        &rules,
        "",
        Some(win_path),
        Some(win_path),
        &[r"C:\Users\pessoa\segredos\removido.md".into()],
        redact_secrets,
    );

    let mut origins = vec![
        InstructionOrigin {
            id: "editor:auto".into(),
            kind: OriginKind::InstrucaoInterna,
            source: OriginSource::Embutida,
            revision: "aaaaaaaaaaaaaaaa".into(),
            project: Some(win_path.into()),
            reason: reason::PADRAO_EMBUTIDO.into(),
            discarded: Vec::new(),
        },
        InstructionOrigin {
            id: "guia-local".into(),
            kind: OriginKind::Skill,
            source: OriginSource::Importada,
            revision: "0123456789abcdef".into(),
            project: Some("Alpha".into()),
            reason: reason::SKILL_ATIVA.into(),
            discarded: vec![DiscardedOrigin {
                id: "guia-local".into(),
                source: OriginSource::Importada,
                reason: reason::VERSAO_ANTERIOR.into(),
            }],
        },
        InstructionOrigin {
            id: "r-global".into(),
            kind: OriginKind::AlteracaoUsuario,
            source: OriginSource::Usuario,
            revision: "1122334455667788".into(),
            project: None,
            reason: reason::REGRA_GLOBAL.into(),
            discarded: Vec::new(),
        },
    ];
    origins.extend(resolved.origins);

    for lang in [Lang::PtBr, Lang::En] {
        let l = L(lang);
        let vm = build_origins_view_model(l, &origins);
        // 4 ativos (interna, skill importada, alteração do usuário, regra do projeto) e 1 indisponível fora dos ativos.
        assert_eq!(vm.active.len(), 4);
        assert_eq!(vm.unavailable_lines.len(), 1);

        let all_screen_text = vm
            .active
            .iter()
            .flat_map(|c| {
                [
                    c.id.clone(),
                    c.kind_label.to_string(),
                    c.source_label.to_string(),
                    c.reason_label.clone(),
                ]
                .into_iter()
                .chain(c.revision_line.clone())
                .chain(c.project_line.clone())
                .chain(c.discarded_lines.clone())
            })
            .chain(vm.unavailable_lines.clone())
            .collect::<Vec<_>>()
            .join("\n");

        assert!(
            !all_screen_text.to_ascii_lowercase().contains(r"c:\users"),
            "vazou caminho Windows na tela ({lang:?}): {all_screen_text}"
        );
        assert!(
            !all_screen_text.contains("/home/pessoa"),
            "vazou caminho Unix na tela ({lang:?}): {all_screen_text}"
        );
        assert!(
            !all_screen_text.contains(secret_token),
            "vazou credencial na tela ({lang:?}): {all_screen_text}"
        );
        assert!(
            !all_screen_text.contains(secret_body),
            "vazou corpo na tela ({lang:?}): {all_screen_text}"
        );
        assert!(all_screen_text.contains("meu-projeto"));
        assert!(vm.unavailable_lines[0].contains("removido.md"));
        assert!(
            !all_screen_text.contains('{') && !all_screen_text.contains('}'),
            "placeholder sem substituição em {lang:?}: {all_screen_text}"
        );
        assert_ne!(vm.active[0].kind_label, vm.active[1].kind_label);
        assert_ne!(vm.active[1].kind_label, vm.active[2].kind_label);
        assert_ne!(vm.active[2].kind_label, vm.active[3].kind_label);
    }

    // Todos os códigos de motivo traduzem nos dois idiomas sem cair em chave crua.
    for code in [
        reason::PADRAO_EMBUTIDO,
        reason::ESTRUTURA_SELECIONADA,
        reason::SKILL_ATIVA,
        reason::VERSAO_FIXADA,
        reason::REGRA_PROJETO,
        reason::REGRA_GLOBAL,
        reason::ALTERACAO_USUARIO,
        reason::FONTE_INDISPONIVEL,
        reason::ARQUIVO_REMOVIDO,
        reason::VERSAO_ANTERIOR,
        reason::VERSAO_MAIS_NOVA_IGNORADA,
        reason::DESATIVADA,
        reason::OUTRO_PROJETO,
        reason::INCOMPATIVEL,
    ] {
        for lang in [Lang::PtBr, Lang::En] {
            let l = L(lang);
            let text = origin_reason_label(l, code);
            let fallback = l.f("ui.origins_reason_outro", &[("code", code)]);
            assert!(
                !text.is_empty() && text != fallback && !text.contains('{'),
                "{code} em {lang:?}: {text}"
            );
        }
    }
}

#[test]
fn tokenizer_labels_map_to_plain_model_names_and_keep_wire_hints() {
    use promptlens_core::tokens::TokenEncoding;

    assert_eq!(
        tokenizer_label_key(TokenEncoding::O200kBase),
        "ui.tokenizer_o200k_label"
    );
    assert_eq!(
        tokenizer_label_key(TokenEncoding::Cl100kBase),
        "ui.tokenizer_cl100k_label"
    );
    assert_eq!(tokenizer_wire_hint(TokenEncoding::O200kBase), "o200k_base");
    assert_eq!(
        tokenizer_wire_hint(TokenEncoding::Cl100kBase),
        "cl100k_base"
    );

    let en = L(Lang::En);
    assert_eq!(
        en.t(tokenizer_label_key(TokenEncoding::O200kBase)),
        "GPT-4o / o-series"
    );
    assert_eq!(
        en.t(tokenizer_label_key(TokenEncoding::Cl100kBase)),
        "GPT-4 / Legacy"
    );

    let pt = L(Lang::PtBr);
    assert_eq!(
        pt.t(tokenizer_label_key(TokenEncoding::O200kBase)),
        "GPT-4o / série o"
    );
    assert_eq!(
        pt.t(tokenizer_label_key(TokenEncoding::Cl100kBase)),
        "GPT-4 / Legado"
    );
}

#[test]
fn token_tree_visibility_requires_both_toggle_and_payload() {
    assert!(!should_show_token_tree(false, false));
    assert!(!should_show_token_tree(false, true));
    assert!(!should_show_token_tree(true, false));
    assert!(should_show_token_tree(true, true));
}

#[test]
fn flatten_token_tree_rows_filters_thresholds_and_collapsed_dirs_by_reference() {
    use promptlens_core::context::TokenTreeNode;
    use std::collections::HashSet;

    let leaf_tiny = TokenTreeNode {
        name: "tiny.rs".into(),
        path: "src/tiny.rs".into(),
        is_dir: false,
        tokens: 50,
        chars: 200,
        file_count: 1,
        children: Vec::new(),
    };
    let leaf_medium = TokenTreeNode {
        name: "medium.rs".into(),
        path: "src/medium.rs".into(),
        is_dir: false,
        tokens: 250,
        chars: 1_000,
        file_count: 1,
        children: Vec::new(),
    };
    let leaf_large = TokenTreeNode {
        name: "large.rs".into(),
        path: "src/large.rs".into(),
        is_dir: false,
        tokens: 700,
        chars: 2_800,
        file_count: 1,
        children: Vec::new(),
    };
    let dir_src = TokenTreeNode {
        name: "src".into(),
        path: "src".into(),
        is_dir: true,
        tokens: 1_000,
        chars: 4_000,
        file_count: 3,
        children: vec![leaf_tiny, leaf_medium, leaf_large],
    };
    let dir_docs = TokenTreeNode {
        name: "docs".into(),
        path: "docs".into(),
        is_dir: true,
        tokens: 1_200,
        chars: 4_800,
        file_count: 1,
        children: vec![TokenTreeNode {
            name: "guide.md".into(),
            path: "docs/guide.md".into(),
            is_dir: false,
            tokens: 1_200,
            chars: 4_800,
            file_count: 1,
            children: Vec::new(),
        }],
    };
    let root = TokenTreeNode {
        name: "root".into(),
        path: String::new(),
        is_dir: true,
        tokens: 2_200,
        chars: 8_800,
        file_count: 4,
        children: vec![dir_src, dir_docs],
    };

    let empty_collapsed = HashSet::new();

    // Threshold 0 includes every node and borrows directly from `root`.
    let mut rows_0 = Vec::new();
    context_preview::flatten_token_tree_rows(&root, 0, 0, &empty_collapsed, &mut rows_0);
    let paths_0: Vec<(&str, usize)> = rows_0.iter().map(|(n, d)| (n.path.as_str(), *d)).collect();
    assert_eq!(
        paths_0,
        vec![
            ("src", 0),
            ("src/tiny.rs", 1),
            ("src/medium.rs", 1),
            ("src/large.rs", 1),
            ("docs", 0),
            ("docs/guide.md", 1),
        ]
    );
    assert!(std::ptr::eq(rows_0[0].0, &root.children[0]));
    assert!(std::ptr::eq(rows_0[1].0, &root.children[0].children[0]));

    // Threshold 100 omits tiny.rs (50t).
    let mut rows_100 = Vec::new();
    context_preview::flatten_token_tree_rows(&root, 0, 100, &empty_collapsed, &mut rows_100);
    let paths_100: Vec<&str> = rows_100.iter().map(|(n, _)| n.path.as_str()).collect();
    assert_eq!(
        paths_100,
        vec![
            "src",
            "src/medium.rs",
            "src/large.rs",
            "docs",
            "docs/guide.md"
        ]
    );

    // Threshold 500 omits tiny.rs (50t) and medium.rs (250t).
    let mut rows_500 = Vec::new();
    context_preview::flatten_token_tree_rows(&root, 0, 500, &empty_collapsed, &mut rows_500);
    let paths_500: Vec<&str> = rows_500.iter().map(|(n, _)| n.path.as_str()).collect();
    assert_eq!(
        paths_500,
        vec!["src", "src/large.rs", "docs", "docs/guide.md"]
    );

    // Threshold 1000 keeps dirs >= 1000 and docs/guide.md (1200t), omitting src leaves (< 1000t).
    let mut rows_1000 = Vec::new();
    context_preview::flatten_token_tree_rows(&root, 0, 1_000, &empty_collapsed, &mut rows_1000);
    let paths_1000: Vec<&str> = rows_1000.iter().map(|(n, _)| n.path.as_str()).collect();
    assert_eq!(paths_1000, vec!["src", "docs", "docs/guide.md"]);

    // Threshold above root.tokens yields no rows.
    let mut rows_high = Vec::new();
    context_preview::flatten_token_tree_rows(&root, 0, 5_000, &empty_collapsed, &mut rows_high);
    assert!(rows_high.is_empty());

    // Collapsing a directory hides its children while preserving the directory row itself.
    let collapsed = HashSet::from(["src".to_string()]);
    let mut rows_collapsed = Vec::new();
    context_preview::flatten_token_tree_rows(&root, 0, 0, &collapsed, &mut rows_collapsed);
    let paths_collapsed: Vec<(&str, usize)> = rows_collapsed
        .iter()
        .map(|(n, d)| (n.path.as_str(), *d))
        .collect();
    assert_eq!(
        paths_collapsed,
        vec![("src", 0), ("docs", 0), ("docs/guide.md", 1)]
    );
}
