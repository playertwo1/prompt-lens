//! Blocos compartilhados entre o Modo Flutuante e a aba Melhorar do Workbench:
//! composer, pills, preview de contexto, resultado, entrega e os popovers (T9–T12).

use crate::app::{ModalFocusTarget, Pop, PromptLens, clipboard_image};
use crate::i18n::{self, L};
use crate::markdown;
use crate::state::{AppState, Conn, Mode, Phase, QuickSel, Tab, quick_choices};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::widgets::{KeyboardControl as _, Ui, focus_ring, trap_modal_tab};
use gpui::{
    AnyElement, Context, Div, ElementId, ExternalPaths, FocusHandle, Focusable, FontWeight,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, PathBuilder, SharedString, Styled,
    Window, WindowControlArea, canvas, div, list, point, prelude::*, px,
};
use gpui_component::input::Textarea;
use promptlens_core::context::Level;
use promptlens_core::fallback::ErrorClass;
use promptlens_core::prompts::Style;
use promptlens_core::quick::{
    DeliveryMode, QuickPromptMatch, QuickScopeFilter, match_inline_triggers,
};
use promptlens_core::rules::built_in_structures;
use promptlens_core::storage::Project;
use promptlens_platform::geometry::{OVERLAY_MARGIN, OverlayAnchor, VerticalEdge, clamp_overlay};

pub use crate::backend::LEVELS;

pub fn level_label_key(level: Level) -> &'static str {
    match level {
        Level::Off => "context.level.off",
        Level::Basic => "context.level.basic",
        Level::Standard => "context.level.standard",
        Level::Deep => "context.level.deep",
        Level::Max => "context.level.max",
    }
}

pub fn style_key(style: Style) -> &'static str {
    match style {
        Style::Balanced => "style.balanced",
        Style::Concise => "style.concise",
        Style::Detailed => "style.detailed",
        Style::Bugfix => "style.bugfix",
        Style::Feature => "style.feature",
        Style::Refactor => "style.refactor",
        Style::Review => "style.review",
        Style::Plan => "style.plan",
        Style::Custom => "style.custom",
    }
}

pub fn structure_label(lang: crate::i18n::Lang, id: &str, fallback: &str) -> String {
    match id {
        "brief" => crate::i18n::tx(lang, "structure.brief").to_string(),
        "steps" => crate::i18n::tx(lang, "structure.steps").to_string(),
        "spec" => crate::i18n::tx(lang, "structure.spec").to_string(),
        "plan" => crate::i18n::tx(lang, "structure.plan").to_string(),
        _ => fallback.to_string(),
    }
}

/// `Deep · 4/5`.
pub fn level_summary(ui: &Ui, level: Level) -> String {
    format!(
        "{} · {}/5",
        ui.l.t(level_label_key(level)),
        level.rank() + 1
    )
}

fn short_name(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

// ------------------------------------------------------------------------------------------
// Barra de topo
// ------------------------------------------------------------------------------------------

pub fn brand(ui: &Ui) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(16.))
                .text_color(ui.p.primary())
                .child("◎"),
        )
        .child(ui.title_md("PromptLens"))
}

pub fn project_pill(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let name = s.project_name();
    let tip = name.clone();
    div()
        .id("project-pill")
        .flex()
        .items_center()
        .min_w_0()
        .max_w(px(180.))
        .gap(px(6.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border_control())
        .bg(p.card())
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(this.focus.get("project-pill", cx), p)
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_SMALL))
                .text_color(p.text2())
                .child("▣"),
        )
        .child(ui.label(name).text_color(p.text()).min_w_0().truncate())
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_MICRO))
                .text_color(p.muted())
                .child("▾"),
        )
        .on_activate(cx, |this, window, cx| {
            this.open_pop(Pop::Projects, window, cx)
        })
}

pub fn level_pill(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    div()
        .id("level-pill")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border_control())
        .bg(p.card())
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(this.focus.get("level-pill", cx), p)
        .child(
            div()
                .text_size(px(TEXT_SMALL))
                .text_color(p.primary())
                .child("≋"),
        )
        .child(
            ui.mono(level_summary(ui, s.level), TEXT_MICRO)
                .text_color(p.text()),
        )
        .on_activate(cx, |this, window, cx| this.open_pop(Pop::Level, window, cx))
}

pub fn expand_button(
    this: &PromptLens,
    ui: &Ui,
    mode: Mode,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let key = if mode == Mode::Floating {
        "ui.expand"
    } else {
        "ui.floating_mode"
    };
    let glyph = if mode == Mode::Floating { "⤢" } else { "⤡" };
    ui.btn_secondary(
        "toggle-mode",
        format!("{glyph}  {}", ui.l.t(key)),
        this.focus.get("toggle-mode", cx),
    )
    .flex_none()
    .on_activate(cx, |this, window, cx| this.toggle_mode(window, cx))
}

fn mini_button(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> impl IntoElement {
    let tip = ui.l.t("ui.mini_mode");
    ui.btn_secondary(
        "open-mini",
        ui.l.t("ui.mini_button"),
        this.focus.get("open-mini", cx),
    )
    .h(px(30.))
    .px(px(8.))
    .py(px(0.))
    .flex_none()
    .text_color(ui.p.primary())
    .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
    .on_activate(cx, |this, window, cx| this.set_mode(Mode::Mini, window, cx))
}

/// Botão compacto `⚙ Configurações` do Modo Flutuante: expande já na aba Configurações.
pub fn settings_button(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> impl IntoElement {
    ui.btn_secondary(
        "open-settings",
        format!("⚙  {}", ui.l.t("ui.nav_settings")),
        this.focus.get("open-settings", cx),
    )
    .flex_none()
    .on_activate(cx, |this, window, cx| {
        this.open_workbench_at(Tab::Settings, window, cx)
    })
}

/// Área vazia do cabeçalho que arrasta a janela (`Drag`). Fica entre os grupos da esquerda e da
/// direita, sem sobrepor botões, porque o Windows resolve o hit-test por área.
pub fn drag_region() -> impl IntoElement {
    div()
        .flex_1()
        .min_w(px(24.))
        .self_stretch()
        .window_control_area(WindowControlArea::Drag)
}

const MINIMIZE_ICON: &[&[(f32, f32)]] = &[&[(3., 7.), (11., 7.)]];
const MAXIMIZE_ICON: &[&[(f32, f32)]] = &[&[(3., 3.), (11., 3.), (11., 11.), (3., 11.), (3., 3.)]];
const RESTORE_ICON: &[&[(f32, f32)]] = &[
    &[(2.5, 4.5), (9.5, 4.5), (9.5, 11.5), (2.5, 11.5), (2.5, 4.5)],
    &[(4.5, 4.5), (4.5, 2.5), (11.5, 2.5), (11.5, 9.5), (9.5, 9.5)],
];
const CLOSE_ICON: &[&[(f32, f32)]] = &[&[(3.5, 3.5), (10.5, 10.5)], &[(10.5, 3.5), (3.5, 10.5)]];

/// O Windows cuida dos cliques e dos Snap Layouts pelas áreas nativas.
fn window_button(
    ui: &Ui,
    area: WindowControlArea,
    strokes: &'static [&[(f32, f32)]],
) -> impl IntoElement {
    let p = ui.p;
    let close = area == WindowControlArea::Close;
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(34.))
        .h(px(30.))
        .flex_none()
        .rounded(px(RADIUS_SM))
        .hover(move |s| s.bg(if close { p.danger_tint() } else { p.hover() }))
        .window_control_area(area)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let mut path = PathBuilder::stroke(px(1.5));
                    for stroke in strokes {
                        if let Some((&(x, y), rest)) = stroke.split_first() {
                            path.move_to(bounds.origin + point(px(x), px(y)));
                            for &(x, y) in rest {
                                path.line_to(bounds.origin + point(px(x), px(y)));
                            }
                        }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, p.text2());
                    }
                },
            )
            .size(px(14.)),
        )
}

pub fn window_close(ui: &Ui) -> impl IntoElement {
    window_button(ui, WindowControlArea::Close, CLOSE_ICON)
}

pub fn window_controls(
    this: &PromptLens,
    ui: &Ui,
    maximized: Option<bool>,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .flex_none()
        .gap(px(2.))
        .ml(px(8.))
        .pr(px(6.))
        .child(mini_button(this, ui, cx))
        .child(window_button(ui, WindowControlArea::Min, MINIMIZE_ICON))
        .children(maximized.map(|max| {
            window_button(
                ui,
                WindowControlArea::Max,
                if max { RESTORE_ICON } else { MAXIMIZE_ICON },
            )
        }))
        .child(window_close(ui))
}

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
        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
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
                "enter" if no_mods && no_shift => {
                    cx.stop_propagation();
                    this.confirm_inline_trigger(this.inline_triggers.selected, window, cx);
                }
                "escape" => {
                    cx.stop_propagation();
                    this.dismiss_inline_triggers(cx);
                }
                _ => {}
            }
        }))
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
        );
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(card)
        .children(inline_trigger_popover(this, ui, s, cx))
}

fn inline_trigger_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    if this.pop.is_some() || this.quick_form.is_some() || this.inline_triggers.token.is_none() {
        return None;
    }
    let draft = this.composer_text(cx);
    if this.inline_triggers.dismissed_draft.as_deref() == Some(draft.as_str()) {
        return None;
    }
    let lookup = match_inline_triggers(&s.quick_lib.prompts, s.project_key().as_deref(), &draft)?;
    let p = ui.p;
    let sel = this
        .inline_triggers
        .selected
        .min(lookup.matches.len().saturating_sub(1));

    let rows: Vec<AnyElement> = lookup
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
                quick_preview_line(&m.prompt.text, 64)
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
            } else if active && !m.prompt.confirm_2_clicks {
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
                .items_center()
                .justify_between()
                .gap(px(10.))
                .px(px(12.))
                .py(px(7.))
                .cursor_pointer()
                .when(i > 0, |d| d.border_t_1().border_color(p.border()))
                .when(active && !armed, |d| {
                    d.bg(p.primary_tint())
                        .border_l_2()
                        .border_color(p.primary())
                })
                .when(armed, |d| {
                    d.bg(p.danger_tint()).border_l_2().border_color(p.danger())
                })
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
                        .gap(px(8.))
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

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(12.))
        .py(px(6.))
        .border_b_1()
        .border_color(p.border())
        .bg(p.surface())
        .child(
            div()
                .text_size(px(TEXT_MICRO))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text2())
                .child(ui.l.t("ui.trigger_pop_title").to_uppercase()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(ui.kbd("Tab"))
                .child(ui.micro("/").text_color(p.muted()))
                .child(ui.kbd("↵"))
                .child(
                    ui.micro(ui.l.t("ui.trigger_pop_expand"))
                        .text_color(p.muted()),
                )
                .child(ui.micro("·").text_color(p.muted()))
                .child(ui.kbd("Esc"))
                .child(
                    ui.micro(ui.l.t("ui.trigger_pop_close"))
                        .text_color(p.muted()),
                ),
        );

    Some(
        ui.popover_surface()
            .id("inline-trigger-popover")
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(header)
            .children(rows)
            .into_any_element(),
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
    let has_payload = !s.context.is_empty() && !s.context_busy;
    let expanded = this.context_strip_expanded;
    let pinned_count = s.context.iter().filter(|c| c.pinned).count();
    let visible_cap = if expanded {
        s.context.len()
    } else {
        limit.max(pinned_count)
    };
    let hidden_count = s.context.len().saturating_sub(visible_cap);
    let shown = s.context.iter().take(visible_cap);
    let secrets_chip: AnyElement = if secrets > 0 {
        let label = format!(
            "⚠ {} ({})",
            ui.l.f("ui.secrets_n", &[("count", &secrets.to_string())]),
            ui.l.t("ui.inspect")
        );
        div()
            .id("ctx-strip-secrets-btn")
            .px(px(8.))
            .py(px(3.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.warning())
            .bg(p.warning_tint())
            .cursor_pointer()
            .focusable_ring(this.focus.get("ctx-strip-secrets-btn", cx), p)
            .child(ui.mono(label, TEXT_MICRO).text_color(p.warning()))
            .on_activate(cx, |this, _window, cx| {
                this.inspect_pre_send_secrets = !this.inspect_pre_send_secrets;
                cx.notify();
            })
            .into_any_element()
    } else {
        div()
            .px(px(8.))
            .py(px(3.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.card())
            .child(
                ui.mono(
                    ui.l.f("ui.secrets_n", &[("count", &secrets.to_string())]),
                    TEXT_MICRO,
                )
                .text_color(p.text2()),
            )
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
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
                .when(has_payload, |d| {
                    let active = this.preview_context_payload;
                    let label = if active {
                        ui.l.t("ui.hide_payload")
                    } else {
                        ui.l.t("ui.view_payload")
                    };
                    d.child(
                        div()
                            .id("ctx-strip-payload-btn")
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .cursor_pointer()
                            .when(active, |d| {
                                d.border_color(p.primary())
                                    .bg(p.primary_tint())
                                    .text_color(p.primary())
                            })
                            .when(!active, |d| {
                                d.border_color(p.border_control())
                                    .bg(p.card())
                                    .text_color(p.text2())
                                    .hover(move |s| s.bg(p.hover()))
                            })
                            .focusable_ring(this.focus.get("ctx-strip-payload-btn", cx), p)
                            .child(ui.micro(label).text_color(if active {
                                p.primary()
                            } else {
                                p.text2()
                            }))
                            .on_activate(cx, |this, _window, cx| {
                                this.preview_context_payload = !this.preview_context_payload;
                                cx.notify();
                            }),
                    )
                })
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
                .child(secrets_chip),
        )
        .when(this.inspect_pre_send_secrets && secrets > 0, |d| {
            d.child(pre_send_redactions_panel(
                ui,
                s,
                "floating-presend-secrets",
                96.0,
            ))
        })
        .when(this.preview_context_payload && has_payload, |d| {
            d.child(packed_context_preview_panel(
                ui,
                s,
                "floating-payload-preview",
                140.0,
            ))
        })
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

/// Linha de ações de editor/modal: Cancelar (com confirmação de 2 cliques quando armado) + Salvar.
#[expect(
    clippy::too_many_arguments,
    reason = "shared editor footer helper takes explicit IDs, focus handles, and callbacks"
)]
pub fn editor_action_buttons(
    this: &PromptLens,
    ui: &Ui,
    armed_key: &str,
    cancel_id: impl Into<ElementId>,
    save_id: impl Into<ElementId>,
    save_label: impl Into<SharedString>,
    cancel_focus: FocusHandle,
    save_focus: FocusHandle,
    on_cancel: impl Fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>) + 'static,
    on_save: impl Fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>) + 'static,
    cx: &Context<PromptLens>,
) -> Div {
    div()
        .flex()
        .gap(px(8.))
        .child(
            if this.is_armed(armed_key) {
                ui.btn_confirm(cancel_id, ui.l.t("ui.cancel"), true, cancel_focus)
            } else {
                ui.btn_secondary(cancel_id, ui.l.t("ui.cancel"), cancel_focus)
            }
            .on_activate(cx, on_cancel),
        )
        .child(
            ui.btn_primary(save_id, save_label, None, save_focus)
                .on_activate(cx, on_save),
        )
}

