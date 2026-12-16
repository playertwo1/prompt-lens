use super::*;

pub fn projects_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    window: &Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let filter = this.inp.project_filter.read(cx).value().to_string();
    let filter_focused = this
        .inp
        .project_filter
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let entries = project_entries(s, &filter);
    let pinned: Vec<(usize, &Project)> = entries
        .iter()
        .enumerate()
        .filter(|(_, p)| p.pinned)
        .collect();
    let recent: Vec<(usize, &Project)> = entries
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.pinned)
        .collect();
    let row = |i: usize, project: &Project, pinned_section: bool| {
        let project_c = project.clone();
        let pin_target = project.clone();
        let active = this.pop_sel == i;
        let current = s.project.as_ref().is_some_and(|c| c.key == project.key);
        ui.menu_row(
            ("proj", i),
            active,
            this.focus.get(format!("pop-proj:{}", project.key), cx),
        )
        .justify_between()
        .when(active, |d| d.border_l_2().border_color(p.primary()))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    ui.label(project.name.clone())
                        .text_color(if current { p.primary() } else { p.text() })
                        .truncate(),
                )
                .child(
                    ui.mono(project.path.clone(), TEXT_MICRO)
                        .text_color(p.muted())
                        .truncate(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when(active, |d| d.child(ui.micro("↵").text_color(p.primary())))
                .child(if pinned_section {
                    ui.micro(ui.l.t("context.unpin")).into_any_element()
                } else {
                    ui.micro(crate::state::ago(ui.l.lang(), project.last_used_ms))
                        .into_any_element()
                })
                .child(
                    ui.icon_btn(
                        ("pin", i),
                        "★",
                        if pinned_section {
                            ui.l.t("ui.unpin_project")
                        } else {
                            ui.l.t("ui.pin_project")
                        },
                        true,
                        this.focus.get(format!("pop-pin:{}", project.key), cx),
                    )
                    .text_color(if pinned_section {
                        p.primary()
                    } else {
                        p.muted()
                    })
                    .on_activate(cx, move |this, _window, cx| {
                        let project = pin_target.clone();
                        cx.stop_propagation();
                        this.st.update(cx, |s, cx| s.toggle_pin(&project, cx));
                    }),
                ),
        )
        .on_activate(cx, move |this, window, cx| {
            let prompt = this.composer_text(cx);
            let project = project_c.clone();
            this.st
                .update(cx, |s, cx| s.select_project(Some(project), prompt, cx));
            this.close_pop(window, cx);
        })
    };
    let none_index = entries.len();
    let panel = ui
        .popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("context.project"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div().flex_none().px(px(10.)).py(px(8.)).child(
                ui.field_frame()
                    .when(filter_focused, |d| {
                        d.border_color(p.primary()).shadow(focus_ring(p))
                    })
                    .child(
                        gpui_component::input::Input::new(&this.inp.project_filter)
                            .appearance(false)
                            .bordered(false),
                    ),
            ),
        )
        .child(
            div()
                .id("projects-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(6.))
                .pb(px(6.))
                .flex()
                .flex_col()
                .when(!pinned.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(4.))
                            .child(ui.micro(ui.l.t("ui.pinned")).text_color(p.muted())),
                    )
                    .children(pinned.iter().map(|(i, pr)| row(*i, pr, true)))
                })
                .when(!recent.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(4.))
                            .child(ui.micro(ui.l.t("ui.recent")).text_color(p.muted())),
                    )
                    .children(recent.iter().map(|(i, pr)| row(*i, pr, false)))
                })
                .when(show_projects_empty(&filter, entries.is_empty()), |d| {
                    d.child(
                        div().px(px(10.)).py(px(10.)).child(
                            ui.micro(ui.l.f("ui.projects_empty", &[("query", filter.trim())]))
                                .text_color(p.muted()),
                        ),
                    )
                })
                .child(
                    ui.menu_row(
                        "proj-none",
                        this.pop_sel == none_index,
                        this.focus.get("pop-proj-none", cx),
                    )
                    .when(this.pop_sel == none_index, |d| {
                        d.border_l_2().border_color(p.primary())
                    })
                    .flex_col()
                    .items_start()
                    .gap(px(0.))
                    .child(ui.label(ui.l.t("context.no_project")).text_color(p.text()))
                    .child(ui.micro(ui.l.t("ui.no_project_desc")).text_color(p.muted()))
                    .on_activate(cx, |this, window, cx| {
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.select_project(None, prompt, cx));
                        this.close_pop(window, cx);
                    }),
                ),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .p(px(6.))
                .child(
                    ui.menu_row(
                        "proj-add",
                        this.pop_sel == none_index + 1,
                        this.focus.get("pop-proj-add", cx),
                    )
                    .when(this.pop_sel == none_index + 1, |d| {
                        d.border_l_2().border_color(p.primary())
                    })
                    .justify_between()
                    .child(ui.label(ui.l.t("ui.add_folder")).text_color(p.text()))
                    .child(ui.kbd("Ctrl+O"))
                    .on_activate(cx, |this, window, cx| this.pick_folder(window, cx)),
                ),
        );
    panel.into_any_element()
}

