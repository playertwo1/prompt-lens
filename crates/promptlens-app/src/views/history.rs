//! Aba **Histórico** (T6): busca FTS5 ao vivo, filtros por projeto/modelo e detalhe.

use crate::app::Pop;
use crate::app::PromptLens;
use crate::state::{AppState, HistoryEmptyState, HistoryError, PendingHistoryClear, Tab, ago};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, IntoElement, KeyDownEvent, ParentElement, SharedString, Styled, div,
    prelude::*, px,
};
use gpui_component::input::Input;
use promptlens_core::storage::history::{Entry, EntrySummary, Query};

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

const HISTORY_SEARCH_MIN_W: f32 = 200.0;
const HISTORY_FILTER_BUTTON_MAX_W: f32 = 180.0;

fn clear_confirm_key(query: &Query, count: i64) -> String {
    format!(
        "h-clear:{}:{}:{}:{}",
        query.text.as_deref().unwrap_or(""),
        query.project.as_deref().unwrap_or(""),
        query.model.as_deref().unwrap_or(""),
        count
    )
}

fn clear_scope_name(query: &Query, none: &str, filtered_label: &str) -> Option<String> {
    if !query.has_filters() {
        return None;
    }
    if query.text.is_none() && query.model.is_none() && query.project.is_some() {
        return Some(short(&project_name(&query.project, none), 18));
    }
    if query.text.is_none()
        && query.project.is_none()
        && let Some(model) = query.model.as_deref()
    {
        return Some(short(model, 18));
    }
    Some(filtered_label.to_string())
}

fn clear_armed_label(ui: &Ui, query: &Query, count: i64) -> SharedString {
    let n = count.to_string();
    let none = ui.l.t("ui.no_project_short").to_string();
    let filtered = ui.l.t("ui.history_scope_filtered").to_string();
    match clear_scope_name(query, &none, &filtered) {
        None => ui.l.f("ui.confirm_clear_all", &[("n", &n)]).into(),
        Some(scope) => {
            ui.l.f("ui.confirm_clear_scoped", &[("scope", &scope), ("n", &n)])
                .into()
        }
    }
}

fn undo_clear_banner(
    this: &PromptLens,
    ui: &Ui,
    pending: &PendingHistoryClear,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let n = pending.affected_count.to_string();
    let msg = if pending.scoped {
        ui.l.f("ui.history_cleared_filtered", &[("n", &n)])
    } else {
        ui.l.f("ui.history_cleared_all", &[("n", &n)])
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.warning())
        .bg(p.warning_tint())
        .child(ui.body_sm(msg).text_color(p.text()))
        .child(
            ui.btn_secondary(
                "h-undo-clear",
                ui.l.t("ui.undo"),
                this.focus.get("h-undo-clear", cx),
            )
            .on_activate(cx, |this, window, cx| {
                let restored_query = this.st.update(cx, |s, cx| s.undo_pending_history_clear(cx));
                if let Some(query) = restored_query {
                    let current = this.inp.history_search.read(cx).value().to_string();
                    if current != query {
                        this.inp
                            .history_search
                            .update(cx, |i, cx| i.set_value(query, window, cx));
                    }
                }
            }),
        )
}

fn empty_state(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    match s.history_empty_state() {
        HistoryEmptyState::StorageError => {
            let detail = s.history_error.as_ref().map(|e| e.message().to_string());
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(10.))
                .p(px(16.))
                .child(
                    ui.label(ui.l.t("ui.history_error_title"))
                        .text_color(p.danger()),
                )
                .when_some(detail, |d, msg| {
                    d.child(ui.micro(msg).text_color(p.text2()))
                })
                .child(
                    ui.btn_secondary("h-retry", ui.l.t("ui.retry"), this.focus.get("h-retry", cx))
                        .on_activate(cx, |this, _w, cx| {
                            this.st.update(cx, |s, cx| s.retry_history(cx));
                        }),
                )
                .into_any_element()
        }
        HistoryEmptyState::NoFilterMatches => div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(10.))
            .p(px(16.))
            .child(
                ui.body_sm(ui.l.t("ui.history_empty_filtered"))
                    .text_color(p.text2()),
            )
            .child(
                ui.btn_secondary(
                    "h-empty-clear-filters",
                    ui.l.t("ui.clear_filters"),
                    this.focus.get("h-empty-clear-filters", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    this.inp
                        .history_search
                        .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                    this.st.update(cx, |s, cx| {
                        s.history_query.clear();
                        s.history_project = None;
                        s.history_model = None;
                        s.search_history(cx);
                    });
                }),
            )
            .into_any_element(),
        HistoryEmptyState::SavingDisabled => div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(10.))
            .p(px(16.))
            .child(
                ui.body_sm(ui.l.t("ui.history_empty_disabled"))
                    .text_color(p.text2()),
            )
            .child(
                ui.btn_secondary(
                    "h-open-settings",
                    ui.l.t("ui.open_settings"),
                    this.focus.get("h-open-settings", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    this.set_tab(Tab::Settings, window, cx);
                }),
            )
            .into_any_element(),
        HistoryEmptyState::Empty => div()
            .p(px(16.))
            .child(ui.body_sm(ui.l.t("ui.history_empty")))
            .into_any_element(),
    }
}

