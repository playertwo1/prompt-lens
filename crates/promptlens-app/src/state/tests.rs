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
    // Os atalhos da V1 continuam nas mesmas abas; as novas usam 8, 9 e 0.
    assert_eq!(Tab::Agent.digit(), Some(7));
    assert_eq!(Tab::Projects.digit(), Some(0));
    assert_eq!(Tab::Tools.digit(), None);
    assert!(Tab::NAV.iter().all(|tab| tab.digit().is_some()));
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
        fidelity_context: None,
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
        fidelity_context: None,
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
        style: "balanced".into(),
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
        style: "balanced".into(),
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
            style: "balanced".into(),
            original_preview: "first".into(),
            pinned: false,
        },
        EntrySummary {
            id: 9,
            created_ms: 1500,
            project: Some("c:/work/app".into()),
            model: "gpt-4.1-mini".into(),
            style: "balanced".into(),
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
    /// O que o consumidor fez, na ordem. Um timer só dispara quando o teste usa o seu `Sender`.
    enum Step {
        Armed(Duration, async_channel::Sender<()>),
        Batch(Vec<StreamEvent>),
        Idle,
    }
    fn armed(step: Step, expected: Duration) -> async_channel::Sender<()> {
        match step {
            Step::Armed(dur, fire) => {
                assert_eq!(dur, expected);
                fire
            }
            Step::Batch(batch) => panic!("lote inesperado: {batch:?}"),
            Step::Idle => panic!("tique inesperado"),
        }
    }
    fn batch(step: Step) -> Vec<StreamEvent> {
        match step {
            Step::Batch(batch) => batch,
            _ => panic!("esperava um lote"),
        }
    }
    let rt = promptlens_core::runtime::shared();
    rt.block_on(async {
        let (tx, rx) = stream_channel();
        let (steps_tx, steps) = async_channel::unbounded::<Step>();
        let actions_tx = steps_tx.clone();
        let consumer = rt.spawn(async move {
            drive_stream_consumer(
                rx,
                CancellationToken::new(),
                |dur| {
                    let (fire, fired) = async_channel::bounded::<()>(1);
                    let _ = steps_tx.try_send(Step::Armed(dur, fire));
                    async move {
                        // Timer descartado pelo teste fica pendente, como um relógio que não venceu.
                        if fired.recv().await.is_err() {
                            std::future::pending::<()>().await;
                        }
                    }
                },
                |action| {
                    let _ = actions_tx.try_send(match action {
                        StreamConsumerAction::Batch(batch) => Step::Batch(batch),
                        StreamConsumerAction::IdleTick => Step::Idle,
                    });
                    true
                },
            )
            .await;
        });
        // Se o consumidor terminar antes da hora, os canais fecham e o `recv` falha.
        let next = || async { steps.recv().await.expect("o consumidor terminou antes") };

        // Ocioso: só o relógio de 200 ms, e o tique rearma o mesmo relógio, nunca o de 30 ms.
        let idle = armed(next().await, STREAM_IDLE_CLOCK_CADENCE);
        idle.try_send(()).unwrap();
        assert!(matches!(next().await, Step::Idle));
        armed(next().await, STREAM_IDLE_CLOCK_CADENCE);

        // Started sai na hora, sem timer.
        let started = StreamEvent::Started {
            profile_id: "p1".into(),
            model: "m1".into(),
        };
        tx.send(started.clone()).unwrap();
        assert_eq!(batch(next().await), vec![started]);
        armed(next().await, STREAM_IDLE_CLOCK_CADENCE);

        // Deltas esperam o timer de 30 ms e saem juntos.
        tx.send(StreamEvent::Delta("Hel".into())).unwrap();
        armed(next().await, STREAM_BATCH_CADENCE);
        tx.send(StreamEvent::Delta("lo".into())).unwrap();
        let flush = armed(next().await, STREAM_BATCH_CADENCE);
        flush.try_send(()).unwrap();
        assert_eq!(
            batch(next().await),
            vec![StreamEvent::Delta("Hello".into())]
        );
        armed(next().await, STREAM_IDLE_CLOCK_CADENCE);

        drop(tx);
        consumer.await.unwrap();
        assert!(steps.recv().await.is_err(), "nada mais deveria acontecer");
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
        fidelity_context: None,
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
        fidelity_context: None,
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
        fidelity_context: None,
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
        models_revision: 0,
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
        style: "balanced".into(),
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
fn revalidation_disconnects_removed_global_and_disabled_workspace_mcp_servers() {
    use promptlens_core::tools_mcp::{
        McpConfigStore, McpServerConfig, McpServerScope, McpServerState, McpTransport,
    };
    use std::collections::{BTreeMap, BTreeSet};

    let mut state = AppState::new();
    let global_removed = McpServerConfig::new(
        "global:old",
        "Old Global",
        McpTransport::LocalRestricted,
        "npx -y @example/old",
    );
    let global_kept = McpServerConfig::new(
        "global:kept",
        "Kept Global",
        McpTransport::HttpsRemote,
        "https://kept.example.com/mcp",
    );
    state.agent.hydrate_mcp_config(McpConfigStore {
        global_servers: vec![global_removed, global_kept.clone()],
        disabled_workspace_servers: BTreeMap::new(),
    });
    let mut ws_disabled = McpServerConfig::new(
        "ws:disable-me",
        "Workspace Disable",
        McpTransport::LocalRestricted,
        "npx -y @example/ws",
    );
    ws_disabled.scope = McpServerScope::Project("proj-a".into());
    let mut ws_enabled = McpServerConfig::new(
        "ws:stay-on",
        "Workspace Stay",
        McpTransport::HttpsRemote,
        "https://ws.example.com/stay",
    );
    ws_enabled.scope = McpServerScope::Project("proj-a".into());
    state
        .agent
        .apply_workspace_mcp(promptlens_core::context::WorkspaceMcpDiscovery {
            servers: vec![ws_disabled, ws_enabled],
            warnings: Vec::new(),
        });
    assert!(state.mcp_connect_gens.is_empty());

    // 1) Unchanged mcp_config skips hydration and does not bump mcp_connect_gens.
    let gens = state.revalidation_gens();
    let unchanged_store = state.agent.export_mcp_config_store();
    let (effects, _, _) = state.apply_revalidation_delta(
        gens,
        RevalidationDelta {
            mcp_config: Some(unchanged_store),
            ..Default::default()
        },
    );
    assert!(!effects.changed);
    assert!(state.mcp_connect_gens.is_empty());

    // 2) Stale mcp_config_gen skips hydration and does not bump mcp_connect_gens.
    let stale_gens = state.revalidation_gens();
    state.mcp_config_gen = state.mcp_config_gen.wrapping_add(1);
    let (effects, _, _) = state.apply_revalidation_delta(
        stale_gens,
        RevalidationDelta {
            mcp_config: Some(McpConfigStore::default()),
            ..Default::default()
        },
    );
    assert!(!effects.changed);
    assert!(state.mcp_connect_gens.is_empty());

    // 3) Matching mcp_config_gen with changed config bumps mcp_connect_gens for removed/replaced
    //    global servers and newly disabled workspace servers, leaving enabled workspace untouched.
    let current_gens = state.revalidation_gens();
    let mut disabled_map = BTreeMap::new();
    disabled_map.insert(
        "proj-a".to_owned(),
        BTreeSet::from(["ws:disable-me".to_owned()]),
    );
    let (effects, _, _) = state.apply_revalidation_delta(
        current_gens,
        RevalidationDelta {
            mcp_config: Some(McpConfigStore {
                global_servers: vec![global_kept],
                disabled_workspace_servers: disabled_map,
            }),
            ..Default::default()
        },
    );
    assert!(effects.changed);
    assert_eq!(state.mcp_connect_gens.get("global:old"), Some(&1));
    assert_eq!(state.mcp_connect_gens.get("global:kept"), Some(&1));
    assert_eq!(state.mcp_connect_gens.get("ws:disable-me"), Some(&1));
    assert_eq!(state.mcp_connect_gens.get("ws:stay-on"), None);
    assert_eq!(
        state.agent.mcp_catalog().state("ws:disable-me"),
        Some(McpServerState::Disabled)
    );
}

#[test]
fn apply_snapshot_fields_skips_disconnect_on_cold_start_and_disconnects_on_rehydration() {
    use promptlens_core::tools_mcp::{McpConfigStore, McpServerConfig, McpTransport};
    use std::collections::BTreeMap;

    let empty_snapshot = |mcp_config: McpConfigStore| Snapshot {
        settings: Settings::default(),
        prefs: Prefs::default(),
        projects: Vec::new(),
        project_filters: BTreeMap::new(),
        profiles: Vec::new(),
        rules: Vec::new(),
        structures: Vec::new(),
        eval_cases: Vec::new(),
        quick: QuickLibrary::default(),
        clis: Vec::new(),
        telemetry: Telemetry::default(),
        mcp_config,
        key_sources: HashMap::new(),
        detected_env_vars: Vec::new(),
        history_count: 0,
        warnings: Vec::new(),
    };

    let mut state = AppState::new();
    let server = McpServerConfig::new(
        "global:snap",
        "Snap Server",
        McpTransport::HttpsRemote,
        "https://snap.example.com/mcp",
    );
    let cold_snap = empty_snapshot(McpConfigStore {
        global_servers: vec![server],
        disabled_workspace_servers: BTreeMap::new(),
    });
    let _ = state.apply_snapshot_fields(cold_snap);
    assert!(
        state.mcp_connect_gens.is_empty(),
        "cold start with empty catalog should not bump mcp_connect_gens"
    );

    // Re-hydrating a snapshot clears previous global servers and disconnects them.
    let _ = state.apply_snapshot_fields(empty_snapshot(McpConfigStore::default()));
    assert_eq!(state.mcp_connect_gens.get("global:snap"), Some(&1));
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
        fidelity_context: None,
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
        fidelity_context: None,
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
    assert_eq!(restored.agent.project_key, "c:/work/demo");
    assert_eq!(restored.agent.session_id, "project:c:/work/demo");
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
        style: "balanced".into(),
        original_preview: "app prompt".into(),
        pinned: false,
    };
    let api_row = EntrySummary {
        id: 2,
        created_ms: 200,
        project: Some("c:/work/api".into()),
        model: "claude-sonnet-4".into(),
        style: "balanced".into(),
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
fn async_commit_retains_pinned_rows_and_selection() {
    let mut state = AppState::new();
    let pinned_row = EntrySummary {
        id: 1,
        created_ms: 100,
        project: Some("c:/work/app".into()),
        model: "gpt-4o".into(),
        style: "balanced".into(),
        original_preview: "pinned prompt".into(),
        pinned: true,
    };
    let unpinned_row = EntrySummary {
        id: 2,
        created_ms: 200,
        project: Some("c:/work/app".into()),
        model: "gpt-4o".into(),
        style: "balanced".into(),
        original_preview: "unpinned prompt".into(),
        pinned: false,
    };
    state.replace_history_page(vec![pinned_row.clone(), unpinned_row.clone()], false);
    state.history_selected = Some(1);
    state.history_detail = Some(Entry {
        id: 1,
        created_ms: 100,
        project: Some("c:/work/app".into()),
        model: "gpt-4o".into(),
        profile_id: "p1".into(),
        style: "balanced".into(),
        original: "pinned prompt".into(),
        enhanced: "Pinned prompt.".into(),
        duration_ms: 10,
        pinned: true,
    });
    state.history_count = 2;
    state.history_match_count = 2;

    assert!(state.stage_history_clear().is_some());
    let pending = state.pending_history_clear.take().unwrap();
    // prev_history includes pinned_row, so prev_ids also contains its ID.
    assert!(pending.prev_history.iter().any(|e| e.id == 1 && e.pinned));

    // Simulate UI list still showing both rows when async commit finishes.
    state.replace_history_page(vec![pinned_row, unpinned_row], false);
    state.history_selected = Some(1);

    let effects = state.apply_committed_history_clear(&pending, 1, 1);
    assert!(!effects.needs_refresh);
    assert_eq!(effects.needs_detail, None);
    assert_eq!(state.history.len(), 1);
    assert_eq!(state.history[0].id, 1);
    assert!(state.history[0].pinned);
    assert_eq!(state.history_selected, Some(1));
    assert_eq!(state.history_detail.as_ref().map(|d| d.id), Some(1));
    assert_eq!(state.history_count, 1);
    assert_eq!(state.history_match_count, 1);
}

#[test]
fn async_commit_reconciles_style_scoped_clear() {
    let mut state = AppState::new();
    let concise_row = EntrySummary {
        id: 1,
        created_ms: 100,
        project: Some("c:/work/app".into()),
        model: "gpt-4o".into(),
        style: "concise".into(),
        original_preview: "concise prompt".into(),
        pinned: false,
    };
    let detailed_row = EntrySummary {
        id: 2,
        created_ms: 200,
        project: Some("c:/work/app".into()),
        model: "gpt-4o".into(),
        style: "detailed".into(),
        original_preview: "detailed prompt".into(),
        pinned: false,
    };
    let concise_other_row = EntrySummary {
        id: 3,
        created_ms: 300,
        project: Some("c:/work/api".into()),
        model: "claude-sonnet-4".into(),
        style: "concise".into(),
        original_preview: "concise api prompt".into(),
        pinned: false,
    };
    state.history_style = Some("concise".into());
    state.replace_history_page(vec![concise_row.clone()], false);
    state.history_selected = Some(1);
    state.history_count = 3;
    state.history_match_count = 2;

    assert!(state.stage_history_clear().is_some());
    let mut pending = state.pending_history_clear.take().unwrap();
    // Simulate DB max_id covering all 3 seeded rows at stage time.
    pending.max_id = Some(3);

    // User switches filter to unfiltered before async commit returns.
    state.history_style = None;
    state.replace_history_page(
        vec![concise_row, detailed_row.clone(), concise_other_row],
        false,
    );
    state.history_selected = Some(1);

    let effects = state.apply_committed_history_clear(&pending, 2, 1);
    assert!(!effects.needs_refresh);
    assert_eq!(effects.needs_detail, Some(2));
    assert_eq!(state.history.len(), 1);
    assert_eq!(state.history[0].id, 2);
    assert_eq!(state.history[0].style, "detailed");
    assert_eq!(state.history_selected, Some(2));
    assert_eq!(state.history_count, 1);
    assert_eq!(state.history_match_count, 1);
}

#[test]
fn async_commit_retains_entries_newer_than_max_id() {
    let mut state = AppState::new();
    let old_row = EntrySummary {
        id: 10,
        created_ms: 100,
        project: Some("c:/work/app".into()),
        model: "gpt-4o".into(),
        style: "balanced".into(),
        original_preview: "old prompt".into(),
        pinned: false,
    };
    let newer_row = EntrySummary {
        id: 11,
        created_ms: 200,
        project: Some("c:/work/app".into()),
        model: "gpt-4o".into(),
        style: "balanced".into(),
        original_preview: "newer prompt".into(),
        pinned: false,
    };
    state.replace_history_page(vec![old_row.clone()], false);
    state.history_selected = Some(10);
    state.history_count = 1;
    state.history_match_count = 1;

    assert!(state.stage_history_clear().is_some());
    let pending = state.pending_history_clear.take().unwrap();
    assert_eq!(pending.max_id, Some(10));

    // Both old_row and newer_row are in memory when the unscoped commit finishes.
    state.replace_history_page(vec![newer_row, old_row], false);
    state.history_selected = Some(11);

    let effects = state.apply_committed_history_clear(&pending, 1, 1);
    assert!(!effects.needs_refresh);
    assert_eq!(effects.needs_detail, None);
    assert_eq!(state.history.len(), 1);
    assert_eq!(state.history[0].id, 11);
    assert_eq!(state.history_selected, Some(11));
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
            style: "balanced".into(),
            original_preview: "first".into(),
            pinned: false,
        },
        EntrySummary {
            id: 20,
            created_ms: 200,
            project: Some("c:/work/b".into()),
            model: "gpt-4o".into(),
            style: "balanced".into(),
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
            style: "balanced".into(),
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
        ingest_attachment_bytes(&storage, "paste.png", PNG, state.attached_image_count()).unwrap();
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
    let race_b = ingest_attachment_paths(&storage, &[txt.clone(), p4], existing_at_start).unwrap();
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
    let big_err =
        ingest_attachment_paths(&storage, &[oversized], state.attached_image_count()).unwrap_err();
    assert!(matches!(big_err, AttachmentError::TooLarge { .. }));
    assert_eq!(
        std::fs::read_dir(storage.attachments_dir())
            .unwrap()
            .count(),
        count_before
    );

    let _ = std::fs::remove_dir_all(&dir);
}

pub(super) fn run_headless_gpui_test<F, Fut>(f: F)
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
fn delete_history_preserves_post_stage_inserts_and_sets_barrier() {
    let (dir, storage) = make_test_storage("delete-max-id");
    let h = storage.history().unwrap();
    let id_a = seed_history_entry(&h, Some("c:/work/app"), "old app prompt", 100);
    let id_b = seed_history_entry(&h, Some("c:/work/api"), "api prompt 1", 200);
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
                assert_eq!(
                    state.pending_history_clear.as_ref().and_then(|p| p.max_id),
                    Some(id_b)
                );

                // Switch visible list to api entries while app clear is pending.
                state.history_project = Some("c:/work/api".into());
                let q_api = state.current_history_query();
                state.history = h.search_summaries(&q_api).unwrap();
                state.history_match_count = state.history.len() as i64;
                state
            })
        });

        // Insert a newer matching app prompt AFTER staging the clear.
        let id_new_app = {
            let h = backend_check.storage.history().unwrap();
            seed_history_entry(&h, Some("c:/work/app"), "post-stage app prompt", 300)
        };
        assert!(id_new_app > id_b);
        assert!(id_a < id_new_app);

        cx.update(|cx| {
            entity.update(cx, |s, cx| s.delete_history(id_b, cx));
            let s = entity.read(cx);
            assert!(s.pending_history_clear.is_none());
            assert!(
                s.inflight_history_clear.is_some(),
                "delete_history must register HistoryClearBarrier during pending clear flush"
            );
        });

        crate::cache::await_history_clear_flushes(&mut cx).await;

        let h = backend_check.storage.history().unwrap();
        let remaining = h.search_summaries(&Query::default()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(
            remaining[0].id, id_new_app,
            "post-stage insert must survive delete_history pending clear flush"
        );
        cx.update(|cx| {
            assert!(entity.read(cx).inflight_history_clear.is_none());
        });
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_history_entry_flushes_pending_clear_off_ui_thread_and_orders_add() {
    let (dir, storage) = make_test_storage("save-off-ui");
    let h = storage.history().unwrap();
    let old_id = seed_history_entry(&h, Some("c:/work/app"), "old app prompt", 100);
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
                state.prefs.save_history = true;
                state.settings.style = "concise".into();
                state.history = h.search_summaries(&Query::default()).unwrap();
                state.history_count = h.count().unwrap();
                state.history_match_count = state.history_count;
                assert!(state.stage_history_clear().is_some());
                state
            })
        });

        let out = EnhanceOutput {
            text: "Enhanced post-clear prompt".into(),
            truncated: false,
            profile_id: Some("p1".into()),
            model: Some("gpt-4o".into()),
            bypassed: false,
            attempts: Vec::new(),
            ms: 42,
        };

        cx.update(|cx| {
            entity.update(cx, |s, cx| {
                s.save_history_entry(&out, "new saved prompt", cx);
            });
            let s = entity.read(cx);
            assert!(s.pending_history_clear.is_none());
            assert!(
                s.inflight_history_clear.is_some(),
                "save_history_entry must flush pending clear asynchronously via barrier"
            );
        });

        // Synchronous SQLite execution on the UI thread would already have deleted old_id.
        assert_eq!(
            backend_check.storage.history().unwrap().count().unwrap(),
            1,
            "save_history_entry must not flush pending clear synchronously on UI thread"
        );
        assert!(backend_check.storage.history().unwrap().get(old_id).is_ok());

        crate::cache::await_history_clear_flushes(&mut cx).await;

        let mut remaining = Vec::new();
        for _ in 0..200 {
            let h = backend_check.storage.history().unwrap();
            remaining = h.search_summaries(&Query::default()).unwrap();
            if remaining.len() == 1 && remaining[0].original_preview == "new saved prompt" {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].original_preview, "new saved prompt");
        assert_eq!(remaining[0].style, "concise");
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
            if let Some(task) = entity.update(cx, |s, cx| s.flush_pending_history_clear_async(cx)) {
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
fn apply_block_stores_omitted_context_and_clears_when_no_project_or_level_off() {
    use promptlens_core::context::{OmissionReason, OmittedItem};

    let omitted = vec![
        OmittedItem {
            id: "file:docs/arch.md".into(),
            kind: "file".into(),
            label: "docs/arch.md".into(),
            chars: 4_200,
            tokens: 1_050,
            reason: OmissionReason::BudgetExhausted,
        },
        OmittedItem {
            id: "tree".into(),
            kind: "tree".into(),
            label: "Project tree".into(),
            chars: 1_800,
            tokens: 450,
            reason: OmissionReason::InsufficientRemainingRoom,
        },
    ];
    let block = ContextBlock {
        omitted: omitted.clone(),
        level: Some(Level::Standard),
        ..Default::default()
    };

    let mut state = AppState::new();
    // Without an active project, omitted_context stays empty.
    state.apply_block(&block);
    assert!(state.omitted_context.is_empty());
    assert_eq!(state.omitted_context_chars(), 0);

    // With an active project and active level, omitted_context is populated.
    state.project = Some(Project {
        key: "prompt-lens".into(),
        path: "C:\\dev\\prompt-lens".into(),
        name: "prompt-lens".into(),
        pinned: false,
        last_used_ms: 0,
    });
    state.level = Level::Standard;
    state.apply_block(&block);
    assert_eq!(state.omitted_context, omitted);
    assert_eq!(state.omitted_context_chars(), 6_000);

    // Switching level to Off clears omitted_context on apply_block.
    state.level = Level::Off;
    state.apply_block(&block);
    assert!(state.omitted_context.is_empty());

    // Restoring level and receiving a Level::Off block also clears omitted_context.
    state.level = Level::Standard;
    state.apply_block(&block);
    assert_eq!(state.omitted_context.len(), 2);
    let off_block = ContextBlock {
        omitted,
        level: Some(Level::Off),
        ..Default::default()
    };
    state.apply_block(&off_block);
    assert!(state.omitted_context.is_empty());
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
        fidelity_context: None,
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
        fidelity_context: None,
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
        fidelity_context: None,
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
        fidelity_context: None,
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
        fidelity_context: None,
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
        QuickSel::CustomStyle("pr-review".into()),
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
    assert_eq!(state.agent.project_key, "proj-a");
    assert_eq!(state.agent.session_id, "project:proj-a");
}

#[test]
fn late_enhance_outcome_after_project_switch_routes_reply_to_originating_session() {
    let mut state = AppState::new();
    let proj_a = Project {
        key: "proj-a".into(),
        path: "C:/Work/ProjA".into(),
        name: "ProjA".into(),
        pinned: false,
        last_used_ms: 1,
    };
    let proj_b = Project {
        key: "proj-b".into(),
        path: "C:/Work/ProjB".into(),
        name: "ProjB".into(),
        pinned: false,
        last_used_ms: 2,
    };

    state.apply_select_project_state(Some(proj_a.clone()));
    state.agent.record_user_turn("Prompt de A");
    let (generation, _cancel) = state.begin_enhance_state("Prompt de A".into());
    assert!(state.advance_gathered_for_gen(generation, &ContextBlock::default()));

    // Switch to project B while enhancement for project A is still in flight.
    state.apply_select_project_state(Some(proj_b));
    assert_eq!(state.agent.project_key, "proj-b");
    assert_eq!(state.agent.turn_count(), 0);

    let outcome = RunOutcome {
        result: Ok(EnhanceOutput {
            text: "Resposta tardia de A".into(),
            truncated: false,
            profile_id: Some("p1".into()),
            model: Some("m1".into()),
            ms: 50,
            bypassed: false,
            attempts: Vec::new(),
        }),
        labels: HashMap::new(),
        prompt_secrets: 0,
        sent_prompt: "Prompt de A".into(),
        redactions: Vec::new(),
        redacted_files: Vec::new(),
        telemetry: None,
        dropped_attachments: Vec::new(),
        fidelity_context: None,
    };
    let out = state.apply_enhance_outcome(
        generation,
        &outcome,
        &ContextBlock::default(),
        "Prompt de A".into(),
        QuickSel::Auto,
        Lang::PtBr,
    );
    assert!(out.is_some());

    // Project B must not receive project A's late assistant reply.
    assert_eq!(state.agent.turn_count(), 0);

    // Switching back to project A restores both the user prompt and the late reply.
    state.apply_select_project_state(Some(proj_a));
    assert_eq!(state.agent.turn_count(), 2);
    let restored_turns: Vec<String> = state
        .agent
        .with_turns(|turns| turns.iter().map(|t| t.content.clone()).collect())
        .unwrap_or_default();
    assert_eq!(
        restored_turns,
        vec!["Prompt de A".to_owned(), "Resposta tardia de A".to_owned()]
    );
}

#[test]
fn select_project_isolates_agent_sessions_and_clears_transient_state() {
    let mut state = AppState::new();
    let proj_a = Project {
        key: "proj-a".into(),
        path: "C:/Work/ProjA".into(),
        name: "ProjA".into(),
        pinned: false,
        last_used_ms: 1,
    };
    let proj_b = Project {
        key: "proj-b".into(),
        path: "C:/Work/ProjB".into(),
        name: "ProjB".into(),
        pinned: false,
        last_used_ms: 2,
    };

    state.apply_select_project_state(Some(proj_a.clone()));
    let session_a = state.agent.session_id.clone();
    state.agent.record_user_turn("Prompt secreto do Projeto A");
    let active_a = state
        .agent
        .begin_assistant_turn("")
        .expect("begin active assistant turn in proj-a");
    assert!(
        state
            .agent
            .append_active_turn_chunk(&active_a, "Resposta exclusiva do Projeto A")
    );
    let handoff_a = state.agent.build_sanitized_handoff(Lang::PtBr);
    assert!(handoff_a.contains("Prompt secreto do Projeto A"));
    assert_eq!(state.agent.turn_count(), 2);
    assert!(state.agent.last_handoff_preview.is_some());
    assert_eq!(state.agent.active_turn_id(), Some(active_a.turn_id));
    assert!(state.agent.has_active_turn());

    // Switching to Project B must isolate session ID, turns, active_turn_id, and handoff preview.
    state.apply_select_project_state(Some(proj_b));
    assert_ne!(state.agent.session_id, session_a);
    assert_eq!(state.agent.project_key, "proj-b");
    assert_eq!(state.agent.turn_count(), 0);
    assert_eq!(state.agent.active_turn_id(), None);
    assert!(!state.agent.has_active_turn());
    assert_eq!(state.agent.last_handoff_preview, None);

    let handoff_b_empty = state.agent.build_sanitized_handoff(Lang::PtBr);
    assert!(!handoff_b_empty.contains("Projeto A"));

    state.agent.record_user_turn("Prompt do Projeto B");
    let handoff_b = state.agent.build_sanitized_handoff(Lang::PtBr);
    assert!(handoff_b.contains("Prompt do Projeto B"));
    assert!(!handoff_b.contains("Projeto A"));

    // Completing Project A's active turn while Project B is selected updates only Project A.
    assert!(
        state
            .agent
            .complete_active_turn(&active_a, "Resposta exclusiva do Projeto A")
    );

    // Switching back to Project A restores Project A's turns without Project B's turns.
    state.apply_select_project_state(Some(proj_a));
    assert_eq!(state.agent.session_id, session_a);
    assert_eq!(state.agent.turn_count(), 2);
    assert_eq!(state.agent.active_turn_id(), None);
    assert!(!state.agent.has_active_turn());
    assert_eq!(state.agent.last_handoff_preview, None);
    let restored_a: Vec<String> = state
        .agent
        .with_turns(|turns| turns.iter().map(|t| t.content.clone()).collect())
        .unwrap_or_default();
    assert_eq!(
        restored_a,
        vec![
            "Prompt secreto do Projeto A".to_owned(),
            "Resposta exclusiva do Projeto A".to_owned(),
        ]
    );
}

#[test]
fn enhance_lifecycle_opens_streams_and_completes_active_agent_turn() {
    use promptlens_core::agent_session::TurnState;

    let mut state = AppState::new();
    state.agent.record_user_turn("Melhorar este prompt");
    let (generation, _cancel) = state.begin_enhance_state("Melhorar este prompt".into());
    assert!(state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Pending, String::new()))
    );

    assert!(state.advance_gathered_for_gen(generation, &ContextBlock::default()));
    assert!(state.apply_stream_events(
        generation,
        &[
            StreamEvent::Started {
                profile_id: "p1".into(),
                model: "m1".into(),
            },
            StreamEvent::Delta("Primeira ".into()),
            StreamEvent::Delta("parte".into()),
        ],
    ));
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Streaming, "Primeira parte".to_owned()))
    );

    // Simulate fallback reset: active turn content must clear immediately before retry chunks.
    assert!(state.apply_stream_events(generation, &[StreamEvent::Reset]));
    assert!(state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Pending, String::new()))
    );
    assert!(state.apply_stream_events(
        generation,
        &[
            StreamEvent::Started {
                profile_id: "p2".into(),
                model: "m2".into(),
            },
            StreamEvent::Delta("Tentativa 2".into()),
        ],
    ));
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Streaming, "Tentativa 2".to_owned()))
    );
    let outcome = RunOutcome {
        result: Ok(EnhanceOutput {
            text: "Texto final consolidado".into(),
            truncated: false,
            profile_id: Some("p2".into()),
            model: Some("m2".into()),
            ms: 42,
            bypassed: false,
            attempts: Vec::new(),
        }),
        labels: HashMap::new(),
        prompt_secrets: 0,
        sent_prompt: "Melhorar este prompt".into(),
        redactions: Vec::new(),
        redacted_files: Vec::new(),
        telemetry: None,
        dropped_attachments: Vec::new(),
        fidelity_context: None,
    };
    assert!(
        state
            .apply_enhance_outcome(
                generation,
                &outcome,
                &ContextBlock::default(),
                "Melhorar este prompt".into(),
                QuickSel::Auto,
                Lang::PtBr,
            )
            .is_some()
    );
    assert!(!state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Completed, "Texto final consolidado".to_owned()))
    );
}

