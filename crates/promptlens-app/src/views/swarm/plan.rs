//! Planejar em etapas: escopo e fontes, modo, papéis, contas e limites.

use super::logic::{self, MAX_ROUNDS, Screen};
use super::{actions, check_row, draft, element_id, focus, go, muted, tag};
use crate::app::{PromptLens, framed_input};
use crate::i18n::L;
use crate::state::AppState;
use crate::views::area;
use crate::views::history::short;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{Context, Div, Entity, ParentElement, Styled, Window, div, prelude::*, px};
use gpui_component::input::{Textarea, TextareaState};
use promptlens_core::agent_hub::AgentHub;
use promptlens_core::context::secrets::redact_attachment_detailed;
use promptlens_core::providers::ChatRole;
use promptlens_core::storage::new_id;
use promptlens_core::swarm::{
    AccountRef, SwarmBudget, SwarmContext, SwarmDraft, SwarmMode, SwarmPlan, SwarmRole, SwarmSeat,
    SwarmTaskSpec, crew_plan, estimate_calls, pilot_routine, routine_plan,
};
use std::collections::BTreeMap;

/// Modelos mostrados de uma vez; o filtro alcança os demais.
const SHOWN_MODELS: usize = 30;

const INTERVIEW: [(&str, &str); 3] = [
    ("ui.swarm_q_done", "ui.swarm_pre_done"),
    ("ui.swarm_q_keep", "ui.swarm_pre_keep"),
    ("ui.swarm_q_check", "ui.swarm_pre_check"),
];

pub(super) fn mode_key(mode: SwarmMode) -> String {
    format!("swarm-mode:{mode:?}")
}

fn seats(s: &AppState) -> Vec<SwarmSeat> {
    logic::seat_options(&s.profiles, |p| {
        s.catalog(&p.id, &p.preset, &p.base_url)
            .map(|(models, _)| models.clone())
            .unwrap_or_default()
    })
}

/// Conta e modelo com que um plano novo começa.
fn default_seat(this: &PromptLens, cx: &gpui::App) -> Option<SwarmSeat> {
    let s = this.st.read(cx);
    let chosen = s.agent_profile().map(|p| p.id.clone());
    let all = seats(s);
    all.iter()
        .find(|seat| Some(&seat.account.account) == chosen.as_ref())
        .or_else(|| all.first())
        .cloned()
}

fn edit_draft(
    this: &mut PromptLens,
    cx: &mut Context<PromptLens>,
    change: impl FnOnce(&mut SwarmDraft),
) {
    this.areas.swarm.refusal = None;
    if let Some(hub) = this.agents(cx) {
        hub.swarm().edit_draft(change);
    }
    cx.notify();
}

fn edit_plan(
    this: &mut PromptLens,
    cx: &mut Context<PromptLens>,
    change: impl FnOnce(SwarmPlan) -> SwarmPlan,
) {
    edit_draft(this, cx, |d| d.plan = change(d.plan.clone()));
}

fn crew(l: L, base: &SwarmPlan, mode: SwarmMode, seat: &SwarmSeat) -> SwarmPlan {
    crew_plan(base, mode, seat, new_id, |role, number| {
        logic::task_name(l, role, number)
    })
}

/// Continua o plano em montagem ou começa um.
pub(super) fn open(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    if hub.swarm().draft().is_none() {
        let s = this.st.read(cx);
        let l = s.l();
        let base = SwarmPlan {
            id: new_id(),
            version: 1,
            mode: SwarmMode::Parallel,
            goal: String::new(),
            criteria: Vec::new(),
            budget: SwarmBudget {
                max_calls: 4,
                max_concurrency: 2,
                max_iterations: 2,
            },
            tasks: Vec::new(),
            context: Vec::new(),
            project_name: s.project.as_ref().map(|p| p.name.clone()),
            project_id: s.project.as_ref().map(|p| p.key.clone()),
            routine: None,
        };
        let plan = match default_seat(this, cx) {
            Some(seat) => crew(l, &base, base.mode, &seat),
            None => base,
        };
        hub.swarm().set_draft(Some(SwarmDraft::new(plan)));
        this.areas.swarm.task = None;
    }
    go(this, Screen::Scope, window, cx);
}

