//! Coluna principal: cabeçalho, avisos, turnos e o campo de mensagem.

use super::model::{
    InterviewView, chat_error_key, needs_time_header, section_store_banner_key, turn_state_key,
};
use super::panels::{self, Panel};
use super::{area, eid, focus_composer, interview, send};
use crate::app::PromptLens;
use crate::markdown::render_block;
use crate::state::{AppState, Tab, ago};
use crate::theme::{RADIUS_LG, RADIUS_MD, TEXT_MICRO};
use crate::widgets::{KeyboardControl as _, Ui, reveal_input};
use gpui::{
    AnyElement, Context, Div, IntoElement, ParentElement, Styled, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, Textarea};
use promptlens_core::agent_chat::{Conversation, Turn, TurnState};
use promptlens_core::agent_hub::{AgentHub, HistoryHealth};
use promptlens_core::providers::ChatRole;
use promptlens_core::skills::protocol::{parse_reply, readable};
use promptlens_core::skills::sections::SectionApplyResult;
use promptlens_core::skills::session::{SkillError, SkillState};
use std::sync::Arc;

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &Arc<AgentHub>,
    conversation: Option<&Conversation>,
    cx: &Context<PromptLens>,
) -> (Div, Option<Div>) {
    let Some(c) = conversation else {
        return (empty(this, ui, s, hub, cx), None);
    };
    let state = hub.skill(&c.id);
    let locked = state.is_err();
    let state = state.unwrap_or_default();
    let interviewing =
        state.interview.is_some() && this.areas.chat.interview_view != InterviewView::Messages;
    let mut main = div()
        .child(header(this, ui, c, cx))
        .child(chips(this, ui, hub, c, &state, cx))
        .children(notices(this, ui, s, hub, c, locked, cx));
    if interviewing {
        main = main.child(interview::render(this, ui, hub, c, &state, cx));
        return (main, None);
    }
    if c.active_request().is_none()
        && let Some(card) = interview::version_choice_card(this, ui, hub, c, &state, cx)
    {
        main = main.child(card);
    }
    let mut previous = None;
    for (index, turn) in c.turns.iter().enumerate() {
        if needs_time_header(previous, turn.created_ms) {
            main = main.child(
                ui.micro(ago(ui.l.lang(), turn.created_ms))
                    .text_color(ui.p.muted()),
            );
        }
        previous = Some(turn.created_ms);
        let last = index + 1 == c.turns.len();
        main = main.child(turn_view(this, ui, c, turn, &state, last, cx));
    }
    if c.turns.is_empty() {
        main = main.child(ui.body_sm(ui.l.t("ui.chat_thread_empty")));
    }
    (main, Some(composer(this, ui, hub, c, &state, cx)))
}

fn empty(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &Arc<AgentHub>,
    cx: &Context<PromptLens>,
) -> Div {
    let mut main = div()
        .child(area::main_title(ui, ui.l.t("ui.chat_title")))
        .children(history_notices(ui, hub))
        .children(invite(this, ui, s, hub, cx));
    if s.agent_profile().is_none() {
        return main.child(ui.body_sm(ui.l.t("ui.chat_no_account"))).child(
            area::cta(
                ui,
                "chat-connect",
                ui.l.t("ui.chat_connect"),
                true,
                this.focus.get("chat-connect", cx),
            )
            .on_activate(cx, |this, window, cx| this.open_provider_setup(window, cx)),
        );
    }
    main = main.child(ui.body_sm(ui.l.t("ui.chat_empty_body")));
    main.child(
        area::cta(
            ui,
            "chat-first",
            ui.l.t("ui.chat_new"),
            true,
            this.focus.get("chat-first", cx),
        )
        .on_activate(cx, |this, window, cx| {
            if this.new_chat(false, window, cx).is_some() {
                super::sync(this, window, cx);
                focus_composer(this, window, cx);
            }
        }),
    )
}

