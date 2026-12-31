//! Modo Mini (`380×320`): janela pequena, sempre por cima, ancorada magneticamente em qualquer
//! canto ou borda da área de trabalho (estilo OpenUsage). Com auto-ocultar ela recolhe numa
//! pílula orientada à borda (`26×88` vertical ou `88×26` horizontal) e volta a expandir quando o
//! mouse passa por cima ou ao clicar.

use crate::app::{Pop, PromptLens, clipboard_image};
use crate::state::{AppState, Mode, Phase, Tab};
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::views::shared::{
    drag_region, dropped_attachments_banner, fallback_log_compact, handle_inline_trigger_key_down,
    inline_trigger_popover, jump_to_latest_button, level_label_key, level_summary, model_indicator,
    optimization_target_toggle, paste_recovery_banner, quick_prompts_trigger,
    render_mini_primary_recovery_action, secrets_banner_compact, setup_card_compact,
    truncation_banner, window_close,
};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, ExternalPaths, FontWeight, IntoElement, ParentElement, Styled, Window,
    div, prelude::*, px,
};
use gpui_component::input::Textarea;

const MINI_HEADER_H: f32 = 34.0;
const MINI_HEADER_GAP: f32 = 6.0;
const MINI_HEADER_PL: f32 = 10.0;
const MINI_ANCHOR_BTN_SIZE: f32 = 22.0;
const MINI_AUTO_HIDE_SIZE: f32 = 22.0;
const MINI_TO_FLOATING_SIZE: f32 = 26.0;

const MINI_BODY_PX: f32 = 10.0;
const MINI_BODY_PY: f32 = 6.0;
const MINI_BODY_GAP: f32 = 4.0;
const MINI_META_ROW_GAP: f32 = 6.0;
const MINI_COMPOSER_IDLE_MAX_H: f32 = 150.0;
const MINI_COMPOSER_COMPACT_MAX_H: f32 = 58.0;
const MINI_TRIGGER_POPOVER_MAX_H: f32 = 112.0;
const MINI_TRIGGER_POPOVER_COMPACT_MAX_H: f32 = 88.0;
const MINI_STATUS_MIN_H: f32 = 72.0;
const MINI_BANNERS_MAX_H: f32 = 48.0;
const MINI_RESULT_MIN_H: f32 = 48.0;
const MINI_FAILURE_FOOTER_MAX_H: f32 = 64.0;

#[cfg(test)]
const MINI_OUTER_BORDER_PX: f32 = 2.0;
#[cfg(test)]
const MINI_HEADER_BORDER_B: f32 = 1.0;
#[cfg(test)]
const MINI_CONTEXT_BAR_H: f32 = 20.0;
#[cfg(test)]
const MINI_MODEL_INDICATOR_H: f32 = 22.0;
#[cfg(test)]
const MINI_DELIVERY_FOOTER_H: f32 = 47.0;

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    window: &mut Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let s = this.st.read(cx);
    if s.mini_collapsed {
        return peek(this, ui, s, cx);
    }
    let p = ui.p;
    let busy = s.phase.busy();
    let has_result = s.has_visible_result();
    let has_delivery_text = this.has_delivery_text(cx);

    let panel = div()
        .size_full()
        .flex()
        .flex_col()
        .rounded(px(RADIUS_LG))
        .overflow_hidden()
        .border_1()
        .border_color(p.primary())
        .bg(p.surface())
        .child(header(this, ui, s, cx))
        .child(body(this, ui, s, busy, has_result, cx))
        .child(footer(this, ui, s, has_result, busy, has_delivery_text, cx));

    div()
        .size_full()
        .relative()
        .child(panel)
        .children(crate::views::shared::overlay(
            this,
            ui,
            s,
            Mode::Mini,
            window,
            cx,
        ))
        .into_any_element()
}

