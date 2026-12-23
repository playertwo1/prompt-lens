//! Acompanhar uma execução, abrir as saídas e levar o resultado adiante.

use super::logic::{self, Primary, RunState, Screen, Target};
use super::{
    actions, delete_key, delete_run, element_id, focus, go, line, muted, open_output, tag,
};
use crate::app::PromptLens;
use crate::markdown::render_parsed;
use crate::state::{AppState, Tab};
use crate::views::area;
use crate::views::history::short;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, Div, ParentElement, Styled, Window, div, prelude::*, px};
use gpui_component::input::Textarea;
use promptlens_core::agent_hub::AgentHub;
use promptlens_core::quick::MAX_QUICK_TEXT_CHARS;
use promptlens_core::swarm::{
    ArtifactRef, SwarmArtifact, SwarmEngine, SwarmMode, SwarmProject, SwarmRun, SwarmTaskSpec,
    SwarmTaskStatus, Verdict, parse_verdict,
};
use std::sync::Arc;

fn run_of(this: &PromptLens, id: &str, cx: &gpui::App) -> Option<Arc<SwarmRun>> {
    this.agents(cx)?.swarm().run(id)
}

/// Projeto aberto, para o motor recusar execução de outro.
fn open_project(s: &AppState) -> Option<SwarmProject> {
    s.project.as_ref().map(|p| SwarmProject {
        id: p.key.clone(),
        name: p.name.clone(),
    })
}

/// Ação no motor: não bloqueia e a tela acompanha pelo serviço.
fn engine(
    this: &mut PromptLens,
    id: &str,
    cx: &mut Context<PromptLens>,
    action: impl FnOnce(&SwarmEngine) -> bool,
) -> bool {
    if let Some(hub) = this.agents(cx) {
        hub.swarm().set_project(open_project(this.st.read(cx)));
    }
    let done = this
        .agents(cx)
        .and_then(|hub| hub.swarm().engine(id))
        .is_some_and(|engine| action(&engine));
    cx.notify();
    done
}

pub(super) fn focus_main(
    this: &mut PromptLens,
    id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    match run_of(this, id, cx).and_then(|run| logic::primary(&run)) {
        Some(Primary::Answer) => {
            let answer = this.areas.swarm.answer.clone();
            answer.update(cx, |i, cx| i.focus(window, cx));
        }
        Some(_) => focus(this, "swarm-cta", window, cx),
        None => focus(this, "swarm-all", window, cx),
    }
}

pub(super) fn confirm(
    this: &mut PromptLens,
    id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(run) = run_of(this, id, cx) else {
        return;
    };
    match logic::primary(&run) {
        Some(Primary::Answer) => send_answer(this, id, window, cx),
        Some(Primary::AddRound) => {
            engine(this, id, cx, SwarmEngine::add_round);
        }
        Some(Primary::Continue) => {
            if let Some(text) = logic::usable_text(this.st.read(cx).l(), &run) {
                continue_editor(this, &text, window, cx);
            }
        }
        Some(Primary::Resume) => {
            engine(this, id, cx, SwarmEngine::resume);
        }
        None => {}
    }
}

pub(super) fn confirm_output(
    this: &mut PromptLens,
    run: &str,
    target: &Target,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(run) = run_of(this, run, cx) else {
        return;
    };
    let Target::Artifact(at) = target else {
        return;
    };
    if let Some(artifact) = logic::find_artifact(&run, at)
        && !logic::is_verdict(&run, artifact)
    {
        let text = logic::readable_output(this.st.read(cx).l(), &run, &artifact.content);
        continue_editor(this, &text, window, cx);
    }
}

fn send_answer(this: &mut PromptLens, id: &str, window: &mut Window, cx: &mut Context<PromptLens>) {
    let field = this.areas.swarm.answer.clone();
    let text = field.read(cx).value().trim().to_string();
    if text.is_empty() {
        field.update(cx, |i, cx| i.focus(window, cx));
        return;
    }
    if engine(this, id, cx, |e| e.answer(&text)) {
        field.update(cx, |i, cx| i.set_value("", window, cx));
    }
}

fn continue_editor(
    this: &mut PromptLens,
    text: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.set_composer(text, window, cx);
    this.set_tab(Tab::Improve, window, cx);
}

