use super::*;
use crate::app::{Pop, PromptLens, clipboard_image};
use crate::state::{AppState, quick_choices};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO};
use crate::widgets::Ui;
use gpui::{AnyElement, Context, ExternalPaths, IntoElement, ParentElement, Styled, div, px};
use gpui_component::input::Textarea;

// ------------------------------------------------------------------------------------------
// Composer
// ------------------------------------------------------------------------------------------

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
    div()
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
                                        .child("⎘"),
                                )
                                .child(ui.mono(a.name.clone(), TEXT_MICRO))
                                .child(
                                    ui.icon_btn(
                                        ("rm-attachment", i),
                                        "✕",
                                        ui.l.t("ui.remove_attachment"),
                                        true,
                                        this.focus.get(format!("rm-attachment:{i}"), cx),
                                    )
                                    .hover(move |d| d.bg(p.danger_tint()).text_color(p.danger()))
                                    .on_activate(
                                        cx,
                                        move |this, _window, cx| {
                                            this.st.update(cx, |s, cx| s.remove_attachment(i, cx));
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
            .child("✦")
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
