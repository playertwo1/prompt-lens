use super::*;

pub fn handle_inline_trigger_key_down(
    this: &mut PromptLens,
    event: &KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if !this.has_active_inline_triggers(cx) {
        return;
    }
    let no_mods = !event.keystroke.modifiers.control
        && !event.keystroke.modifiers.alt
        && !event.keystroke.modifiers.platform;
    let no_shift = !event.keystroke.modifiers.shift;
    match event.keystroke.key.as_str() {
        "down" if no_mods => {
            cx.stop_propagation();
            this.select_inline_trigger_delta(1, cx);
        }
        "up" if no_mods => {
            cx.stop_propagation();
            this.select_inline_trigger_delta(-1, cx);
        }
        "tab" if no_mods && no_shift => {
            cx.stop_propagation();
            this.confirm_inline_trigger(this.inline_triggers.selected, window, cx);
        }
        // Enter fica com o `PressEnter` do campo: tratado aqui também, um só Enter confirmava e enviava.
        "escape" => {
            cx.stop_propagation();
            this.dismiss_inline_triggers(cx);
        }
        _ => {}
    }
}

pub fn composer_card(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let st = this.st.clone();
    let composer = Textarea::new(&this.inp.composer)
        .appearance(false)
        .bordered(false)
        .on_paste(move |item, _window, cx| {
            if let Some((name, bytes)) = clipboard_image(item) {
                st.update(cx, |s, cx| s.add_attachment_bytes(name, bytes, cx));
                true
            } else {
                false
            }
        });
    let card = div()
        .id("composer-card")
        .flex()
        .flex_col()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.primary())
        .bg(p.card())
        .px(px(12.))
        .pt(px(8.))
        .pb(px(8.))
        .gap(px(6.))
        .capture_key_down(cx.listener(handle_inline_trigger_key_down))
        .drag_over::<ExternalPaths>(move |d, _, _, _| d.bg(p.primary_tint()))
        .on_drop(
            cx.listener(|this, paths: &ExternalPaths, _window, cx| this.on_drop_paths(paths, cx)),
        )
        .child(div().w_full().child(composer))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .children(s.attachments.iter().enumerate().map(|(i, a)| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.hover())
                                .child(
                                    div()
                                        .text_size(px(TEXT_MICRO))
                                        .text_color(p.text2())
                                        .child(crate::icons::mark("⎘")),
                                )
                                .child(ui.mono(a.name.clone(), TEXT_MICRO))
                                .child(
                                    ui.icon_btn_danger(
                                        ("rm-attachment", i),
                                        "✕",
                                        ui.l.t("ui.remove_attachment"),
                                        this.focus.get(format!("rm-attachment:{i}"), cx),
                                    )
                                    .on_activate(
                                        cx,
                                        move |this, _window, cx| {
                                            this.st.update(cx, |s, cx| s.remove_attachment(i, cx));
                                        },
                                    ),
                                )
                        }))
                        .children(s.ephemeral_mentions.iter().enumerate().map(|(i, mention)| {
                            let (label, url_state, retry_url, tooltip_text) = match mention {
                                promptlens_core::context::EphemeralMention::File(path) => {
                                    (path.clone(), None, None, None)
                                }
                                promptlens_core::context::EphemeralMention::Folder(path) => {
                                    (format!("{path}/"), None, None, None)
                                }
                                promptlens_core::context::EphemeralMention::GitDiff => {
                                    ("git-diff".to_owned(), None, None, None)
                                }
                                promptlens_core::context::EphemeralMention::Url(url) => {
                                    let status = s
                                        .url_mention_states
                                        .get(url)
                                        .cloned()
                                        .unwrap_or(crate::state::UrlMentionStatus::Loading);
                                    let tip = match &status {
                                        crate::state::UrlMentionStatus::Failed(err) => {
                                            format!("{url} — {err}")
                                        }
                                        _ => url.clone(),
                                    };
                                    let retry =
                                        matches!(status, crate::state::UrlMentionStatus::Failed(_))
                                            .then(|| url.clone());
                                    (
                                        promptlens_core::context::format_url_chip_label(url),
                                        Some(status),
                                        retry,
                                        Some(tip),
                                    )
                                }
                            };
                            let is_failed = matches!(
                                url_state,
                                Some(crate::state::UrlMentionStatus::Failed(_))
                            );
                            let status_badge = url_state.as_ref().map(|st| match st {
                                crate::state::UrlMentionStatus::Loading => ui.status_badge(
                                    p.text2(),
                                    p.hover(),
                                    ui.l.t("ui.mention_url_loading"),
                                ),
                                crate::state::UrlMentionStatus::Ready => ui.status_badge(
                                    p.primary(),
                                    p.surface(),
                                    ui.l.t("ui.mention_url_ready"),
                                ),
                                crate::state::UrlMentionStatus::Failed(_) => ui.status_badge(
                                    p.danger(),
                                    p.danger_tint(),
                                    ui.l.t("ui.mention_url_failed"),
                                ),
                            });
                            div()
                                .id(("mention-chip", i))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(if is_failed { p.danger() } else { p.primary() })
                                .bg(if is_failed {
                                    p.danger_tint()
                                } else {
                                    p.primary_tint()
                                })
                                .when_some(tooltip_text, |d, tip| {
                                    d.tooltip(move |window, cx| {
                                        gpui_component::tooltip::Tooltip::new(tip.clone())
                                            .build(window, cx)
                                    })
                                })
                                .child(
                                    div()
                                        .text_size(px(TEXT_MICRO))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if is_failed {
                                            p.danger()
                                        } else {
                                            p.primary()
                                        })
                                        .child("@"),
                                )
                                .child(ui.mono(label, TEXT_MICRO))
                                .when_some(status_badge, |d, badge| d.child(badge))
                                .when_some(retry_url, |d, url| {
                                    d.child(
                                        ui.icon_btn(
                                            ("retry-mention", i),
                                            "↻",
                                            ui.l.t("ui.mention_url_retry"),
                                            true,
                                            this.focus.get(format!("retry-mention:{i}"), cx),
                                        )
                                        .on_activate(
                                            cx,
                                            move |this, _window, cx| {
                                                let draft = this.composer_text(cx);
                                                let url = url.clone();
                                                this.st.update(cx, |s, cx| {
                                                    s.retry_url_mention(url, draft, cx)
                                                });
                                            },
                                        ),
                                    )
                                })
                                .child(
                                    ui.icon_btn_danger(
                                        ("rm-mention", i),
                                        "✕",
                                        ui.l.t("ui.remove_mention"),
                                        this.focus.get(format!("rm-mention:{i}"), cx),
                                    )
                                    .on_activate(
                                        cx,
                                        move |this, _window, cx| {
                                            let draft = this.composer_text(cx);
                                            this.st.update(cx, |s, cx| {
                                                s.remove_ephemeral_mention(i, draft, cx)
                                            });
                                        },
                                    ),
                                )
                        }))
                        .child(
                            ui.btn_ghost(
                                "attach",
                                format!("+ {}", ui.l.t("ui.attach")),
                                this.focus.get("attach", cx),
                            )
                            .on_activate(cx, |this, _window, cx| this.pick_attachments(cx)),
                        ),
                )
                .child(
                    ui.btn_ghost("skills", ui.l.t("ui.skills"), this.focus.get("skills", cx))
                        .child(ui.kbd("Ctrl+/"))
                        .on_activate(cx, |this, window, cx| {
                            this.open_pop(Pop::Skills, window, cx)
                        }),
                ),
        );
    let sdd_preview = sdd_preview_text(ui.l, &this.composer_text(cx), s);
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(card)
        .when_some(sdd_preview, |d, line| {
            d.child(
                div()
                    .id("sdd-command-preview")
                    .px(px(4.))
                    .child(ui.micro(line).text_color(p.text2())),
            )
        })
        .children(inline_trigger_popover(this, ui, s, false, cx))
}

