//! Gerador dinâmico: modo, pedido, detalhes opcionais e resultado; e captura opcional de conversa aberta (mascarada).

use super::logic::GenMode;
use super::{assist, logic};
use crate::app::PromptLens;
use crate::i18n::L;
use crate::theme::{RADIUS_FULL, RADIUS_MD, RADIUS_SM};
use crate::views::area;
use crate::views::history::short;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    Context, Div, FontWeight, ParentElement, Role, Styled, Toggled, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputState, Textarea, TextareaState};
use promptlens_core::agent_chat::Conversation;
use promptlens_core::agent_hub::AgentHub;
use promptlens_core::context::secrets::redact_attachment_detailed;
use promptlens_core::providers::ChatRole;
use promptlens_core::remote::SourceAttachmentId;
use promptlens_core::swarm::{
    SwarmContextNote, SwarmTemplateGroup, SwarmTemplateId, TeamworkPath, WorkspaceIsolation,
    all_swarm_template_specs, swarm_template_spec,
};

pub fn render_side(
    this: &PromptLens,
    ui: &Ui,
    s: &crate::state::AppState,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let specs = all_swarm_template_specs();

    let mut side = div().child(area::side_header(
        ui,
        l.t("ui.nav_swarm"),
        l.t("ui.swarm_subtitle"),
    ));

    for group in [SwarmTemplateGroup::Swarm, SwarmTemplateGroup::MultiAgent] {
        side = side.child(
            div().pt(px(8.)).pb(px(2.)).child(
                ui.micro(l.t(logic::group_label_key(group)))
                    .text_color(ui.p.muted()),
            ),
        );
        for spec in specs.iter().filter(|item| item.group == group) {
            let id = spec.id;
            let key = format!("swarm-tpl:{}", id.as_str());
            let active = this.areas.swarm.is_picked(id);
            side = side.child(
                area::side_item(
                    ui,
                    super::element_id(key.clone()),
                    logic::template_glyph(id),
                    l.t(logic::template_title_key(id)),
                    active,
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    super::pick_template(this, id, window, cx);
                }),
            );
        }
    }

    if s.agents().is_some() {
        side = side.child(
            div().pt(px(8.)).child(
                area::side_action(
                    ui,
                    "swarm-use-chat",
                    l.t("ui.swarm_use_chat"),
                    this.focus.get("swarm-use-chat", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    use_open_chat(this, window, cx);
                }),
            ),
        );
    }

    if let Some(hub) = s.agents() {
        let runs = this.areas.swarm.cached_runs(hub);
        if !runs.is_empty() {
            side = side.child(
                div().pt(px(10.)).pb(px(2.)).child(
                    ui.micro(l.f("ui.swarm_saved_history", &[("n", &runs.len().to_string())]))
                        .text_color(ui.p.muted()),
                ),
            );
            for run in runs.iter().take(5) {
                let state = logic::run_state(run);
                let id = run.id.clone();
                let key = format!("swarm-hist:{id}");
                side = side.child(
                    area::side_item(
                        ui,
                        super::element_id(key.clone()),
                        state.glyph(),
                        short(&run.plan.goal, 40),
                        false,
                        this.focus.get(key, cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        super::open_run(this, id.clone(), window, cx);
                    }),
                );
            }
            side = side.child(
                area::side_action(
                    ui,
                    "swarm-runs-open",
                    l.t("ui.swarm_all_saved_runs"),
                    this.focus.get("swarm-runs-open", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    super::open_runs(this, window, cx);
                }),
            );
        }
    }

    side.child(area::project_context(ui, s))
}

