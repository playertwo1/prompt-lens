//! Leitura somente leitura do histórico de execuções salvas, artefatos e exportação.
//!
//! Nenhuma ação de execução, retomada, pausa, repetição ou resposta é exposta aqui.

use super::logic::{self, RunState, Screen, Target};
use super::{actions, copy_text, delete_key, delete_run, element_id, go, line, muted, tag};
use crate::app::PromptLens;
use crate::markdown::render_parsed;
use crate::state::{AppState, Tab};
use crate::views::area;
use crate::views::history::short;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, Div, IntoElement as _, ParentElement, Styled, Window, div, px};
use promptlens_core::agent_hub::AgentHub;
use promptlens_core::quick::MAX_QUICK_TEXT_CHARS;
use promptlens_core::swarm::{
    ArtifactRef, SwarmArtifact, SwarmMode, SwarmRun, SwarmTaskSpec, SwarmTaskStatus, Verdict,
    parse_verdict,
};
use std::sync::Arc;

fn run_of(this: &PromptLens, id: &str, cx: &gpui::App) -> Option<Arc<SwarmRun>> {
    this.agents(cx)?.swarm().run(id)
}

pub(super) fn confirm_run(
    this: &mut PromptLens,
    id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(run) = run_of(this, id, cx) else {
        return;
    };
    if let Some(text) = logic::usable_text(this.st.read(cx).l(), &run) {
        continue_editor(this, &text, window, cx);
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
    let l = this.st.read(cx).l();
    match target {
        Target::Artifact(at) => {
            if let Some(artifact) = logic::find_artifact(&run, at)
                && !logic::is_verdict(&run, artifact)
            {
                let text = logic::readable_output(l, &run, &artifact.content);
                continue_editor(this, &text, window, cx);
            }
        }
        Target::Task(id) => {
            if let Some(text) = logic::partial_of(&run, id) {
                continue_editor(this, text, window, cx);
            }
        }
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

fn save_prompt(
    this: &mut PromptLens,
    text: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if text.chars().count() > MAX_QUICK_TEXT_CHARS {
        this.areas.swarm.notice = Some("ui.swarm_too_long_library");
        cx.notify();
        return;
    }
    this.set_tab(Tab::Quick, window, cx);
    this.edit_quick(None, None, Some(text), window, cx);
}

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
    let name = l.f("ui.swarm_export_file", &[("id", &short_id)]);
    let chosen = cx.prompt_for_new_path(&home, Some(&name));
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

// --- Lista de execuções salvas ---

pub(super) fn render_runs(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &AgentHub,
    cx: &Context<PromptLens>,
) -> (Div, Div) {
    let l = ui.l;
    let swarm = hub.swarm();
    let side = div()
        .child(area::side_header(
            ui,
            l.t("ui.swarm_runs"),
            l.t("ui.swarm_runs_readonly_hint"),
        ))
        .child(
            area::side_action(
                ui,
                "swarm-back-builder",
                l.t("ui.swarm_back_builder"),
                this.focus.get("swarm-back-builder", cx),
            )
            .on_activate(cx, |this, window, cx| go(this, Screen::Builder, window, cx)),
        )
        .child(area::project_context(ui, s));

    let runs = this.areas.swarm.cached_runs(hub);
    let mut main = div()
        .child(area::main_title(ui, l.t("ui.swarm_runs")))
        .children(
            this.areas
                .swarm
                .notice
                .map(|key| area::notice(ui, l.t(key))),
        );
    let unreadable = swarm.unreadable();
    if unreadable > 0 {
        main = main.child(area::notice(
            ui,
            l.f("ui.swarm_unreadable", &[("n", &unreadable.to_string())]),
        ));
    }
    let rows = runs.iter().map(|run| {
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
            actions().child(
                ui.btn_ghost(
                    "swarm-runs-back",
                    l.t("ui.swarm_back_builder"),
                    this.focus.get("swarm-runs-back", cx),
                )
                .on_activate(cx, |this, window, cx| go(this, Screen::Builder, window, cx)),
            ),
        );
    (side, main)
}

// --- Detalhe de uma execução salva e seus artefatos ---

pub(super) fn render_run(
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
        None => follow(this, ui, hub, &run, cx),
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
                go(
                    this,
                    Screen::Output {
                        run: id.clone(),
                        target: open.clone(),
                    },
                    window,
                    cx,
                )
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
    .child(
        area::side_action(
            ui,
            "swarm-back-builder",
            l.t("ui.swarm_back_builder"),
            this.focus.get("swarm-back-builder", cx),
        )
        .on_activate(cx, |this, window, cx| go(this, Screen::Builder, window, cx)),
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
        panels(ui, run, tasks, this, cx)
    };
    main = problems(ui, run, main);
    main = delivery(this, ui, run, main);
    controls(this, ui, l, run, main, cx)
}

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
                    go(
                        this,
                        Screen::Output {
                            run: id.clone(),
                            target: open.clone(),
                        },
                        window,
                        cx,
                    )
                })
                .into_any_element()
            }
            None => line(ui, glyph, title, summary).into_any_element(),
        }
    });
    main.child(div().flex().flex_col().gap(px(4.)).children(rows))
}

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
                go(
                    this,
                    Screen::Output {
                        run: id.clone(),
                        target: Target::Artifact(at.clone()),
                    },
                    window,
                    cx,
                )
            }),
    )
}