#[test]
fn stream_reset_clears_aborted_chunks_before_failure_and_cancellation() {
    use promptlens_core::agent_session::TurnState;
    use promptlens_core::error::{ErrorCode, LlmError};
    use promptlens_core::pipeline::EnhanceError;

    // Case 1: Failure immediately after StreamEvent::Reset must not retain aborted attempt chunks.
    let mut state = AppState::new();
    let (generation, _cancel) = state.begin_enhance_state("Prompt falha apos reset".into());
    assert!(state.advance_gathered_for_gen(generation, &ContextBlock::default()));
    assert!(state.apply_stream_events(
        generation,
        &[
            StreamEvent::Started {
                profile_id: "p1".into(),
                model: "m1".into(),
            },
            StreamEvent::Delta("Trecho abortado".into()),
        ],
    ));
    assert!(state.apply_stream_events(generation, &[StreamEvent::Reset]));
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Pending, String::new()))
    );

    let failed_outcome = RunOutcome {
        result: Err(EnhanceError {
            error: LlmError::new(ErrorCode::ActionFailed, "error.network"),
            attempts: Vec::new(),
        }),
        labels: HashMap::new(),
        prompt_secrets: 0,
        sent_prompt: "Prompt falha apos reset".into(),
        redactions: Vec::new(),
        redacted_files: Vec::new(),
        telemetry: None,
        dropped_attachments: Vec::new(),
        fidelity_context: None,
    };
    assert!(
        state
            .apply_enhance_outcome(
                generation,
                &failed_outcome,
                &ContextBlock::default(),
                "Prompt falha apos reset".into(),
                QuickSel::Auto,
                Lang::PtBr,
            )
            .is_none()
    );
    assert!(!state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Failed, String::new()))
    );

    // Case 2: Cancellation after StreamEvent::Reset (even with self.stream == None) keeps turn empty.
    let (gen2, _cancel2) = state.begin_enhance_state("Prompt cancelado apos reset".into());
    assert!(state.advance_gathered_for_gen(gen2, &ContextBlock::default()));
    assert!(
        state.apply_stream_events(gen2, &[StreamEvent::Delta("Saida parcial abortada".into())],)
    );
    state.stream = None;
    assert!(state.apply_stream_events(gen2, &[StreamEvent::Reset]));
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Pending, String::new()))
    );

    state.begin_cancel_enhance();
    assert!(!state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Cancelled, String::new()))
    );
}