/// Abre a Biblioteca com o texto pronto para salvar; nada é gravado sem a pessoa confirmar lá.
fn save_prompt(
    this: &mut PromptLens,
    text: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if text.chars().count() > MAX_QUICK_TEXT_CHARS {
        this.areas.swarm.notice = Some("ui.swarm_too_long");
        cx.notify();
        return;
    }
    this.set_tab(Tab::Quick, window, cx);
    this.edit_quick(None, None, Some(text), window, cx);
}

/// Grava o relatório no arquivo que a pessoa escolher.
fn export(this: &mut PromptLens, id: &str, window: &mut Window, cx: &mut Context<PromptLens>) {
    let l = this.st.read(cx).l();
    let Some(content) = run_of(this, id, cx).and_then(|run| logic::markdown(l, &run)) else {
        return;
    };
    this.areas.swarm.notice = None;
    let home = std::env::var_os("USERPROFILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let short_id: String = id.chars().take(8).collect();
    let chosen = cx.prompt_for_new_path(&home, Some(&format!("enxame-{short_id}.md")));
    cx.spawn_in(window, async move |this, cx| {
        let Ok(Ok(Some(path))) = chosen.await else {
            return;
        };
        let _ = this.update_in(cx, |this, window, cx| {
            this.run_agent(
                window,
                cx,
                |_| async move {
                    promptlens_core::runtime::shared()
                        .spawn_blocking(move || std::fs::write(path, content).is_ok())
                        .await
                        .unwrap_or(false)
                },
                |this, saved, _, _| {
                    this.areas.swarm.notice = Some(if saved {
                        "ui.swarm_exported"
                    } else {
                        "ui.swarm_export_failed"
                    });
                },
            );
        });
    })
    .detach();
}

// --- Desenho ---

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &AgentHub,
    id: &str,
    target: Option<&Target>,
    cx: &Context<PromptLens>,
) -> Option<(Div, Div)> {
    let run = hub.swarm().run(id)?;
    let main = match target {
        None => follow(this, ui, s, hub, &run, cx),
        Some(target) => output(this, ui, &run, target, cx),
    };
    Some((side(this, ui, s, &run, target, cx), main))
}

fn side(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    run: &SwarmRun,
    target: Option<&Target>,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let finished = logic::final_text(run).is_some();
    let title =
        if run.plan.mode == SwarmMode::Teamwork && logic::run_state(run) != RunState::Complete {
            "ui.swarm_milestones"
        } else if finished {
            "ui.swarm_deliveries"
        } else {
            "ui.swarm_run_title"
        };
    let subtitle = run
        .plan
        .project_name
        .clone()
        .unwrap_or_else(|| short(&run.plan.goal, 60));
    let id = run.id.clone();
    let mut side = div()
        .child(area::side_header(ui, l.t(title), subtitle))
        .child(
            area::side_item(
                ui,
                "swarm-follow",
                "◷",
                l.t("ui.swarm_follow"),
                target.is_none(),
                this.focus.get("swarm-follow", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                go(this, Screen::Run(id.clone()), window, cx)
            }),
        );
    for task in &run.plan.tasks {
        let Some(open) = logic::output_of(run, &task.id) else {
            continue;
        };
        let active = target == Some(&open);
        let key = format!("swarm-side:{}", task.id);
        let id = run.id.clone();
        side = side.child(
            area::side_item(
                ui,
                element_id(key.clone()),
                logic::status_glyph(logic::status_of(run, &task.id)),
                task.title.clone(),
                active,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                open_output(this, id.clone(), open.clone(), window, cx)
            }),
        );
    }
    if finished {
        let id = run.id.clone();
        side = side.child(
            area::side_action(
                ui,
                "swarm-side-export",
                l.t("ui.swarm_export"),
                this.focus.get("swarm-side-export", cx),
            )
            .on_activate(cx, move |this, window, cx| export(this, &id, window, cx)),
        );
    }
    side.child(
        area::side_action(
            ui,
            "swarm-all",
            l.t("ui.swarm_all_runs"),
            this.focus.get("swarm-all", cx),
        )
        .on_activate(cx, |this, window, cx| go(this, Screen::Runs, window, cx)),
    )
    .child(area::project_context(ui, s))
}