/// Plano que nasceu sem conta ganha a equipe assim que existir uma; a primeira tarefa fica aberta.
pub(super) fn prepare_roles(this: &mut PromptLens, cx: &mut Context<PromptLens>) {
    let Some(current) = draft(this, cx) else {
        return;
    };
    if current.plan.tasks.is_empty()
        && let Some(seat) = default_seat(this, cx)
    {
        let l = this.st.read(cx).l();
        edit_plan(this, cx, |p| match p.routine.clone() {
            Some(r) => routine_plan(
                &p,
                r.spec,
                &seat,
                r.subroutines,
                r.input_values,
                r.isolated_step_id,
            ),
            None => crew(l, &p, p.mode, &seat),
        });
    }
    let Some(current) = draft(this, cx) else {
        return;
    };
    let tasks = &current.plan.tasks;
    let task = &mut this.areas.swarm.task;
    if !task
        .as_ref()
        .is_some_and(|id| tasks.iter().any(|t| t.id == *id))
    {
        *task = tasks.first().map(|t| t.id.clone());
    }
}

fn set_textarea(
    area: &Entity<TextareaState>,
    value: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    area.update(cx, |i, cx| i.set_value(value, window, cx));
}

fn load_interview(
    this: &PromptLens,
    criteria: &[String],
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let l = this.st.read(cx).l();
    let inputs = this.areas.swarm.interview.clone();
    for (input, (_, prefix)) in inputs.iter().zip(INTERVIEW) {
        let value = logic::answer_of(criteria, &l.t(prefix));
        input.update(cx, |i, cx| i.set_value(value, window, cx));
    }
}

/// Os campos mostram o que o plano em montagem tem agora.
pub(super) fn load_fields(this: &PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(current) = draft(this, cx) else {
        return;
    };
    let view = &this.areas.swarm;
    let (goal, criteria) = (view.goal.clone(), view.criteria.clone());
    let (title, instructions) = (view.title.clone(), view.instructions.clone());
    let task = view.task.clone();
    set_textarea(&goal, current.plan.goal.clone(), window, cx);
    set_textarea(&criteria, current.plan.criteria.join("\n"), window, cx);
    load_interview(this, &current.plan.criteria, window, cx);
    if let Some(task) = current
        .plan
        .tasks
        .iter()
        .find(|t| Some(&t.id) == task.as_ref())
    {
        title.update(cx, |i, cx| i.set_value(task.title.clone(), window, cx));
        set_textarea(&instructions, task.instructions.clone(), window, cx);
    }
}

pub(super) fn goal_changed(
    this: &mut PromptLens,
    _window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let goal = this.areas.swarm.goal.read(cx).value().to_string();
    edit_draft(this, cx, |d| d.plan.goal = goal);
}

pub(super) fn criteria_changed(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let criteria = logic::criteria_lines(&this.areas.swarm.criteria.read(cx).value());
    load_interview(this, &criteria, window, cx);
    edit_draft(this, cx, |d| d.plan.criteria = criteria);
}

pub(super) fn interview_changed(
    this: &mut PromptLens,
    index: usize,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let (Some(current), Some(input), Some((_, prefix))) = (
        draft(this, cx),
        this.areas.swarm.interview.get(index),
        INTERVIEW.get(index),
    ) else {
        return;
    };
    let answer = input.read(cx).value().to_string();
    let prefix = this.st.read(cx).l().t(prefix);
    let criteria = logic::with_answer(current.plan.criteria, &prefix, &answer);
    let field = this.areas.swarm.criteria.clone();
    set_textarea(&field, criteria.join("\n"), window, cx);
    edit_draft(this, cx, |d| d.plan.criteria = criteria);
}

pub(super) fn task_changed(
    this: &mut PromptLens,
    _window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(id) = this.areas.swarm.task.clone() else {
        return;
    };
    let title = this.areas.swarm.title.read(cx).value().to_string();
    let instructions = this.areas.swarm.instructions.read(cx).value().to_string();
    edit_plan(this, cx, |p| {
        p.edit(&id, |t| {
            t.title = title;
            t.instructions = instructions;
        })
    });
}

/// Inicia o plano. Recusa fica na tela, sem nova tentativa sozinha.
pub(super) fn start(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(current) = draft(this, cx) else {
        return;
    };
    if !logic::can_start(
        &current,
        &seats(this.st.read(cx)),
        this.areas.swarm.starting,
    ) {
        return;
    }
    this.areas.swarm.starting = true;
    this.areas.swarm.refusal = None;
    cx.notify();
    this.run_agent(
        window,
        cx,
        |hub| async move { hub.start_swarm().await },
        |this, result, window, cx| {
            this.areas.swarm.starting = false;
            match result {
                Ok(id) => {
                    this.areas.swarm.task = None;
                    // Quem já saiu do plano não é puxado de volta.
                    if this.areas.swarm.screen == Screen::Roles {
                        go(this, Screen::Run(id), window, cx);
                    }
                }
                Err(reason) => this.areas.swarm.refusal = Some(reason),
            }
        },
    );
}