// ------------------------------------------------------------------------------------------
// Resultado, banners e entrega
// ------------------------------------------------------------------------------------------

fn summarize_secret_labels(redactions: &[crate::engine::RedactionGroup]) -> String {
    let mut labels: Vec<&str> = Vec::new();
    for group in redactions {
        for entry in &group.entries {
            let label = entry.label.as_str();
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
    }
    labels.join(", ")
}

fn format_redaction_entry(entry: &promptlens_core::context::secrets::RedactionEntry) -> String {
    if entry.count > 1 {
        format!("{} ×{} → {}", entry.label, entry.count, entry.placeholder)
    } else {
        format!("{} → {}", entry.label, entry.placeholder)
    }
}

fn format_redaction_groups(
    groups: &[crate::engine::RedactionGroup],
    lang: crate::i18n::Lang,
) -> Vec<(String, String)> {
    groups
        .iter()
        .map(|group| {
            let source = group.source.label(lang);
            let items: Vec<String> = group.entries.iter().map(format_redaction_entry).collect();
            (source, items.join(" · "))
        })
        .collect()
}

/// Divide uma linha em segmentos `(trecho, eh_placeholder_redigido)` para destaque visual.
fn split_redaction_markers(line: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut pos = 0usize;
    let mut plain_start = 0usize;
    while pos < bytes.len() {
        if bytes[pos] == b'[' {
            let rest = &line[pos..];
            if rest.starts_with(promptlens_core::context::secrets::REDACTED) {
                if plain_start < pos {
                    out.push((&line[plain_start..pos], false));
                }
                let end = pos + promptlens_core::context::secrets::REDACTED.len();
                out.push((&line[pos..end], true));
                pos = end;
                plain_start = pos;
                continue;
            }
            if let Some(after_prefix) = rest.strip_prefix("[REDACTED_")
                && let Some(close_rel) = after_prefix.find(']')
            {
                let kind = &after_prefix[..close_rel];
                if !kind.is_empty() && kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    if plain_start < pos {
                        out.push((&line[plain_start..pos], false));
                    }
                    let end = pos + "[REDACTED_".len() + close_rel + 1;
                    out.push((&line[pos..end], true));
                    pos = end;
                    plain_start = pos;
                    continue;
                }
            }
        }
        let ch_len = line[pos..].chars().next().map_or(1, char::len_utf8);
        pos += ch_len;
    }
    if plain_start < line.len() {
        out.push((&line[plain_start..], false));
    }
    if out.is_empty() {
        out.push(("", false));
    }
    out
}

const PREVIEW_MAX_LINES: usize = 250;

/// Painel âmbar pré-envio com os placeholders de segredos mascarados por item de contexto ativo.
pub fn pre_send_redactions_panel(
    ui: &Ui,
    s: &AppState,
    id: &'static str,
    max_h: f32,
) -> AnyElement {
    let p = ui.p;
    let groups = s.active_context_redactions();
    let formatted = format_redaction_groups(&groups, ui.l.lang());
    let mut panel = div()
        .id(id)
        .max_h(px(max_h))
        .overflow_y_scroll()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.warning())
        .bg(p.warning_tint())
        .flex()
        .flex_col()
        .gap(px(6.));
    if !formatted.is_empty() {
        for (idx, (source, entries)) in formatted.into_iter().enumerate() {
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                ui.mono(source, TEXT_MICRO)
                                    .text_color(p.warning())
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .when(idx == 0, |d| {
                                d.child(
                                    ui.micro(ui.l.t("ui.auto_masking_active"))
                                        .text_color(p.warning()),
                                )
                            }),
                    )
                    .child(ui.mono(entries, TEXT_MICRO).text_color(p.text2())),
            );
        }
    } else {
        let labels = s.active_context_masked_labels();
        let fallback = if labels.is_empty() {
            ui.l.t("ui.inspect_none").to_string()
        } else {
            labels.join(", ")
        };
        panel = panel.child(ui.mono(fallback, TEXT_MICRO).text_color(p.text2()));
    }
    panel.into_any_element()
}

/// Bloco monospace escuro com numeração de linhas e destaque para placeholders `[REDACTED_*]`.
pub fn redacted_code_preview(
    ui: &Ui,
    id: impl Into<gpui::ElementId>,
    content: &str,
    max_h: f32,
) -> AnyElement {
    let p = ui.p;
    let all_lines: Vec<&str> = content.lines().collect();
    let total_lines = all_lines.len();
    let shown = total_lines.min(PREVIEW_MAX_LINES);
    let mut box_div = div()
        .id(id)
        .max_h(px(max_h))
        .overflow_y_scroll()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.surface())
        .flex()
        .flex_col()
        .gap(px(2.));
    for (idx, line) in all_lines.into_iter().take(shown).enumerate() {
        let segments = split_redaction_markers(line);
        let mut line_row = div().flex().flex_wrap().items_baseline().gap(px(2.)).child(
            ui.mono(format!("{:>3}", idx + 1), TEXT_MICRO)
                .text_color(p.muted())
                .pr(px(8.))
                .flex_none(),
        );
        for (seg, is_redacted) in segments {
            if is_redacted {
                line_row = line_row.child(
                    div()
                        .px(px(4.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(p.warning())
                        .bg(p.warning_tint())
                        .child(ui.mono(seg.to_string(), TEXT_MICRO).text_color(p.warning())),
                );
            } else {
                line_row =
                    line_row.child(ui.mono(seg.to_string(), TEXT_MICRO).text_color(p.text()));
            }
        }
        box_div = box_div.child(line_row);
    }
    if total_lines > PREVIEW_MAX_LINES {
        let remaining = (total_lines - PREVIEW_MAX_LINES).to_string();
        box_div = box_div.child(
            ui.mono(
                ui.l.f("ui.preview_lines_more", &[("count", &remaining)]),
                TEXT_MICRO,
            )
            .text_color(p.muted()),
        );
    }
    box_div.into_any_element()
}

/// Pré-visualização do payload XML `<project_context>` empacotado com os itens ativos.
pub fn packed_context_preview_panel(
    ui: &Ui,
    s: &AppState,
    id: &'static str,
    max_h: f32,
) -> AnyElement {
    let p = ui.p;
    let xml = s.packed_context_preview();
    if xml.is_empty() {
        return div()
            .id(id)
            .px(px(10.))
            .py(px(8.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.surface())
            .child(
                ui.body_sm(ui.l.t("ui.payload_empty_active"))
                    .text_color(p.muted()),
            )
            .into_any_element();
    }
    redacted_code_preview(ui, id, &xml, max_h)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SecretsBannerData {
    count: usize,
    redactions: Vec<crate::engine::RedactionGroup>,
    masked_labels: Vec<String>,
    pre_send: bool,
}

fn secrets_banner_data(s: &AppState) -> Option<SecretsBannerData> {
    if let Some(result) = s.result.as_ref() {
        if result.secrets == 0 {
            return None;
        }
        Some(SecretsBannerData {
            count: result.secrets,
            redactions: result.redactions.clone(),
            masked_labels: result.masked_labels.clone(),
            pre_send: false,
        })
    } else {
        let count = s.active_context_secrets();
        if count == 0 {
            return None;
        }
        Some(SecretsBannerData {
            count,
            redactions: s.active_context_redactions(),
            masked_labels: s.active_context_masked_labels(),
            pre_send: true,
        })
    }
}

const BANNER_DETAIL_MAX_H: f32 = 96.0;

pub fn paste_recovery_banner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let reason = s.paste_recovery.as_ref()?;
    let p = ui.p;
    let message = reason.message(ui.l.lang());
    Some(
        div()
            .flex()
            .flex_wrap()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.danger())
            .bg(p.danger_tint())
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(TEXT_SMALL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.danger())
                            .child("!"),
                    )
                    .child(ui.label(message).text_color(p.text())),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .max_w_full()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        ui.btn_ghost(
                            "retry-paste-recovery",
                            ui.l.t("ui.paste_retry"),
                            this.focus.get("retry-paste-recovery", cx),
                        )
                        .flex_none()
                        .border_1()
                        .border_color(p.danger())
                        .bg(p.danger_tint())
                        .text_color(p.danger())
                        .on_activate(cx, |this, window, cx| this.paste_back(window, cx)),
                    )
                    .child(
                        ui.btn_secondary(
                            "copy-paste-recovery",
                            ui.l.t("ui.copy"),
                            this.focus.get("copy-paste-recovery", cx),
                        )
                        .flex_none()
                        .on_activate(cx, |this, window, cx| this.copy_delivery(window, cx)),
                    )
                    .child(
                        ui.btn_ghost(
                            "dismiss-paste-recovery",
                            ui.l.t("ui.dismiss_error"),
                            this.focus.get("dismiss-paste-recovery", cx),
                        )
                        .flex_none()
                        .on_activate(cx, |this, window, cx| {
                            this.dismiss_paste_recovery(window, cx)
                        }),
                    ),
            )
            .into_any_element(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DroppedBannerAction {
    Regenerate,
    SwitchModel,
    ConfigureModels,
}

fn dropped_banner_action(
    dropped: &[crate::engine::DroppedAttachment],
    profiles: &[promptlens_core::presets::Profile],
) -> DroppedBannerAction {
    let has_model_unsupported_image = dropped.iter().any(|item| {
        matches!(
            item.reason,
            crate::engine::DroppedAttachmentReason::ModelUnsupportedImage
        )
    });
    if !has_model_unsupported_image {
        return DroppedBannerAction::Regenerate;
    }
    let has_vision_profile = profiles.iter().any(|profile| {
        promptlens_core::attachments::image_support(profile)
            != promptlens_core::attachments::ImageSupport::None
    });
    if has_vision_profile {
        DroppedBannerAction::SwitchModel
    } else {
        DroppedBannerAction::ConfigureModels
    }
}

pub fn dropped_attachments_banner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let result = s.result.as_ref()?;
    let lang = ui.l.lang();
    let summary = crate::engine::summarize_dropped_attachments(lang, &result.dropped_attachments)?;
    let p = ui.p;
    let action = dropped_banner_action(&result.dropped_attachments, &s.profiles);
    let inline_hint = (result.dropped_attachments.len() == 1)
        .then(|| result.dropped_attachments[0].reason.hint(lang));
    let detail: Option<AnyElement> = if this.inspect_dropped {
        Some(
            div()
                .id("dropped-attachments-detail")
                .max_h(px(BANNER_DETAIL_MAX_H))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(6.))
                .border_t_1()
                .border_color(p.border())
                .children(result.dropped_attachments.iter().map(|item| {
                    let reason = item.reason.label(lang);
                    let hint = item.reason.hint(lang);
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .child(
                                    ui.mono(item.path.clone(), TEXT_MICRO)
                                        .min_w_0()
                                        .truncate()
                                        .text_color(p.text2()),
                                )
                                .child(
                                    ui.mono(reason, TEXT_MICRO)
                                        .flex_none()
                                        .text_color(p.warning()),
                                ),
                        )
                        .child(ui.micro(hint).text_color(p.muted()))
                }))
                .into_any_element(),
        )
    } else {
        None
    };
    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.warning())
            .bg(p.warning_tint())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(TEXT_SMALL))
                                    .text_color(p.warning())
                                    .child("⚠"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .gap(px(2.))
                                    .child(ui.label(summary).text_color(p.text()))
                                    .children(
                                        inline_hint
                                            .map(|hint| ui.micro(hint).text_color(p.muted())),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .max_w_full()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                ui.btn_ghost(
                                    "inspect-dropped-attachments",
                                    ui.l.t("ui.attach_details"),
                                    this.focus.get("inspect-dropped-attachments", cx),
                                )
                                .flex_none()
                                .text_color(p.warning())
                                .on_activate(
                                    cx,
                                    |this, _window, cx| {
                                        this.inspect_dropped = !this.inspect_dropped;
                                        cx.notify();
                                    },
                                ),
                            )
                            .child(match action {
                                DroppedBannerAction::SwitchModel => ui
                                    .btn_ghost(
                                        "dropped-switch-model",
                                        format!("{} ▾", ui.l.t("ui.switch_model")),
                                        this.focus.get("dropped-switch-model", cx),
                                    )
                                    .flex_none()
                                    .border_1()
                                    .border_color(p.primary())
                                    .bg(p.primary_tint())
                                    .text_color(p.primary())
                                    .on_activate_at(cx, |this, anchor, window, cx| {
                                        if let Some(pos) = anchor {
                                            this.open_pop_at(Pop::Model, pos, window, cx);
                                        } else {
                                            this.open_pop(Pop::Model, window, cx);
                                        }
                                    })
                                    .into_any_element(),
                                DroppedBannerAction::ConfigureModels => ui
                                    .btn_ghost(
                                        "dropped-configure-models",
                                        ui.l.t("ui.configure_models"),
                                        this.focus.get("dropped-configure-models", cx),
                                    )
                                    .flex_none()
                                    .border_1()
                                    .border_color(p.primary())
                                    .bg(p.primary_tint())
                                    .text_color(p.primary())
                                    .on_activate(cx, |this, window, cx| {
                                        this.open_workbench_at(Tab::Models, window, cx)
                                    })
                                    .into_any_element(),
                                DroppedBannerAction::Regenerate => ui
                                    .btn_ghost(
                                        "dropped-regenerate",
                                        ui.l.t("ui.regenerate"),
                                        this.focus.get("dropped-regenerate", cx),
                                    )
                                    .flex_none()
                                    .border_1()
                                    .border_color(p.warning())
                                    .bg(p.warning_tint())
                                    .text_color(p.warning())
                                    .on_activate(cx, |this, _window, cx| this.regenerate(cx))
                                    .into_any_element(),
                            }),
                    ),
            )
            .children(detail)
            .into_any_element(),
    )
}

pub fn secrets_banner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let data = secrets_banner_data(s)?;
    secrets_banner_from_data(
        this,
        ui,
        data.count,
        &data.redactions,
        &data.masked_labels,
        data.pre_send,
        false,
        cx,
    )
}

