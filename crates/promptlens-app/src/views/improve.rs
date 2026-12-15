//! Aba **Melhorar** do Workbench (T3 Dark / T8 Light): composer, opções e checklist de contexto à
//! esquerda; resultado, progresso, desfazer e entrega à direita.

use crate::app::{Pop, PromptLens};
use crate::state::{AppState, Phase};
use crate::theme::{RADIUS_MD, RADIUS_SM, SIDEBAR_WIDTH, TEXT_MICRO, TEXT_SMALL};
use crate::views::shared::{
    composer_card, delivery_bar, dropped_attachments_banner, failure_view, fallback_log,
    format_ctx_budget_chars, level_summary, paste_recovery_banner, progress_view, quick_pills,
    result_badge, result_card, secrets_banner, secrets_banner_for_ab, setup_card, streaming_badge,
    structure_label, style_key, truncation_banner,
};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use gpui_component::input::Input;
use promptlens_core::prompts::Style;
use promptlens_core::rules::find_structure;

fn select_button(
    this: &PromptLens,
    ui: &Ui,
    id: &'static str,
    label: &'static str,
    value: String,
    pop: Pop,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(4.))
        .child(ui.micro(ui.l.t(label)).text_color(p.muted()))
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.border_control())
                .bg(p.card())
                .cursor_pointer()
                .hover(|d| d.bg(p.hover()))
                .focusable_ring(this.focus.get(id, cx), p)
                .child(ui.label(value).text_color(p.text()).truncate())
                .child(
                    div()
                        .text_size(px(TEXT_MICRO))
                        .text_color(p.muted())
                        .child("▾"),
                )
                .on_activate(cx, move |this, window, cx| this.open_pop(pop, window, cx)),
        )
}

fn options_row(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport_w: f32,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let style = Style::parse(&s.settings.style).unwrap_or(Style::Balanced);
    let output = match s.settings.output_language.as_str() {
        "en" => ui.l.t("ui.output_en"),
        "pt" => ui.l.t("ui.output_pt"),
        _ => ui.l.t("ui.output_auto"),
    };
    let structure = s
        .settings
        .structure_id
        .as_deref()
        .and_then(|id| find_structure(id, &s.structures))
        .map_or_else(
            || ui.l.t("ui.structure_none").to_string(),
            |st| structure_label(ui.l.lang(), &st.id, &st.label),
        );
    let cols = promptlens_platform::geometry::improve_option_cols(viewport_w);
    div()
        .grid()
        .grid_cols(cols)
        .gap(px(10.))
        .child(select_button(
            this,
            ui,
            "opt-style",
            "ui.style",
            ui.l.t(style_key(style)).to_string(),
            Pop::Style,
            cx,
        ))
        .child(select_button(
            this,
            ui,
            "opt-context",
            "ui.context",
            level_summary(ui, s.level),
            Pop::Level,
            cx,
        ))
        .child(select_button(
            this,
            ui,
            "opt-output",
            "ui.output",
            output.to_string(),
            Pop::Output,
            cx,
        ))
        .child(select_button(
            this,
            ui,
            "opt-structure",
            "ui.structure",
            structure,
            Pop::Structure,
            cx,
        ))
}