fn bullets(ui: &Ui, items: impl IntoIterator<Item = String>) -> Div {
    div().flex().flex_col().gap(px(4.)).children(
        items
            .into_iter()
            .map(|item| ui.body_sm(format!("• {item}")).text_color(ui.p.text())),
    )
}

fn titled(ui: &Ui, title: &'static str) -> Div {
    area::panel(ui).child(ui.title_md(ui.l.t(title)))
}

fn follow(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &AgentHub,
    run: &SwarmRun,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let plan = &run.plan;
    let state = logic::run_state(run);
    let revised = logic::is_revised(run);

    let mut tags = div().flex().flex_wrap().gap(px(8.)).child(tag(
        ui,
        "▣",
        plan.project_name
            .clone()
            .unwrap_or_else(|| l.t("ui.swarm_no_project").to_string()),
    ));
    let milestones = logic::milestones(run).len();
    if plan.mode == SwarmMode::Teamwork && milestones > 0 {
        tags = tags.child(tag(
            ui,
            "⚑",
            l.f(
                "ui.swarm_milestone_of",
                &[
                    ("n", &(logic::current_milestone(run) + 1).to_string()),
                    ("total", &milestones.to_string()),
                ],
            ),
        ));
    }

    let mut main = div()
        .child(area::main_title(ui, l.t(logic::plan_label(plan))))
        .child(tags)
        .child(ui.text(short(&plan.goal, 240)))
        .child(ui.title_md(format!("{} {}", state.glyph(), l.t(state.label()))));
    if hub.swarm().is_private(&run.id) {
        main = main.child(area::notice(ui, l.t("ui.swarm_private")));
    }
    if let Some(note) = state.note().filter(|_| !revised) {
        main = main.child(area::notice(ui, l.t(note)));
    }
    let in_flight = logic::stopped_in_flight(run);
    if in_flight > 0 {
        main = main.child(area::notice(
            ui,
            l.f("ui.swarm_note_in_flight", &[("n", &in_flight.to_string())]),
        ));
    }
    // De outro projeto a execução só pode ser lida.
    let here = plan.belongs_to(open_project(s).as_ref());
    if !here {
        let name = plan.project_name.clone().unwrap_or_default();
        main = main.child(area::notice(
            ui,
            l.f("ui.swarm_other_project", &[("name", &name)]),
        ));
    }
    let done = l.f(
        "ui.swarm_tasks_done",
        &[
            ("done", &logic::done_count(run).to_string()),
            ("total", &plan.tasks.len().to_string()),
        ],
    );
    let calls = l.f(
        "ui.swarm_calls_used",
        &[
            ("n", &run.calls_spent.to_string()),
            ("total", &plan.budget.max_calls.to_string()),
        ],
    );
    main = main.child(muted(ui, format!("{done} · {calls}")));
    if matches!(plan.mode, SwarmMode::Boost | SwarmMode::Teamwork) && run.iterations_used > 0 {
        main = main.child(muted(
            ui,
            l.f(
                "ui.swarm_round_of",
                &[
                    ("n", &run.iterations_used.to_string()),
                    ("total", &plan.budget.max_iterations.to_string()),
                ],
            ),
        ));
    }

    main = if revised {
        revised_summary(this, ui, run, main, cx)
    } else {
        let tasks = progress(this, ui, run, main, cx);
        panels(this, ui, run, tasks, cx)
    };
    main = problems(this, ui, run, here, main, cx);
    main = delivery(this, ui, run, main);
    controls(this, ui, s, run, main, cx)
}

/// O que se lê de uma tarefa: modelo, estado, dependências e parecer.
fn task_summary(ui: &Ui, run: &SwarmRun, task: &SwarmTaskSpec) -> String {
    let l = ui.l;
    let status = logic::status_of(run, &task.id);
    let state = match logic::seconds_of(run, &task.id) {
        Some(n) if status == SwarmTaskStatus::Completed => {
            l.f("ui.swarm_task_completed_in", &[("n", &n.to_string())])
        }
        _ => l.t(logic::status_label(status)).to_string(),
    };
    let mut parts = vec![logic::model_of(l, task), state];
    let after: Vec<&str> = task
        .depends_on
        .iter()
        .filter_map(|id| logic::spec(run, id))
        .map(|t| t.title.as_str())
        .collect();
    if !after.is_empty() {
        parts.push(l.f("ui.swarm_after_of", &[("names", &after.join(", "))]));
    }
    if let Some(review) = logic::review_by(run, &task.id) {
        parts.push(l.t(logic::review_label(review)).to_string());
    }
    parts.join(" · ")
}