pub fn render_main(
    this: &PromptLens,
    ui: &Ui,
    s: &crate::state::AppState,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let view = &this.areas.swarm;
    let mut main = div()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(ui.headline_md(l.t("ui.swarm_gen_title")))
                .child(ui.body_sm(l.t("ui.swarm_gen_subtitle")))
                .child(ui.divider()),
        )
        .child(mode_panel(this, ui, cx))
        .child(assist::advisor_panel(
            this,
            ui,
            logic::lang_code(s.l().0),
            cx,
        ))
        .child(textarea_field(ui, l.t("ui.swarm_goal"), &view.goal))
        .child(details(this, ui, cx))
        .child(input_field(
            ui,
            l.t("ui.swarm_refinement"),
            &view.refinement,
        ));

    let busy = view.generating.is_some();
    let label = l.t(if busy {
        "ui.swarm_generating"
    } else {
        "ui.swarm_generate"
    });
    main = main.child(
        super::actions()
            .child(
                ui.btn_primary_state(
                    "swarm-generate",
                    label,
                    Some("Ctrl+Enter"),
                    !busy,
                    this.focus.get("swarm-generate", cx),
                )
                .when(!busy, |b| b.on_activate(cx, super::generate)),
            )
            .child(
                ui.btn_confirm(
                    super::CLEAR_CONFIRM_KEY,
                    l.t("ui.swarm_clear_fields"),
                    this.is_armed(super::CLEAR_CONFIRM_KEY),
                    this.focus.get(super::CLEAR_CONFIRM_KEY, cx),
                )
                .on_activate(cx, super::clear_fields),
            ),
    );

    if let Some(error) = &view.error {
        main = main.child(area::notice(ui, error.message(l.lang()))).child(
            div().flex().child(
                ui.btn_secondary(
                    "swarm-retry",
                    l.t("ui.swarm_retry"),
                    this.focus.get("swarm-retry", cx),
                )
                .on_activate(cx, super::generate),
            ),
        );
    }
    main.children(result_panel(this, ui, cx))
        .children(view.notice.map(|key| area::notice(ui, l.t(key))))
}

/// Manual, Combinado ou Automático, com os modelos e o resumo do escolhido.
fn mode_panel(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Div {
    let l = ui.l;
    let view = &this.areas.swarm;
    let mut modes = div().flex().flex_wrap().gap(px(8.));
    for (mode, key, label) in [
        (GenMode::Manual, "swarm-mode-manual", "ui.swarm_mode_manual"),
        (
            GenMode::Combined,
            "swarm-mode-combined",
            "ui.swarm_mode_combined",
        ),
        (GenMode::Auto, "swarm-mode-auto", "ui.swarm_mode_auto"),
    ] {
        let active = view.gen_mode == mode;
        modes = modes.child(
            area::chip(
                ui,
                key,
                if active { "◉" } else { "○" },
                l.t(label),
                active,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| super::set_mode(this, mode, cx)),
        );
    }
    let hint = l.t(match view.gen_mode {
        GenMode::Manual => "ui.swarm_mode_manual_hint",
        GenMode::Combined => "ui.swarm_mode_combined_hint",
        GenMode::Auto => "ui.swarm_mode_auto_hint",
    });
    let mut panel = area::panel(ui).child(modes).child(ui.body_sm(hint));
    if view.gen_mode == GenMode::Auto {
        return panel;
    }
    let mut picks = div().flex().flex_wrap().gap(px(6.));
    for id in SwarmTemplateId::ALL {
        let key = format!("swarm-pick:{}", id.as_str());
        picks = picks.child(
            area::chip(
                ui,
                super::element_id(key.clone()),
                logic::template_glyph(id),
                l.t(logic::template_title_key(id)),
                view.is_picked(id),
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                super::pick_template(this, id, window, cx);
            }),
        );
    }
    panel = panel.child(picks);
    if view.gen_mode == GenMode::Manual {
        let template = view.draft().template;
        panel = panel.child(ui.body_sm(l.t(logic::template_short_desc_key(template))));
        for (label, body) in [
            ("ui.swarm_meta_when", logic::template_when_key(template)),
            ("ui.swarm_meta_coord", logic::template_coord_key(template)),
            ("ui.swarm_meta_verify", logic::template_verify_key(template)),
        ] {
            panel = panel.child(summary_line(ui, l.t(label), l.t(body)));
        }
    }
    panel
}

