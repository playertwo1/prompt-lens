use super::*;

/// Selo do topo do resultado: `Melhorado em 1.3s · Claude Code` ou `Fallback ativo · ...`.
pub fn result_badge(ui: &Ui, s: &AppState) -> Option<AnyElement> {
    let r = s.result.as_ref()?;
    let p = ui.p;
    let secs = format!("{:.1}", r.ms as f64 / 1000.0);
    let (color, tint, text) = if r.bypassed {
        (
            p.text2(),
            p.hover(),
            ui.l.f("ui.kept_as_is", &[("model", &ui.l.t("note.command_only"))]),
        )
    } else if r.truncated {
        (
            p.warning(),
            p.warning_tint(),
            ui.l.f(
                "ui.truncated_badge",
                &[("secs", &secs), ("model", &r.model)],
            ),
        )
    } else if r.fell_back.is_some() {
        (
            p.warning(),
            p.warning_tint(),
            ui.l.f(
                "ui.fallback_active",
                &[("model", &r.model), ("secs", &secs)],
            ),
        )
    } else {
        (
            p.success(),
            p.success_tint(),
            ui.l.f("ui.improved_in", &[("secs", &secs), ("model", &r.model)]),
        )
    };
    let tip = text.clone();
    Some(
        ui.status_badge(color, tint, text)
            .id("result-badge")
            .min_w_0()
            .max_w(px(210.))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
            .into_any_element(),
    )
}

/// Cabeçalho do resultado: badge do modo rápido + ações inline (`Back to input`, `Compare`,
/// `Regenerate` no Modo Flutuante, além de `Undo` e `Edit draft`).
pub fn result_header(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    floating_actions: bool,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let Some(result) = &s.result else {
        return div().into_any_element();
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(9999.))
                        .bg(p.primary_tint())
                        .child(
                            ui.micro(ui.l.t(result.quick.label_key()))
                                .text_color(p.primary()),
                        ),
                )
                .child(ui.body_sm(ui.l.t("ui.ready_for_delivery")).truncate()),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .when(floating_actions, |d| {
                    d.child(
                        ui.btn_ghost(
                            "back-to-input",
                            ui.l.t("ui.back_to_input"),
                            this.focus.get("back-to-input", cx),
                        )
                        .on_activate(cx, |this, window, cx| this.return_to_input(window, cx)),
                    )
                    .child(
                        ui.btn_ghost(
                            "floating-compare",
                            if this.comparing {
                                ui.l.t("ui.result")
                            } else {
                                ui.l.t("ui.compare_short")
                            },
                            this.focus.get("floating-compare", cx),
                        )
                        .when(this.comparing, |b| {
                            b.bg(p.primary_tint()).text_color(p.primary())
                        })
                        .on_activate(cx, |this, _window, cx| {
                            this.toggle_comparing(cx);
                        }),
                    )
                    .child(
                        ui.btn_ghost(
                            "floating-regenerate",
                            ui.l.t("ui.regenerate"),
                            this.focus.get("floating-regenerate", cx),
                        )
                        .on_activate(cx, |this, _window, cx| this.regenerate(cx)),
                    )
                })
                .child({
                    let can_undo = !s.undo.is_empty();
                    let undo_label = format!("↶ {}", ui.l.t("ui.undo"));
                    let undo_focus = this.focus.get("undo", cx);
                    if can_undo && this.is_armed("undo-discard-draft") {
                        ui.btn_confirm("undo", undo_label, true, undo_focus)
                    } else {
                        ui.btn_ghost_state("undo", undo_label, can_undo, undo_focus)
                    }
                    .when(can_undo, |d| {
                        d.on_activate(cx, |this, _window, cx| this.undo_result(cx))
                    })
                })
                .child(if this.editing_draft {
                    ui.btn_ghost(
                        "edit-draft",
                        ui.l.t("ui.done_editing"),
                        this.focus.get("edit-draft", cx),
                    )
                    .on_activate(cx, |this, window, cx| this.finish_editing_draft(window, cx))
                } else {
                    ui.btn_ghost(
                        "edit-draft",
                        format!("✎ {}", ui.l.t("ui.edit_draft")),
                        this.focus.get("edit-draft", cx),
                    )
                    .on_activate(cx, |this, window, cx| this.start_editing_draft(window, cx))
                }),
        )
        .into_any_element()
}