pub(crate) fn quick_preview_line(text: &str, max: usize) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .trim();
    let mut out: String = line.chars().take(max).collect();
    if line.chars().count() > max {
        out.push('…');
    }
    out
}

pub fn quick_prompts_popover(
    this: &PromptLens,
    ui: &Ui,
    matches: &[QuickPromptMatch<'_>],
    width: f32,
    max_height: f32,
    window: &Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let compact = width < 400.0;
    let search_focused = this
        .inp
        .quick_search
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let query = this.inp.quick_search.read(cx).value();
    let match_count = matches.len();
    let filtering = !query.trim().is_empty() || this.quick_pop_scope != QuickScopeFilter::All;

    let scopes = [
        (QuickScopeFilter::All, "ui.quick_scope_all", "qp-scope-all"),
        (
            QuickScopeFilter::Project,
            "ui.quick_scope_badge_project",
            "qp-scope-project",
        ),
        (
            QuickScopeFilter::Global,
            "ui.quick_scope_global",
            "qp-scope-global",
        ),
    ];

    let rows: Vec<AnyElement> = matches
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let active = this.pop_sel == i;
            let armed = this.is_armed(&format!("quick:{}", m.prompt.id));
            let preview = if armed {
                ui.l.t("ui.quick_confirm_armed").to_string()
            } else {
                quick_preview_line(&m.prompt.text, if compact { 44 } else { 72 })
            };
            let is_project = !m.prompt.scope.is_global();
            let scope_badge = if is_project {
                ui.l.t("ui.quick_scope_badge_project")
            } else {
                ui.l.t("ui.quick_scope_global")
            };
            let delivery_badge = match m.prompt.delivery_mode {
                DeliveryMode::Send => ui.l.t("ui.quick_badge_send"),
                DeliveryMode::Insert => ui.l.t("ui.quick_badge_insert"),
            };
            let mut badges = div().flex().flex_none().items_center().gap(px(4.));
            if let Some(folder) = m.folder_name
                && !compact
            {
                badges = badges.child(ui.status_badge(p.text2(), p.hover(), folder.to_string()));
            }
            if !compact || is_project {
                badges = badges.child(ui.status_badge(
                    if is_project { p.primary() } else { p.text2() },
                    if is_project {
                        p.primary_tint()
                    } else {
                        p.hover()
                    },
                    scope_badge,
                ));
            }
            if let Some(slot) = m.prompt.pin_slot {
                badges = badges.child(ui.status_badge(
                    p.primary(),
                    p.primary_tint(),
                    ui.l.f("ui.quick_slot_badge", &[("n", &slot.to_string())]),
                ));
            }
            if m.prompt.confirm_2_clicks {
                badges = badges.child(ui.status_badge(
                    p.danger(),
                    p.danger_tint(),
                    ui.l.t("ui.quick_confirm_2_badge"),
                ));
            }
            if !compact {
                badges = badges.child(ui.status_badge(
                    if m.prompt.delivery_mode == DeliveryMode::Send {
                        p.warning()
                    } else {
                        p.text2()
                    },
                    if m.prompt.delivery_mode == DeliveryMode::Send {
                        p.warning_tint()
                    } else {
                        p.hover()
                    },
                    delivery_badge,
                ));
            }
            if active {
                badges = badges.child(ui.kbd("↵"));
            }

            ui.menu_row(
                ("quick-pop", i),
                active,
                this.focus.get(format!("pop-quick:{}", m.prompt.id), cx),
            )
            .justify_between()
            .gap(px(8.))
            .when(active && !armed, |d| {
                d.border_l_2().border_color(p.primary())
            })
            .when(armed, |d| {
                d.bg(p.danger_tint()).border_l_2().border_color(p.danger())
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .when_some(m.prompt.trigger.as_ref(), |d, trig| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(5.))
                                        .py(px(1.))
                                        .rounded(px(RADIUS_SM))
                                        .border_1()
                                        .border_color(if armed {
                                            p.danger()
                                        } else if active {
                                            p.primary()
                                        } else {
                                            p.border()
                                        })
                                        .bg(if armed {
                                            p.danger_tint()
                                        } else if active {
                                            p.primary_tint()
                                        } else {
                                            p.surface()
                                        })
                                        .font_family(ui.fonts.mono.clone())
                                        .text_size(px(TEXT_MICRO))
                                        .line_height(px(14.))
                                        .text_color(if armed { p.danger() } else { p.primary() })
                                        .child(trig.clone()),
                                )
                            })
                            .child(
                                ui.label(m.prompt.title.clone())
                                    .min_w_0()
                                    .text_color(if armed { p.danger() } else { p.text() })
                                    .truncate(),
                            ),
                    )
                    .child(
                        ui.micro(preview)
                            .text_color(if armed { p.danger() } else { p.muted() })
                            .truncate(),
                    ),
            )
            .child(badges)
            .on_activate_shift(cx, move |this, shift, window, cx| {
                pop_apply_with_shift(this, Pop::QuickPrompts, i, shift, window, cx);
            })
            .into_any_element()
        })
        .collect();

    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.quick_title"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div()
                .flex_none()
                .px(px(10.))
                .py(px(8.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .border_b_1()
                .border_color(p.border())
                .child(
                    ui.field_frame()
                        .when(search_focused, |d| {
                            d.border_color(p.primary()).shadow(focus_ring(p))
                        })
                        .child(
                            gpui_component::input::Input::new(&this.inp.quick_search)
                                .appearance(false)
                                .bordered(false),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .children(scopes.into_iter().map(|(scope, label_key, id)| {
                            let selected = this.quick_pop_scope == scope;
                            ui.pill(id, ui.l.t(label_key), selected, this.focus.get(id, cx))
                                .px(px(9.))
                                .py(px(2.))
                                .on_activate(cx, move |this, window, cx| {
                                    this.quick_pop_scope = scope;
                                    this.pop_sel = 0;
                                    this.inp
                                        .quick_search
                                        .update(cx, |input, cx| input.focus(window, cx));
                                    cx.notify();
                                })
                        })),
                ),
        )
        .child(
            div()
                .id("quick-pop-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .when(rows.is_empty(), |d| {
                    d.child(
                        div().px(px(10.)).py(px(14.)).child(
                            ui.body_sm(if filtering {
                                ui.l.t("ui.quick_search_empty")
                            } else {
                                ui.l.t("ui.quick_empty")
                            })
                            .text_color(p.muted()),
                        ),
                    )
                })
                .children(rows),
        )
        .child(
            div()
                .flex_none()
                .px(px(12.))
                .py(px(7.))
                .border_t_1()
                .border_color(p.border())
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(10.))
                        .child(shortcut_hint(ui, "↑↓", ui.l.t("ui.tab_navigate")))
                        .child(shortcut_hint(ui, "Enter", ui.l.t("ui.quick_run")))
                        .child(shortcut_hint(ui, "Shift+Enter", ui.l.t("ui.quick_append"))),
                )
                .child(
                    ui.micro(ui.l.f("ui.quick_matches_count", &[("n", &match_count.to_string())]))
                        .text_color(p.muted()),
                ),
        )
        .into_any_element()
}

