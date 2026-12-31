//! Modo Flutuante (command bar `760×460`): T1, T2, T9–T12, T15 e T16 do Stitch UI Kit.
//!
//! T1/T15: composer + pills + preview de contexto (Dark/Light pelo mesmo código, só a paleta muda).
//! T2/T16: resultado estruturado, banner de segredos mascarados e log de fallback.
//! T9–T12: popovers de skills, CLI, projetos e nível de contexto (`views::shared::overlay`).

use crate::app::{Pop, PromptLens};
use crate::state::{AppState, Mode, Phase, Tab};
use crate::theme::{RADIUS_LG, TEXT_MICRO, TITLEBAR_HEIGHT};
use crate::views::shared::{
    active_directives_strip, brand, composer_card, context_strip, delivery_bar, drag_region,
    dropped_attachments_banner, expand_button, failure_view, fallback_log, level_pill,
    model_indicator, optimization_target_toggle, origins_panel, overlay, paste_recovery_banner,
    progress_view, project_pill, quick_pills, quick_prompts_trigger, result_badge,
    result_body_card, result_header, secrets_banner, settings_button, setup_card, shortcut_hint,
    streaming_badge, truncation_banner, window_controls,
};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

const FLOATING_BANNERS_MAX_H: f32 = 120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatingFooterState {
    Input,
    Busy,
    Failed,
    Result,
}

pub fn resolve_footer_state(phase: &Phase, has_visible_result: bool) -> FloatingFooterState {
    if phase.busy() {
        FloatingFooterState::Busy
    } else if matches!(phase, Phase::Failed { .. }) {
        FloatingFooterState::Failed
    } else if has_visible_result {
        FloatingFooterState::Result
    } else {
        FloatingFooterState::Input
    }
}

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
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .gap(px(12.))
                .child(brand(ui))
                .child(project_pill(this, ui, s, cx))
                .child(if busy {
                    streaming_badge(ui, s)
                        .unwrap_or_else(|| level_pill(this, ui, s, cx).into_any_element())
                } else if has_result {
                    result_badge(ui, s)
                        .unwrap_or_else(|| level_pill(this, ui, s, cx).into_any_element())
                } else {
                    level_pill(this, ui, s, cx).into_any_element()
                })
                .child(drag_region()),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .child(
                    ui.pill(
                        "floating-agent-pill",
                        ui.l.t("ui.nav_agent"),
                        false,
                        this.focus.get("floating-agent-pill", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        this.open_workbench_at(Tab::Agent, window, cx);
                    }),
                )
                .child(settings_button(this, ui, cx))
                .child(expand_button(this, ui, Mode::Floating, cx)),
        )
        .child(window_controls(this, ui, None, cx));

    let footer_state = resolve_footer_state(&s.phase, has_result);
    let (body, footer): (AnyElement, AnyElement) = match footer_state {
        FloatingFooterState::Busy => (
            progress_view(this, ui, s, true, cx),
            footer_busy(this, ui, s, cx).into_any_element(),
        ),
        FloatingFooterState::Result => {
            let can_deliver = this.has_delivery_text(cx);
            (
                result_body(this, ui, s, window, cx),
                footer_result(this, ui, s, can_deliver, cx).into_any_element(),
            )
        }
        FloatingFooterState::Failed => (
            input_body(this, ui, s, cx),
            footer_failed(this, ui, s, cx).into_any_element(),
        ),
        FloatingFooterState::Input => (
            input_body(this, ui, s, cx),
            footer_input(this, ui, s, cx).into_any_element(),
        ),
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
        .children(overlay(this, ui, s, Mode::Floating, window, cx))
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
        Some(quick_prompts_trigger(this, ui, false, cx)),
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
                .children(paste_recovery_banner(this, ui, s, cx))
                .child(composer_card(this, ui, s, cx))
                .children(crate::views::improve::clarify::panel(this, ui, s, cx))
                .child({
                    let has_draft = !this.composer_text(cx).trim().is_empty();
                    let scope_open = this.pop == Some(Pop::Scope);
                    let scope_btn = ui
                        .btn_secondary_state(
                            "floating-scope-toggle",
                            ui.l.t("ui.scope_btn"),
                            has_draft,
                            this.focus.get("floating-scope-toggle", cx),
                        )
                        .when(scope_open, |b| {
                            b.border_color(ui.p.primary())
                                .bg(ui.p.primary_tint())
                                .text_color(ui.p.primary())
                        })
                        .when(has_draft, |b| {
                            b.on_activate(cx, |this, window, cx| {
                                this.open_pop(Pop::Scope, window, cx);
                            })
                        });
                    div()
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
                                .gap(px(8.))
                                .child(optimization_target_toggle(this, ui, s, cx))
                                .child(quick_pills(this, ui, s, cx)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(scope_btn)
                                .when(!has_slots, |d| {
                                    d.child(quick_prompts_trigger(this, ui, false, cx))
                                }),
                        )
                        .into_any_element()
                })
                .children(active_directives_strip(this, ui, s, "floating", false, cx))
                .when(s.origins_preview_open, |d| {
                    let prompt = this.composer_text(cx);
                    let resolved = s.resolve_editor_instructions(&prompt);
                    d.child(origins_panel(
                        ui,
                        "floating-origins-panel",
                        &resolved.origins,
                        180.,
                    ))
                })
                .children(slots)
                .child(match &s.phase {
                    Phase::Failed {
                        message,
                        primary_class,
                        failed_profile_id,
                    } => failure_view(
                        this,
                        ui,
                        message,
                        *primary_class,
                        failed_profile_id.as_deref(),
                        cx,
                    ),
                    _ if unconfigured => setup_card(this, ui, s, "floating", cx),
                    _ => context_strip(this, ui, s, cx, 8).into_any_element(),
                }),
        )
        .when(at_cap, |d| d.child(ui.scroll_hint()))
        .into_any_element()
}