struct ChatMaterial {
    items: Vec<SwarmContext>,
    account: AccountRef,
    private: bool,
    project_name: Option<String>,
}

/// A conversa e os anexos dela como contexto, com os dados sensíveis ocultados.
fn chat_material(hub: &AgentHub, l: L) -> Option<ChatMaterial> {
    let id = hub.chat().current_id()?;
    let conversation = hub.chat().get(&id)?;
    let turns: Vec<String> = conversation
        .context()
        .into_iter()
        .map(|m| {
            let who = match m.role {
                ChatRole::User => l.t("ui.swarm_you"),
                ChatRole::Assistant => l.t("ui.swarm_agent"),
            };
            format!("{who}: {}", m.text)
        })
        .collect();
    let mut items = Vec::new();
    if !turns.is_empty() {
        let name = if conversation.title.is_empty() {
            l.t("ui.swarm_chat_name").to_string()
        } else {
            conversation.title.clone()
        };
        // O id não é de fonte remota, então o portão de fontes não o confere.
        items.push(SwarmContext {
            id: chat_context_id(&id),
            name,
            text: turns.join("\n\n"),
        });
    }
    items.extend(
        hub.draft(&id)
            .attachments
            .into_iter()
            .map(|a| SwarmContext {
                text: redact_attachment_detailed(&a.name, &a.text).text,
                id: a.id,
                name: a.name,
            }),
    );
    (!items.is_empty()).then(|| ChatMaterial {
        items,
        private: conversation.is_private(),
        account: conversation.account,
        project_name: conversation.project_name,
    })
}

fn chat_context_id(conversation: &str) -> String {
    format!("conversa:{conversation}")
}

fn use_chat(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let l = this.st.read(cx).l();
    this.run_agent(
        window,
        cx,
        move |hub| async move { chat_material(&hub, l) },
        |this, material, _, cx| {
            let Some(material) = material else {
                this.areas.swarm.notice = Some("ui.swarm_chat_empty");
                return;
            };
            this.areas.swarm.notice = None;
            edit_draft(this, cx, |d| {
                for item in material.items {
                    if d.plan.context.iter().all(|c| c.id != item.id) {
                        d.plan.context.push(item);
                    }
                }
                d.origin_account = Some(material.account);
                d.is_private |= material.private;
                if d.plan.project_name.is_none() {
                    d.plan.project_name = material.project_name;
                }
            });
        },
    );
}

fn discard(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if !this.confirm_click("swarm-discard", cx) {
        return;
    }
    if let Some(hub) = this.agents(cx) {
        hub.swarm().set_draft(None);
    }
    this.areas.swarm.task = None;
    go(this, Screen::Runs, window, cx);
}

fn set_mode(
    this: &mut PromptLens,
    mode: SwarmMode,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let l = this.st.read(cx).l();
    let changed = draft(this, cx).is_some_and(|d| d.plan.mode != mode || d.plan.routine.is_some());
    if !changed {
        return;
    }
    edit_plan(this, cx, |mut p| {
        p.routine = None;
        match p.tasks.first().map(logic::seat_of) {
            Some(seat) => crew(l, &p, mode, &seat),
            None => SwarmPlan { mode, ..p },
        }
    });
    this.areas.swarm.task = None;
    focus(this, mode_key(mode), window, cx);
}

fn select_pilot_routine(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let fallback_seat = default_seat(this, cx);
    edit_plan(this, cx, |p| {
        let seat = p
            .tasks
            .first()
            .map(logic::seat_of)
            .or(fallback_seat)
            .unwrap_or_else(|| SwarmSeat {
                account: AccountRef::new("", ""),
                model_id: String::new(),
                account_name: String::new(),
                model_name: String::new(),
            });
        let had_seat = !seat.account.account.is_empty();
        let mut next = routine_plan(
            &p,
            pilot_routine(),
            &seat,
            BTreeMap::new(),
            BTreeMap::new(),
            None,
        );
        if !had_seat {
            next.tasks.clear();
        }
        next
    });
    this.areas.swarm.task = None;
    focus(this, "swarm-routine-pilot".to_string(), window, cx);
}

fn select_task(
    this: &mut PromptLens,
    id: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let view = &mut this.areas.swarm;
    view.picking = false;
    view.task = (view.task.as_ref() != Some(&id)).then_some(id);
    load_fields(this, window, cx);
    cx.notify();
}