/// Linha discreta de prévia para comandos SDD no editor: só informa objetivo e insumos ausentes.
pub fn sdd_preview_text(l: crate::i18n::L, draft: &str, s: &AppState) -> Option<String> {
    use promptlens_core::prompts::{
        SddArtifact, SddIntent, recognize_sdd_command, sdd_missing_inputs,
    };

    let info = recognize_sdd_command(draft)?;
    let goal_key = match info.intent {
        SddIntent::Specify => "ui.sdd_goal_specify",
        SddIntent::Clarify => "ui.sdd_goal_clarify",
        SddIntent::Plan => "ui.sdd_goal_plan",
        SddIntent::Tasks => "ui.sdd_goal_tasks",
        SddIntent::Implement => "ui.sdd_goal_implement",
        SddIntent::Analyze => "ui.sdd_goal_analyze",
        SddIntent::Checklist => "ui.sdd_goal_checklist",
        SddIntent::Converge => "ui.sdd_goal_converge",
        SddIntent::OpenSpecProposal => "ui.sdd_goal_openspec_proposal",
        SddIntent::OpenSpecApply => "ui.sdd_goal_openspec_apply",
        SddIntent::Constitution => "ui.sdd_goal_constitution",
    };
    let goal = l.t(goal_key);
    let mut labels: Vec<&str> = s
        .context
        .iter()
        .filter(|c| !s.excluded.contains(&c.id))
        .flat_map(|c| [c.label.as_str(), c.id.as_str()])
        .collect();
    for att in &s.attachments {
        labels.push(att.name.as_str());
    }
    let structure_id = match &s.quick {
        crate::state::QuickSel::Structure(id) => Some(id.as_str()),
        _ => None,
    };
    let missing = sdd_missing_inputs(info.intent, &labels, structure_id);
    if missing.is_empty() {
        Some(goal.to_string())
    } else {
        let missing_text: Vec<String> = missing
            .into_iter()
            .map(|a| {
                match a {
                    SddArtifact::Spec => l.t("ui.sdd_artifact_spec"),
                    SddArtifact::Plan => l.t("ui.sdd_artifact_plan"),
                    SddArtifact::Tasks => l.t("ui.sdd_artifact_tasks"),
                }
                .to_string()
            })
            .collect();
        Some(l.f(
            "ui.sdd_missing_inputs",
            &[
                ("goal", goal.as_ref()),
                ("missing", &missing_text.join(", ")),
            ],
        ))
    }
}

