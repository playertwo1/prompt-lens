//! Aba **Agente V3** no Workbench (integração GPUI de W1–W7).
//!
//! Sem I/O síncrono na renderização: lê apenas `s.agent` (`AgentHubState`) e dispara
//! mutações reativas no `AppState`.

use crate::app::PromptLens;
use crate::i18n::L;
use crate::state::{AgentSubTab, AppState, SwarmStatus, Tab};
use crate::theme::{RADIUS_FULL, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, Div, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::*, px,
};
use promptlens_core::agent_session::{TurnRole, TurnState};
use promptlens_core::autonomy::AutonomyMode;
use promptlens_core::tools_mcp::{McpServerScope, McpServerState, McpTransport};

fn sub_tab_label(ui: &Ui, tab: AgentSubTab) -> SharedString {
    match tab {
        AgentSubTab::Session => ui.l.t("ui.agent_tab_session"),
        AgentSubTab::Accounts => ui.l.t("ui.agent_tab_accounts"),
        AgentSubTab::Memory => ui.l.t("ui.agent_tab_memory"),
        AgentSubTab::Workspace => ui.l.t("ui.agent_tab_workspace"),
        AgentSubTab::Tools => ui.l.t("ui.agent_tab_tools"),
        AgentSubTab::Swarm => ui.l.t("ui.agent_tab_swarm"),
    }
}

fn autonomy_label(ui: &Ui, mode: AutonomyMode) -> SharedString {
    match mode {
        AutonomyMode::Supervised => ui.l.t("ui.agent_autonomy_supervised"),
        AutonomyMode::Moderate => ui.l.t("ui.agent_autonomy_moderate"),
        AutonomyMode::Advanced => ui.l.t("ui.agent_autonomy_advanced"),
    }
}

fn turn_role_label(l: L, role: TurnRole) -> SharedString {
    match role {
        TurnRole::User => l.t("ui.agent_role_user"),
        TurnRole::Assistant => l.t("ui.agent_role_assistant"),
        TurnRole::System => l.t("ui.agent_role_system"),
    }
}

fn turn_state_label(l: L, state: TurnState) -> SharedString {
    match state {
        TurnState::Pending => l.t("ui.agent_turn_state_pending"),
        TurnState::Streaming => l.t("ui.agent_turn_state_streaming"),
        TurnState::Completed => l.t("ui.agent_turn_state_completed"),
        TurnState::Cancelled => l.t("ui.agent_turn_state_cancelled"),
        TurnState::Failed => l.t("ui.agent_turn_state_failed"),
        TurnState::Uncertain => l.t("ui.agent_turn_state_uncertain"),
    }
}

fn turn_state_badge(ui: &Ui, state: TurnState) -> Div {
    let p = ui.p;
    let (bg, fg) = match state {
        TurnState::Pending | TurnState::Streaming => (p.primary_tint(), p.primary()),
        TurnState::Completed => (p.success_tint(), p.success()),
        TurnState::Cancelled => (p.hover(), p.muted()),
        TurnState::Failed => (p.danger_tint(), p.danger()),
        TurnState::Uncertain => (p.warning_tint(), p.warning()),
    };
    div()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(RADIUS_FULL))
        .bg(bg)
        .text_color(fg)
        .text_size(px(TEXT_MICRO))
        .line_height(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .child(turn_state_label(ui.l, state))
}

fn swarm_status_label(l: L, status: SwarmStatus) -> SharedString {
    match status {
        SwarmStatus::Idle => l.t("ui.agent_swarm_idle"),
        SwarmStatus::Running => l.t("ui.agent_swarm_running"),
        SwarmStatus::Paused => l.t("ui.agent_swarm_paused"),
    }
}

fn format_task_count(l: L, count: usize) -> String {
    let count_str = count.to_string();
    let key = if count == 1 {
        "ui.agent_task_count_one"
    } else {
        "ui.agent_task_count_many"
    };
    l.f(key, &[("count", &count_str)])
}

fn format_retention_ttl(l: L, ttl_ms: Option<i64>) -> String {
    let Some(ms) = ttl_ms else {
        return l.t("ui.agent_ttl_manual").to_string();
    };
    const SEC_MS: i64 = 1_000;
    const MIN_MS: i64 = 60 * SEC_MS;
    const HOUR_MS: i64 = 60 * MIN_MS;
    const DAY_MS: i64 = 24 * HOUR_MS;

    if ms <= 0 {
        return l.f("ui.agent_ttl_seconds", &[("count", "0")]);
    }
    if ms >= DAY_MS {
        let days = ms / DAY_MS;
        let count = days.to_string();
        let key = if days == 1 {
            "ui.agent_ttl_days_one"
        } else {
            "ui.agent_ttl_days_many"
        };
        return l.f(key, &[("count", &count)]);
    }
    if ms >= HOUR_MS {
        let hours = ms / HOUR_MS;
        let count = hours.to_string();
        let key = if hours == 1 {
            "ui.agent_ttl_hours_one"
        } else {
            "ui.agent_ttl_hours_many"
        };
        return l.f(key, &[("count", &count)]);
    }
    if ms >= MIN_MS {
        let mins = (ms / MIN_MS).to_string();
        return l.f("ui.agent_ttl_minutes", &[("count", &mins)]);
    }
    let secs = ms.unsigned_abs().div_ceil(SEC_MS as u64).to_string();
    l.f("ui.agent_ttl_seconds", &[("count", &secs)])
}