fn result_body(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    window: &Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let banners: Vec<AnyElement> = [
        paste_recovery_banner(this, ui, s, cx),
        truncation_banner(this, ui, s, cx),
        dropped_attachments_banner(this, ui, s, cx),
        secrets_banner(this, ui, s, cx),
        fallback_log(this, ui, s, cx),
    ]
    .into_iter()
    .flatten()
    .collect();
    let pane_w = (f32::from(window.viewport_size().width) - 28.0).max(200.0);
    let content: AnyElement = if this.comparing {
        crate::views::improve::comparison::panel(this, ui, s, pane_w, cx)
    } else {
        result_body_card(this, ui, s, cx)
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(8.))
        .when(!banners.is_empty(), |d| {
            d.child(
                div()
                    .id("floating-result-banners")
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(8.))
                    .max_h(px(FLOATING_BANNERS_MAX_H))
                    .overflow_y_scroll()
                    .children(banners),
            )
        })
        .child(result_header(this, ui, s, true, cx))
        .child(content)
        .into_any_element()
}

fn footer_busy(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(14.))
        .py(px(8.))
        .border_t_1()
        .border_color(ui.p.border())
        .child(model_indicator(this, ui, s, cx))
        .child(shortcut_hint(ui, "Esc", ui.l.t("improve.cancel")))
}

fn footer_failed(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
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
        .child(model_indicator(this, ui, s, cx))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(16.))
                .child(shortcut_hint(ui, "Ctrl+R", ui.l.t("ui.shortcut_retry")))
                .child(shortcut_hint(
                    ui,
                    "Ctrl+Shift+R",
                    ui.l.t("ui.shortcut_model"),
                ))
                .child(shortcut_hint(ui, "Esc", ui.l.t("ui.close"))),
        )
}

fn footer_input(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let unconfigured = s.loaded && s.primary_model_line(ui.l.lang()).is_none();
    let clarify_open = !s.phase.busy() && !s.clarify.questions.is_empty();
    let enter_label = if unconfigured {
        ui.l.t("ui.setup_configure")
    } else if clarify_open {
        ui.l.t("ui.clarify_submit")
    } else {
        ui.l.t("ui.improve")
    };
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
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(16.))
                .when(!clarify_open, |d| {
                    d.child(shortcut_hint(ui, "Tab", ui.l.t("ui.tab_navigate")))
                })
                .child(shortcut_hint(ui, "Enter", enter_label))
                .when(clarify_open, |d| {
                    d.child(shortcut_hint(ui, "Esc", ui.l.t("ui.fresh_reader_dismiss")))
                })
                .when(!unconfigured && !clarify_open, |d| {
                    d.child(shortcut_hint(ui, "Ctrl+Enter", ui.l.t("ui.paste_back")))
                }),
        )
}