#[test]
fn begin_cancel_enhance_cancels_active_turn_and_ignores_late_events() {
    use promptlens_core::agent_session::TurnState;

    let mut state = AppState::new();
    state.agent.record_user_turn("Prompt cancelado");
    let (generation, cancel) = state.begin_enhance_state("Prompt cancelado".into());
    assert!(state.agent.has_active_turn());
    assert!(state.advance_gathered_for_gen(generation, &ContextBlock::default()));
    assert!(state.apply_stream_events(generation, &[StreamEvent::Delta("Parcial...".into())]));

    state.begin_cancel_enhance();
    assert!(cancel.is_cancelled());
    assert_eq!(state.phase, Phase::Cancelled);
    assert!(!state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Cancelled, "Parcial...".to_owned()))
    );

    // Late stream deltas and completion outcomes for the cancelled generation are ignored.
    assert!(!state.apply_stream_events(generation, &[StreamEvent::Delta(" tardio".into())]));
    let late_outcome = RunOutcome {
        result: Ok(EnhanceOutput {
            text: "Resposta tardia".into(),
            truncated: false,
            profile_id: Some("p1".into()),
            model: Some("m1".into()),
            ms: 10,
            bypassed: false,
            attempts: Vec::new(),
        }),
        labels: HashMap::new(),
        prompt_secrets: 0,
        sent_prompt: "Prompt cancelado".into(),
        redactions: Vec::new(),
        redacted_files: Vec::new(),
        telemetry: None,
        dropped_attachments: Vec::new(),
        fidelity_context: None,
    };
    assert!(
        state
            .apply_enhance_outcome(
                generation,
                &late_outcome,
                &ContextBlock::default(),
                "Prompt cancelado".into(),
                QuickSel::Auto,
                Lang::PtBr,
            )
            .is_none()
    );
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Cancelled, "Parcial...".to_owned()))
    );
}

#[test]
fn enhance_error_and_join_error_fail_active_turn() {
    use promptlens_core::agent_session::TurnState;
    use promptlens_core::error::{ErrorCode, LlmError};
    use promptlens_core::pipeline::EnhanceError;

    let mut state = AppState::new();
    let (gen1, _cancel1) = state.begin_enhance_state("Prompt com erro".into());
    assert!(state.agent.has_active_turn());
    assert!(state.advance_gathered_for_gen(gen1, &ContextBlock::default()));
    assert!(state.apply_stream_events(gen1, &[StreamEvent::Delta("Antes do erro".into())]));

    let failed_outcome = RunOutcome {
        result: Err(EnhanceError {
            error: LlmError::new(ErrorCode::Timeout, "timed out"),
            attempts: Vec::new(),
        }),
        labels: HashMap::new(),
        prompt_secrets: 0,
        sent_prompt: "Prompt com erro".into(),
        redactions: Vec::new(),
        redacted_files: Vec::new(),
        telemetry: None,
        dropped_attachments: Vec::new(),
        fidelity_context: None,
    };
    assert!(
        state
            .apply_enhance_outcome(
                gen1,
                &failed_outcome,
                &ContextBlock::default(),
                "Prompt com erro".into(),
                QuickSel::Auto,
                Lang::PtBr,
            )
            .is_none()
    );
    assert!(!state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Failed, "Antes do erro".to_owned()))
    );

    // Join errors also mark the active turn as Failed and clear active_turn_id.
    let (gen2, _cancel2) = state.begin_enhance_state("Prompt panic".into());
    assert!(state.agent.has_active_turn());
    assert!(state.apply_join_error_for_gen(gen2, "worker panicked".into()));
    assert!(!state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| t.state))
            .flatten(),
        Some(TurnState::Failed)
    );
}