/// Uma linha por tarefa; abre quando há texto para ler.
fn progress(
    this: &PromptLens,
    ui: &Ui,
    run: &SwarmRun,
    main: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let rows = run.plan.tasks.iter().map(|task| {
        let glyph = logic::status_glyph(logic::status_of(run, &task.id));
        let title = format!("{} · {}", l.t(logic::role_label(task.role)), task.title);
        let summary = task_summary(ui, run, task);
        match logic::output_of(run, &task.id) {
            Some(open) => {
                let key = format!("swarm-run-task:{}", task.id);
                let id = run.id.clone();
                area::row(
                    ui,
                    element_id(key.clone()),
                    glyph,
                    title,
                    summary,
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    open_output(this, id.clone(), open.clone(), window, cx)
                })
                .into_any_element()
            }
            None => line(ui, glyph, title, summary).into_any_element(),
        }
    });
    main.child(div().flex().flex_col().gap(px(4.)).children(rows))
}

/// Botão que abre uma versão entregue.
fn version_button(
    this: &PromptLens,
    ui: &Ui,
    run: &SwarmRun,
    key: &'static str,
    label: impl Into<gpui::SharedString>,
    at: ArtifactRef,
    cx: &Context<PromptLens>,
) -> Div {
    let id = run.id.clone();
    actions().child(
        ui.btn_secondary(key, label, this.focus.get(key, cx))
            .on_activate(cx, move |this, window, cx| {
                let target = Target::Artifact(at.clone());
                open_output(this, id.clone(), target, window, cx)
            }),
    )
}

/// O que cada modo mostra além das tarefas.
fn panels(
    this: &PromptLens,
    ui: &Ui,
    run: &SwarmRun,
    mut main: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let mode = run.plan.mode;
    if mode == SwarmMode::Teamwork {
        let open: Vec<String> = run.open_objections().map(|o| o.message.clone()).collect();
        if !open.is_empty() {
            let mut panel = area::panel(ui)
                .child(ui.title_md(l.f("ui.swarm_points", &[("n", &open.len().to_string())])))
                .child(bullets(ui, open));
            let current = logic::milestones(run)
                .get(logic::current_milestone(run))
                .and_then(|t| logic::latest_artifact(run, &t.id));
            if let Some(artifact) = current {
                let label = l.f(
                    "ui.swarm_open_version",
                    &[("n", &artifact.version.to_string())],
                );
                panel = panel.child(version_button(
                    this,
                    ui,
                    run,
                    "swarm-open-version",
                    label,
                    artifact.reference(),
                    cx,
                ));
            }
            main = main.child(
                panel
                    .child(muted(ui, l.t("ui.swarm_next_waits")))
                    .child(muted(ui, l.t("ui.swarm_not_publish"))),
            );
        }
    }
    if mode == SwarmMode::Boost {
        let criteria: Vec<String> = run
            .plan
            .criteria
            .iter()
            .filter(|c| !c.trim().is_empty())
            .cloned()
            .collect();
        let panel = titled(ui, "ui.swarm_exit");
        main = main.child(if criteria.is_empty() {
            panel.child(ui.text(l.t("ui.swarm_exit_default")))
        } else {
            panel.child(bullets(ui, criteria))
        });
    }
    if matches!(mode, SwarmMode::Boost | SwarmMode::Parallel)
        && let Some(review) = logic::last_review(run)
        && review.verdict != Verdict::Approve
        && !review.objections.is_empty()
    {
        main = main.child(
            titled(ui, logic::review_label(review)).child(bullets(ui, review.objections.clone())),
        );
    }
    if logic::run_state(run) == RunState::NeedsInput {
        let question = run
            .pending_question
            .clone()
            .filter(|q| !q.trim().is_empty())
            .unwrap_or_else(|| l.t("ui.swarm_question_default").to_string());
        main = main.child(
            area::panel(ui)
                .child(ui.title_md(question))
                .child(ui.field_label(l.t("ui.swarm_answer_label")))
                .child(
                    ui.field_frame().child(
                        Textarea::new(&this.areas.swarm.answer)
                            .appearance(false)
                            .bordered(false),
                    ),
                ),
        );
    }
    main
}

