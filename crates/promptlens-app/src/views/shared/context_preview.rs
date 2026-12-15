use super::*;
use crate::app::{Pop, PromptLens};
use crate::state::{AppState, Mode, Tab};
use crate::theme::{RADIUS_SM, TEXT_MICRO};
use crate::widgets::Ui;
use gpui::{Context, IntoElement, ParentElement, SharedString, Styled, div, px};

// ------------------------------------------------------------------------------------------
// Preview de contexto
// ------------------------------------------------------------------------------------------

/// Resumo da cadeia (`Claude Code (Assinatura) · Fallback: Gemini`).
pub fn chain_summary(ui: &Ui, s: &AppState) -> String {
    let labels = s.chain_labels();
    match labels.as_slice() {
        [] if s.loaded => ui.l.t("ui.chain_empty").to_string(),
        [] => ui.l.t("ui.chain_auto").to_string(),
        [first] => ui.l.f("ui.chain_single", &[("first", first)]),
        [first, rest @ ..] => {
            ui.l.f("ui.chain_summary", &[("first", first), ("next", &rest[0])])
        }
    }
}

pub fn context_strip(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
    limit: usize,
) -> impl IntoElement {
    let p = ui.p;
    let used = s.context_chars();
    let budget = s.level.budget();
    let at_budget = used > 0 && used >= budget;
    let secrets = s.secrets_total();
    let expanded = this.context_strip_expanded;
    let pinned_count = s.context.iter().filter(|c| c.pinned).count();
    let visible_cap = if expanded {
        s.context.len()
    } else {
        limit.max(pinned_count)
    };
    let hidden_count = s.context.len().saturating_sub(visible_cap);
    let shown = s.context.iter().take(visible_cap);
    div().flex().flex_col().gap(px(8.)).child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .children(shown.enumerate().map(|(i, c)| {
                let id = c.id.clone();
                let checked = !s.excluded.contains(&c.id);
                let pinned = c.pinned;
                ui.check_chip(
                    ("ctx", i),
                    c.label.clone(),
                    checked,
                    this.focus.get(format!("ctx:{}", c.id), cx),
                )
                .when(pinned && checked, |d| d.border_color(p.primary()))
                .on_activate(cx, move |this, _window, cx| {
                    let id = id.clone();
                    let prompt = this.composer_text(cx);
                    this.st
                        .update(cx, |s, cx| s.toggle_context(&id, prompt, cx));
                })
            }))
            .when(s.context.is_empty(), |d| {
                let text = if s.context_busy {
                    ui.l.t("ui.ctx_gathering")
                } else {
                    ui.l.t("ui.ctx_empty")
                };
                d.child(ui.micro(text).text_color(p.muted()))
            })
            .when(
                hidden_count > 0 || (expanded && s.context.len() > limit.max(pinned_count)),
                |d| {
                    let label = if expanded {
                        ui.l.t("ui.show_less").to_string()
                    } else {
                        ui.l.f("ui.n_items", &[("count", &hidden_count.to_string())])
                    };
                    d.child(
                        div()
                            .id("ctx-strip-toggle")
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.border_control())
                            .bg(p.card())
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.hover()))
                            .focusable_ring(this.focus.get("ctx-strip-toggle", cx), p)
                            .child(ui.micro(label).text_color(p.primary()))
                            .on_activate(cx, |this, _window, cx| {
                                this.context_strip_expanded = !this.context_strip_expanded;
                                cx.notify();
                            }),
                    )
                },
            )
            .child(
                div()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(if at_budget { p.warning() } else { p.border() })
                    .bg(if at_budget {
                        p.warning_tint()
                    } else {
                        p.card()
                    })
                    .child(
                        ui.mono(format_ctx_budget(ui.l, used, budget), TEXT_MICRO)
                            .text_color(if at_budget { p.warning() } else { p.text2() }),
                    ),
            )
            .child(
                div()
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(if secrets > 0 { p.warning() } else { p.border() })
                    .bg(if secrets > 0 {
                        p.warning_tint()
                    } else {
                        p.card()
                    })
                    .child(
                        ui.mono(
                            ui.l.f("ui.secrets_n", &[("count", &secrets.to_string())]),
                            TEXT_MICRO,
                        )
                        .text_color(if secrets > 0 {
                            p.warning()
                        } else {
                            p.text2()
                        }),
                    ),
            ),
    )
}

/// Indicador do rodapé (`● Claude Code · haiku · Auto`).
/// No Flutuante/Mini abre `Pop::Model` inline; no Workbench abre a aba Modelos.
pub fn model_indicator(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let line = s.primary_model_line(ui.l.lang());
    let configured = line.is_some();
    let inline_popover = matches!(s.mode, Mode::Floating | Mode::Mini);
    let model_open = this.pop == Some(Pop::Model);
    let tip = [
        line.clone().unwrap_or_default(),
        s.chain_labels().join(" → "),
    ]
    .join("\n");
    let text = match line {
        Some(line) if s.mode == Mode::Mini => line,
        Some(line) => match s.chain_labels().as_slice() {
            [_, next, ..] => format!("{line} · Fallback: {next}"),
            _ => line,
        },
        None => chain_summary(ui, s),
    };
    let dot = if configured || !s.loaded {
        p.success()
    } else {
        p.danger()
    };
    let trailing = if inline_popover {
        if model_open { "▾" } else { "▴" }
    } else {
        "⚙"
    };
    div()
        .id("model-indicator")
        .flex_1()
        .min_w_0()
        .max_w_full()
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(RADIUS_SM))
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(this.focus.get("model-indicator", cx), p)
        .child(div().size(px(6.)).flex_none().rounded(px(9999.)).bg(dot))
        .child(ui.micro(text).min_w_0().truncate())
        .child(ui.micro(trailing).flex_none().text_color(p.muted()))
        .on_activate(cx, |this, window, cx| {
            let mode = this.st.read(cx).mode;
            if matches!(mode, Mode::Floating | Mode::Mini) {
                this.open_pop(Pop::Model, window, cx);
            } else {
                this.open_workbench_at(Tab::Models, window, cx);
            }
        })
}

pub fn shortcut_hint(ui: &Ui, key: &str, label: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(ui.kbd(key.to_string()))
        .child(ui.micro(label))
}