/// Aba/pílula recolhida (estilo OpenUsage), orientada à borda onde a janela está ancorada:
/// pílula vertical fina rente à borda esquerda/direita ou horizontal fina no topo/base.
fn peek(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let anchor = s.prefs.effective_mini_anchor();
    let vertical = anchor.is_vertical_peek();
    let tip = format!(
        "{} ({})",
        ui.l.t("ui.mini_peek"),
        ui.l.t(anchor.label_key())
    );
    let mut grip = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(2.));
    if vertical {
        grip = grip.flex_col();
        for _ in 0..3 {
            grip = grip.child(div().w(px(3.)).h(px(3.)).rounded(px(9999.)).bg(p.primary()));
        }
    } else {
        for _ in 0..3 {
            grip = grip.child(div().w(px(3.)).h(px(3.)).rounded(px(9999.)).bg(p.primary()));
        }
    }
    let mut pill = div()
        .id("mini-peek")
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .border_1()
        .border_color(p.primary())
        .bg(p.primary_tint())
        .cursor_pointer()
        .focusable_ring(this.focus.get("mini-peek", cx), p)
        .aria_label(tip.clone());
    pill = if vertical {
        pill.flex_col()
            .when(anchor.is_left(), |d| {
                d.border_l_0().rounded_r(px(RADIUS_MD))
            })
            .when(anchor.is_right(), |d| {
                d.border_r_0().rounded_l(px(RADIUS_MD))
            })
    } else {
        pill.flex_row()
            .when(anchor.is_top(), |d| d.border_t_0().rounded_b(px(RADIUS_MD)))
            .when(anchor.is_bottom(), |d| {
                d.border_b_0().rounded_t(px(RADIUS_MD))
            })
    };
    pill.child(
        div()
            .text_size(px(14.))
            .text_color(p.primary())
            .child(crate::icons::mark("◎")),
    )
    .child(grip)
    .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
    .on_hover(cx.listener(|this, &hovered, window, cx| {
        if hovered {
            this.mini_expand(window, cx);
        }
    }))
    .on_activate(cx, |this, window, cx| this.mini_expand(window, cx))
    .into_any_element()
}

fn header(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> impl IntoElement {
    let p = ui.p;
    let effective_anchor = s.prefs.effective_mini_anchor();
    let anchor_open = this.pop == Some(Pop::MiniAnchor);
    let anchor_tip = ui.l.t(effective_anchor.label_key());
    let auto_hide = s.prefs.mini_auto_hide;
    let pin_label = if auto_hide {
        ui.l.t("ui.mini_auto_hide")
    } else {
        ui.l.t("ui.mini_pin")
    };
    div()
        .flex()
        .items_center()
        .flex_none()
        .gap(px(MINI_HEADER_GAP))
        .pl(px(MINI_HEADER_PL))
        .h(px(MINI_HEADER_H))
        .border_b_1()
        .border_color(p.border())
        .child(
            div()
                .flex_none()
                .text_size(px(16.))
                .text_color(p.primary())
                .child(crate::icons::mark("◎")),
        )
        .child(
            div()
                .id("mini-anchor")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(MINI_ANCHOR_BTN_SIZE))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_size(px(TEXT_SMALL))
                .when(anchor_open, |d| {
                    d.bg(p.primary_tint()).text_color(p.primary())
                })
                .when(!anchor_open, |d| {
                    d.text_color(p.text2())
                        .hover(|h| h.bg(p.hover()).text_color(p.text()))
                })
                .focusable_ring(this.focus.get("mini-anchor", cx), p)
                .aria_label(anchor_tip.clone())
                .child(effective_anchor.glyph())
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(anchor_tip.clone()).build(window, cx)
                })
                .on_activate(cx, |this, window, cx| {
                    this.open_pop(Pop::MiniAnchor, window, cx)
                }),
        )
        .child(
            div()
                .id("mini-auto-hide")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(MINI_AUTO_HIDE_SIZE))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_size(px(TEXT_SMALL))
                .when(auto_hide, |d| {
                    d.bg(p.primary_tint()).text_color(p.primary())
                })
                .when(!auto_hide, |d| {
                    d.text_color(p.text2())
                        .hover(|h| h.bg(p.hover()).text_color(p.text()))
                })
                .focusable_ring(this.focus.get("mini-auto-hide", cx), p)
                .aria_label(pin_label.clone())
                .child(crate::icons::mark(if auto_hide { "◐" } else { "◉" }))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(pin_label.clone()).build(window, cx)
                })
                .on_activate(cx, move |this, window, cx| {
                    this.set_mini_auto_hide(!auto_hide, window, cx)
                }),
        )
        .child(drag_region())
        .child(quick_prompts_trigger(this, ui, true, cx))
        .child(
            div()
                .id("mini-to-floating")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(MINI_TO_FLOATING_SIZE))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_size(px(TEXT_SMALL))
                .text_color(p.text2())
                .hover(|h| h.bg(p.hover()).text_color(p.text()))
                .focusable_ring(this.focus.get("mini-to-floating", cx), p)
                .aria_label(ui.l.t("ui.floating_mode"))
                .child(crate::icons::mark("⤢"))
                .tooltip({
                    let tip = ui.l.t("ui.floating_mode");
                    move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    }
                })
                .on_activate(cx, |this, window, cx| {
                    this.set_mode(Mode::Floating, window, cx)
                }),
        )
        .child(window_close(ui))
}