fn toggle_picker(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    this.areas.swarm.picking = !this.areas.swarm.picking;
    if this.areas.swarm.picking {
        let filter = this.areas.swarm.model_filter.clone();
        filter.update(cx, |i, cx| {
            i.set_value("", window, cx);
            i.focus(window, cx);
        });
    }
    cx.notify();
}

// --- Desenho ---

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &AgentHub,
    cx: &Context<PromptLens>,
) -> Option<(Div, Div)> {
    let draft = hub.swarm().draft()?;
    let main = match this.areas.swarm.screen {
        Screen::Mode => mode_step(this, ui, &draft, cx),
        Screen::Roles => roles_step(this, ui, s, &draft, cx),
        _ => scope_step(this, ui, s, hub, &draft, cx),
    };
    Some((side(this, ui, s, &draft, cx), main))
}

fn side(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    draft: &SwarmDraft,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let goal = draft.plan.goal.trim();
    let subtitle = if goal.is_empty() {
        l.t("ui.swarm_subtitle").to_string()
    } else {
        short(goal, 80)
    };
    let step = |key: &'static str, glyph, label: &'static str, screen: Screen| {
        let active = this.areas.swarm.screen == screen;
        area::side_item(ui, key, glyph, l.t(label), active, this.focus.get(key, cx))
            .on_activate(cx, move |this, window, cx| {
                go(this, screen.clone(), window, cx)
            })
    };
    div()
        .child(area::side_header(ui, l.t("ui.swarm_plan"), subtitle))
        .child(step(
            "swarm-step-scope",
            "▤",
            "ui.swarm_step_scope",
            Screen::Scope,
        ))
        .child(step(
            "swarm-step-mode",
            "⑂",
            "ui.swarm_step_mode",
            Screen::Mode,
        ))
        .child(step(
            "swarm-step-roles",
            "▥",
            "ui.swarm_step_roles",
            Screen::Roles,
        ))
        .child(
            area::side_action(
                ui,
                "swarm-all",
                l.t("ui.swarm_all_runs"),
                this.focus.get("swarm-all", cx),
            )
            .on_activate(cx, |this, window, cx| go(this, Screen::Runs, window, cx)),
        )
        .child(
            actions().child(
                ui.btn_confirm(
                    "swarm-discard",
                    l.t("ui.swarm_discard_plan"),
                    this.is_armed("swarm-discard"),
                    this.focus.get("swarm-discard", cx),
                )
                .on_activate(cx, discard),
            ),
        )
        .child(area::project_context(ui, s))
}

fn field(ui: &Ui, label: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .child(ui.field_label(ui.l.t(label)))
        .child(control)
}

fn textarea(ui: &Ui, state: &Entity<TextareaState>) -> Div {
    ui.field_frame()
        .child(Textarea::new(state).appearance(false).bordered(false))
}

fn section(ui: &Ui, title: &'static str) -> Div {
    ui.title_md(ui.l.t(title)).pt(px(6.))
}

fn scope_step(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &AgentHub,
    draft: &SwarmDraft,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let view = &this.areas.swarm;
    let private = draft.is_private || !s.prefs.agent_history;
    let chat = hub.chat().current_id().filter(|id| {
        let context = chat_context_id(id);
        draft.plan.context.iter().all(|c| c.id != context)
    });

    let items = draft.plan.context.iter().map(|item| {
        let id = item.id.clone();
        let key = format!("swarm-context:{id}");
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(ui.body_sm("▤").flex_none())
            .child(ui.text(item.name.clone()).flex_1().min_w_0().truncate())
            .child(
                ui.icon_btn(
                    element_id(key.clone()),
                    "✕",
                    l.f("ui.swarm_context_remove", &[("name", &item.name)]),
                    true,
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    edit_draft(this, cx, |d| d.plan.context.retain(|c| c.id != id));
                }),
            )
    });

    div()
        .child(area::main_title(ui, l.t("ui.swarm_new_title")))
        .when(private, |d| {
            d.child(area::notice(ui, l.t("ui.swarm_private")))
        })
        .child(field(ui, "ui.swarm_goal", textarea(ui, &view.goal)))
        .child(field(ui, "ui.swarm_criteria", textarea(ui, &view.criteria)))
        .child(section(ui, "ui.swarm_context"))
        .when(draft.plan.context.is_empty(), |d| {
            d.child(muted(ui, l.t("ui.swarm_context_none")))
        })
        .child(div().flex().flex_col().gap(px(4.)).children(items))
        .when(!draft.left_out.is_empty(), |d| {
            d.child(area::notice(
                ui,
                l.f(
                    "ui.swarm_left_out",
                    &[("names", &draft.left_out.join(", "))],
                ),
            ))
        })
        .children(chat.map(|_| {
            actions().child(
                ui.btn_secondary(
                    "swarm-use-chat",
                    l.t("ui.swarm_use_chat"),
                    this.focus.get("swarm-use-chat", cx),
                )
                .on_activate(cx, use_chat),
            )
        }))
        .children(view.notice.map(|key| area::notice(ui, l.t(key))))
        .child(
            area::cta(
                ui,
                "swarm-cta",
                l.t("ui.swarm_choose_mode"),
                true,
                this.focus.get("swarm-cta", cx),
            )
            .on_activate(cx, |this, window, cx| go(this, Screen::Mode, window, cx)),
        )
}