/// Resultado do Teamwork com todos os marcos aprovados.
fn revised_summary(
    this: &PromptLens,
    ui: &Ui,
    run: &SwarmRun,
    main: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let version = logic::delivered_version(run);
    let fixed = logic::fixed_objections(run);
    let changes = titled(ui, "ui.swarm_changes");
    let changes = if !fixed.is_empty() {
        changes
            .child(muted(ui, l.t("ui.swarm_fixed_points")))
            .child(bullets(ui, fixed))
    } else if version <= 1 {
        changes.child(ui.text(l.t("ui.swarm_first_approved")))
    } else {
        changes.child(ui.text(l.t("ui.swarm_final_approved")))
    };
    let mut main = main
        .child(ui.headline_md(l.f(
            "ui.swarm_milestones_approved",
            &[("n", &logic::milestones(run).len().to_string())],
        )))
        .child(muted(
            ui,
            l.f("ui.swarm_version_reviewed", &[("n", &version.to_string())]),
        ))
        .child(changes);
    if let Some(artifact) =
        logic::last_review(run).and_then(|review| logic::review_artifact(run, review))
    {
        main = main.child(version_button(
            this,
            ui,
            run,
            "swarm-open-review",
            l.t("ui.swarm_open_review"),
            artifact.reference(),
            cx,
        ));
    }
    if !run.plan.context.is_empty() {
        main = main.child(
            actions().child(
                ui.btn_secondary(
                    "swarm-check-sources",
                    l.t("ui.swarm_check_sources"),
                    this.focus.get("swarm-check-sources", cx),
                )
                .on_activate(cx, |this, _, cx| {
                    this.areas.swarm.sources_open = !this.areas.swarm.sources_open;
                    cx.notify();
                }),
            ),
        );
        if this.areas.swarm.sources_open {
            let names = run.plan.context.iter().map(|c| c.name.clone());
            main = main.child(bullets(ui, names));
        }
    }
    main
}

/// Falha parcial e resultado incerto, com texto próprio. Repetir é sempre escolha da pessoa.
fn problems(
    this: &PromptLens,
    ui: &Ui,
    run: &SwarmRun,
    here: bool,
    mut main: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    for task in &run.plan.tasks {
        let status = logic::status_of(run, &task.id);
        // No Teamwork o marco só espera a revisão: não é um problema.
        let waiting = run.plan.mode == SwarmMode::Teamwork
            && status == SwarmTaskStatus::Blocked
            && run.task(&task.id).is_none_or(|t| t.last_failure.is_none());
        let Some(key) = logic::problem_key(run, &task.id).filter(|_| !waiting) else {
            continue;
        };
        let mut panel = area::panel(ui)
            .child(ui.title_md(format!(
                "{} · {}",
                task.title,
                l.t(logic::status_label(status))
            )))
            .child(ui.text(l.t(key)));
        if here && logic::can_retry(run, &task.id) {
            let button = format!("swarm-retry:{}", task.id);
            let (id, task_id) = (run.id.clone(), task.id.clone());
            panel = panel.child(
                actions().child(
                    ui.btn_secondary(
                        element_id(button.clone()),
                        l.f("ui.swarm_retry", &[("name", &task.title)]),
                        this.focus.get(button, cx),
                    )
                    .on_activate(cx, move |this, _, cx| {
                        engine(this, &id, cx, |e| e.retry(&task_id));
                    }),
                ),
            );
        }
        main = main.child(panel);
    }
    main
}

/// Texto do modelo com a formatação aplicada.
fn rich(this: &PromptLens, ui: &Ui, text: &str) -> AnyElement {
    let parsed = this.areas.swarm.markdown.borrow_mut().update(text);
    render_parsed(ui.p, &ui.fonts, &parsed)
}

