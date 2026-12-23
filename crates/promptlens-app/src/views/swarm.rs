//! Área **Enxame**: planejar, acompanhar e entregar uma execução.
//!
//! O plano e as execuções vivem no serviço; aqui ficam só a tela aberta, os campos e os avisos.

mod logic;
mod plan;
mod run;

use super::area;
use crate::app::{self, PromptLens};
use crate::i18n::L;
use crate::markdown::IncrementalMarkdown;
use crate::state::{AppState, Tab};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_SMALL};
use crate::views::history::short;
use crate::widgets::{KeyboardControl as _, Ui, spoken};
use gpui::{
    AnyElement, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, ParentElement, Role,
    SharedString, Stateful, Styled, Subscription, Toggled, Window, div, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use logic::{Screen, Target};
use promptlens_core::agent_chat::Conversation;
use promptlens_core::swarm::{SwarmDraft, SwarmStart};
use std::cell::RefCell;

/// Campos e escolhas de tela.
pub struct View {
    screen: Screen,
    goal: Entity<TextareaState>,
    criteria: Entity<TextareaState>,
    interview: [Entity<InputState>; 3],
    routine_inputs: [Entity<TextareaState>; 4],
    title: Entity<InputState>,
    instructions: Entity<TextareaState>,
    model_filter: Entity<InputState>,
    answer: Entity<TextareaState>,
    /// Tarefa aberta para edição no plano.
    task: Option<String>,
    picking: bool,
    variant_preview: bool,
    variant_notice: Option<&'static str>,
    starting: bool,
    refusal: Option<SwarmStart>,
    sources_open: bool,
    notice: Option<&'static str>,
    /// Só um texto do enxame aparece por vez.
    markdown: RefCell<IncrementalMarkdown>,
}

impl View {
    pub fn new(window: &mut Window, cx: &mut Context<PromptLens>, l: L) -> Self {
        Self {
            screen: Screen::default(),
            goal: app::textarea(window, cx, &l.t("ui.swarm_goal_hint"), (3, 8)),
            criteria: app::textarea(window, cx, &l.t("ui.swarm_criteria_hint"), (2, 8)),
            interview: std::array::from_fn(|_| app::input(window, cx, "")),
            routine_inputs: std::array::from_fn(|_| app::textarea(window, cx, "", (1, 5))),
            title: app::input(window, cx, ""),
            instructions: app::textarea(window, cx, "", (2, 6)),
            model_filter: app::input(window, cx, &l.t("ui.swarm_model_filter")),
            answer: app::textarea(window, cx, "", (2, 6)),
            task: None,
            picking: false,
            variant_preview: false,
            variant_notice: None,
            starting: false,
            refusal: None,
            sources_open: false,
            notice: None,
            markdown: RefCell::default(),
        }
    }

    pub fn subscribe(
        &self,
        window: &mut Window,
        cx: &mut Context<PromptLens>,
    ) -> Vec<Subscription> {
        let mut subs = vec![
            on_change(&self.goal, window, cx, plan::goal_changed),
            on_change(&self.criteria, window, cx, plan::criteria_changed),
            on_change(&self.title, window, cx, plan::task_changed),
            on_change(&self.instructions, window, cx, plan::task_changed),
            // Filtro e resposta só redesenham a lista e o botão.
            on_change(&self.model_filter, window, cx, |_, _, _| {}),
            on_change(&self.answer, window, cx, |_, _, _| {}),
        ];
        for (index, input) in self.interview.iter().enumerate() {
            subs.push(on_change(input, window, cx, move |this, window, cx| {
                plan::interview_changed(this, index, window, cx)
            }));
        }
        for (index, input) in self.routine_inputs.iter().enumerate() {
            subs.push(on_change(input, window, cx, move |this, window, cx| {
                plan::routine_input_changed(this, index, window, cx)
            }));
        }
        subs
    }

    pub fn set_placeholders(&self, l: L, window: &mut Window, cx: &mut Context<PromptLens>) {
        self.goal.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_goal_hint"), window, cx)
        });
        self.criteria.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_criteria_hint"), window, cx)
        });
        self.model_filter.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_model_filter"), window, cx)
        });
    }
}

fn on_change<T: EventEmitter<InputEvent> + 'static>(
    entity: &Entity<T>,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    handler: impl Fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>) + 'static,
) -> Subscription {
    cx.subscribe_in(
        entity,
        window,
        move |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                handler(this, window, cx);
                cx.notify();
            }
        },
    )
}

/// Ação principal da tela (`Ctrl+Enter`).
pub fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    match this.areas.swarm.screen.clone() {
        Screen::Runs => plan::open(this, window, cx),
        Screen::Scope => go(this, Screen::Mode, window, cx),
        Screen::Mode => go(this, Screen::Roles, window, cx),
        Screen::Roles => plan::start(this, window, cx),
        Screen::Run(id) => run::confirm(this, &id, window, cx),
        Screen::Output { run, target } => run::confirm_output(this, &run, &target, window, cx),
    }
}