/// Banner de segredos mascarados durante uma comparação A/B ativa.
pub fn secrets_banner_for_ab(
    this: &PromptLens,
    ui: &Ui,
    ab: &crate::state::AbCompareState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    secrets_banner_from_data(
        this,
        ui,
        ab.secrets,
        &ab.redactions,
        &ab.masked_labels,
        false,
        false,
        cx,
    )
}

/// Versão compacta do banner de segredos para o Modo Mini (`380×320`).
pub fn secrets_banner_compact(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let data = secrets_banner_data(s)?;
    secrets_banner_from_data(
        this,
        ui,
        data.count,
        &data.redactions,
        &data.masked_labels,
        data.pre_send,
        true,
        cx,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "shares rendering between post-result, pre-send, compact, and A/B banners"
)]
fn secrets_banner_from_data(
    this: &PromptLens,
    ui: &Ui,
    secrets: usize,
    redactions: &[crate::engine::RedactionGroup],
    masked_labels: &[String],
    pre_send: bool,
    compact: bool,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    if secrets == 0 {
        return None;
    }
    let p = ui.p;
    let count = secrets.to_string();
    let expanded = if pre_send {
        this.inspect_pre_send_secrets
    } else {
        this.inspect
    };
    let summary = if compact {
        ui.l.f("ui.secrets_banner_compact", &[("count", &count)])
    } else {
        let base_summary = ui.l.f("ui.secrets_banner", &[("count", &count)]);
        let label_summary = summarize_secret_labels(redactions);
        if label_summary.is_empty() {
            base_summary
        } else {
            format!("{base_summary} ({label_summary})")
        }
    };
    let detail: Option<AnyElement> = if expanded {
        if compact {
            let lang = ui.l.lang();
            let lines: Vec<String> = if !redactions.is_empty() {
                format_redaction_groups(redactions, lang)
                    .into_iter()
                    .map(|(source, entries)| format!("{source}: {entries}"))
                    .collect()
            } else if !masked_labels.is_empty() {
                vec![masked_labels.join(", ")]
            } else {
                vec![ui.l.t("ui.inspect_none").to_string()]
            };
            Some(
                div()
                    .id("mini-secrets-inspect")
                    .max_h(px(64.))
                    .overflow_y_scroll()
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(p.border())
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(
                        lines
                            .into_iter()
                            .map(|line| ui.mono(line, TEXT_MICRO).text_color(p.text2())),
                    )
                    .into_any_element(),
            )
        } else if !redactions.is_empty() {
            let lang = ui.l.lang();
            Some(
                div()
                    .id("secrets-banner-detail")
                    .max_h(px(BANNER_DETAIL_MAX_H))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(p.border())
                    .children(format_redaction_groups(redactions, lang).into_iter().map(
                        |(source, items)| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    ui.micro(source)
                                        .text_color(p.text())
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(ui.mono(items, TEXT_MICRO).text_color(p.text2()))
                        },
                    ))
                    .into_any_element(),
            )
        } else {
            let names = if masked_labels.is_empty() {
                ui.l.t("ui.inspect_none").to_string()
            } else {
                masked_labels.join(", ")
            };
            Some(
                div()
                    .id("secrets-banner-detail")
                    .max_h(px(BANNER_DETAIL_MAX_H))
                    .overflow_y_scroll()
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(p.border())
                    .child(ui.mono(names, TEXT_MICRO).text_color(p.text2()))
                    .into_any_element(),
            )
        }
    } else {
        None
    };
    let pad_x = if compact { 8. } else { 12. };
    let pad_y = if compact { 4. } else { 8. };
    let row_gap = if compact { 6. } else { 8. };
    let icon_size = if compact { TEXT_MICRO } else { TEXT_SMALL };
    let btn_id = if compact {
        "mini-inspect-secrets"
    } else {
        "inspect-secrets"
    };
    let summary_el = if compact {
        ui.micro(summary).text_color(p.text()).min_w_0().truncate()
    } else {
        ui.label(summary).text_color(p.text())
    };

    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .px(px(pad_x))
            .py(px(pad_y))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.warning())
            .bg(p.warning_tint())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(row_gap))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .gap(px(row_gap))
                            .child(
                                div()
                                    .text_size(px(icon_size))
                                    .text_color(p.warning())
                                    .child("⚠"),
                            )
                            .child(summary_el),
                    )
                    .child(
                        ui.btn_ghost(btn_id, ui.l.t("ui.inspect"), this.focus.get(btn_id, cx))
                            .flex_none()
                            .when(compact, |b| {
                                b.px(px(6.)).py(px(1.)).text_size(px(TEXT_MICRO))
                            })
                            .text_color(p.warning())
                            .on_activate(cx, move |this, _window, cx| {
                                if pre_send {
                                    this.inspect_pre_send_secrets = !this.inspect_pre_send_secrets;
                                } else {
                                    this.inspect = !this.inspect;
                                }
                                cx.notify();
                            }),
                    ),
            )
            .children(detail)
            .into_any_element(),
    )
}

pub fn fallback_log(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    fallback_log_inner(this, ui, s, false, cx)
}

/// Versão compacta do log de fallback para o Modo Mini (`380×320`).
pub fn fallback_log_compact(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    fallback_log_inner(this, ui, s, true, cx)
}

fn fallback_log_inner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    compact: bool,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let (failed, to) = s.result.as_ref()?.fell_back.as_ref()?;
    let p = ui.p;
    let gap = if compact { 2. } else { 6. };
    let pad_x = if compact { 8. } else { 12. };
    let pad_y = if compact { 4. } else { 8. };
    let title: SharedString = if compact {
        ui.l.f("ui.fallback_compact", &[("to", to)]).into()
    } else {
        ui.l.t("ui.fallback_log")
    };
    let hops_label: SharedString = if failed.len() == 1 {
        ui.l.t("ui.fallback_hop_one")
    } else {
        ui.l.f("ui.fallback_hops", &[("count", &failed.len().to_string())])
            .into()
    };

    let header = if compact {
        let first_pid = failed.first().map(|l| l.profile_id.clone());
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(
                ui.micro(title)
                    .text_color(p.warning())
                    .font_weight(FontWeight::SEMIBOLD)
                    .min_w_0()
                    .truncate(),
            )
            .when_some(first_pid, |d, pid| {
                d.child(
                    ui.btn_ghost(
                        "fallback-edit-compact",
                        ui.l.t("ui.edit"),
                        this.focus.get("fallback-edit-compact", cx),
                    )
                    .px(px(6.))
                    .py(px(1.))
                    .text_size(px(TEXT_MICRO))
                    .line_height(px(14.))
                    .flex_none()
                    .on_activate(cx, move |this, window, cx| {
                        this.open_profile_modal_in_workbench(
                            Some(&pid),
                            ModalFocusTarget::Default,
                            window,
                            cx,
                        )
                    }),
                )
            })
    } else {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                ui.micro(title)
                    .text_color(p.warning())
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(ui.mono(hops_label, TEXT_MICRO).text_color(p.text2()))
    };

    let card = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(gap))
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(header);

    let total = failed.len();
    let card = if compact {
        let detail = failed
            .iter()
            .map(|line| {
                if line.reason.is_empty() {
                    format!("{} → {}", line.from, line.next_target)
                } else {
                    format!("{} ({}) → {}", line.from, line.reason, line.next_target)
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        card.when(!detail.is_empty(), |d| {
            d.child(
                ui.mono(detail, TEXT_MICRO)
                    .text_color(p.text2())
                    .min_w_0()
                    .truncate(),
            )
        })
    } else {
        card.child(
            div()
                .id("fallback-log-detail")
                .max_h(px(BANNER_DETAIL_MAX_H))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.border())
                .bg(p.surface())
                .children(failed.iter().enumerate().map(|(i, line)| {
                    let profile_id = line.profile_id.clone();
                    let is_final = i + 1 == total;
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(4.))
                        .when(i > 0, |row| row.border_t_1().border_color(p.border()))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.))
                                .min_w_0()
                                .child(
                                    ui.mono(format!("{:02}", i + 1), TEXT_MICRO)
                                        .text_color(p.muted()),
                                )
                                .child(ui.mono(line.from.clone(), TEXT_MICRO).text_color(p.text()))
                                .when(!line.reason.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .px(px(5.))
                                            .py(px(1.))
                                            .rounded(px(RADIUS_SM))
                                            .border_1()
                                            .border_color(p.border())
                                            .bg(p.card())
                                            .child(
                                                ui.mono(format!("({})", line.reason), TEXT_MICRO)
                                                    .text_color(p.warning()),
                                            ),
                                    )
                                })
                                .child(ui.mono("→", TEXT_MICRO).text_color(p.muted()))
                                .child(
                                    ui.mono(line.next_target.clone(), TEXT_MICRO)
                                        .text_color(if is_final { p.primary() } else { p.text() }),
                                ),
                        )
                        .child(
                            ui.btn_ghost(
                                ("fallback-edit", i),
                                ui.l.t("ui.edit"),
                                this.focus.get(format!("fallback-edit:{i}"), cx),
                            )
                            .px(px(6.))
                            .py(px(2.))
                            .text_size(px(TEXT_MICRO))
                            .line_height(px(14.))
                            .flex_none()
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    this.open_profile_modal_in_workbench(
                                        Some(&profile_id),
                                        ModalFocusTarget::Default,
                                        window,
                                        cx,
                                    )
                                },
                            ),
                        )
                })),
        )
    };

    Some(card.into_any_element())
}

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
                .child("✦"),
        )
        .child(
            div().flex_1().min_w_0().child(
                gpui_component::input::Input::new(&this.inp.followup)
                    .appearance(false)
                    .bordered(false),
            ),
        )
        .child(refine_btn);
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .gap(px(6.))
        .child(result_card_body)
        .when(show_scroll_hint, |d| d.child(ui.scroll_hint()))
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
        .child("↓")
        .child(ui.l.t("ui.jump_to_latest"))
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

fn failure_retry_button(
    this: &PromptLens,
    ui: &Ui,
    primary: bool,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let focus = this.focus.get("retry", cx);
    let btn = if primary {
        ui.btn_primary("retry", ui.l.t("common.retry"), Some("Ctrl+R"), focus)
    } else {
        ui.btn_secondary("retry", ui.l.t("common.retry"), focus)
            .child(ui.kbd("Ctrl+R"))
    };
    btn.flex_none()
        .on_activate(cx, |this, window, cx| this.enhance(window, cx))
        .into_any_element()
}

fn failure_switch_model_button(
    this: &PromptLens,
    ui: &Ui,
    primary: bool,
    model_open: bool,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let label = format!("{} ▾", ui.l.t("ui.switch_model"));
    let focus = this.focus.get("switch-model", cx);
    let btn = if primary {
        ui.btn_primary("switch-model", label, Some("Ctrl+Shift+R"), focus)
    } else {
        ui.btn_secondary("switch-model", label, focus)
            .child(ui.kbd("Ctrl+Shift+R"))
            .when(model_open, |b| b.border_color(ui.p.primary()))
    };
    btn.flex_none()
        .on_activate_at(cx, |this, anchor, window, cx| {
            this.open_pop_at(Pop::Model, anchor, window, cx);
        })
        .into_any_element()
}

pub fn failure_view(
    this: &PromptLens,
    ui: &Ui,
    message: &str,
    primary_class: Option<ErrorClass>,
    failed_profile_id: Option<&str>,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let has_prev_result = this.st.read(cx).result.is_some();
    let mut lines = message.lines().map(str::trim).filter(|l| !l.is_empty());
    let primary = lines.next().unwrap_or(message).to_string();
    let attempts: Vec<String> = lines.map(str::to_string).collect();
    let full_error = message.to_string();
    let failed_pid = failed_profile_id.map(str::to_string);
    let dismiss_label = if has_prev_result {
        ui.l.t("ui.back_to_result")
    } else {
        ui.l.t("ui.dismiss_error")
    };
    let model_open = this.pop == Some(Pop::Model);

    let mut actions: Vec<AnyElement> = Vec::new();
    match primary_class {
        Some(ErrorClass::Auth) => {
            let pid = failed_pid.clone();
            actions.push(
                ui.btn_primary(
                    "edit-credentials",
                    ui.l.t("ui.edit_credentials"),
                    None,
                    this.focus.get("edit-credentials", cx),
                )
                .flex_none()
                .on_activate(cx, move |this, window, cx| {
                    this.open_profile_modal_in_workbench(
                        pid.as_deref(),
                        ModalFocusTarget::ApiKey,
                        window,
                        cx,
                    )
                })
                .into_any_element(),
            );
            actions.push(failure_retry_button(this, ui, false, cx));
            actions.push(failure_switch_model_button(this, ui, false, model_open, cx));
        }
        Some(ErrorClass::Timeout) => {
            actions.push(
                ui.btn_primary(
                    "increase-timeout",
                    ui.l.t("ui.increase_timeout"),
                    None,
                    this.focus.get("increase-timeout", cx),
                )
                .flex_none()
                .on_activate(cx, |this, window, cx| {
                    this.open_timeout_settings(window, cx)
                })
                .into_any_element(),
            );
            actions.push(failure_retry_button(this, ui, false, cx));
            actions.push(failure_switch_model_button(this, ui, false, model_open, cx));
        }
        Some(ErrorClass::RateLimited) => {
            actions.push(failure_switch_model_button(this, ui, true, model_open, cx));
            actions.push(failure_retry_button(this, ui, false, cx));
        }
        _ => {
            actions.push(failure_retry_button(this, ui, true, cx));
            actions.push(failure_switch_model_button(this, ui, false, model_open, cx));
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.danger())
        .bg(p.danger_tint())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(ui.label("⚠").text_color(p.danger()))
                        .child(
                            ui.title_md(ui.l.t("ui.failed_title"))
                                .text_color(p.danger()),
                        ),
                )
                .child(
                    ui.btn_secondary(
                        "copy-error",
                        format!("⧉ {}", ui.l.t("ui.copy_error")),
                        this.focus.get("copy-error", cx),
                    )
                    .flex_none()
                    .on_activate(cx, move |this, _window, cx| {
                        this.copy_error(full_error.clone(), cx)
                    }),
                ),
        )
        .child(ui.body_sm(primary).text_color(p.text()))
        .when(!attempts.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(p.border())
                    .bg(p.surface())
                    .overflow_hidden()
                    .children(attempts.into_iter().enumerate().map(|(i, line)| {
                        div()
                            .px(px(10.))
                            .py(px(6.))
                            .when(i > 0, |row| row.border_t_1().border_color(p.border()))
                            .child(ui.mono(line, TEXT_MICRO).text_color(p.text2()))
                    })),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .children(actions)
                .child(
                    ui.btn_secondary(
                        "dismiss-error",
                        dismiss_label,
                        this.focus.get("dismiss-error", cx),
                    )
                    .flex_none()
                    .on_activate(cx, |this, window, cx| this.dismiss_error(window, cx)),
                )
                .child(
                    ui.btn_ghost(
                        "configure-models",
                        ui.l.t("ui.configure_models"),
                        this.focus.get("configure-models", cx),
                    )
                    .ml_auto()
                    .flex_none()
                    .on_activate(cx, |this, window, cx| {
                        this.open_workbench_at(Tab::Models, window, cx)
                    }),
                ),
        )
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