fn header_tags(ui: &Ui, draft: &SwarmDraft) -> Div {
    let l = ui.l;
    let project = draft
        .plan
        .project_name
        .clone()
        .unwrap_or_else(|| l.t("ui.swarm_no_project").to_string());
    div()
        .flex()
        .flex_wrap()
        .justify_between()
        .gap(px(8.))
        .child(tag(ui, "▣", project))
        .child(tag(
            ui,
            "≡",
            l.f(
                "ui.swarm_context_count",
                &[("n", &draft.plan.context.len().to_string())],
            ),
        ))
}

fn mode_step(this: &PromptLens, ui: &Ui, draft: &SwarmDraft, cx: &Context<PromptLens>) -> Div {
    let l = ui.l;
    let current = draft.plan.mode;
    let is_routine = draft.plan.routine.is_some();
    let rows = SwarmMode::ALL.into_iter().map(|mode| {
        let name = l.t(logic::mode_label(mode));
        let selected = !is_routine && mode == current;
        let title = if selected {
            format!("{name} ✓")
        } else {
            name.to_string()
        };
        let key = mode_key(mode);
        area::row(
            ui,
            element_id(key.clone()),
            logic::mode_glyph(mode),
            title,
            l.t(logic::mode_description(mode)),
            this.focus.get(key, cx),
        )
        .when(selected, |d| d.bg(ui.p.primary_tint()))
        .on_activate(cx, move |this, window, cx| set_mode(this, mode, window, cx))
    });
    let pilot_title = if is_routine {
        format!("{} ✓", l.t("ui.swarm_routine_pilot_title"))
    } else {
        l.t("ui.swarm_routine_pilot_title").to_string()
    };
    let pilot_row = area::row(
        ui,
        "swarm-routine-pilot",
        "↻",
        pilot_title,
        l.t("ui.swarm_routine_pilot_desc"),
        this.focus.get("swarm-routine-pilot", cx),
    )
    .when(is_routine, |d| d.bg(ui.p.primary_tint()))
    .on_activate(cx, select_pilot_routine);

    let panel_title = if is_routine {
        l.t("ui.swarm_routine_pilot_title").to_string()
    } else {
        l.f(
            "ui.swarm_selected",
            &[("mode", &l.t(logic::mode_label(current)))],
        )
    };
    let panel_body = if is_routine {
        l.t("ui.swarm_routine_pilot_explain")
    } else {
        l.t(logic::mode_explanation(current))
    };

    div()
        .child(area::main_title(ui, l.t("ui.swarm_new_title")))
        .child(ui.headline_lg(l.t("ui.swarm_mode_title")))
        .child(header_tags(ui, draft))
        .child(div().flex().flex_col().gap(px(4.)).children(rows))
        .child(section(ui, "ui.swarm_routine_section"))
        .child(pilot_row)
        .child(
            area::panel(ui)
                .child(ui.title_md(panel_title))
                .child(ui.text(panel_body)),
        )
        .child(
            area::cta(
                ui,
                "swarm-cta",
                l.t("ui.swarm_define"),
                true,
                this.focus.get("swarm-cta", cx),
            )
            .on_activate(cx, |this, window, cx| go(this, Screen::Roles, window, cx)),
        )
}

fn seat_line(l: L, task: &SwarmTaskSpec, seats: &[SwarmSeat]) -> String {
    if !logic::has_seat(task, seats) {
        return l.t("ui.swarm_no_seat").to_string();
    }
    format!("{} · {}", task.account_name, logic::model_of(l, task))
}