pub fn format_ctx_budget(l: L, used_chars: usize, budget_chars: usize) -> String {
    i18n::format_context_budget(l.lang(), used_chars, budget_chars, false)
}

pub fn format_ctx_budget_chars(l: L, used_chars: usize, budget_chars: usize) -> String {
    i18n::format_context_budget(l.lang(), used_chars, budget_chars, true)
}

pub fn level_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let budget_text = format_ctx_budget(ui.l, s.context_chars(), s.level.budget());
    let checklist: [(&str, Level); 7] = [
        ("ui.ctx_basic", Level::Basic),
        ("ui.ctx_item_rules", Level::PROJECT_FILES),
        ("ui.ctx_item_tree", Level::PROJECT_FILES),
        ("ui.ctx_item_git", Level::GIT_CHANGES),
        ("ui.ctx_item_diff", Level::GIT_CHANGES),
        ("ui.ctx_item_files", Level::GIT_CHANGES),
        ("ui.ctx_item_max", Level::Max),
    ];
    let panel =
        ui.popover_surface()
            .w(px(width))
            .max_h(px(max_height))
            .flex()
            .flex_col()
            .child(popover_header(
                ui,
                ui.l.t("ui.ctx_depth"),
                Some(
                    ui.mono(budget_text, TEXT_MICRO)
                        .text_color(p.text2())
                        .into_any_element(),
                ),
            ))
            .child(
                div()
                    .id("level-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(div().flex().flex_col().p(px(6.)).children(
                        LEVELS.iter().enumerate().map(|(i, level)| {
                            let active = s.level == *level;
                            ui.menu_row(
                                ("level", i),
                                this.pop_sel == i,
                                this.focus.get(format!("pop-level:{i}"), cx),
                            )
                            .child(
                                div().min_w(px(30.)).child(
                                    ui.mono(format!("{}/5", i + 1), TEXT_MICRO)
                                        .text_color(if active { p.primary() } else { p.muted() }),
                                ),
                            )
                            .child(
                                ui.label(ui.l.t(level_label_key(*level)))
                                    .text_color(if active { p.primary() } else { p.text() }),
                            )
                            .when(active, |d| {
                                d.child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .justify_end()
                                        .text_color(p.primary())
                                        .child("✓"),
                                )
                            })
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    let prompt = this.composer_text(cx);
                                    this.st
                                        .update(cx, |s, cx| s.set_level(LEVELS[i], prompt, cx));
                                    this.close_pop(window, cx);
                                },
                            )
                        }),
                    ))
                    .child(
                        div()
                            .border_t_1()
                            .border_color(p.border())
                            .px(px(14.))
                            .py(px(10.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .children(checklist.iter().map(|(key, min)| {
                                let on = s.level.at_least(*min) && s.level != Level::Off;
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(ui.checkbox_mark(on))
                                    .child(ui.body_sm(ui.l.t(key)).text_color(if on {
                                        p.text()
                                    } else {
                                        p.muted()
                                    }))
                            })),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(p.border())
                    .px(px(14.))
                    .py(px(8.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(ui.micro(ui.l.t("ui.ctx_select_hint")))
                    .child(
                        ui.micro(if s.prefs.mask_secrets {
                            ui.l.t("ui.secret_filter_on")
                        } else {
                            ui.l.t("ui.secret_filter_off")
                        })
                        .text_color(if s.prefs.mask_secrets {
                            p.success()
                        } else {
                            p.warning()
                        }),
                    ),
            );
    panel.into_any_element()
}

pub fn skills_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let entries = skill_entries(ui, s);
    let count = entries.len().to_string();
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.skills"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div()
                .id("skills-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .children(entries.into_iter().enumerate().map(|(i, e)| {
                    let selected =
                        s.quick == e.quick.clone().unwrap_or(QuickSel::Auto) && e.quick.is_some();
                    ui.menu_row(
                        ("skill", i),
                        this.pop_sel == i,
                        this.focus.get(format!("pop-skill:{i}"), cx),
                    )
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                ui.label(e.title)
                                    .text_color(if selected { p.primary() } else { p.text() })
                                    .truncate(),
                            )
                            .child(ui.micro(e.desc).text_color(p.muted()).truncate()),
                    )
                    .child(
                        ui.mono(e.trigger, TEXT_MICRO)
                            .text_color(p.text2())
                            .flex_none(),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Skills, i, window, cx)
                    })
                })),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .px(px(14.))
                .py(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .child(ui.micro(ui.l.t("ui.nav_hint")))
                .child(ui.micro(ui.l.f("ui.skills_count", &[("count", &count)]))),
        )
        .into_any_element()
}