/// Texto final, argumentos vencidos, autoria e material.
fn delivery(this: &PromptLens, ui: &Ui, run: &SwarmRun, main: Div) -> Div {
    let l = ui.l;
    let Some(text) = logic::final_text(run) else {
        return main;
    };
    let title = if run.plan.mode == SwarmMode::Debate {
        "ui.swarm_arbiter"
    } else {
        "ui.swarm_final"
    };
    let mut panel = titled(ui, title).child(rich(this, ui, &logic::readable_output(l, run, text)));
    if !run.minority_arguments.is_empty() {
        panel = panel
            .child(ui.title_md(l.t("ui.swarm_minority")))
            .child(bullets(ui, run.minority_arguments.clone()));
    }
    let authors: Vec<&str> = logic::final_authors(run)
        .iter()
        .map(|t| t.title.as_str())
        .collect();
    if !authors.is_empty() {
        panel = panel.child(muted(
            ui,
            l.f("ui.swarm_authors", &[("names", &authors.join(", "))]),
        ));
    }
    if !run.plan.context.is_empty() {
        let names: Vec<&str> = run.plan.context.iter().map(|c| c.name.as_str()).collect();
        panel = panel.child(muted(
            ui,
            l.f("ui.swarm_sources", &[("names", &names.join(", "))]),
        ));
    }
    main.child(panel)
}

/// Levar um texto adiante: editor e Biblioteca.
fn reuse(
    this: &PromptLens,
    ui: &Ui,
    text: String,
    with_editor: bool,
    mut buttons: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    if with_editor {
        let text = text.clone();
        buttons = buttons.child(
            ui.btn_secondary(
                "swarm-continue",
                l.t("ui.swarm_continue_editor"),
                this.focus.get("swarm-continue", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                continue_editor(this, &text, window, cx)
            }),
        );
    }
    buttons.child(
        ui.btn_secondary(
            "swarm-save",
            l.t("ui.swarm_save_prompt"),
            this.focus.get("swarm-save", cx),
        )
        .on_activate(cx, move |this, window, cx| {
            save_prompt(this, text.clone(), window, cx)
        }),
    )
}

/// Ação principal, resultado e controle da execução.
fn controls(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    run: &SwarmRun,
    mut main: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let here = run.plan.belongs_to(open_project(s).as_ref());
    let primary = logic::primary(run).filter(|p| here || *p == Primary::Continue);
    let usable = logic::usable_text(s.l(), run);
    if let Some(primary) = primary {
        let (label, enabled) = match primary {
            Primary::Answer => (
                "ui.swarm_answer_send",
                !this.areas.swarm.answer.read(cx).value().trim().is_empty(),
            ),
            Primary::AddRound if run.plan.mode == SwarmMode::Teamwork => {
                ("ui.swarm_return_executor", true)
            }
            Primary::AddRound => ("ui.swarm_add_round", true),
            Primary::Continue => ("ui.swarm_continue_editor", true),
            Primary::Resume => ("ui.swarm_resume", true),
        };
        let id = run.id.clone();
        main = main.child(
            area::cta(
                ui,
                "swarm-cta",
                l.t(label),
                enabled,
                this.focus.get("swarm-cta", cx),
            )
            .when(enabled, |b| {
                b.on_activate(cx, move |this, window, cx| confirm(this, &id, window, cx))
            }),
        );
    }

    let mut buttons = actions();
    if let Some(text) = usable {
        buttons = reuse(
            this,
            ui,
            text,
            primary != Some(Primary::Continue),
            buttons,
            cx,
        );
        let id = run.id.clone();
        buttons = buttons.child(
            ui.btn_secondary(
                "swarm-export",
                l.t("ui.swarm_export"),
                this.focus.get("swarm-export", cx),
            )
            .on_activate(cx, move |this, window, cx| export(this, &id, window, cx)),
        );
    }
    let running = run.status == SwarmTaskStatus::Running && !run.paused;
    if running {
        let id = run.id.clone();
        buttons = buttons.child(
            ui.btn_secondary(
                "swarm-pause",
                l.t("ui.swarm_pause"),
                this.focus.get("swarm-pause", cx),
            )
            .on_activate(cx, move |this, _, cx| {
                engine(this, &id, cx, SwarmEngine::pause);
            }),
        );
    }
    if here && (run.paused || logic::can_resume(run)) && primary != Some(Primary::Resume) {
        let id = run.id.clone();
        buttons = buttons.child(
            ui.btn_secondary(
                "swarm-resume",
                l.t("ui.swarm_resume"),
                this.focus.get("swarm-resume", cx),
            )
            .on_activate(cx, move |this, _, cx| {
                engine(this, &id, cx, SwarmEngine::resume);
            }),
        );
    }
    if running || run.paused {
        let key = format!("swarm-cancel:{}", run.id);
        let id = run.id.clone();
        buttons = buttons.child(
            ui.btn_confirm(
                element_id(key.clone()),
                l.t("ui.swarm_cancel"),
                this.is_armed(&key),
                this.focus.get(key.clone(), cx),
            )
            .on_activate(cx, move |this, _, cx| {
                if this.confirm_click(&key, cx) {
                    engine(this, &id, cx, SwarmEngine::cancel);
                }
            }),
        );
    }
    let key = delete_key(&run.id);
    let id = run.id.clone();
    buttons = buttons.child(
        ui.btn_confirm(
            element_id(key.clone()),
            l.t("ui.swarm_delete"),
            this.is_armed(&key),
            this.focus.get(key.clone(), cx),
        )
        .on_activate(cx, move |this, window, cx| {
            delete_run(this, id.clone(), window, cx)
        }),
    );
    main.children(
        this.areas
            .swarm
            .notice
            .map(|key| area::notice(ui, l.t(key))),
    )
    .child(buttons)
}