fn header(this: &PromptLens, ui: &Ui, c: &Conversation, cx: &Context<PromptLens>) -> Div {
    let title = if c.title.is_empty() {
        ui.l.t("ui.chat_untitled").to_string()
    } else {
        c.title.clone()
    };
    let id = c.id.clone();
    let (pinned, archived) = (c.pinned, c.archived);
    let delete_key = format!("chat-delete:{}", c.id);
    let mut actions = div().flex().flex_wrap().items_center().gap(px(6.));
    if !c.is_private() {
        let pin_id = id.clone();
        actions = actions.child(
            ui.btn_ghost(
                "chat-pin",
                ui.l.t(if pinned {
                    "ui.chat_unpin"
                } else {
                    "ui.chat_pin"
                }),
                this.focus.get("chat-pin", cx),
            )
            .on_activate(cx, move |this, _, cx| {
                if let Some(hub) = this.agents(cx) {
                    let _ = hub.edit(|chat| chat.set_pinned(&pin_id, !pinned));
                }
            }),
        );
    }
    actions = actions.child(
        ui.btn_ghost(
            "chat-rename",
            ui.l.t("ui.chat_rename"),
            this.focus.get("chat-rename", cx),
        )
        .on_activate(cx, {
            let title = c.title.clone();
            move |this, window, cx| {
                this.areas.chat.renaming = true;
                let field = this.areas.chat.rename.clone();
                field.update(cx, |i, cx| {
                    i.set_value(title.clone(), window, cx);
                    i.focus(window, cx);
                });
                cx.notify();
            }
        }),
    );
    if !c.is_private() {
        let archive_id = id.clone();
        actions = actions.child(
            ui.btn_ghost(
                "chat-archive",
                ui.l.t(if archived {
                    "ui.chat_unarchive"
                } else {
                    "ui.chat_archive"
                }),
                this.focus.get("chat-archive", cx),
            )
            .on_activate(cx, move |this, _, cx| {
                if let Some(hub) = this.agents(cx) {
                    let _ = hub.edit(|chat| chat.set_archived(&archive_id, !archived));
                }
            }),
        );
    }
    actions = actions.child(
        ui.btn_confirm(
            "chat-delete",
            ui.l.t("ui.chat_delete"),
            this.is_armed(&delete_key),
            this.focus.get("chat-delete", cx),
        )
        .on_activate(cx, move |this, window, cx| {
            if this.confirm_click(&delete_key, cx) {
                delete(this, id.clone(), window, cx);
            }
        }),
    );
    let name: AnyElement = if this.areas.chat.renaming {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                ui.field_frame().flex_1().min_w_0().child(
                    Input::new(&this.areas.chat.rename)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .child(
                ui.btn_secondary(
                    "chat-rename-save",
                    ui.l.t("ui.chat_rename_save"),
                    this.focus.get("chat-rename-save", cx),
                )
                .on_activate(cx, save_rename),
            )
            .into_any_element()
    } else {
        ui.headline_md(title).truncate().into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(name)
        .child(actions)
        .child(ui.divider())
}

pub(super) fn save_rename(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if !this.areas.chat.renaming {
        return;
    }
    let (Some(hub), Some(id)) = (this.agents(cx), this.areas.chat.shown.clone()) else {
        return;
    };
    let title = this.areas.chat.rename.read(cx).value().to_string();
    match hub.edit(|chat| chat.rename(&id, &title)) {
        Ok(()) => {
            this.areas.chat.renaming = false;
            focus_composer(this, window, cx);
        }
        Err(error) => this.areas.chat.notice = Some((id, chat_error_key(error))),
    }
    cx.notify();
}

fn delete(this: &mut PromptLens, id: String, window: &mut Window, cx: &mut Context<PromptLens>) {
    this.run_agent(
        window,
        cx,
        |hub| async move {
            promptlens_core::runtime::shared()
                .spawn_blocking(move || hub.delete_conversation(&id))
                .await
                .unwrap_or(false)
        },
        |this, deleted, _, cx| {
            if !deleted {
                let msg = this.st.read(cx).l().t("ui.chat_delete_failed").to_string();
                this.st.update(cx, |s, cx| s.notify_user(msg, cx));
            }
        },
    );
}

fn chips(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    state: &SkillState,
    cx: &Context<PromptLens>,
) -> Div {
    let project = c
        .project_name
        .clone()
        .unwrap_or_else(|| ui.l.t("ui.chat_no_project").to_string());
    let target = format!("{} · {}", c.account_name, c.model_name);
    let mut row = div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(5.))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(ui.p.border())
                .child(ui.label("▣"))
                .child(ui.label(project)),
        )
        .child(
            area::chip(
                ui,
                "chat-switch",
                "⇄",
                target,
                false,
                this.focus.get("chat-switch", cx),
            )
            .max_w(px(320.))
            .on_activate(cx, panels::open_switch),
        );
    let skill_name = state.skill.as_ref().map(|r| {
        hub.catalog(|catalog| {
            catalog
                .find(&r.id)
                .map_or_else(|| r.id.clone(), |s| s.title(ui.l.lang()).to_string())
        })
    });
    match skill_name {
        Some(name) => {
            let label = if state.skill_once {
                ui.l.f("ui.chat_skill_once", &[("name", &name)])
            } else {
                name.clone()
            };
            let id = c.id.clone();
            row = row
                .child(
                    area::chip(
                        ui,
                        "chat-skill",
                        "⚡",
                        label,
                        true,
                        this.focus.get("chat-skill", cx),
                    )
                    .on_activate(cx, |this, window, cx| this.set_tab(Tab::Skills, window, cx)),
                )
                .child(
                    ui.btn_ghost(
                        "chat-skill-leave",
                        ui.l.f("ui.chat_skill_leave", &[("name", &name)]),
                        this.focus.get("chat-skill-leave", cx),
                    )
                    .on_activate(cx, move |this, _, cx| {
                        if let Some(hub) = this.agents(cx) {
                            let _ = hub.edit_skill(&id, |state, _| state.leave());
                            this.areas.chat.interview_view = InterviewView::Messages;
                        }
                    }),
                );
            if state.skill_pinned
                && let Some(r) = &state.skill
            {
                row = row.child(
                    ui.micro(ui.l.f(
                        "ui.chat_skill_version_pinned_badge",
                        &[("version", &r.version.to_string())],
                    ))
                    .text_color(ui.p.muted()),
                );
            }
            if hub.can_customize_section(&c.id) && c.active_request().is_none() {
                let customize_id = c.id.clone();
                row = row.child(
                    ui.btn_ghost(
                        "chat-section-customize",
                        ui.l.t("ui.section_customize_action"),
                        this.focus.get("chat-section-customize", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        panels::open_section_editor(this, &customize_id, window, cx);
                    }),
                );
            }
        }
        None => {
            row = row.child(
                area::chip(
                    ui,
                    "chat-skill",
                    "⚡",
                    ui.l.t("ui.chat_use_skill"),
                    false,
                    this.focus.get("chat-skill", cx),
                )
                .on_activate(cx, |this, window, cx| this.set_tab(Tab::Skills, window, cx)),
            );
        }
    }
    if state.interview.is_some() {
        let interviewing = this.areas.chat.interview_view != InterviewView::Messages;
        row = row.child(
            area::chip(
                ui,
                "chat-view",
                "☰",
                ui.l.t(if interviewing {
                    "ui.chat_show_messages"
                } else {
                    "ui.chat_show_interview"
                }),
                false,
                this.focus.get("chat-view", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                let next = if interviewing {
                    InterviewView::Messages
                } else {
                    InterviewView::Interview
                };
                super::show_view(this, next, window, cx);
            }),
        );
    }
    row.child(
        area::chip(
            ui,
            "chat-tools",
            "⚙",
            ui.l.t("ui.nav_tools"),
            false,
            this.focus.get("chat-tools", cx),
        )
        .on_activate(cx, |this, window, cx| this.set_tab(Tab::Tools, window, cx)),
    )
}