fn body(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    busy: bool,
    has_result: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let failed = matches!(s.phase, Phase::Failed { .. });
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
    let unconfigured = s.loaded && s.primary_model_line(ui.l.lang()).is_none();
    let status: Option<AnyElement> = if busy {
        if let Some(st) = s.stream.as_ref().filter(|st| !st.text.is_empty()) {
            Some(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(6.))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(if st.truncated {
                        p.warning()
                    } else {
                        p.border()
                    })
                    .bg(p.card())
                    .px(px(10.))
                    .py(px(8.))
                    .when(st.truncated, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(div().size(px(6.)).rounded(px(9999.)).bg(p.warning()))
                                .child(
                                    ui.micro(ui.l.t("ui.truncated_title"))
                                        .text_color(p.warning())
                                        .font_weight(FontWeight::SEMIBOLD),
                                ),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(TEXT_SMALL))
                            .text_color(p.text())
                            .child(st.text.clone()),
                    )
                    .into_any_element(),
            )
        } else {
            Some(
                ui.micro(ui.l.t("ui.mini_working"))
                    .text_color(p.primary())
                    .into_any_element(),
            )
        }
    } else if let Phase::Failed {
        message,
        primary_class,
        failed_profile_id,
    } = &s.phase
    {
        let full_error = message.clone();
        let primary_action = render_mini_primary_recovery_action(
            this,
            ui,
            *primary_class,
            failed_profile_id.as_deref(),
            cx,
        );
        Some(
            div()
                .id("mini-error")
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(6.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.danger())
                .bg(p.danger_tint())
                .px(px(10.))
                .py(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(ui.label(ui.l.t("ui.failed_title")).text_color(p.danger()))
                        .child(
                            ui.btn_ghost(
                                "mini-copy-error",
                                format!("⧉ {}", ui.l.t("ui.copy_error")),
                                this.focus.get("mini-copy-error", cx),
                            )
                            .flex_none()
                            .on_activate(cx, move |this, _window, cx| {
                                this.copy_error(full_error.clone(), cx)
                            }),
                        ),
                )
                .child(ui.body_sm(message.clone()).text_color(p.text()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(primary_action),
                )
                .into_any_element(),
        )
    } else if !has_result && unconfigured {
        Some(setup_card_compact(this, ui, s, "mini", cx))
    } else {
        None
    };
    let mut status_items: Vec<AnyElement> = Vec::new();
    if let Some(el) = status {
        status_items.push(el);
    }
    if !has_result && let Some(banner) = paste_recovery_banner(this, ui, s, cx) {
        status_items.push(banner);
    }
    let result_banners: Vec<AnyElement> = if has_result {
        [
            paste_recovery_banner(this, ui, s, cx),
            truncation_banner(this, ui, s, cx),
            dropped_attachments_banner(this, ui, s, cx),
            secrets_banner_compact(this, ui, s, cx),
            fallback_log_compact(this, ui, s, cx),
        ]
        .into_iter()
        .flatten()
        .collect()
    } else {
        Vec::new()
    };
    let trigger_popover = inline_trigger_popover(this, ui, s, true, cx);
    let has_trigger_popover = trigger_popover.is_some();
    let clarify_panel = crate::views::improve::clarify::panel(this, ui, s, cx);
    let has_clarify = clarify_panel.is_some();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .gap(px(MINI_BODY_GAP))
        .px(px(MINI_BODY_PX))
        .py(px(MINI_BODY_PY))
        .child(context_summary_bar(this, ui, s, cx))
        .child(
            div()
                .id("mini-composer")
                .flex_none()
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(p.primary())
                .bg(p.card())
                .px(px(10.))
                .py(px(6.))
                .max_h(px(
                    if has_result || failed || has_trigger_popover || has_clarify {
                        MINI_COMPOSER_COMPACT_MAX_H
                    } else {
                        MINI_COMPOSER_IDLE_MAX_H
                    },
                ))
                .overflow_y_scroll()
                .capture_key_down(cx.listener(handle_inline_trigger_key_down))
                .drag_over::<ExternalPaths>(move |d, _, _, _| d.bg(p.primary_tint()))
                .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                    this.on_drop_paths(paths, cx)
                }))
                .child(composer),
        )
        .children(trigger_popover.map(|popover| {
            div()
                .id("mini-trigger-popover")
                .flex()
                .flex_col()
                .flex_none()
                .min_h_0()
                .max_h(px(if has_result || failed {
                    MINI_TRIGGER_POPOVER_COMPACT_MAX_H
                } else {
                    MINI_TRIGGER_POPOVER_MAX_H
                }))
                .overflow_hidden()
                .child(popover)
        }))
        .child(
            div()
                .id("mini-meta-row")
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(px(MINI_META_ROW_GAP))
                .min_w_0()
                .w_full()
                .child(model_indicator(this, ui, s, cx))
                .child(optimization_target_toggle(this, ui, s, cx)),
        )
        .children(clarify_panel.map(|panel| {
            div()
                .id("mini-clarify")
                .flex()
                .flex_col()
                .when(!has_result, |d| d.flex_1().min_h_0())
                .when(has_result, |d| d.flex_none().max_h(px(140.)))
                .overflow_y_scroll()
                .child(panel)
        }))
        .when(!status_items.is_empty(), |d| {
            let show_jump = busy && !this.stream_auto_follow && this.stream_has_scroll_more();
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .when(!has_result, |d| d.flex_1().min_h(px(MINI_STATUS_MIN_H)))
                    .when(has_result, |d| d.min_h_0())
                    .gap(px(4.))
                    .child(
                        div()
                            .id("mini-status")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .gap(px(MINI_BODY_GAP))
                            .overflow_y_scroll()
                            .track_scroll(&this.stream_scroll)
                            .children(status_items),
                    )
                    .when(show_jump, |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_none()
                                .justify_center()
                                .child(jump_to_latest_button(this, ui, "mini-jump-to-latest", cx)),
                        )
                    }),
            )
        })
        .when(!result_banners.is_empty(), |d| {
            d.child(
                div()
                    .id("mini-result-banners")
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(4.))
                    .max_h(px(MINI_BANNERS_MAX_H))
                    .overflow_y_scroll()
                    .children(result_banners),
            )
        })
        .children(s.result.as_ref().filter(|_| has_result).map(|result| {
            div()
                .id("mini-result")
                .flex_1()
                .min_h(px(MINI_RESULT_MIN_H))
                .overflow_y_scroll()
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(p.border())
                .bg(p.card())
                .px(px(10.))
                .py(px(8.))
                .text_size(px(TEXT_SMALL))
                .text_color(p.text())
                .child(result.text.clone())
        }))
}