fn back_button(this: &PromptLens, ui: &Ui, run: &SwarmRun, cx: &Context<PromptLens>) -> Div {
    let id = run.id.clone();
    actions().child(
        ui.btn_ghost(
            "swarm-back",
            ui.l.t("ui.swarm_back"),
            this.focus.get("swarm-back", cx),
        )
        .on_activate(cx, move |this, window, cx| {
            go(this, Screen::Run(id.clone()), window, cx)
        }),
    )
}

/// Uma versão entregue ou o texto que uma tarefa tem até agora.
fn output(
    this: &PromptLens,
    ui: &Ui,
    run: &SwarmRun,
    target: &Target,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let artifact = match target {
        Target::Artifact(at) => logic::find_artifact(run, at),
        Target::Task(id) => {
            let title = logic::spec(run, id).map_or_else(String::new, |t| t.title.clone());
            let main = div().child(area::main_title(ui, title));
            if let Some(text) = logic::partial_of(run, id) {
                let caption = if logic::status_of(run, id) == SwarmTaskStatus::Running {
                    "ui.swarm_running_output"
                } else {
                    "ui.swarm_partial_kept"
                };
                return main
                    .child(area::notice(ui, l.t(caption)))
                    .child(area::panel(ui).child(ui.text(text.to_string())))
                    .child(back_button(this, ui, run, cx));
            }
            // O texto em andamento virou entrega enquanto a tela estava aberta.
            match logic::latest_artifact(run, id) {
                Some(artifact) => Some(artifact),
                None => {
                    return main
                        .child(muted(ui, l.t("ui.swarm_no_output")))
                        .child(back_button(this, ui, run, cx));
                }
            }
        }
    };
    let Some(artifact) = artifact else {
        return div()
            .child(area::notice(ui, l.t("ui.swarm_art_missing")))
            .child(back_button(this, ui, run, cx));
    };
    version_view(this, ui, run, artifact, cx)
}

fn fact(ui: &Ui, label: &'static str, value: String) -> Div {
    div()
        .flex()
        .gap(px(8.))
        .child(ui.body_sm(ui.l.t(label)).flex_none().w(px(72.)))
        .child(ui.text(value).flex_1().min_w_0())
}

