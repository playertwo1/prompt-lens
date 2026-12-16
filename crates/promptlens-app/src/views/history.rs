//! Aba **Histórico** (T6): busca FTS5 ao vivo, filtros por projeto/modelo e detalhe.

use crate::app::Pop;
use crate::app::PromptLens;
use crate::state::{
    AppState, HISTORY_PREVIEW_MAX_CHARS, HistoryEmptyState, HistoryError, PendingHistoryClear, Tab,
    ago,
};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO};
use crate::views::improve::comparison;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, HighlightStyle, IntoElement, KeyDownEvent, ListOffset, ListState,
    ParentElement, SharedString, Styled, StyledText, div, list, prelude::*, px,
};
use gpui_component::input::Input;
use promptlens_core::storage::history::{Entry, EntrySummary, Query};

pub(crate) fn short(text: &str, max: usize) -> String {
    let mut out = String::with_capacity(max.min(text.len()).min(256) + 3);
    let mut count = 0usize;
    let mut pending_space = false;
    let mut has_token = false;

    for ch in text.chars() {
        if ch.is_whitespace() {
            if has_token {
                pending_space = true;
            }
            continue;
        }

        if pending_space {
            if count == max {
                out.push('…');
                return out;
            }
            out.push(' ');
            count += 1;
            pending_space = false;
        }

        if count == max {
            out.push('…');
            return out;
        }

        out.push(ch);
        count += 1;
        has_token = true;
    }

    out
}

pub(crate) fn project_name(path: &Option<String>, none: &str) -> String {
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

fn reveal_history_item(list_state: &ListState, next_ix: usize) {
    if list_state.bounds_for_item(next_ix).is_some()
        || next_ix <= list_state.logical_scroll_top().item_ix
    {
        list_state.scroll_to_reveal_item(next_ix);
    } else {
        list_state.scroll_to(ListOffset {
            item_ix: next_ix,
            offset_in_item: px(0.),
        });
    }
}

const HISTORY_SEARCH_MIN_W: f32 = 200.0;
const HISTORY_FILTER_BUTTON_MAX_W: f32 = 180.0;

fn clear_confirm_key(query: &Query, count: i64) -> String {
    format!(
        "h-clear:{}:{}:{}:{}:{}:{}",
        query.text.as_deref().unwrap_or(""),
        query.project.as_deref().unwrap_or(""),
        query.model.as_deref().unwrap_or(""),
        query.style.as_deref().unwrap_or(""),
        u8::from(query.pinned_only),
        count
    )
}

fn clear_scope_name(query: &Query, none: &str, filtered_label: &str) -> Option<String> {
    if !query.has_filters() {
        return None;
    }
    if query.text.is_none()
        && query.model.is_none()
        && query.style.is_none()
        && !query.pinned_only
        && query.project.is_some()
    {
        return Some(short(&project_name(&query.project, none), 18));
    }
    if query.text.is_none()
        && query.project.is_none()
        && query.style.is_none()
        && !query.pinned_only
        && let Some(model) = query.model.as_deref()
    {
        return Some(short(model, 18));
    }
    if query.text.is_none()
        && query.project.is_none()
        && query.model.is_none()
        && !query.pinned_only
        && let Some(style) = query.style.as_deref()
    {
        return Some(short(style, 18));
    }
    Some(filtered_label.to_string())
}

fn export_home_dir() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
}