/// Modelos aplicados, motivo, avisos e o Markdown editável.
fn result_panel(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Option<Div> {
    let l = ui.l;
    let view = &this.areas.swarm;
    let (_, result) = view.result.as_ref()?;
    let names = if result.applied_templates.is_empty() {
        l.t("ui.swarm_applied_none").to_string()
    } else {
        result
            .applied_templates
            .iter()
            .map(|id| l.t(logic::template_title_key(*id)).to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut panel = area::panel(ui).child(summary_line(ui, l.t("ui.swarm_applied"), names));
    if let Some(reason) = &result.selection_reason {
        panel = panel.child(summary_line(ui, l.t("ui.swarm_reason"), reason.clone()));
    }
    for warning in &result.warnings {
        panel = panel.child(
            ui.body_sm(format!("⚠ {warning}"))
                .text_color(ui.p.warning()),
        );
    }
    let armed = this.is_armed(super::IMPROVE_CONFIRM_KEY);
    let focus = this.focus.get(super::IMPROVE_CONFIRM_KEY, cx);
    let improve = if armed {
        ui.btn_warning(
            super::IMPROVE_CONFIRM_KEY,
            l.t("ui.swarm_open_improve_replace"),
            focus,
        )
    } else {
        ui.btn_secondary(
            super::IMPROVE_CONFIRM_KEY,
            l.t("ui.swarm_open_improve"),
            focus,
        )
    };
    let copy_label = l.t(if view.copied_feedback {
        "ui.copied"
    } else {
        "ui.swarm_copy_prompt"
    });
    Some(
        panel
            .child(textarea_field(
                ui,
                l.t("ui.swarm_result"),
                &view.result_editor,
            ))
            .child(
                super::actions()
                    .child(
                        ui.btn_secondary(
                            "swarm-copy",
                            copy_label,
                            this.focus.get("swarm-copy", cx),
                        )
                        .on_activate(cx, super::copy_prompt),
                    )
                    .child(improve.on_activate(cx, super::open_in_improve))
                    .child(
                        ui.btn_secondary(
                            "swarm-save-quick",
                            l.t("ui.swarm_save_quick"),
                            this.focus.get("swarm-save-quick", cx),
                        )
                        .on_activate(cx, super::save_to_quick),
                    ),
            ),
    )
}

/// Campos opcionais que seguem como contexto para a IA. As opções próprias do modelo só aparecem
/// no modo Manual.
fn details(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Div {
    let l = ui.l;
    let p = ui.p;
    let view = &this.areas.swarm;
    let draft = view.draft();
    let spec = swarm_template_spec(draft.template);
    let manual = view.gen_mode == GenMode::Manual;
    let open = view.details_open;
    let title = l.t("ui.swarm_details");
    let toggle = ui
        .btn_ghost(
            "swarm-details-toggle",
            format!("{} {title}", if open { "▾" } else { "▸" }),
            this.focus.get("swarm-details-toggle", cx),
        )
        .on_activate(cx, |this, _, cx| {
            this.areas.swarm.details_open = !this.areas.swarm.details_open;
            cx.notify();
        });
    let mut form = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().flex().child(toggle));
    if !open {
        return form.children(context_notes(this, ui, cx));
    }
    form = form
        .child(textarea_field(
            ui,
            l.t(if manual {
                logic::slices_label_key(draft.template, draft.teamwork_path)
            } else {
                "ui.swarm_slices_any"
            }),
            &view.slices,
        ))
        .children(assist::slices_extra(this, ui, cx));

    if manual && spec.supports_workspace_isolation {
        let mut row = div().flex().flex_wrap().gap(px(8.));
        for ws in [
            WorkspaceIsolation::Shared,
            WorkspaceIsolation::PerWorkerCopy,
        ] {
            let key = format!(
                "swarm-ws:{}",
                match ws {
                    WorkspaceIsolation::Shared => "shared",
                    WorkspaceIsolation::PerWorkerCopy => "isolated",
                }
            );
            let active = draft.workspace_isolation == ws;
            row = row.child(
                area::chip(
                    ui,
                    super::element_id(key.clone()),
                    if ws == WorkspaceIsolation::Shared {
                        "▦"
                    } else {
                        "◫"
                    },
                    l.t(logic::workspace_label_key(ws)),
                    active,
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    this.areas.swarm.draft_mut().workspace_isolation = ws;
                    this.areas.swarm.reset_feedback();
                    super::persist_draft(this, cx);
                    cx.notify();
                }),
            );
        }
        form = form.child(field_block(ui, l.t("ui.swarm_ws_label"), row));
    }

    if manual && spec.supports_verifier_model {
        form = form.child(input_field(
            ui,
            l.t("ui.swarm_verifier_model"),
            &view.verifier_model,
        ));
    }

    if manual
        && matches!(
            draft.template,
            SwarmTemplateId::Boost | SwarmTemplateId::Teamwork
        )
    {
        let on = draft.lean_mode;
        let label = l.t("ui.swarm_lean_mode");
        let switch_pill = div()
            .w(px(36.))
            .h(px(20.))
            .rounded(px(RADIUS_FULL))
            .border_1()
            .flex()
            .items_center()
            .px(px(2.))
            .when(on, |d| {
                d.bg(p.primary()).border_color(p.primary()).justify_end()
            })
            .when(!on, |d| {
                d.bg(p.hover())
                    .border_color(p.border_control())
                    .justify_start()
            })
            .child(div().size(px(14.)).rounded(px(RADIUS_FULL)).bg(if on {
                p.on_primary()
            } else {
                p.text2()
            }));
        let row = div()
            .id("swarm-lean-mode")
            .flex()
            .items_center()
            .gap(px(8.))
            .cursor_pointer()
            .focusable_primary_ring(this.focus.get("swarm-lean-mode", cx), p)
            .role(Role::Switch)
            .aria_label(label.clone())
            .aria_toggled(Toggled::from(on))
            .on_activate(cx, move |this, _, cx| {
                let lean = !this.areas.swarm.draft().lean_mode;
                this.areas.swarm.draft_mut().lean_mode = lean;
                this.areas.swarm.reset_feedback();
                super::persist_draft(this, cx);
                cx.notify();
            })
            .child(switch_pill)
            .child(ui.body_sm(label).text_color(p.text()));
        form = form.child(row);
    }

    if manual && spec.supports_teamwork_path {
        let mut row = div().flex().flex_wrap().gap(px(8.));
        for path in TeamworkPath::ALL {
            let key = format!("swarm-tw:{}", path.as_str());
            let active = draft.teamwork_path == path;
            row = row.child(
                area::chip(
                    ui,
                    super::element_id(key.clone()),
                    "◎",
                    l.t(logic::teamwork_path_label_key(path)),
                    active,
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    super::select_teamwork_path(this, path, window, cx);
                }),
            );
        }
        form = form
            .child(field_block(ui, l.t("ui.swarm_tw_path_label"), row))
            .child(input_field(
                ui,
                l.t("ui.swarm_tw_done"),
                &view.teamwork_done,
            ))
            .child(input_field(
                ui,
                l.t("ui.swarm_tw_keep"),
                &view.teamwork_keep,
            ))
            .child(input_field(
                ui,
                l.t("ui.swarm_tw_check"),
                &view.teamwork_check,
            ));
    }

    if manual && spec.supports_subagent_target {
        form = form.child(input_field(
            ui,
            l.t("ui.swarm_subagent_target"),
            &view.subagent_target,
        ));
    }

    form = form
        .child(textarea_field(
            ui,
            l.t("ui.swarm_constraints"),
            &view.constraints,
        ))
        .child(textarea_field(
            ui,
            l.t("ui.swarm_verification"),
            &view.verification,
        ));

    form.children(context_notes(this, ui, cx))
}

/// Trechos anexados (conversa aberta, fontes), sempre visíveis porque seguem com o pedido.
fn context_notes(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Option<Div> {
    let l = ui.l;
    let p = ui.p;
    let draft = this.areas.swarm.draft();
    if draft.context_notes.is_empty() {
        return None;
    }
    let mut notes = div().flex().flex_wrap().gap(px(6.));
    for (idx, note) in draft.context_notes.iter().enumerate() {
        let key = format!("swarm-note-rm:{idx}");
        notes = notes.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .py(px(4.))
                .max_w_full()
                .min_w_0()
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(p.border())
                .bg(p.card())
                .child(
                    ui.micro(note.label.clone())
                        .min_w_0()
                        .truncate()
                        .text_color(p.text()),
                )
                .child(
                    ui.btn_ghost(super::element_id(key.clone()), "×", this.focus.get(key, cx))
                        .flex_none()
                        .on_activate(cx, move |this, _, cx| {
                            if idx < this.areas.swarm.draft().context_notes.len() {
                                this.areas.swarm.draft_mut().context_notes.remove(idx);
                                this.areas.swarm.reset_feedback();
                                cx.notify();
                            }
                        }),
                ),
        );
    }
    Some(field_block(
        ui,
        l.f(
            "ui.swarm_context_count",
            &[("n", &draft.context_notes.len().to_string())],
        ),
        notes,
    ))
}

fn summary_line(
    ui: &Ui,
    label: impl Into<gpui::SharedString>,
    body: impl Into<gpui::SharedString>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(1.))
        .child(
            ui.micro(label)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ui.p.text2()),
        )
        .child(ui.body_sm(body).text_color(ui.p.text()))
}