fn filter_drawer(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let excludes = s.effective_exclude_patterns();
    let ignore_notice = if s.ignore_files.files.is_empty() {
        None
    } else {
        let files = s.ignore_files.files.join(", ");
        let count = s.ignore_files.rule_count;
        let text = if count == 1 {
            ui.l.f("ui.ignore_file_detected_one", &[("files", &files)])
        } else {
            ui.l.f(
                "ui.ignore_file_detected",
                &[("files", &files), ("count", &count.to_string())],
            )
        };
        Some(text)
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(14.))
        .py(px(8.))
        .border_b_1()
        .border_color(p.border())
        .bg(p.surface())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .children(excludes.into_iter().enumerate().map(|(i, pat)| {
                    let remove_pat = pat.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(7.))
                        .py(px(2.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(p.border_control())
                        .bg(p.card())
                        .child(ui.mono(pat, TEXT_MICRO).text_color(p.text()))
                        .child(
                            div()
                                .id(("rm-excl", i))
                                .px(px(2.))
                                .rounded(px(3.))
                                .cursor_pointer()
                                .text_size(px(TEXT_MICRO))
                                .text_color(p.muted())
                                .hover(move |d| d.bg(p.danger_tint()).text_color(p.danger()))
                                .focusable_ring(this.focus.get(format!("rm-excl:{i}"), cx), p)
                                .child("×")
                                .on_activate(cx, move |this, _window, cx| {
                                    let prompt = this.composer_text(cx);
                                    let pat = remove_pat.clone();
                                    this.st.update(cx, |s, cx| {
                                        s.remove_exclude_pattern(&pat, prompt, cx)
                                    });
                                }),
                        )
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(170.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(p.border_control())
                        .bg(p.card())
                        .child(
                            Input::new(&this.inp.exclude_glob)
                                .appearance(false)
                                .bordered(false),
                        ),
                )
                .child(
                    ui.btn_ghost(
                        "restore-default-excludes",
                        ui.l.t("ui.restore_defaults"),
                        this.focus.get("restore-default-excludes", cx),
                    )
                    .text_color(p.primary())
                    .on_activate(cx, |this, _window, cx| {
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.restore_default_excludes(prompt, cx));
                    }),
                ),
        )
        .when_some(ignore_notice, |d, notice| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(ui.micro("ⓘ").text_color(p.muted()))
                    .child(ui.mono(notice, TEXT_MICRO).text_color(p.muted())),
            )
        })
}