/// `Esc`: verdadeiro se voltou um passo dentro da área.
pub fn back(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) -> bool {
    if this.areas.swarm.picking {
        this.areas.swarm.picking = false;
        focus(this, "swarm-pick", window, cx);
        cx.notify();
        return true;
    }
    let Some(previous) = logic::back_of(&this.areas.swarm.screen) else {
        return false;
    };
    go(this, previous, window, cx);
    true
}

/// A área acabou de ser aberta.
pub fn entered(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let screen = this.areas.swarm.screen.clone();
    let gone = match &screen {
        Screen::Runs => false,
        Screen::Scope | Screen::Mode | Screen::Roles => hub.swarm().draft().is_none(),
        Screen::Run(id) | Screen::Output { run: id, .. } => hub.swarm().run(id).is_none(),
    };
    go(this, if gone { Screen::Runs } else { screen }, window, cx);
}

/// Leva um pedido pronto da conversa para um plano novo. Nada é enviado: a pessoa ainda escolhe
/// modo e papéis e confirma. Um plano já em montagem não é substituído.
pub(super) fn delegate(
    this: &mut PromptLens,
    goal: &str,
    conversation: &Conversation,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.set_tab(Tab::Swarm, window, cx);
    plan::open_with_goal(this, goal, conversation, window, cx);
}

/// Abre uma tela da área, recarrega os campos e põe o foco no principal.
fn go(this: &mut PromptLens, screen: Screen, window: &mut Window, cx: &mut Context<PromptLens>) {
    let view = &mut this.areas.swarm;
    view.screen = screen;
    view.picking = false;
    view.variant_preview = false;
    view.variant_notice = None;
    view.refusal = None;
    view.notice = None;
    // A resposta digitada vale só para a execução em que foi escrita.
    if view.screen == Screen::Runs {
        view.sources_open = false;
        view.answer
            .clone()
            .update(cx, |i, cx| i.set_value("", window, cx));
    }
    if view.screen == Screen::Roles {
        plan::prepare_roles(this, cx);
    }
    plan::load_fields(this, window, cx);
    focus_main(this, window, cx);
    cx.notify();
}

fn focus(
    this: &PromptLens,
    key: impl Into<String>,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.focus.get(key, cx).focus(window, cx);
}

fn focus_main(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let view = &this.areas.swarm;
    match view.screen.clone() {
        Screen::Runs => focus(this, "swarm-plan", window, cx),
        Screen::Scope => view.goal.clone().update(cx, |i, cx| i.focus(window, cx)),
        Screen::Mode => {
            let mode = this
                .agents(cx)
                .and_then(|hub| hub.swarm().draft())
                .map(|d| d.plan.mode);
            if let Some(mode) = mode {
                focus(this, plan::mode_key(mode), window, cx);
            }
        }
        Screen::Roles => {
            if view.task.is_some() {
                view.title.clone().update(cx, |i, cx| i.focus(window, cx));
            } else {
                focus(this, "swarm-cta", window, cx);
            }
        }
        Screen::Run(id) => run::focus_main(this, &id, window, cx),
        Screen::Output { .. } => focus(this, "swarm-back", window, cx),
    }
}

/// Apaga uma execução, com dois cliques.
fn delete_run(
    this: &mut PromptLens,
    id: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if !this.confirm_click(&delete_key(&id), cx) {
        return;
    }
    if matches!(&this.areas.swarm.screen, Screen::Run(open) | Screen::Output { run: open, .. } if *open == id)
    {
        go(this, Screen::Runs, window, cx);
    }
    this.run_agent(
        window,
        cx,
        move |hub| async move { hub.swarm().delete(&id).await.is_ok() },
        |this, deleted, _, _| {
            if !deleted {
                this.areas.swarm.notice = Some("ui.swarm_delete_failed");
            }
        },
    );
}

fn delete_key(id: &str) -> String {
    format!("swarm-delete:{id}")
}

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let Some(hub) = s.agents() else {
        return area::frame("swarm", ui, width, div(), area::unavailable(ui, s));
    };
    // Cada tela tem a sua rolagem.
    let (id, columns) = match &this.areas.swarm.screen {
        Screen::Runs => ("swarm-runs", None),
        Screen::Scope => ("swarm-scope", plan::render(this, ui, s, hub, cx)),
        Screen::Mode => ("swarm-mode", plan::render(this, ui, s, hub, cx)),
        Screen::Roles => ("swarm-roles", plan::render(this, ui, s, hub, cx)),
        Screen::Run(run) => ("swarm-run", run::render(this, ui, s, hub, run, None, cx)),
        Screen::Output { run, target } => (
            "swarm-output",
            run::render(this, ui, s, hub, run, Some(target), cx),
        ),
    };
    // Plano iniciado ou execução apagada em outra janela: volta para a lista.
    let (side, main) = columns.unwrap_or_else(|| home(this, ui, s, hub, cx));
    area::frame(id, ui, width, side, main)
}

