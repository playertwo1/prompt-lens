//! Aba **Melhorar** do Workbench (T3 Dark / T8 Light): composer, opções e checklist de contexto à
//! esquerda; resultado, progresso, desfazer e entrega à direita.

use crate::app::{Pop, PromptLens};
use crate::state::{AppState, Phase};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::views::shared::{
    composer_card, delivery_bar, failure_view, fallback_log, level_summary, progress_view,
    quick_pills, result_badge, result_card, secrets_banner, structure_label, style_key,
};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use promptlens_core::prompts::Style;
use promptlens_core::rules::find_structure;

const IMPROVE_OPTIONS_TWO_COL_BREAKPOINT: f32 = 1160.0;
const IMPROVE_STACK_BREAKPOINT: f32 = 960.0;

fn options_cols(viewport_w: f32) -> u16 {
    if viewport_w < IMPROVE_OPTIONS_TWO_COL_BREAKPOINT {
        2
    } else {
        4
    }
}

fn should_stack_panes(viewport_w: f32) -> bool {
    viewport_w < IMPROVE_STACK_BREAKPOINT
}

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
    let cols = options_cols(viewport_w);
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

fn context_checklist(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    stacked: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let used = s.context_chars();
    let secrets = s.context_secrets;
    div()
        .flex()
        .flex_col()
        .when(!stacked, |d| d.flex_1().min_h_0())
        .when(stacked, |d| d.min_h(px(160.)).max_h(px(260.)))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(14.))
                .py(px(10.))
                .border_b_1()
                .border_color(p.border())
                .child(ui.label(ui.l.t("ui.project_context")))
                .when(secrets > 0, |d| {
                    d.child(
                        ui.micro(ui.l.f("ui.secrets_masked_n", &[("count", &secrets.to_string())]))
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
                            ui.micro(ui.l.f(
                                "ui.ctx_budget_chars",
                                &[
                                    ("used", &used.to_string()),
                                    ("budget", &s.level.budget().to_string()),
                                    ("tokens", &used.div_ceil(4).to_string()),
                                ],
                            ))
                            .text_color(
                                if used > 0 && used >= s.level.budget() {
                                    p.warning()
                                } else {
                                    p.text2()
                                },
                            ),
                        ),
                ),
        )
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
                    let openable =
                        matches!(c.kind.as_str(), "file" | "spec" | "rules") && s.project.is_some();
                    let open_label = c.label.clone();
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
                            .gap(px(10.))
                            .min_w_0()
                            .child(ui.checkbox_mark(checked))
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
                            .gap(px(8.))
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
                            .child(ui.mono(note, TEXT_MICRO).text_color(if trimmed {
                                p.warning()
                            } else {
                                p.muted()
                            })),
                    )
                    .on_activate(cx, move |this, _window, cx| {
                        let id = id.clone();
                        this.st.update(cx, |s, cx| s.toggle_context(&id, cx));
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
        .when(stacked, |d| d.flex_none())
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
                .child(if busy {
                    ui.btn_secondary(
                        "improve-cancel",
                        ui.l.t("improve.cancel"),
                        this.focus.get("improve-cancel", cx),
                    )
                    .on_activate(cx, |this, _window, cx| {
                        this.st.update(cx, |s, cx| s.cancel_enhance(cx))
                    })
                    .into_any_element()
                } else {
                    ui.btn_primary(
                        "improve",
                        ui.l.t("ui.improve"),
                        Some("Enter"),
                        this.focus.get("improve", cx),
                    )
                    .on_activate(cx, |this, _window, cx| this.enhance(cx))
                    .into_any_element()
                }),
        )
        .child(options_row(this, ui, s, viewport_w, cx))
        .child(context_checklist(this, ui, s, stacked, cx))
}

pub(crate) mod comparison;

fn right_column(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    stacked: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let has_result = s.has_visible_result();
    let body: AnyElement = if s.phase.busy() {
        progress_view(this, ui, s, cx)
    } else if has_result {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .children(secrets_banner(this, ui, s, cx))
            .children(fallback_log(ui, s))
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
                            this.commit_draft(cx);
                            this.compare_previous = false;
                            this.comparing = !this.comparing;
                            cx.notify();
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
            .child(if this.comparing {
                comparison::panel(this, ui, s, cx)
            } else {
                result_card(this, ui, s, cx)
            })
            .into_any_element()
    } else if let Phase::Failed(message) = &s.phase {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .child(failure_view(this, ui, message, cx))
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
        .when(stacked, |d| d.flex_none().min_h(px(300.)).border_t_1())
        .min_w_0()
        .gap(px(12.))
        .p(px(20.))
        .border_color(p.border())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(ui.headline_md(ui.l.t("ui.result")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .children(if has_result {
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
                                .on_activate(cx, |this, _window, cx| this.regenerate(cx)),
                            )
                        }),
                ),
        )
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
    let stacked = should_stack_panes(viewport_w);
    if stacked {
        div()
            .id("improve-stacked-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(left_column(this, ui, s, viewport_w, true, cx))
            .child(right_column(this, ui, s, true, cx))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(left_column(this, ui, s, viewport_w, false, cx))
            .child(right_column(this, ui, s, false, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_grid_switches_at_1160px() {
        assert_eq!(options_cols(720.0), 2);
        assert_eq!(options_cols(960.0), 2);
        assert_eq!(options_cols(1159.0), 2);
        assert_eq!(options_cols(1160.0), 4);
        assert_eq!(options_cols(1280.0), 4);
    }

    #[test]
    fn improve_panes_stack_below_960px() {
        assert!(should_stack_panes(720.0));
        assert!(should_stack_panes(959.0));
        assert!(!should_stack_panes(960.0));
        assert!(!should_stack_panes(1280.0));
    }
}