fn on_off_label(l: L, active: bool) -> SharedString {
    if active {
        l.t("ui.agent_state_on")
    } else {
        l.t("ui.agent_state_off")
    }
}

pub fn render(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;

    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .min_w_0()
                .child(ui.headline_lg(ui.l.t("ui.agent_title")))
                .child(
                    ui.body_sm(agent.summary_badge(ui.l.lang()))
                        .text_color(p.text2()),
                ),
        )
        .child(
            div().flex().flex_wrap().items_center().gap(px(8.)).child(
                ui.pill(
                    "agent-private-mode",
                    ui.l.t("ui.agent_private_mode"),
                    agent.private_mode,
                    this.focus.get("agent-private-mode", cx),
                )
                .on_activate(cx, |this, _window, cx| {
                    this.st.update(cx, |s, cx| {
                        s.agent.toggle_private_mode();
                        cx.notify();
                    });
                }),
            ),
        );

    let sub_tabs =
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .children(AgentSubTab::ALL.iter().enumerate().map(|(i, tab)| {
                let tab = *tab;
                let active = agent.sub_tab == tab;
                ui.pill(
                    ("agent-subtab", i),
                    sub_tab_label(ui, tab),
                    active,
                    this.focus.get(format!("agent-subtab:{i}"), cx),
                )
                .on_activate(cx, move |this, _window, cx| {
                    this.st.update(cx, |s, cx| {
                        s.agent.set_sub_tab(tab);
                        cx.notify();
                    });
                })
            }));

    let body: AnyElement = match agent.sub_tab {
        AgentSubTab::Session => render_session(this, ui, s, cx),
        AgentSubTab::Accounts => render_accounts(ui, s),
        AgentSubTab::Memory => render_memory(this, ui, s, cx),
        AgentSubTab::Workspace => render_workspace(ui, s),
        AgentSubTab::Tools => render_tools(this, ui, s, cx),
        AgentSubTab::Swarm => render_swarm(this, ui, s, cx),
    };

    div()
        .id("agent-hub-scroll")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(20.))
        .gap(px(16.))
        .child(header)
        .child(sub_tabs)
        .child(ui.divider())
        .child(body)
        .into_any_element()
}