/// Corpo rolável do cartão de resultado (markdown ou editor de rascunho) + dica de rolagem.
pub fn result_body_card(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let Some(result) = &s.result else {
        return div().into_any_element();
    };
    let show_scroll_hint = !this.editing_draft && this.result_list_has_scroll_more();
    let result_card_body: AnyElement = if this.editing_draft {
        div()
            .id("result-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&this.result_scroll)
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border())
            .bg(p.card())
            .p(px(14.))
            .child(
                div().w_full().child(
                    Textarea::new(&this.inp.draft)
                        .aria_label(ui.l.t("ui.edit_draft"))
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .into_any_element()
    } else {
        let parsed = this.cached_markdown(&result.text);
        let block_count = parsed.blocks.len();
        this.sync_result_list(block_count);
        let fonts = ui.fonts.clone();
        div()
            .id("result-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border())
            .bg(p.card())
            .p(px(14.))
            .child(
                list(this.result_list.clone(), move |ix, _window, _cx| {
                    let Some(block) = parsed.blocks.get(ix) else {
                        return div().into_any_element();
                    };
                    div()
                        .w_full()
                        .min_w_0()
                        .when(ix + 1 < block_count, |d| d.pb(px(4.)))
                        .child(markdown::render_block(p, &fonts, ix, block))
                        .into_any_element()
                })
                .flex_1()
                .w_full()
                .min_h_0(),
            )
            .into_any_element()
    };
    let can_refine = !s.phase.busy() && !this.inp.followup.read(cx).value().trim().is_empty();
    let refine_btn = div()
        .id("refine-submit")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .when(can_refine, |d| {
            d.bg(p.primary_tint())
                .border_color(p.primary())
                .cursor_pointer()
                .hover(|h| h.bg(p.primary_ring()))
                .focusable_ring(this.focus.get("refine-submit", cx), p)
                .on_activate(cx, |this, _window, cx| this.refine(cx))
        })
        .when(!can_refine, |d| d.bg(p.card()).border_color(p.border()))
        .child(ui.label(ui.l.t("ui.refine")).text_color(if can_refine {
            p.primary()
        } else {
            p.muted()
        }))
        .child(ui.kbd("Enter"));
    let followup_bar = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.primary())
        .bg(p.surface())
        .child(
            div()
                .flex_none()
                .pl(px(2.))
                .text_size(px(TEXT_SMALL))
                .text_color(p.primary())
                .child(crate::icons::mark("✦")),
        )
        .child(
            div().flex_1().min_w_0().child(
                gpui_component::input::Input::new(&this.inp.followup)
                    .appearance(false)
                    .bordered(false),
            ),
        )
        .child(refine_btn);
    const FRESH_READER_BODY_MAX_H: f32 = 112.0;
    let fresh_reader_card: Option<AnyElement> = s.current_fresh_reader().map(|fr| {
        let mut actions = div().flex().flex_none().items_center().gap(px(4.));
        if fr.busy {
            actions = actions.child(
                ui.btn_ghost(
                    "fresh-reader-cancel",
                    ui.l.t("improve.cancel"),
                    this.focus.get("fresh-reader-cancel", cx),
                )
                .on_activate(cx, |this, _window, cx| this.cancel_fresh_reader(cx)),
            );
        } else {
            if let Some(out) = &fr.output {
                let copy_out = out.clone();
                actions = actions.child(
                    ui.btn_ghost(
                        "fresh-reader-copy",
                        ui.l.t("ui.copy"),
                        this.focus.get("fresh-reader-copy", cx),
                    )
                    .on_activate(cx, move |this, _window, cx| {
                        this.copy_text(copy_out.clone(), cx);
                    }),
                );
            }
            actions = actions.child(
                ui.btn_ghost(
                    "fresh-reader-dismiss",
                    ui.l.t("ui.fresh_reader_dismiss"),
                    this.focus.get("fresh-reader-dismiss", cx),
                )
                .on_activate(cx, |this, _window, cx| this.dismiss_fresh_reader(cx)),
            );
        }
        let body: AnyElement = if fr.busy {
            ui.body_sm(ui.l.t("ui.fresh_reader_loading"))
                .text_color(p.text2())
                .into_any_element()
        } else if let Some(err) = &fr.error {
            ui.body_sm(ui.l.fresh_reader_error(err))
                .text_color(p.warning())
                .into_any_element()
        } else if let Some(out) = &fr.output {
            gpui_component::text::TextView::markdown("fresh-reader-output", out.clone())
                .selectable(true)
                .text_size(px(TEXT_SMALL))
                .text_color(p.text2())
                .into_any_element()
        } else {
            div().into_any_element()
        };
        div()
            .id("fresh-reader-card")
            .flex()
            .flex_col()
            .flex_none()
            .overflow_hidden()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if fr.error.is_some() {
                p.warning()
            } else {
                p.border()
            })
            .bg(p.card())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(12.))
                    .pt(px(6.))
                    .pb(px(2.))
                    .child(
                        ui.label(ui.l.t("ui.fresh_reader_title"))
                            .text_color(p.text()),
                    )
                    .child(actions),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(12.))
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(p.border())
                    .child(
                        ui.micro(ui.l.t("ui.fresh_reader_hint"))
                            .text_color(p.muted()),
                    ),
            )
            .child(
                div()
                    .id("fresh-reader-scroll")
                    .max_h(px(FRESH_READER_BODY_MAX_H))
                    .overflow_y_scroll()
                    .px(px(12.))
                    .py(px(8.))
                    .child(body),
            )
            .into_any_element()
    });
    let fresh_reader_trigger_row: Option<AnyElement> = if fresh_reader_card.is_none() {
        let fr_busy = s.fresh_reader.busy;
        Some(
            div()
                .id("fresh-reader-utility-row")
                .flex()
                .flex_none()
                .items_center()
                .justify_end()
                .gap(px(6.))
                .child(
                    ui.btn_ghost_state(
                        "fresh-reader-btn",
                        ui.l.t("ui.fresh_reader_btn"),
                        !fr_busy,
                        this.focus.get("fresh-reader-btn", cx),
                    )
                    .when(!fr_busy, |d| {
                        d.on_activate(cx, |this, _window, cx| this.run_fresh_reader(cx))
                    }),
                )
                .into_any_element(),
        )
    } else {
        None
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .gap(px(6.))
        .child(result_card_body)
        .when(show_scroll_hint, |d| d.child(ui.scroll_hint()))
        .children(fresh_reader_card)
        .children(fresh_reader_trigger_row)
        .child(followup_bar)
        .into_any_element()
}