/// Avisos sobre o histórico guardado.
pub(super) fn history_notices(ui: &Ui, hub: &Arc<AgentHub>) -> Vec<Div> {
    let mut out = Vec::new();
    let health = match hub.history_health() {
        HistoryHealth::Off | HistoryHealth::Ready => None,
        HistoryHealth::Quarantined => Some("ui.chat_history_quarantined"),
        HistoryHealth::NewerVersion => Some("ui.chat_history_newer"),
        HistoryHealth::WriteFailed => Some("ui.chat_history_write_failed"),
    };
    out.extend(health.map(|key| area::notice(ui, ui.l.t(key))));
    let unreadable = hub.unreadable_conversations();
    if unreadable > 0 {
        out.push(area::notice(
            ui,
            ui.l.f(
                "ui.chat_history_unreadable",
                &[("n", &unreadable.to_string())],
            ),
        ));
    }
    out
}

/// Convite para guardar conversas, enquanto a pessoa não decidiu.
fn invite(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &Arc<AgentHub>,
    cx: &Context<PromptLens>,
) -> Option<Div> {
    if s.prefs.agent_history
        || this.areas.chat.invite_dismissed
        || hub.history_health() == HistoryHealth::NewerVersion
    {
        return None;
    }
    Some(
        area::panel(ui)
            .child(ui.title_md(ui.l.t("ui.chat_invite_title")))
            .child(ui.body_sm(ui.l.t("ui.chat_invite_body")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        ui.btn_primary(
                            "chat-invite-yes",
                            ui.l.t("ui.chat_keep"),
                            None,
                            this.focus.get("chat-invite-yes", cx),
                        )
                        .on_activate(cx, |this, _, cx| panels::keep_history(this, true, cx)),
                    )
                    .child(
                        ui.btn_ghost(
                            "chat-invite-no",
                            ui.l.t("ui.chat_not_now"),
                            this.focus.get("chat-invite-no", cx),
                        )
                        .on_activate(cx, |this, _, cx| {
                            this.areas.chat.invite_dismissed = true;
                            cx.notify();
                        }),
                    ),
            ),
    )
}