fn render_session(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;
    let can_cancel = agent.has_active_turn();

    let modes = [
        AutonomyMode::Supervised,
        AutonomyMode::Moderate,
        AutonomyMode::Advanced,
    ];

    let mode_row =
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(modes.into_iter().enumerate().map(|(i, mode)| {
                ui.pill(
                    ("agent-mode", i),
                    autonomy_label(ui, mode),
                    agent.autonomy_mode == mode,
                    this.focus.get(format!("agent-mode:{i}"), cx),
                )
                .on_activate(cx, move |this, _window, cx| {
                    this.st.update(cx, |s, cx| {
                        s.agent.set_autonomy_mode(mode);
                        cx.notify();
                    });
                })
            }));

    let (turn_count, turns_body): (usize, AnyElement) = agent
        .with_turns(|turns| {
            let count = turns.len();
            let body: AnyElement = if turns.is_empty() {
                ui.body_sm(ui.l.t("ui.agent_turns_empty"))
                    .text_color(p.muted())
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(turns.iter().enumerate().map(|(i, turn)| {
                        let turn_content = turn.content.clone();
                        let can_copy_turn = !turn_content.trim().is_empty();
                        div()
                            .id(("agent-turn", i))
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(RADIUS_SM))
                            .bg(p.surface())
                            .border_1()
                            .border_color(p.border())
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.))
                                    .child(
                                        ui.mono(
                                            format!(
                                                "#{} · {}",
                                                turn.id,
                                                turn_role_label(ui.l, turn.role)
                                            ),
                                            TEXT_SMALL,
                                        )
                                        .text_color(p.muted()),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(turn_state_badge(ui, turn.state))
                                            .child(
                                                ui.btn_secondary_state(
                                                    ("agent-turn-copy", i),
                                                    ui.l.t("ui.copy"),
                                                    can_copy_turn,
                                                    this.focus
                                                        .get(format!("agent-turn-copy-{i}"), cx),
                                                )
                                                .when(can_copy_turn, |el| {
                                                    el.on_activate(cx, move |this, _window, cx| {
                                                        this.copy_text(turn_content.clone(), cx);
                                                    })
                                                }),
                                            ),
                                    ),
                            )
                            .child(ui.body_sm(turn.content.clone()))
                    }))
                    .into_any_element()
            };
            (count, body)
        })
        .unwrap_or_else(|| {
            (
                0,
                ui.body_sm(ui.l.t("ui.agent_turns_empty"))
                    .text_color(p.muted())
                    .into_any_element(),
            )
        });

    let turns_card = ui
        .card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.agent_session_turns")))
                .child(
                    ui.btn_secondary_state(
                        "agent-cancel-turn",
                        ui.l.t("ui.agent_cancel_turn"),
                        can_cancel,
                        this.focus.get("agent-cancel-turn", cx),
                    )
                    .when(can_cancel, |d| {
                        d.on_activate(cx, |this, _window, cx| {
                            this.st.update(cx, |s, cx| s.cancel_enhance(cx));
                        })
                    }),
                ),
        )
        .child(
            ui.body_sm(format!(
                "{} · {} ({turn_count})",
                agent.project_key, agent.session_id
            ))
            .text_color(p.text2()),
        )
        .child(turns_body);

    let approvals_card = ui
        .card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(ui.headline_md(ui.l.t("ui.agent_pending_approvals")))
        .child(if agent.pending_approvals.is_empty() {
            ui.body_sm(ui.l.t("ui.agent_no_pending_approvals"))
                .text_color(p.muted())
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(agent.pending_approvals.iter().enumerate().map(|(i, item)| {
                    let approve_id = item.id.clone();
                    let reject_id = item.id.clone();
                    div()
                        .id(("agent-approval", i))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(RADIUS_SM))
                        .bg(p.surface())
                        .border_1()
                        .border_color(p.border())
                        .child(div().min_w_0().flex_1().child(ui.body_sm(format!(
                            "[{}] {} — {}",
                            item.id, item.destination, item.summary
                        ))))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    ui.btn_secondary(
                                        ("agent-approve", i),
                                        ui.l.t("ui.agent_approve"),
                                        this.focus.get(format!("agent-approve:{i}"), cx),
                                    )
                                    .on_activate(
                                        cx,
                                        move |this, _window, cx| {
                                            this.st.update(cx, |s, cx| {
                                                s.agent.approve_pending(&approve_id);
                                                cx.notify();
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    ui.btn_danger(
                                        ("agent-reject", i),
                                        ui.l.t("ui.agent_reject"),
                                        this.focus.get(format!("agent-reject:{i}"), cx),
                                    )
                                    .on_activate(
                                        cx,
                                        move |this, _window, cx| {
                                            this.st.update(cx, |s, cx| {
                                                s.agent.reject_pending(&reject_id);
                                                cx.notify();
                                            });
                                        },
                                    ),
                                ),
                        )
                }))
                .into_any_element()
        });

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .when(agent.private_mode, |el| {
            el.child(
                div()
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(RADIUS_SM))
                    .bg(p.surface())
                    .border_1()
                    .border_color(p.border())
                    .child(
                        ui.body_sm(ui.l.t("ui.agent_private_mode_active_note"))
                            .text_color(p.text2()),
                    ),
            )
        })
        .child(
            ui.card()
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.agent_autonomy_title")))
                .child(mode_row),
        )
        .child(turns_card)
        .child(approvals_card)
        .into_any_element()
}

fn render_accounts(ui: &Ui, s: &AppState) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;
    let available = agent
        .account_registry
        .available_for_provider(promptlens_core::accounts::ProviderKind::Codex)
        .map(|list| list.len())
        .unwrap_or(0);
    let quota_state = if agent
        .quota_tracker
        .get_window("local-default", "5h")
        .is_some()
    {
        SharedString::from("5h")
    } else {
        ui.l.t("ui.agent_not_available")
    };
    ui.card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(ui.headline_md(ui.l.t("ui.agent_tab_accounts")))
        .child(
            ui.body_sm(format!(
                "{}: {} · {}: {} · {}: {}",
                ui.l.t("ui.agent_routing_label"),
                agent.routing_label(ui.l.lang()),
                ui.l.t("ui.agent_active_accounts_label"),
                available,
                ui.l.t("ui.agent_quota_window_label"),
                quota_state,
            ))
            .text_color(p.text2()),
        )
        .child(
            ui.body_sm(ui.l.t("ui.agent_accounts_note"))
                .text_color(p.muted()),
        )
        .into_any_element()
}