/// Cartão com o resultado em markdown (ou o editor de rascunho), com rolagem.
pub fn result_card(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    if s.result.is_none() {
        return div().into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .gap(px(8.))
        .child(result_header(this, ui, s, false, cx))
        .child(result_body_card(this, ui, s, cx))
        .into_any_element()
}

/// Selo do topo enquanto transmite ao vivo: `● Claude Code · Sonnet · 1.8s` ou âmbar quando truncado.
pub fn streaming_badge(ui: &Ui, s: &AppState) -> Option<AnyElement> {
    if !s.phase.busy() {
        return None;
    }
    let st = s.stream.as_ref()?;
    let p = ui.p;
    let secs = format!("{:.1}", st.started_at.elapsed().as_secs_f64());
    let (dot_color, border_color, bg_color, text_color, label) = if st.truncated {
        (
            p.warning(),
            p.warning(),
            p.warning_tint(),
            p.warning(),
            ui.l.f(
                "ui.truncated_badge",
                &[("secs", &secs), ("model", &st.model)],
            ),
        )
    } else {
        (
            p.primary(),
            p.border(),
            p.card(),
            p.text2(),
            format!("{} · {secs}s", st.model),
        )
    };
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(border_color)
            .bg(bg_color)
            .child(div().size(px(6.)).rounded(px(9999.)).bg(dot_color))
            .child(ui.mono(label, TEXT_MICRO).text_color(text_color))
            .into_any_element(),
    )
}