fn context_checklist(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let used = s.context_chars();
    let secrets = s.active_context_secrets();
    let has_project = s.project.is_some();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .px(px(14.))
                .py(px(10.))
                .border_b_1()
                .border_color(p.border())
                .child(ui.label(ui.l.t("ui.project_context")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .when(has_project, |d| {
                            d.child(
                                div()
                                    .id("pin-file-btn")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(p.border_control())
                                    .bg(p.surface())
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.hover()))
                                    .focusable_ring(this.focus.get("pin-file-btn", cx), p)
                                    .child(ui.micro(ui.l.t("ui.pin_file")).text_color(p.text()))
                                    .on_activate(cx, |this, window, cx| {
                                        this.open_pop(Pop::PinFile, window, cx)
                                    }),
                            )
                            .child(
                                div()
                                    .id("toggle-filters-btn")
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .cursor_pointer()
                                    .when(this.filters_open, |d| {
                                        d.border_color(p.primary())
                                            .bg(p.primary_tint())
                                            .text_color(p.primary())
                                    })
                                    .when(!this.filters_open, |d| {
                                        d.border_color(p.border_control())
                                            .bg(p.surface())
                                            .text_color(p.text())
                                            .hover(move |s| s.bg(p.hover()))
                                    })
                                    .focusable_ring(this.focus.get("toggle-filters-btn", cx), p)
                                    .child(
                                        ui.micro(format!("▽ {}", ui.l.t("ui.filters"))).text_color(
                                            if this.filters_open {
                                                p.primary()
                                            } else {
                                                p.text()
                                            },
                                        ),
                                    )
                                    .on_activate(cx, |this, _window, cx| {
                                        this.filters_open = !this.filters_open;
                                        cx.notify();
                                    }),
                            )
                        })
                        .when(secrets > 0, |d| {
                            d.child(
                                ui.micro(
                                    ui.l.f(
                                        "ui.secrets_masked_n",
                                        &[("count", &secrets.to_string())],
                                    ),
                                )
                                .text_color(p.warning()),
                            )
                        })
                        .child(
                            div()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(9999.))
                                .bg(if used > 0 && used >= s.level.budget() {
                                    p.warning_tint()
                                } else {
                                    p.hover()
                                })
                                .child(
                                    ui.micro(format_ctx_budget_chars(ui.l, used, s.level.budget()))
                                        .text_color(if used > 0 && used >= s.level.budget() {
                                            p.warning()
                                        } else {
                                            p.text2()
                                        }),
                                ),
                        ),
                ),
        )
        .when(this.filters_open && has_project, |d| {
            d.child(filter_drawer(this, ui, s, cx))
        })
        .child(
            div()
                .id("context-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .when(s.context.is_empty(), |d| {
                    let text = if s.context_busy {
                        ui.l.t("ui.ctx_gathering")
                    } else {
                        ui.l.t("ui.ctx_empty")
                    };
                    d.child(div().p(px(10.)).child(ui.body_sm(text)))
                })
                .children(s.context.iter().enumerate().map(|(i, c)| {
                    let checked = !s.excluded.contains(&c.id);
                    let id = c.id.clone();
                    let pinned = c.pinned;
                    let openable =
                        matches!(c.kind.as_str(), "file" | "spec" | "rules") && s.project.is_some();
                    let open_label = c.label.clone();
                    let unpin_label = c.label.clone();
                    let trimmed = c.note.as_deref() == Some("trimmed");
                    let suffix = if trimmed {
                        ui.l.t("ui.truncated").to_string()
                    } else {
                        c.note.clone().unwrap_or_default()
                    };
                    let base = ui.l.f(
                        "ui.ctx_item_tokens",
                        &[
                            ("chars", &c.chars.to_string()),
                            ("tokens", &c.chars.div_ceil(4).to_string()),
                        ],
                    );
                    let note = if suffix.is_empty() {
                        base
                    } else {
                        format!("{base}  {suffix}")
                    };
                    ui.menu_row(
                        ("ctx-row", i),
                        false,
                        this.focus.get(format!("ctx-row:{}", c.id), cx),
                    )
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .min_w_0()
                            .child(ui.checkbox_mark(checked))
                            .when(pinned, |d| {
                                d.child(
                                    ui.micro(ui.l.t("ui.pinned_badge"))
                                        .text_color(p.primary())
                                        .flex_none(),
                                )
                            })
                            .child(
                                ui.mono(c.label.clone(), TEXT_SMALL)
                                    .text_color(if checked { p.text() } else { p.muted() })
                                    .truncate(),
                            )
                            .when(c.masked, |d| d.child(ui.micro("●").text_color(p.warning()))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(ui.mono(note, TEXT_MICRO).text_color(if trimmed {
                                p.warning()
                            } else {
                                p.muted()
                            }))
                            .when(openable, |d| {
                                d.child(
                                    ui.icon_btn(
                                        ("ctx-open", i),
                                        "↗",
                                        ui.l.t("ui.open_file"),
                                        true,
                                        this.focus.get(format!("ctx-open:{}", c.id), cx),
                                    )
                                    .on_activate(
                                        cx,
                                        move |this, _w, cx| {
                                            cx.stop_propagation();
                                            let label = open_label.clone();
                                            this.st
                                                .update(cx, |s, cx| s.open_context_file(label, cx));
                                        },
                                    ),
                                )
                            })
                            .when(pinned, |d| {
                                d.child(
                                    ui.icon_btn(
                                        ("ctx-unpin", i),
                                        "×",
                                        ui.l.t("ui.unpin_file"),
                                        true,
                                        this.focus.get(format!("ctx-unpin:{}", c.id), cx),
                                    )
                                    .hover(move |d| d.bg(p.danger_tint()).text_color(p.danger()))
                                    .on_activate(
                                        cx,
                                        move |this, _w, cx| {
                                            cx.stop_propagation();
                                            let prompt = this.composer_text(cx);
                                            let label = unpin_label.clone();
                                            this.st.update(cx, |s, cx| {
                                                s.unpin_context_item(&label, prompt, cx)
                                            });
                                        },
                                    ),
                                )
                            }),
                    )
                    .on_activate(cx, move |this, _window, cx| {
                        let id = id.clone();
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.toggle_context(&id, prompt, cx));
                    })
                })),
        )
        .when(s.context.len() > 9, |d| {
            d.child(
                div()
                    .px(px(14.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(p.border())
                    .child(ui.scroll_hint()),
            )
        })
}

fn ab_model_pair_bar(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let (model_a_id, model_b_id) = s.effective_ab_models();
    let label_a = s
        .ab_model_label(model_a_id.as_deref())
        .unwrap_or_else(|| ui.l.t("improve.ab_select_model").to_string());
    let label_b = s
        .ab_model_label(model_b_id.as_deref())
        .unwrap_or_else(|| ui.l.t("improve.ab_select_model").to_string());
    let has_two = model_a_id.is_some() && model_b_id.is_some();
    let can_compare = s.can_start_ab_compare();

    let slot_btn = |id: &'static str, prefix_key: &'static str, value: String, pop: Pop| {
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border_control())
            .bg(p.surface())
            .cursor_pointer()
            .hover(move |d| d.bg(p.hover()))
            .focusable_ring(this.focus.get(id, cx), p)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    .child(
                        ui.micro(format!("{}:", ui.l.t(prefix_key)))
                            .text_color(p.muted())
                            .flex_none(),
                    )
                    .child(ui.label(value).text_color(p.text()).min_w_0().truncate()),
            )
            .child(ui.micro("▾").text_color(p.muted()).flex_none())
            .on_activate(cx, move |this, window, cx| this.open_pop(pop, window, cx))
    };

    ui.card()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(slot_btn(
                    "ab-model-a",
                    "improve.ab_model_a",
                    label_a,
                    Pop::AbModelA,
                ))
                .child(ui.micro("vs").text_color(p.muted()).flex_none())
                .child(slot_btn(
                    "ab-model-b",
                    "improve.ab_model_b",
                    label_b,
                    Pop::AbModelB,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .when(!has_two, |d| {
                    d.child(
                        ui.micro(ui.l.t("improve.ab_need_two_models"))
                            .text_color(p.muted())
                            .min_w_0(),
                    )
                })
                .child(
                    ui.btn_secondary_state(
                        "ab-compare-run",
                        format!("⇄  {}", ui.l.t("improve.ab_compare")),
                        can_compare,
                        this.focus.get("ab-compare-run", cx),
                    )
                    .when(has_two, |b| b.w_full().justify_center())
                    .when(can_compare, |b| {
                        b.border_color(p.primary())
                            .text_color(p.primary())
                            .on_activate(cx, |this, _window, cx| this.start_ab_compare(cx))
                    }),
                ),
        )
}