#[test]
fn project_switch_during_active_enhance_tracks_and_cancels_originating_session() {
    use promptlens_core::agent_session::TurnState;

    let mut state = AppState::new();
    let proj_a = Project {
        key: "proj-a".into(),
        path: "C:/Work/ProjA".into(),
        name: "ProjA".into(),
        pinned: false,
        last_used_ms: 1,
    };
    let proj_b = Project {
        key: "proj-b".into(),
        path: "C:/Work/ProjB".into(),
        name: "ProjB".into(),
        pinned: false,
        last_used_ms: 2,
    };

    state.apply_select_project_state(Some(proj_a.clone()));
    state.agent.record_user_turn("Prompt A");
    let (generation, _cancel) = state.begin_enhance_state("Prompt A".into());
    assert!(state.agent.has_active_turn());
    assert!(state.advance_gathered_for_gen(generation, &ContextBlock::default()));

    // Switch to Project B while Project A's enhancement is streaming.
    state.apply_select_project_state(Some(proj_b.clone()));
    assert!(!state.agent.has_active_turn());
    assert_eq!(state.agent.turn_count(), 0);
    assert!(state.apply_stream_events(generation, &[StreamEvent::Delta("Chunk de A".into())]));
    assert_eq!(state.agent.turn_count(), 0);

    // Switching back to Project A while still in flight restores has_active_turn().
    state.apply_select_project_state(Some(proj_a.clone()));
    assert!(state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Streaming, "Chunk de A".to_owned()))
    );

    // Switch to Project B again and cancel the enhancement; only Project A's turn is cancelled.
    state.apply_select_project_state(Some(proj_b));
    assert!(!state.agent.has_active_turn());
    state.begin_cancel_enhance();
    assert_eq!(state.agent.turn_count(), 0);

    state.apply_select_project_state(Some(proj_a));
    assert!(!state.agent.has_active_turn());
    assert_eq!(
        state
            .agent
            .with_turns(|turns| turns.back().map(|t| (t.state, t.content.clone())))
            .flatten(),
        Some((TurnState::Cancelled, "Chunk de A".to_owned()))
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
fn effective_ab_models_ignores_disabled_profiles_and_requires_two_enabled() {
    let mut state = AppState::new();
    let mut p_disabled = Profile::from_preset("p-disabled", "openai");
    p_disabled.enabled = false;
    let mut p_enabled_a = Profile::from_preset("p-enabled-a", "anthropic");
    p_enabled_a.enabled = true;
    let mut p_enabled_b = Profile::from_preset("p-enabled-b", "gemini");
    p_enabled_b.enabled = true;

    // Even when disabled profile is first and explicitly selected, only enabled profiles are chosen.
    state.profiles = vec![p_disabled.clone(), p_enabled_a.clone(), p_enabled_b.clone()];
    state.ab_model_a = Some("p-disabled".into());
    state.ab_model_b = Some("p-disabled".into());
    state.active_profile_override = Some("p-disabled".into());

    assert_eq!(
        state.effective_ab_models(),
        (Some("p-enabled-a".into()), Some("p-enabled-b".into()))
    );
    assert!(state.can_start_ab_compare());

    // Fewer than two enabled profiles (1 enabled + 1 disabled) -> (Some(_), None) and cannot start.
    state.profiles = vec![p_disabled.clone(), p_enabled_a];
    state.ab_model_a = None;
    state.ab_model_b = None;
    assert_eq!(
        state.effective_ab_models(),
        (Some("p-enabled-a".into()), None)
    );
    assert!(!state.can_start_ab_compare());

    // Zero enabled profiles -> (None, None) and cannot start.
    let mut p_disabled_2 = p_enabled_b;
    p_disabled_2.enabled = false;
    state.profiles = vec![p_disabled, p_disabled_2];
    assert_eq!(state.effective_ab_models(), (None, None));
    assert!(!state.can_start_ab_compare());
}

#[test]
fn adopt_ab_slot_is_idempotent_persists_raw_model_id_and_allows_switching_slot() {
    let (dir, storage) = make_test_storage("ab-adopt-idempotent");
    let backend = Backend::for_test(storage);
    let mut profile_a = Profile::from_preset("p-a", "openai");
    profile_a.label = "OpenAI Work (OpenAI)".into();
    profile_a.model = "gpt-4.1-mini".into();
    let expected_raw_a = promptlens_core::presets::effective_model(&profile_a);

    let mut profile_b = Profile::from_preset("p-b", "anthropic");
    profile_b.label = "Claude Fast (Anthropic)".into();
    profile_b.model = "claude-3-5-haiku-latest".into();
    let expected_raw_b = promptlens_core::presets::effective_model(&profile_b);

    let backend_for_test = backend.clone();
    let expected_raw_a_check = expected_raw_a.clone();
    let expected_raw_b_check = expected_raw_b.clone();

    run_headless_gpui_test(move |mut cx| async move {
        let state = cx.new(|_| {
            let mut s = AppState::new();
            s.backend = Some(backend_for_test.clone());
            s.prefs.save_history = true;
            s.profiles = vec![profile_a.clone(), profile_b.clone()];
            s.result = Some(Enhanced {
                text: "Prior result".into(),
                original: "Fix login bug".into(),
                model: "Prior Label".into(),
                profile_id: Some("p-prior".into()),
                ms: 50,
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
            s.ab_compare = Some(AbCompareState {
                generation: 1,
                mode: AbCompareMode::Models,
                original_prompt: "Fix login bug".into(),
                sent_prompt: "Fix login bug".into(),
                slot_a: AbSlot {
                    slot: AbSlotId::A,
                    profile_id: profile_a.id.clone(),
                    label: profile_a.label.clone(),
                    variant_label: String::new(),
                    quick: QuickSel::Auto,
                    phase: AbSlotPhase::Gathering,
                    cancel: CancellationToken::new(),
                },
                slot_b: AbSlot {
                    slot: AbSlotId::B,
                    profile_id: profile_b.id.clone(),
                    label: profile_b.label.clone(),
                    variant_label: String::new(),
                    quick: QuickSel::Auto,
                    phase: AbSlotPhase::Gathering,
                    cancel: CancellationToken::new(),
                },
                adopted: None,
                secrets: 0,
                masked_labels: vec![],
                redactions: vec![],
                dropped_attachments: vec![],
                gather_cancel: CancellationToken::new(),
                prepared: None,
                context_block: None,
                assertions: promptlens_core::eval_structure::OutputAssertions::default(),
                origins: vec![],
                skill_label: None,
                swarm_label: None,
            });
            s
        });

        let mut labels = HashMap::new();
        labels.insert(profile_a.id.clone(), profile_a.label.clone());
        labels.insert(profile_b.id.clone(), profile_b.label.clone());
        let block = ContextBlock::default();

        let outcome_a = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "Enhanced by A".into(),
                truncated: false,
                profile_id: Some(profile_a.id.clone()),
                model: Some(expected_raw_a.clone()),
                bypassed: false,
                attempts: vec![],
                ms: 120,
            }),
            labels: labels.clone(),
            prompt_secrets: 0,
            sent_prompt: "Fix login bug".into(),
            redactions: vec![],
            redacted_files: vec![],
            dropped_attachments: vec![],
            fidelity_context: None,
            telemetry: None,
        };
        let outcome_b = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "Enhanced by B".into(),
                truncated: false,
                profile_id: Some(profile_b.id.clone()),
                model: Some(expected_raw_b.clone()),
                bypassed: false,
                attempts: vec![],
                ms: 140,
            }),
            labels,
            prompt_secrets: 0,
            sent_prompt: "Fix login bug".into(),
            redactions: vec![],
            redacted_files: vec![],
            dropped_attachments: vec![],
            fidelity_context: None,
            telemetry: None,
        };

        state.update(&mut cx, |s, cx| {
            s.finish_ab_slot(
                1,
                AbSlotId::A,
                outcome_a,
                &block,
                "Fix login bug".into(),
                QuickSel::Auto,
                cx,
            );
            s.finish_ab_slot(
                1,
                AbSlotId::B,
                outcome_b,
                &block,
                "Fix login bug".into(),
                QuickSel::Auto,
                cx,
            );

            // UI display label stays preserved on Enhanced.model.
            let ab = s.ab_compare.as_ref().unwrap();
            match &ab.slot_a.phase {
                AbSlotPhase::Done {
                    enhanced,
                    raw_model,
                    ..
                } => {
                    assert_eq!(enhanced.model, "OpenAI Work (OpenAI)");
                    assert_eq!(raw_model.as_deref(), Some(expected_raw_a.as_str()));
                }
                other => panic!("expected Done for slot A, got {other:?}"),
            }

            // First adopt succeeds, records 1 undo entry.
            assert!(s.adopt_ab_slot(AbSlotId::A, cx));
            assert_eq!(s.undo.len(), 1);
            assert_eq!(s.ab_compare.as_ref().unwrap().adopted, Some(AbSlotId::A));

            // Second adopt on same slot is rejected without duplicating undo or history.
            assert!(!s.adopt_ab_slot(AbSlotId::A, cx));
            assert_eq!(s.undo.len(), 1);
        });

        // Wait for async SQLite write of slot A.
        let mut entries = Vec::new();
        for _ in 0..40 {
            entries = backend_for_test
                .storage
                .history()
                .unwrap()
                .search_entries(&promptlens_core::storage::history::Query::default())
                .unwrap();
            if !entries.is_empty() {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].model, expected_raw_a_check);
        assert_ne!(entries[0].model, "OpenAI Work (OpenAI)");

        // Switching adoption to slot B is still allowed.
        state.update(&mut cx, |s, cx| {
            assert!(s.adopt_ab_slot(AbSlotId::B, cx));
            assert_eq!(s.undo.len(), 2);
            assert_eq!(s.ab_compare.as_ref().unwrap().adopted, Some(AbSlotId::B));
        });

        let mut entries_after_b = Vec::new();
        for _ in 0..40 {
            entries_after_b = backend_for_test
                .storage
                .history()
                .unwrap()
                .search_entries(&promptlens_core::storage::history::Query::default())
                .unwrap();
            if entries_after_b.len() >= 2 {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }
        assert_eq!(entries_after_b.len(), 2);
        assert_eq!(entries_after_b[0].model, expected_raw_b_check);
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ab_compare_slots_have_independent_cancellation_tokens() {
    let token_a = CancellationToken::new();
    let token_b = CancellationToken::new();
    let mut ab = AbCompareState {
        generation: 1,
        mode: AbCompareMode::Models,
        original_prompt: "Original".into(),
        sent_prompt: "Original".into(),
        gather_cancel: CancellationToken::new(),
        slot_a: AbSlot {
            slot: AbSlotId::A,
            profile_id: "a".into(),
            label: "Model A".into(),
            variant_label: "Balanced".into(),
            quick: QuickSel::Auto,
            phase: AbSlotPhase::Gathering,
            cancel: token_a.clone(),
        },
        slot_b: AbSlot {
            slot: AbSlotId::B,
            profile_id: "b".into(),
            label: "Model B".into(),
            variant_label: "Balanced".into(),
            quick: QuickSel::Auto,
            phase: AbSlotPhase::Gathering,
            cancel: token_b.clone(),
        },
        adopted: None,
        secrets: 1,
        masked_labels: vec!["API key".into()],
        redactions: vec![],
        dropped_attachments: vec![],
        prepared: None,
        context_block: None,
        assertions: promptlens_core::eval_structure::OutputAssertions::default(),
        origins: vec![],
        skill_label: None,
        swarm_label: None,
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
fn can_start_ab_compare_supports_single_profile_in_style_and_structure_modes() {
    let mut state = AppState::new();
    let mut profile = Profile::from_preset("single-model", "openai");
    profile.label = "Claude Sonnet".into();
    state.profiles = vec![profile];

    // Models mode still requires 2 profiles.
    state.ab_mode = AbCompareMode::Models;
    assert!(!state.can_start_ab_compare());

    // Style mode works with 1 profile and picks two distinct default styles.
    state.ab_mode = AbCompareMode::Style;
    assert!(state.can_start_ab_compare());
    let (style_a, style_b) = state.effective_ab_styles();
    assert!(style_a.is_some());
    assert!(style_b.is_some());
    assert_ne!(style_a, style_b);

    // Structure mode works with 1 profile and picks two distinct default structures.
    state.ab_mode = AbCompareMode::Structure;
    assert!(state.can_start_ab_compare());
    let (struct_a, struct_b) = state.effective_ab_structures();
    assert!(struct_a.is_some());
    assert!(struct_b.is_some());
    assert_ne!(
        struct_a.as_ref().map(|s| s.id.as_str()),
        struct_b.as_ref().map(|s| s.id.as_str())
    );

    // With zero profiles, even variant modes cannot start.
    state.profiles.clear();
    assert!(!state.can_start_ab_compare());
    state.ab_mode = AbCompareMode::Style;
    assert!(!state.can_start_ab_compare());
}

#[test]
fn history_style_for_quick_preserves_slot_style_or_structure() {
    let mut state = AppState::new();
    state.settings.style = "balanced".into();
    assert_eq!(state.history_style_for_quick(&QuickSel::Auto), "balanced");
    assert_eq!(
        state.history_style_for_quick(&QuickSel::Style(Style::Bugfix)),
        "bugfix"
    );
    assert_eq!(
        state.history_style_for_quick(&QuickSel::Structure("spec".into())),
        "structure:spec"
    );
}

#[test]
fn classify_ab_slot_failure_populates_error_class_and_profile_id() {
    use promptlens_core::error::{ErrorCode, LlmError};
    use promptlens_core::fallback::{Attempt, ErrorClass};
    use promptlens_core::pipeline::EnhanceError;

    let mut labels = HashMap::new();
    labels.insert("prof-b".to_string(), "GPT-4o".to_string());

    let auth_err = EnhanceError {
        error: LlmError::new(ErrorCode::ActionFailed, "error.http_auth"),
        attempts: vec![Attempt {
            profile_id: "prof-b".into(),
            ok: false,
            error: Some("401 Unauthorized".into()),
            error_key: Some("error.http_auth".into()),
            detail: None,
            status: Some(401),
            retry_after_secs: None,
            class: Some(ErrorClass::Auth),
            ms: 120,
        }],
    };
    let phase = ab_compare::classify_ab_slot_failure(Lang::En, &auth_err, &labels, Some("prof-b"));
    match phase {
        AbSlotPhase::Failed {
            message,
            primary_class,
            failed_profile_id,
        } => {
            assert_eq!(primary_class, Some(ErrorClass::Auth));
            assert_eq!(failed_profile_id.as_deref(), Some("prof-b"));
            assert!(message.contains("GPT-4o"));
        }
        other => panic!("expected Failed, got {other:?}"),
    }

    let cancelled_err = EnhanceError {
        error: LlmError::new(ErrorCode::Cancelled, "error.cancelled"),
        attempts: vec![],
    };
    assert_eq!(
        ab_compare::classify_ab_slot_failure(Lang::En, &cancelled_err, &labels, Some("prof-b")),
        AbSlotPhase::Cancelled
    );

    let timeout_err = EnhanceError {
        error: LlmError::new(ErrorCode::Timeout, "error.model_timeout"),
        attempts: vec![],
    };
    match ab_compare::classify_ab_slot_failure(Lang::En, &timeout_err, &labels, Some("prof-b")) {
        AbSlotPhase::Failed {
            primary_class,
            failed_profile_id,
            ..
        } => {
            assert_eq!(primary_class, Some(ErrorClass::Timeout));
            assert_eq!(failed_profile_id.as_deref(), Some("prof-b"));
        }
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn adopt_ab_slot_state_is_idempotent_and_avoids_duplicate_undo() {
    let mut state = AppState::new();
    let make_enhanced = |text: &str, model: &str, pid: &str| Enhanced {
        text: text.into(),
        original: "Original prompt".into(),
        model: model.into(),
        profile_id: Some(pid.into()),
        ms: 320,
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
    };
    state.result = Some(make_enhanced("Prior result", "Prior", "p0"));
    state.ab_compare = Some(AbCompareState {
        generation: 1,
        mode: AbCompareMode::Models,
        original_prompt: "Original prompt".into(),
        sent_prompt: "Original prompt".into(),
        slot_a: AbSlot {
            slot: AbSlotId::A,
            profile_id: "pa".into(),
            label: "Claude Sonnet 4".into(),
            variant_label: "Balanced".into(),
            quick: QuickSel::Auto,
            phase: AbSlotPhase::Done {
                enhanced: Box::new(make_enhanced("Result A", "Claude Sonnet 4", "pa")),
                raw_model: Some("claude-sonnet-4".into()),
                assertion_report: None,
            },
            cancel: CancellationToken::new(),
        },
        slot_b: AbSlot {
            slot: AbSlotId::B,
            profile_id: "pb".into(),
            label: "GPT-4o".into(),
            variant_label: "Balanced".into(),
            quick: QuickSel::Auto,
            phase: AbSlotPhase::Done {
                enhanced: Box::new(make_enhanced("Result B", "GPT-4o", "pb")),
                raw_model: Some("gpt-4o".into()),
                assertion_report: None,
            },
            cancel: CancellationToken::new(),
        },
        adopted: None,
        secrets: 0,
        masked_labels: vec![],
        redactions: vec![],
        dropped_attachments: vec![],
        gather_cancel: CancellationToken::new(),
        prepared: None,
        context_block: None,
        assertions: promptlens_core::eval_structure::OutputAssertions::default(),
        origins: vec![],
        skill_label: None,
        swarm_label: None,
    });

    // First adoption of Slot A succeeds and records one undo entry.
    let first = state.adopt_ab_slot_state(AbSlotId::A);
    assert!(first.is_some());
    assert_eq!(state.undo.len(), 1);
    assert_eq!(
        state.ab_compare.as_ref().and_then(|ab| ab.adopted),
        Some(AbSlotId::A)
    );
    assert_eq!(
        state.result.as_ref().map(|r| r.text.as_str()),
        Some("Result A")
    );

    // Re-adopting Slot A is a no-op: returns None and does not push a duplicate undo entry.
    let second = state.adopt_ab_slot_state(AbSlotId::A);
    assert!(second.is_none());
    assert_eq!(state.undo.len(), 1);

    // Switching adoption to Slot B succeeds and pushes one new undo entry.
    let switch = state.adopt_ab_slot_state(AbSlotId::B);
    assert!(switch.is_some());
    assert_eq!(state.undo.len(), 2);
    assert_eq!(
        state.ab_compare.as_ref().and_then(|ab| ab.adopted),
        Some(AbSlotId::B)
    );
}

#[test]
fn is_enhance_or_ab_busy_covers_single_and_ab_flows() {
    let mut state = AppState::new();
    assert!(!state.is_enhance_or_ab_busy());

    state.phase = Phase::Calling;
    assert!(state.is_enhance_or_ab_busy());
    state.phase = Phase::Done;
    assert!(!state.is_enhance_or_ab_busy());

    state.ab_compare = Some(AbCompareState {
        generation: 1,
        mode: AbCompareMode::Models,
        original_prompt: "Original".into(),
        sent_prompt: "Original".into(),
        slot_a: AbSlot {
            slot: AbSlotId::A,
            profile_id: "a".into(),
            label: "A".into(),
            variant_label: "Balanced".into(),
            quick: QuickSel::Auto,
            phase: AbSlotPhase::Gathering,
            cancel: CancellationToken::new(),
        },
        slot_b: AbSlot {
            slot: AbSlotId::B,
            profile_id: "b".into(),
            label: "B".into(),
            variant_label: "Balanced".into(),
            quick: QuickSel::Auto,
            phase: AbSlotPhase::Cancelled,
            cancel: CancellationToken::new(),
        },
        adopted: None,
        secrets: 0,
        masked_labels: vec![],
        redactions: vec![],
        dropped_attachments: vec![],
        gather_cancel: CancellationToken::new(),
        prepared: None,
        context_block: None,
        assertions: promptlens_core::eval_structure::OutputAssertions::default(),
        origins: vec![],
        skill_label: None,
        swarm_label: None,
    });
    assert!(state.is_enhance_or_ab_busy());

    if let Some(ab) = &mut state.ab_compare {
        ab.slot_a.phase = AbSlotPhase::failed("err");
    }
    assert!(!state.is_enhance_or_ab_busy());
}

#[test]
fn effective_eval_structures_picks_two_built_ins_and_evaluates_offline() {
    let state = AppState::new();
    let (a, b) = state.effective_eval_structures();
    let a = a.expect("expected first built-in structure");
    let b = b.expect("expected second built-in structure");
    assert_ne!(a.id, b.id);
    let ctx = state.build_eval_context();
    let (rep_a, rep_b) =
        promptlens_core::eval_structure::compare_structures(&a, &b, &state.eval_cases, &ctx);
    assert_eq!(rep_a.cases.len(), state.eval_cases.len());
    assert_eq!(rep_b.cases.len(), state.eval_cases.len());
    assert!(rep_a.passed());
    assert!(rep_b.passed());
}

#[test]
fn build_eval_context_reflects_active_rules_agent_and_custom_instructions() {
    let mut state = AppState::new();
    state.settings.agent = Some("claude".to_string());
    state.settings.custom_instructions = "Sempre inclua plano de rollback".to_string();
    state.settings.output_language = "pt".to_string();
    state.rules = vec![
        promptlens_core::rules::Rule {
            id: "r1".into(),
            text: "Nunca usar unsafe em Rust".into(),
            enabled: true,
            scope: String::new(),
        },
        promptlens_core::rules::Rule {
            id: "r2".into(),
            text: "Regra desativada".into(),
            enabled: false,
            scope: String::new(),
        },
    ];
    let ctx = state.build_eval_context();
    assert_eq!(ctx.rules, vec!["Nunca usar unsafe em Rust".to_string()]);
    assert_eq!(ctx.agent.as_deref(), Some("claude"));
    assert_eq!(ctx.custom_instructions, "Sempre inclua plano de rollback");
    assert_eq!(ctx.output_language, "pt");
}

#[test]
fn start_ab_compare_stores_distinct_quick_per_slot_for_style_and_structure_modes() {
    let (dir, storage) = make_test_storage("ab-slot-quick");
    let backend = Backend::for_test(storage);
    let mut profile = Profile::from_preset("single-model", "openai");
    profile.enabled = true;

    let backend_for_test = backend.clone();
    run_headless_gpui_test(move |mut cx| async move {
        let state = cx.new(|_| {
            let mut s = AppState::new();
            s.backend = Some(backend_for_test.clone());
            s.profiles = vec![profile.clone()];
            s
        });

        // Style mode: slot_a and slot_b store their distinct styles regardless of composer quick.
        state.update(&mut cx, |s, cx| {
            s.quick = QuickSel::Auto;
            s.ab_mode = AbCompareMode::Style;
            s.ab_style_a = Some(Style::Bugfix);
            s.ab_style_b = Some(Style::Detailed);
            s.start_ab_compare("Fix login race condition".into(), cx);

            let ab = s.ab_compare.as_ref().expect("ab_compare should be active");
            assert_eq!(ab.slot_a.quick, QuickSel::Style(Style::Bugfix));
            assert_eq!(ab.slot_b.quick, QuickSel::Style(Style::Detailed));
            assert_ne!(ab.slot_a.quick, ab.slot_b.quick);
            s.dismiss_ab_compare(cx);
        });

        // Structure mode: slot_a and slot_b store their distinct structure IDs.
        state.update(&mut cx, |s, cx| {
            let (struct_a, struct_b) = s.effective_ab_structures();
            let struct_a = struct_a.expect("expected structure A");
            let struct_b = struct_b.expect("expected structure B");
            assert_ne!(struct_a.id, struct_b.id);

            s.quick = QuickSel::Style(Style::Concise);
            s.ab_mode = AbCompareMode::Structure;
            s.ab_struct_a = Some(struct_a.id.clone());
            s.ab_struct_b = Some(struct_b.id.clone());
            s.start_ab_compare("Design payment webhook".into(), cx);

            let ab = s.ab_compare.as_ref().expect("ab_compare should be active");
            assert_eq!(ab.slot_a.quick, QuickSel::Structure(struct_a.id.clone()));
            assert_eq!(ab.slot_b.quick, QuickSel::Structure(struct_b.id.clone()));
            assert_ne!(ab.slot_a.quick, ab.slot_b.quick);
            s.dismiss_ab_compare(cx);
        });
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn retry_ab_slot_preserves_slot_quick_for_adopt_ab_slot_state() {
    use std::io::{BufRead, Read, Write};

    let (dir, storage) = make_test_storage("ab-retry-quick");
    let backend = Backend::for_test(storage);

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        for _ in 0..2 {
            if let Ok((mut stream, _)) = listener.accept() {
                // Consome o pedido inteiro: no Windows, fechar com bytes não lidos
                // reseta a conexão antes de o cliente receber a resposta.
                let mut reader = std::io::BufReader::new(&stream);
                let mut content_length = 0;
                let mut line = String::new();
                while reader.read_line(&mut line).is_ok_and(|n| n > 0) && line != "\r\n" {
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        content_length = v.trim().parse().unwrap();
                    }
                    line.clear();
                }
                let _ = reader.read_exact(&mut vec![0u8; content_length]);
                let body = r#"{"id":"chatcmpl-test","choices":[{"message":{"role":"assistant","content":"Improved prompt after retry"},"finish_reason":"stop"}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        }
    });

    let mut profile = Profile::from_preset("local-model", "custom");
    profile.enabled = true;
    profile.base_url = format!("http://{addr}/v1");
    profile.model = "local-test-model".into();

    let rt = promptlens_core::runtime::shared();
    let prepared = Arc::new(
        rt.block_on(crate::engine::prepare_ab_job(
            crate::engine::AbRunJob {
                backend: backend.clone(),
                prompt: "Improve retry handling".into(),
                context: ContextBlock::default(),
                slot_a: crate::engine::AbSlotSpec {
                    profile_id: profile.id.clone(),
                    style: Style::Bugfix,
                    structure: None,
                },
                slot_b: crate::engine::AbSlotSpec {
                    profile_id: profile.id.clone(),
                    style: Style::Detailed,
                    structure: None,
                },
                target: promptlens_core::prompts::OptimizationTarget::UserPrompt,
                agent: None,
                output_language: "en".into(),
                custom_instructions: String::new(),
                rules: Vec::new(),
                skill_directive: None,
                swarm_directive: None,
                attachments: Vec::new(),
                mask_secrets: false,
                profiles: vec![profile.clone()],
                clis: Vec::new(),
                fallback_on: promptlens_core::fallback::FallbackOn::default(),
                timeout_s: 10,
                allow_env: false,
            },
            CancellationToken::new(),
        ))
        .unwrap_or_else(|_| panic!("prepare_ab_job should succeed")),
    );

    let backend_for_test = backend.clone();
    let prepared_for_test = prepared.clone();
    run_headless_gpui_test(move |mut cx| async move {
        let state = cx.new(|_| {
            let mut s = AppState::new();
            s.backend = Some(backend_for_test.clone());
            s.settings.style = "balanced".into();
            s.quick = QuickSel::Style(Style::Concise);
            s.profiles = vec![profile.clone()];
            s.ab_compare = Some(AbCompareState {
                generation: 1,
                mode: AbCompareMode::Style,
                original_prompt: "Improve retry handling".into(),
                sent_prompt: "Improve retry handling".into(),
                slot_a: AbSlot {
                    slot: AbSlotId::A,
                    profile_id: profile.id.clone(),
                    label: profile.label.clone(),
                    variant_label: "Bugfix".into(),
                    quick: QuickSel::Style(Style::Bugfix),
                    phase: AbSlotPhase::failed("initial failure A"),
                    cancel: CancellationToken::new(),
                },
                slot_b: AbSlot {
                    slot: AbSlotId::B,
                    profile_id: profile.id.clone(),
                    label: profile.label.clone(),
                    variant_label: "Detailed".into(),
                    quick: QuickSel::Style(Style::Detailed),
                    phase: AbSlotPhase::failed("initial failure B"),
                    cancel: CancellationToken::new(),
                },
                adopted: None,
                secrets: 0,
                masked_labels: vec![],
                redactions: vec![],
                dropped_attachments: vec![],
                gather_cancel: CancellationToken::new(),
                prepared: Some(prepared_for_test.clone()),
                context_block: Some(ContextBlock::default()),
                assertions: promptlens_core::eval_structure::OutputAssertions::default(),
                origins: vec![],
                skill_label: None,
                swarm_label: None,
            });
            s
        });

        // 1. Retry slot B (Style::Detailed) while shared composer quick is Style::Concise.
        state.update(&mut cx, |s, cx| {
            s.retry_ab_slot(AbSlotId::B, None, cx);
        });

        for _ in 0..80 {
            let done = state.read_with(&cx, |s, _| {
                matches!(
                    s.ab_compare.as_ref().map(|ab| &ab.slot_b.phase),
                    Some(AbSlotPhase::Done { .. })
                )
            });
            if done {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }

        state.update(&mut cx, |s, _| {
            let (_, _, style) = s
                .adopt_ab_slot_state(AbSlotId::B)
                .expect("slot B should be done and adoptable");
            assert_eq!(style, "detailed");
            assert_eq!(
                s.result.as_ref().map(|r| &r.quick),
                Some(&QuickSel::Style(Style::Detailed))
            );

            // 2. Switch slot A to a Structure quick selection and retry it.
            if let Some(ab) = &mut s.ab_compare {
                ab.mode = AbCompareMode::Structure;
                ab.slot_a.quick = QuickSel::Structure("spec".into());
            }
        });

        state.update(&mut cx, |s, cx| {
            s.retry_ab_slot(AbSlotId::A, None, cx);
        });

        for _ in 0..80 {
            let done = state.read_with(&cx, |s, _| {
                matches!(
                    s.ab_compare.as_ref().map(|ab| &ab.slot_a.phase),
                    Some(AbSlotPhase::Done { .. })
                )
            });
            if done {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(25))
                .await;
        }

        state.update(&mut cx, |s, _| {
            let (_, _, style) = s
                .adopt_ab_slot_state(AbSlotId::A)
                .expect("slot A should be done and adoptable");
            assert_eq!(style, "structure:spec");
            assert_eq!(
                s.result.as_ref().map(|r| &r.quick),
                Some(&QuickSel::Structure("spec".into()))
            );
        });
    });

    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn retry_ab_slot_persists_composer_models_only_in_models_mode_and_preserves_variant_label() {
    let mut state = AppState::new();
    let mut p1 = Profile::from_preset("p-a", "anthropic");
    p1.label = "Claude Sonnet (Anthropic)".into();
    let mut p2 = Profile::from_preset("p-b", "openai");
    p2.label = "GPT-4o (OpenAI)".into();
    let mut p3 = Profile::from_preset("p-c", "gemini");
    p3.label = "Gemini Pro (Google)".into();
    state.profiles = vec![p1, p2, p3];
    state.ab_model_a = Some("p-a".into());
    state.ab_model_b = Some("p-b".into());

    let make_ab =
        |mode: AbCompareMode, phase_a: AbSlotPhase, phase_b: AbSlotPhase| AbCompareState {
            generation: 7,
            mode,
            original_prompt: "Explain ownership".into(),
            sent_prompt: "Explain ownership".into(),
            slot_a: AbSlot {
                slot: AbSlotId::A,
                profile_id: "p-a".into(),
                label: "Claude Sonnet (Anthropic)".into(),
                variant_label: "Concise".into(),
                quick: QuickSel::Auto,
                phase: phase_a,
                cancel: CancellationToken::new(),
            },
            slot_b: AbSlot {
                slot: AbSlotId::B,
                profile_id: "p-b".into(),
                label: "GPT-4o (OpenAI)".into(),
                variant_label: "Spec".into(),
                quick: QuickSel::Auto,
                phase: phase_b,
                cancel: CancellationToken::new(),
            },
            adopted: None,
            secrets: 0,
            masked_labels: vec![],
            redactions: vec![],
            dropped_attachments: vec![],
            gather_cancel: CancellationToken::new(),
            prepared: None,
            context_block: None,
            assertions: promptlens_core::eval_structure::OutputAssertions::default(),
            origins: vec![],
            skill_label: None,
            swarm_label: None,
        };

    // Style mode: retrying a failed slot with a new model does NOT overwrite composer picks,
    // updates slot.profile_id and slot.label, and preserves slot.variant_label.
    state.ab_compare = Some(make_ab(
        AbCompareMode::Style,
        AbSlotPhase::Cancelled,
        AbSlotPhase::failed("rate limited"),
    ));
    state.persist_ab_slot_retry_model(AbSlotId::B, Some("p-c"));
    assert_eq!(state.ab_model_a.as_deref(), Some("p-a"));
    assert_eq!(state.ab_model_b.as_deref(), Some("p-b"));
    let meta = state
        .apply_ab_slot_retry_transition(AbSlotId::B, Some("p-c".into()), CancellationToken::new())
        .expect("failed Style slot should transition to Streaming");
    assert_eq!(meta.0, "p-c");
    assert_eq!(meta.1, 7);
    let slot_b = state.ab_compare.as_ref().unwrap().slot(AbSlotId::B);
    assert_eq!(slot_b.profile_id, "p-c");
    assert_eq!(slot_b.label, "Gemini Pro (Google)");
    assert_eq!(slot_b.variant_label, "Spec");
    assert!(matches!(slot_b.phase, AbSlotPhase::Streaming(_)));

    // Structure mode: retrying a Cancelled slot without override keeps its model and variant_label
    // and leaves composer picks untouched.
    state.ab_compare = Some(make_ab(
        AbCompareMode::Structure,
        AbSlotPhase::Cancelled,
        AbSlotPhase::Cancelled,
    ));
    state.persist_ab_slot_retry_model(AbSlotId::A, Some("p-c"));
    assert_eq!(state.ab_model_a.as_deref(), Some("p-a"));
    assert_eq!(state.ab_model_b.as_deref(), Some("p-b"));
    let meta_cancelled = state
        .apply_ab_slot_retry_transition(AbSlotId::A, None, CancellationToken::new())
        .expect("cancelled Structure slot should transition to Streaming");
    assert_eq!(meta_cancelled.0, "p-a");
    let slot_a = state.ab_compare.as_ref().unwrap().slot(AbSlotId::A);
    assert_eq!(slot_a.profile_id, "p-a");
    assert_eq!(slot_a.variant_label, "Concise");
    assert!(matches!(slot_a.phase, AbSlotPhase::Streaming(_)));

    // Models mode: retrying a failed or cancelled slot with a new model updates composer picks,
    // but a busy slot is ignored.
    state.ab_compare = Some(make_ab(
        AbCompareMode::Models,
        AbSlotPhase::Gathering,
        AbSlotPhase::Cancelled,
    ));
    state.persist_ab_slot_retry_model(AbSlotId::A, Some("p-c"));
    assert_eq!(state.ab_model_a.as_deref(), Some("p-a"));
    state.persist_ab_slot_retry_model(AbSlotId::B, Some("p-c"));
    assert_eq!(state.ab_model_b.as_deref(), Some("p-c"));
}

#[test]
fn apply_synced_domains_guards_project_filters_with_generation_and_clears_stale_preview() {
    use std::collections::BTreeMap;

    run_headless_gpui_test(move |cx| async move {
        let entity = cx.update(|cx| {
            cx.new(|_| {
                let mut state = AppState::new();
                state.project = Some(Project {
                    key: "c:/repo/app".into(),
                    name: "app".into(),
                    path: "c:/repo/app".into(),
                    pinned: false,
                    last_used_ms: 0,
                });
                state.project_filters.insert(
                    "c:/repo/app".into(),
                    ProjectFilters {
                        always_include: vec!["initial.md".into()],
                        exclude_patterns: Vec::new(),
                        use_default_excludes: true,
                    },
                );
                state.preview = Some(("keep draft".into(), ContextBlock::default()));
                state
            })
        });

        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                let captured_synced_gen = state.synced_gen;
                let captured_filters_gen = state.project_filters_gen;

                // Simulate a concurrent local edit to project_filters while a sync is in flight.
                state.project_filters_gen += 1;
                let local_edit = ProjectFilters {
                    always_include: vec!["local-edit.md".into()],
                    exclude_patterns: vec!["target/**".into()],
                    use_default_excludes: true,
                };
                state
                    .project_filters
                    .insert("c:/repo/app".into(), local_edit.clone());

                let mut stale_remote_filters = BTreeMap::new();
                stale_remote_filters.insert(
                    "c:/repo/app".into(),
                    ProjectFilters {
                        always_include: vec!["stale-remote.md".into()],
                        exclude_patterns: Vec::new(),
                        use_default_excludes: true,
                    },
                );
                let domains = SyncedDomains {
                    rules: Some(vec![Rule {
                        id: "r-remote".into(),
                        text: "Remote rule".into(),
                        scope: String::new(),
                        enabled: true,
                    }]),
                    structures: None,
                    quick: None,
                    project_filters: Some(stale_remote_filters),
                    warnings: Vec::new(),
                };

                state.apply_synced_domains(domains, captured_synced_gen, captured_filters_gen, cx);

                // Rules apply because synced_gen matched, but stale project_filters are rejected.
                assert_eq!(state.rules.len(), 1);
                assert_eq!(state.rules[0].id, "r-remote");
                assert_eq!(state.project_filters.get("c:/repo/app"), Some(&local_edit));
                assert_eq!(state.project_filters_gen, captured_filters_gen + 1);
                assert!(state.preview.is_some());

                // Fresh sync with changed project_filters applies, bumps generation, and clears preview.
                let fresh_synced_gen = state.synced_gen;
                let fresh_filters_gen = state.project_filters_gen;
                let remote_filters = ProjectFilters {
                    always_include: vec!["fresh-remote.md".into()],
                    exclude_patterns: Vec::new(),
                    use_default_excludes: true,
                };
                let mut remote_map = BTreeMap::new();
                remote_map.insert("c:/repo/app".into(), remote_filters.clone());
                state.apply_synced_domains(
                    SyncedDomains {
                        rules: None,
                        structures: None,
                        quick: None,
                        project_filters: Some(remote_map.clone()),
                        warnings: Vec::new(),
                    },
                    fresh_synced_gen,
                    fresh_filters_gen,
                    cx,
                );
                assert_eq!(
                    state.project_filters.get("c:/repo/app"),
                    Some(&remote_filters)
                );
                assert_eq!(state.project_filters_gen, fresh_filters_gen + 1);
                assert!(state.preview.is_none());

                // Re-applying identical project_filters does not bump project_filters_gen again.
                let unchanged_gen = state.project_filters_gen;
                state.apply_synced_domains(
                    SyncedDomains {
                        rules: None,
                        structures: None,
                        quick: None,
                        project_filters: Some(remote_map),
                        warnings: Vec::new(),
                    },
                    state.synced_gen,
                    unchanged_gen,
                    cx,
                );
                assert_eq!(state.project_filters_gen, unchanged_gen);
            });
        });
    });
}

#[test]
fn save_active_project_filters_triggers_auto_sync_and_updates_warm_stamp() {
    let (dir, storage) = make_test_storage("filters-auto-sync");
    let (peer_dir, peer_storage) = make_test_storage("filters-auto-sync-peer");
    let sync_file = dir.join("shared-sync.json");
    let settings = Settings {
        sync_file_path: Some(sync_file.to_string_lossy().into_owned()),
        sync_scope: SyncScope {
            rules: true,
            structures: false,
            quick_prompts: false,
        },
        ..Settings::default()
    };
    storage.save_settings(&settings).unwrap();

    let backend = Backend::new_for_test(storage);
    let backend_check = backend.clone();
    let sync_file_check = sync_file.clone();
    let dir_check = dir.clone();
    run_headless_gpui_test(move |cx| async move {
        let entity = cx.update(|cx| {
            let snap = AppState::new().capture_snapshot();
            crate::cache::seed_warm_cache_for_test(cx, backend.clone(), snap);
            cx.new(|_| {
                let mut state = AppState::new();
                state.loaded = true;
                state.backend = Some(backend.clone());
                state.settings = settings.clone();
                state.project = Some(Project {
                    key: "c:/repo/app".into(),
                    name: "app".into(),
                    path: "c:/repo/app".into(),
                    pinned: false,
                    last_used_ms: 0,
                });
                state
            })
        });

        let saved_filters = ProjectFilters {
            always_include: vec!["AGENTS.md".into()],
            exclude_patterns: vec!["dist/**".into()],
            use_default_excludes: true,
        };
        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                state.save_active_project_filters(saved_filters.clone(), String::new(), cx);
            });
        });

        let expected_path = dir_check.join("project_filters.json");
        for _ in 0..200 {
            let stamp_ready = cx.update(|cx| {
                let disk_stamp = FileStamp::read(&expected_path);
                disk_stamp.is_some()
                    && cached_file_stamps(cx).and_then(|s| s.project_filters) == disk_stamp
            });
            if sync_file_check.exists() && stamp_ready {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }

        assert!(
            sync_file_check.exists(),
            "save_active_project_filters should trigger auto_sync when scope.any() is true"
        );
        let disk_filters = backend_check.storage.all_project_filters().unwrap();
        assert_eq!(disk_filters.get("c:/repo/app"), Some(&saved_filters));

        let peer_report = peer_storage
            .import_json_with_scope(&sync_file_check, SyncScope::default())
            .unwrap();
        assert_eq!(peer_report.project_filters.pulled, 1);
        let peer_filters = peer_storage.all_project_filters().unwrap();
        assert_eq!(peer_filters.get("c:/repo/app"), Some(&saved_filters));

        let cached_stamp = cx.update(|cx| cached_file_stamps(cx).and_then(|s| s.project_filters));
        assert_eq!(cached_stamp, FileStamp::read(&expected_path));
    });

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&peer_dir);
}

#[test]
fn failed_rules_save_does_not_reload_project_filters() {
    let (dir, storage) = make_test_storage("rules-fail-no-filter-reload");
    let disk_rule = Rule {
        id: "r-disk".into(),
        text: "Persisted rule".into(),
        scope: String::new(),
        enabled: true,
    };
    storage.save_rules(vec![disk_rule.clone()]).unwrap();
    storage
        .save_project_filters_by_key(
            "c:/repo/app",
            ProjectFilters {
                always_include: vec!["disk.md".into()],
                exclude_patterns: Vec::new(),
                use_default_excludes: true,
            },
        )
        .unwrap();

    let backend = Backend::new_for_test(storage);
    let memory_filters = ProjectFilters {
        always_include: vec!["memory.md".into()],
        exclude_patterns: Vec::new(),
        use_default_excludes: true,
    };
    let memory_filters_check = memory_filters.clone();
    run_headless_gpui_test(move |cx| async move {
        let entity = cx.update(|cx| {
            cx.new(|_| {
                let mut state = AppState::new();
                state.loaded = true;
                state.backend = Some(backend.clone());
                state.rules = vec![Rule {
                    id: "r-unsaved".into(),
                    text: "Unsaved rule".into(),
                    scope: String::new(),
                    enabled: true,
                }];
                state
                    .project_filters
                    .insert("c:/repo/app".into(), memory_filters.clone());
                state.project_filters_gen = 5;
                state
            })
        });

        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                state.persist_and_sync(SyncDomain::Rules, cx, |_| Err(StorageError::NotFound));
            });
        });

        for _ in 0..200 {
            let rolled_back = cx.update(|cx| {
                let s = entity.read(cx);
                s.rules.len() == 1 && s.rules[0].id == "r-disk"
            });
            if rolled_back {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }

        cx.update(|cx| {
            let s = entity.read(cx);
            assert_eq!(s.rules, vec![disk_rule]);
            assert_eq!(
                s.project_filters.get("c:/repo/app"),
                Some(&memory_filters_check),
                "failed Rules save must not reload project_filters from disk"
            );
            assert_eq!(s.project_filters_gen, 5);
        });
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn run_sync_updates_warm_cache_stamps_while_alive_and_after_entity_drop() {
    let (local_dir, local_storage) = make_test_storage("run-sync-stamps-local");
    let (remote_dir, remote_storage) = make_test_storage("run-sync-stamps-remote");
    let sync_file = remote_dir.join("sync.json");

    remote_storage
        .save_rules(vec![Rule {
            id: "r-remote-1".into(),
            text: "Remote rule 1".into(),
            scope: String::new(),
            enabled: true,
        }])
        .unwrap();
    remote_storage
        .save_project_filters_by_key(
            "c:/repo/app",
            ProjectFilters {
                always_include: vec!["synced.md".into()],
                exclude_patterns: Vec::new(),
                use_default_excludes: true,
            },
        )
        .unwrap();
    remote_storage
        .export_json_with_scope(&sync_file, SyncScope::default())
        .unwrap();

    let backend = Backend::new_for_test(local_storage);
    let local_dir_check = local_dir.clone();
    let sync_file_for_test = sync_file.clone();
    run_headless_gpui_test(move |cx| async move {
        let entity = cx.update(|cx| {
            let snap = AppState::new().capture_snapshot();
            crate::cache::seed_warm_cache_for_test(cx, backend.clone(), snap);
            cx.new(|_| {
                let mut state = AppState::new();
                state.loaded = true;
                state.backend = Some(backend.clone());
                state.settings.sync_file_path =
                    Some(sync_file_for_test.to_string_lossy().into_owned());
                state.settings.sync_scope = SyncScope::default();
                state
            })
        });

        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                state.run_sync(SyncAction::Now, false, cx);
            });
        });

        for _ in 0..200 {
            let done = cx.update(|cx| {
                let s = entity.read(cx);
                s.rules.iter().any(|r| r.id == "r-remote-1")
                    && s.project_filters.contains_key("c:/repo/app")
            });
            if done {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }

        let rules_path = local_dir_check.join("rules.json");
        let filters_path = local_dir_check.join("project_filters.json");
        let stamps_alive = cx
            .update(|cx| cached_file_stamps(cx))
            .expect("warm stamps present");
        let expected_rules_stamp = FileStamp::read(&rules_path);
        let expected_filters_stamp = FileStamp::read(&filters_path);
        assert!(expected_rules_stamp.is_some());
        assert!(expected_filters_stamp.is_some());
        assert_eq!(stamps_alive.rules, expected_rules_stamp);
        assert_eq!(stamps_alive.project_filters, expected_filters_stamp);

        // Now verify the dropped-entity fallback also updates warm-cache stamps.
        remote_storage
            .save_rules(vec![
                Rule {
                    id: "r-remote-1".into(),
                    text: "Remote rule 1".into(),
                    scope: String::new(),
                    enabled: true,
                },
                Rule {
                    id: "r-remote-2".into(),
                    text: "Remote rule 2".into(),
                    scope: String::new(),
                    enabled: true,
                },
            ])
            .unwrap();
        remote_storage
            .export_json_with_scope(&sync_file_for_test, SyncScope::default())
            .unwrap();

        cx.update(|cx| {
            sync_cached_stamps(cx, StorageFileStamps::default());
            entity.update(cx, |state, cx| {
                state.run_sync(SyncAction::Now, false, cx);
            });
            drop(entity);
        });

        for _ in 0..200 {
            let updated = cx.update(|cx| {
                let disk_stamp = FileStamp::read(&rules_path);
                disk_stamp.is_some()
                    && cached_file_stamps(cx).and_then(|s| s.rules) == disk_stamp
                    && disk_stamp != expected_rules_stamp
            });
            if updated {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }

        let stamps_after_drop = cx
            .update(|cx| cached_file_stamps(cx))
            .expect("warm stamps present");
        let updated_rules_stamp = FileStamp::read(&rules_path);
        assert!(updated_rules_stamp.is_some());
        assert_eq!(stamps_after_drop.rules, updated_rules_stamp);
    });

    let _ = std::fs::remove_dir_all(&local_dir);
    let _ = std::fs::remove_dir_all(&remote_dir);
}

