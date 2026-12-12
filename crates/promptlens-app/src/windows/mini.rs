//! Modo Mini (`380×320`): janela pequena, sempre por cima, encaixada num dos 4 cantos da área de
//! trabalho. Com auto-ocultar ela recolhe numa aba de `44×36` colada no canto e volta a expandir
//! quando o mouse passa por cima (o polling do cursor vive em `app.rs` e só roda neste modo).

use crate::app::PromptLens;
use crate::prefs::MiniCorner;
use crate::state::{AppState, Mode, Phase, Tab};
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::views::shared::{drag_region, model_indicator, window_close};
use crate::widgets::Ui;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};
use gpui_component::input::Textarea;

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    _window: &mut Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let s = this.st.read(cx);
    if s.mini_collapsed {
        return peek(ui, cx);
    }
    let p = ui.p;
    let busy = s.phase.busy();
    let has_result = s.result.is_some() && s.phase == Phase::Done;

    let panel = div()
        .size_full()
        .flex()
        .flex_col()
        .rounded(px(RADIUS_LG))
        .overflow_hidden()
        .border_1()
        .border_color(p.primary())
        .bg(p.surface())
        .child(header(ui, s, cx))
        .child(body(this, ui, s, busy, has_result, cx))
        .child(footer(ui, s, has_result, busy, cx));

    div()
        .size_full()
        .relative()
        .child(panel)
        .children(crate::views::shared::overlay(this, ui, s, Mode::Mini, cx))
        .into_any_element()
}

/// Aba recolhida: só o ícone da lente com um brilho tangerina sutil.
fn peek(ui: &Ui, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    div()
        .id("mini-peek")
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.primary())
        .bg(p.primary_tint())
        .cursor_pointer()
        .child(div().text_size(px(18.)).text_color(p.primary()).child("◎"))
        .on_click(cx.listener(|this, _, window, cx| this.mini_expand(window, cx)))
        .into_any_element()
}

fn header(ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> impl IntoElement {
    let p = ui.p;
    let corner_buttons = MiniCorner::ALL.into_iter().enumerate().map(|(i, corner)| {
        let active = s.prefs.mini_corner == corner;
        let tip = ui.l.t(corner.label_key());
        div()
            .id(("mini-corner", i))
            .flex()
            .items_center()
            .justify_center()
            .size(px(22.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .text_size(px(TEXT_SMALL))
            .when(active, |d| d.bg(p.primary_tint()).text_color(p.primary()))
            .when(!active, |d| {
                d.text_color(p.text2())
                    .hover(|h| h.bg(p.hover()).text_color(p.text()))
            })
            .child(corner.glyph())
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
            .on_click(
                cx.listener(move |this, _, window, cx| this.set_mini_corner(corner, window, cx)),
            )
    });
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
        .gap(px(6.))
        .pl(px(10.))
        .h(px(34.))
        .border_b_1()
        .border_color(p.border())
        .child(div().text_size(px(16.)).text_color(p.primary()).child("◎"))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .children(corner_buttons),
        )
        .child(
            div()
                .id("mini-auto-hide")
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(2.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_size(px(TEXT_MICRO))
                .when(auto_hide, |d| {
                    d.bg(p.primary_tint()).text_color(p.primary())
                })
                .when(!auto_hide, |d| {
                    d.text_color(p.text2()).hover(|h| h.bg(p.hover()))
                })
                .child(if auto_hide { "◐" } else { "◉" })
                .child(pin_label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_mini_auto_hide(!auto_hide, window, cx)
                })),
        )
        .child(drag_region())
        .child(
            div()
                .id("mini-to-floating")
                .flex()
                .items_center()
                .justify_center()
                .size(px(26.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .text_size(px(TEXT_SMALL))
                .text_color(p.text2())
                .hover(|h| h.bg(p.hover()).text_color(p.text()))
                .child("⤢")
                .tooltip({
                    let tip = ui.l.t("ui.floating_mode");
                    move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    }
                })
                .on_click(
                    cx.listener(|this, _, window, cx| this.set_mode(Mode::Floating, window, cx)),
                ),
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
    let composer = Textarea::new(&this.inp.composer)
        .appearance(false)
        .bordered(false);
    let status: Option<AnyElement> = if busy {
        Some(
            ui.micro(ui.l.t("ui.mini_working"))
                .text_color(p.primary())
                .into_any_element(),
        )
    } else if let Phase::Failed(message) = &s.phase {
        Some(
            div()
                .id("mini-error")
                .max_h(px(96.))
                .overflow_y_scroll()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.danger())
                .bg(p.danger_tint())
                .px(px(10.))
                .py(px(6.))
                .child(ui.body_sm(message.clone()).text_color(p.text()))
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
        .gap(px(8.))
        .px(px(10.))
        .py(px(8.))
        .child(
            div()
                .id("mini-composer")
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(p.primary())
                .bg(p.card())
                .px(px(10.))
                .py(px(6.))
                .max_h(px(if has_result { 70. } else { 150. }))
                .overflow_hidden()
                .child(composer),
        )
        .child(
            div()
                .flex()
                .items_center()
                .child(model_indicator(ui, s, cx)),
        )
        .children(status)
        .children(s.result.as_ref().filter(|_| has_result).map(|result| {
            div()
                .id("mini-result")
                .flex_1()
                .min_h_0()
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

fn footer(
    ui: &Ui,
    s: &AppState,
    has_result: bool,
    busy: bool,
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
        .border_color(p.border());
    if busy {
        return bar.child(
            ui.btn_secondary("mini-cancel", ui.l.t("improve.cancel"))
                .child(ui.kbd("Esc"))
                .flex_none()
                .on_click(cx.listener(|this, _, _window, cx| {
                    this.st.update(cx, |s, cx| s.cancel_enhance(cx))
                })),
        );
    }
    if matches!(s.phase, Phase::Failed(_)) {
        return bar
            .child(
                ui.btn_primary("mini-retry", ui.l.t("common.retry"), None)
                    .flex_none()
                    .on_click(cx.listener(|this, _, _window, cx| this.enhance(cx))),
            )
            .child(
                ui.btn_secondary("mini-configure", ui.l.t("ui.configure_models"))
                    .flex_none()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_workbench_at(Tab::Models, window, cx)
                    })),
            );
    }
    let enhance_label = format!("{} (Enter)", ui.l.t("ui.mini_enhance"));
    let paste_label = format!("{} (Ctrl+Enter)", ui.l.t("ui.mini_paste"));
    let enhance = if has_result {
        ui.btn_secondary("mini-enhance", enhance_label)
    } else {
        ui.btn_primary("mini-enhance", enhance_label, None)
    };
    let paste = if has_result {
        ui.btn_primary("mini-paste", paste_label, None)
    } else {
        ui.btn_secondary("mini-paste", paste_label)
    };
    bar.child(
        enhance
            .flex_none()
            .on_click(cx.listener(|this, _, _window, cx| this.enhance(cx))),
    )
    .child(
        paste
            .flex_none()
            .on_click(cx.listener(|this, _, window, cx| this.paste_back(window, cx))),
    )
    .child(
        ui.btn_ghost("mini-copy", ui.l.t("ui.copy"))
            .flex_none()
            .on_click(cx.listener(|this, _, _window, cx| {
                let text = this.delivery_text(cx);
                this.copy_text(text, cx);
            })),
    )
}