/// Banner âmbar exibido quando a resposta parou no limite de tokens e o texto foi preservado.
pub fn truncation_banner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let result = s.result.as_ref()?;
    if !result.truncated {
        return None;
    }
    let p = ui.p;
    let active_profile_id = result.profile_id.clone();
    let model_open = this.pop == Some(Pop::Model);
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .flex_none()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.warning())
            .bg(p.warning_tint())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(180.))
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .child(ui.micro("⚠").text_color(p.warning()))
                            .child(
                                ui.micro(ui.l.t("ui.truncated_title"))
                                    .text_color(p.warning())
                                    .font_weight(FontWeight::SEMIBOLD),
                            ),
                    )
                    .child(
                        ui.body_sm(ui.l.t("ui.truncated_desc"))
                            .text_color(p.text2()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .flex_none()
                    .child(
                        ui.btn_primary(
                            "trunc-continue",
                            ui.l.t("ui.continue"),
                            None,
                            this.focus.get("trunc-continue", cx),
                        )
                        .px(px(10.))
                        .py(px(4.))
                        .text_size(px(TEXT_SMALL))
                        .line_height(px(16.))
                        .flex_none()
                        .on_activate(cx, |this, _window, cx| this.continue_truncated(cx)),
                    )
                    .child(
                        ui.btn_secondary(
                            "trunc-switch-model",
                            format!("{} ▾", ui.l.t("ui.switch_model")),
                            this.focus.get("trunc-switch-model", cx),
                        )
                        .px(px(8.))
                        .py(px(4.))
                        .text_size(px(TEXT_SMALL))
                        .line_height(px(16.))
                        .flex_none()
                        .when(model_open, |b| b.border_color(p.primary()))
                        .on_activate_at(cx, |this, anchor, window, cx| {
                            this.open_pop_at(Pop::Model, anchor, window, cx);
                        }),
                    )
                    .child(
                        ui.btn_ghost(
                            "trunc-raise-limit",
                            ui.l.t("ui.raise_limit"),
                            this.focus.get("trunc-raise-limit", cx),
                        )
                        .px(px(8.))
                        .py(px(4.))
                        .text_size(px(TEXT_SMALL))
                        .line_height(px(16.))
                        .flex_none()
                        .on_activate(cx, move |this, window, cx| {
                            this.open_profile_modal_in_workbench(
                                active_profile_id.as_deref(),
                                ModalFocusTarget::MaxTokens,
                                window,
                                cx,
                            )
                        }),
                    ),
            )
            .into_any_element(),
    )
}

/// Pílula compacta para voltar ao final do streaming quando o usuário rolou para cima.
pub fn jump_to_latest_button(
    this: &PromptLens,
    ui: &Ui,
    id: &'static str,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(10.))
        .py(px(3.))
        .rounded(px(9999.))
        .border_1()
        .border_color(p.primary())
        .bg(p.primary_tint())
        .cursor_pointer()
        .text_size(px(TEXT_MICRO))
        .line_height(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.primary())
        .hover(|h| h.bg(p.hover()))
        .focusable_ring(this.focus.get(id, cx), p)
        .child(crate::icons::mark("↓"))
        .child(crate::widgets::spoken(ui.l.t("ui.jump_to_latest")))
        .on_activate(cx, |this, _window, cx| this.jump_stream_to_latest(cx))
        .into_any_element()
}

