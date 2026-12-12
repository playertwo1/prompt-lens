//! Aba **Regras & Estruturas** (T5 + T14): regras globais/do projeto e estruturas de prompt,
//! com editor markdown.

use crate::app::{PromptLens, RuleEdit, StructEdit, framed_input};
use crate::i18n::{Lang, tx};
use crate::state::{AppState, RulesTab};
use crate::theme::{RADIUS_MD, TEXT_MICRO};
use crate::widgets::Ui;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};
use gpui_component::input::Textarea;
use promptlens_core::rules::{Rule, Structure, built_in_structures, project_scope};

fn is_built_in(id: &str) -> bool {
    built_in_structures().iter().any(|s| s.id == id)
}

pub fn validate_rule_body(text: &str, lang: Lang) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Err(tx(lang, "ui.val_rule_body").to_string())
    } else {
        Ok(trimmed.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructValidationError {
    EmptyLabel(String),
    EmptySections(String),
}

pub fn validate_structure_fields(
    label_raw: &str,
    sections_raw: &str,
    lang: Lang,
) -> Result<(String, Vec<String>), StructValidationError> {
    let label = label_raw.trim().to_string();
    if label.is_empty() {
        return Err(StructValidationError::EmptyLabel(
            tx(lang, "ui.val_struct_label").to_string(),
        ));
    }
    let sections: Vec<String> = sections_raw
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches(['#', '-', '*'])
                .trim()
                .to_string()
        })
        .filter(|l| !l.is_empty())
        .collect();
    if sections.is_empty() {
        return Err(StructValidationError::EmptySections(
            tx(lang, "ui.val_struct_sections").to_string(),
        ));
    }
    Ok((label, sections))
}

impl PromptLens {
    pub fn edit_rule(
        &mut self,
        rule: Option<&Rule>,
        project_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (text, scoped) = match rule {
            Some(r) => (r.text.clone(), !r.scope.is_empty()),
            None => (String::new(), project_only),
        };
        self.rule_edit = Some(RuleEdit {
            id: rule.map(|r| r.id.clone()),
            project_only: scoped,
            error: None,
        });
        self.inp
            .rule_body
            .update(cx, |i, cx| i.set_value(text, window, cx));
        self.inp.rule_body.update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    pub fn save_rule_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rule_edit.is_none() {
            return;
        }
        let lang = self.st.read(cx).lang;
        let raw = self.inp.rule_body.read(cx).value().to_string();
        let text = match validate_rule_body(&raw, lang) {
            Ok(text) => text,
            Err(msg) => {
                if let Some(edit) = &mut self.rule_edit {
                    edit.error = Some(msg);
                }
                self.inp.rule_body.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
                return;
            }
        };
        let Some(edit) = self.rule_edit.take() else {
            return;
        };
        self.st.update(cx, |s, cx| {
            s.save_rule(edit.id, text, edit.project_only, cx)
        });
        self.refocus(window, cx);
        cx.notify();
    }

    pub fn edit_structure(
        &mut self,
        structure: Option<&Structure>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (label, sections) = match structure {
            Some(s) => (s.label.clone(), s.sections.join("\n")),
            None => (String::new(), String::new()),
        };
        self.struct_edit = Some(StructEdit {
            id: structure.map(|s| s.id.clone()),
            error: None,
        });
        self.inp
            .struct_label
            .update(cx, |i, cx| i.set_value(label, window, cx));
        self.inp
            .struct_sections
            .update(cx, |i, cx| i.set_value(sections, window, cx));
        self.inp
            .struct_label
            .update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    pub fn save_structure_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.struct_edit.is_none() {
            return;
        }
        let lang = self.st.read(cx).lang;
        let label_raw = self.inp.struct_label.read(cx).value().to_string();
        let sections_raw = self.inp.struct_sections.read(cx).value().to_string();
        let (label, sections) = match validate_structure_fields(&label_raw, &sections_raw, lang) {
            Ok(valid) => valid,
            Err(StructValidationError::EmptyLabel(msg)) => {
                if let Some(edit) = &mut self.struct_edit {
                    edit.error = Some(msg);
                }
                self.inp
                    .struct_label
                    .update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
                return;
            }
            Err(StructValidationError::EmptySections(msg)) => {
                if let Some(edit) = &mut self.struct_edit {
                    edit.error = Some(msg);
                }
                self.inp
                    .struct_sections
                    .update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
                return;
            }
        };
        let Some(edit) = self.struct_edit.take() else {
            return;
        };
        self.st
            .update(cx, |s, cx| s.save_structure(edit.id, label, sections, cx));
        self.refocus(window, cx);
        cx.notify();
    }
}