fn field_block(ui: &Ui, label: impl Into<gpui::SharedString>, control: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(ui.label(label).text_color(ui.p.text()))
        .child(control)
}

fn input_field(
    ui: &Ui,
    label: impl Into<gpui::SharedString>,
    state: &gpui::Entity<InputState>,
) -> Div {
    let p = ui.p;
    field_block(
        ui,
        label,
        div()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.surface())
            .px(px(8.))
            .py(px(4.))
            .child(Input::new(state).cleanable(false)),
    )
}

fn textarea_field(
    ui: &Ui,
    label: impl Into<gpui::SharedString>,
    state: &gpui::Entity<TextareaState>,
) -> Div {
    let p = ui.p;
    field_block(
        ui,
        label,
        div()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.surface())
            .px(px(8.))
            .py(px(4.))
            .child(Textarea::new(state)),
    )
}

pub fn conversation_notes(conversation: &Conversation, l: L) -> Vec<SwarmContextNote> {
    let mut notes = Vec::new();
    let turns: Vec<String> = conversation
        .context()
        .into_iter()
        .map(|m| {
            let who = match m.role {
                ChatRole::User => l.t("ui.swarm_you"),
                _ => l.t("ui.swarm_agent"),
            };
            format!("{who}: {}", m.text)
        })
        .collect();
    if !turns.is_empty() {
        let name = if conversation.title.is_empty() {
            l.t("ui.swarm_chat_name").to_string()
        } else {
            conversation.title.clone()
        };
        let masked = redact_attachment_detailed(&name, &turns.join("\n\n")).text;
        notes.push(SwarmContextNote {
            label: name,
            text: masked,
            source: None,
        });
    }
    notes
}