fn context_summary_bar(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let project_name = s.project_name();
    let has_project = s.project.is_some();
    let project_open = this.pop == Some(Pop::Projects);
    let project_tip = ui.l.f("ui.mini_project_tip", &[("name", &project_name)]);

    let active_ctx = s.active_context_count();
    let active_ctx_str = active_ctx.to_string();
    let level_open = this.pop == Some(Pop::Level);
    let level_short = format!("{} · {active_ctx}", ui.l.t(level_label_key(s.level)));
    let level_full = level_summary(ui, s.level);
    let level_tip = ui.l.f(
        "ui.mini_context_tip",
        &[("level", &level_full), ("count", &active_ctx_str)],
    );

    let attach_count = s.attachments.len();
    let attach_count_str = attach_count.to_string();
    let attach_open = this.pop == Some(Pop::Attachments);
    let attach_active = attach_count > 0 || attach_open;
    let attach_tip = if attach_count > 0 {
        ui.l.f("ui.mini_attach_manage_tip", &[("count", &attach_count_str)])
    } else {
        ui.l.f("ui.mini_attach_tip", &[("count", &attach_count_str)])
    };

    div()
        .id("mini-context-bar")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .min_w_0()
        .w_full()
        .child(
            div()
                .id("mini-project")
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .cursor_pointer()
                .when(project_open, |d| {
                    d.border_color(p.primary()).bg(p.primary_tint())
                })
                .when(!project_open, |d| {
                    d.border_color(p.border())
                        .bg(p.card())
                        .hover(|h| h.bg(p.hover()))
                })
                .focusable_ring(this.focus.get("mini-project", cx), p)
                .aria_label(project_tip.clone())
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(project_tip.clone()).build(window, cx)
                })
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_MICRO))
                        .text_color(if project_open { p.primary() } else { p.text2() })
                        .child(crate::icons::mark("▣")),
                )
                .child(
                    ui.micro(project_name)
                        .text_color(if project_open {
                            p.primary()
                        } else if has_project {
                            p.text()
                        } else {
                            p.muted()
                        })
                        .min_w_0()
                        .truncate(),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_MICRO))
                        .text_color(p.muted())
                        .child(crate::icons::mark("▾")),
                )
                .on_activate(cx, |this, window, cx| {
                    this.open_pop(Pop::Projects, window, cx)
                }),
        )
        .child(
            div()
                .id("mini-context")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .cursor_pointer()
                .when(level_open, |d| {
                    d.border_color(p.primary()).bg(p.primary_tint())
                })
                .when(!level_open, |d| {
                    d.border_color(p.border())
                        .bg(p.card())
                        .hover(|h| h.bg(p.hover()))
                })
                .focusable_ring(this.focus.get("mini-context", cx), p)
                .aria_label(level_tip.clone())
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(level_tip.clone()).build(window, cx)
                })
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_MICRO))
                        .text_color(p.primary())
                        .child(crate::icons::mark("≋")),
                )
                .child(
                    ui.mono(level_short, TEXT_MICRO)
                        .line_height(px(14.))
                        .text_color(if level_open { p.primary() } else { p.text() }),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_MICRO))
                        .text_color(p.muted())
                        .child(crate::icons::mark("▾")),
                )
                .on_activate(cx, |this, window, cx| this.open_pop(Pop::Level, window, cx)),
        )
        .child(
            div()
                .id("mini-attachments")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .cursor_pointer()
                .when(attach_active, |d| {
                    d.border_color(p.primary()).bg(p.primary_tint())
                })
                .when(!attach_active, |d| {
                    d.border_color(p.border())
                        .bg(p.card())
                        .hover(|h| h.bg(p.hover()))
                })
                .focusable_ring(this.focus.get("mini-attachments", cx), p)
                .aria_label(attach_tip.clone())
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(attach_tip.clone()).build(window, cx)
                })
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_MICRO))
                        .text_color(if attach_active {
                            p.primary()
                        } else {
                            p.text2()
                        })
                        .child(crate::icons::mark("⎘")),
                )
                .child(
                    ui.mono(attach_count_str, TEXT_MICRO)
                        .line_height(px(14.))
                        .text_color(if attach_active {
                            p.primary()
                        } else {
                            p.text2()
                        }),
                )
                .on_activate(cx, |this, window, cx| {
                    if this.st.read(cx).attachments.is_empty() {
                        this.pick_attachments(cx);
                    } else {
                        this.open_pop(Pop::Attachments, window, cx);
                    }
                }),
        )
}

