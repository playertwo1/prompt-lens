//! Aba **Agente V3** no Workbench (integração GPUI de W1–W7).
//!
//! Sem I/O síncrono na renderização: lê apenas `s.agent` (`AgentHubState`) e dispara
//! mutações reativas no `AppState`.

use crate::app::PromptLens;
use crate::state::{AgentSubTab, AppState};
use crate::theme::{RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px,
};
use promptlens_core::autonomy::AutonomyMode;
use promptlens_core::tools_mcp::{McpServerScope, McpTransport};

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

pub fn render(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(ui.headline_lg(ui.l.t("ui.agent_title")))
                .child(ui.body_sm(agent.summary_badge()).text_color(p.text2())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    ui.pill(
                        "agent-cycle-autonomy",
                        autonomy_label(ui, agent.autonomy_mode),
                        true,
                        this.focus.get("agent-cycle-autonomy", cx),
                    )
                    .on_activate(cx, |this, _window, cx| {
                        this.st.update(cx, |s, cx| {
                            s.agent.cycle_autonomy_mode();
                            cx.notify();
                        });
                    }),
                )
                .child(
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

    let turns_card = ui
        .card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(ui.headline_md(ui.l.t("ui.agent_session_turns")))
                .child(
                    ui.btn_secondary(
                        "agent-cancel-turn",
                        ui.l.t("ui.agent_cancel_turn"),
                        this.focus.get("agent-cancel-turn", cx),
                    )
                    .on_activate(cx, |this, _window, cx| {
                        this.st.update(cx, |s, cx| {
                            s.agent.cancel_active_turn();
                            cx.notify();
                        });
                    }),
                ),
        )
        .child(
            ui.body_sm(format!(
                "{} · {} ({})",
                agent.project_key,
                agent.session_id,
                agent.turns.len()
            ))
            .text_color(p.text2()),
        )
        .children(agent.turns.iter().enumerate().map(|(i, turn)| {
            div()
                .id(("agent-turn", i))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(RADIUS_SM))
                .bg(p.surface())
                .border_1()
                .border_color(p.border())
                .child(
                    ui.mono(format!("#{} {:?}", turn.id, turn.role), TEXT_SMALL)
                        .text_color(p.muted()),
                )
                .child(ui.body_sm(turn.content.clone()))
        }));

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
                .gap(px(6.))
                .children(agent.pending_approvals.iter().map(|item| {
                    ui.body_sm(format!(
                        "[{}] {} — {}",
                        item.id, item.destination, item.summary
                    ))
                }))
                .into_any_element()
        });

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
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
        "5h"
    } else {
        "n/d"
    };
    ui.card()
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(ui.headline_md(ui.l.t("ui.agent_tab_accounts")))
        .child(
            ui.body_sm(format!(
                "{}: {} · Contas ativas: {} · Janela: {}",
                ui.l.t("ui.agent_routing_label"),
                agent.routing_summary,
                available,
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
                .items_center()
                .justify_between()
                .child(ui.headline_md(ui.l.t("ui.agent_tab_memory")))
                .child(
                    ui.btn_primary(
                        "agent-build-handoff",
                        ui.l.t("ui.agent_build_handoff"),
                        None,
                        this.focus.get("agent-build-handoff", cx),
                    )
                    .on_activate(cx, |this, _window, cx| {
                        this.st.update(cx, |s, cx| {
                            let _ = s.agent.build_sanitized_handoff();
                            cx.notify();
                        });
                    }),
                ),
        )
        .child(
            ui.body_sm(format!(
                "{}: {} · TTL: {}",
                ui.l.t("ui.agent_private_mode"),
                if agent.private_mode { "ON" } else { "OFF" },
                agent
                    .retention_policy
                    .ttl_for("turns")
                    .map(|ms| format!("{ms}ms"))
                    .unwrap_or_else(|| "manual".to_owned()),
            ))
            .text_color(p.text2()),
        )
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
                if agent.github_policy_active {
                    "ON"
                } else {
                    "OFF"
                }
            ))
            .text_color(p.muted()),
        )
        .into_any_element()
}

fn render_tools(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let agent = &s.agent;
    let has_project = s.project.is_some();
    let servers = agent.mcp_servers();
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
        .child(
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
            }),
        );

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
                    .children(servers.into_iter().enumerate().map(|(i, server)| {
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
                        let origin_label = server.origin.display_label();
                        let preview = server.redacted_detail_preview();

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

                        div()
                            .id(("agent-mcp-server", i))
                            .p(px(10.))
                            .rounded(px(RADIUS_SM))
                            .bg(p.surface())
                            .border_1()
                            .border_color(p.border())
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
                                            .child(ui.title_md(server.name.clone()))
                                            .child(transport_badge)
                                            .child(scope_badge)
                                            .child(ui.micro(origin_label).text_color(p.muted())),
                                    )
                                    .child(
                                        ui.btn_danger(
                                            ("agent-mcp-remove", i),
                                            ui.l.t("ui.agent_mcp_remove"),
                                            this.focus.get(format!("agent-mcp-remove:{i}"), cx),
                                        )
                                        .on_activate(
                                            cx,
                                            move |this, _window, cx| {
                                                let id = server_id.clone();
                                                this.st.update(cx, |s, cx| {
                                                    s.remove_mcp_server(&id, cx);
                                                });
                                            },
                                        ),
                                    ),
                            )
                            .child(ui.mono(preview, TEXT_SMALL).text_color(p.text2()))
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
                .items_center()
                .justify_between()
                .child(ui.headline_md(ui.l.t("ui.agent_tab_swarm")))
                .child(
                    ui.btn_secondary(
                        "agent-swarm-toggle",
                        toggle_label,
                        this.focus.get("agent-swarm-toggle", cx),
                    )
                    .on_activate(cx, |this, _window, cx| {
                        this.st.update(cx, |s, cx| {
                            s.agent.toggle_swarm_pause();
                            cx.notify();
                        });
                    }),
                ),
        )
        .child(
            ui.body_sm(format!(
                "{} · {} tarefas",
                agent.swarm_status, agent.swarm_task_count
            ))
            .text_color(p.text2()),
        )
        .into_any_element()
}