fn setup_card_inner(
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

/// Entradas navegáveis do seletor de projetos (fixados, recentes), já filtradas pela busca.
pub fn project_entries(s: &AppState, filter: &str) -> Vec<Project> {
    let needle = filter.trim().to_lowercase();
    s.projects
        .iter()
        .filter(|p| {
            needle.is_empty()
                || p.name.to_lowercase().contains(&needle)
                || p.path.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub struct SkillEntry {
    pub title: String,
    pub desc: String,
    pub trigger: String,
    pub quick: Option<QuickSel>,
}

pub fn skill_entries(ui: &Ui, s: &AppState) -> Vec<SkillEntry> {
    let mut list = vec![
        SkillEntry {
            title: ui.l.t("ui.skill_fix").into(),
            desc: ui.l.t("ui.skill_fix_desc").into(),
            trigger: "/fix".into(),
            quick: Some(QuickSel::Style(Style::Bugfix)),
        },
        SkillEntry {
            title: ui.l.t("ui.skill_sdd").into(),
            desc: ui.l.t("ui.skill_sdd_desc").into(),
            trigger: "/sdd".into(),
            quick: Some(QuickSel::Structure("spec".into())),
        },
        SkillEntry {
            title: ui.l.t("ui.skill_refactor").into(),
            desc: ui.l.t("ui.skill_refactor_desc").into(),
            trigger: "/refactor".into(),
            quick: Some(QuickSel::Style(Style::Refactor)),
        },
        SkillEntry {
            title: ui.l.t("ui.skill_review").into(),
            desc: ui.l.t("ui.skill_review_desc").into(),
            trigger: "/review".into(),
            quick: Some(QuickSel::Style(Style::Review)),
        },
    ];
    for cap in s.capabilities.iter().take(8) {
        if list.iter().any(|e| e.trigger == cap.trigger) {
            continue;
        }
        list.push(SkillEntry {
            title: cap.name.clone(),
            desc: if cap.description.is_empty() {
                ui.l.t("ui.skill_project").into()
            } else {
                cap.description.clone()
            },
            trigger: cap.trigger.clone(),
            quick: None,
        });
    }
    list
}

/// Estilos disponíveis no seletor: oculta `Style::Custom` quando não há `custom_instructions` configuradas.
pub fn available_styles(s: &AppState) -> Vec<Style> {
    let has_custom = !s.settings.custom_instructions.trim().is_empty();
    Style::ALL
        .iter()
        .copied()
        .filter(|st| *st != Style::Custom || has_custom)
        .collect()
}

/// Itens dos menus simples: `(rótulo, selecionado)`.
pub fn menu_items(ui: &Ui, s: &AppState, pop: Pop) -> Vec<(String, bool)> {
    match pop {
        Pop::Style => available_styles(s)
            .into_iter()
            .map(|st| {
                (
                    ui.l.t(style_key(st)).to_string(),
                    s.settings.style == st.as_str(),
                )
            })
            .collect(),
        Pop::Output => vec![
            (
                ui.l.t("ui.output_auto").to_string(),
                s.settings.output_language == "auto",
            ),
            (
                ui.l.t("ui.output_en").to_string(),
                s.settings.output_language == "en",
            ),
            (
                ui.l.t("ui.output_pt").to_string(),
                s.settings.output_language == "pt",
            ),
        ],
        Pop::Structure => {
            let mut items = vec![(
                ui.l.t("ui.structure_none").to_string(),
                s.settings.structure_id.is_none(),
            )];
            for st in built_in_structures()
                .into_iter()
                .chain(s.structures.iter().cloned())
            {
                let label = structure_label(ui.l.lang(), &st.id, &st.label);
                items.push((
                    label,
                    s.settings.structure_id.as_deref() == Some(st.id.as_str()),
                ));
            }
            items
        }
        Pop::HistoryProject => {
            let mut items = vec![(
                ui.l.t("ui.all_projects").to_string(),
                s.history_project.is_none(),
            )];
            for key in &s.history_projects {
                items.push((
                    short_name(key),
                    s.history_project.as_deref() == Some(key.as_str()),
                ));
            }
            items
        }
        Pop::HistoryModel => {
            let mut items = vec![(
                ui.l.t("ui.all_models").to_string(),
                s.history_model.is_none(),
            )];
            for m in &s.history_models {
                items.push((m.clone(), s.history_model.as_deref() == Some(m.as_str())));
            }
            items
        }
        Pop::HistoryStyle => {
            let mut items = vec![(
                ui.l.t("ui.all_styles").to_string(),
                s.history_style.is_none(),
            )];
            for style in &s.history_styles {
                items.push((
                    style.clone(),
                    s.history_style.as_deref() == Some(style.as_str()),
                ));
            }
            items
        }
        Pop::AbModelA | Pop::AbModelB => {
            let (eff_a, eff_b) = s.effective_ab_models();
            let active_id = if pop == Pop::AbModelA { eff_a } else { eff_b };
            s.profiles
                .iter()
                .map(|profile| {
                    let model = promptlens_core::presets::effective_model(profile);
                    let name = profile.label.split(" (").next().unwrap_or(&profile.label);
                    let display = if model.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} · {model}")
                    };
                    (display, active_id.as_deref() == Some(profile.id.as_str()))
                })
                .collect()
        }
        Pop::CompareBase => crate::views::improve::comparison::compare_base_choices(ui, s)
            .into_iter()
            .map(|c| (c.menu_label, c.base == s.compare_base))
            .collect(),
        Pop::EvalStructureA | Pop::EvalStructureB => {
            let (eff_a, eff_b) = s.effective_eval_structures();
            let active_id = if pop == Pop::EvalStructureA {
                eff_a.map(|x| x.id)
            } else {
                eff_b.map(|x| x.id)
            };
            s.all_structures()
                .into_iter()
                .map(|st| {
                    let label = structure_label(ui.l.lang(), &st.id, &st.label);
                    (label, active_id.as_deref() == Some(st.id.as_str()))
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

fn matching_styles(ui: &Ui, s: &AppState, query: &str) -> Vec<Style> {
    let q = query.to_lowercase();
    available_styles(s)
        .into_iter()
        .filter(|st| ui.l.t(style_key(*st)).to_lowercase().contains(&q) || st.as_str().contains(&q))
        .collect()
}

/// Entradas navegáveis do seletor `+ Fixar arquivo`: padrão digitado (se houver) + arquivos filtrados.
pub fn pin_file_entries(s: &AppState, query: &str) -> Vec<String> {
    let trimmed = query.trim().replace('\\', "/");
    let needle = trimmed.to_lowercase();
    let mut out = Vec::new();
    let files: Vec<&String> = s
        .project_files
        .iter()
        .filter(|f| needle.is_empty() || f.to_lowercase().contains(&needle))
        .take(50)
        .collect();
    if !trimmed.is_empty() && !files.iter().any(|f| f.as_str() == trimmed) {
        out.push(trimmed);
    }
    out.extend(files.into_iter().cloned());
    out
}

pub fn pop_len(this: &PromptLens, pop: Pop, cx: &Context<PromptLens>) -> usize {
    let s = this.st.read(cx);
    let ui = Ui {
        p: &crate::theme::DARK,
        fonts: this.fonts.clone(),
        l: s.l(),
    };
    match pop {
        Pop::Projects => {
            project_entries(s, this.inp.project_filter.read(cx).value().as_ref()).len() + 2
        }
        Pop::PinFile => {
            pin_file_entries(s, this.inp.pin_file_query.read(cx).value().as_ref()).len()
        }
        Pop::QuickPrompts => {
            let query = this.inp.quick_search.read(cx).value();
            s.quick_search_index
                .search(
                    &s.quick_lib,
                    s.project_key().as_deref(),
                    this.quick_pop_scope,
                    query.as_ref(),
                )
                .len()
        }
        Pop::Level => 5,
        Pop::Skills => skill_entries(&ui, s).len(),
        Pop::Cli => s.clis.len() + 1,
        Pop::Model => s.profiles.len() + 1,
        Pop::Style => matching_styles(&ui, s, &this.style_query).len(),
        other => menu_items(&ui, s, other).len(),
    }
}

pub fn pop_apply(
    this: &mut PromptLens,
    pop: Pop,
    index: usize,
    window: &mut gpui::Window,
    cx: &mut Context<PromptLens>,
) {
    pop_apply_with_shift(this, pop, index, false, window, cx);
}

pub fn pop_apply_with_shift(
    this: &mut PromptLens,
    pop: Pop,
    index: usize,
    shift: bool,
    window: &mut gpui::Window,
    cx: &mut Context<PromptLens>,
) {
    let (items_ui, prompt) = {
        let s = this.st.read(cx);
        (
            Ui {
                p: &crate::theme::DARK,
                fonts: this.fonts.clone(),
                l: s.l(),
            },
            this.composer_text(cx),
        )
    };
    match pop {
        Pop::Projects => {
            let (entries, filter) = {
                let s = this.st.read(cx);
                let filter = this.inp.project_filter.read(cx).value().to_string();
                (project_entries(s, &filter), filter)
            };
            let _ = filter;
            if index < entries.len() {
                let project = entries[index].clone();
                this.st
                    .update(cx, |s, cx| s.select_project(Some(project), prompt, cx));
            } else if index == entries.len() {
                this.st
                    .update(cx, |s, cx| s.select_project(None, prompt, cx));
            } else {
                this.pick_folder(window, cx);
                return;
            }
        }
        Pop::QuickPrompts => {
            let id = {
                let s = this.st.read(cx);
                let query = this.inp.quick_search.read(cx).value();
                s.quick_search_index
                    .search(
                        &s.quick_lib,
                        s.project_key().as_deref(),
                        this.quick_pop_scope,
                        query.as_ref(),
                    )
                    .get(index)
                    .map(|m| m.prompt.id.clone())
            };
            if let Some(id) = id {
                this.pop_sel = index;
                this.run_quick(&id, shift, window, cx);
                // Se armou a trava de 2 cliques, mantém o popover aberto para o 2º disparo.
                if this.is_armed(&format!("quick:{id}")) {
                    return;
                }
                // Se abriu o formulário dinâmico (`PendingForm`), `run_quick` já fechou o
                // popover e focou o primeiro campo; não roubar o foco dele.
                if this.quick_form.is_some() {
                    return;
                }
                this.pop = None;
                this.pop_anchor = None;
                this.reconcile_mini_collapse(window, cx);
                cx.notify();
            }
            return;
        }
        Pop::Level => {
            if let Some(level) = LEVELS.get(index).copied() {
                this.st.update(cx, |s, cx| s.set_level(level, prompt, cx));
            }
        }
        Pop::Skills => {
            let entry = {
                let s = this.st.read(cx);
                skill_entries(&items_ui, s).into_iter().nth(index)
            };
            if let Some(entry) = entry {
                match entry.quick {
                    Some(quick) => this.st.update(cx, |s, cx| s.set_quick(quick, cx)),
                    None => {
                        let text = format!("{} {}", entry.trigger, prompt.trim_start());
                        this.close_pop(window, cx);
                        this.set_composer(&text, window, cx);
                        return;
                    }
                }
            }
        }
        Pop::Cli => {
            // Trava de 2 cliques: o 1º arma a linha (vermelha), o 2º dispara.
            if !this.confirm_click(&format!("cli:{index}"), cx) {
                this.pop_sel = index;
                return;
            }
            let kind = this.st.read(cx).clis.get(index).map(|c| c.kind);
            this.launch_cli(kind, cx);
            this.close_pop(window, cx);
            return;
        }
        Pop::Model => {
            let profile_id = this.st.read(cx).profiles.get(index).map(|p| p.id.clone());
            if let Some(pid) = profile_id {
                this.st.update(cx, |s, cx| {
                    s.set_active_profile_override(Some(pid.clone()), cx)
                });
                if shift {
                    this.enhance_with_profile(pid, cx);
                }
                this.close_pop(window, cx);
            } else {
                this.close_pop(window, cx);
                this.open_workbench_at(Tab::Models, window, cx);
            }
            return;
        }
        Pop::AbModelA | Pop::AbModelB => {
            let slot = if pop == Pop::AbModelA {
                crate::state::AbSlotId::A
            } else {
                crate::state::AbSlotId::B
            };
            if let Some(pid) = this.st.read(cx).profiles.get(index).map(|p| p.id.clone()) {
                this.st.update(cx, |s, cx| s.set_ab_model(slot, pid, cx));
            }
            this.close_pop(window, cx);
            return;
        }
        Pop::CompareBase => {
            let chosen = {
                let s = this.st.read(cx);
                crate::views::improve::comparison::compare_base_choices(&items_ui, s)
                    .get(index)
                    .map(|c| c.base.clone())
            };
            if let Some(base) = chosen {
                this.st.update(cx, |s, cx| {
                    s.compare_base = base;
                    cx.notify();
                });
            }
            this.close_pop(window, cx);
            return;
        }
        Pop::EvalStructureA | Pop::EvalStructureB => {
            let chosen = {
                let s = this.st.read(cx);
                s.all_structures().get(index).map(|st| st.id.clone())
            };
            if let Some(id) = chosen {
                this.st.update(cx, |s, cx| {
                    if pop == Pop::EvalStructureA {
                        s.eval_struct_a = Some(id);
                    } else {
                        s.eval_struct_b = Some(id);
                    }
                    s.eval_report = None;
                    cx.notify();
                });
            }
            this.close_pop(window, cx);
            return;
        }
        Pop::Style => {
            let style = {
                let s = this.st.read(cx);
                matching_styles(&items_ui, s, &this.style_query)
                    .get(index)
                    .copied()
            };
            if let Some(style) = style {
                this.st.update(cx, |s, cx| s.set_style(style, cx));
            }
        }
        Pop::Output => {
            let code = ["auto", "en", "pt"].get(index).copied().unwrap_or("auto");
            this.st.update(cx, |s, cx| s.set_output_language(code, cx));
        }
        Pop::Structure => {
            let id = {
                let s = this.st.read(cx);
                let all: Vec<String> = built_in_structures()
                    .into_iter()
                    .chain(s.structures.iter().cloned())
                    .map(|x| x.id)
                    .collect();
                if index == 0 {
                    None
                } else {
                    all.get(index - 1).cloned()
                }
            };
            this.st.update(cx, |s, cx| s.set_default_structure(id, cx));
        }
        Pop::HistoryProject => {
            let key = if index == 0 {
                None
            } else {
                this.st.read(cx).history_projects.get(index - 1).cloned()
            };
            this.st.update(cx, |s, cx| {
                s.history_project = key;
                s.search_history(cx);
            });
        }
        Pop::HistoryModel => {
            let model = if index == 0 {
                None
            } else {
                this.st.read(cx).history_models.get(index - 1).cloned()
            };
            this.st.update(cx, |s, cx| {
                s.history_model = model;
                s.search_history(cx);
            });
        }
        Pop::HistoryStyle => {
            let style = if index == 0 {
                None
            } else {
                this.st.read(cx).history_styles.get(index - 1).cloned()
            };
            this.st.update(cx, |s, cx| {
                s.history_style = style;
                s.search_history(cx);
            });
        }
        Pop::PinFile => {
            let entry = {
                let s = this.st.read(cx);
                let q = this.inp.pin_file_query.read(cx).value().to_string();
                pin_file_entries(s, &q).get(index).cloned()
            };
            if let Some(pat) = entry {
                this.st
                    .update(cx, |s, cx| s.pin_context_pattern(pat, prompt, cx));
            }
        }
    }
    this.close_pop(window, cx);
}

fn popover_header(
    ui: &Ui,
    title: impl Into<SharedString>,
    right: Option<AnyElement>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .px(px(12.))
        .py(px(8.))
        .border_b_1()
        .border_color(ui.p.border())
        .child(ui.label(title).text_color(ui.p.text()))
        .children(right)
}

pub fn projects_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    window: &Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let filter = this.inp.project_filter.read(cx).value().to_string();
    let filter_focused = this
        .inp
        .project_filter
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let entries = project_entries(s, &filter);
    let pinned: Vec<(usize, &Project)> = entries
        .iter()
        .enumerate()
        .filter(|(_, p)| p.pinned)
        .collect();
    let recent: Vec<(usize, &Project)> = entries
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.pinned)
        .collect();
    let row = |i: usize, project: &Project, pinned_section: bool| {
        let project_c = project.clone();
        let pin_target = project.clone();
        let active = this.pop_sel == i;
        let current = s.project.as_ref().is_some_and(|c| c.key == project.key);
        ui.menu_row(
            ("proj", i),
            active,
            this.focus.get(format!("pop-proj:{}", project.key), cx),
        )
        .justify_between()
        .when(active, |d| d.border_l_2().border_color(p.primary()))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    ui.label(project.name.clone())
                        .text_color(if current { p.primary() } else { p.text() })
                        .truncate(),
                )
                .child(
                    ui.mono(project.path.clone(), TEXT_MICRO)
                        .text_color(p.muted())
                        .truncate(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when(active, |d| d.child(ui.micro("↵").text_color(p.primary())))
                .child(if pinned_section {
                    ui.micro(ui.l.t("context.unpin")).into_any_element()
                } else {
                    ui.micro(crate::state::ago(ui.l.lang(), project.last_used_ms))
                        .into_any_element()
                })
                .child(
                    ui.icon_btn(
                        ("pin", i),
                        "★",
                        if pinned_section {
                            ui.l.t("ui.unpin_project")
                        } else {
                            ui.l.t("ui.pin_project")
                        },
                        true,
                        this.focus.get(format!("pop-pin:{}", project.key), cx),
                    )
                    .text_color(if pinned_section {
                        p.primary()
                    } else {
                        p.muted()
                    })
                    .on_activate(cx, move |this, _window, cx| {
                        let project = pin_target.clone();
                        cx.stop_propagation();
                        this.st.update(cx, |s, cx| s.toggle_pin(&project, cx));
                    }),
                ),
        )
        .on_activate(cx, move |this, window, cx| {
            let prompt = this.composer_text(cx);
            let project = project_c.clone();
            this.st
                .update(cx, |s, cx| s.select_project(Some(project), prompt, cx));
            this.close_pop(window, cx);
        })
    };
    let none_index = entries.len();
    let panel = ui
        .popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("context.project"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div().flex_none().px(px(10.)).py(px(8.)).child(
                ui.field_frame()
                    .when(filter_focused, |d| {
                        d.border_color(p.primary()).shadow(focus_ring(p))
                    })
                    .child(
                        gpui_component::input::Input::new(&this.inp.project_filter)
                            .appearance(false)
                            .bordered(false),
                    ),
            ),
        )
        .child(
            div()
                .id("projects-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(6.))
                .pb(px(6.))
                .flex()
                .flex_col()
                .when(!pinned.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(4.))
                            .child(ui.micro(ui.l.t("ui.pinned")).text_color(p.muted())),
                    )
                    .children(pinned.iter().map(|(i, pr)| row(*i, pr, true)))
                })
                .when(!recent.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(4.))
                            .child(ui.micro(ui.l.t("ui.recent")).text_color(p.muted())),
                    )
                    .children(recent.iter().map(|(i, pr)| row(*i, pr, false)))
                })
                .when(show_projects_empty(&filter, entries.is_empty()), |d| {
                    d.child(
                        div().px(px(10.)).py(px(10.)).child(
                            ui.micro(ui.l.f("ui.projects_empty", &[("query", filter.trim())]))
                                .text_color(p.muted()),
                        ),
                    )
                })
                .child(
                    ui.menu_row(
                        "proj-none",
                        this.pop_sel == none_index,
                        this.focus.get("pop-proj-none", cx),
                    )
                    .when(this.pop_sel == none_index, |d| {
                        d.border_l_2().border_color(p.primary())
                    })
                    .flex_col()
                    .items_start()
                    .gap(px(0.))
                    .child(ui.label(ui.l.t("context.no_project")).text_color(p.text()))
                    .child(ui.micro(ui.l.t("ui.no_project_desc")).text_color(p.muted()))
                    .on_activate(cx, |this, window, cx| {
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.select_project(None, prompt, cx));
                        this.close_pop(window, cx);
                    }),
                ),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .p(px(6.))
                .child(
                    ui.menu_row(
                        "proj-add",
                        this.pop_sel == none_index + 1,
                        this.focus.get("pop-proj-add", cx),
                    )
                    .when(this.pop_sel == none_index + 1, |d| {
                        d.border_l_2().border_color(p.primary())
                    })
                    .justify_between()
                    .child(ui.label(ui.l.t("ui.add_folder")).text_color(p.text()))
                    .child(ui.kbd("Ctrl+O"))
                    .on_activate(cx, |this, window, cx| this.pick_folder(window, cx)),
                ),
        );
    panel.into_any_element()
}

