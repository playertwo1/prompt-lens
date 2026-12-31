use super::*;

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
                .child(crate::icons::mark("◎")),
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
        .flex_none()
        .max_w(px(220.))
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
                .child(crate::icons::mark("▣")),
        )
        .child(ui.label(name).text_color(p.text()).min_w_0().truncate())
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_MICRO))
                .text_color(p.muted())
                .child(crate::icons::mark("▾")),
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
                .child(crate::icons::mark("≋")),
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

pub(super) fn mini_button(
    this: &PromptLens,
    ui: &Ui,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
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

/// Botão compacto `⚙` do Modo Flutuante: expande já na aba Configurações. O nome fica na dica
/// para sobrar largura para o nome do projeto.
pub fn settings_button(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> impl IntoElement {
    let tip = ui.l.t("ui.nav_settings");
    ui.btn_secondary("open-settings", "⚙", this.focus.get("open-settings", cx))
        .flex_none()
        .aria_label(tip.clone())
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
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

pub(super) const MINIMIZE_ICON: &[&[(f32, f32)]] = &[&[(3., 7.), (11., 7.)]];
pub(super) const MAXIMIZE_ICON: &[&[(f32, f32)]] =
    &[&[(3., 3.), (11., 3.), (11., 11.), (3., 11.), (3., 3.)]];
pub(super) const RESTORE_ICON: &[&[(f32, f32)]] = &[
    &[(2.5, 4.5), (9.5, 4.5), (9.5, 11.5), (2.5, 11.5), (2.5, 4.5)],
    &[(4.5, 4.5), (4.5, 2.5), (11.5, 2.5), (11.5, 9.5), (9.5, 9.5)],
];
pub(super) const CLOSE_ICON: &[&[(f32, f32)]] =
    &[&[(3.5, 3.5), (10.5, 10.5)], &[(10.5, 3.5), (3.5, 10.5)]];

/// O Windows cuida dos cliques e dos Snap Layouts pelas áreas nativas.
pub(super) fn window_button(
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