fn footer_result(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    can_deliver: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(14.))
        .py(px(8.))
        .border_t_1()
        .border_color(ui.p.border())
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .flex_none()
                        .child(shortcut_hint(ui, "Esc", ui.l.t("ui.back"))),
                )
                .child(model_indicator(this, ui, s, cx)),
        )
        .child(
            div()
                .flex()
                .flex_none()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{FLOATING_MAX_HEIGHT, TITLEBAR_HEIGHT};

    #[test]
    fn floating_result_card_retains_at_least_200px_with_capped_banners() {
        let header = TITLEBAR_HEIGHT + 4.0 + 1.0;
        let body_py = 24.0;
        let footer = 64.0;
        let gap = 8.0;
        let remaining =
            FLOATING_MAX_HEIGHT - header - body_py - footer - gap - FLOATING_BANNERS_MAX_H;
        assert!(
            remaining >= 200.0,
            "result_card remaining height {remaining}px < 200px floor"
        );
    }

    #[test]
    fn floating_result_scroll_retains_at_least_200px_with_followup_bar() {
        let header = TITLEBAR_HEIGHT + 4.0 + 1.0;
        let body_py = 24.0;
        let footer = 64.0;
        let banners_gap = 8.0;
        let card_head = 28.0;
        let card_gaps = 16.0;
        let followup_bar = 38.0;
        let scrollable = FLOATING_MAX_HEIGHT
            - header
            - body_py
            - footer
            - banners_gap
            - FLOATING_BANNERS_MAX_H
            - card_head
            - card_gaps
            - followup_bar;
        assert!(
            scrollable >= 200.0,
            "result_scroll remaining height {scrollable}px < 200px floor"
        );
    }

    #[test]
    fn floating_result_scroll_retains_half_body_height_with_fresh_reader_card() {
        let header = TITLEBAR_HEIGHT + 4.0 + 1.0;
        let body_py = 24.0;
        let footer = 64.0;
        let card_head = 28.0;
        let card_gaps = 18.0;
        let followup_bar = 38.0;
        let fresh_reader_card_max = 112.0 + 52.0;
        let available_without_card =
            FLOATING_MAX_HEIGHT - header - body_py - footer - card_head - card_gaps - followup_bar;
        let remaining_with_card = available_without_card - fresh_reader_card_max;
        assert!(
            remaining_with_card >= available_without_card * 0.5,
            "result_card_body height {remaining_with_card}px < 50% of {available_without_card}px"
        );
    }

    #[test]
    fn resolve_footer_state_covers_all_phases() {
        assert_eq!(
            resolve_footer_state(&Phase::Idle, false),
            FloatingFooterState::Input
        );
        assert_eq!(
            resolve_footer_state(&Phase::Gathering, false),
            FloatingFooterState::Busy
        );
        assert_eq!(
            resolve_footer_state(&Phase::Gathering, true),
            FloatingFooterState::Busy
        );
        assert_eq!(
            resolve_footer_state(&Phase::Calling, false),
            FloatingFooterState::Busy
        );
        assert_eq!(
            resolve_footer_state(&Phase::Calling, true),
            FloatingFooterState::Busy
        );
        assert_eq!(
            resolve_footer_state(&Phase::Done, true),
            FloatingFooterState::Result
        );
        assert_eq!(
            resolve_footer_state(&Phase::Done, false),
            FloatingFooterState::Input
        );
        assert_eq!(
            resolve_footer_state(&Phase::Cancelled, false),
            FloatingFooterState::Input
        );
        assert_eq!(
            resolve_footer_state(&Phase::Cancelled, true),
            FloatingFooterState::Result
        );
        assert_eq!(
            resolve_footer_state(&Phase::failed("HTTP 429"), false),
            FloatingFooterState::Failed
        );
        assert_eq!(
            resolve_footer_state(&Phase::failed("HTTP 429"), true),
            FloatingFooterState::Failed
        );
    }
}