pub(crate) fn quick_preview_line(text: &str, max: usize) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default()
        .trim();
    let mut out: String = line.chars().take(max).collect();
    if line.chars().count() > max {
        out.push('…');
    }
    out
}

pub fn quick_prompts_popover(
    this: &PromptLens,
    ui: &Ui,
    matches: &[QuickPromptMatch<'_>],
    width: f32,
    max_height: f32,
    window: &Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let compact = width < 400.0;
    let search_focused = this
        .inp
        .quick_search
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let query = this.inp.quick_search.read(cx).value();
    let match_count = matches.len();
    let filtering = !query.trim().is_empty() || this.quick_pop_scope != QuickScopeFilter::All;

    let scopes = [
        (QuickScopeFilter::All, "ui.quick_scope_all", "qp-scope-all"),
        (
            QuickScopeFilter::Project,
            "ui.quick_scope_badge_project",
            "qp-scope-project",
        ),
        (
            QuickScopeFilter::Global,
            "ui.quick_scope_global",
            "qp-scope-global",
        ),
    ];

    let rows: Vec<AnyElement> = matches
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let active = this.pop_sel == i;
            let armed = this.is_armed(&format!("quick:{}", m.prompt.id));
            let preview = if armed {
                ui.l.t("ui.quick_confirm_armed").to_string()
            } else {
                quick_preview_line(&m.prompt.text, if compact { 44 } else { 72 })
            };
            let is_project = !m.prompt.scope.is_global();
            let scope_badge = if is_project {
                ui.l.t("ui.quick_scope_badge_project")
            } else {
                ui.l.t("ui.quick_scope_global")
            };
            let delivery_badge = match m.prompt.delivery_mode {
                DeliveryMode::Send => ui.l.t("ui.quick_badge_send"),
                DeliveryMode::Insert => ui.l.t("ui.quick_badge_insert"),
            };
            let mut badges = div().flex().flex_none().items_center().gap(px(4.));
            if let Some(folder) = m.folder_name
                && !compact
            {
                badges = badges.child(ui.status_badge(p.text2(), p.hover(), folder.to_string()));
            }
            if !compact || is_project {
                badges = badges.child(ui.status_badge(
                    if is_project { p.primary() } else { p.text2() },
                    if is_project {
                        p.primary_tint()
                    } else {
                        p.hover()
                    },
                    scope_badge,
                ));
            }
            if let Some(slot) = m.prompt.pin_slot {
                badges = badges.child(ui.status_badge(
                    p.primary(),
                    p.primary_tint(),
                    ui.l.f("ui.quick_slot_badge", &[("n", &slot.to_string())]),
                ));
            }
            if m.prompt.confirm_2_clicks {
                badges = badges.child(ui.status_badge(
                    p.danger(),
                    p.danger_tint(),
                    ui.l.t("ui.quick_confirm_2_badge"),
                ));
            }
            if !compact {
                badges = badges.child(ui.status_badge(
                    if m.prompt.delivery_mode == DeliveryMode::Send {
                        p.warning()
                    } else {
                        p.text2()
                    },
                    if m.prompt.delivery_mode == DeliveryMode::Send {
                        p.warning_tint()
                    } else {
                        p.hover()
                    },
                    delivery_badge,
                ));
            }
            if active {
                badges = badges.child(ui.kbd("↵"));
            }

            ui.menu_row(
                ("quick-pop", i),
                active,
                this.focus.get(format!("pop-quick:{}", m.prompt.id), cx),
            )
            .justify_between()
            .gap(px(8.))
            .when(active && !armed, |d| {
                d.border_l_2().border_color(p.primary())
            })
            .when(armed, |d| {
                d.bg(p.danger_tint()).border_l_2().border_color(p.danger())
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .when_some(m.prompt.trigger.as_ref(), |d, trig| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(5.))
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
                                        .line_height(px(14.))
                                        .text_color(if armed { p.danger() } else { p.primary() })
                                        .child(trig.clone()),
                                )
                            })
                            .child(
                                ui.label(m.prompt.title.clone())
                                    .min_w_0()
                                    .text_color(if armed { p.danger() } else { p.text() })
                                    .truncate(),
                            ),
                    )
                    .child(
                        ui.micro(preview)
                            .text_color(if armed { p.danger() } else { p.muted() })
                            .truncate(),
                    ),
            )
            .child(badges)
            .on_activate_shift(cx, move |this, shift, window, cx| {
                pop_apply_with_shift(this, Pop::QuickPrompts, i, shift, window, cx);
            })
            .into_any_element()
        })
        .collect();

    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.quick_title"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div()
                .flex_none()
                .px(px(10.))
                .py(px(8.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .border_b_1()
                .border_color(p.border())
                .child(
                    ui.field_frame()
                        .when(search_focused, |d| {
                            d.border_color(p.primary()).shadow(focus_ring(p))
                        })
                        .child(
                            gpui_component::input::Input::new(&this.inp.quick_search)
                                .appearance(false)
                                .bordered(false),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .children(scopes.into_iter().map(|(scope, label_key, id)| {
                            let selected = this.quick_pop_scope == scope;
                            ui.pill(id, ui.l.t(label_key), selected, this.focus.get(id, cx))
                                .px(px(9.))
                                .py(px(2.))
                                .on_activate(cx, move |this, window, cx| {
                                    this.quick_pop_scope = scope;
                                    this.pop_sel = 0;
                                    this.inp
                                        .quick_search
                                        .update(cx, |input, cx| input.focus(window, cx));
                                    cx.notify();
                                })
                        })),
                ),
        )
        .child(
            div()
                .id("quick-pop-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .when(rows.is_empty(), |d| {
                    d.child(
                        div().px(px(10.)).py(px(14.)).child(
                            ui.body_sm(if filtering {
                                ui.l.t("ui.quick_search_empty")
                            } else {
                                ui.l.t("ui.quick_empty")
                            })
                            .text_color(p.muted()),
                        ),
                    )
                })
                .children(rows),
        )
        .child(
            div()
                .flex_none()
                .px(px(12.))
                .py(px(7.))
                .border_t_1()
                .border_color(p.border())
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
                        .gap(px(10.))
                        .child(shortcut_hint(ui, "↑↓", ui.l.t("ui.tab_navigate")))
                        .child(shortcut_hint(ui, "Enter", ui.l.t("ui.quick_run")))
                        .child(shortcut_hint(ui, "Shift+Enter", ui.l.t("ui.quick_append"))),
                )
                .child(
                    ui.micro(ui.l.f("ui.quick_matches_count", &[("n", &match_count.to_string())]))
                        .text_color(p.muted()),
                ),
        )
        .into_any_element()
}

pub fn format_ctx_budget(l: L, used_chars: usize, budget_chars: usize) -> String {
    i18n::format_context_budget(l.lang(), used_chars, budget_chars, false)
}

pub fn format_ctx_budget_chars(l: L, used_chars: usize, budget_chars: usize) -> String {
    i18n::format_context_budget(l.lang(), used_chars, budget_chars, true)
}