fn left_column(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport_w: f32,
    stacked: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let busy = s.phase.busy();
    div()
        .flex()
        .flex_col()
        .when(!stacked, |d| d.flex_1().h_full())
        .when(stacked, |d| d.flex_none().h(px(640.)))
        .min_w_0()
        .gap(px(12.))
        .p(px(20.))
        .child(ui.headline_md(ui.l.t("ui.original_idea")))
        .child(composer_card(this, ui, s, cx))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(quick_pills(this, ui, s, cx))
                .child(if s.loaded && s.primary_model_line(ui.l.lang()).is_none() {
                    ui.btn_primary(
                        "improve",
                        ui.l.t("ui.setup_configure"),
                        Some("Enter"),
                        this.focus.get("improve", cx),
                    )
                    .on_activate(cx, |this, window, cx| this.open_provider_setup(window, cx))
                    .into_any_element()
                } else {
                    ui.btn_primary_state(
                        "improve",
                        ui.l.t("ui.improve"),
                        Some("Enter"),
                        !busy,
                        this.focus.get("improve", cx),
                    )
                    .when(!busy, |b| {
                        b.on_activate(cx, |this, window, cx| this.enhance(window, cx))
                    })
                    .into_any_element()
                }),
        )
        .child(ab_model_pair_bar(this, ui, s, cx))
        .child(options_row(this, ui, s, viewport_w, cx))
        .child(context_checklist(this, ui, s, cx))
}

pub(crate) mod comparison;

pub(crate) fn right_pane_width(viewport_w: f32, stacked: bool) -> f32 {
    let content_w = (viewport_w - SIDEBAR_WIDTH).max(0.0);
    if stacked { content_w } else { content_w / 2.0 }
}