fn open_chat_notes(hub: &AgentHub, l: L) -> (u64, Vec<SwarmContextNote>) {
    let drop_cursor = hub.swarm().drop_seq();
    let Some(id) = hub.chat().current_id() else {
        return (drop_cursor, Vec::new());
    };
    let Some(conversation) = hub.chat().get(&id) else {
        return (drop_cursor, Vec::new());
    };
    let mut notes = conversation_notes(&conversation, l);
    for att in hub.draft(&id).attachments {
        let masked = redact_attachment_detailed(&att.name, &att.text).text;
        notes.push(SwarmContextNote {
            label: att.name,
            text: masked,
            source: SourceAttachmentId::parse(&att.id),
        });
    }
    (drop_cursor, notes)
}

fn use_open_chat(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let l = this.st.read(cx).l();
    this.run_agent(
        window,
        cx,
        move |hub| async move { open_chat_notes(&hub, l) },
        |this, (drop_cursor, notes), _, cx| {
            this.areas.swarm.clear_copied_feedback();
            if notes.is_empty() {
                this.areas.swarm.notice = Some("ui.swarm_chat_empty");
            } else {
                this.areas.swarm.draft_mut().context_notes = notes;
                this.areas.swarm.drop_cursor = drop_cursor;
                if let Some(hub) = this.agents(cx) {
                    this.areas.swarm.sync_dropped_sources(&hub);
                }
                this.areas.swarm.notice =
                    Some(if this.areas.swarm.draft().context_notes.is_empty() {
                        "ui.swarm_chat_empty"
                    } else {
                        "ui.swarm_chat_loaded"
                    });
            }
        },
    );
}