pub fn level_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let budget_text = format_ctx_budget(ui.l, s.context_chars(), s.level.budget());
    let checklist: [(&str, Level); 7] = [
        ("ui.ctx_basic", Level::Basic),
        ("ui.ctx_item_rules", Level::PROJECT_FILES),
        ("ui.ctx_item_tree", Level::PROJECT_FILES),
        ("ui.ctx_item_git", Level::GIT_CHANGES),
        ("ui.ctx_item_diff", Level::GIT_CHANGES),
        ("ui.ctx_item_files", Level::GIT_CHANGES),
        ("ui.ctx_item_max", Level::Max),
    ];
    let panel =
        ui.popover_surface()
            .w(px(width))
            .max_h(px(max_height))
            .flex()
            .flex_col()
            .child(popover_header(
                ui,
                ui.l.t("ui.ctx_depth"),
                Some(
                    ui.mono(budget_text, TEXT_MICRO)
                        .text_color(p.text2())
                        .into_any_element(),
                ),
            ))
            .child(
                div()
                    .id("level-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(div().flex().flex_col().p(px(6.)).children(
                        LEVELS.iter().enumerate().map(|(i, level)| {
                            let active = s.level == *level;
                            ui.menu_row(
                                ("level", i),
                                this.pop_sel == i,
                                this.focus.get(format!("pop-level:{i}"), cx),
                            )
                            .child(
                                div().min_w(px(30.)).child(
                                    ui.mono(format!("{}/5", i + 1), TEXT_MICRO)
                                        .text_color(if active { p.primary() } else { p.muted() }),
                                ),
                            )
                            .child(
                                ui.label(ui.l.t(level_label_key(*level)))
                                    .text_color(if active { p.primary() } else { p.text() }),
                            )
                            .when(active, |d| {
                                d.child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .justify_end()
                                        .text_color(p.primary())
                                        .child("✓"),
                                )
                            })
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    let prompt = this.composer_text(cx);
                                    this.st
                                        .update(cx, |s, cx| s.set_level(LEVELS[i], prompt, cx));
                                    this.close_pop(window, cx);
                                },
                            )
                        }),
                    ))
                    .child(
                        div()
                            .border_t_1()
                            .border_color(p.border())
                            .px(px(14.))
                            .py(px(10.))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .children(checklist.iter().map(|(key, min)| {
                                let on = s.level.at_least(*min) && s.level != Level::Off;
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(ui.checkbox_mark(on))
                                    .child(ui.body_sm(ui.l.t(key)).text_color(if on {
                                        p.text()
                                    } else {
                                        p.muted()
                                    }))
                            })),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(p.border())
                    .px(px(14.))
                    .py(px(8.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(ui.micro(ui.l.t("ui.ctx_select_hint")))
                    .child(
                        ui.micro(if s.prefs.mask_secrets {
                            ui.l.t("ui.secret_filter_on")
                        } else {
                            ui.l.t("ui.secret_filter_off")
                        })
                        .text_color(if s.prefs.mask_secrets {
                            p.success()
                        } else {
                            p.warning()
                        }),
                    ),
            );
    panel.into_any_element()
}

pub fn skills_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let entries = skill_entries(ui, s);
    let count = entries.len().to_string();
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.skills"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div()
                .id("skills-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .children(entries.into_iter().enumerate().map(|(i, e)| {
                    let selected =
                        s.quick == e.quick.clone().unwrap_or(QuickSel::Auto) && e.quick.is_some();
                    ui.menu_row(
                        ("skill", i),
                        this.pop_sel == i,
                        this.focus.get(format!("pop-skill:{i}"), cx),
                    )
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                ui.label(e.title)
                                    .text_color(if selected { p.primary() } else { p.text() })
                                    .truncate(),
                            )
                            .child(ui.micro(e.desc).text_color(p.muted()).truncate()),
                    )
                    .child(
                        ui.mono(e.trigger, TEXT_MICRO)
                            .text_color(p.text2())
                            .flex_none(),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Skills, i, window, cx)
                    })
                })),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .px(px(14.))
                .py(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .child(ui.micro(ui.l.t("ui.nav_hint")))
                .child(ui.micro(ui.l.f("ui.skills_count", &[("count", &count)]))),
        )
        .into_any_element()
}

pub fn cli_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let n = s.clis.len();
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.send_to_agent"),
            Some(ui.micro(s.project_name()).into_any_element()),
        ))
        .child(
            div()
                .id("cli-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .children(s.clis.iter().enumerate().map(|(i, cli)| {
                    let name = match cli.kind {
                        promptlens_core::cli_runner::CliKind::ClaudeCode => "Claude Code CLI",
                        promptlens_core::cli_runner::CliKind::Codex => "Codex CLI",
                        promptlens_core::cli_runner::CliKind::AgyCli => "Agy CLI",
                        promptlens_core::cli_runner::CliKind::CustomCli => "CLI",
                    };
                    let armed = this.is_armed(&format!("cli:{i}"));
                    ui.menu_row(
                        ("cli", i),
                        this.pop_sel == i,
                        this.focus.get(format!("pop-cli:{i}"), cx),
                    )
                    .justify_between()
                    .when(armed, |d| {
                        d.bg(p.danger_tint()).border_1().border_color(p.danger())
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                ui.label(name)
                                    .text_color(if armed { p.danger() } else { p.text() })
                                    .truncate(),
                            )
                            .child(
                                ui.mono(
                                    if armed {
                                        ui.l.t("ui.confirm_launch").to_string()
                                    } else {
                                        cli.binary.clone()
                                    },
                                    TEXT_MICRO,
                                )
                                .text_color(if armed { p.danger() } else { p.muted() })
                                .truncate(),
                            ),
                    )
                    .child(ui.kbd((i + 1).to_string()).flex_none())
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Cli, i, window, cx)
                    })
                })),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .p(px(6.))
                .child(
                    ui.menu_row(
                        "cli-wt",
                        this.pop_sel == n,
                        this.focus.get("pop-cli-wt", cx),
                    )
                    .justify_between()
                    .when(this.is_armed(&format!("cli:{n}")), |d| {
                        d.bg(p.danger_tint()).border_1().border_color(p.danger())
                    })
                    .child(
                        ui.label(if this.is_armed(&format!("cli:{n}")) {
                            ui.l.t("ui.confirm_launch")
                        } else {
                            ui.l.t("ui.open_wt")
                        })
                        .text_color(
                            if this.is_armed(&format!("cli:{n}")) {
                                p.danger()
                            } else {
                                p.text()
                            },
                        ),
                    )
                    .child(ui.kbd("Ctrl+T"))
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Cli, n, window, cx)
                    }),
                ),
        )
        .child(
            div()
                .flex_none()
                .px(px(14.))
                .pb(px(8.))
                .child(ui.micro(ui.l.t("ui.paste_hint")).text_color(p.muted())),
        )
        .into_any_element()
}

pub fn menu_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    pop: Pop,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let items = if pop == Pop::Style {
        matching_styles(ui, s, &this.style_query)
            .into_iter()
            .map(|st| {
                (
                    ui.l.t(style_key(st)).to_string(),
                    s.settings.style == st.as_str(),
                )
            })
            .collect()
    } else {
        menu_items(ui, s, pop)
    };
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .when(pop == Pop::Style, |d| {
            d.child(
                div().flex_none().p(px(8.)).child(
                    ui.micro(format!(
                        "{}   {}▏   Ctrl+Shift+S",
                        ui.l.t("ui.search_style"),
                        this.style_query
                    ))
                    .text_color(p.primary()),
                ),
            )
        })
        .child(
            div()
                .id("menu-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .when(pop == Pop::Style && items.is_empty(), |d| {
                    d.child(
                        div().px(px(10.)).py(px(10.)).child(
                            ui.micro(ui.l.f("ui.style_empty", &[("query", &this.style_query)]))
                                .text_color(p.muted()),
                        ),
                    )
                })
                .children(items.into_iter().enumerate().map(|(i, (label, selected))| {
                    ui.menu_row(
                        ("menu", i),
                        this.pop_sel == i,
                        this.focus.get(format!("pop-menu:{i}"), cx),
                    )
                    .justify_between()
                    .child(ui.label(label.clone()).text_color(
                        if pop == Pop::Style && label == ui.l.t("style.custom") {
                            p.warning()
                        } else if selected {
                            p.primary()
                        } else {
                            p.text()
                        },
                    ))
                    .when(selected, |d| {
                        d.child(div().text_color(p.primary()).child("✓"))
                    })
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, pop, i, window, cx)
                    })
                })),
        )
        .into_any_element()
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PopoverFocusItem {
    ProjectFilter,
    PinFileQuery,
    QuickSearch,
    Key(String),
}

#[derive(Default)]
struct PopoverFocusQueries<'a> {
    project_filter: &'a str,
    pin_file_query: &'a str,
    quick_matches: &'a [QuickPromptMatch<'a>],
    style_query: &'a str,
}

fn show_projects_empty(filter: &str, entries_empty: bool) -> bool {
    !filter.trim().is_empty() && entries_empty
}

fn popover_focus_items(
    pop: Pop,
    ui: &Ui,
    s: &AppState,
    queries: PopoverFocusQueries<'_>,
) -> Vec<PopoverFocusItem> {
    match pop {
        Pop::Projects => {
            let entries = project_entries(s, queries.project_filter);
            let mut items = Vec::with_capacity(entries.len() * 2 + 3);
            items.push(PopoverFocusItem::ProjectFilter);
            for pr in entries
                .iter()
                .filter(|p| p.pinned)
                .chain(entries.iter().filter(|p| !p.pinned))
            {
                items.push(PopoverFocusItem::Key(format!("pop-proj:{}", pr.key)));
                items.push(PopoverFocusItem::Key(format!("pop-pin:{}", pr.key)));
            }
            items.push(PopoverFocusItem::Key("pop-proj-none".into()));
            items.push(PopoverFocusItem::Key("pop-proj-add".into()));
            items
        }
        Pop::PinFile => {
            let pinned_count = s.active_project_filters().always_include.len();
            let entry_count = pin_file_entries(s, queries.pin_file_query).len();
            let mut items = Vec::with_capacity(1 + pinned_count + entry_count);
            items.push(PopoverFocusItem::PinFileQuery);
            for i in 0..pinned_count {
                items.push(PopoverFocusItem::Key(format!("pop-unpin:{i}")));
            }
            for i in 0..entry_count {
                items.push(PopoverFocusItem::Key(format!("pop-pin-file:{i}")));
            }
            items
        }
        Pop::QuickPrompts => {
            let mut items = Vec::with_capacity(queries.quick_matches.len() + 4);
            items.push(PopoverFocusItem::QuickSearch);
            items.push(PopoverFocusItem::Key("qp-scope-all".into()));
            items.push(PopoverFocusItem::Key("qp-scope-project".into()));
            items.push(PopoverFocusItem::Key("qp-scope-global".into()));
            for m in queries.quick_matches {
                items.push(PopoverFocusItem::Key(format!("pop-quick:{}", m.prompt.id)));
            }
            items
        }
        Pop::Level => (0..LEVELS.len())
            .map(|i| PopoverFocusItem::Key(format!("pop-level:{i}")))
            .collect(),
        Pop::Skills => (0..skill_entries(ui, s).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-skill:{i}")))
            .collect(),
        Pop::Cli => (0..s.clis.len())
            .map(|i| PopoverFocusItem::Key(format!("pop-cli:{i}")))
            .chain(std::iter::once(PopoverFocusItem::Key("pop-cli-wt".into())))
            .collect(),
        Pop::Model => s
            .profiles
            .iter()
            .map(|profile| PopoverFocusItem::Key(format!("pop-model:{}", profile.id)))
            .chain(std::iter::once(PopoverFocusItem::Key(
                "pop-model-configure".into(),
            )))
            .collect(),
        Pop::Style => (0..matching_styles(ui, s, queries.style_query).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-menu:{i}")))
            .collect(),
        other => (0..menu_items(ui, s, other).len())
            .map(|i| PopoverFocusItem::Key(format!("pop-menu:{i}")))
            .collect(),
    }
}

pub fn pin_file_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    window: &Window,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let query = this.inp.pin_file_query.read(cx).value().to_string();
    let query_focused = this
        .inp
        .pin_file_query
        .read(cx)
        .focus_handle(cx)
        .is_focused(window);
    let trimmed = query.trim().replace('\\', "/");
    let entries = pin_file_entries(s, &query);
    let pinned_patterns = s.active_project_filters().always_include;
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.pin_file_title"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(
            div().flex_none().px(px(10.)).py(px(8.)).child(
                ui.field_frame()
                    .when(query_focused, |d| {
                        d.border_color(p.primary()).shadow(focus_ring(p))
                    })
                    .child(
                        gpui_component::input::Input::new(&this.inp.pin_file_query)
                            .appearance(false)
                            .bordered(false),
                    ),
            ),
        )
        .when(!pinned_patterns.is_empty(), |d| {
            d.child(
                div()
                    .flex_none()
                    .px(px(10.))
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(p.border())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .children(pinned_patterns.iter().enumerate().map(|(i, pat)| {
                        let pat_rm = pat.clone();
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.primary())
                            .bg(p.primary_tint())
                            .child(ui.mono(pat.clone(), TEXT_MICRO).text_color(p.primary()))
                            .child(
                                div()
                                    .id(("pop-unpin", i))
                                    .px(px(2.))
                                    .cursor_pointer()
                                    .text_size(px(TEXT_MICRO))
                                    .text_color(p.primary())
                                    .focusable_ring(this.focus.get(format!("pop-unpin:{i}"), cx), p)
                                    .child("×")
                                    .on_activate(cx, move |this, _w, cx| {
                                        let prompt = this.composer_text(cx);
                                        let pat = pat_rm.clone();
                                        this.st.update(cx, |s, cx| {
                                            s.unpin_context_item(&pat, prompt, cx)
                                        });
                                    }),
                            )
                    })),
            )
        })
        .child(
            div()
                .id("pin-file-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(6.))
                .pb(px(6.))
                .flex()
                .flex_col()
                .when(entries.is_empty(), |d| {
                    d.child(
                        div()
                            .px(px(10.))
                            .py(px(10.))
                            .child(ui.micro(ui.l.t("ui.pin_files_empty")).text_color(p.muted())),
                    )
                })
                .children(entries.into_iter().enumerate().map(|(i, path)| {
                    let is_custom =
                        i == 0 && !trimmed.is_empty() && !s.project_files.contains(&path);
                    let already_pinned = pinned_patterns.contains(&path);
                    let active = this.pop_sel == i;
                    let label = if is_custom {
                        ui.l.f("ui.pin_pattern_action", &[("pattern", &path)])
                    } else {
                        path.clone()
                    };
                    ui.menu_row(
                        ("pin-file-row", i),
                        active,
                        this.focus.get(format!("pop-pin-file:{i}"), cx),
                    )
                    .justify_between()
                    .when(active, |d| d.border_l_2().border_color(p.primary()))
                    .child(
                        ui.mono(label, TEXT_SMALL)
                            .text_color(if is_custom || already_pinned {
                                p.primary()
                            } else {
                                p.text()
                            })
                            .truncate(),
                    )
                    .when(already_pinned, |d| {
                        d.child(ui.micro(ui.l.t("ui.pinned_badge")).text_color(p.primary()))
                    })
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::PinFile, i, window, cx)
                    })
                })),
        )
        .into_any_element()
}

