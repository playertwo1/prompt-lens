//! Aba **Histórico** (T6): busca FTS5 ao vivo, filtros por projeto/modelo e detalhe.

use crate::app::Pop;
use crate::app::PromptLens;
use crate::state::{AppState, Tab, ago};
use crate::theme::{RADIUS_SM, TEXT_MICRO};
use crate::widgets::Ui;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use gpui_component::input::Input;
use promptlens_core::storage::history::Entry;

fn short(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        format!("{}…", flat.chars().take(max).collect::<String>())
    }
}

fn project_name(path: &Option<String>, none: &str) -> String {
    match path {
        Some(p) => std::path::Path::new(p)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.clone()),
        None => none.to_string(),
    }
}

fn delete_confirm_key(id: i64) -> String {
    format!("h-delete:{id}")
}

fn filter_button(
    ui: &Ui,
    id: &'static str,
    label: String,
    active: bool,
    pop: Pop,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    ui.focusable(
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if active { p.primary() } else { p.border() })
            .bg(if active { p.primary_tint() } else { p.card() })
            .cursor_pointer()
            .hover(|d| d.bg(if active { p.primary_tint() } else { p.hover() }))
            .child(
                ui.label(label)
                    .text_color(if active { p.primary() } else { p.text2() }),
            )
            .child(
                div()
                    .text_size(px(TEXT_MICRO))
                    .text_color(if active { p.primary() } else { p.muted() })
                    .child("▾"),
            )
            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                this.open_pop_at(pop, ev.position(), window, cx)
            })),
    )
}

fn row(ui: &Ui, s: &AppState, i: usize, e: &Entry, cx: &Context<PromptLens>) -> impl IntoElement {
    let p = ui.p;
    let selected = s.history_selected == Some(e.id);
    let id = e.id;
    ui.focusable(
        div()
            .id(("hist", i))
            .flex()
            .flex_col()
            .gap(px(3.))
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(p.border())
            .cursor_pointer()
            .when(selected, |d| d.bg(p.primary_tint()))
            .when(!selected, |d| d.hover(|d| d.bg(p.hover())))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(
                        ui.micro(project_name(&e.project, &ui.l.t("ui.no_project_short")))
                            .text_color(p.primary()),
                    )
                    .child(
                        ui.micro(ago(ui.l.lang(), e.created_ms))
                            .text_color(p.muted()),
                    ),
            )
            .child(ui.label(short(&e.original, 90)).text_color(p.text()))
            .child(ui.mono(e.model.clone(), TEXT_MICRO).text_color(p.muted()))
            .on_click(cx.listener(move |this, _, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.history_selected = Some(id);
                    cx.notify();
                })
            })),
    )
}

fn detail(this: &PromptLens, ui: &Ui, e: &Entry, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let id = e.id;
    let original = e.original.clone();
    let enhanced = e.enhanced.clone();
    let reuse = e.original.clone();
    let copy = e.enhanced.clone();
    let paste = e.enhanced.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(ui.status_badge(p.text2(), p.hover(), e.model.clone()))
                        .child(
                            ui.micro(format!("{} ms", e.duration_ms))
                                .text_color(p.muted()),
                        ),
                )
                .child(
                    ui.micro(ago(ui.l.lang(), e.created_ms))
                        .text_color(p.muted()),
                ),
        )
        .child(ui.field_label(ui.l.t("ui.original")))
        .child(
            ui.card()
                .p(px(12.))
                .child(ui.mono(original, 12.).text_color(p.text2())),
        )
        .child(ui.field_label(ui.l.t("ui.improved")))
        .child(
            ui.card()
                .p(px(12.))
                .child(ui.mono(enhanced, 12.).text_color(p.text())),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    ui.btn_primary("h-reuse", ui.l.t("ui.reuse"), None)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_composer(&reuse, window, cx);
                            this.set_tab(Tab::Improve, window, cx);
                        })),
                )
                .child(
                    ui.btn_secondary("h-copy", ui.l.t("ui.copy")).on_click(
                        cx.listener(move |this, _, _w, cx| this.copy_text(copy.clone(), cx)),
                    ),
                )
                .child(
                    ui.btn_secondary("h-paste", ui.l.t("ui.paste_back"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.paste_text(paste.clone(), window, cx)
                        })),
                )
                .child({
                    let delete_key = delete_confirm_key(id);
                    let armed = this.is_armed(&delete_key);
                    ui.btn_confirm("h-delete", ui.l.t("ui.delete"), armed)
                        .on_click(cx.listener(move |this, _, _w, cx| {
                            if this.confirm_click(&delete_key, cx) {
                                this.st.update(cx, |s, cx| s.delete_history(id, cx))
                            }
                        }))
                }),
        )
        .into_any_element()
}