fn detail_pane_width(viewport_w: f32, list_w: f32) -> f32 {
    // 48px outer padding (24 * 2) + 16px split gap = 64px.
    (viewport_w - crate::theme::SIDEBAR_WIDTH - list_w - 64.0).max(0.0)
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
                        s.history_style = None;
                        s.history_pinned_only = false;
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
        .on_activate_at(cx, move |this, anchor, window, cx| {
            this.open_pop_at(pop, anchor, window, cx);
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
    let (project_label, preview, model, pinned) = match s.history_rows.get(i) {
        Some(meta) => (
            meta.project_label.clone(),
            meta.preview.clone(),
            meta.model.clone(),
            meta.pinned,
        ),
        None => (
            SharedString::from(project_name(&e.project, &ui.l.t("ui.no_project_short"))),
            SharedString::from(short(&e.original_preview, HISTORY_PREVIEW_MAX_CHARS)),
            SharedString::from(e.model.clone()),
            e.pinned,
        ),
    };
    let focus_key = format!("hist:{id}");
    let focus = this.focus.get(focus_key, cx);
    let click_focus = focus.clone();
    div()
        .id(("hist", i))
        .w_full()
        .flex()
        .flex_col()
        .gap(px(3.))
        .px(px(14.))
        .py(px(10.))
        .border_b_1()
        .border_color(p.border())
        .cursor_pointer()
        .when(selected, |d| {
            d.bg(p.primary_tint())
                .border_l_2()
                .border_color(p.primary())
        })
        .when(!selected, |d| d.hover(|d| d.bg(p.hover())))
        .focusable_ring(focus, p)
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .min_w_0()
                        .when(pinned, |d| d.child(ui.micro("★").text_color(p.primary())))
                        .child(ui.micro(project_label).truncate().text_color(p.primary())),
                )
                .child(
                    ui.micro(ago(ui.l.lang(), e.created_ms))
                        .flex_none()
                        .text_color(p.muted()),
                ),
        )
        .child(ui.label(preview).text_color(p.text()))
        .child(ui.mono(model, TEXT_MICRO).text_color(p.muted()))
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
                    let target = {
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
                            Some((next, s.history[next].id))
                        }
                    };
                    if let Some((next_ix, next_id)) = target {
                        cx.stop_propagation();
                        this.st.update(cx, |s, cx| {
                            reveal_history_item(&s.history_list, next_ix);
                            s.select_history(Some(next_id), cx);
                        });
                        let handle = this.focus.get(format!("hist:{next_id}"), cx);
                        handle.focus(window, cx);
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

fn load_more_row(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let load_more_error = match s.history_error.as_ref() {
        Some(HistoryError::LoadMore(msg)) => Some(msg.clone()),
        _ => None,
    };
    if let Some(msg) = load_more_error {
        return div()
            .w_full()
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
            )
            .into_any_element();
    }
    let loading = s.history_loading_more;
    let label = if loading {
        ui.l.t("ui.loading_more")
    } else {
        ui.l.t("ui.load_more")
    };
    div()
        .w_full()
        .flex()
        .justify_center()
        .p(px(10.))
        .child(
            ui.btn_secondary_state(
                "h-load-more",
                label,
                !loading,
                this.focus.get("h-load-more", cx),
            )
            .when(!loading, |b| {
                b.on_activate(cx, |this, _w, cx| {
                    this.st.update(cx, |s, cx| s.load_more_history(cx))
                })
            }),
        )
        .into_any_element()
}

