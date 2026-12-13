//! Modo Flutuante (command bar `760×460`): T1, T2, T9–T12, T15 e T16 do Stitch UI Kit.
//!
//! T1/T15: composer + pills + preview de contexto (Dark/Light pelo mesmo código, só a paleta muda).
//! T2/T16: resultado estruturado, banner de segredos mascarados e log de fallback.
//! T9–T12: popovers de skills, CLI, projetos e nível de contexto (`views::shared::overlay`).

use crate::app::PromptLens;
use crate::state::{AppState, Mode, Phase, Tab};
use crate::theme::{RADIUS_LG, RADIUS_SM, TEXT_MICRO, TITLEBAR_HEIGHT};
use crate::views::shared::{
    brand, composer_card, context_strip, delivery_bar, drag_region, expand_button, failure_view,
    fallback_log, level_pill, model_indicator, overlay, progress_view, project_pill, quick_pills,
    quick_prompts_trigger, result_badge, result_card, secrets_banner, settings_button,
    shortcut_hint, window_controls,
};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    window: &mut Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let s = this.st.read(cx);
    let p = ui.p;
    let has_result = s.has_visible_result();
    let busy = s.phase.busy();

    let header = div()
        .flex()
        .flex_none()
        .items_center()
        .pl(px(14.))
        .h(px(TITLEBAR_HEIGHT + 4.))
        .border_b_1()
        .border_color(p.border())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(brand(ui))
                .child(project_pill(this, ui, s, cx))
                .child(if has_result {
                    result_badge(ui, s)
                        .unwrap_or_else(|| level_pill(this, ui, s, cx).into_any_element())
                } else {
                    level_pill(this, ui, s, cx).into_any_element()
                }),
        )
        .child(drag_region())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(settings_button(this, ui, cx))
                .child(expand_button(this, ui, Mode::Floating, cx)),
        )
        .child(window_controls(this, ui, None, cx));

    let (body, footer): (AnyElement, AnyElement) = if busy {
        (
            progress_view(this, ui, s, cx),
            footer_input(this, ui, s, cx).into_any_element(),
        )
    } else if has_result {
        let can_deliver = !busy && this.has_delivery_text(cx);
        (
            result_body(this, ui, s, cx),
            footer_result(this, ui, can_deliver, cx).into_any_element(),
        )
    } else {
        (
            input_body(this, ui, s, cx),
            footer_input(this, ui, s, cx).into_any_element(),
        )
    };

    let panel = div()
        .size_full()
        .flex()
        .flex_col()
        .rounded(px(RADIUS_LG))
        .overflow_hidden()
        .bg(p.surface())
        .child(header)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .px(px(14.))
                .py(px(12.))
                .gap(px(10.))
                .child(body),
        )
        .child(footer);

    div()
        .size_full()
        .relative()
        .child(panel)
        .children(overlay(
            this,
            ui,
            s,
            Mode::Floating,
            window.viewport_size(),
            cx,
        ))
        .into_any_element()
}

fn setup_card(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let has_clis = !s.clis.is_empty();
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(12.))
        .py(px(10.))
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
                .gap(px(8.))
                .child(
                    ui.btn_primary(
                        "floating-setup-configure",
                        ui.l.t("ui.setup_configure"),
                        None,
                        this.focus.get("floating-setup-configure", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        this.open_workbench_at(Tab::Models, window, cx)
                    }),
                )
                .when(has_clis, |d| {
                    d.child(
                        ui.btn_secondary(
                            "floating-setup-add-clis",
                            ui.l.t("ui.cli_add_all"),
                            this.focus.get("floating-setup-add-clis", cx),
                        )
                        .on_activate(cx, |this, _window, cx| {
                            this.st.update(cx, |s, cx| {
                                s.add_detected_clis(None, cx);
                            });
                        }),
                    )
                }),
        )
        .into_any_element()
}

fn input_body(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let at_cap = crate::app::floating_height(s, this.composer_lines(cx))
        >= crate::theme::FLOATING_MAX_HEIGHT;
    let unconfigured = s.loaded && s.primary_model_line(ui.l.lang()).is_none();
    let slots = crate::views::quick::slots_bar(
        this,
        ui,
        s,
        false,
        Some(quick_prompts_trigger(this, ui, cx)),
        cx,
    );
    let has_slots = slots.is_some();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(6.))
        .child(
            div()
                .id("floating-input-scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(px(10.))
                .child(composer_card(this, ui, s, cx))
                .child(if has_slots {
                    quick_pills(this, ui, s, cx).into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(quick_pills(this, ui, s, cx))
                        .child(quick_prompts_trigger(this, ui, cx))
                        .into_any_element()
                })
                .children(slots)
                .child(match &s.phase {
                    Phase::Failed(message) => failure_view(this, ui, message, cx),
                    _ if unconfigured => setup_card(this, ui, s, cx),
                    _ => context_strip(this, ui, s, cx, 8).into_any_element(),
                }),
        )
        .when(at_cap, |d| d.child(ui.scroll_hint()))
        .into_any_element()
}

fn result_body(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(8.))
        .children(secrets_banner(this, ui, s, cx))
        .children(fallback_log(ui, s))
        .child(result_card(this, ui, s, cx))
        .into_any_element()
}

fn footer_input(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let failed = matches!(s.phase, Phase::Failed(_));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .px(px(14.))
        .py(px(8.))
        .border_t_1()
        .border_color(ui.p.border())
        .child(model_indicator(this, ui, s, cx))
        .child(if failed {
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(shortcut_hint(ui, "Ctrl+R", ui.l.t("ui.shortcut_retry")))
                .child(shortcut_hint(
                    ui,
                    "Ctrl+Shift+R",
                    ui.l.t("ui.shortcut_model"),
                ))
                .child(shortcut_hint(ui, "Esc", ui.l.t("ui.close")))
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(shortcut_hint(ui, "Tab", ui.l.t("ui.tab_navigate")))
                .child(shortcut_hint(ui, "Enter", ui.l.t("ui.improve")))
                .child(shortcut_hint(ui, "Ctrl+Enter", ui.l.t("ui.paste_back")))
        })
}

fn footer_result(
    this: &PromptLens,
    ui: &Ui,
    can_deliver: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .px(px(14.))
        .py(px(8.))
        .border_t_1()
        .border_color(ui.p.border())
        .child(shortcut_hint(ui, "Esc", ui.l.t("ui.close")))
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(2.))
                .child(delivery_bar(this, ui, can_deliver, cx))
                .child(
                    ui.micro(ui.l.t("ui.paste_hint"))
                        .text_size(px(TEXT_MICRO))
                        .text_color(ui.p.muted()),
                ),
        )
}