fn home(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &promptlens_core::agent_hub::AgentHub,
    cx: &Context<PromptLens>,
) -> (Div, Div) {
    let l = ui.l;
    let swarm = hub.swarm();
    let plan_label = if swarm.draft().is_some() {
        l.t("ui.swarm_continue_plan")
    } else {
        l.t("ui.swarm_plan")
    };
    let side = div()
        .child(area::side_header(
            ui,
            l.t("ui.nav_swarm"),
            l.t("ui.swarm_subtitle"),
        ))
        .child(
            area::side_action(
                ui,
                "swarm-new",
                plan_label.clone(),
                this.focus.get("swarm-new", cx),
            )
            .on_activate(cx, plan::open),
        )
        .child(area::project_context(ui, s));

    let runs = swarm.runs();
    let mut main = div()
        .child(area::main_title(ui, l.t("ui.swarm_runs")))
        .children(
            this.areas
                .swarm
                .notice
                .map(|key| area::notice(ui, l.t(key))),
        );
    if !swarm.loaded() {
        main = main.child(muted(ui, l.t("ui.swarm_runs_loading")));
    } else if runs.is_empty() {
        main = main.child(muted(ui, l.t("ui.swarm_runs_empty")));
    }
    let unreadable = swarm.unreadable();
    if unreadable > 0 {
        main = main.child(area::notice(
            ui,
            l.f("ui.swarm_unreadable", &[("n", &unreadable.to_string())]),
        ));
    }
    let rows = runs.into_iter().map(|run| {
        let state = logic::run_state(&run);
        let mut parts = vec![
            l.t(logic::plan_label(&run.plan)).to_string(),
            l.t(state.label()).to_string(),
            run.plan
                .project_name
                .clone()
                .unwrap_or_else(|| l.t("ui.swarm_no_project").to_string()),
        ];
        if swarm.is_private(&run.id) {
            parts.push(l.t("ui.swarm_private_tag").to_string());
        }
        let (open, remove) = (run.id.clone(), run.id.clone());
        let key = delete_key(&run.id);
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                area::row(
                    ui,
                    element_id(format!("swarm-open:{}", run.id)),
                    state.glyph(),
                    short(&run.plan.goal, 90),
                    parts.join(" · "),
                    this.focus.get(format!("swarm-open:{}", run.id), cx),
                )
                .flex_1()
                .min_w_0()
                .on_activate(cx, move |this, window, cx| {
                    go(this, Screen::Run(open.clone()), window, cx)
                }),
            )
            .child(
                ui.btn_confirm(
                    element_id(key.clone()),
                    l.t("ui.swarm_delete"),
                    this.is_armed(&key),
                    this.focus.get(key.clone(), cx),
                )
                .flex_none()
                .on_activate(cx, move |this, window, cx| {
                    delete_run(this, remove.clone(), window, cx)
                }),
            )
    });
    let main = main
        .child(div().flex().flex_col().gap(px(4.)).children(rows))
        .child(
            area::cta(
                ui,
                "swarm-plan",
                plan_label,
                true,
                this.focus.get("swarm-plan", cx),
            )
            .on_activate(cx, plan::open),
        );
    (side, main)
}

// --- Peças da área ---

fn element_id(key: String) -> ElementId {
    ElementId::Name(key.into())
}

fn muted(ui: &Ui, text: impl Into<SharedString>) -> Div {
    ui.body_sm(text).text_color(ui.p.muted())
}

/// Botões secundários lado a lado, quebrando linha quando a janela é estreita.
fn actions() -> Div {
    div().flex().flex_wrap().items_center().gap(px(8.))
}

/// Etiqueta só de leitura.
fn tag(ui: &Ui, glyph: &'static str, label: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .min_w_0()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(ui.p.border())
        .bg(ui.p.card())
        .child(ui.label(glyph).flex_none())
        .child(ui.label(label).min_w_0().truncate().text_color(ui.p.text()))
}

/// Opção de marcar.
fn check_row(
    ui: &Ui,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    focus: FocusHandle,
) -> Stateful<Div> {
    let p = ui.p;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(8.))
        .py(px(6.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.surface())
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(focus, p)
        .role(Role::CheckBox)
        .aria_toggled(Toggled::from(checked))
        .child(ui.checkbox_mark(checked).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(TEXT_SMALL))
                .line_height(px(18.))
                .text_color(p.text())
                .child(spoken(label)),
        )
}

/// Linha só de leitura, com o mesmo desenho das que abrem algo.
fn line(
    ui: &Ui,
    glyph: &'static str,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(5.))
        .py(px(11.))
        .child(
            div()
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_SM))
                .bg(ui.p.card())
                .text_color(ui.p.text())
                .child(glyph),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(ui.title_md(title).truncate())
                .child(ui.body_sm(subtitle)),
        )
}

/// O plano em montagem, se houver.
fn draft(this: &PromptLens, cx: &gpui::App) -> Option<SwarmDraft> {
    this.agents(cx)?.swarm().draft()
}

/// Passa de uma saída para outra sem sair da execução.
fn open_output(
    this: &mut PromptLens,
    run: String,
    target: Target,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    go(this, Screen::Output { run, target }, window, cx);
}