/// Camada de popover: captura o foco/teclado enquanto está aberta e fecha ao clicar fora.
fn profile_is_ready(s: &AppState, profile: &promptlens_core::presets::Profile) -> bool {
    if !profile.enabled {
        return false;
    }
    if !promptlens_core::presets::needs_key(profile) {
        return true;
    }
    matches!(
        s.key_sources.get(&profile.id),
        Some(
            promptlens_core::presets::KeySource::Secret
                | promptlens_core::presets::KeySource::Env
                | promptlens_core::presets::KeySource::Subscription
                | promptlens_core::presets::KeySource::NotNeeded
        )
    )
}

fn has_active_image_attachments(s: &AppState) -> bool {
    s.attachments
        .iter()
        .any(promptlens_core::attachments::SavedAttachment::is_image)
}

fn profile_shows_vision_badge(s: &AppState, profile: &promptlens_core::presets::Profile) -> bool {
    has_active_image_attachments(s)
        && promptlens_core::attachments::image_support(profile)
            != promptlens_core::attachments::ImageSupport::None
}

pub fn model_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let count = s.profiles.len();
    let configure_idx = count;
    let vision_label = ui.l.t("ui.model_vision");
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_none()
                .items_start()
                .justify_between()
                .gap(px(8.))
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(p.border())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            ui.label(ui.l.t("ui.switch_model_title"))
                                .text_color(p.text()),
                        )
                        .child(
                            ui.micro(ui.l.t("ui.switch_model_subtitle"))
                                .text_color(p.muted()),
                        ),
                )
                .child(ui.kbd("Esc")),
        )
        .child(
            div()
                .id("model-pop-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(s.profiles.iter().enumerate().map(|(i, profile)| {
                    let active = this.pop_sel == i;
                    let ready = profile_is_ready(s, profile);
                    let show_vision = profile_shows_vision_badge(s, profile);
                    let model = promptlens_core::presets::effective_model(profile);
                    let name = profile.label.split(" (").next().unwrap_or(&profile.label);
                    let display = if model.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} · {model}")
                    };
                    let badge_label = if ready {
                        ui.l.t("ui.model_ready")
                    } else {
                        ui.l.t("ui.model_offline")
                    };
                    let badge = div()
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .when(ready, |b| {
                            b.border_color(p.success())
                                .bg(p.success_tint())
                                .child(ui.micro(badge_label.clone()).text_color(p.success()))
                        })
                        .when(!ready, |b| {
                            b.border_color(p.border())
                                .bg(p.surface())
                                .child(ui.micro(badge_label.clone()).text_color(p.muted()))
                        });
                    let vision_badge = show_vision.then(|| {
                        div()
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(RADIUS_SM))
                            .border_1()
                            .border_color(p.primary())
                            .bg(p.primary_tint())
                            .child(ui.micro(vision_label.clone()).text_color(p.primary()))
                    });
                    let badges = div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(4.))
                        .child(badge)
                        .children(vision_badge);
                    ui.menu_row(
                        ("model-pop", i),
                        active,
                        this.focus.get(format!("pop-model:{}", profile.id), cx),
                    )
                    .justify_between()
                    .gap(px(8.))
                    .when(active, |d| d.border_l_2().border_color(p.primary()))
                    .child(ui.label(display).min_w_0().truncate().text_color(if ready {
                        p.text()
                    } else {
                        p.muted()
                    }))
                    .child(badges)
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Model, i, window, cx)
                    })
                })),
        )
        .child(
            div()
                .flex_none()
                .border_t_1()
                .border_color(p.border())
                .p(px(6.))
                .child(
                    ui.menu_row(
                        "model-pop-configure",
                        this.pop_sel == configure_idx,
                        this.focus.get("pop-model-configure", cx),
                    )
                    .justify_between()
                    .when(this.pop_sel == configure_idx, |d| {
                        d.border_l_2().border_color(p.primary())
                    })
                    .child(ui.label(ui.l.t("ui.configure_models")).text_color(p.text()))
                    .child(ui.micro("⚙").text_color(p.muted()))
                    .on_activate(cx, move |this, window, cx| {
                        pop_apply(this, Pop::Model, configure_idx, window, cx)
                    }),
                ),
        )
        .into_any_element()
}

pub fn overlay(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    mode: Mode,
    window: &Window,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let pop = this.pop?;
    let viewport = window.viewport_size();
    let (pref_w, pref_max_h) = match pop {
        Pop::Projects => (380.0, if mode == Mode::Mini { 258.0 } else { 340.0 }),
        Pop::PinFile => (420.0, if mode == Mode::Mini { 258.0 } else { 360.0 }),
        Pop::QuickPrompts => (500.0, if mode == Mode::Mini { 268.0 } else { 400.0 }),
        Pop::Level => (380.0, if mode == Mode::Mini { 258.0 } else { 360.0 }),
        Pop::Skills => (440.0, if mode == Mode::Mini { 258.0 } else { 300.0 }),
        Pop::Cli => (320.0, if mode == Mode::Mini { 258.0 } else { 320.0 }),
        Pop::Model | Pop::AbModelA | Pop::AbModelB => {
            (320.0, if mode == Mode::Mini { 240.0 } else { 280.0 })
        }
        Pop::CompareBase => (340.0, if mode == Mode::Mini { 258.0 } else { 320.0 }),
        Pop::EvalStructureA | Pop::EvalStructureB => {
            (320.0, if mode == Mode::Mini { 258.0 } else { 300.0 })
        }
        _ => (300.0, if mode == Mode::Mini { 258.0 } else { 340.0 }),
    };
    let (left, top, right, bottom): (Option<f32>, Option<f32>, Option<f32>, Option<f32>) =
        match (mode, pop) {
            (Mode::Floating, Pop::Projects) => (Some(14.), Some(50.), None, None),
            (Mode::Floating, Pop::QuickPrompts) => (Some(14.), Some(44.), None, None),
            (Mode::Floating, Pop::Level) => (Some(150.), Some(50.), None, None),
            (Mode::Floating, Pop::Skills) => (None, Some(166.), Some(14.), None),
            (Mode::Floating, Pop::Cli) => (None, None, Some(14.), Some(58.)),
            (_, Pop::Model) if this.pop_anchor.is_some() => {
                let anchor = this.pop_anchor.unwrap_or_default();
                (
                    Some(anchor.x.as_f32() - 20.),
                    Some(anchor.y.as_f32() + 18.),
                    None,
                    None,
                )
            }
            (Mode::Floating, Pop::Model) => (
                Some(if s.has_visible_result() { 112. } else { 14. }),
                None,
                None,
                Some(52.),
            ),
            (Mode::Workbench, Pop::Model) => (None, None, Some(48.), Some(70.)),
            (Mode::Workbench, Pop::AbModelA) => (Some(240.), Some(220.), None, None),
            (Mode::Workbench, Pop::AbModelB) => (Some(380.), Some(220.), None, None),
            (Mode::Workbench, Pop::CompareBase) => (None, Some(120.), Some(24.), None),
            (Mode::Workbench, Pop::EvalStructureA) => (Some(280.), Some(220.), None, None),
            (Mode::Workbench, Pop::EvalStructureB) => (Some(460.), Some(220.), None, None),
            (Mode::Mini, Pop::Model) => (Some(10.), None, None, Some(56.)),
            (Mode::Workbench, Pop::Style | Pop::Level) => (Some(240.), Some(90.), None, None),
            (Mode::Workbench, Pop::Projects) => (Some(216.), Some(44.), None, None),
            (Mode::Workbench, Pop::QuickPrompts) => (Some(240.), Some(60.), None, None),
            (Mode::Workbench, Pop::Skills) => (Some(300.), Some(250.), None, None),
            (Mode::Workbench, Pop::Cli) => (None, None, Some(24.), Some(70.)),
            // Ancorado no clique; aberto pelo teclado cai na posição fixa.
            (Mode::Workbench, Pop::HistoryProject | Pop::HistoryModel | Pop::HistoryStyle)
                if this.pop_anchor.is_some() =>
            {
                let anchor = this.pop_anchor.unwrap_or_default();
                (
                    Some(anchor.x.as_f32() - 40.),
                    Some(anchor.y.as_f32() + 18.),
                    None,
                    None,
                )
            }
            (Mode::Workbench, Pop::HistoryProject) => (Some(560.), Some(120.), None, None),
            (Mode::Workbench, Pop::HistoryModel) => (Some(720.), Some(120.), None, None),
            (Mode::Workbench, Pop::HistoryStyle) => (Some(860.), Some(120.), None, None),
            (Mode::Workbench, _) => (Some(240.), Some(360.), None, None),
            (Mode::Floating, _) => (Some(14.), Some(50.), None, None),
            (Mode::Mini, Pop::QuickPrompts) => (Some(10.), Some(38.), None, None),
            (Mode::Mini, _) => (Some(10.), Some(44.), None, None),
        };
    let placement = clamp_overlay(
        viewport.width.as_f32(),
        viewport.height.as_f32(),
        pref_w,
        pref_max_h,
        OverlayAnchor {
            left,
            top,
            right,
            bottom,
        },
        OVERLAY_MARGIN,
    );
    let quick_matches: Vec<QuickPromptMatch<'_>> = if pop == Pop::QuickPrompts {
        let query = this.inp.quick_search.read(cx).value();
        let project_key = s.project_key();
        s.quick_search_index.search(
            &s.quick_lib,
            project_key.as_deref(),
            this.quick_pop_scope,
            query.as_ref(),
        )
    } else {
        Vec::new()
    };
    let panel = match pop {
        Pop::Projects => projects_popover(
            this,
            ui,
            s,
            placement.width,
            placement.max_height,
            window,
            cx,
        ),
        Pop::PinFile => pin_file_popover(
            this,
            ui,
            s,
            placement.width,
            placement.max_height,
            window,
            cx,
        ),
        Pop::QuickPrompts => quick_prompts_popover(
            this,
            ui,
            &quick_matches,
            placement.width,
            placement.max_height,
            window,
            cx,
        ),
        Pop::Level => level_popover(this, ui, s, placement.width, placement.max_height, cx),
        Pop::Skills => skills_popover(this, ui, s, placement.width, placement.max_height, cx),
        Pop::Cli => cli_popover(this, ui, s, placement.width, placement.max_height, cx),
        Pop::Model => model_popover(this, ui, s, placement.width, placement.max_height, cx),
        other => menu_popover(
            this,
            ui,
            s,
            other,
            placement.width,
            placement.max_height,
            cx,
        ),
    };
    let project_filter_text = this.inp.project_filter.read(cx).value().to_string();
    let pin_file_query_text = this.inp.pin_file_query.read(cx).value().to_string();
    let tab_order: Vec<FocusHandle> = popover_focus_items(
        pop,
        ui,
        s,
        PopoverFocusQueries {
            project_filter: &project_filter_text,
            pin_file_query: &pin_file_query_text,
            quick_matches: &quick_matches,
            style_query: &this.style_query,
        },
    )
    .into_iter()
    .map(|item| match item {
        PopoverFocusItem::ProjectFilter => this.inp.project_filter.read(cx).focus_handle(cx),
        PopoverFocusItem::PinFileQuery => this.inp.pin_file_query.read(cx).focus_handle(cx),
        PopoverFocusItem::QuickSearch => this.inp.quick_search.read(cx).focus_handle(cx),
        PopoverFocusItem::Key(key) => this.focus.get(key, cx),
    })
    .collect();
    let anchored = div().absolute().left(px(placement.left));
    let anchored = match placement.vertical {
        VerticalEdge::Top(t) => anchored.top(px(t)),
        VerticalEdge::Bottom(b) => anchored.bottom(px(b)),
    };
    let anchored = anchored
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(panel);
    Some(
        div()
            .id("popover-layer")
            .absolute()
            .inset_0()
            .track_focus(&this.overlay_focus)
            .key_context("PromptLens Popover")
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let no_mods = !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.platform;
                if event.keystroke.key == "tab" && no_mods {
                    cx.stop_propagation();
                    trap_modal_tab(&tab_order, event.keystroke.modifiers.shift, window, cx);
                    return;
                }
                this.on_overlay_key(event, window, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_pop(window, cx)),
            )
            .child(anchored)
            .into_any_element(),
    )
}