fn render_memory(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;
    let lang = ui.l.lang();

    let handoff_text = agent
        .last_handoff_preview
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned);
    let has_handoff = handoff_text.is_some();
    let copy_handoff = handoff_text.clone();
    let send_handoff = handoff_text;
    let preview = agent
        .last_handoff_preview
        .clone()
        .unwrap_or_else(|| ui.l.t("ui.agent_handoff_empty").to_string());

    ui.card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.agent_tab_memory")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            ui.btn_primary(
                                "agent-build-handoff",
                                ui.l.t("ui.agent_build_handoff"),
                                None,
                                this.focus.get("agent-build-handoff", cx),
                            )
                            .on_activate(
                                cx,
                                move |this, _window, cx| {
                                    this.st.update(cx, |s, cx| {
                                        let _ = s.agent.build_sanitized_handoff(lang);
                                        cx.notify();
                                    });
                                },
                            ),
                        )
                        .child(
                            ui.btn_secondary_state(
                                "agent-copy-handoff",
                                ui.l.t("ui.agent_copy_handoff"),
                                has_handoff,
                                this.focus.get("agent-copy-handoff", cx),
                            )
                            .when_some(copy_handoff, |el, text| {
                                el.on_activate(cx, move |this, _window, cx| {
                                    this.copy_text(text.clone(), cx);
                                })
                            }),
                        )
                        .child(
                            ui.btn_secondary_state(
                                "agent-send-to-improve",
                                ui.l.t("ui.agent_send_to_improve"),
                                has_handoff,
                                this.focus.get("agent-send-to-improve", cx),
                            )
                            .when_some(send_handoff, |el, text| {
                                el.on_activate(cx, move |this, window, cx| {
                                    this.set_composer(&text, window, cx);
                                    this.set_tab(Tab::Improve, window, cx);
                                })
                            }),
                        ),
                ),
        )
        .child(
            ui.body_sm(format!(
                "{}: {} · TTL: {}",
                ui.l.t("ui.agent_private_mode"),
                on_off_label(ui.l, agent.private_mode),
                format_retention_ttl(ui.l, agent.retention_policy.ttl_for("turns")),
            ))
            .text_color(p.text2()),
        )
        .when(agent.private_mode, |el| {
            el.child(
                ui.body_sm(ui.l.t("ui.agent_private_mode_active_note"))
                    .text_color(p.muted()),
            )
        })
        .child(
            div()
                .p(px(10.))
                .rounded(px(RADIUS_SM))
                .bg(p.surface())
                .border_1()
                .border_color(p.border())
                .child(ui.mono(preview, TEXT_SMALL).text_color(p.text())),
        )
        .into_any_element()
}

fn render_workspace(ui: &Ui, s: &AppState) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;

    let none = ui.l.t("ui.agent_none");
    let changeset = agent
        .active_changeset_summary
        .as_deref()
        .unwrap_or(none.as_ref());
    let task_status = agent.last_task_status.as_deref().unwrap_or(none.as_ref());
    let branch = agent
        .github_branch_preview
        .as_deref()
        .unwrap_or(none.as_ref());

    ui.card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(ui.headline_md(ui.l.t("ui.agent_tab_workspace")))
        .child(ui.body_sm(format!(
            "{}: {changeset}",
            ui.l.t("ui.agent_changeset_label")
        )))
        .child(ui.body_sm(format!("{}: {task_status}", ui.l.t("ui.agent_task_label"))))
        .child(ui.body_sm(format!(
            "{}: {branch}",
            ui.l.t("ui.agent_github_branch_label")
        )))
        .child(
            ui.body_sm(format!(
                "{}: {}",
                ui.l.t("ui.agent_github_guard_label"),
                on_off_label(ui.l, agent.github_policy_active),
            ))
            .text_color(p.muted()),
        )
        .into_any_element()
}

