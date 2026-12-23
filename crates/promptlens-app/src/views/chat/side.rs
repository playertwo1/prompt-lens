//! Coluna de conversas (ou de decisões, durante uma entrevista).

use super::model::{InterviewView, group_list, matches_query, row_state_key};
use super::panels::Panel;
use super::{area, eid, focus_composer, interview};
use crate::app::PromptLens;
use crate::state::{AppState, ago};
use crate::theme::RADIUS_SM;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{Context, Div, ParentElement, Styled, div, prelude::*, px};
use gpui_component::input::Input;
use promptlens_core::agent_chat::Summary;
use promptlens_core::agent_hub::AgentHub;
use std::sync::Arc;

/// Refaz o resultado da busca; só roda quando a pessoa digita.
pub(super) fn search(this: &mut PromptLens, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let query = this.areas.chat.search.read(cx).value().to_string();
    this.areas.chat.hits = (!query.trim().is_empty()).then(|| {
        hub.chat()
            .list()
            .into_iter()
            .filter(|row| {
                let turns = hub.chat().get(&row.id).map(|c| c.turns).unwrap_or_default();
                matches_query(&query, &row.title, turns.iter().map(|t| t.text.as_str()))
            })
            .map(|row| row.id)
            .collect()
    });
    cx.notify();
}

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &Arc<AgentHub>,
    cx: &Context<PromptLens>,
) -> Div {
    let v = &this.areas.chat;
    let current = hub.chat().current_id();
    if v.panel == Panel::None
        && v.interview_view != InterviewView::Messages
        && !v.show_history
        && let Some(record) = current
            .as_deref()
            .and_then(|id| hub.skill(id).ok())
            .and_then(|state| state.interview)
    {
        return interview::side(this, ui, &record, cx).child(area::project_context(ui, s));
    }
    let list = hub.chat().list();
    let project = s.project_key();
    let (here, other) = group_list(&list, project.as_deref(), v.archived, v.hits.as_ref());
    let empty = here.is_empty() && other.is_empty();
    let subtitle = ui.l.f(
        if v.archived {
            "ui.chat_side_archived"
        } else {
            "ui.chat_side_recent"
        },
        &[("project", &s.project_name())],
    );
    let group = |key: &'static str, rows: Vec<&Summary>| {
        let mut col = div().flex().flex_col().gap(px(6.));
        if !rows.is_empty() {
            col = col.child(ui.micro(ui.l.t(key)).pt(px(8.)).text_color(ui.p.muted()));
        }
        col.children(
            rows.into_iter()
                .map(|row| item(this, ui, row, current.as_deref() == Some(&row.id), cx)),
        )
    };
    let empty_key = if v.hits.is_some() {
        "ui.chat_search_empty"
    } else if v.archived {
        "ui.chat_archived_empty"
    } else {
        "ui.chat_list_empty"
    };
    let history_key = if s.prefs.agent_history {
        "ui.chat_history_on"
    } else {
        "ui.chat_history_off"
    };
    let archived_key = if v.archived {
        "ui.chat_show_recent"
    } else {
        "ui.chat_show_archived"
    };
    div()
        .child(area::side_header(ui, ui.l.t("ui.chat_title"), subtitle))
        .child(
            ui.field_frame()
                .child(Input::new(&v.search).appearance(false).bordered(false)),
        )
        .child(
            area::side_action(
                ui,
                "chat-new",
                ui.l.t("ui.chat_new"),
                this.focus.get("chat-new", cx),
            )
            .on_activate(cx, |this, window, cx| {
                if this.new_chat(false, window, cx).is_some() {
                    super::sync(this, window, cx);
                    focus_composer(this, window, cx);
                }
            }),
        )
        .child(
            area::side_action(
                ui,
                "chat-new-private",
                ui.l.t("ui.chat_new_private"),
                this.focus.get("chat-new-private", cx),
            )
            .on_activate(cx, |this, window, cx| {
                if this.new_chat(true, window, cx).is_some() {
                    super::sync(this, window, cx);
                    focus_composer(this, window, cx);
                }
            }),
        )
        .when(
            v.show_history && v.interview_view != InterviewView::Messages,
            |d| {
                d.child(
                    area::side_action(
                        ui,
                        "chat-show-decisions",
                        ui.l.t("ui.chat_see_decisions"),
                        this.focus.get("chat-show-decisions", cx),
                    )
                    .on_activate(cx, |this, _, cx| {
                        this.areas.chat.show_history = false;
                        cx.notify();
                    }),
                )
            },
        )
        .child(group("ui.chat_group_here", here))
        .child(group("ui.chat_group_other", other))
        .when(empty, |d| d.child(ui.body_sm(ui.l.t(empty_key))))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .pt(px(8.))
                .child(
                    ui.btn_ghost(
                        "chat-archived",
                        ui.l.t(archived_key),
                        this.focus.get("chat-archived", cx),
                    )
                    .on_activate(cx, |this, _, cx| {
                        this.areas.chat.archived = !this.areas.chat.archived;
                        cx.notify();
                    }),
                )
                .child(
                    ui.btn_ghost(
                        "chat-history",
                        ui.l.t(history_key),
                        this.focus.get("chat-history", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        super::panels::open_settings(this, window, cx);
                    }),
                ),
        )
        .child(area::project_context(ui, s))
}

fn item(
    this: &PromptLens,
    ui: &Ui,
    row: &Summary,
    active: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let id = row.id.clone();
    let title = if row.title.is_empty() {
        ui.l.t("ui.chat_untitled").to_string()
    } else {
        row.title.clone()
    };
    let mut facts = vec![ui.l.t(row_state_key(row.last_state)).to_string()];
    if row.private {
        facts.insert(0, ui.l.t("ui.chat_private").to_string());
    }
    if row.pinned {
        facts.insert(0, ui.l.t("ui.chat_pinned").to_string());
    }
    facts.push(ago(ui.l.lang(), row.updated_ms));
    let glyph = if row.pinned {
        "★"
    } else if row.private {
        "◌"
    } else {
        "◈"
    };
    let color = if active { p.primary() } else { p.text() };
    div()
        .id(eid(format!("chat:{}", row.id)))
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(if active { p.primary_tint() } else { p.border() })
        .when(active, |d| d.bg(p.primary_tint()))
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(this.focus.get(format!("chat:{}", row.id), cx), p)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ui.label(glyph).flex_none().text_color(color))
                .child(
                    ui.label(title)
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(color),
                )
                .child(
                    ui.label(if active { "●" } else { "›" })
                        .flex_none()
                        .text_color(color),
                ),
        )
        .child(ui.micro(facts.join(" · ")).truncate().text_color(p.muted()))
        .on_activate(cx, move |this, window, cx| {
            this.areas.chat.panel = Panel::None;
            this.open_chat(&id, window, cx);
        })
}