pub fn render(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let none = ui.l.t("ui.no_project_short").to_string();
    let project_label = match &s.history_project {
        Some(path) => project_name(&Some(path.clone()), &none),
        None => ui.l.t("ui.all_projects").to_string(),
    };
    let model_label = s
        .history_model
        .clone()
        .unwrap_or_else(|| ui.l.t("ui.all_models").to_string());
    let selected = s.history.iter().find(|e| Some(e.id) == s.history_selected);
    let any_filter = !s.history_query.trim().is_empty()
        || s.history_project.is_some()
        || s.history_model.is_some();

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .p(px(24.))
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(ui.headline_lg(ui.l.t("ui.history_title")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            ui.micro(
                                ui.l.f("ui.history_loaded", &[("n", &s.history.len().to_string())]),
                            )
                            .text_color(p.text2()),
                        )
                        .child(
                            ui.micro(
                                ui.l.f("ui.history_count", &[("n", &s.history_count.to_string())]),
                            )
                            .text_color(p.muted()),
                        )
                        .child(
                            ui.btn_confirm(
                                "h-clear",
                                ui.l.t("ui.clear_history"),
                                this.is_armed("h-clear"),
                            )
                            .on_click(cx.listener(
                                |this, _, _w, cx| {
                                    if this.confirm_click("h-clear", cx) {
                                        this.st.update(cx, |s, cx| s.clear_history(cx))
                                    }
                                },
                            )),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div().flex_1().child(
                        ui.field_frame().child(
                            Input::new(&this.inp.history_search)
                                .appearance(false)
                                .bordered(false),
                        ),
                    ),
                )
                .child(filter_button(
                    ui,
                    "f-project",
                    project_label,
                    s.history_project.is_some(),
                    Pop::HistoryProject,
                    cx,
                ))
                .child(filter_button(
                    ui,
                    "f-model",
                    model_label,
                    s.history_model.is_some(),
                    Pop::HistoryModel,
                    cx,
                ))
                .when(any_filter, |d| {
                    d.child(
                        ui.btn_ghost("f-clear", ui.l.t("ui.clear_filters"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.inp
                                    .history_search
                                    .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                                this.st.update(cx, |s, cx| {
                                    s.history_query.clear();
                                    s.history_project = None;
                                    s.history_model = None;
                                    s.search_history(cx);
                                });
                            })),
                    )
                }),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(px(16.))
                .child(
                    ui.card().w(px(420.)).min_h_0().flex().flex_col().child(
                        div()
                            .id("hist-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .when(s.history.is_empty(), |d| {
                                d.child(
                                    div()
                                        .p(px(16.))
                                        .child(ui.body_sm(ui.l.t("ui.history_empty"))),
                                )
                            })
                            .children(
                                s.history
                                    .iter()
                                    .enumerate()
                                    .map(|(i, e)| row(ui, s, i, e, cx)),
                            )
                            .when(s.history_has_more, |d| {
                                let loading = s.history_loading_more;
                                let label = if loading {
                                    ui.l.t("ui.loading_more")
                                } else {
                                    ui.l.t("ui.load_more")
                                };
                                d.child(
                                    div().flex().justify_center().p(px(10.)).child(
                                        ui.btn_secondary("h-load-more", label)
                                            .when(loading, |b| b.opacity(0.6).tab_stop(false))
                                            .on_click(cx.listener(move |this, _, _w, cx| {
                                                if !loading {
                                                    this.st.update(cx, |s, cx| {
                                                        s.load_more_history(cx)
                                                    });
                                                }
                                            })),
                                    ),
                                )
                            }),
                    ),
                )
                .child(
                    div()
                        .id("hist-detail")
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(selected.map(|e| detail(this, ui, e, cx))),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_confirm_key_is_scoped_per_entry_id() {
        assert_eq!(delete_confirm_key(42), "h-delete:42");
        assert_ne!(delete_confirm_key(42), delete_confirm_key(43));
    }
}