#[test]
fn quick_import_warnings_lifecycle_tracks_fixes_deletes_clean_imports_and_dismiss() {
    use promptlens_core::quick::{QuickScope, merge_imported_library_with_report};

    let mut state = AppState::new();
    let mut existing = QuickPrompt::new("existing-1", "Existing Sig", "Best regards", 1);
    existing.trigger = Some(";sig".into());
    existing.scope = QuickScope::Global;
    state.quick_lib.prompts.push(existing);

    let raw = r#"[
        {
            "id": "imp-collide",
            "name": "Imported Sig",
            "keyword": ";SIG",
            "text": "Hello {date timezone=\"UTC\"} and {argument name=\"q\" percent-encoded=\"true\"}"
        },
        {
            "id": "imp-invalid",
            "name": "Bad Trigger",
            "keyword": "has space",
            "text": "Simple text"
        },
        {
            "id": "existing-1",
            "name": "Duplicate Existing ID",
            "keyword": "bad trigger",
            "text": "Ignored {date timezone=\"UTC\"}"
        }
    ]"#;

    let report = parse_imported_snippets_with_report(raw, Some("raycast.json"), 10).unwrap();
    let existing_ids: std::collections::HashSet<String> = state
        .quick_lib
        .prompts
        .iter()
        .map(|p| p.id.clone())
        .collect();
    let merge = merge_imported_library_with_report(state.quick_lib.clone(), report.library.clone());

    state.apply_quick_import_warnings(&existing_ids, &report, &merge);
    let summary = state
        .quick_import_warnings
        .as_ref()
        .expect("warnings banner populated");
    assert_eq!(summary.imported_count, 2);
    assert!(summary.expanded);
    assert_eq!(summary.warnings.len(), 3);
    assert!(
        summary
            .warnings
            .iter()
            .all(|w| w.snippet_id != "existing-1"),
        "warnings for skipped existing IDs must not be included"
    );
    assert!(summary.warnings.iter().any(|w| {
        w.snippet_id == "imp-collide"
            && matches!(
                &w.kind,
                QuickImportWarningKind::CollidingTriggerInLibrary { trigger } if trigger == ";SIG"
            )
    }));
    assert!(summary.warnings.iter().any(|w| {
        w.snippet_id == "imp-collide"
            && matches!(
                &w.kind,
                QuickImportWarningKind::UnsupportedPlaceholders { tokens }
                if tokens
                    == &vec![
                        "{date timezone=\"UTC\"}".to_string(),
                        "{argument name=\"q\" percent-encoded=\"true\"}".to_string()
                    ]
            )
    }));
    assert!(summary.warnings.iter().any(|w| {
        w.snippet_id == "imp-invalid"
            && matches!(
                &w.kind,
                QuickImportWarningKind::InvalidTrigger { trigger } if trigger == "has space"
            )
    }));

    // Toggling expand/collapse flips expanded state.
    assert!(state.toggle_quick_import_warnings_expanded());
    assert!(!state.quick_import_warnings.as_ref().unwrap().expanded);
    assert!(state.toggle_quick_import_warnings_expanded());
    assert!(state.quick_import_warnings.as_ref().unwrap().expanded);

    // Saving imp-collide with a new trigger and fixing only `{date timezone="UTC"}` clears the
    // trigger collision warning and trims `{date timezone="UTC"}` while keeping the remaining raw
    // placeholder token.
    let mut partial_fix = QuickPrompt::new(
        "imp-collide",
        "Imported Sig Renamed",
        "Hello fixed and {argument name=\"q\" percent-encoded=\"true\"}",
        20,
    );
    partial_fix.trigger = Some(";sig2".into());
    state.resolve_quick_import_warnings_for_saved(&partial_fix);
    let after_partial = state.quick_import_warnings.as_ref().unwrap();
    assert_eq!(after_partial.warnings.len(), 2);
    let remaining_placeholder = after_partial
        .warnings
        .iter()
        .find(|w| w.snippet_id == "imp-collide")
        .expect("remaining placeholder warning");
    assert_eq!(remaining_placeholder.snippet_title, "Imported Sig Renamed");
    assert_eq!(
        remaining_placeholder.kind,
        QuickImportWarningKind::UnsupportedPlaceholders {
            tokens: vec!["{argument name=\"q\" percent-encoded=\"true\"}".into()],
        }
    );

    // Fixing the remaining placeholder clears imp-collide completely.
    partial_fix.text = "Hello fixed and {{date}}".into();
    state.resolve_quick_import_warnings_for_saved(&partial_fix);
    let after_full = state.quick_import_warnings.as_ref().unwrap();
    assert_eq!(after_full.warnings.len(), 1);
    assert_eq!(after_full.warnings[0].snippet_id, "imp-invalid");

    // Deleting the last warned snippet clears the banner completely.
    state.remove_quick_import_warnings_for_deleted("imp-invalid");
    assert!(state.quick_import_warnings.is_none());
    assert!(!state.clear_quick_import_warnings());

    // Re-populate warnings, then verify a clean import clears previous warnings.
    state.apply_quick_import_warnings(&existing_ids, &report, &merge);
    assert!(state.quick_import_warnings.is_some());

    let clean_raw =
        r#"[{"id": "clean-1", "name": "Clean", "keyword": ";clean", "text": "Hi {{date}}"}]"#;
    let clean_report =
        parse_imported_snippets_with_report(clean_raw, Some("clean.json"), 30).unwrap();
    let clean_merge =
        merge_imported_library_with_report(state.quick_lib.clone(), clean_report.library.clone());
    state.apply_quick_import_warnings(&existing_ids, &clean_report, &clean_merge);
    assert!(state.quick_import_warnings.is_none());

    // Re-populate warnings and verify explicit dismiss clears the banner.
    state.apply_quick_import_warnings(&existing_ids, &report, &merge);
    assert!(state.clear_quick_import_warnings());
    assert!(state.quick_import_warnings.is_none());
}