fn footer(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    has_result: bool,
    busy: bool,
    has_delivery_text: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let bar = div()
        .flex()
        .flex_wrap()
        .items_center()
        .flex_none()
        .gap(px(6.))
        .px(px(10.))
        .py(px(8.))
        .border_t_1()
        .border_color(p.border())
        .bg(p.surface());
    if busy {
        return bar.child(
            ui.btn_secondary(
                "mini-cancel",
                ui.l.t("improve.cancel"),
                this.focus.get("mini-cancel", cx),
            )
            .child(ui.kbd("Esc"))
            .flex_none()
            .on_activate(cx, |this, _window, cx| {
                this.st.update(cx, |s, cx| s.cancel_enhance(cx))
            }),
        );
    }
    if matches!(s.phase, Phase::Failed { .. }) {
        let dismiss_label = if s.result.is_some() {
            ui.l.t("ui.back_to_result")
        } else {
            ui.l.t("ui.dismiss_error")
        };
        return bar
            .flex_wrap()
            .gap(px(4.))
            .py(px(6.))
            .max_h(px(MINI_FAILURE_FOOTER_MAX_H))
            .child(
                ui.btn_primary(
                    "mini-retry",
                    ui.l.t("common.retry"),
                    None,
                    this.focus.get("mini-retry", cx),
                )
                .px(px(8.))
                .py(px(3.))
                .text_size(px(TEXT_MICRO))
                .line_height(px(14.))
                .flex_none()
                .on_activate(cx, |this, window, cx| this.enhance(window, cx)),
            )
            .child(
                ui.btn_secondary(
                    "mini-switch-model",
                    format!("{} ▾", ui.l.t("ui.switch_model")),
                    this.focus.get("mini-switch-model", cx),
                )
                .px(px(8.))
                .py(px(3.))
                .text_size(px(TEXT_MICRO))
                .line_height(px(14.))
                .flex_none()
                .on_activate(cx, |this, window, cx| {
                    this.open_pop(crate::app::Pop::Model, window, cx)
                }),
            )
            .child(
                ui.btn_secondary(
                    "mini-dismiss-error",
                    dismiss_label,
                    this.focus.get("mini-dismiss-error", cx),
                )
                .px(px(8.))
                .py(px(3.))
                .text_size(px(TEXT_MICRO))
                .line_height(px(14.))
                .flex_none()
                .on_activate(cx, |this, window, cx| this.dismiss_error(window, cx)),
            )
            .child(
                ui.btn_ghost(
                    "mini-configure",
                    ui.l.t("ui.configure_models"),
                    this.focus.get("mini-configure", cx),
                )
                .px(px(8.))
                .py(px(3.))
                .text_size(px(TEXT_MICRO))
                .line_height(px(14.))
                .flex_none()
                .on_activate(cx, |this, window, cx| {
                    this.open_workbench_at(Tab::Models, window, cx)
                }),
            );
    }
    let can_deliver = has_delivery_text;
    let unconfigured = s.loaded && s.primary_model_line(ui.l.lang()).is_none();
    let clarify_open = !s.phase.busy() && !s.clarify.questions.is_empty();
    let enhance_label = if unconfigured {
        ui.l.t("ui.setup_configure")
    } else {
        ui.l.t("ui.mini_enhance")
    };
    let paste_label = ui.l.t("ui.mini_paste");
    let enhance_tip = format!("{enhance_label} (Enter)");
    let paste_tip = format!("{paste_label} (Ctrl+Enter)");
    let enhance_focus = this.focus.get("mini-enhance", cx);
    let enhance = if has_result {
        ui.btn_secondary_state("mini-enhance", enhance_label, !clarify_open, enhance_focus)
            .child(ui.kbd("↵").px(px(4.)).flex_none())
    } else {
        ui.btn_primary_state(
            "mini-enhance",
            enhance_label,
            Some("↵"),
            !clarify_open,
            enhance_focus,
        )
    };
    let paste_focus = this.focus.get("mini-paste", cx);
    let paste = if has_result {
        ui.btn_primary_state(
            "mini-paste",
            paste_label,
            Some("Ctrl+↵"),
            can_deliver,
            paste_focus,
        )
    } else {
        ui.btn_secondary_state("mini-paste", paste_label, can_deliver, paste_focus)
            .child(ui.kbd("Ctrl+↵").px(px(4.)).flex_none())
    };
    bar.child(
        enhance
            .px(px(9.))
            .gap(px(5.))
            .flex_none()
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(enhance_tip.clone()).build(window, cx)
            })
            .when(!clarify_open, |d| {
                d.on_activate(cx, move |this, window, cx| {
                    if unconfigured {
                        this.open_provider_setup(window, cx)
                    } else {
                        this.enhance(window, cx)
                    }
                })
            }),
    )
    .child(
        paste
            .px(px(9.))
            .gap(px(5.))
            .flex_none()
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(paste_tip.clone()).build(window, cx)
            })
            .when(can_deliver, |d| {
                d.on_activate(cx, |this, window, cx| this.paste_back(window, cx))
            }),
    )
    .child(
        ui.btn_ghost_state(
            "mini-copy",
            ui.l.t("ui.copy"),
            can_deliver,
            this.focus.get("mini-copy", cx),
        )
        .px(px(8.))
        .flex_none()
        .when(can_deliver, |d| {
            d.on_activate(cx, |this, window, cx| this.copy_delivery(window, cx))
        }),
    )
    .when(!has_result, |d| {
        let has_draft = !this.composer_text(cx).trim().is_empty();
        let scope_open = this.pop == Some(Pop::Scope);
        d.child(
            ui.btn_ghost_state(
                "mini-scope",
                ui.l.t("ui.scope_btn"),
                has_draft,
                this.focus.get("mini-scope", cx),
            )
            .px(px(8.))
            .flex_none()
            .when(scope_open, |b| {
                b.border_color(p.primary())
                    .bg(p.primary_tint())
                    .text_color(p.primary())
            })
            .when(has_draft, |b| {
                b.on_activate(cx, |this, window, cx| {
                    this.open_pop(Pop::Scope, window, cx);
                })
            }),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{
        MINI_ANCHOR_BTN_SIZE, MINI_AUTO_HIDE_SIZE, MINI_BANNERS_MAX_H, MINI_BODY_GAP, MINI_BODY_PX,
        MINI_BODY_PY, MINI_COMPOSER_COMPACT_MAX_H, MINI_CONTEXT_BAR_H, MINI_DELIVERY_FOOTER_H,
        MINI_FAILURE_FOOTER_MAX_H, MINI_HEADER_BORDER_B, MINI_HEADER_GAP, MINI_HEADER_H,
        MINI_HEADER_PL, MINI_META_ROW_GAP, MINI_MODEL_INDICATOR_H, MINI_OUTER_BORDER_PX,
        MINI_RESULT_MIN_H, MINI_STATUS_MIN_H, MINI_TO_FLOATING_SIZE,
        MINI_TRIGGER_POPOVER_COMPACT_MAX_H, MINI_TRIGGER_POPOVER_MAX_H,
    };
    use crate::theme::MINI_SIZE;

    #[test]
    fn mini_failure_budget_preserves_visible_error_region_at_380x320() {
        // 4 body children (context bar, composer, model indicator, status) -> 3 gaps.
        // Paste recovery banner lives inside the scrollable mini-status column when !has_result.
        let body_gaps = MINI_BODY_GAP * 3.0;
        let fixed_chrome = MINI_OUTER_BORDER_PX
            + (MINI_HEADER_H + MINI_HEADER_BORDER_B)
            + (MINI_BODY_PY * 2.0)
            + MINI_CONTEXT_BAR_H
            + MINI_MODEL_INDICATOR_H
            + body_gaps;
        let remaining_for_status =
            MINI_SIZE.1 - fixed_chrome - MINI_COMPOSER_COMPACT_MAX_H - MINI_FAILURE_FOOTER_MAX_H;
        assert!(
            remaining_for_status >= MINI_STATUS_MIN_H,
            "mini-status remaining height {remaining_for_status}px < floor {MINI_STATUS_MIN_H}px"
        );
    }

    #[test]
    fn mini_result_budget_preserves_visible_result_with_all_banners_active() {
        // 5 body children (context bar, composer, model indicator, banners, result) -> 4 gaps.
        let body_gaps = MINI_BODY_GAP * 4.0;
        let fixed_chrome = MINI_OUTER_BORDER_PX
            + (MINI_HEADER_H + MINI_HEADER_BORDER_B)
            + (MINI_BODY_PY * 2.0)
            + MINI_CONTEXT_BAR_H
            + MINI_MODEL_INDICATOR_H
            + MINI_DELIVERY_FOOTER_H
            + body_gaps;
        let remaining_for_result =
            MINI_SIZE.1 - fixed_chrome - MINI_COMPOSER_COMPACT_MAX_H - MINI_BANNERS_MAX_H;
        assert!(
            remaining_for_result >= MINI_RESULT_MIN_H,
            "mini-result remaining height {remaining_for_result}px < floor {MINI_RESULT_MIN_H}px"
        );
    }

    #[test]
    fn mini_header_horizontal_budget_fits_380px_width() {
        // 7 header children (logo, anchor button, auto-hide, drag_region, quick-prompts,
        // to-floating, window_close) -> 6 gaps.
        // Replacing four 22px corner buttons + 3×2px gaps (94px) with one 22px anchor button
        // reclaims 72px for `drag_region` (24px -> 96px minimum budget).
        let logo_w = 16.0;
        let drag_region_min_w = 96.0;
        let quick_prompts_w = 72.0;
        let window_close_w = 34.0;
        let header_gaps = MINI_HEADER_GAP * 6.0;

        let total_header_w = MINI_HEADER_PL
            + logo_w
            + MINI_ANCHOR_BTN_SIZE
            + MINI_AUTO_HIDE_SIZE
            + drag_region_min_w
            + quick_prompts_w
            + MINI_TO_FLOATING_SIZE
            + window_close_w
            + header_gaps;
        let inner_width = MINI_SIZE.0 - MINI_OUTER_BORDER_PX;
        assert!(
            total_header_w <= inner_width,
            "mini header width {total_header_w}px exceeds inner width {inner_width}px"
        );
    }

    #[test]
    fn mini_trigger_popover_budget_fits_380x320_with_header_composer_and_footer() {
        // 4 body children (context bar, compact composer, trigger popover, model indicator) -> 3 gaps.
        let body_gaps = MINI_BODY_GAP * 3.0;
        let base_chrome = MINI_OUTER_BORDER_PX
            + (MINI_HEADER_H + MINI_HEADER_BORDER_B)
            + (MINI_BODY_PY * 2.0)
            + MINI_CONTEXT_BAR_H
            + MINI_MODEL_INDICATOR_H
            + body_gaps;

        let idle_total = base_chrome
            + MINI_COMPOSER_COMPACT_MAX_H
            + MINI_TRIGGER_POPOVER_MAX_H
            + MINI_DELIVERY_FOOTER_H;
        assert!(
            idle_total <= MINI_SIZE.1,
            "mini idle trigger popover height {idle_total}px exceeds viewport {}px",
            MINI_SIZE.1
        );

        let failure_total = base_chrome
            + MINI_COMPOSER_COMPACT_MAX_H
            + MINI_TRIGGER_POPOVER_COMPACT_MAX_H
            + MINI_FAILURE_FOOTER_MAX_H;
        assert!(
            failure_total <= MINI_SIZE.1,
            "mini failure trigger popover height {failure_total}px exceeds viewport {}px",
            MINI_SIZE.1
        );
    }

    #[test]
    fn mini_meta_row_horizontal_budget_fits_380px_width_without_clipping_model_indicator() {
        // Inner body width at 380px: 380 - 2 (outer border) - 20 (px(10.) * 2) = 358px.
        // Compact optimization_target_toggle (worst-case PT-BR: "Prompt de usuário" + "System prompt"
        // at 11px TEXT_MICRO, px(6.) + 2px border per pill, p(1.) + border(1.) + gap(2.) container)
        // takes ~210px, leaving >= 140px for the flexible truncating model_indicator.
        let inner_body_w = MINI_SIZE.0 - MINI_OUTER_BORDER_PX - (MINI_BODY_PX * 2.0);
        let compact_target_toggle_max_w = 210.0;
        let min_model_indicator_w = 120.0;
        let remaining_for_model = inner_body_w - compact_target_toggle_max_w - MINI_META_ROW_GAP;
        assert!(
            remaining_for_model >= min_model_indicator_w,
            "mini model_indicator width {remaining_for_model}px < floor {min_model_indicator_w}px"
        );
    }
}
