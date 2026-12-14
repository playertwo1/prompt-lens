//! Aba **Histórico** (T6): busca FTS5 ao vivo, filtros por projeto/modelo e detalhe.

use crate::app::Pop;
use crate::app::PromptLens;
use crate::state::{AppState, HISTORY_PREVIEW_MAX_CHARS, Tab, ago};
use crate::theme::{RADIUS_SM, TEXT_MICRO};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, IntoElement, KeyDownEvent, ListOffset, ListState, ParentElement,
    SharedString, Styled, div, list, prelude::*, px,
};
use gpui_component::input::Input;
use promptlens_core::storage::history::{Entry, EntrySummary};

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
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .max_w(px(180.))
        .min_w_0()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(if active { p.primary() } else { p.border() })
        .bg(if active { p.primary_tint() } else { p.card() })
        .cursor_pointer()
        .hover(move |d| d.bg(if active { p.primary_tint() } else { p.hover() }))
        .focusable_ring(this.focus.get(id, cx), p)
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
    let (project_label, preview, model) = match s.history_rows.get(i) {
        Some(meta) => (
            meta.project_label.clone(),
            meta.preview.clone(),
            meta.model.clone(),
        ),
        None => (
            SharedString::from(project_name(&e.project, &ui.l.t("ui.no_project_short"))),
            SharedString::from(short(&e.original_preview, HISTORY_PREVIEW_MAX_CHARS)),
            SharedString::from(e.model.clone()),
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
        .when(selected, |d| d.bg(p.primary_tint()))
        .when(!selected, |d| d.hover(|d| d.bg(p.hover())))
        .focusable_ring(focus, p)
        .child(
            div()
                .flex()
                .justify_between()
                .child(ui.micro(project_label).text_color(p.primary()))
                .child(
                    ui.micro(ago(ui.l.lang(), e.created_ms))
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

fn load_more_row(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let loading = s.history_loading_more;
    let label = if loading {
        ui.l.t("ui.loading_more")
    } else {
        ui.l.t("ui.load_more")
    };
    div().w_full().flex().justify_center().p(px(10.)).child(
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
                                this.focus.get("h-clear", cx),
                            )
                            .on_activate(cx, |this, _w, cx| {
                                if this.confirm_click("h-clear", cx) {
                                    this.st.update(cx, |s, cx| s.clear_history(cx))
                                }
                            }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.))
                .child(
                    div().flex_1().min_w(px(180.)).child(
                        ui.field_frame().child(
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
                                .child(
                                    div()
                                        .p(px(16.))
                                        .child(ui.body_sm(ui.l.t("ui.history_empty"))),
                                )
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
    fn virtualized_list_item_bounds_and_scroll_to_reveal_target() {
        let mk = |id| EntrySummary {
            id,
            created_ms: id,
            project: Some("/workspace/demo".into()),
            model: "gpt-4o".into(),
            original_preview: format!("Prompt #{id} {}", "alpha ".repeat(50)),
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
}