pub fn progress_view(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    show_cancel: bool,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    if s.phase == Phase::Calling
        && let Some(stream) = &s.stream
    {
        let status_text = if stream.truncated {
            ui.l.t("ui.truncated_title").to_string()
        } else if stream.text.is_empty() {
            ui.l.f("ui.calling", &[("model", &stream.model)])
        } else {
            ui.l.t("ui.streaming").to_string()
        };
        let show_jump_to_latest = !this.stream_auto_follow && this.stream_has_scroll_more();
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.primary())
                            .bg(p.primary_tint())
                            .child(
                                ui.micro(ui.l.t(s.quick.label_key()))
                                    .text_color(p.primary()),
                            ),
                    )
                    .when(stream.truncated, |d| {
                        d.child(div().size(px(6.)).rounded(px(9999.)).bg(p.warning()))
                    })
                    .child(if stream.truncated {
                        ui.body_sm(status_text)
                            .text_color(p.warning())
                            .font_weight(FontWeight::MEDIUM)
                    } else {
                        ui.body_sm(status_text).text_color(p.text2())
                    }),
            )
            .when(show_cancel, |d| {
                d.child(
                    ui.btn_secondary(
                        "cancel-enhance",
                        ui.l.t("improve.cancel"),
                        this.focus.get("cancel-enhance", cx),
                    )
                    .child(ui.kbd("Esc"))
                    .on_activate(cx, |this, _window, cx| {
                        this.st.update(cx, |s, cx| s.cancel_enhance(cx))
                    }),
                )
            });

        let scroll_body: AnyElement = if stream.text.is_empty() {
            this.sync_stream_list(s.enhance_gen(), 0, 0);
            div()
                .id("stream-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .items_center()
                        .gap(px(8.))
                        .py(px(12.))
                        .child(div().size(px(8.)).rounded(px(9999.)).bg(p.primary()))
                        .child(
                            ui.body_sm(ui.l.t("ui.waiting_first_token"))
                                .text_color(p.text2()),
                        ),
                )
                .into_any_element()
        } else {
            let parsed = this.cached_markdown(&stream.text);
            let block_count = parsed.blocks.len();
            this.sync_stream_list(s.enhance_gen(), block_count, stream.text.len());
            let truncated = stream.truncated;
            let fonts = ui.fonts.clone();
            div()
                .id("stream-scroll")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    list(this.stream_list.clone(), move |ix, _window, _cx| {
                        if let Some(block) = parsed.blocks.get(ix) {
                            div()
                                .w_full()
                                .min_w_0()
                                .pb(px(4.))
                                .child(markdown::render_block(p, &fonts, ix, block))
                                .into_any_element()
                        } else if ix == parsed.blocks.len() {
                            let cursor_color = if truncated { p.warning() } else { p.primary() };
                            div()
                                .w(px(2.))
                                .h(px(15.))
                                .bg(cursor_color)
                                .into_any_element()
                        } else {
                            div().into_any_element()
                        }
                    })
                    .flex_1()
                    .w_full()
                    .min_h_0(),
                )
                .into_any_element()
        };

        return div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(10.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(if stream.truncated {
                p.warning()
            } else {
                p.border()
            })
            .bg(p.card())
            .p(px(14.))
            .child(head)
            .child(scroll_body)
            .when(show_jump_to_latest, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .child(jump_to_latest_button(this, ui, "stream-jump-to-latest", cx)),
                )
            })
            .into_any_element();
    }

    let text = match &s.phase {
        Phase::Gathering => ui.l.t("ui.gathering").to_string(),
        _ => {
            let model = s
                .chain_labels()
                .first()
                .cloned()
                .unwrap_or_else(|| "…".into());
            ui.l.f("ui.calling", &[("model", &model)])
        }
    };
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().size(px(8.)).rounded(px(9999.)).bg(p.primary()))
                .child(ui.text(text)),
        )
        .when(show_cancel, |d| {
            d.child(
                ui.btn_secondary(
                    "cancel-enhance",
                    ui.l.t("improve.cancel"),
                    this.focus.get("cancel-enhance", cx),
                )
                .child(ui.kbd("Esc"))
                .on_activate(cx, |this, _window, cx| {
                    this.st.update(cx, |s, cx| s.cancel_enhance(cx))
                }),
            )
        })
        .into_any_element()
}