fn notices(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    locked: bool,
    cx: &Context<PromptLens>,
) -> Vec<Div> {
    let mut out = history_notices(ui, hub);
    out.extend(invite(this, ui, s, hub, cx));
    if c.is_private() {
        out.push(area::notice(ui, ui.l.t("ui.chat_private_note")));
    }
    if locked {
        out.push(area::notice(ui, ui.l.t("ui.chat_skill_locked")));
    }
    if hub.can_customize_section(&c.id) {
        if let Some(key) = section_store_banner_key(c.is_private(), hub.sections_status()) {
            out.push(area::notice(ui, ui.l.t(key)));
        } else if matches!(
            hub.section_status_for(&c.id),
            Some(SectionApplyResult::Conflict { .. })
        ) {
            let mut banner = area::notice(ui, ui.l.t("ui.section_conflict_banner"));
            if c.active_request().is_none() {
                let customize_id = c.id.clone();
                banner = banner.child(
                    div().flex().pt(px(6.)).child(
                        ui.btn_secondary(
                            "chat-section-conflict-open",
                            ui.l.t("ui.section_customize_action"),
                            this.focus.get("chat-section-conflict-open", cx),
                        )
                        .on_activate(cx, move |this, window, cx| {
                            panels::open_section_editor(this, &customize_id, window, cx);
                        }),
                    ),
                );
            }
            out.push(banner);
        }
    }
    let omitted = c.omitted_from_context();
    if omitted > 0 {
        out.push(area::notice(
            ui,
            ui.l.f("ui.chat_omitted", &[("n", &omitted.to_string())]),
        ));
    }
    let failed = this
        .areas
        .chat
        .notice
        .as_ref()
        .filter(|(id, _)| *id == c.id)
        .map(|(_, key)| *key);
    let unavailable = !hub.is_usable(&c.account);
    // O aviso da conta, com o botão de trocar, já cobre o mesmo erro do envio.
    if let Some(key) = failed.filter(|k| !unavailable || *k != "ui.chat_account_unavailable") {
        out.push(area::notice(ui, ui.l.t(key)));
    }
    if unavailable {
        out.push(
            area::notice(ui, ui.l.t("ui.chat_account_unavailable")).child(
                div().flex().pt(px(6.)).child(
                    ui.btn_secondary(
                        "chat-fix-account",
                        ui.l.t("ui.chat_switch_open"),
                        this.focus.get("chat-fix-account", cx),
                    )
                    .on_activate(cx, panels::open_switch),
                ),
            ),
        );
    }
    out
}