fn render_tools(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;
    let has_project = s.project.is_some();
    let servers = agent.mcp_server_views();
    let warnings = agent.mcp_warnings();

    let actions = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            ui.btn_primary(
                "agent-mcp-import",
                ui.l.t("ui.agent_mcp_import"),
                None,
                this.focus.get("agent-mcp-import", cx),
            )
            .on_activate(cx, |this, _window, cx| {
                this.pick_mcp_json_files(cx);
            }),
        )
        .child({
            let reload_tip = ui.l.t("ui.agent_mcp_reload_no_project_tip");
            ui.btn_secondary_state(
                "agent-mcp-reload",
                ui.l.t("ui.agent_mcp_reload"),
                has_project,
                this.focus.get("agent-mcp-reload", cx),
            )
            .when(has_project, |btn| {
                btn.on_activate(cx, |this, _window, cx| {
                    this.st.update(cx, |s, cx| {
                        s.refresh_workspace_mcp(cx);
                    });
                })
            })
            .when(!has_project, |btn| {
                btn.tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(reload_tip.clone()).build(window, cx)
                })
            })
        });

    let header_card = ui
        .card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.agent_tab_tools")))
                .child(actions),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(14.))
                .child(ui.body_sm(format!("Skills: {}", agent.skill_count)))
                .child(ui.body_sm(format!("MCP: {}", agent.mcp_server_count())))
                .child(ui.body_sm(format!(
                    "{}: {}",
                    ui.l.t("ui.agent_mcp_connected_label"),
                    agent.mcp_connected_count()
                )))
                .child(ui.body_sm(format!(
                    "{}: {}",
                    ui.l.t("ui.agent_mcp_tools_label"),
                    agent.mcp_discovered_tool_count()
                )))
                .child(
                    ui.body_sm(format!(
                        "{}: {}",
                        ui.l.t("ui.agent_mcp_denied_label"),
                        agent.mcp_denied_count()
                    ))
                    .text_color(p.muted()),
                ),
        );

    let warning_banner = if warnings.is_empty() {
        None
    } else {
        let count_str = warnings.len().to_string();
        let title =
            ui.l.f("ui.agent_mcp_warnings_title", &[("count", &count_str)]);
        Some(
            div()
                .p(px(12.))
                .rounded(px(RADIUS_SM))
                .bg(p.warning_tint())
                .border_1()
                .border_color(p.warning())
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(ui.label(title).text_color(p.warning()))
                        .child(
                            ui.btn_ghost(
                                "agent-mcp-clear-warnings",
                                ui.l.t("ui.agent_mcp_dismiss_warnings"),
                                this.focus.get("agent-mcp-clear-warnings", cx),
                            )
                            .on_activate(cx, |this, _window, cx| {
                                this.st.update(cx, |s, cx| {
                                    s.clear_mcp_warnings(cx);
                                });
                            }),
                        ),
                )
                .children(warnings.iter().enumerate().map(|(i, warn)| {
                    div().id(("agent-mcp-warning", i)).child(
                        ui.mono(warn.display_line(), TEXT_SMALL)
                            .text_color(p.text()),
                    )
                })),
        )
    };

    let servers_card =
        ui.card()
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(if servers.is_empty() {
                ui.body_sm(ui.l.t("ui.agent_mcp_empty"))
                    .text_color(p.muted())
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(servers.iter().enumerate().map(|(i, server)| {
                        let server_id = server.id.clone();
                        let transport_label = match server.transport {
                            McpTransport::LocalRestricted => ui.l.t("ui.agent_mcp_transport_stdio"),
                            McpTransport::HttpsRemote => ui.l.t("ui.agent_mcp_transport_http"),
                        };
                        let (scope_label, is_workspace) = match &server.scope {
                            McpServerScope::Global => (ui.l.t("ui.agent_mcp_scope_global"), false),
                            McpServerScope::Project(_) => {
                                (ui.l.t("ui.agent_mcp_scope_workspace"), true)
                            }
                        };
                        let is_disabled = server.is_disabled;

                        let transport_badge = div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(RADIUS_SM))
                            .bg(p.primary_tint())
                            .border_1()
                            .border_color(p.primary())
                            .child(ui.mono(transport_label, TEXT_MICRO).text_color(p.primary()));

                        let scope_badge = div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(RADIUS_SM))
                            .bg(p.hover())
                            .border_1()
                            .border_color(if is_workspace {
                                p.border_control()
                            } else {
                                p.border()
                            })
                            .child(ui.micro(scope_label).text_color(p.text2()));

                        let disabled_badge = is_disabled.then(|| {
                            div()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(RADIUS_SM))
                                .bg(p.warning_tint())
                                .border_1()
                                .border_color(p.warning())
                                .child(
                                    ui.micro(ui.l.t("ui.agent_mcp_disabled_badge"))
                                        .text_color(p.warning()),
                                )
                        });

                        let (status_label, status_bg, status_fg) = if server.is_connecting {
                            (
                                ui.l.t("ui.agent_mcp_status_connecting"),
                                p.primary_tint(),
                                p.primary(),
                            )
                        } else {
                            match server.state {
                                McpServerState::Connected => (
                                    ui.l.t("ui.agent_mcp_status_connected"),
                                    p.success_tint(),
                                    p.success(),
                                ),
                                McpServerState::Error => (
                                    ui.l.t("ui.agent_mcp_status_error"),
                                    p.danger_tint(),
                                    p.danger(),
                                ),
                                McpServerState::Disabled | McpServerState::Paused => (
                                    ui.l.t("ui.agent_mcp_status_disconnected"),
                                    p.hover(),
                                    p.muted(),
                                ),
                            }
                        };

                        let status_badge = (!is_disabled).then(|| {
                            div()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(RADIUS_FULL))
                                .bg(status_bg)
                                .child(ui.micro(status_label).text_color(status_fg))
                        });

                        let is_local = server.transport == McpTransport::LocalRestricted;
                        let is_connected = server.state == McpServerState::Connected;
                        let can_connect = !is_disabled && !server.is_connecting;
                        let connect_id = server_id.clone();
                        let disconnect_id = server_id.clone();

                        let connection_btn = if is_connected || server.is_connecting {
                            ui.btn_secondary(
                                ("agent-mcp-disconnect", i),
                                ui.l.t("ui.agent_mcp_disconnect"),
                                this.focus.get(format!("agent-mcp-disconnect:{i}"), cx),
                            )
                            .on_activate(cx, move |this, _window, cx| {
                                let id = disconnect_id.clone();
                                this.st.update(cx, |s, cx| {
                                    s.disconnect_mcp_server(&id, cx);
                                });
                            })
                            .into_any_element()
                        } else if is_local {
                            let connect_label = if server.state == McpServerState::Error {
                                ui.l.t("ui.agent_mcp_reconnect")
                            } else {
                                ui.l.t("ui.agent_mcp_connect")
                            };
                            let confirm_key = format!("mcp-connect:{server_id}");
                            let armed = this.is_armed(&confirm_key);
                            let label = if armed {
                                ui.l.t("ui.agent_mcp_confirm_launch")
                            } else {
                                connect_label
                            };
                            let tip = ui.l.t("ui.agent_mcp_stdio_confirm_tip");
                            let btn = ui
                                .btn_secondary_state(
                                    ("agent-mcp-connect", i),
                                    label,
                                    can_connect,
                                    this.focus.get(format!("agent-mcp-connect:{i}"), cx),
                                )
                                .when(armed && can_connect, |d| {
                                    d.bg(p.warning())
                                        .border_color(p.warning())
                                        .text_color(p.on_semantic())
                                        .hover(move |s| {
                                            s.bg(p.warning())
                                                .border_color(p.warning())
                                                .text_color(p.on_semantic())
                                        })
                                })
                                .tooltip(move |window, cx| {
                                    gpui_component::tooltip::Tooltip::new(tip.clone())
                                        .build(window, cx)
                                });
                            btn.when(can_connect, |d| {
                                d.on_activate(cx, move |this, _window, cx| {
                                    this.connect_local_mcp_server_confirmed(&connect_id, cx);
                                })
                            })
                            .into_any_element()
                        } else {
                            let connect_label = if server.state == McpServerState::Error {
                                ui.l.t("ui.agent_mcp_reconnect")
                            } else {
                                ui.l.t("ui.agent_mcp_connect")
                            };
                            ui.btn_secondary_state(
                                ("agent-mcp-connect", i),
                                connect_label,
                                can_connect,
                                this.focus.get(format!("agent-mcp-connect:{i}"), cx),
                            )
                            .when(can_connect, |d| {
                                d.on_activate(cx, move |this, _window, cx| {
                                    let id = connect_id.clone();
                                    this.st.update(cx, |s, cx| {
                                        s.connect_mcp_server(&id, cx);
                                    });
                                })
                            })
                            .into_any_element()
                        };

                        let action_btn = if is_workspace {
                            let label = if is_disabled {
                                ui.l.t("ui.agent_mcp_enable")
                            } else {
                                ui.l.t("ui.agent_mcp_disable")
                            };
                            ui.btn_secondary(
                                ("agent-mcp-toggle", i),
                                label,
                                this.focus.get(format!("agent-mcp-toggle:{i}"), cx),
                            )
                            .on_activate(cx, move |this, _window, cx| {
                                let id = server_id.clone();
                                this.st.update(cx, |s, cx| {
                                    s.toggle_workspace_mcp_server(&id, cx);
                                });
                            })
                            .into_any_element()
                        } else {
                            let confirm_key = format!("mcp-del:{server_id}");
                            let armed = this.is_armed(&confirm_key);
                            ui.btn_confirm(
                                ("agent-mcp-remove", i),
                                ui.l.t("ui.agent_mcp_remove"),
                                armed,
                                this.focus.get(format!("agent-mcp-remove:{i}"), cx),
                            )
                            .on_activate(cx, move |this, _window, cx| {
                                this.remove_mcp_server_confirmed(&server_id, cx);
                            })
                            .into_any_element()
                        };

                        let tools_section = (!server.tools.is_empty()).then(|| {
                            let count_str = server.tools.len().to_string();
                            let toggle_label =
                                ui.l.f("ui.agent_mcp_tools_toggle", &[("count", &count_str)]);
                            let toggle_id = server.id.clone();
                            let expanded = server.tools_expanded;
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div().flex().items_center().child(
                                        ui.btn_ghost(
                                            ("agent-mcp-tools-toggle", i),
                                            toggle_label,
                                            this.focus
                                                .get(format!("agent-mcp-tools-toggle:{i}"), cx),
                                        )
                                        .on_activate(
                                            cx,
                                            move |this, _window, cx| {
                                                let id = toggle_id.clone();
                                                this.st.update(cx, |s, cx| {
                                                    s.toggle_mcp_tools_expanded(&id, cx);
                                                });
                                            },
                                        ),
                                    ),
                                )
                                .when(expanded, |d| {
                                    d.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.))
                                            .pl(px(8.))
                                            .border_l_2()
                                            .border_color(p.border())
                                            .children(server.tools.iter().enumerate().map(
                                                |(ti, tool)| {
                                                    let (rw_label, rw_bg, rw_fg) =
                                                        if tool.is_write_operation {
                                                            (
                                                                ui.l.t("ui.agent_mcp_tool_write"),
                                                                p.warning_tint(),
                                                                p.warning(),
                                                            )
                                                        } else {
                                                            (
                                                                ui.l.t("ui.agent_mcp_tool_read"),
                                                                p.hover(),
                                                                p.text2(),
                                                            )
                                                        };
                                                    div()
                                                        .id(("agent-mcp-tool", i * 1000 + ti))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(2.))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_wrap()
                                                                .items_center()
                                                                .gap(px(6.))
                                                                .child(
                                                                    ui.mono(
                                                                        tool.name.clone(),
                                                                        TEXT_SMALL,
                                                                    )
                                                                    .text_color(p.text()),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .px(px(5.))
                                                                        .py(px(1.))
                                                                        .rounded(px(RADIUS_SM))
                                                                        .bg(rw_bg)
                                                                        .child(
                                                                            ui.micro(rw_label)
                                                                                .text_color(rw_fg),
                                                                        ),
                                                                ),
                                                        )
                                                        .when(!tool.description.is_empty(), |td| {
                                                            td.child(
                                                                ui.body_sm(
                                                                    tool.description.clone(),
                                                                )
                                                                .text_color(p.muted()),
                                                            )
                                                        })
                                                },
                                            )),
                                    )
                                })
                        });

                        let error_line = server
                            .last_error
                            .as_ref()
                            .map(|err| ui.mono(err.clone(), TEXT_SMALL).text_color(p.danger()));

                        div()
                            .id(("agent-mcp-server", i))
                            .p(px(10.))
                            .rounded(px(RADIUS_SM))
                            .bg(p.surface())
                            .border_1()
                            .border_color(p.border())
                            .when(is_disabled, |d| d.opacity(0.72))
                            .flex()
                            .flex_col()
                            .gap(px(6.))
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
                                            .gap(px(6.))
                                            .child(
                                                ui.title_md(server.name.clone())
                                                    .when(is_disabled, |t| t.text_color(p.muted())),
                                            )
                                            .child(transport_badge)
                                            .child(scope_badge)
                                            .when_some(status_badge, |d, badge| d.child(badge))
                                            .when_some(disabled_badge, |d, badge| d.child(badge))
                                            .child(
                                                ui.micro(server.origin_label.clone())
                                                    .text_color(p.muted()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(connection_btn)
                                            .child(action_btn),
                                    ),
                            )
                            .child(
                                ui.mono(server.redacted_preview.clone(), TEXT_SMALL)
                                    .text_color(p.text2()),
                            )
                            .when_some(error_line, |d, line| d.child(line))
                            .when_some(tools_section, |d, sec| d.child(sec))
                    }))
                    .into_any_element()
            });

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(header_card)
        .when_some(warning_banner, |d, banner| d.child(banner))
        .child(servers_card)
        .into_any_element()
}