fn tabs(ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> impl IntoElement {
    div()
        .flex()
        .gap(px(8.))
        .child(
            ui.pill(
                "tab-rules",
                ui.l.t("rules.tab_rules"),
                s.rules_tab == RulesTab::Rules,
            )
            .on_click(cx.listener(|this, _, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.rules_tab = RulesTab::Rules;
                    cx.notify();
                })
            })),
        )
        .child(
            ui.pill(
                "tab-structs",
                ui.l.t("rules.tab_structures"),
                s.rules_tab == RulesTab::Structures,
            )
            .on_click(cx.listener(|this, _, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.rules_tab = RulesTab::Structures;
                    cx.notify();
                })
            })),
        )
}

fn rules_list(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let project_key = s.project_key();
    let scope_key = project_key.as_deref().map(project_scope);
    let project_scope_on = this.rule_edit.as_ref().is_some_and(|e| e.project_only);
    let visible: Vec<&Rule> = s
        .rules
        .iter()
        .filter(|r| r.scope.is_empty() || scope_key.as_deref() == Some(r.scope.as_str()))
        .collect();
    let editing = this.rule_edit.clone();

    let list = ui.card().flex().flex_col().when(visible.is_empty(), |d| {
        d.child(div().p(px(16.)).child(ui.body_sm(ui.l.t("rules.empty"))))
    });
    let list = list.children(visible.into_iter().enumerate().map(|(i, rule)| {
        let id_toggle = rule.id.clone();
        let id_delete = rule.id.clone();
        let edit_rule = rule.clone();
        let scoped = !rule.scope.is_empty();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(14.))
            .py(px(10.))
            .when(i > 0, |d| d.border_t_1().border_color(p.border()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .min_w_0()
                    .child(
                        ui.toggle(("rule-toggle", i), rule.enabled)
                            .on_click(cx.listener(move |this, _, _w, cx| {
                                let id = id_toggle.clone();
                                this.st.update(cx, |s, cx| s.toggle_rule(&id, cx));
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(ui.label(rule.text.clone()).text_color(if rule.enabled {
                                p.text()
                            } else {
                                p.muted()
                            }))
                            .child(
                                ui.micro(if scoped {
                                    ui.l.t("rules.scope_project")
                                } else {
                                    ui.l.t("rules.scope_global")
                                })
                                .text_color(p.muted()),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(
                        ui.btn_ghost(("rule-edit", i), ui.l.t("ui.edit"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.edit_rule(Some(&edit_rule), false, window, cx)
                            })),
                    )
                    .child(
                        ui.btn_confirm(
                            ("rule-del", i),
                            ui.l.t("ui.remove"),
                            this.is_armed(&format!("rule-del:{id_delete}")),
                        )
                        .on_click(cx.listener(move |this, _, _w, cx| {
                            let id = id_delete.clone();
                            if this.confirm_click(&format!("rule-del:{id}"), cx) {
                                this.st.update(cx, |s, cx| s.delete_rule(&id, cx));
                            }
                        })),
                    ),
            )
    }));

    let editor = editing.map(|edit| {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(ui.field_label(ui.l.t("rules.editor")))
            .child(
                ui.field_frame().child(
                    Textarea::new(&this.inp.rule_body)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .when_some(edit.error.clone(), |d, msg| {
                d.child(ui.micro(msg).text_color(p.danger()))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        ui.check_chip(
                            "rule-scope",
                            ui.l.t("rules.scope_project"),
                            project_scope_on || edit.project_only,
                        )
                        .on_click(cx.listener(|this, _, _w, cx| {
                            if let Some(e) = &mut this.rule_edit {
                                e.project_only = !e.project_only;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                ui.btn_secondary("rule-cancel", ui.l.t("ui.cancel"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.rule_edit = None;
                                        this.refocus(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                ui.btn_primary("rule-save", ui.l.t("ui.save"), None)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_rule_edit(window, cx)
                                    })),
                            ),
                    ),
            )
    });

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(ui.body_sm(ui.l.t("rules.sub")))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            ui.btn_secondary("rule-new-project", ui.l.t("rules.new_project"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.edit_rule(None, true, window, cx)
                                })),
                        )
                        .child(
                            ui.btn_primary("rule-new", ui.l.t("rules.new"), None)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.edit_rule(None, false, window, cx)
                                })),
                        ),
                ),
        )
        .child(list)
        .children(editor)
        .into_any_element()
}

fn structures_list(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let default_id = s.settings.structure_id.clone();
    let list = ui
        .card()
        .flex()
        .flex_col()
        .children(s.structures.iter().enumerate().map(|(i, st)| {
            let builtin = is_built_in(&st.id);
            let is_default = default_id.as_deref() == Some(st.id.as_str());
            let id_default = st.id.clone();
            let id_delete = st.id.clone();
            let edit_st = st.clone();
            let label = crate::views::shared::structure_label(ui.l.lang(), &st.id, &st.label);
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(14.))
                .py(px(10.))
                .when(i > 0, |d| d.border_t_1().border_color(p.border()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(ui.title_md(label))
                        .child(
                            ui.mono(st.sections.join("  ›  "), TEXT_MICRO)
                                .text_color(p.muted())
                                .truncate(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .when(is_default, |d| {
                            d.child(ui.status_badge(
                                p.primary(),
                                p.primary_tint(),
                                ui.l.t("rules.default"),
                            ))
                        })
                        .when(!is_default, |d| {
                            d.child(
                                ui.btn_ghost(("st-default", i), ui.l.t("rules.set_default"))
                                    .on_click(cx.listener(move |this, _, _w, cx| {
                                        let id = id_default.clone();
                                        this.st.update(cx, |s, cx| {
                                            s.set_default_structure(Some(id), cx)
                                        });
                                    })),
                            )
                        })
                        .when(!builtin, |d| {
                            d.child(ui.btn_ghost(("st-edit", i), ui.l.t("ui.edit")).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.edit_structure(Some(&edit_st), window, cx)
                                }),
                            ))
                            .child(
                                ui.btn_confirm(
                                    ("st-del", i),
                                    ui.l.t("ui.remove"),
                                    this.is_armed(&format!("st-del:{id_delete}")),
                                )
                                .on_click(cx.listener(
                                    move |this, _, _w, cx| {
                                        let id = id_delete.clone();
                                        if this.confirm_click(&format!("st-del:{id}"), cx) {
                                            this.st.update(cx, |s, cx| s.delete_structure(&id, cx));
                                        }
                                    },
                                )),
                            )
                        }),
                )
        }));

    let editor = this.struct_edit.as_ref().map(|edit| {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border())
            .child(ui.field_label(ui.l.t("rules.struct_name")))
            .child(framed_input(ui, &this.inp.struct_label))
            .child(ui.field_label(ui.l.t("rules.struct_sections")))
            .child(
                ui.field_frame().child(
                    Textarea::new(&this.inp.struct_sections)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .when_some(edit.error.clone(), |d, msg| {
                d.child(ui.micro(msg).text_color(p.danger()))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui.btn_secondary("st-cancel", ui.l.t("ui.cancel")).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.struct_edit = None;
                            this.refocus(window, cx);
                            cx.notify();
                        }),
                    ))
                    .child(ui.btn_primary("st-save", ui.l.t("ui.save"), None).on_click(
                        cx.listener(|this, _, window, cx| this.save_structure_edit(window, cx)),
                    )),
            )
    });

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(ui.body_sm(ui.l.t("rules.struct_sub")))
                .child(
                    ui.btn_primary("st-new", ui.l.t("rules.struct_new"), None)
                        .on_click(
                            cx.listener(|this, _, window, cx| {
                                this.edit_structure(None, window, cx)
                            }),
                        ),
                ),
        )
        .child(list)
        .children(editor)
        .into_any_element()
}

pub fn render(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    div()
        .id("rules-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(ui.headline_lg(ui.l.t("rules.title")))
        .child(tabs(ui, s, cx))
        .child(match s.rules_tab {
            RulesTab::Rules => rules_list(this, ui, s, cx),
            RulesTab::Structures => structures_list(this, ui, s, cx),
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_and_structure_validation_rejects_empty_required_fields() {
        assert!(validate_rule_body("   ", Lang::En).is_err());
        assert_eq!(
            validate_rule_body("  use pnpm  ", Lang::En).unwrap(),
            "use pnpm"
        );

        assert!(matches!(
            validate_structure_fields("   ", "Goal\nPlan", Lang::En),
            Err(StructValidationError::EmptyLabel(_))
        ));
        assert!(matches!(
            validate_structure_fields("Spec", "  \n###\n- ", Lang::En),
            Err(StructValidationError::EmptySections(_))
        ));
        let (label, sections) =
            validate_structure_fields(" Spec ", "- Goal\n# Plan", Lang::En).unwrap();
        assert_eq!(label, "Spec");
        assert_eq!(sections, ["Goal", "Plan"]);
    }
}