pub fn inline_trigger_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    compact: bool,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    if this.pop.is_some() || this.quick_form.is_some() || this.inline_triggers.token.is_none() {
        return None;
    }
    let cursor = this.composer_caret_offset(cx)?;
    let draft = this.composer_text(cx);
    if this.inline_triggers.is_dismissed(&draft, cursor) {
        return None;
    }
    let p = ui.p;
    let preview_limit = if compact { 36 } else { 64 };
    let (row_px, row_py, row_gap, left_gap) = if compact {
        (8., 5., 6., 6.)
    } else {
        (12., 7., 10., 8.)
    };

    let (title_key, action_key, rows): (&'static str, &'static str, Vec<AnyElement>) = if let Some(
        lookup,
    ) =
        match_inline_triggers_at(
            &s.quick_lib.prompts,
            s.project_key().as_deref(),
            &draft,
            cursor,
        ) {
        let sel = this
            .inline_triggers
            .selected
            .min(lookup.matches.len().saturating_sub(1));
        let rows = lookup
            .matches
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let active = sel == i;
                let armed = this.is_armed(&format!("quick:{}", m.prompt.id));
                let is_project = !m.prompt.scope.is_global();
                let preview = if armed {
                    ui.l.t("ui.quick_confirm_armed").to_string()
                } else {
                    quick_preview_line(&m.prompt.text, preview_limit)
                };
                let scope_badge = if is_project {
                    ui.l.t("ui.quick_scope_badge_project")
                } else {
                    ui.l.t("ui.quick_scope_global")
                };

                let mut badges = div().flex().flex_none().items_center().gap(px(4.));
                badges = badges.child(ui.status_badge(
                    if is_project { p.primary() } else { p.text2() },
                    if is_project {
                        p.primary_tint()
                    } else {
                        p.hover()
                    },
                    scope_badge,
                ));
                if m.prompt.confirm_2_clicks {
                    badges = badges.child(ui.status_badge(
                        p.danger(),
                        p.danger_tint(),
                        ui.l.t("ui.quick_confirm_2_badge"),
                    ));
                }
                if m.prompt.delivery_mode == DeliveryMode::Send {
                    badges = badges.child(ui.status_badge(
                        p.warning(),
                        p.warning_tint(),
                        ui.l.t("ui.quick_badge_send"),
                    ));
                } else if !compact && active && !m.prompt.confirm_2_clicks {
                    badges = badges.child(ui.status_badge(
                        p.text2(),
                        p.hover(),
                        ui.l.t("ui.quick_badge_insert"),
                    ));
                }
                if active {
                    badges = badges.child(ui.kbd("↵"));
                }

                let trig_badge = div()
                    .flex_none()
                    .px(px(6.))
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
                    .line_height(px(15.))
                    .text_color(if armed {
                        p.danger()
                    } else if active {
                        p.primary()
                    } else {
                        p.text2()
                    })
                    .child(m.trigger.to_string());

                div()
                    .id(("inline-trigger-row", i))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(row_gap))
                    .px(px(row_px))
                    .py(px(row_py))
                    .cursor_pointer()
                    .when(i > 0, |d| d.border_t_1().border_color(p.border()))
                    .when(active && !armed, |d| d.bg(p.primary_tint()))
                    .when(armed, |d| d.bg(p.danger_tint()))
                    .when(!active && !armed, |d| d.hover(move |s| s.bg(p.hover())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.confirm_inline_trigger(i, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(left_gap))
                            .child(trig_badge)
                            .child(
                                ui.label(m.prompt.title.clone())
                                    .flex_none()
                                    .text_color(if armed { p.danger() } else { p.text() }),
                            )
                            .child(ui.micro(preview).min_w_0().truncate().text_color(if armed {
                                p.danger()
                            } else {
                                p.muted()
                            })),
                    )
                    .child(badges)
                    .into_any_element()
            })
            .collect();
        ("ui.trigger_pop_title", "ui.trigger_pop_expand", rows)
    } else {
        let lookup = this.inline_triggers.cached_mention.as_ref()?;
        let sel = this
            .inline_triggers
            .selected
            .min(lookup.matches.len().saturating_sub(1));
        let rows = lookup
            .matches
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let active = sel == i;
                let mut badges = div().flex().flex_none().items_center().gap(px(4.));
                badges = badges.child(ui.status_badge(
                    if active { p.primary() } else { p.text2() },
                    if active { p.primary_tint() } else { p.hover() },
                    ui.l.t(m.kind_key),
                ));
                if active {
                    badges = badges.child(ui.kbd("↵"));
                }
                let at_badge = div()
                    .flex_none()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(if active { p.primary() } else { p.border() })
                    .bg(if active {
                        p.primary_tint()
                    } else {
                        p.surface()
                    })
                    .font_family(ui.fonts.mono.clone())
                    .text_size(px(TEXT_MICRO))
                    .line_height(px(15.))
                    .text_color(if active { p.primary() } else { p.text2() })
                    .child("@");
                div()
                    .id(("inline-mention-row", i))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(row_gap))
                    .px(px(row_px))
                    .py(px(row_py))
                    .cursor_pointer()
                    .when(i > 0, |d| d.border_t_1().border_color(p.border()))
                    .when(active, |d| d.bg(p.primary_tint()))
                    .when(!active, |d| d.hover(move |s| s.bg(p.hover())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.confirm_inline_trigger(i, window, cx);
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(left_gap))
                            .child(at_badge)
                            .child(
                                ui.mono(m.label.clone(), TEXT_MICRO)
                                    .min_w_0()
                                    .truncate()
                                    .text_color(p.text()),
                            ),
                    )
                    .child(badges)
                    .into_any_element()
            })
            .collect();
        ("ui.mention_pop_title", "ui.mention_pop_add", rows)
    };

    let (hdr_px, hdr_py, hdr_gap) = if compact { (8., 4., 6.) } else { (12., 6., 8.) };
    let header = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(hdr_gap))
        .px(px(hdr_px))
        .py(px(hdr_py))
        .border_b_1()
        .border_color(p.border())
        .bg(p.surface())
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_MICRO))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text2())
                .child(ui.l.t(title_key).to_uppercase()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(ui.kbd("Tab"))
                .child(ui.micro("/").text_color(p.muted()))
                .child(ui.kbd("↵"))
                .child(ui.micro(ui.l.t(action_key)).text_color(p.muted()))
                .child(ui.micro("·").text_color(p.muted()))
                .child(ui.kbd("Esc"))
                .child(
                    ui.micro(ui.l.t("ui.trigger_pop_close"))
                        .text_color(p.muted()),
                ),
        );

    let popover = ui
        .popover_surface()
        .id("inline-trigger-popover")
        .flex()
        .flex_col()
        .min_h_0()
        .overflow_hidden()
        .child(header);

    let popover = if compact {
        popover.child(
            div()
                .id("inline-trigger-list")
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&this.inline_trigger_scroll)
                .children(rows),
        )
    } else {
        popover.children(rows)
    };

    Some(popover.into_any_element())
}