#[test]
fn mcp_import_removal_and_workspace_disable_persist_across_reload_and_restart() {
    let data_dir = std::env::temp_dir().join(format!(
        "promptlens-mcp-persist-data-{}",
        std::process::id()
    ));
    let proj_dir = std::env::temp_dir().join(format!(
        "promptlens-mcp-persist-proj-{}",
        std::process::id()
    ));
    let import_file =
        std::env::temp_dir().join(format!("promptlens-mcp-import-{}.json", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_dir_all(&proj_dir);
    let _ = std::fs::remove_file(&import_file);
    std::fs::create_dir_all(&proj_dir).unwrap();

    std::fs::write(
        &import_file,
        r#"{
            "mcpServers": {
                "global-docs": {
                    "url": "https://docs.example.com/mcp",
                    "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" }
                }
            }
        }"#,
    )
    .unwrap();
    std::fs::write(
        proj_dir.join(".mcp.json"),
        r#"{
            "mcpServers": {
                "repo-fs": {
                    "command": "npx",
                    "args": ["-y", "@modelcontextprotocol/server-filesystem", "."]
                }
            }
        }"#,
    )
    .unwrap();

    let storage = Storage::open(&data_dir).unwrap();
    let project = storage.touch_project(&proj_dir).unwrap();
    let project_key = project.key.clone();
    let prefs = crate::prefs::Prefs {
        last_project: Some(project.path.clone()),
        ..Default::default()
    };
    prefs.save(storage.dir()).unwrap();
    let backend = Backend::for_test(storage);
    let initial_snap = backend.snapshot();

    let import_path_for_test = import_file.clone();
    let data_dir_for_test = data_dir.clone();
    let project_key_for_test = project_key.clone();

    run_headless_gpui_test(move |mut cx| async move {
        let entity = cx.new(|_| AppState::new());
        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                state.hydrate_loaded(backend.clone(), initial_snap, String::new(), cx);
            });
        });

        // Wait for initial workspace MCP discovery to complete.
        let workspace_id = format!("project:{project_key_for_test}:repo-fs");
        for _ in 0..200 {
            let discovered = cx.update(|cx| {
                entity
                    .read(cx)
                    .agent
                    .mcp_catalog()
                    .get(&workspace_id)
                    .is_some()
            });
            if discovered {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        assert!(cx.update(|cx| {
            entity
                .read(cx)
                .agent
                .mcp_catalog()
                .get(&workspace_id)
                .is_some()
        }));

        // Import global MCP JSON -> persists to mcp-servers.json.
        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                state.import_mcp_json_paths(vec![import_path_for_test.clone()], cx);
            });
        });

        for _ in 0..200 {
            let saved = McpConfigStore::load(&data_dir_for_test)
                .ok()
                .is_some_and(|s| {
                    s.global_servers
                        .iter()
                        .any(|g| g.id == "global:global-docs")
                });
            if saved {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        let persisted = McpConfigStore::load(&data_dir_for_test).unwrap();
        assert_eq!(persisted.global_servers.len(), 1);
        assert_eq!(persisted.global_servers[0].id, "global:global-docs");

        // Disable workspace server -> persists override and survives refresh_workspace_mcp.
        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                state.toggle_workspace_mcp_server(&workspace_id, cx);
            });
        });
        for _ in 0..200 {
            let saved = McpConfigStore::load(&data_dir_for_test)
                .ok()
                .is_some_and(|s| {
                    s.is_workspace_server_disabled(&project_key_for_test, &workspace_id)
                });
            if saved {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }

        // Trigger Reload workspace -> disabled workspace server stays disabled.
        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                state.refresh_workspace_mcp(cx);
            });
        });
        cx.background_executor()
            .timer(Duration::from_millis(80))
            .await;
        assert!(cx.update(|cx| {
            entity
                .read(cx)
                .agent
                .is_workspace_server_disabled(&project_key_for_test, &workspace_id)
        }));

        // Cold restart into a new AppState -> restores global server and keeps workspace server disabled.
        let restarted_snap = backend.snapshot();
        let restarted = cx.new(|_| AppState::new());
        cx.update(|cx| {
            restarted.update(cx, |state, cx| {
                state.hydrate_loaded(backend.clone(), restarted_snap, String::new(), cx);
            });
        });
        for _ in 0..200 {
            let ready = cx.update(|cx| {
                let s = restarted.read(cx);
                s.agent.mcp_catalog().get("global:global-docs").is_some()
                    && s.agent.mcp_catalog().get(&workspace_id).is_some()
            });
            if ready {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        cx.update(|cx| {
            let s = restarted.read(cx);
            assert!(s.agent.mcp_catalog().get("global:global-docs").is_some());
            assert!(
                s.agent
                    .is_workspace_server_disabled(&project_key_for_test, &workspace_id)
            );
            assert_eq!(s.agent.mcp_server_count(), 1);
        });

        // Removing global server persists removal to disk.
        cx.update(|cx| {
            restarted.update(cx, |state, cx| {
                state.remove_mcp_server("global:global-docs", cx);
            });
        });
        for _ in 0..200 {
            let removed = McpConfigStore::load(&data_dir_for_test)
                .ok()
                .is_some_and(|s| s.global_servers.is_empty());
            if removed {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        let after_delete = McpConfigStore::load(&data_dir_for_test).unwrap();
        assert!(after_delete.global_servers.is_empty());
        assert!(after_delete.is_workspace_server_disabled(&project_key_for_test, &workspace_id));
    });

    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_dir_all(&proj_dir);
    let _ = std::fs::remove_file(&import_file);
}

#[test]
fn s15_editor_origins_preview_blocks_once_on_project_or_rule_change_and_allows_mode_change() {
    use promptlens_core::skills::origins::{OriginKind, OriginSource};

    let mut state = AppState::new();
    let alpha = Project {
        key: "c:/work/alpha".into(),
        path: r"C:\work\alpha".into(),
        name: "Alpha".into(),
        pinned: false,
        last_used_ms: 1,
    };
    let beta = Project {
        key: "c:/work/beta".into(),
        path: r"C:\work\beta".into(),
        name: "Beta".into(),
        pinned: false,
        last_used_ms: 2,
    };
    state.project = Some(alpha.clone());
    state.rules = vec![
        Rule {
            id: "r-alpha".into(),
            text: "Use testes determinísticos no Alpha".into(),
            scope: project_scope(&alpha.key),
            enabled: true,
        },
        Rule {
            id: "r-beta".into(),
            text: "Use CSV no Beta".into(),
            scope: project_scope(&beta.key),
            enabled: true,
        },
    ];

    // 1. Prévia e envio usam a mesma resolução.
    let previewed = state.record_previewed_origins("Escrever especificação");
    let resolved = state
        .check_editor_origins("Escrever especificação")
        .expect("mesmas origens devem liberar envio");
    assert_eq!(resolved.origins, previewed);
    assert!(
        resolved
            .system
            .contains("Use testes determinísticos no Alpha")
    );
    assert!(!resolved.system.contains("Use CSV no Beta"));

    // 2. Trocar modo ou estrutura depois da prévia não pede revisão.
    state.quick = QuickSel::Style(Style::Bugfix);
    assert!(
        state
            .check_editor_origins("Escrever especificação")
            .is_some()
    );
    state.quick = QuickSel::Structure("spec".into());
    assert!(
        state
            .check_editor_origins("Escrever especificação")
            .is_some()
    );

    // 3. Trocar projeto depois da prévia recusa uma vez; repetir envia com as origens atuais.
    state.project = Some(beta);
    assert!(
        state
            .check_editor_origins("Escrever especificação")
            .is_none()
    );
    let second = state
        .check_editor_origins("Escrever especificação")
        .expect("repetir deve enviar com origens atuais");
    assert!(second.system.contains("Use CSV no Beta"));
    assert!(second.origins.iter().any(|o| {
        o.kind == OriginKind::RegraProjeto
            && o.id == "r-beta"
            && o.project.as_deref() == Some("Beta")
    }));

    // 4. Alterar regra depois da prévia recusa uma vez.
    let _ = state.record_previewed_origins("Escrever especificação");
    state.rules[1].enabled = false;
    assert!(
        state
            .check_editor_origins("Escrever especificação")
            .is_none()
    );
    assert!(
        state
            .check_editor_origins("Escrever especificação")
            .is_some()
    );

    // 5. Pasta do projeto inacessível aparece como indisponível, fora dos ativos e fora do prompt.
    state.project_accessible = false;
    let blocked = state.resolve_editor_instructions("Escrever especificação");
    let folder = blocked
        .origins
        .iter()
        .find(|o| o.id == "project-folder")
        .expect("project-folder");
    assert_eq!(folder.source, OriginSource::Indisponivel);
    assert!(!folder.is_active());
    assert!(!blocked.system.contains("project-folder"));

    // 6. `configure_agents` mantém `shared_rules` sincronizado com `state.rules`.
    state.configure_agents();
    assert_eq!(*state.shared_rules.read().unwrap(), state.rules);
}

#[test]
fn s15_editor_enhance_refuses_once_with_zero_calls_and_notice_when_origins_changed() {
    let data_dir = std::env::temp_dir().join(format!(
        "promptlens-s15-editor-gate-{}",
        promptlens_core::storage::new_id()
    ));
    let storage = Storage::open(&data_dir).unwrap();
    let backend = Backend::for_test(storage);
    let alpha = Project {
        key: "c:/work/alpha".into(),
        path: r"C:\work\alpha".into(),
        name: "Alpha".into(),
        pinned: false,
        last_used_ms: 1,
    };
    let beta = Project {
        key: "c:/work/beta".into(),
        path: r"C:\work\beta".into(),
        name: "Beta".into(),
        pinned: false,
        last_used_ms: 2,
    };

    run_headless_gpui_test(move |mut cx| async move {
        let entity = cx.new(|_| AppState::new());
        cx.update(|cx| {
            entity.update(cx, |state, cx| {
                state.backend = Some(backend.clone());
                state.loaded = true;
                state.profiles = vec![Profile::from_preset("p1", "openai")];
                state.project = Some(alpha.clone());
                state.rules = vec![Rule {
                    id: "r-alpha".into(),
                    text: "Regra Alpha".into(),
                    scope: project_scope(&alpha.key),
                    enabled: true,
                }];
                let _ = state.record_previewed_origins("Melhorar este texto");
                // Projeto muda depois da prévia -> enhance recusa sem iniciar chamada.
                state.project = Some(beta);
                let before_gen = state.enhance_gen();
                state.enhance("Melhorar este texto".into(), cx);
                assert_eq!(state.enhance_gen(), before_gen);
                assert_eq!(state.phase, Phase::Idle);
                assert_eq!(
                    state.notice.as_deref(),
                    Some(tx(state.lang, "ui.origins_changed_review"))
                );
            });
        });
    });

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn save_history_entry_respects_private_mode_and_resumes_when_disabled() {
    let (dir, storage) = make_test_storage("private-mode-history");
    let backend = Backend::new_for_test(storage);
    let backend_check = backend.clone();
    run_headless_gpui_test(move |cx| async move {
        let entity = cx.update(|cx| {
            cx.new(|_| {
                let mut state = AppState::new();
                state.loaded = true;
                state.backend = Some(backend.clone());
                state.prefs.save_history = true;
                state.settings.style = "concise".into();
                state.agent.private_mode = true;
                state
            })
        });

        let private_out = EnhanceOutput {
            text: "Private enhanced output".into(),
            truncated: false,
            profile_id: Some("p1".into()),
            model: Some("gpt-4o".into()),
            bypassed: false,
            attempts: Vec::new(),
            ms: 10,
        };

        cx.update(|cx| {
            entity.update(cx, |s, cx| {
                s.save_history_entry_with_style(
                    &private_out,
                    "secret private prompt",
                    "concise".into(),
                    cx,
                );
            });
        });

        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        assert_eq!(
            backend_check.storage.history().unwrap().count().unwrap(),
            0,
            "private_mode must block SQLite history writes"
        );

        let public_out = EnhanceOutput {
            text: "Public enhanced output".into(),
            truncated: false,
            profile_id: Some("p1".into()),
            model: Some("gpt-4o".into()),
            bypassed: false,
            attempts: Vec::new(),
            ms: 12,
        };

        cx.update(|cx| {
            entity.update(cx, |s, cx| {
                s.agent.private_mode = false;
                s.save_history_entry_with_style(
                    &public_out,
                    "normal saved prompt",
                    "concise".into(),
                    cx,
                );
            });
        });

        let mut saved_count = 0;
        for _ in 0..200 {
            saved_count = backend_check.storage.history().unwrap().count().unwrap();
            if saved_count == 1 {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        assert_eq!(
            saved_count, 1,
            "disabling private_mode must resume SQLite history writes"
        );
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ab_compare_evaluates_deterministic_output_assertions_on_slot_completion() {
    use promptlens_core::eval_structure::{AssertionKind, OutputAssertions};
    use promptlens_core::pipeline::EnhanceOutput;

    run_headless_gpui_test(move |cx| async move {
        let entity = cx.update(|cx| {
            cx.new(|_| {
                let mut s = AppState::new();
                s.ab_compare = Some(AbCompareState {
                    generation: 7,
                    mode: AbCompareMode::Models,
                    original_prompt: "Return JSON".into(),
                    sent_prompt: "Return JSON".into(),
                    slot_a: AbSlot {
                        slot: AbSlotId::A,
                        profile_id: "pa".into(),
                        label: "Model A".into(),
                        variant_label: "Balanced".into(),
                        quick: QuickSel::Auto,
                        phase: AbSlotPhase::Gathering,
                        cancel: CancellationToken::new(),
                    },
                    slot_b: AbSlot {
                        slot: AbSlotId::B,
                        profile_id: "pb".into(),
                        label: "Model B".into(),
                        variant_label: "Balanced".into(),
                        quick: QuickSel::Auto,
                        phase: AbSlotPhase::Gathering,
                        cancel: CancellationToken::new(),
                    },
                    adopted: None,
                    secrets: 0,
                    masked_labels: vec![],
                    redactions: vec![],
                    dropped_attachments: vec![],
                    gather_cancel: CancellationToken::new(),
                    prepared: None,
                    context_block: None,
                    assertions: OutputAssertions {
                        contains: vec!["status".into()],
                        forbidden_regex: vec!["TODO".into()],
                        must_be_json: true,
                        max_latency_ms: Some(500),
                        ..Default::default()
                    },
                    origins: vec![],
                    skill_label: None,
                    swarm_label: None,
                });
                s
            })
        });

        let block = ContextBlock::default();
        let pass_out = RunOutcome {
            result: Ok(EnhanceOutput {
                text: r#"{"status":"ok"}"#.into(),
                truncated: false,
                profile_id: Some("pa".into()),
                model: Some("gpt-4o".into()),
                bypassed: false,
                attempts: Vec::new(),
                ms: 120,
            }),
            labels: HashMap::new(),
            prompt_secrets: 0,
            sent_prompt: "Return JSON".into(),
            redactions: vec![],
            redacted_files: vec![],
            dropped_attachments: vec![],
            fidelity_context: None,
            telemetry: None,
        };
        let fail_out = RunOutcome {
            result: Ok(EnhanceOutput {
                text: "TODO: plain text".into(),
                truncated: false,
                profile_id: Some("pb".into()),
                model: Some("claude".into()),
                bypassed: false,
                attempts: Vec::new(),
                ms: 900,
            }),
            labels: HashMap::new(),
            prompt_secrets: 0,
            sent_prompt: "Return JSON".into(),
            redactions: vec![],
            redacted_files: vec![],
            dropped_attachments: vec![],
            fidelity_context: None,
            telemetry: None,
        };

        cx.update(|cx| {
            entity.update(cx, |s, cx| {
                s.finish_ab_slot(
                    7,
                    AbSlotId::A,
                    pass_out,
                    &block,
                    "Return JSON".into(),
                    QuickSel::Auto,
                    cx,
                );
                s.finish_ab_slot(
                    7,
                    AbSlotId::B,
                    fail_out,
                    &block,
                    "Return JSON".into(),
                    QuickSel::Auto,
                    cx,
                );
            });
        });

        cx.update(|cx| {
            let s = entity.read(cx);
            let ab = s.ab_compare.as_ref().unwrap();
            match &ab.slot_a.phase {
                AbSlotPhase::Done {
                    assertion_report, ..
                } => {
                    let rep = assertion_report
                        .as_ref()
                        .expect("slot A should have assertion report");
                    assert!(rep.passed());
                    assert_eq!(rep.total_count(), 4);
                    assert_eq!(rep.passed_count(), 4);
                }
                other => panic!("expected Done for slot A, got {other:?}"),
            }
            match &ab.slot_b.phase {
                AbSlotPhase::Done {
                    assertion_report, ..
                } => {
                    let rep = assertion_report
                        .as_ref()
                        .expect("slot B should have assertion report");
                    assert!(!rep.passed());
                    assert_eq!(rep.total_count(), 4);
                    assert_eq!(rep.passed_count(), 0);
                    assert!(
                        rep.checks
                            .iter()
                            .any(|c| c.kind == AssertionKind::ValidJson && !c.passed)
                    );
                    assert!(
                        rep.checks
                            .iter()
                            .any(|c| c.kind == AssertionKind::MaxLatencyMs && !c.passed)
                    );
                }
                other => panic!("expected Done for slot B, got {other:?}"),
            }
        });
    });
}

#[test]
fn live_eval_mode_cancel_and_ab_assertion_case_selection() {
    use promptlens_core::eval_structure::{EvalCase, OutputAssertions};

    run_headless_gpui_test(move |cx| async move {
        let entity = cx.update(|cx| {
            cx.new(|_| {
                let mut s = AppState::new();
                s.eval_cases = vec![EvalCase {
                    id: "case-json".into(),
                    name: "JSON case".into(),
                    request: "Produce JSON".into(),
                    language: "en".into(),
                    must_keep: vec![],
                    forbidden_patterns: vec![],
                    expected_lead_command: None,
                    max_chars: None,
                    enabled: true,
                    output_assertions: OutputAssertions {
                        must_be_json: true,
                        contains: vec!["ok".into()],
                        ..Default::default()
                    },
                }];
                s
            })
        });

        let token = CancellationToken::new();
        let token_check = token.clone();

        cx.update(|cx| {
            entity.update(cx, |s, cx| {
                assert_eq!(s.eval_mode, EvalMode::Offline);
                s.set_eval_mode(EvalMode::Live, cx);
                assert_eq!(s.eval_mode, EvalMode::Live);

                s.eval_live_run = Some(LiveEvalRunState {
                    generation: 1,
                    running: true,
                    completed: 1,
                    total: 4,
                    report: None,
                    error: None,
                    cancel: token,
                });
                assert!(s.is_live_eval_running());

                // Switching back to Offline must immediately cancel any in-flight live run.
                s.set_eval_mode(EvalMode::Offline, cx);
                assert!(!s.is_live_eval_running());
                assert!(token_check.is_cancelled());

                // Selecting an EvalCase populates A/B assertions; clearing resets them.
                s.select_ab_assertion_case(Some("case-json".into()), cx);
                assert_eq!(s.ab_assertions_case_id.as_deref(), Some("case-json"));
                assert!(s.ab_assertions.must_be_json);
                assert_eq!(s.ab_assertions.contains, vec!["ok".to_string()]);

                s.select_ab_assertion_case(None, cx);
                assert!(s.ab_assertions_case_id.is_none());
                assert!(s.ab_assertions.is_empty());
            });
        });
    });
}

#[test]
fn background_fidelity_check_applies_report_and_respects_generation_and_text_guards() {
    run_headless_gpui_test(move |mut cx| async move {
        let entity = cx.update(|cx| cx.new(|_| AppState::new()));

        // 1. Completed non-truncated, non-bypassed result runs fidelity off UI thread and stores findings.
        let (gen1, pending) = cx.update(|cx| {
            entity.update(cx, |s, _| {
                let (generation, _) = s.begin_enhance_state("Fix login flow".into());
                assert!(s.advance_gathered_for_gen(generation, &ContextBlock::default()));
                let outcome = RunOutcome {
                    result: Ok(EnhanceOutput {
                        text: "Update src/invented_auth.rs to fix login flow".into(),
                        truncated: false,
                        profile_id: Some("p1".into()),
                        model: Some("m1".into()),
                        ms: 25,
                        bypassed: false,
                        attempts: Vec::new(),
                    }),
                    labels: HashMap::new(),
                    prompt_secrets: 0,
                    sent_prompt: "Fix login flow".into(),
                    redactions: Vec::new(),
                    redacted_files: Vec::new(),
                    telemetry: None,
                    dropped_attachments: Vec::new(),
                    fidelity_context: Some("src/real_file.rs\n".into()),
                };
                assert!(
                    s.apply_enhance_outcome(
                        generation,
                        &outcome,
                        &ContextBlock::default(),
                        "Fix login flow".into(),
                        QuickSel::Auto,
                        Lang::En,
                    )
                    .is_some()
                );
                let pending = s.pending_fidelity_check(
                    generation,
                    outcome.sent_prompt,
                    outcome.fidelity_context,
                );
                (generation, pending)
            })
        });

        let (sent, context, result_text) = pending.expect("expected pending fidelity check");
        let weak = entity.downgrade();
        super::enhance::run_background_fidelity_check(
            weak,
            &mut cx,
            gen1,
            sent.clone(),
            context.clone(),
            result_text.clone(),
        )
        .await;

        cx.update(|cx| {
            let s = entity.read(cx);
            let fidelity = s.current_fidelity().expect("expected fidelity report");
            assert!(
                fidelity
                    .report
                    .added
                    .iter()
                    .any(|f| f.text.contains("src/invented_auth.rs"))
            );
        });

        // 2. Stale generation (cancelled or superseded run) must not overwrite state.fidelity.
        cx.update(|cx| {
            entity.update(cx, |s, _| {
                s.fidelity = None;
                s.begin_cancel_enhance();
            });
        });
        let weak = entity.downgrade();
        super::enhance::run_background_fidelity_check(
            weak,
            &mut cx,
            gen1,
            sent.clone(),
            context.clone(),
            result_text.clone(),
        )
        .await;
        cx.update(|cx| {
            let s = entity.read(cx);
            assert!(s.fidelity.is_none());
        });

        // 3. Result text edited while background check was in flight must discard stale report.
        let gen2 = cx.update(|cx| {
            entity.update(cx, |s, _| {
                let (generation, _) = s.begin_enhance_state("Fix login flow".into());
                assert!(s.advance_gathered_for_gen(generation, &ContextBlock::default()));
                let outcome = RunOutcome {
                    result: Ok(EnhanceOutput {
                        text: "Update src/invented_auth.rs".into(),
                        truncated: false,
                        profile_id: Some("p1".into()),
                        model: Some("m1".into()),
                        ms: 25,
                        bypassed: false,
                        attempts: Vec::new(),
                    }),
                    labels: HashMap::new(),
                    prompt_secrets: 0,
                    sent_prompt: "Fix login flow".into(),
                    redactions: Vec::new(),
                    redacted_files: Vec::new(),
                    telemetry: None,
                    dropped_attachments: Vec::new(),
                    fidelity_context: Some(String::new()),
                };
                assert!(
                    s.apply_enhance_outcome(
                        generation,
                        &outcome,
                        &ContextBlock::default(),
                        "Fix login flow".into(),
                        QuickSel::Auto,
                        Lang::En,
                    )
                    .is_some()
                );
                // User edits the result text before the background check finishes.
                s.result.as_mut().unwrap().text = "Edited by user".into();
                generation
            })
        });
        let weak = entity.downgrade();
        super::enhance::run_background_fidelity_check(
            weak,
            &mut cx,
            gen2,
            "Fix login flow".into(),
            String::new(),
            "Update src/invented_auth.rs".into(),
        )
        .await;
        cx.update(|cx| {
            let s = entity.read(cx);
            assert!(s.fidelity.is_none());
        });
    });
}

#[test]
fn pending_fidelity_check_skips_truncated_bypassed_and_stale_states() {
    let mut s = AppState::new();
    let (gen_trunc, _) = s.begin_enhance_state("prompt".into());
    assert!(s.advance_gathered_for_gen(gen_trunc, &ContextBlock::default()));
    let truncated_outcome = RunOutcome {
        result: Ok(EnhanceOutput {
            text: "partial src/invented.rs".into(),
            truncated: true,
            profile_id: Some("p1".into()),
            model: Some("m1".into()),
            ms: 10,
            bypassed: false,
            attempts: Vec::new(),
        }),
        labels: HashMap::new(),
        prompt_secrets: 0,
        sent_prompt: "prompt".into(),
        redactions: Vec::new(),
        redacted_files: Vec::new(),
        telemetry: None,
        dropped_attachments: Vec::new(),
        fidelity_context: Some(String::new()),
    };
    assert!(
        s.apply_enhance_outcome(
            gen_trunc,
            &truncated_outcome,
            &ContextBlock::default(),
            "prompt".into(),
            QuickSel::Auto,
            Lang::En,
        )
        .is_some()
    );
    assert!(
        s.pending_fidelity_check(gen_trunc, "prompt".into(), Some(String::new()))
            .is_none()
    );

    let (gen_bypass, _) = s.begin_enhance_state("prompt".into());
    assert!(s.advance_gathered_for_gen(gen_bypass, &ContextBlock::default()));
    let bypassed_outcome = RunOutcome {
        result: Ok(EnhanceOutput {
            text: "bypassed src/invented.rs".into(),
            truncated: false,
            profile_id: None,
            model: None,
            ms: 1,
            bypassed: true,
            attempts: Vec::new(),
        }),
        labels: HashMap::new(),
        prompt_secrets: 0,
        sent_prompt: "prompt".into(),
        redactions: Vec::new(),
        redacted_files: Vec::new(),
        telemetry: None,
        dropped_attachments: Vec::new(),
        fidelity_context: Some(String::new()),
    };
    assert!(
        s.apply_enhance_outcome(
            gen_bypass,
            &bypassed_outcome,
            &ContextBlock::default(),
            "prompt".into(),
            QuickSel::Auto,
            Lang::En,
        )
        .is_some()
    );
    assert!(
        s.pending_fidelity_check(gen_bypass, "prompt".into(), Some(String::new()))
            .is_none()
    );
    assert!(
        s.pending_fidelity_check(gen_bypass + 1, "prompt".into(), Some(String::new()))
            .is_none()
    );
}

fn attach_busy_fresh_reader(state: &mut AppState, for_text: &str) -> CancellationToken {
    let token = CancellationToken::new();
    state.fresh_reader = FreshReaderUiState {
        busy: true,
        output: None,
        error: None,
        for_text: for_text.into(),
        generation: state.fresh_reader.generation.wrapping_add(1),
        cancel: Some(token.clone()),
    };
    token
}

#[test]
fn fresh_reader_cancellation_fires_across_state_mutations_and_drop() {
    // 1. FreshReaderUiState::clear()
    let mut state = AppState::new();
    let tok_clear = attach_busy_fresh_reader(&mut state, "v1");
    state.fresh_reader.clear();
    assert!(tok_clear.is_cancelled());
    assert!(!state.fresh_reader.busy);
    assert!(state.fresh_reader.cancel.is_none());

    // 2. begin_enhance_state
    let tok_begin = attach_busy_fresh_reader(&mut state, "v1");
    let _ = state.begin_enhance_state("new prompt".into());
    assert!(tok_begin.is_cancelled());

    // 3. undo_state
    state.result = Some(sample_enhanced("v2", "orig"));
    state.push_undo(UndoEntry {
        text: "orig".into(),
        result: Some(sample_enhanced("v1", "orig")),
    });
    let tok_undo = attach_busy_fresh_reader(&mut state, "v2");
    assert!(state.undo_state().is_some());
    assert!(tok_undo.is_cancelled());

    // 4. switch_result_version_state
    let tok_switch = attach_busy_fresh_reader(&mut state, "v1");
    state.switch_result_version_state(sample_enhanced("v3", "orig"));
    assert!(tok_switch.is_cancelled());

    // 5. push_result_undo_and_replace
    let tok_replace = attach_busy_fresh_reader(&mut state, "v3");
    assert!(state.push_result_undo_and_replace("v4".into()));
    assert!(tok_replace.is_cancelled());

    // 6. Late completion from a cancelled generation must not overwrite newer state or token.
    let old_gen = state.fresh_reader.generation;
    let newer_tok = attach_busy_fresh_reader(&mut state, "v4");
    assert_ne!(state.fresh_reader.generation, old_gen);
    if state.fresh_reader.generation == old_gen {
        state.fresh_reader.busy = false;
        state.fresh_reader.cancel = None;
        state.fresh_reader.output = Some("stale".into());
    }
    assert!(state.fresh_reader.busy);
    assert!(state.fresh_reader.output.is_none());
    assert!(!newer_tok.is_cancelled());

    // 7. AppState::drop cancels active token.
    drop(state);
    assert!(newer_tok.is_cancelled());
}

#[test]
fn invalid_swarm_selection_fails_the_enhance_instead_of_running_without_swarm() {
    use promptlens_core::swarm::{SwarmSelectionMode, SwarmTemplateId};
    let mut state = AppState::new();
    state.enhance_gen = 1;
    assert!(state.improve_swarm_mode.is_off() && state.improve_skill_mode.is_off());
    assert_eq!(state.resolve_improve_directives(), Ok((None, None)));

    state.improve_swarm_mode = SwarmSelectionMode::Manual(SwarmTemplateId::Boost);
    assert!(matches!(
        state.resolve_improve_directives(),
        Ok((None, Some(_)))
    ));

    state.improve_swarm_mode = SwarmSelectionMode::Combined(Vec::new());
    let err = state.resolve_improve_directives().unwrap_err();
    assert!(state.apply_join_error_for_gen(1, err.clone()));
    assert!(matches!(state.phase, Phase::Failed { .. }));
    assert!(!state.apply_join_error_for_gen(2, err));
}

#[test]
fn resolve_editor_instructions_and_clear_directives_keep_origins_in_sync() {
    use promptlens_core::skills::catalog::PLAN;
    use promptlens_core::skills::enhance::SkillSelectionMode;
    use promptlens_core::skills::origins::reason;
    use promptlens_core::swarm::{SwarmSelectionMode, SwarmTemplateId};

    let mut state = AppState::new();
    let prompt = "migrar fila de envio";
    state.set_improve_skill_mode_state(SkillSelectionMode::Manual(PLAN.into()), prompt);
    state.set_improve_swarm_mode_state(SwarmSelectionMode::Manual(SwarmTemplateId::Boost), prompt);

    let origins = state.record_previewed_origins(prompt);
    let expected_skill_id = format!("skill:{PLAN}");
    assert!(
        origins
            .iter()
            .any(|o| o.id == expected_skill_id && o.is_active())
    );
    assert!(
        origins
            .iter()
            .any(|o| o.id == "swarm:boost" && o.is_active())
    );
    assert!(
        origins
            .iter()
            .any(|o| o.id == "directives:harmony" && o.reason == reason::DIRETIVAS_HARMONIA)
    );
    assert!(state.check_editor_origins(prompt).is_some());

    // Clearing skill removes skill & harmony and refreshes previewed_origins so check_editor_origins
    // does not falsely block.
    state.set_improve_skill_mode_state(SkillSelectionMode::Off, prompt);
    assert!(state.improve_skill_mode.is_off());
    assert!(state.check_editor_origins(prompt).is_some());

    let after_skill_clear = state.resolve_editor_instructions(prompt);
    assert!(
        !after_skill_clear
            .origins
            .iter()
            .any(|o| o.id.starts_with("skill:"))
    );
    assert!(
        !after_skill_clear
            .origins
            .iter()
            .any(|o| o.id == "directives:harmony")
    );
    assert!(
        after_skill_clear
            .origins
            .iter()
            .any(|o| o.id == "swarm:boost")
    );

    state.set_improve_swarm_mode_state(SwarmSelectionMode::Off, prompt);
    assert!(state.improve_swarm_mode.is_off());
    assert!(state.check_editor_origins(prompt).is_some());

    let after_all_clear = state.resolve_editor_instructions(prompt);
    assert!(
        !after_all_clear
            .origins
            .iter()
            .any(|o| o.id.starts_with("skill:"))
    );
    assert!(
        !after_all_clear
            .origins
            .iter()
            .any(|o| o.id.starts_with("swarm:"))
    );
    assert!(
        !after_all_clear
            .origins
            .iter()
            .any(|o| o.id == "directives:harmony")
    );
}

#[test]
fn active_directive_labels_format_skill_and_swarm_modes_by_language() {
    use promptlens_core::skills::catalog::{PLAN, REVIEW};
    use promptlens_core::skills::enhance::SkillSelectionMode;
    use promptlens_core::swarm::{SwarmSelectionMode, SwarmTemplateId};

    let mut state = AppState::new();
    state.lang = Lang::PtBr;
    assert_eq!(state.active_skill_directive_label(), None);
    assert_eq!(state.active_swarm_directive_label(), None);

    state.improve_skill_mode = SkillSelectionMode::Auto;
    state.improve_swarm_mode = SwarmSelectionMode::Auto;
    assert_eq!(
        state.active_skill_directive_label().as_deref(),
        Some("Skills: Automático")
    );
    assert_eq!(
        state.active_swarm_directive_label().as_deref(),
        Some("Enxame: Automático")
    );

    state.improve_skill_mode = SkillSelectionMode::Combined(vec![PLAN.into(), REVIEW.into()]);
    state.improve_swarm_mode = SwarmSelectionMode::Manual(SwarmTemplateId::SwarmParallelImpl);
    let skill_pt = state.active_skill_directive_label().unwrap();
    assert!(skill_pt.starts_with("Skills: "));
    assert!(skill_pt.contains(" + "));
    let swarm_pt = state.active_swarm_directive_label().unwrap();
    assert!(swarm_pt.starts_with("Enxame: "));

    state.lang = Lang::En;
    state.improve_skill_mode = SkillSelectionMode::Auto;
    state.improve_swarm_mode = SwarmSelectionMode::Auto;
    assert_eq!(
        state.active_skill_directive_label().as_deref(),
        Some("Skills: Auto")
    );
    assert_eq!(
        state.active_swarm_directive_label().as_deref(),
        Some("Swarm: Auto")
    );

    state.improve_skill_mode = SkillSelectionMode::Combined(Vec::new());
    state.improve_swarm_mode = SwarmSelectionMode::Combined(Vec::new());
    assert_eq!(state.active_skill_directive_label(), None);
    assert_eq!(state.active_swarm_directive_label(), None);
}
