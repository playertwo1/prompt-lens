//! Janela Completa (`1280×820`): barra de título minimalista, sidebar de `200px` com as abas e
//! os projetos, e o conteúdo da aba atual (T3–T8, T13, T14).

use crate::app::PromptLens;
use crate::state::{AppState, Mode, Tab};
use crate::theme::{RADIUS_SM, SIDEBAR_WIDTH, TEXT_MICRO, TEXT_SMALL, TITLEBAR_HEIGHT};
use crate::views::shared::{drag_region, expand_button, overlay, window_controls};
use crate::views::{
    agent, area, chat, history, improve, models, projects, quick, rules, settings, skills, swarm,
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

    let titlebar = div()
        .h(px(TITLEBAR_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .pl(px(14.))
        .border_b_1()
        .border_color(p.border())
        .bg(p.surface())
        .child({
            let project_name = s.project_name();
            let tip = project_name.clone();
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .gap(px(14.))
                .child(crate::views::shared::brand(ui))
                .child(
                    div()
                        .id("titlebar-project")
                        .min_w_0()
                        .max_w(px(230.))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .hover(|d| d.bg(p.hover()))
                        .focusable_ring(this.focus.get("titlebar-project", cx), p)
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                        })
                        .child(
                            ui.mono(project_name, TEXT_SMALL)
                                .text_color(p.text2())
                                .min_w_0()
                                .truncate(),
                        )
                        .on_activate(cx, |this, window, cx| {
                            this.open_pop(crate::app::Pop::Projects, window, cx)
                        }),
                )
                .child(drag_region())
        })
        .child(expand_button(this, ui, Mode::Workbench, cx))
        .child(window_controls(this, ui, Some(window.is_maximized()), cx));

    let viewport = window.viewport_size();
    let viewport_w = viewport.width.as_f32();
    let content: AnyElement = match s.tab {
        Tab::Improve => improve::render(this, ui, s, viewport_w, cx),
        Tab::Quick => quick::render(this, ui, s, viewport_w, cx),
        Tab::Models => models::render(this, ui, s, viewport_w, cx),
        Tab::Rules => rules::render(this, ui, s, cx),
        Tab::History => history::render(this, ui, s, viewport_w, cx),
        Tab::Settings => settings::render(this, ui, s, cx),
        Tab::Agent => chat::render(this, ui, s, viewport_w, cx),
        Tab::Skills => skills::render(this, ui, s, viewport_w, cx),
        Tab::Swarm => swarm::render(this, ui, s, viewport_w, cx),
        Tab::Projects => projects::render(this, ui, s, viewport_w, cx),
        Tab::Tools => agent::render(this, ui, s, cx),
    };

    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .child(titlebar)
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(sidebar(this, ui, s, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .bg(p.surface())
                        .child(content),
                ),
        )
        .child(area::status_bar(ui, s))
        .children(overlay(this, ui, s, Mode::Workbench, window, cx))
        .children(crate::widgets::in_modal(|| {
            models::provider_modal(this, ui, s, viewport, cx)
        }))
        .into_any_element()
}

fn sidebar(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> impl IntoElement {
    let p = ui.p;
    let nav =
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .p(px(10.))
            .children(Tab::NAV.iter().enumerate().map(|(i, tab)| {
                let active = s.tab == *tab || (*tab == Tab::Agent && s.tab == Tab::Tools);
                let glyph = tab.glyph();
                let tab = *tab;
                div()
                    .id(("nav", i))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .when(active, |d| d.bg(p.primary_tint()))
                    .hover(|d| d.bg(p.hover()))
                    .focusable_ring(this.focus.get(format!("nav:{i}"), cx), p)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .min_w_0()
                            .child(
                                div()
                                    .w(px(16.))
                                    .flex_none()
                                    .text_size(px(TEXT_SMALL))
                                    .text_color(if active { p.primary() } else { p.text2() })
                                    .child(crate::icons::mark(glyph)),
                            )
                            .child(
                                ui.label(ui.l.t(tab.label_key()))
                                    .text_color(if active { p.primary() } else { p.text() })
                                    .truncate(),
                            ),
                    )
                    .children(tab.digit().map(|n| ui.kbd(format!("Alt+{n}")).flex_none()))
                    .on_activate(cx, move |this, window, cx| this.set_tab(tab, window, cx))
            }));

    let projects = s.projects.iter().enumerate().map(|(i, project)| {
        let current = s.project.as_ref().is_some_and(|c| c.key == project.key);
        let target = project.clone();
        div()
            .id(("side-project", i))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .when(current, |d| d.bg(p.primary_tint()))
            .hover(|d| d.bg(p.hover()))
            .focusable_ring(
                this.focus.get(format!("side-project:{}", project.key), cx),
                p,
            )
            .child(
                div()
                    .text_size(px(TEXT_MICRO))
                    .text_color(if project.pinned {
                        p.primary()
                    } else {
                        p.muted()
                    })
                    .child(crate::icons::mark(if project.pinned {
                        "★"
                    } else {
                        "▣"
                    })),
            )
            .child(
                ui.label(project.name.clone())
                    .text_color(if current { p.primary() } else { p.text() })
                    .truncate(),
            )
            .on_activate(cx, move |this, _window, cx| {
                let prompt = this.composer_text(cx);
                let project = target.clone();
                this.st
                    .update(cx, |s, cx| s.select_project(Some(project), prompt, cx));
            })
    });

    div()
        .w(px(SIDEBAR_WIDTH))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(p.border())
        .bg(p.sidebar())
        .child(nav)
        .child(div().px(px(10.)).child(ui.divider()))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .gap(px(2.))
                .p(px(10.))
                .child(
                    div()
                        .px(px(10.))
                        .pb(px(4.))
                        .child(ui.micro(ui.l.t("ui.projects_label")).text_color(p.muted())),
                )
                .child(
                    div()
                        .id("sidebar-projects")
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(projects)
                        .child({
                            let current = s.project.is_none();
                            div()
                                .id("side-no-project")
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .px(px(10.))
                                .py(px(5.))
                                .rounded(px(RADIUS_SM))
                                .cursor_pointer()
                                .when(current, |d| d.bg(p.primary_tint()))
                                .hover(|d| d.bg(p.hover()))
                                .focusable_ring(this.focus.get("side-no-project", cx), p)
                                .child(
                                    div()
                                        .text_size(px(TEXT_MICRO))
                                        .text_color(p.muted())
                                        .child(crate::icons::mark("○")),
                                )
                                .child(
                                    ui.label(ui.l.t("context.no_project"))
                                        .text_color(if current { p.primary() } else { p.text() }),
                                )
                                .on_activate(cx, |this, _window, cx| {
                                    let prompt = this.composer_text(cx);
                                    this.st
                                        .update(cx, |s, cx| s.select_project(None, prompt, cx));
                                })
                        }),
                )
                .when(s.projects.len() > 12, |d| d.child(ui.scroll_hint())),
        )
        .child(
            div()
                .border_t_1()
                .border_color(p.border())
                .p(px(10.))
                .child(
                    ui.btn_ghost(
                        "side-add-folder",
                        format!("+ {}", ui.l.t("ui.add_folder")),
                        this.focus.get("side-add-folder", cx),
                    )
                    .on_activate(cx, |this, window, cx| this.pick_folder(window, cx)),
                ),
        )
        .child(
            div()
                .px(px(14.))
                .pb(px(8.))
                .child(ui.micro(this.hotkey_hint(ui.l))),
        )
}