fn turn_view(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    turn: &Turn,
    state: &SkillState,
    last: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let box_ = div()
        .id(eid(format!("turn:{}", turn.id)))
        .flex()
        .flex_col()
        .gap(px(6.));
    if turn.role == ChatRole::User {
        let mut bubble = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .max_w(px(640.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(RADIUS_LG))
            .bg(p.primary_tint())
            .child(ui.text(turn.text.clone()));
        for attachment in &turn.attachments {
            bubble = bubble.child(ui.micro(format!(
                "⎘ {} ({} KB)",
                attachment.name,
                attachment.bytes.div_ceil(1024)
            )));
        }
        return box_.items_end().child(bubble);
    }
    let interviewing = state.interview.is_some();
    // A pergunta chega em JSON: enquanto ela se forma, mostra só o aviso.
    let asking = interviewing
        && turn.state.is_active()
        && matches!(
            turn.text.trim_start().chars().next(),
            None | Some('{' | '`')
        );
    let text = if asking {
        String::new()
    } else if interviewing {
        readable(&turn.text)
            .or_else(|| parse_reply(&turn.text).map(|_| String::new()))
            .unwrap_or_else(|| turn.text.clone())
    } else {
        turn.text.clone()
    };
    let mut reply = box_;
    if !text.is_empty() {
        let parsed = this
            .areas
            .chat
            .markdown
            .borrow_mut()
            .entry(turn.id.clone())
            .or_default()
            .update(&text);
        let mut blocks = div().flex().flex_col().gap(px(4.)).w_full().min_w_0();
        for (index, block) in parsed.blocks.iter().enumerate() {
            blocks = blocks.child(render_block(p, &ui.fonts, index, block));
        }
        reply = reply.child(blocks);
    }
    if turn.truncated {
        reply = reply.child(area::notice(ui, ui.l.t("ui.chat_truncated")));
    }
    let uncertain = matches!(turn.state, TurnState::Uncertain | TurnState::Interrupted);
    if let Some(key) = turn_state_key(turn.state) {
        let key = if asking { "ui.chat_asking" } else { key };
        reply = reply.child(area::notice(ui, ui.l.t(key)));
    }
    let mut actions = div().flex().flex_wrap().gap(px(8.));
    if !text.is_empty() {
        let copy = text.clone();
        let key = format!("chat-copy:{}", turn.id);
        actions = actions.child(
            ui.btn_ghost(
                eid(key.clone()),
                ui.l.t("ui.chat_copy"),
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| this.copy_text(copy.clone(), cx)),
        );
    }
    reply = reply.child(actions);
    // Repetir só vale para o último pedido; os anteriores já tiveram resposta depois.
    if last && uncertain {
        reply = reply.child(
            area::row(
                ui,
                "chat-review",
                "↺",
                ui.l.t("ui.chat_review_request"),
                ui.l.t("ui.chat_review_hint"),
                this.focus.get("chat-review", cx),
            )
            .on_activate(cx, panels::open_review),
        );
    } else if last && matches!(turn.state, TurnState::Failed(_)) {
        let id = c.id.clone();
        reply = reply.child(
            div().flex().child(
                ui.btn_secondary(
                    "chat-retry",
                    ui.l.t("ui.chat_retry"),
                    this.focus.get("chat-retry", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    super::resend(this, id.clone(), window, cx)
                }),
            ),
        );
    }
    reply
}

fn composer(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    state: &SkillState,
    cx: &Context<PromptLens>,
) -> Div {
    let p = ui.p;
    let draft = hub.draft(&c.id);
    let busy = c.active_request().is_some();
    let mut out = div();
    if let Some(refusal) = hub.catalog(|catalog| state.refusal(catalog))
        && refusal != SkillError::SkillVersionChanged
    {
        let key = super::model::send_error_key(refusal.into());
        out = out.child(area::notice(ui, ui.l.t(key)));
    }
    if !draft.attachments.is_empty() {
        let mut chips = div().flex().flex_wrap().gap(px(6.));
        for (index, attachment) in draft.attachments.iter().enumerate() {
            let conversation = c.id.clone();
            let target = attachment.id.clone();
            let key = format!("chat-unattach:{}", attachment.id);
            chips = chips.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(p.border())
                    .bg(p.hover())
                    .child(
                        ui.mono(attachment.name.clone(), TEXT_MICRO)
                            .max_w(px(260.))
                            .truncate(),
                    )
                    .child(
                        ui.icon_btn(
                            ("chat-unattach", index),
                            "✕",
                            ui.l.t("ui.chat_remove_attachment"),
                            true,
                            this.focus.get(key, cx),
                        )
                        .on_activate(cx, move |this, _, cx| {
                            if let Some(hub) = this.agents(cx) {
                                hub.edit_draft(&conversation, |draft| {
                                    draft.attachments.retain(|a| a.id != target);
                                });
                            }
                        }),
                    ),
            );
        }
        out = out.child(chips);
    }
    let conversation = c.id.clone();
    let can_send = !busy && (!draft.text.trim().is_empty() || !draft.attachments.is_empty());
    out.child(
        ui.field_frame()
            .child(reveal_input(&this.areas.chat.composer))
            .child(
                Textarea::new(&this.areas.chat.composer)
                    .appearance(false)
                    .bordered(false),
            ),
    )
    .child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                ui.btn_secondary(
                    "chat-attach",
                    ui.l.t("ui.chat_attach"),
                    this.focus.get("chat-attach", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    panels::open_sources(this, window, cx)
                }),
            )
            .child(
                ui.micro(ui.l.t("ui.chat_enter_hint"))
                    .flex_1()
                    .min_w_0()
                    .text_color(p.muted()),
            )
            .when(busy, |d| {
                d.child(
                    ui.btn_secondary(
                        "chat-cancel",
                        ui.l.t("ui.chat_cancel"),
                        this.focus.get("chat-cancel", cx),
                    )
                    .on_activate(cx, move |this, _, cx| {
                        if let Some(hub) = this.agents(cx) {
                            hub.cancel(&conversation);
                        }
                    }),
                )
            })
            .when(!busy, |d| {
                d.child(
                    ui.btn_primary_state(
                        "chat-send",
                        ui.l.t(if draft.attachments.is_empty() {
                            "ui.chat_send"
                        } else {
                            "ui.chat_review_send"
                        }),
                        None,
                        can_send,
                        this.focus.get("chat-send", cx),
                    )
                    .when(can_send, |b| {
                        b.on_activate(cx, |this, window, cx| {
                            if this.areas.chat.panel == Panel::None {
                                send(this, window, cx);
                            }
                        })
                    }),
                )
            }),
    )
}