/// `Testar` / estado da conexão como texto curto colorido.
pub fn conn_label(
    id: impl Into<gpui::ElementId>,
    ui: &Ui,
    conn: Option<&Conn>,
) -> Option<AnyElement> {
    let p = ui.p;
    Some(match conn? {
        Conn::Testing => ui
            .micro(ui.l.t("ui.testing"))
            .flex_none()
            .into_any_element(),
        Conn::Ok(ms) => ui
            .micro(ui.l.f("ui.conn_ok", &[("ms", &ms.to_string())]))
            .text_color(p.success())
            .flex_none()
            .into_any_element(),
        Conn::OnlineModelsDisabled => ui
            .micro(ui.l.t("ui.conn_online_models_disabled"))
            .text_color(p.warning())
            .flex_none()
            .into_any_element(),
        Conn::AuthRequired(error) => {
            let text = error.clone();
            let tip = text.clone();
            div()
                .id(id)
                .min_w_0()
                .max_w(px(360.))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .child(ui.micro(text).text_color(p.warning()).min_w_0().truncate())
                .into_any_element()
        }
        Conn::Failed(error) => {
            let text = ui.l.f("ui.conn_fail", &[("error", error)]);
            let tip = text.clone();
            div()
                .id(id)
                .min_w_0()
                .max_w(px(360.))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                })
                .child(ui.micro(text).text_color(p.danger()).min_w_0().truncate())
                .into_any_element()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{L, Lang};
    use crate::theme::{DARK, Fonts};
    use promptlens_core::cli_runner::{CliKind, DetectedCli};

    fn test_ui() -> Ui {
        Ui {
            p: &DARK,
            fonts: Fonts {
                ui: "Inter".into(),
                mono: "JetBrains Mono".into(),
            },
            l: L(Lang::PtBr),
        }
    }

    fn make_project(key: &str, name: &str, pinned: bool) -> Project {
        Project {
            key: key.into(),
            path: format!("C:\\dev\\{name}"),
            name: name.into(),
            pinned,
            last_used_ms: 0,
        }
    }

    #[test]
    fn available_styles_hides_custom_until_instructions_exist() {
        let mut s = AppState::new();
        assert!(!available_styles(&s).contains(&Style::Custom));
        s.settings.custom_instructions = "   \n  ".into();
        assert!(!available_styles(&s).contains(&Style::Custom));
        s.settings.custom_instructions = "Always reply in bullet points.".into();
        assert!(available_styles(&s).contains(&Style::Custom));
    }

    #[test]
    fn projects_popover_focus_order_includes_filter_pinned_recent_pins_and_fallbacks() {
        let ui = test_ui();
        let mut s = AppState::new();
        s.projects = vec![
            make_project("rec-1", "thermobook", false),
            make_project("pin-1", "prompt-lens", true),
        ];

        assert_eq!(
            popover_focus_items(Pop::Projects, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::ProjectFilter,
                PopoverFocusItem::Key("pop-proj:pin-1".into()),
                PopoverFocusItem::Key("pop-pin:pin-1".into()),
                PopoverFocusItem::Key("pop-proj:rec-1".into()),
                PopoverFocusItem::Key("pop-pin:rec-1".into()),
                PopoverFocusItem::Key("pop-proj-none".into()),
                PopoverFocusItem::Key("pop-proj-add".into()),
            ]
        );

        assert_eq!(
            popover_focus_items(
                Pop::Projects,
                &ui,
                &s,
                PopoverFocusQueries {
                    project_filter: "no-such-project",
                    ..Default::default()
                },
            ),
            vec![
                PopoverFocusItem::ProjectFilter,
                PopoverFocusItem::Key("pop-proj-none".into()),
                PopoverFocusItem::Key("pop-proj-add".into()),
            ]
        );
    }

    #[test]
    fn pin_file_popover_focus_order_includes_search_unpin_chips_and_rows() {
        let ui = test_ui();
        let mut s = AppState::new();

        assert_eq!(
            popover_focus_items(Pop::PinFile, &ui, &s, PopoverFocusQueries::default()),
            vec![PopoverFocusItem::PinFileQuery]
        );

        s.project = Some(make_project("proj-1", "prompt-lens", false));
        s.project_filters.insert(
            "proj-1".into(),
            promptlens_core::storage::ProjectFilters {
                always_include: vec!["Cargo.toml".into(), "src/*.rs".into()],
                ..Default::default()
            },
        );

        assert_eq!(
            popover_focus_items(Pop::PinFile, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::PinFileQuery,
                PopoverFocusItem::Key("pop-unpin:0".into()),
                PopoverFocusItem::Key("pop-unpin:1".into()),
            ]
        );

        s.project_files = vec!["Cargo.toml".into(), "src/main.rs".into()];

        assert_eq!(
            popover_focus_items(Pop::PinFile, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::PinFileQuery,
                PopoverFocusItem::Key("pop-unpin:0".into()),
                PopoverFocusItem::Key("pop-unpin:1".into()),
                PopoverFocusItem::Key("pop-pin-file:0".into()),
                PopoverFocusItem::Key("pop-pin-file:1".into()),
            ]
        );

        assert_eq!(
            popover_focus_items(
                Pop::PinFile,
                &ui,
                &s,
                PopoverFocusQueries {
                    pin_file_query: "custom/*.md",
                    ..Default::default()
                },
            ),
            vec![
                PopoverFocusItem::PinFileQuery,
                PopoverFocusItem::Key("pop-unpin:0".into()),
                PopoverFocusItem::Key("pop-unpin:1".into()),
                PopoverFocusItem::Key("pop-pin-file:0".into()),
            ]
        );
    }

    #[test]
    fn other_popovers_focus_order_matches_visible_controls() {
        let ui = test_ui();
        let mut s = AppState::new();
        s.clis = vec![
            DetectedCli {
                kind: CliKind::ClaudeCode,
                binary: "claude".into(),
                path: std::path::PathBuf::from("claude"),
            },
            DetectedCli {
                kind: CliKind::Codex,
                binary: "codex".into(),
                path: std::path::PathBuf::from("codex"),
            },
        ];
        s.history_projects = vec!["C:/dev/prompt-lens".into()];
        s.history_models = vec!["claude-sonnet".into()];
        s.history_styles = vec!["balanced".into()];

        assert_eq!(
            popover_focus_items(Pop::Level, &ui, &s, PopoverFocusQueries::default()),
            (0..5)
                .map(|i| PopoverFocusItem::Key(format!("pop-level:{i}")))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            popover_focus_items(Pop::Skills, &ui, &s, PopoverFocusQueries::default()),
            (0..skill_entries(&ui, &s).len())
                .map(|i| PopoverFocusItem::Key(format!("pop-skill:{i}")))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            popover_focus_items(Pop::Cli, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::Key("pop-cli:0".into()),
                PopoverFocusItem::Key("pop-cli:1".into()),
                PopoverFocusItem::Key("pop-cli-wt".into()),
            ]
        );
        assert_eq!(
            popover_focus_items(Pop::Model, &ui, &s, PopoverFocusQueries::default()),
            s.profiles
                .iter()
                .map(|profile| PopoverFocusItem::Key(format!("pop-model:{}", profile.id)))
                .chain(std::iter::once(PopoverFocusItem::Key(
                    "pop-model-configure".into(),
                )))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            popover_focus_items(Pop::QuickPrompts, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::QuickSearch,
                PopoverFocusItem::Key("qp-scope-all".into()),
                PopoverFocusItem::Key("qp-scope-project".into()),
                PopoverFocusItem::Key("qp-scope-global".into()),
            ]
        );
        let quick_prompt =
            promptlens_core::quick::QuickPrompt::new("qp-1", "Review", "Check diff", 1);
        let quick_match = [QuickPromptMatch {
            prompt: &quick_prompt,
            folder_name: None,
            score: 120,
        }];
        assert_eq!(
            popover_focus_items(
                Pop::QuickPrompts,
                &ui,
                &s,
                PopoverFocusQueries {
                    quick_matches: &quick_match,
                    ..Default::default()
                },
            ),
            vec![
                PopoverFocusItem::QuickSearch,
                PopoverFocusItem::Key("qp-scope-all".into()),
                PopoverFocusItem::Key("qp-scope-project".into()),
                PopoverFocusItem::Key("qp-scope-global".into()),
                PopoverFocusItem::Key("pop-quick:qp-1".into()),
            ]
        );
        assert_eq!(
            popover_focus_items(
                Pop::Style,
                &ui,
                &s,
                PopoverFocusQueries {
                    style_query: "zzz-no-match",
                    ..Default::default()
                },
            ),
            Vec::<PopoverFocusItem>::new()
        );
        assert_eq!(
            popover_focus_items(Pop::Output, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::Key("pop-menu:0".into()),
                PopoverFocusItem::Key("pop-menu:1".into()),
                PopoverFocusItem::Key("pop-menu:2".into()),
            ]
        );
        assert_eq!(
            popover_focus_items(Pop::Structure, &ui, &s, PopoverFocusQueries::default()),
            (0..menu_items(&ui, &s, Pop::Structure).len())
                .map(|i| PopoverFocusItem::Key(format!("pop-menu:{i}")))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            popover_focus_items(Pop::HistoryProject, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::Key("pop-menu:0".into()),
                PopoverFocusItem::Key("pop-menu:1".into()),
            ]
        );
        assert_eq!(
            popover_focus_items(Pop::HistoryModel, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::Key("pop-menu:0".into()),
                PopoverFocusItem::Key("pop-menu:1".into()),
            ]
        );
        assert_eq!(
            popover_focus_items(Pop::HistoryStyle, &ui, &s, PopoverFocusQueries::default()),
            vec![
                PopoverFocusItem::Key("pop-menu:0".into()),
                PopoverFocusItem::Key("pop-menu:1".into()),
            ]
        );
        for pop in [
            Pop::AbModelA,
            Pop::AbModelB,
            Pop::CompareBase,
            Pop::EvalStructureA,
            Pop::EvalStructureB,
        ] {
            assert_eq!(
                popover_focus_items(pop, &ui, &s, PopoverFocusQueries::default()),
                (0..menu_items(&ui, &s, pop).len())
                    .map(|i| PopoverFocusItem::Key(format!("pop-menu:{i}")))
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn projects_empty_search_state_only_triggers_for_non_empty_query_with_zero_matches() {
        assert!(!show_projects_empty("", true));
        assert!(!show_projects_empty("   ", true));
        assert!(!show_projects_empty("prompt", false));
        assert!(show_projects_empty("prompt", true));
        assert!(show_projects_empty("  prompt  ", true));
    }

    #[test]
    fn dropped_banner_action_switches_or_configures_for_model_unsupported_image() {
        use crate::engine::{DroppedAttachment, DroppedAttachmentReason};
        use promptlens_core::presets::Profile;

        let model_drop = vec![DroppedAttachment {
            name: "screenshot.png".into(),
            path: "C:/tmp/screenshot.png".into(),
            reason: DroppedAttachmentReason::ModelUnsupportedImage,
        }];
        let ollama = Profile::from_preset("ollama-1", "ollama");
        let openai = Profile::from_preset("openai-1", "openai");
        let codex = Profile::from_preset("codex-1", "codex");

        assert_eq!(
            dropped_banner_action(&model_drop, std::slice::from_ref(&ollama)),
            DroppedBannerAction::ConfigureModels
        );
        assert_eq!(
            dropped_banner_action(&model_drop, &[ollama.clone(), openai]),
            DroppedBannerAction::SwitchModel
        );
        assert_eq!(
            dropped_banner_action(&model_drop, &[ollama, codex]),
            DroppedBannerAction::SwitchModel
        );

        for reason in [
            DroppedAttachmentReason::NotFound,
            DroppedAttachmentReason::PermissionDenied,
            DroppedAttachmentReason::Io("disk error".into()),
            DroppedAttachmentReason::TooManyImages,
        ] {
            let dropped = vec![DroppedAttachment {
                name: "file.txt".into(),
                path: "C:/tmp/file.txt".into(),
                reason,
            }];
            assert_eq!(
                dropped_banner_action(&dropped, &[]),
                DroppedBannerAction::Regenerate
            );
        }
    }

    #[test]
    fn model_popover_vision_badge_requires_active_image_attachment_and_vision_profile() {
        use promptlens_core::attachments::{AttachmentKind, ImageType, SavedAttachment};
        use promptlens_core::presets::Profile;
        use std::path::PathBuf;

        let openai = Profile::from_preset("openai-1", "openai");
        let codex = Profile::from_preset("codex-1", "codex");
        let ollama = Profile::from_preset("ollama-1", "ollama");

        let mut s = AppState::new();
        assert!(!profile_shows_vision_badge(&s, &openai));
        assert!(!profile_shows_vision_badge(&s, &codex));
        assert!(!profile_shows_vision_badge(&s, &ollama));

        s.attachments.push(SavedAttachment {
            path: PathBuf::from("notes.txt"),
            name: "notes.txt".into(),
            bytes: 12,
            kind: AttachmentKind::Text,
        });
        assert!(!profile_shows_vision_badge(&s, &openai));

        s.attachments.push(SavedAttachment {
            path: PathBuf::from("screenshot.png"),
            name: "screenshot.png".into(),
            bytes: 128,
            kind: AttachmentKind::Image(ImageType::Png),
        });
        assert!(profile_shows_vision_badge(&s, &openai));
        assert!(profile_shows_vision_badge(&s, &codex));
        assert!(!profile_shows_vision_badge(&s, &ollama));
    }

    #[test]
    fn pre_send_secrets_banner_data_omits_excluded_items_and_formats_placeholders() {
        use crate::state::CtxEntry;
        use promptlens_core::context::secrets::RedactionEntry;

        let mut s = AppState::new();
        assert_eq!(secrets_banner_data(&s), None);

        s.context = vec![
            CtxEntry {
                id: "file:src/auth/config.rs".into(),
                kind: "file".into(),
                label: "src/auth/config.rs".into(),
                note: None,
                content: "pub const KEY: &str = \"[REDACTED_OPENAI_API_KEY]\";".into(),
                chars: 50,
                pinned: false,
                masked: true,
                secrets_masked: 2,
                masked_secrets: vec![
                    RedactionEntry {
                        label: "OPENAI_API_KEY".into(),
                        placeholder: "[REDACTED_OPENAI_API_KEY]".into(),
                        count: 1,
                    },
                    RedactionEntry {
                        label: "GITHUB_TOKEN".into(),
                        placeholder: "[REDACTED_GITHUB_TOKEN]".into(),
                        count: 1,
                    },
                ],
            },
            CtxEntry {
                id: "file:.env.local".into(),
                kind: "file".into(),
                label: ".env.local".into(),
                note: None,
                content: "STRIPE_KEY=[REDACTED_STRIPE_KEY]".into(),
                chars: 32,
                pinned: false,
                masked: true,
                secrets_masked: 1,
                masked_secrets: vec![RedactionEntry {
                    label: "STRIPE_KEY".into(),
                    placeholder: "[REDACTED_STRIPE_KEY]".into(),
                    count: 1,
                }],
            },
        ];

        // Excluir `.env.local` deve manter apenas `src/auth/config.rs` no pré-envio.
        s.excluded.insert("file:.env.local".into());
        let data = secrets_banner_data(&s).expect("pre-send secrets banner data");
        assert!(data.pre_send);
        assert_eq!(data.count, 2);
        assert_eq!(data.redactions.len(), 1);

        let formatted = format_redaction_groups(&data.redactions, Lang::PtBr);
        assert_eq!(
            formatted,
            vec![(
                "src/auth/config.rs".into(),
                "OPENAI_API_KEY → [REDACTED_OPENAI_API_KEY] · GITHUB_TOKEN → [REDACTED_GITHUB_TOKEN]"
                    .into()
            )]
        );
        assert!(!formatted[0].1.contains("STRIPE_KEY"));

        // Excluir todos os itens com segredos desativa o banner pré-envio.
        s.excluded.insert("file:src/auth/config.rs".into());
        assert_eq!(secrets_banner_data(&s), None);
    }

    #[test]
    fn split_redaction_markers_highlights_typed_and_generic_placeholders() {
        let line = r#"pub key = "[REDACTED_OPENAI_API_KEY]"; // fallback [redacted]"#;
        let parts = split_redaction_markers(line);
        assert_eq!(
            parts,
            vec![
                (r#"pub key = ""#, false),
                ("[REDACTED_OPENAI_API_KEY]", true),
                (r#""; // fallback "#, false),
                ("[redacted]", true),
            ]
        );
        assert_eq!(
            split_redaction_markers("let plain = [1, 2, 3];"),
            vec![("let plain = [1, 2, 3];", false)]
        );
    }
}