/// Barra de entrega: `Disparar CLI ▾`, `Copiar`, `Colar de volta  Ctrl+Enter`.
pub fn delivery_bar(
    this: &PromptLens,
    ui: &Ui,
    enabled: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    // Botões `flex_none` para nunca encolher o texto; `flex_wrap` quebra linha em vez de cortar.
    div()
        .flex()
        .flex_wrap()
        .justify_end()
        .items_center()
        .gap(px(8.))
        .child(
            ui.btn_secondary_state(
                "fire-cli",
                format!("⌨ {}  ▾", ui.l.t("ui.fire_cli")),
                enabled,
                this.focus.get("fire-cli", cx),
            )
            .flex_none()
            .when(enabled, |d| {
                d.on_activate(cx, |this, window, cx| this.open_pop(Pop::Cli, window, cx))
            }),
        )
        .child(
            ui.btn_secondary_state(
                "copy",
                format!("⧉ {}", ui.l.t("ui.copy")),
                enabled,
                this.focus.get("copy", cx),
            )
            .flex_none()
            .when(enabled, |d| {
                d.on_activate(cx, |this, window, cx| this.copy_delivery(window, cx))
            }),
        )
        .child(
            ui.btn_primary_state(
                "paste-back",
                ui.l.t("ui.paste_back"),
                Some("Ctrl+Enter"),
                enabled,
                this.focus.get("paste-back", cx),
            )
            .flex_none()
            .when(enabled, |d| {
                d.on_activate(cx, |this, window, cx| this.paste_back(window, cx))
            }),
        )
}

/// Cartão inline de configuração inicial quando nenhum provedor de IA está ativo.
/// Compartilhado entre Modo Flutuante e aba Melhorar.
pub fn setup_card(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    id_prefix: &'static str,
    cx: &Context<PromptLens>,
) -> AnyElement {
    setup_card_inner(this, ui, s, id_prefix, false, cx)
}

/// Variante compacta do cartão de configuração inicial para o Modo Mini.
pub fn setup_card_compact(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    id_prefix: &'static str,
    cx: &Context<PromptLens>,
) -> AnyElement {
    setup_card_inner(this, ui, s, id_prefix, true, cx)
}

pub(super) fn setup_card_inner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    id_prefix: &'static str,
    compact: bool,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let has_clis = !s.clis.is_empty();
    let has_env_keys = !s.detected_env_vars.is_empty();
    let pad_x = if compact { 10. } else { 12. };
    let pad_y = if compact { 8. } else { 10. };
    let gap = if compact { 6. } else { 8. };

    div()
        .flex()
        .flex_col()
        .gap(px(gap))
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.primary())
        .bg(p.primary_tint())
        .child(ui.title_md(ui.l.t("ui.setup_title")))
        .child(ui.body_sm(ui.l.t("ui.setup_desc")).text_color(p.text2()))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(gap))
                .child(
                    ui.btn_primary(
                        (id_prefix, 0usize),
                        ui.l.t("ui.setup_configure"),
                        None,
                        this.focus.get(format!("{id_prefix}-setup-configure"), cx),
                    )
                    .on_activate(cx, |this, window, cx| this.open_provider_setup(window, cx)),
                )
                .when(has_clis, |d| {
                    d.child(
                        ui.btn_secondary(
                            (id_prefix, 1usize),
                            ui.l.t("ui.cli_add_all"),
                            this.focus.get(format!("{id_prefix}-setup-add-clis"), cx),
                        )
                        .on_activate(cx, |this, _window, cx| {
                            this.st.update(cx, |s, cx| {
                                s.add_detected_clis(None, cx);
                            });
                        }),
                    )
                })
                .when(has_env_keys, |d| {
                    d.child(
                        ui.btn_secondary(
                            (id_prefix, 2usize),
                            ui.l.t("ui.setup_use_env_keys"),
                            this.focus.get(format!("{id_prefix}-setup-env-keys"), cx),
                        )
                        .on_activate(cx, |this, _window, cx| {
                            this.st.update(cx, |s, cx| {
                                s.enable_env_keys_and_seed_profiles(cx);
                            });
                        }),
                    )
                }),
        )
        .into_any_element()
}

// ------------------------------------------------------------------------------------------
// Popovers
// ------------------------------------------------------------------------------------------