pub fn cli_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let n = s.clis.len();
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.send_to_agent"),
            Some(ui.micro(s.project_name()).into_any_element()),
        ))
        .child(
            div()
                .id("cli-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .children(s.clis.iter().enumerate().map(|(i, cli)| {
                    let name = match cli.kind {
                        promptlens_core::cli_runner::CliKind::ClaudeCode => "Claude Code CLI",
                        promptlens_core::cli_runner::CliKind::Codex => "Codex CLI",
                        promptlens_core::cli_runner::CliKind::AgyCli => "Agy CLI",
                        promptlens_core::cli_runner::CliKind::CustomCli => "CLI",
                    };
                    let armed = this.is_armed(&format!("cli:{i}"));
                    ui.menu_row(
                        ("cli", i),
                        this.pop_sel == i,
                        this.focus.get(format!("pop-cli:{i}"), cx),
                    )
                    .justify_between()
                    .when(armed, |d| {
                        d.bg(p.danger_tint()).border_1().border_color(p.danger())
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                ui.label(name)
                                    .text_color(if armed { p.danger() } else { p.text() })
                                    .truncate(),
                            )
                            .child(
                                ui.mono(
                                    if armed {
                                        ui.l.t("ui.confirm_launch").to_string()
                                    } else {
                                        cli.binary.clone()
                                    },
                                    TEXT_MICRO,
                                )
                                .text_color(if armed { p.danger() } else { p.muted() })
                                .truncate(),
                            ),
                    )
                    .child(ui.kbd((i + 1).to_string()).flex_none())
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Cli, i, window, cx)
                    })
                })),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .p(px(6.))
                .child(
                    ui.menu_row(
                        "cli-wt",
                        this.pop_sel == n,
                        this.focus.get("pop-cli-wt", cx),
                    )
                    .justify_between()
                    .when(this.is_armed(&format!("cli:{n}")), |d| {
                        d.bg(p.danger_tint()).border_1().border_color(p.danger())
                    })
                    .child(
                        ui.label(if this.is_armed(&format!("cli:{n}")) {
                            ui.l.t("ui.confirm_launch")
                        } else {
                            ui.l.t("ui.open_wt")
                        })
                        .text_color(
                            if this.is_armed(&format!("cli:{n}")) {
                                p.danger()
                            } else {
                                p.text()
                            },
                        ),
                    )
                    .child(ui.kbd("Ctrl+T"))
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Cli, n, window, cx)
                    }),
                ),
        )
        .child(
            div()
                .flex_none()
                .px(px(14.))
                .pb(px(8.))
                .child(ui.micro(ui.l.t("ui.paste_hint")).text_color(p.muted())),
        )
        .into_any_element()
}

