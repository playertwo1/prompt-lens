//! Skills do editor (`Aprofundar a ideia`) e retomada da última conversa do projeto.

use super::*;
use crate::state::{Mode, Tab, ago};
use crate::views::area;
use gpui::{SharedString, Window};
use promptlens_core::agent_chat::Summary;
use promptlens_core::skills::catalog::{BRAINSTORM, GRILL_ME, QUESTIONNAIRE};
use promptlens_core::skills::session::Step;

/// As três que partem de uma ideia; as demais ficam em Skills.
const OFFERED: [&str; 3] = [BRAINSTORM, GRILL_ME, QUESTIONNAIRE];

/// A conversa mais recente do projeto que já tem algum pedido.
fn last_work(list: Vec<Summary>, project: Option<&str>) -> Option<Summary> {
    list.into_iter()
        .filter(|c| {
            !c.private
                && !c.archived
                && c.last_state.is_some()
                && c.project_key.as_deref() == project
        })
        .max_by_key(|c| c.updated_ms)
}

impl PromptLens {
    /// Marca a skill que o botão principal do editor vai começar e mostra o editor.
    pub fn pick_agent_skill(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_skill = Some(id.to_string());
        let s = self.st.read(cx);
        if s.mode != Mode::Workbench || s.tab != Tab::Improve {
            self.open_workbench_at(Tab::Improve, window, cx);
        }
        self.focus_composer(window, cx);
        cx.notify();
    }

    /// Enter e botão principal: começa a skill escolhida ou melhora o texto.
    pub fn submit_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.st.read(cx);
        let visible = s.mode == Mode::Workbench && s.tab == Tab::Improve;
        match self.agent_skill.clone().filter(|_| visible) {
            Some(skill) => self.start_agent_skill(skill, window, cx),
            None => self.enhance(window, cx),
        }
    }

    fn start_agent_skill(&mut self, skill: String, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer_text(cx);
        if text.trim().is_empty() {
            self.st.update(cx, |s, cx| {
                let message = s.l().t("ui.empty_prompt").to_string();
                s.notify_user(message, cx);
            });
            self.focus_composer(window, cx);
            return;
        }
        let Some(id) = self.new_chat(false, window, cx) else {
            return;
        };
        self.agent_skill = None;
        self.open_chat(&id, window, cx);
        self.run_agent(
            window,
            cx,
            move |hub| async move {
                let goal = text.clone();
                let sent = hub
                    .step_skill(&id, move |state, catalog| -> Result<Step, _> {
                        state.start(catalog, &skill, &goal, "")
                    })
                    .await;
                // Só quando nada foi registrado: um pedido já aceito aparece na própria conversa.
                let empty = hub.chat().get(&id).is_some_and(|c| c.turns.is_empty());
                if sent.is_err() && empty {
                    hub.edit_draft(&id, |draft| draft.text = text);
                    return false;
                }
                true
            },
            |this, started, _window, cx| {
                if !started {
                    this.st.update(cx, |s, cx| {
                        let message = s.l().t("ui.deepen_failed").to_string();
                        s.notify_user(message, cx);
                    });
                }
            },
        );
    }
}

/// Nome da skill escolhida, se ainda existir no catálogo.
pub(super) fn picked_name(this: &PromptLens, ui: &Ui, s: &AppState) -> Option<SharedString> {
    let id = this.agent_skill.as_deref()?;
    s.agents()?.catalog(|catalog| {
        catalog
            .find(id)
            .filter(|skill| skill.compatible())
            .map(|skill| skill.title(ui.l.lang()).to_string().into())
    })
}

pub(super) fn strip(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let hub = s.agents()?;
    let picked = this.agent_skill.as_deref();
    let mut offered: Vec<(String, String)> = hub.catalog(|catalog| {
        OFFERED
            .iter()
            .copied()
            .chain(picked.filter(|id| !OFFERED.contains(id)))
            .filter_map(|id| {
                let skill = catalog.find(id)?;
                Some((id.to_string(), skill.title(ui.l.lang()).to_string()))
            })
            .collect()
    });
    offered.truncate(OFFERED.len() + 1);
    let last = last_work(hub.chat().list(), s.project_key().as_deref());
    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(ui.micro(ui.l.t("ui.deepen_title")).text_color(ui.p.muted()))
                    .children(offered.into_iter().map(|(id, name)| {
                        let active = picked == Some(id.as_str());
                        area::chip(
                            ui,
                            SharedString::from(format!("deepen:{id}")),
                            "⚡",
                            name,
                            active,
                            this.focus.get(format!("deepen:{id}"), cx),
                        )
                        .on_activate(cx, move |this, window, cx| {
                            if this.agent_skill.as_deref() == Some(id.as_str()) {
                                this.agent_skill = None;
                                cx.notify();
                            } else {
                                this.pick_agent_skill(&id, window, cx);
                            }
                        })
                    }))
                    .when(picked.is_some(), |d| {
                        d.child(
                            area::chip(
                                ui,
                                "deepen-remove",
                                "×",
                                ui.l.t("ui.deepen_remove"),
                                false,
                                this.focus.get("deepen-remove", cx),
                            )
                            .on_activate(cx, |this, window, cx| {
                                this.agent_skill = None;
                                this.focus_composer(window, cx);
                                cx.notify();
                            }),
                        )
                    })
                    .when(picked.is_none(), |d| {
                        d.child(
                            ui.btn_ghost(
                                "deepen-more",
                                ui.l.t("ui.deepen_more"),
                                this.focus.get("deepen-more", cx),
                            )
                            .on_activate(cx, |this, window, cx| {
                                this.set_tab(Tab::Skills, window, cx)
                            }),
                        )
                    }),
            )
            .children(last.map(|c| {
                let id = c.id;
                area::row(
                    ui,
                    "deepen-continue",
                    "◈",
                    c.title,
                    format!(
                        "{} · {}",
                        ui.l.t("ui.deepen_continue"),
                        ago(ui.l.lang(), c.updated_ms)
                    ),
                    this.focus.get("deepen-continue", cx),
                )
                .py(px(4.))
                .on_activate(cx, move |this, window, cx| this.open_chat(&id, window, cx))
            }))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::agent_chat::TurnState;

    fn work(id: &str, project: Option<&str>, updated_ms: i64) -> Summary {
        Summary {
            id: id.into(),
            title: id.into(),
            project_key: project.map(str::to_owned),
            private: false,
            pinned: false,
            archived: false,
            updated_ms,
            last_state: Some(TurnState::Completed),
        }
    }

    #[test]
    fn only_the_latest_saved_work_of_the_project_is_offered() {
        let private = Summary {
            private: true,
            ..work("privada", Some("a"), 9)
        };
        let archived = Summary {
            archived: true,
            ..work("arquivada", Some("a"), 8)
        };
        let unused = Summary {
            last_state: None,
            ..work("vazia", Some("a"), 7)
        };
        let list = vec![
            work("antiga", Some("a"), 1),
            work("outro projeto", Some("b"), 6),
            private,
            archived,
            unused,
            work("recente", Some("a"), 3),
        ];
        let id = |project| last_work(list.clone(), project).map(|c| c.id);
        assert_eq!(id(Some("a")).as_deref(), Some("recente"));
        assert_eq!(id(None), None);
    }
}
