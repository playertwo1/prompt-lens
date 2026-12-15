use crate::app::Pop;
use crate::state::AppState;
use crate::widgets::Ui;
use promptlens_core::fallback::ErrorClass;
use promptlens_core::prompts::Style;
use promptlens_core::quick::QuickPromptMatch;
use promptlens_core::storage::Project;

use super::popover_data::available_styles;
use super::popover_overlay::{
    PopoverFocusItem, PopoverFocusQueries, popover_focus_items, show_projects_empty,
};
use super::recovery::{RecoveryActionKind, recovery_actions_for_error};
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
fn available_styles_hides_custom_until_instructions_exist() {
    let mut s = AppState::new();
    assert!(!available_styles(&s).contains(&Style::Custom));
    s.settings.custom_instructions = "   \n  ".into();
    assert!(!available_styles(&s).contains(&Style::Custom));
    s.settings.custom_instructions = "Always reply in bullet points.".into();
    assert!(available_styles(&s).contains(&Style::Custom));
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