pub fn menu_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    pop: Pop,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let items: Vec<(String, bool, Option<CustomStyleColor>)> = if pop == Pop::Style {
        matching_styles(ui, s, &this.style_query)
            .into_iter()
            .map(|choice| {
                (
                    choice.label(ui),
                    choice.is_selected(&s.settings.style),
                    choice.color(),
                )
            })
            .collect()
    } else {
        menu_items(ui, s, pop)
            .into_iter()
            .map(|(label, selected)| (label, selected, None))
            .collect()
    };
    let first_custom_index = if pop == Pop::Style {
        let has_builtin = items.iter().any(|(_, _, color)| color.is_none());
        if has_builtin {
            items.iter().position(|(_, _, color)| color.is_some())
        } else {
            None
        }
    } else {
        None
    };
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .when(pop == Pop::Style, |d| {
            d.child(
                div().flex_none().p(px(8.)).child(
                    ui.micro(format!(
                        "{}   {}▏   Ctrl+Shift+S",
                        ui.l.t("ui.search_style"),
                        this.style_query
                    ))
                    .text_color(p.primary()),
                ),
            )
        })
        .child(
            div()
                .id("menu-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .when(pop == Pop::Style && items.is_empty(), |d| {
                    d.child(
                        div().px(px(10.)).py(px(10.)).child(
                            ui.micro(ui.l.f("ui.style_empty", &[("query", &this.style_query)]))
                                .text_color(p.muted()),
                        ),
                    )
                })
                .children(
                    items
                        .into_iter()
                        .enumerate()
                        .map(|(i, (label, selected, color))| {
                            let show_divider = first_custom_index == Some(i);
                            let row = ui
                                .menu_row(
                                    ("menu", i),
                                    this.pop_sel == i,
                                    this.focus.get(format!("pop-menu:{i}"), cx),
                                )
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .min_w_0()
                                        .when_some(color, |d, c| {
                                            d.child(
                                                div()
                                                    .w(px(8.))
                                                    .h(px(8.))
                                                    .rounded_full()
                                                    .flex_none()
                                                    .bg(p.custom_style_color(c)),
                                            )
                                        })
                                        .child(ui.label(label).min_w_0().truncate().text_color(
                                            if selected { p.primary() } else { p.text() },
                                        )),
                                )
                                .when(selected, |d| {
                                    d.child(div().text_color(p.primary()).flex_none().child("✓"))
                                })
                                .on_activate(cx, move |this, window, cx| {
                                    pop_apply(this, pop, i, window, cx)
                                });
                            div()
                                .when(show_divider, |d| {
                                    d.mt(px(4.))
                                        .pt(px(4.))
                                        .border_t_1()
                                        .border_color(p.border())
                                })
                                .child(row)
                        }),
                ),
        )
        .into_any_element()
}