fn right_column(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    stacked: bool,
    pane_w: f32,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let has_result = s.has_visible_result();
    let body: AnyElement = if let Some(ab) = &s.ab_compare {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .children(secrets_banner_for_ab(this, ui, ab, cx))
            .child(comparison::ab_panel(this, ui, ab, pane_w, cx))
            .into_any_element()
    } else if s.phase.busy() {
        progress_view(this, ui, s, true, cx)
    } else if has_result {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .children(truncation_banner(this, ui, s, cx))
            .children(dropped_attachments_banner(this, ui, s, cx))
            .children(secrets_banner(this, ui, s, cx))
            .children(fallback_log(this, ui, s, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(
                        ui.btn_secondary(
                            "compare",
                            if this.comparing {
                                ui.l.t("ui.result")
                            } else {
                                ui.l.t("ui.compare")
                            },
                            this.focus.get("compare", cx),
                        )
                        .on_activate(cx, |this, _, cx| {
                            this.toggle_comparing(cx);
                        }),
                    )
                    .child(
                        ui.btn_ghost(
                            "save-result-quick",
                            ui.l.t("ui.save_quick_prompt"),
                            this.focus.get("save-result-quick", cx),
                        )
                        .on_activate(cx, |this, window, cx| {
                            this.commit_draft(cx);
                            let Some(text) =
                                this.st.read(cx).result.as_ref().map(|r| r.text.clone())
                            else {
                                return;
                            };
                            this.set_tab(crate::state::Tab::Quick, window, cx);
                            this.edit_quick(None, None, window, cx);
                            this.inp
                                .quick_text
                                .update(cx, |i, cx| i.set_value(text, window, cx));
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(if stacked { 240. } else { 0. }))
                    .child(if this.comparing {
                        comparison::panel(this, ui, s, pane_w, cx)
                    } else {
                        result_card(this, ui, s, cx)
                    }),
            )
            .into_any_element()
    } else if let Phase::Failed {
        message,
        primary_class,
        failed_profile_id,
    } = &s.phase
    {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .child(failure_view(
                this,
                ui,
                message,
                *primary_class,
                failed_profile_id.as_deref(),
                cx,
            ))
            .into_any_element()
    } else if s.loaded && s.primary_model_line(ui.l.lang()).is_none() {
        div()
            .flex()
            .flex_1()
            .flex_col()
            .justify_center()
            .child(setup_card(this, ui, s, "improve", cx))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_1()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border())
            .child(ui.text(ui.l.t("ui.result_empty")).text_color(p.text2()))
            .child(ui.body_sm(ui.l.t("ui.result_hint")).text_color(p.muted()))
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .when(!stacked, |d| d.flex_1().h_full().border_l_1())
        .when(stacked, |d| d.flex_none().min_h(px(560.)).border_t_1())
        .min_w_0()
        .gap(px(12.))
        .p(px(20.))
        .border_color(p.border())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.result")).flex_none())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap(px(8.))
                        .children(if s.phase.busy() {
                            streaming_badge(ui, s)
                        } else if has_result {
                            result_badge(ui, s)
                        } else {
                            None
                        })
                        .when(has_result, |d| {
                            d.child(
                                ui.btn_ghost(
                                    "regenerate",
                                    format!("↻ {}", ui.l.t("ui.regenerate")),
                                    this.focus.get("regenerate", cx),
                                )
                                .flex_none()
                                .on_activate(cx, |this, _window, cx| this.regenerate(cx)),
                            )
                        }),
                ),
        )
        .children(paste_recovery_banner(this, ui, s, cx))
        .child(body)
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(6.))
                .pt(px(8.))
                .border_t_1()
                .border_color(p.border())
                .child(ui.micro(ui.l.t("ui.paste_hint")).text_color(p.muted()))
                .child(delivery_bar(
                    this,
                    ui,
                    !s.phase.busy() && this.has_delivery_text(cx),
                    cx,
                )),
        )
}
pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let stacked = viewport_w < 960.0;
    let pane_w = right_pane_width(viewport_w, stacked);
    if stacked {
        div()
            .id("improve-stacked-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(left_column(this, ui, s, viewport_w, true, cx))
            .child(right_column(this, ui, s, true, pane_w, cx))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(left_column(this, ui, s, viewport_w, false, cx))
            .child(right_column(this, ui, s, false, pane_w, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{comparison, right_pane_width};

    #[test]
    fn right_pane_width_triggers_vertical_diff_stack_at_960px_and_side_by_side_at_520px_pane() {
        // 960px Workbench (two columns): (960 - 200) / 2 = 380px < 520px -> stacked
        let w_960 = right_pane_width(960.0, false);
        assert_eq!(w_960, 380.0);
        assert!(comparison::should_stack_sides(w_960));

        // 1080px Workbench (two columns): (1080 - 200) / 2 = 440px < 520px -> stacked
        let w_1080 = right_pane_width(1080.0, false);
        assert_eq!(w_1080, 440.0);
        assert!(comparison::should_stack_sides(w_1080));

        // 1240px Workbench (two columns): (1240 - 200) / 2 = 520px -> side-by-side
        let w_1240 = right_pane_width(1240.0, false);
        assert_eq!(w_1240, 520.0);
        assert!(!comparison::should_stack_sides(w_1240));

        // 840px Workbench (single stacked column): 840 - 200 = 640px >= 520px -> side-by-side
        let w_840 = right_pane_width(840.0, true);
        assert_eq!(w_840, 640.0);
        assert!(!comparison::should_stack_sides(w_840));
    }
}