fn version_view(
    this: &PromptLens,
    ui: &Ui,
    run: &SwarmRun,
    artifact: &SwarmArtifact,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let spec = logic::spec(run, &artifact.task_id);
    let title = spec.map_or_else(
        || l.t(logic::role_label(artifact.author_role)).to_string(),
        |t| t.title.clone(),
    );
    let model = match spec {
        Some(t) if t.model_id == artifact.model_id => logic::model_of(l, t),
        _ if artifact.model_id.is_empty() => l.t("ui.model_default").to_string(),
        _ => artifact.model_id.clone(),
    };
    let account = spec
        .filter(|t| t.account == artifact.account && !t.account_name.is_empty())
        .map_or_else(
            || artifact.account.account.clone(),
            |t| t.account_name.clone(),
        );
    let mut main = div().child(area::main_title(ui, title)).child(muted(
        ui,
        l.f(
            "ui.swarm_art_version",
            &[("n", &artifact.version.to_string())],
        ),
    ));
    if logic::is_stale(run, artifact) {
        main = main.child(area::notice(ui, l.t("ui.swarm_art_old")));
    }
    main = main.child(
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(fact(
                ui,
                "ui.swarm_art_author",
                l.t(logic::role_label(artifact.author_role)).to_string(),
            ))
            .child(fact(ui, "ui.swarm_art_model", model))
            .child(fact(ui, "ui.swarm_art_account", account)),
    );

    let verdict = logic::is_verdict(run, artifact);
    let readable = logic::readable_output(l, run, &artifact.content);
    main = if verdict {
        // O parecer chega em JSON: a tela mostra o que ele diz.
        let parsed = parse_verdict(&artifact.content);
        let recorded = run
            .reviews
            .iter()
            .find(|r| r.id == format!("{}@{}", artifact.id, artifact.version));
        let label =
            recorded.map_or_else(|| logic::verdict_label(parsed.verdict), logic::review_label);
        let objections =
            recorded.map_or_else(|| parsed.objections.clone(), |r| r.objections.clone());
        let mut panel = titled(ui, label);
        if let Some(summary) = parsed.summary {
            panel = panel.child(ui.text(summary));
        }
        if let Some(question) = parsed.question {
            panel = panel.child(ui.text(question));
        }
        main.child(panel.child(bullets(ui, objections)))
    } else {
        main.child(area::panel(ui).child(rich(this, ui, &readable)))
    };

    if !artifact.input_refs.is_empty() {
        main = main.child(ui.title_md(l.t("ui.swarm_art_inputs")));
        for input in &artifact.input_refs {
            let Some(source) = logic::find_artifact(run, input) else {
                continue;
            };
            let name =
                logic::spec(run, &source.task_id).map_or_else(String::new, |t| t.title.clone());
            let key = format!("swarm-input:{}@{}", input.artifact_id, input.version);
            let (id, at) = (run.id.clone(), input.clone());
            main = main.child(
                area::row(
                    ui,
                    element_id(key.clone()),
                    "▤",
                    name,
                    l.f("ui.swarm_art_version", &[("n", &input.version.to_string())]),
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    let target = Target::Artifact(at.clone());
                    open_output(this, id.clone(), target, window, cx)
                }),
            );
        }
    }

    let targets = |id: &str, version: i32| id == artifact.id && version == artifact.version;
    let reviews: Vec<String> = run
        .reviews
        .iter()
        .filter(|r| targets(&r.target_artifact_id, r.target_artifact_version))
        .map(|r| {
            let reviewer = logic::spec(run, &r.task_id).map_or_else(
                || l.t(logic::role_label(r.reviewer_role)).to_string(),
                |t| t.title.clone(),
            );
            format!("{reviewer}: {}", l.t(logic::review_label(r)))
        })
        .collect();
    if !reviews.is_empty() {
        main = main.child(titled(ui, "ui.swarm_art_reviews").child(bullets(ui, reviews)));
    }
    let objections: Vec<String> = run
        .objections
        .iter()
        .filter(|o| targets(&o.target_artifact_id, o.target_artifact_version))
        .map(|o| {
            let state = if o.invalidated {
                "ui.swarm_art_stale"
            } else if o.resolved {
                "ui.swarm_art_resolved"
            } else {
                "ui.swarm_art_open"
            };
            format!("{}: {}", l.t(state), o.message)
        })
        .collect();
    if !objections.is_empty() {
        main = main.child(titled(ui, "ui.swarm_art_objections").child(bullets(ui, objections)));
    }

    if !verdict {
        main = main.child(reuse(this, ui, readable, true, actions(), cx));
    }
    main.children(
        this.areas
            .swarm
            .notice
            .map(|key| area::notice(ui, l.t(key))),
    )
    .child(back_button(this, ui, run, cx))
}