fn render_swarm(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;
    let can_toggle = agent.can_toggle_swarm();

    let toggle_label = if agent.swarm_paused {
        ui.l.t("ui.agent_swarm_resume")
    } else {
        ui.l.t("ui.agent_swarm_pause")
    };

    ui.card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.agent_tab_swarm")))
                .child(
                    ui.btn_secondary_state(
                        "agent-swarm-toggle",
                        toggle_label,
                        can_toggle,
                        this.focus.get("agent-swarm-toggle", cx),
                    )
                    .when(can_toggle, |d| {
                        d.on_activate(cx, |this, _window, cx| {
                            this.st.update(cx, |s, cx| {
                                s.agent.toggle_swarm_pause();
                                cx.notify();
                            });
                        })
                    }),
                ),
        )
        .child(
            ui.body_sm(format!(
                "{} · {}",
                swarm_status_label(ui.l, agent.swarm_status),
                format_task_count(ui.l, agent.swarm_task_count),
            ))
            .text_color(p.text2()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    #[test]
    fn turn_roles_and_states_localize_without_debug_leak() {
        let pt = L(Lang::PtBr);
        let en = L(Lang::En);

        assert_eq!(turn_role_label(pt, TurnRole::User), "Usuário");
        assert_eq!(turn_role_label(en, TurnRole::User), "User");
        assert_eq!(turn_role_label(pt, TurnRole::Assistant), "Assistente");
        assert_eq!(turn_role_label(en, TurnRole::Assistant), "Assistant");
        assert_eq!(turn_role_label(pt, TurnRole::System), "Sistema");
        assert_eq!(turn_role_label(en, TurnRole::System), "System");

        assert_eq!(turn_state_label(pt, TurnState::Pending), "Pendente");
        assert_eq!(turn_state_label(en, TurnState::Pending), "Pending");
        assert_eq!(turn_state_label(pt, TurnState::Streaming), "Em andamento");
        assert_eq!(turn_state_label(en, TurnState::Streaming), "Streaming");
        assert_eq!(turn_state_label(pt, TurnState::Completed), "Concluído");
        assert_eq!(turn_state_label(en, TurnState::Completed), "Completed");
        assert_eq!(turn_state_label(pt, TurnState::Cancelled), "Cancelado");
        assert_eq!(turn_state_label(en, TurnState::Cancelled), "Cancelled");
        assert_eq!(turn_state_label(pt, TurnState::Failed), "Falhou");
        assert_eq!(turn_state_label(en, TurnState::Failed), "Failed");
        assert_eq!(turn_state_label(pt, TurnState::Uncertain), "Incerto");
        assert_eq!(turn_state_label(en, TurnState::Uncertain), "Uncertain");
    }

    #[test]
    fn retention_ttl_and_swarm_labels_format_in_both_languages() {
        let pt = L(Lang::PtBr);
        let en = L(Lang::En);

        assert_eq!(format_retention_ttl(pt, None), "Manual");
        assert_eq!(format_retention_ttl(en, None), "Manual");
        assert_eq!(format_retention_ttl(pt, Some(0)), "0 seg");
        assert_eq!(format_retention_ttl(en, Some(0)), "0 sec");
        assert_eq!(format_retention_ttl(pt, Some(500)), "1 seg");
        assert_eq!(format_retention_ttl(en, Some(500)), "1 sec");
        assert_eq!(format_retention_ttl(pt, Some(120_000)), "2 min");
        assert_eq!(format_retention_ttl(en, Some(120_000)), "2 min");
        assert_eq!(format_retention_ttl(pt, Some(3_600_000)), "1 hora");
        assert_eq!(format_retention_ttl(en, Some(3_600_000)), "1 hour");
        assert_eq!(format_retention_ttl(pt, Some(7_200_000)), "2 horas");
        assert_eq!(format_retention_ttl(en, Some(7_200_000)), "2 hours");
        assert_eq!(format_retention_ttl(pt, Some(86_400_000)), "1 dia");
        assert_eq!(format_retention_ttl(en, Some(86_400_000)), "1 day");
        assert_eq!(format_retention_ttl(pt, Some(7 * 86_400_000)), "7 dias");
        assert_eq!(format_retention_ttl(en, Some(7 * 86_400_000)), "7 days");

        assert_eq!(swarm_status_label(pt, SwarmStatus::Idle), "Ocioso");
        assert_eq!(swarm_status_label(en, SwarmStatus::Idle), "Idle");
        assert_eq!(swarm_status_label(pt, SwarmStatus::Running), "Ativo");
        assert_eq!(swarm_status_label(en, SwarmStatus::Running), "Running");
        assert_eq!(swarm_status_label(pt, SwarmStatus::Paused), "Pausado");
        assert_eq!(swarm_status_label(en, SwarmStatus::Paused), "Paused");

        assert_eq!(format_task_count(pt, 0), "0 tarefas");
        assert_eq!(format_task_count(en, 0), "0 tasks");
        assert_eq!(format_task_count(pt, 1), "1 tarefa");
        assert_eq!(format_task_count(en, 1), "1 task");
        assert_eq!(format_task_count(pt, 3), "3 tarefas");
        assert_eq!(format_task_count(en, 3), "3 tasks");
    }

    #[test]
    fn handoff_and_turn_copy_labels_localize_in_both_languages() {
        for lang in [Lang::PtBr, Lang::En] {
            let l = L(lang);
            for key in [
                "ui.agent_copy_handoff",
                "ui.agent_send_to_improve",
                "ui.copy",
                "ui.copied",
            ] {
                let text = l.t(key);
                assert_ne!(text, key, "missing translation for {key} in {lang:?}");
                assert!(!text.is_empty());
            }
        }
    }
}