fn detail_error(
    this: &PromptLens,
    ui: &Ui,
    id: i64,
    error: &str,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let detail_msg = (!error.trim().is_empty()).then(|| error.to_string());
    div()
        .w_full()
        .max_w(px(384.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.alpha(p.danger, 0x4D))
        .bg(p.danger_tint())
        .px(px(24.))
        .py(px(20.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .child(
            ui.headline_md(ui.l.t("ui.history_detail_error_title"))
                .text_color(p.danger())
                .text_center(),
        )
        .child(
            ui.body_sm(ui.l.t("ui.history_detail_error_desc"))
                .text_color(p.text2())
                .text_center(),
        )
        .when_some(detail_msg, |d, msg| {
            d.child(ui.micro(msg).text_color(p.muted()).text_center())
        })
        .child(
            div().pt(px(4.)).child(
                ui.btn_secondary(
                    "h-detail-retry",
                    ui.l.t("ui.retry"),
                    this.focus.get("h-detail-retry", cx),
                )
                .on_activate(cx, move |this, _w, cx| {
                    this.st.update(cx, |s, cx| s.select_history(Some(id), cx));
                }),
            ),
        )
        .into_any_element()
}

fn detail_diff_view(this: &PromptLens, ui: &Ui, e: &Entry, detail_w: f32) -> AnyElement {
    let p = ui.p;
    let diff = this.cached_diff(&e.original, &e.enhanced);
    let edits = &diff.edits;
    let stack_sides = comparison::should_stack_sides(detail_w);

    let side = |new: bool, value: &str| {
        let color = if new { p.success() } else { p.danger() };
        let marks: Vec<_> = edits
            .iter()
            .map(|(a, b)| if new { b } else { a })
            .filter(|r| !r.is_empty())
            .map(|r| {
                (
                    r.clone(),
                    HighlightStyle {
                        color: Some(color.into()),
                        background_color: Some(color.opacity(0.12).into()),
                        ..Default::default()
                    },
                )
            })
            .collect();
        ui.card()
            .when(!stack_sides, |d| d.flex_1())
            .when(stack_sides, |d| d.w_full())
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .child(
                div()
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(p.border())
                    .child(
                        ui.label(if new {
                            format!("+ {}", ui.l.t("ui.improved"))
                        } else {
                            format!("− {}", ui.l.t("ui.original"))
                        })
                        .text_color(color),
                    ),
            )
            .child(div().child(StyledText::new(value.to_owned()).with_highlights(marks)))
    };

    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .when(diff.truncated_large, |d| {
            d.child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(p.warning())
                    .bg(p.warning_tint())
                    .child(
                        ui.micro(ui.l.t("ui.large_diff_notice"))
                            .text_color(p.warning()),
                    ),
            )
        })
        .child(
            div()
                .flex()
                .when(stack_sides, |d| d.flex_col())
                .gap(px(10.))
                .child(side(false, &e.original))
                .child(side(true, &e.enhanced)),
        )
        .into_any_element()
}

fn detail(
    this: &PromptLens,
    ui: &Ui,
    e: &Entry,
    detail_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let id = e.id;
    let pinned = e.pinned;
    let style_badge = (!e.style.trim().is_empty()).then(|| e.style.clone());
    let original = e.original.clone();
    let enhanced = e.enhanced.clone();
    let reuse = e.original.clone();
    let copy = e.enhanced.clone();
    let paste = e.enhanced.clone();
    let quick_text = e.enhanced.clone();
    let export_entry = e.clone();
    let diff_mode = this.history_diff;

    let pin_label = if pinned {
        format!("★ {}", ui.l.t("ui.history_pinned"))
    } else {
        format!("★ {}", ui.l.t("ui.history_pin"))
    };

    let pin_btn = div()
        .id("h-pin")
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(if pinned { p.primary() } else { p.border() })
        .bg(if pinned { p.primary_tint() } else { p.card() })
        .cursor_pointer()
        .hover(move |d| d.bg(if pinned { p.primary_tint() } else { p.hover() }))
        .focusable_ring(this.focus.get("h-pin", cx), p)
        .child(
            ui.label(pin_label)
                .text_color(if pinned { p.primary() } else { p.text2() }),
        )
        .on_activate(cx, move |this, _w, cx| {
            this.st
                .update(cx, |s, cx| s.set_history_pinned(id, !pinned, cx));
        });

    let view_toggle = div()
        .flex()
        .items_center()
        .p(px(2.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(
            div()
                .id("h-view-cards")
                .px(px(8.))
                .py(px(3.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .when(!diff_mode, |d| d.bg(p.hover()))
                .focusable_ring(this.focus.get("h-view-cards", cx), p)
                .child(
                    ui.micro(ui.l.t("ui.history_cards"))
                        .text_color(if !diff_mode { p.text() } else { p.muted() }),
                )
                .on_activate(cx, |this, _w, cx| {
                    if this.history_diff {
                        this.history_diff = false;
                        cx.notify();
                    }
                }),
        )
        .child(
            div()
                .id("h-view-diff")
                .px(px(8.))
                .py(px(3.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .when(diff_mode, |d| d.bg(p.hover()))
                .focusable_ring(this.focus.get("h-view-diff", cx), p)
                .child(ui.micro(ui.l.t("ui.compare")).text_color(if diff_mode {
                    p.text()
                } else {
                    p.muted()
                }))
                .on_activate(cx, |this, _w, cx| {
                    if !this.history_diff {
                        this.history_diff = true;
                        cx.notify();
                    }
                }),
        );

    let body = if diff_mode {
        detail_diff_view(this, ui, e, detail_w)
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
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
            .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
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
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(ui.status_badge(p.text2(), p.hover(), e.model.clone()))
                        .when_some(style_badge, |d, style| {
                            d.child(ui.status_badge(p.text2(), p.hover(), style))
                        })
                        .child(
                            ui.micro(format!("{} ms", e.duration_ms))
                                .text_color(p.muted()),
                        )
                        .child(
                            ui.micro(ago(ui.l.lang(), e.created_ms))
                                .text_color(p.muted()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(pin_btn)
                        .child(view_toggle),
                ),
        )
        .child(body)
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
                .child(
                    ui.btn_secondary(
                        "h-save-quick",
                        ui.l.t("ui.save_quick_prompt"),
                        this.focus.get("h-save-quick", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        this.set_tab(Tab::Quick, window, cx);
                        this.edit_quick(None, None, window, cx);
                        this.inp
                            .quick_text
                            .update(cx, |i, cx| i.set_value(quick_text.clone(), window, cx));
                    }),
                )
                .child(
                    ui.btn_secondary(
                        "h-export-item",
                        ui.l.t("ui.history_export_item"),
                        this.focus.get("h-export-item", cx),
                    )
                    .on_activate(cx, move |_this, _w, cx| {
                        let entry = export_entry.clone();
                        let suggested = format!("promptlens-prompt-{id}.md");
                        let home = export_home_dir();
                        let rx = cx.prompt_for_new_path(&home, Some(&suggested));
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(path))) = rx.await {
                                let _ = this.update(cx, |this, cx| {
                                    this.st.update(cx, |s, cx| {
                                        s.export_history_entry(entry, path, cx)
                                    });
                                });
                            }
                        })
                        .detach();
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
    let style_label = s
        .history_style
        .clone()
        .unwrap_or_else(|| ui.l.t("ui.all_styles").to_string());
    let pinned_only = s.history_pinned_only;
    let detail_w = detail_pane_width(viewport_w, list_w);
    let selected_detail = s
        .history_detail
        .as_ref()
        .filter(|e| Some(e.id) == s.history_selected);
    let selected_detail_error = s
        .history_detail_error
        .as_ref()
        .filter(|(id, _)| Some(*id) == s.history_selected)
        .map(|(id, msg)| (*id, msg.as_str()));
    let loading_detail = s.history_selected.is_some()
        && selected_detail.is_none()
        && selected_detail_error.is_none();
    let query = s.current_history_query();
    let any_filter = query.has_filters();
    let scoped_count = s.scoped_history_count();
    let export_enabled =
        scoped_count > 0 && !matches!(s.history_error, Some(HistoryError::Search(_)));
    let clear_enabled = scoped_count > 0
        && !s.history_pinned_only
        && !matches!(s.history_error, Some(HistoryError::Search(_)));
    let clear_key = clear_confirm_key(&query, scoped_count);
    let clear_label = if any_filter {
        ui.l.t("ui.clear_filtered")
    } else {
        ui.l.t("ui.clear_history")
    };
    let clear_armed_text = clear_armed_label(ui, &query, scoped_count);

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
                            ui.btn_secondary_state(
                                "h-export",
                                ui.l.t("ui.history_export"),
                                export_enabled,
                                this.focus.get("h-export", cx),
                            )
                            .when(export_enabled, |b| {
                                b.on_activate(cx, |_this, _w, cx| {
                                    let home = export_home_dir();
                                    let rx = cx
                                        .prompt_for_new_path(&home, Some("promptlens-history.md"));
                                    cx.spawn(async move |this, cx| {
                                        if let Ok(Ok(Some(path))) = rx.await {
                                            let _ = this.update(cx, |this, cx| {
                                                this.st
                                                    .update(cx, |s, cx| s.export_history(path, cx));
                                            });
                                        }
                                    })
                                    .detach();
                                })
                            }),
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
                .child(filter_button(
                    this,
                    ui,
                    "f-style",
                    style_label,
                    s.history_style.is_some(),
                    Pop::HistoryStyle,
                    cx,
                ))
                .child(
                    div()
                        .id("f-pinned")
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(if pinned_only { p.primary() } else { p.border() })
                        .bg(if pinned_only {
                            p.primary_tint()
                        } else {
                            p.card()
                        })
                        .cursor_pointer()
                        .hover(move |d| {
                            d.bg(if pinned_only {
                                p.primary_tint()
                            } else {
                                p.hover()
                            })
                        })
                        .focusable_ring(this.focus.get("f-pinned", cx), p)
                        .child(
                            ui.label(format!("★ {}", ui.l.t("ui.history_pinned_filter")))
                                .text_color(if pinned_only { p.primary() } else { p.text2() }),
                        )
                        .on_activate(cx, |this, _w, cx| {
                            this.st.update(cx, |s, cx| {
                                s.history_pinned_only = !s.history_pinned_only;
                                s.search_history(cx);
                            });
                        }),
                )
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
                                s.history_style = None;
                                s.history_pinned_only = false;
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
                        .child(if s.history.is_empty() && !s.history_has_more {
                            div()
                                .id("hist-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(empty_state(this, ui, s, cx))
                                .into_any_element()
                        } else {
                            let view = cx.entity().downgrade();
                            let list_ui = ui.clone();
                            div()
                                .id("hist-scroll")
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .child(
                                    list(s.history_list.clone(), move |ix, _window, cx| {
                                        let Some(view) = view.upgrade() else {
                                            return div().into_any_element();
                                        };
                                        view.update(cx, |this, cx| {
                                            let s = this.st.read(cx);
                                            if let Some(entry) = s.history.get(ix) {
                                                row(this, &list_ui, s, ix, entry, cx)
                                                    .into_any_element()
                                            } else if ix == s.history.len() && s.history_has_more {
                                                load_more_row(this, &list_ui, s, cx)
                                                    .into_any_element()
                                            } else {
                                                div().into_any_element()
                                            }
                                        })
                                    })
                                    .flex_1()
                                    .w_full()
                                    .min_h_0(),
                                )
                                .into_any_element()
                        }),
                )
                .child(
                    div()
                        .id("hist-detail")
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .overflow_y_scroll()
                        .when_some(selected_detail, |d, e| {
                            d.child(detail(this, ui, e, detail_w, cx))
                        })
                        .when(selected_detail.is_none(), |d| {
                            if let Some((id, err_msg)) = selected_detail_error {
                                d.flex()
                                    .items_center()
                                    .justify_center()
                                    .p(px(24.))
                                    .child(detail_error(this, ui, id, err_msg, cx))
                            } else {
                                let msg = if loading_detail {
                                    ui.l.t("ui.loading")
                                } else {
                                    ui.l.t("ui.history_pick")
                                };
                                d.flex()
                                    .items_center()
                                    .justify_center()
                                    .child(ui.body_sm(msg).text_color(p.muted()))
                            }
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

    fn reference_short(text: &str, max: usize) -> String {
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if flat.chars().count() <= max {
            flat
        } else {
            format!("{}…", flat.chars().take(max).collect::<String>())
        }
    }

    #[test]
    fn short_matches_reference_for_empty_ascii_whitespace_and_unicode() {
        let samples = [
            "",
            "   \t\r\n  ",
            "hello",
            "hello   ",
            "  hello   world  ",
            "hello\n\tworld\u{00A0}again",
            "ação 🚀 café   com\tleite",
            "日本語のテキスト テスト 文字列",
            "a b c d e f",
        ];
        for sample in samples {
            for max in [0, 1, 2, 4, 5, 6, 10, 11, 12, 90] {
                assert_eq!(
                    short(sample, max),
                    reference_short(sample, max),
                    "mismatch for sample={sample:?} max={max}"
                );
            }
        }
    }

    #[test]
    fn short_handles_very_long_prompt_within_bounded_output() {
        let long = "word ".repeat(40_000);
        let got = short(&long, HISTORY_PREVIEW_MAX_CHARS);
        assert_eq!(got.chars().count(), HISTORY_PREVIEW_MAX_CHARS + 1);
        assert!(got.ends_with('…'));
        assert_eq!(
            got,
            reference_short(&long[..1024], HISTORY_PREVIEW_MAX_CHARS)
        );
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
    fn virtualized_list_item_bounds_and_scroll_to_reveal_target() {
        let mk = |id| EntrySummary {
            id,
            created_ms: id,
            project: Some("/workspace/demo".into()),
            model: "gpt-4o".into(),
            style: "balanced".into(),
            original_preview: format!("Prompt #{id} {}", "alpha ".repeat(50)),
            pinned: false,
        };
        let mut state = AppState::new();
        let entries: Vec<EntrySummary> = (0..1_000).map(mk).collect();
        state.replace_history_page(entries, true);

        assert_eq!(state.history.len(), 1_000);
        assert_eq!(state.history_rows.len(), 1_000);
        assert_eq!(state.history_list.item_count(), 1_001);

        reveal_history_item(&state.history_list, 999);
        assert_eq!(state.history_list.logical_scroll_top().item_ix, 999);

        reveal_history_item(&state.history_list, 0);
        assert_eq!(state.history_list.logical_scroll_top().item_ix, 0);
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

    #[test]
    fn clear_confirm_key_and_scope_include_style_and_pinned_filters() {
        let style = Query {
            style: Some("concise".into()),
            ..Default::default()
        };
        let pinned = Query {
            pinned_only: true,
            ..Default::default()
        };
        assert_ne!(
            clear_confirm_key(&Query::default(), 3),
            clear_confirm_key(&style, 3)
        );
        assert_ne!(
            clear_confirm_key(&Query::default(), 3),
            clear_confirm_key(&pinned, 3)
        );
        assert_eq!(
            clear_scope_name(&style, "None", "filtered").as_deref(),
            Some("concise")
        );
        assert_eq!(
            clear_scope_name(&pinned, "None", "filtered").as_deref(),
            Some("filtered")
        );
    }

    #[test]
    fn detail_pane_width_stacks_diff_below_breakpoint() {
        let narrow = detail_pane_width(960.0, 360.0);
        assert!(comparison::should_stack_sides(narrow));
        let wide = detail_pane_width(1280.0, 360.0);
        assert!(!comparison::should_stack_sides(wide));
    }
}
