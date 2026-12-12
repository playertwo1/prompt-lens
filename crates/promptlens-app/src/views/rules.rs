//! Aba **Regras & Estruturas** (T5 + T14): regras globais/do projeto e estruturas de prompt,
//! com editor markdown.

use crate::app::{PromptLens, RuleEdit, StructEdit};
use crate::state::{AppState, RulesTab};
use crate::theme::{RADIUS_MD, TEXT_MICRO};
use crate::widgets::Ui;
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};
use gpui_component::input::{Input, Textarea};
use promptlens_core::rules::{Rule, Structure, built_in_structures, project_scope};

fn is_built_in(id: &str) -> bool {
    built_in_structures().iter().any(|s| s.id == id)
}

impl PromptLens {
    pub fn edit_rule(
        &mut self,
        rule: Option<&Rule>,
        project_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if project_only && rule.is_none() && self.st.read(cx).project_key().is_none() {
            let msg = self.st.read(cx).l().t("ui.rule_needs_project").to_string();
            self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            return;
        }
        self.clear_form_errors(cx);
        let (text, scoped) = match rule {
            Some(r) => (r.text.clone(), !r.scope.is_empty()),
            None => (String::new(), project_only),
        };
        self.rule_edit = Some(RuleEdit {
            id: rule.map(|r| r.id.clone()),
            project_only: scoped,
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
        let text = self.inp.rule_body.read(cx).value().trim().to_string();
        if text.is_empty() {
            let msg = self.st.read(cx).l().t("ui.rule_text_required");
            self.set_field_error("rule_body", msg, cx);
            self.inp.rule_body.update(cx, |i, cx| i.focus(window, cx));
            return;
        }
        let Some(edit) = self.rule_edit.take() else {
            return;
        };
        self.clear_form_errors(cx);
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
        self.clear_form_errors(cx);
        let (label, sections) = match structure {
            Some(s) => (s.label.clone(), s.sections.join("\n")),
            None => (String::new(), String::new()),
        };
        self.struct_edit = Some(StructEdit {
            id: structure.map(|s| s.id.clone()),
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
        let label = self.inp.struct_label.read(cx).value().trim().to_string();
        let sections: Vec<String> = self
            .inp
            .struct_sections
            .read(cx)
            .value()
            .lines()
            .map(|l| {
                l.trim()
                    .trim_start_matches(['#', '-', '*'])
                    .trim()
                    .to_string()
            })
            .filter(|l| !l.is_empty())
            .collect();
        let mut first_invalid: Option<&'static str> = None;
        if label.is_empty() {
            let msg = self.st.read(cx).l().t("ui.struct_name_required");
            self.set_field_error("struct_label", msg, cx);
            first_invalid = Some("struct_label");
        }
        if sections.is_empty() {
            let msg = self.st.read(cx).l().t("ui.struct_sections_required");
            self.set_field_error("struct_sections", msg, cx);
            if first_invalid.is_none() {
                first_invalid = Some("struct_sections");
            }
        }
        if let Some(field) = first_invalid {
            if field == "struct_label" {
                self.inp
                    .struct_label
                    .update(cx, |i, cx| i.focus(window, cx));
            } else {
                self.inp
                    .struct_sections
                    .update(cx, |i, cx| i.focus(window, cx));
            }
            return;
        }
        let Some(edit) = self.struct_edit.take() else {
            return;
        };
        self.clear_form_errors(cx);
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

    let has_project = project_key.is_some();
    let rule_err = this.field_error("rule_body");
    let editor = editing.map(|edit| {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(ui.field_label(ui.l.t("rules.editor")))
            .child(
                ui.field_frame_invalid(rule_err.is_some()).child(
                    Textarea::new(&this.inp.rule_body)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .children(rule_err.map(|e| ui.field_error(e)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                ui.check_chip(
                                    "rule-scope",
                                    ui.l.t("rules.scope_project"),
                                    has_project && (project_scope_on || edit.project_only),
                                )
                                .when(!has_project, |d| d.opacity(0.5))
                                .on_click(cx.listener(
                                    |this, _, _w, cx| {
                                        if this.st.read(cx).project_key().is_none() {
                                            let msg = this
                                                .st
                                                .read(cx)
                                                .l()
                                                .t("ui.rule_needs_project")
                                                .to_string();
                                            this.st.update(cx, |s, cx| s.notify_user(msg, cx));
                                            return;
                                        }
                                        if let Some(e) = &mut this.rule_edit {
                                            e.project_only = !e.project_only;
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .when(!has_project, |d| {
                                d.child(
                                    ui.micro(ui.l.t("ui.rule_needs_project"))
                                        .text_color(p.muted()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                ui.btn_secondary("rule-cancel", ui.l.t("ui.cancel"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.rule_edit = None;
                                        this.clear_form_errors(cx);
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
                                .when(!has_project, |d| d.opacity(0.5))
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

    let label_err = this.field_error("struct_label");
    let sections_err = this.field_error("struct_sections");
    let editor = this.struct_edit.as_ref().map(|_| {
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border())
            .child(ui.field_label(ui.l.t("rules.struct_name")))
            .child(
                ui.field_frame_invalid(label_err.is_some()).child(
                    Input::new(&this.inp.struct_label)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .children(label_err.map(|e| ui.field_error(e)))
            .child(ui.field_label(ui.l.t("rules.struct_sections")))
            .child(
                ui.field_frame_invalid(sections_err.is_some()).child(
                    Textarea::new(&this.inp.struct_sections)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .children(sections_err.map(|e| ui.field_error(e)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(ui.btn_secondary("st-cancel", ui.l.t("ui.cancel")).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.struct_edit = None;
                            this.clear_form_errors(cx);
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