fn roles_step(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    draft: &SwarmDraft,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let view = &this.areas.swarm;
    let plan = &draft.plan;
    let seats = seats(s);
    let selected = view.task.as_deref();

    let team = plan.tasks.iter().map(|task| {
        let open = selected == Some(task.id.as_str());
        let key = format!("swarm-task:{}", task.id);
        let id = task.id.clone();
        let row = area::row(
            ui,
            element_id(key.clone()),
            if open { "▾" } else { "▸" },
            format!("{} · {}", l.t(logic::role_label(task.role)), task.title),
            seat_line(l, task, &seats),
            this.focus.get(key, cx),
        )
        .on_activate(cx, move |this, window, cx| {
            select_task(this, id.clone(), window, cx)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(row)
            .when(open, |d| {
                d.child(task_editor(this, ui, plan, task, &seats, cx))
            })
    });

    let mut main = div()
        .child(area::main_title(ui, l.t("ui.swarm_new_title")))
        .child(ui.headline_lg(l.t("ui.swarm_roles_title")))
        .child(header_tags(ui, draft));
    if seats.is_empty() {
        main = main
            .child(area::notice(ui, l.t("ui.swarm_no_account")))
            .child(
                actions().child(
                    ui.btn_secondary(
                        "swarm-models",
                        l.t("ui.swarm_open_models"),
                        this.focus.get("swarm-models", cx),
                    )
                    .on_activate(cx, |this, window, cx| this.open_provider_setup(window, cx)),
                ),
            );
    }
    main = main.child(section(ui, "ui.swarm_team"));
    if let Some(isolated) = plan
        .routine
        .as_ref()
        .and_then(|r| r.isolated_step_id.as_deref())
    {
        main = main
            .child(area::notice(
                ui,
                l.f("ui.swarm_routine_isolated_note", &[("step", isolated)]),
            ))
            .child(
                actions().child(
                    ui.btn_secondary(
                        "swarm-routine-full",
                        l.t("ui.swarm_routine_run_full"),
                        this.focus.get("swarm-routine-full", cx),
                    )
                    .on_activate(cx, |this, _, cx| {
                        edit_plan(this, cx, |p| p.with_isolated_routine_step(None));
                    }),
                ),
            );
    }
    main = main.child(div().flex().flex_col().gap(px(4.)).children(team));
    if logic::can_add_delivery(plan) {
        main = main.child(
            actions().child(
                ui.btn_secondary(
                    "swarm-add",
                    l.t("ui.swarm_add"),
                    this.focus.get("swarm-add", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    let l = this.st.read(cx).l();
                    let id = new_id();
                    edit_plan(this, cx, |p| logic::add_delivery(l, p, &id));
                    select_task(this, id, window, cx);
                }),
            ),
        );
    }
    if plan.mode == SwarmMode::Teamwork {
        main = main.child(section(ui, "ui.swarm_interview")).children(
            INTERVIEW
                .iter()
                .zip(&view.interview)
                .map(|((question, _), input)| field(ui, question, framed_input(ui, input))),
        );
    }
    main = main
        .child(section(ui, "ui.swarm_limits"))
        .child(limits(this, ui, plan, cx));
    consent_and_start(this, ui, draft, &seats, main, cx)
}

fn task_editor(
    this: &PromptLens,
    ui: &Ui,
    plan: &SwarmPlan,
    task: &SwarmTaskSpec,
    seats: &[SwarmSeat],
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let view = &this.areas.swarm;
    let mixed = plan
        .tasks
        .iter()
        .any(|t| t.account != task.account || t.model_id != task.model_id);
    let mut buttons = actions().when(!seats.is_empty(), |d| {
        d.child(
            ui.btn_secondary(
                "swarm-pick",
                l.t("ui.swarm_pick"),
                this.focus.get("swarm-pick", cx),
            )
            .on_activate(cx, toggle_picker),
        )
    });
    if mixed && logic::has_seat(task, seats) {
        let id = task.id.clone();
        buttons = buttons.child(
            ui.btn_secondary(
                "swarm-use-all",
                l.t("ui.swarm_use_all"),
                this.focus.get("swarm-use-all", cx),
            )
            .on_activate(cx, move |this, _, cx| {
                edit_plan(this, cx, |p| logic::seat_all(p, &id));
            }),
        );
    }
    if plan
        .routine
        .as_ref()
        .is_some_and(|r| r.isolated_step_id.is_none())
    {
        let id = task.id.clone();
        buttons = buttons.child(
            ui.btn_secondary(
                "swarm-isolate",
                l.t("ui.swarm_routine_run_isolated"),
                this.focus.get("swarm-isolate", cx),
            )
            .on_activate(cx, move |this, _, cx| {
                edit_plan(this, cx, |p| p.with_isolated_routine_step(Some(id.clone())));
            }),
        );
    }
    if logic::removable(plan, task) {
        let id = task.id.clone();
        buttons = buttons.child(
            ui.btn_ghost(
                "swarm-remove",
                l.t("ui.swarm_remove"),
                this.focus.get("swarm-remove", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                edit_plan(this, cx, |p| logic::remove_delivery(p, &id));
                this.areas.swarm.task = None;
                focus(this, "swarm-cta", window, cx);
            }),
        );
    }

    let mut editor = area::panel(ui)
        .child(field(
            ui,
            "ui.swarm_task_title",
            framed_input(ui, &view.title),
        ))
        .child(field(
            ui,
            "ui.swarm_task_instructions",
            textarea(ui, &view.instructions),
        ))
        .child(buttons);
    if view.picking {
        editor = editor.child(picker(this, ui, task, seats, cx));
    }
    if plan.routine.is_none() && plan.mode == SwarmMode::Parallel && task.role == SwarmRole::Worker
    {
        let others = plan.producers().filter(|t| t.id != task.id).map(|other| {
            let checked = task.depends_on.contains(&other.id);
            let (id, dependency) = (task.id.clone(), other.id.clone());
            let key = format!("swarm-after:{}", other.id);
            check_row(
                ui,
                element_id(key.clone()),
                other.title.clone(),
                checked,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                edit_plan(this, cx, |p| {
                    p.edit(&id, |t| {
                        if checked {
                            t.depends_on.retain(|d| *d != dependency);
                        } else {
                            t.depends_on.push(dependency.clone());
                        }
                    })
                });
            })
        });
        editor = editor
            .child(ui.field_label(l.t("ui.swarm_after")).pt(px(4.)))
            .children(others);
    }
    editor
}

fn picker(
    this: &PromptLens,
    ui: &Ui,
    task: &SwarmTaskSpec,
    seats: &[SwarmSeat],
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let filter = this
        .areas
        .swarm
        .model_filter
        .read(cx)
        .value()
        .to_lowercase();
    let matches: Vec<&SwarmSeat> = seats
        .iter()
        .filter(|s| {
            let text = format!("{} {} {}", s.account_name, s.model_name, s.model_id);
            text.to_lowercase().contains(filter.trim())
        })
        .collect();
    let hidden = matches.len().saturating_sub(SHOWN_MODELS);
    let rows = matches.into_iter().take(SHOWN_MODELS).map(|seat| {
        let selected = seat.account == task.account && seat.model_id == task.model_id;
        let model = if seat.model_name.is_empty() {
            l.t("ui.model_default").to_string()
        } else {
            seat.model_name.clone()
        };
        let key = format!("swarm-seat:{}:{}", seat.account.account, seat.model_id);
        let (seat, id) = (seat.clone(), task.id.clone());
        ui.menu_row(element_id(key.clone()), selected, this.focus.get(key, cx))
            .child(ui.label(if selected { "✓" } else { "○" }).flex_none())
            .child(ui.text(model).flex_1().min_w_0().truncate())
            .child(ui.micro(seat.account_name.clone()).min_w_0().truncate())
            .on_activate(cx, move |this, window, cx| {
                edit_plan(this, cx, |p| logic::seated(p, &id, &seat));
                this.areas.swarm.picking = false;
                focus(this, "swarm-pick", window, cx);
            })
    });
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(framed_input(ui, &this.areas.swarm.model_filter))
        .children(rows)
        .when(hidden > 0, |d| {
            d.child(muted(
                ui,
                l.f("ui.swarm_more_models", &[("n", &hidden.to_string())]),
            ))
        })
        .child(muted(ui, l.t("ui.swarm_models_hint")))
}

#[derive(Debug, Clone, Copy)]
enum Limit {
    Calls,
    Concurrency,
    Rounds,
}

fn set_limit(plan: &mut SwarmPlan, limit: Limit, value: i32) {
    match limit {
        Limit::Calls => plan.budget.max_calls = value,
        Limit::Concurrency => plan.budget.max_concurrency = value,
        Limit::Rounds => {
            plan.budget.max_iterations = value;
            // Mais rodadas pedem mais chamadas.
            plan.budget.max_calls = estimate_calls(plan);
        }
    }
}

fn limits(this: &PromptLens, ui: &Ui, plan: &SwarmPlan, cx: &Context<PromptLens>) -> Div {
    let l = ui.l;
    let step = |limit: Limit, label: &'static str, value: i32, max: i32| {
        let button = |less: bool| {
            let key = format!("swarm-limit:{limit:?}:{less}");
            let (glyph, tip) = if less {
                ("−", l.t("ui.swarm_decrease"))
            } else {
                ("+", l.t("ui.swarm_increase"))
            };
            let next = if less { value - 1 } else { value + 1 };
            let enabled = if less { value > 1 } else { value < max };
            ui.icon_btn(
                element_id(key.clone()),
                glyph,
                format!("{tip}: {}", l.t(label)),
                enabled,
                this.focus.get(key, cx),
            )
            .when(enabled, |b| {
                b.border_1()
                    .border_color(ui.p.border_control())
                    .on_activate(cx, move |this, _, cx| {
                        edit_draft(this, cx, |d| set_limit(&mut d.plan, limit, next));
                    })
            })
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(ui.text(l.t(label)).flex_1().min_w_0())
            .child(button(true))
            .child(ui.title_md(value.to_string()).w(px(36.)).text_center())
            .child(button(false))
    };
    let tasks = i32::try_from(plan.tasks.len()).unwrap_or(i32::MAX);
    let budget = plan.budget;
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(step(
            Limit::Calls,
            "ui.swarm_max_calls",
            budget.max_calls,
            estimate_calls(plan),
        ))
        .child(step(
            Limit::Concurrency,
            "ui.swarm_max_concurrency",
            budget.max_concurrency,
            tasks,
        ))
        // Só nestes modos a rodada muda o número de chamadas.
        .when(
            matches!(plan.mode, SwarmMode::Boost | SwarmMode::Teamwork),
            |d| {
                d.child(step(
                    Limit::Rounds,
                    "ui.swarm_max_rounds",
                    budget.max_iterations,
                    MAX_ROUNDS,
                ))
            },
        )
}

fn consent_and_start(
    this: &PromptLens,
    ui: &Ui,
    draft: &SwarmDraft,
    seats: &[SwarmSeat],
    mut main: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let plan = &draft.plan;
    let receivers = logic::receivers(l, draft);
    if !receivers.is_empty() {
        let names: Vec<&str> = receivers.iter().map(|(name, _)| name.as_str()).collect();
        let accepted = !draft.needs_consent();
        let lines = receivers.iter().map(|(name, roles)| {
            ui.body_sm(l.f(
                "ui.swarm_receives_line",
                &[("account", name), ("roles", roles)],
            ))
        });
        let mut panel = area::panel(ui)
            .child(ui.title_md(l.t("ui.swarm_receives")))
            .children(lines);
        if !plan.context.is_empty() {
            let material: Vec<&str> = plan.context.iter().map(|c| c.name.as_str()).collect();
            panel = panel
                .child(ui.body_sm(l.f("ui.swarm_sources", &[("names", &material.join(", "))])));
        }
        main = main.child(
            panel.child(
                check_row(
                    ui,
                    "swarm-consent",
                    l.f("ui.swarm_consent", &[("accounts", &names.join(", "))]),
                    accepted,
                    this.focus.get("swarm-consent", cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    edit_draft(this, cx, |d| {
                        d.consented = if accepted {
                            Default::default()
                        } else {
                            d.transfers()
                        };
                    });
                }),
            ),
        );
    }

    let estimate = estimate_calls(plan).min(plan.budget.max_calls);
    let calls = if estimate == 1 {
        l.t("ui.swarm_estimate_one").to_string()
    } else {
        l.f("ui.swarm_estimate", &[("n", &estimate.to_string())])
    };
    main = main.child(muted(ui, format!("{calls} {}", l.t("ui.swarm_usage"))));
    if plan.budget.max_calls < estimate_calls(plan) {
        main = main.child(area::notice(ui, l.t("ui.swarm_limit_low")));
    }
    let view = &this.areas.swarm;
    let mut problems = logic::plan_problems(l, plan, seats);
    if let Some(reason) = view.refusal {
        problems.push(l.t(logic::refusal_key(reason)).to_string());
    }
    main = main.children(problems.into_iter().map(|p| ui.field_error(p)));

    let enabled = logic::can_start(draft, seats, view.starting);
    let label = if view.starting {
        l.t("ui.swarm_starting")
    } else {
        l.t("ui.swarm_start")
    };
    main.child(
        area::cta(
            ui,
            "swarm-cta",
            label,
            enabled,
            this.focus.get("swarm-cta", cx),
        )
        .when(enabled, |b| b.on_activate(cx, start)),
    )
}