fn panels(
    ui: &Ui,
    run: &SwarmRun,
    mut main: Div,
    this: &PromptLens,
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
    main
}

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

/// Avisos de falhas registradas em tarefas (somente leitura, sem botão de repetir).
fn problems(ui: &Ui, run: &SwarmRun, mut main: Div) -> Div {
    let l = ui.l;
    for task in &run.plan.tasks {
        let status = logic::status_of(run, &task.id);
        let waiting = run.plan.mode == SwarmMode::Teamwork
            && status == SwarmTaskStatus::Blocked
            && run.task(&task.id).is_none_or(|t| t.last_failure.is_none());
        let Some(key) = logic::problem_key(run, &task.id).filter(|_| !waiting) else {
            continue;
        };
        let panel = area::panel(ui)
            .child(ui.title_md(format!(
                "{} · {}",
                task.title,
                l.t(logic::status_label(status))
            )))
            .child(ui.text(l.t(key)));
        main = main.child(panel);
    }
    main
}

fn rich(this: &PromptLens, ui: &Ui, text: &str) -> AnyElement {
    let parsed = this.areas.swarm.markdown.borrow_mut().update(text);
    render_parsed(ui.p, &ui.fonts, &parsed)
}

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

fn reuse(
    this: &PromptLens,
    ui: &Ui,
    text: String,
    copy_id: &'static str,
    with_save: bool,
    mut buttons: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let l = ui.l;
    let copy_label = if this.areas.swarm.copied_feedback {
        l.t("ui.copied")
    } else {
        l.t("ui.copy")
    };
    let copy_body = text.clone();
    buttons = buttons.child(
        ui.btn_secondary(copy_id, copy_label, this.focus.get(copy_id, cx))
            .on_activate(cx, move |this, _, cx| {
                copy_text(this, copy_body.clone(), "ui.swarm_text_copied", cx);
            }),
    );
    let improve_body = text.clone();
    buttons = buttons.child(
        ui.btn_secondary(
            "swarm-continue",
            l.t("ui.swarm_continue_editor"),
            this.focus.get("swarm-continue", cx),
        )
        .on_activate(cx, move |this, window, cx| {
            continue_editor(this, &improve_body, window, cx)
        }),
    );
    if with_save {
        buttons = buttons.child(
            ui.btn_secondary(
                "swarm-save",
                l.t("ui.swarm_save_prompt"),
                this.focus.get("swarm-save", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                save_prompt(this, text.clone(), window, cx)
            }),
        );
    }
    buttons
}

/// Somente ações de leitura/reuso/exportação/exclusão.
fn controls(
    this: &PromptLens,
    ui: &Ui,
    l: crate::i18n::L,
    run: &SwarmRun,
    main: Div,
    cx: &Context<PromptLens>,
) -> Div {
    let mut buttons = actions();
    if let Some(text) = logic::usable_text(l, run) {
        buttons = reuse(this, ui, text, "swarm-run-copy", true, buttons, cx);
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
                    .child(reuse(
                        this,
                        ui,
                        text.to_string(),
                        "swarm-out-copy",
                        false,
                        actions(),
                        cx,
                    ))
                    .children(
                        this.areas
                            .swarm
                            .notice
                            .map(|key| area::notice(ui, l.t(key))),
                    )
                    .child(back_button(this, ui, run, cx));
            }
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
                    go(
                        this,
                        Screen::Output {
                            run: id.clone(),
                            target: Target::Artifact(at.clone()),
                        },
                        window,
                        cx,
                    )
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
        main = main.child(reuse(
            this,
            ui,
            readable,
            "swarm-out-copy",
            true,
            actions(),
            cx,
        ));
    } else {
        let copy_label = if this.areas.swarm.copied_feedback {
            l.t("ui.copied")
        } else {
            l.t("ui.copy")
        };
        let raw = artifact.content.clone();
        main = main.child(
            actions().child(
                ui.btn_secondary(
                    "swarm-out-copy",
                    copy_label,
                    this.focus.get("swarm-out-copy", cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    copy_text(this, raw.clone(), "ui.swarm_text_copied", cx);
                }),
            ),
        );
    }
    main.children(
        this.areas
            .swarm
            .notice
            .map(|key| area::notice(ui, l.t(key))),
    )
    .child(back_button(this, ui, run, cx))
}