pub fn optimization_target_toggle(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    div()
        .id("optimization-target-toggle")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .p(px(2.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .children(
            OptimizationTarget::ALL
                .into_iter()
                .enumerate()
                .map(|(i, target)| {
                    let active = s.settings.optimization_target == target;
                    let key = match target {
                        OptimizationTarget::UserPrompt => "ui.target_user_prompt",
                        OptimizationTarget::SystemPrompt => "ui.target_system_prompt",
                    };
                    ui.pill(
                        ("target-mode", i),
                        ui.l.t(key),
                        active,
                        this.focus.get(format!("target-mode:{i}"), cx),
                    )
                    .on_activate(cx, move |this, _window, cx| {
                        this.st
                            .update(cx, |s, cx| s.set_optimization_target(target, cx));
                    })
                }),
        )
}

pub fn quick_pills(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .children(quick_choices().into_iter().enumerate().map(|(i, choice)| {
            let active = s.quick == choice;
            let label = ui.l.t(choice.label_key());
            ui.pill(
                ("quick", i),
                label,
                active,
                this.focus.get(format!("quick:{i}"), cx),
            )
            .on_activate(cx, move |this, _window, cx| {
                let choice = quick_choices()[i].clone();
                this.st.update(cx, |s, cx| s.set_quick(choice, cx));
            })
        }))
}

/// Botão compacto para abrir o popover de busca de Quick Prompts (`Ctrl+K`).
pub fn quick_prompts_trigger(
    this: &PromptLens,
    ui: &Ui,
    compact: bool,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let open = this.pop == Some(Pop::QuickPrompts);
    let id = if compact {
        "mini-quick-prompts"
    } else {
        "floating-quick-prompts-trigger"
    };
    let (gap, pad_x, pad_y) = if compact { (4., 6., 2.) } else { (6., 8., 3.) };
    let trigger = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(gap))
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(RADIUS_SM))
        .border_1()
        .cursor_pointer()
        .when(compact, |d| d.text_size(px(TEXT_MICRO)))
        .when(open, |d| {
            d.border_color(p.primary())
                .bg(p.primary_tint())
                .text_color(p.primary())
        })
        .when(!open, |d| {
            d.border_color(p.border())
                .bg(p.card())
                .text_color(p.text2())
                .hover(|h| {
                    h.bg(p.primary_tint())
                        .border_color(p.primary())
                        .text_color(p.primary())
                })
        })
        .focusable_ring(this.focus.get(id, cx), p);
    let trigger = if compact {
        let tip = ui.l.t("ui.quick_open_picker");
        trigger
            .aria_label(tip.clone())
            .child(crate::icons::mark("✦"))
            .child(ui.mono("Ctrl+K", TEXT_MICRO).text_color(if open {
                p.primary()
            } else {
                p.text2()
            }))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
    } else {
        trigger
            .child(ui.micro(ui.l.t("ui.quick_title")).text_color(if open {
                p.primary()
            } else {
                p.text()
            }))
            .child(ui.kbd("Ctrl+K"))
    };
    trigger
        .on_activate(cx, |this, window, cx| {
            this.open_pop(Pop::QuickPrompts, window, cx)
        })
        .into_any_element()
}

// ------------------------------------------------------------------------------------------
// Preview de contexto
// ------------------------------------------------------------------------------------------