fn filter_button(
    this: &PromptLens,
    ui: &Ui,
    id: &'static str,
    label: String,
    active: bool,
    pop: Pop,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let tip = label.clone();
    div()
        .id(id)
        .min_w_0()
        .max_w(px(HISTORY_FILTER_BUTTON_MAX_W))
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
        .hover(move |d| d.bg(if active { p.primary_tint() } else { p.hover() }))
        .focusable_ring(this.focus.get(id, cx), p)
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(ui.label(label).min_w_0().truncate().text_color(if active {
            p.primary()
        } else {
            p.text2()
        }))
        .child(
            div()
                .flex_none()
                .text_size(px(TEXT_MICRO))
                .text_color(if active { p.primary() } else { p.muted() })
                .child("▾"),
        )
        .on_activate_at(cx, move |this, anchor, window, cx| match anchor {
            Some(anchor) => this.open_pop_at(pop, anchor, window, cx),
            None => this.open_pop(pop, window, cx),
        })
}

fn row(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    i: usize,
    e: &EntrySummary,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let selected = s.history_selected == Some(e.id);
    let id = e.id;
    let focus_key = format!("hist:{id}");
    let focus = this.focus.get(focus_key, cx);
    let click_focus = focus.clone();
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
        .focusable_ring(focus, p)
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
        .child(
            ui.label(short(&e.original_preview, 90))
                .text_color(p.text()),
        )
        .child(ui.mono(e.model.clone(), TEXT_MICRO).text_color(p.muted()))
        .on_click(cx.listener(move |this, _, window, cx| {
            click_focus.focus(window, cx);
            this.st.update(cx, |s, cx| s.select_history(Some(id), cx))
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.modifiers.control
                || event.keystroke.modifiers.alt
                || event.keystroke.modifiers.platform
            {
                return;
            }
            match event.keystroke.key.as_str() {
                "down" | "up" => {
                    let down = event.keystroke.key.as_str() == "down";
                    let target_id = {
                        let s = this.st.read(cx);
                        let len = s.history.len();
                        if len == 0 {
                            None
                        } else {
                            let cur = s
                                .history
                                .iter()
                                .position(|entry| entry.id == id)
                                .unwrap_or(i);
                            let next = if down {
                                (cur + 1) % len
                            } else {
                                (cur + len - 1) % len
                            };
                            Some(s.history[next].id)
                        }
                    };
                    if let Some(next_id) = target_id {
                        cx.stop_propagation();
                        this.st
                            .update(cx, |s, cx| s.select_history(Some(next_id), cx));
                        if let Some(handle) = this.focus.lookup(&format!("hist:{next_id}")) {
                            handle.focus(window, cx);
                        }
                    }
                }
                "space" => {
                    cx.stop_propagation();
                    this.st.update(cx, |s, cx| s.select_history(Some(id), cx));
                }
                "enter" => {
                    cx.stop_propagation();
                    let cached = this
                        .st
                        .read(cx)
                        .history_detail
                        .as_ref()
                        .filter(|e| e.id == id)
                        .map(|e| e.original.clone());
                    if let Some(original) = cached {
                        this.st.update(cx, |s, cx| s.select_history(Some(id), cx));
                        this.set_composer(&original, window, cx);
                        this.set_tab(Tab::Improve, window, cx);
                    } else {
                        this.st.update(cx, |s, cx| s.reuse_history(id, cx));
                    }
                }
                _ => {}
            }
        }))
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
                    ui.btn_primary(
                        "h-reuse",
                        ui.l.t("ui.reuse"),
                        None,
                        this.focus.get("h-reuse", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        this.set_composer(&reuse, window, cx);
                        this.set_tab(Tab::Improve, window, cx);
                    }),
                )
                .child(
                    ui.btn_secondary("h-copy", ui.l.t("ui.copy"), this.focus.get("h-copy", cx))
                        .on_activate(cx, move |this, _w, cx| this.copy_text(copy.clone(), cx)),
                )
                .child(
                    ui.btn_secondary(
                        "h-paste",
                        ui.l.t("ui.paste_back"),
                        this.focus.get("h-paste", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        this.paste_text(paste.clone(), window, cx)
                    }),
                )
                .child({
                    // Armado por entrada: trocar a seleção nunca herda a confirmação.
                    let delete_key = delete_confirm_key(id);
                    ui.btn_confirm(
                        "h-delete",
                        ui.l.t("ui.delete"),
                        this.is_armed(&delete_key),
                        this.focus.get("h-delete", cx),
                    )
                    .on_activate(cx, move |this, _w, cx| {
                        if this.confirm_click(&delete_key, cx) {
                            this.st.update(cx, |s, cx| s.delete_history(id, cx))
                        }
                    })
                }),
        )
        .into_any_element()
}

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let list_w =
        promptlens_platform::geometry::history_list_width(viewport_w, crate::theme::SIDEBAR_WIDTH);
    let none = ui.l.t("ui.no_project_short").to_string();
    let project_label = match &s.history_project {
        Some(path) => project_name(&Some(path.clone()), &none),
        None => ui.l.t("ui.all_projects").to_string(),
    };
    let model_label = s
        .history_model
        .clone()
        .unwrap_or_else(|| ui.l.t("ui.all_models").to_string());
    let selected_detail = s
        .history_detail
        .as_ref()
        .filter(|e| Some(e.id) == s.history_selected);
    let loading_detail = s.history_selected.is_some() && selected_detail.is_none();
    let query = s.current_history_query();
    let any_filter = query.has_filters();
    let scoped_count = s.scoped_history_count();
    let clear_enabled =
        scoped_count > 0 && !matches!(s.history_error, Some(HistoryError::Search(_)));
    let clear_key = clear_confirm_key(&query, scoped_count);
    let clear_label = if any_filter {
        ui.l.t("ui.clear_filtered")
    } else {
        ui.l.t("ui.clear_history")
    };
    let clear_armed_text = clear_armed_label(ui, &query, scoped_count);
    let load_more_error = (!s.history.is_empty())
        .then_some(s.history_error.as_ref())
        .flatten()
        .and_then(|e| match e {
            HistoryError::LoadMore(msg) => Some(msg.clone()),
            HistoryError::Search(_) => None,
        });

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
                                ui.l.f("ui.history_count", &[("n", &scoped_count.to_string())]),
                            )
                            .text_color(p.muted()),
                        )
                        .child(
                            ui.btn_confirm_labeled(
                                "h-clear",
                                clear_label,
                                clear_armed_text,
                                this.is_armed(&clear_key),
                                clear_enabled,
                                this.focus.get("h-clear", cx),
                            )
                            .when(clear_enabled, |b| {
                                b.on_activate(cx, move |this, _w, cx| {
                                    if this.confirm_click(&clear_key, cx) {
                                        this.st.update(cx, |s, cx| s.clear_history(cx))
                                    }
                                })
                            }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .min_w_0()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_w(px(HISTORY_SEARCH_MIN_W))
                        .child(
                            ui.field_frame().min_w_0().child(
                                Input::new(&this.inp.history_search)
                                    .appearance(false)
                                    .bordered(false),
                            ),
                        ),
                )
                .child(filter_button(
                    this,
                    ui,
                    "f-project",
                    project_label,
                    s.history_project.is_some(),
                    Pop::HistoryProject,
                    cx,
                ))
                .child(filter_button(
                    this,
                    ui,
                    "f-model",
                    model_label,
                    s.history_model.is_some(),
                    Pop::HistoryModel,
                    cx,
                ))
                .when(any_filter, |d| {
                    d.child(
                        ui.btn_ghost(
                            "f-clear",
                            ui.l.t("ui.clear_filters"),
                            this.focus.get("f-clear", cx),
                        )
                        .flex_none()
                        .on_activate(cx, |this, window, cx| {
                            this.inp
                                .history_search
                                .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                            this.st.update(cx, |s, cx| {
                                s.history_query.clear();
                                s.history_project = None;
                                s.history_model = None;
                                s.search_history(cx);
                            });
                        }),
                    )
                }),
        )
        .when_some(s.pending_history_clear.as_ref(), |d, pending| {
            d.child(undo_clear_banner(this, ui, pending, cx))
        })
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(px(16.))
                .child(
                    ui.card()
                        .w(px(list_w))
                        .flex_none()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id("hist-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .when(s.history.is_empty(), |d| {
                                    d.child(empty_state(this, ui, s, cx))
                                })
                                .children(
                                    s.history
                                        .iter()
                                        .enumerate()
                                        .map(|(i, e)| row(this, ui, s, i, e, cx)),
                                )
                                .when_some(load_more_error.clone(), |d, msg| {
                                    d.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_start()
                                            .gap(px(6.))
                                            .m(px(10.))
                                            .p(px(10.))
                                            .rounded(px(RADIUS_MD))
                                            .border_1()
                                            .border_color(p.danger())
                                            .bg(p.danger_tint())
                                            .child(
                                                ui.label(ui.l.t("ui.history_load_more_error"))
                                                    .text_color(p.danger()),
                                            )
                                            .child(ui.micro(msg).text_color(p.text2()))
                                            .child(
                                                ui.btn_secondary(
                                                    "h-retry-more",
                                                    ui.l.t("ui.retry"),
                                                    this.focus.get("h-retry-more", cx),
                                                )
                                                .on_activate(cx, |this, _w, cx| {
                                                    this.st.update(cx, |s, cx| s.retry_history(cx));
                                                }),
                                            ),
                                    )
                                })
                                .when(s.history_has_more && load_more_error.is_none(), |d| {
                                    let loading = s.history_loading_more;
                                    let label = if loading {
                                        ui.l.t("ui.loading_more")
                                    } else {
                                        ui.l.t("ui.load_more")
                                    };
                                    d.child(
                                        div().flex().justify_center().p(px(10.)).child(
                                            ui.btn_secondary_state(
                                                "h-load-more",
                                                label,
                                                !loading,
                                                this.focus.get("h-load-more", cx),
                                            )
                                            .when(
                                                !loading,
                                                |b| {
                                                    b.on_activate(cx, |this, _w, cx| {
                                                        this.st.update(cx, |s, cx| {
                                                            s.load_more_history(cx)
                                                        })
                                                    })
                                                },
                                            ),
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
                        .when_some(selected_detail, |d, e| d.child(detail(this, ui, e, cx)))
                        .when(selected_detail.is_none(), |d| {
                            let msg = if loading_detail {
                                ui.l.t("ui.loading")
                            } else {
                                ui.l.t("ui.history_pick")
                            };
                            d.flex()
                                .items_center()
                                .justify_center()
                                .child(ui.body_sm(msg).text_color(p.muted()))
                        }),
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

    #[test]
    fn clear_confirm_key_and_scope_change_with_filters_and_count() {
        let all = Query::default();
        let proj = Query {
            project: Some("c:/work/app".into()),
            ..Default::default()
        };
        let model = Query {
            model: Some("gpt-4.1-mini".into()),
            ..Default::default()
        };
        let both = Query {
            text: Some("login".into()),
            project: Some("c:/work/app".into()),
            ..Default::default()
        };

        assert_ne!(clear_confirm_key(&all, 5), clear_confirm_key(&proj, 5));
        assert_ne!(clear_confirm_key(&proj, 5), clear_confirm_key(&proj, 4));
        assert_eq!(clear_scope_name(&all, "None", "filtered"), None);
        assert_eq!(
            clear_scope_name(&proj, "None", "filtered").as_deref(),
            Some("app")
        );
        assert_eq!(
            clear_scope_name(&model, "None", "filtered").as_deref(),
            Some("gpt-4.1-mini")
        );
        assert_eq!(
            clear_scope_name(&both, "None", "filtered").as_deref(),
            Some("filtered")
        );
    }

    #[test]
    fn toolbar_budget_fits_search_and_two_capped_filters_at_min_workbench_width() {
        let inner_w = crate::theme::WORKBENCH_MIN_SIZE.0 - crate::theme::SIDEBAR_WIDTH - 48.0;
        let single_row = HISTORY_SEARCH_MIN_W + 10.0 + HISTORY_FILTER_BUTTON_MAX_W * 2.0 + 10.0;
        assert!(
            single_row <= inner_w,
            "toolbar search + 2 capped filters ({single_row}px) exceeds inner width ({inner_w}px)"
        );
    }
}
