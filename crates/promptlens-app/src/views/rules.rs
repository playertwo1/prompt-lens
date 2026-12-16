//! Aba **Regras & Estruturas** (T5 + T14): regras globais/do projeto e estruturas de prompt,
//! com editor markdown.

use crate::app::{PromptLens, RuleEdit, StructEdit, framed_input_state};
use crate::state::{AppState, QuickSel, RulesTab};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::views::shared::editor_action_buttons;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, PathPromptOptions, Point, Styled,
    Window, div, prelude::*, px,
};
use gpui_component::input::Textarea;
use promptlens_core::prompts::{Style, SystemPromptInput, build_system_prompt};
use promptlens_core::rules::{
    MAX_STRUCTURES, Rule, Structure, applicable_rules, built_in_structures, find_structure,
    project_scope,
};

fn is_built_in(id: &str) -> bool {
    built_in_structures().iter().any(|s| s.id == id)
}

/// Monta o estado inicial do editor ao duplicar uma estrutura (sem `id`, com sufixo localizado).
pub(crate) fn cloned_structure_prefill(
    lang: crate::i18n::Lang,
    structure: &Structure,
) -> (String, String, StructEdit) {
    let base_label = crate::views::shared::structure_label(lang, &structure.id, &structure.label);
    let suffix = crate::i18n::tx(lang, "rules.copy_suffix");
    let label = format!("{} {}", base_label.trim(), suffix);
    let sections = structure.sections.join("\n");
    let edit = StructEdit {
        id: None,
        label_error: None,
        sections_error: None,
        initial_label: label.clone(),
        initial_sections: sections.clone(),
    };
    (label, sections, edit)
}

/// Dados síncronos da pré-visualização do prompt de sistema na aba Regras & Estruturas.
pub(crate) struct PromptPreview {
    pub prompt: String,
    pub structure_id: Option<String>,
    pub structure_label: Option<String>,
    pub style: Style,
    pub custom_style_name: Option<String>,
    pub active_rules_count: usize,
    pub project_name: Option<String>,
}

/// Monta o prompt de sistema de forma 100% síncrona e sem I/O de disco, git ou rede.
pub(crate) fn build_rules_prompt_preview(s: &AppState) -> PromptPreview {
    let structure = match &s.quick {
        QuickSel::Structure(id) => find_structure(id, &s.structures),
        QuickSel::Auto => s
            .settings
            .structure_id
            .as_deref()
            .and_then(|id| find_structure(id, &s.structures)),
        QuickSel::Style(_) | QuickSel::CustomStyle(_) => None,
    };
    let (style, custom_instructions) = s.resolve_active_style_and_custom();
    let custom_style_name = s.active_custom_style().map(|c| c.name.clone());
    let workspace_name = s.project.as_ref().map_or("", |p| p.name.as_str());
    let project_key = s.project_key();
    let rules = applicable_rules(&s.rules, workspace_name, project_key.as_deref());
    let prompt = build_system_prompt(&SystemPromptInput {
        style,
        structure: structure.as_ref(),
        agent: s.settings.agent.as_deref(),
        active_command: None,
        has_skills_catalog: false,
        language: &s.settings.output_language,
        request_for_lang: "",
        custom: &custom_instructions,
        rules: &rules,
    });
    PromptPreview {
        prompt,
        structure_id: structure.as_ref().map(|st| st.id.clone()),
        structure_label: structure.as_ref().map(|st| st.label.clone()),
        style,
        custom_style_name,
        active_rules_count: rules.len(),
        project_name: s.project.as_ref().map(|p| p.name.clone()),
    }
}

impl PromptLens {
    fn notify_rule_needs_project(&mut self, cx: &mut Context<Self>) {
        let msg = self.st.read(cx).l().t("ui.rule_needs_project").to_string();
        self.st.update(cx, |s, cx| s.notify_user(msg, cx));
    }

    pub fn edit_rule(
        &mut self,
        rule: Option<&Rule>,
        project_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if project_only && rule.is_none() && self.st.read(cx).project_key().is_none() {
            self.notify_rule_needs_project(cx);
            return;
        }
        if !self.confirm_discard_if_dirty(
            self.is_rule_edit_dirty(cx),
            "discard-rule-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return;
        }
        let (text, scoped) = match rule {
            Some(r) => (r.text.clone(), !r.scope.is_empty()),
            None => (String::new(), project_only),
        };
        self.rule_edit = Some(RuleEdit {
            id: rule.map(|r| r.id.clone()),
            project_only: scoped,
            error: None,
            initial_text: text.clone(),
            initial_project_only: scoped,
        });
        self.inp
            .rule_body
            .update(cx, |i, cx| i.set_value(text, window, cx));
        self.inp.rule_body.update(cx, |i, cx| i.focus(window, cx));
        self.rules_scroll.set_offset(Point::default());
        cx.notify();
    }

    pub fn cancel_rule_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.is_rule_edit_dirty(cx);
        self.cancel_inline_edit(
            dirty,
            "discard-rule-edit",
            |this| this.rule_edit = None,
            window,
            cx,
        );
    }

    pub fn save_rule_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rule_edit.is_none() {
            return;
        }
        let text = self.inp.rule_body.read(cx).value().trim().to_string();
        if text.is_empty() {
            if let Some(edit) = &mut self.rule_edit {
                edit.error = Some("ui.err_rule_body_required");
            }
            self.inp.rule_body.update(cx, |i, cx| i.focus(window, cx));
            cx.notify();
            return;
        }
        // Sem projeto, uma regra "do projeto" viraria global em silêncio.
        if self.rule_edit.as_ref().is_some_and(|e| e.project_only)
            && self.st.read(cx).project_key().is_none()
        {
            self.notify_rule_needs_project(cx);
            return;
        }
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
        if !self.confirm_discard_if_dirty(
            self.is_struct_edit_dirty(cx),
            "discard-struct-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return;
        }
        let (label, sections) = match structure {
            Some(s) => (s.label.clone(), s.sections.join("\n")),
            None => (String::new(), String::new()),
        };
        self.struct_edit = Some(StructEdit {
            id: structure.map(|s| s.id.clone()),
            label_error: None,
            sections_error: None,
            initial_label: label.clone(),
            initial_sections: sections.clone(),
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
        self.rules_scroll.set_offset(Point::default());
        cx.notify();
    }

    pub fn clone_structure(
        &mut self,
        structure: &Structure,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.st.read(cx).structures.len() >= MAX_STRUCTURES {
            let msg = self.st.read(cx).l().f(
                "rules.struct_limit_reached",
                &[("max", &MAX_STRUCTURES.to_string())],
            );
            self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            return;
        }
        if !self.confirm_discard_if_dirty(
            self.is_struct_edit_dirty(cx),
            "discard-struct-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return;
        }
        let lang = self.st.read(cx).lang;
        let (label, sections, edit) = cloned_structure_prefill(lang, structure);
        self.struct_edit = Some(edit);
        self.inp
            .struct_label
            .update(cx, |i, cx| i.set_value(label, window, cx));
        self.inp
            .struct_sections
            .update(cx, |i, cx| i.set_value(sections, window, cx));
        self.inp
            .struct_label
            .update(cx, |i, cx| i.focus(window, cx));
        self.rules_scroll.set_offset(Point::default());
        cx.notify();
    }

    pub fn cancel_struct_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.is_struct_edit_dirty(cx);
        self.cancel_inline_edit(
            dirty,
            "discard-struct-edit",
            |this| this.struct_edit = None,
            window,
            cx,
        );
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
        let label_error = label.is_empty().then_some("ui.err_struct_name_required");
        let sections_error = sections
            .is_empty()
            .then_some("ui.err_struct_sections_required");
        if label_error.is_some() || sections_error.is_some() {
            if let Some(edit) = &mut self.struct_edit {
                edit.label_error = label_error;
                edit.sections_error = sections_error;
            }
            if label_error.is_some() {
                self.inp
                    .struct_label
                    .update(cx, |i, cx| i.focus(window, cx));
            } else {
                self.inp
                    .struct_sections
                    .update(cx, |i, cx| i.focus(window, cx));
            }
            cx.notify();
            return;
        }
        let creating_new = self.struct_edit.as_ref().is_some_and(|e| e.id.is_none());
        if creating_new && self.st.read(cx).structures.len() >= MAX_STRUCTURES {
            let msg = self.st.read(cx).l().f(
                "rules.struct_limit_reached",
                &[("max", &MAX_STRUCTURES.to_string())],
            );
            self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            return;
        }
        let Some(edit) = self.struct_edit.take() else {
            return;
        };
        self.st
            .update(cx, |s, cx| s.save_structure(edit.id, label, sections, cx));
        self.refocus(window, cx);
        cx.notify();
    }

    pub fn export_rules(&mut self, cx: &mut Context<Self>) {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let rx = cx.prompt_for_new_path(&home, Some("promptlens-rules.json"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.st.update(cx, |s, cx| s.export_rules_json(path, cx));
                });
            }
        })
        .detach();
    }

    pub fn import_rules(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.st.update(cx, |s, cx| s.import_rules_json(path, cx));
                });
            }
        })
        .detach();
    }

    pub fn export_structures(&mut self, cx: &mut Context<Self>) {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let rx = cx.prompt_for_new_path(&home, Some("promptlens-structures.json"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.st
                        .update(cx, |s, cx| s.export_structures_json(path, cx));
                });
            }
        })
        .detach();
    }

    pub fn import_structures(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.st
                        .update(cx, |s, cx| s.import_structures_json(path, cx));
                });
            }
        })
        .detach();
    }
}

fn tabs(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> impl IntoElement {
    let p = ui.p;
    let preview_on = this.show_prompt_preview;
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    ui.pill(
                        "tab-rules",
                        ui.l.t("rules.tab_rules"),
                        s.rules_tab == RulesTab::Rules,
                        this.focus.get("tab-rules", cx),
                    )
                    .on_activate(cx, |this, _w, cx| {
                        this.st.update(cx, |s, cx| {
                            s.rules_tab = RulesTab::Rules;
                            cx.notify();
                        })
                    }),
                )
                .child(
                    ui.pill(
                        "tab-structs",
                        ui.l.t("rules.tab_structures"),
                        s.rules_tab == RulesTab::Structures,
                        this.focus.get("tab-structs", cx),
                    )
                    .on_activate(cx, |this, _w, cx| {
                        this.st.update(cx, |s, cx| {
                            s.rules_tab = RulesTab::Structures;
                            cx.notify();
                        })
                    }),
                ),
        )
        .child(
            div()
                .id("rules-preview-toggle")
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(5.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .cursor_pointer()
                .text_size(px(TEXT_SMALL))
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .when(preview_on, |d| {
                    d.bg(p.primary_tint())
                        .border_color(p.primary())
                        .text_color(p.primary())
                })
                .when(!preview_on, |d| {
                    d.bg(p.card())
                        .border_color(p.border_control())
                        .text_color(p.text2())
                        .hover(move |s| s.bg(p.hover()).text_color(p.text()))
                })
                .focusable_ring(this.focus.get("rules-preview-toggle", cx), p)
                .child(ui.l.t("rules.preview_toggle"))
                .on_activate(cx, |this, _w, cx| {
                    this.show_prompt_preview = !this.show_prompt_preview;
                    cx.notify();
                }),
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

    let count = visible.len();
    let list = ui.card().flex().flex_col().when(visible.is_empty(), |d| {
        d.child(div().p(px(16.)).child(ui.body_sm(ui.l.t("rules.empty"))))
    });
    let list = list.children(visible.into_iter().enumerate().map(|(i, rule)| {
        let id_up = rule.id.clone();
        let id_down = rule.id.clone();
        let id_toggle = rule.id.clone();
        let id_delete = rule.id.clone();
        let edit_rule = rule.clone();
        let scoped = !rule.scope.is_empty();
        let can_up = i > 0;
        let can_down = i + 1 < count;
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
                        div()
                            .flex()
                            .flex_none()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                ui.icon_btn(
                                    ("rule-up", i),
                                    "▲",
                                    ui.l.t("ui.move_up"),
                                    can_up,
                                    this.focus.get(format!("rule-up:{}", rule.id), cx),
                                )
                                .when(can_up, |d| {
                                    d.on_activate(cx, move |this, _w, cx| {
                                        let id = id_up.clone();
                                        this.st.update(cx, |s, cx| s.move_rule(&id, -1, cx));
                                    })
                                }),
                            )
                            .child(
                                ui.icon_btn(
                                    ("rule-down", i),
                                    "▼",
                                    ui.l.t("ui.move_down"),
                                    can_down,
                                    this.focus.get(format!("rule-down:{}", rule.id), cx),
                                )
                                .when(can_down, |d| {
                                    d.on_activate(cx, move |this, _w, cx| {
                                        let id = id_down.clone();
                                        this.st.update(cx, |s, cx| s.move_rule(&id, 1, cx));
                                    })
                                }),
                            ),
                    )
                    .child(
                        ui.toggle(
                            ("rule-toggle", i),
                            rule.enabled,
                            this.focus.get(format!("rule-toggle:{}", rule.id), cx),
                        )
                        .on_activate(cx, move |this, _w, cx| {
                            let id = id_toggle.clone();
                            this.st.update(cx, |s, cx| s.toggle_rule(&id, cx));
                        }),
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
                        ui.btn_ghost(
                            ("rule-edit", i),
                            ui.l.t("ui.edit"),
                            this.focus.get(format!("rule-edit:{}", rule.id), cx),
                        )
                        .on_activate(cx, move |this, window, cx| {
                            this.edit_rule(Some(&edit_rule), false, window, cx)
                        }),
                    )
                    .child(
                        ui.btn_confirm(
                            ("rule-del", i),
                            ui.l.t("ui.remove"),
                            this.is_armed(&format!("rule-del:{id_delete}")),
                            this.focus.get(format!("rule-del:{}", rule.id), cx),
                        )
                        .on_activate(cx, move |this, _w, cx| {
                            let id = id_delete.clone();
                            if this.confirm_click(&format!("rule-del:{id}"), cx) {
                                this.st.update(cx, |s, cx| s.delete_rule(&id, cx));
                            }
                        }),
                    ),
            )
    }));

    let has_project = project_key.is_some();
    let editor = editing.map(|edit| {
        let invalid = edit.error.is_some();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(ui.field_label(ui.l.t("rules.editor")))
            .child(
                ui.field_frame_state(invalid).child(
                    Textarea::new(&this.inp.rule_body)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .when_some(edit.error, |d, key| d.child(ui.field_error(ui.l.t(key))))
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
                                    this.focus.get("rule-scope", cx),
                                )
                                .when(!has_project, |d| d.opacity(0.5))
                                .on_activate(cx, |this, _w, cx| {
                                    if this.st.read(cx).project_key().is_none() {
                                        this.notify_rule_needs_project(cx);
                                        return;
                                    }
                                    if let Some(e) = &mut this.rule_edit {
                                        e.project_only = !e.project_only;
                                    }
                                    cx.notify();
                                }),
                            )
                            .when(!has_project, |d| {
                                d.child(
                                    ui.micro(ui.l.t("ui.rule_needs_project"))
                                        .text_color(p.muted()),
                                )
                            }),
                    )
                    .child(editor_action_buttons(
                        this,
                        ui,
                        "discard-rule-edit",
                        "rule-cancel",
                        "rule-save",
                        ui.l.t("ui.save"),
                        this.focus.get("rule-cancel", cx),
                        this.focus.get("rule-save", cx),
                        |this, window, cx| this.cancel_rule_edit(window, cx),
                        |this, window, cx| this.save_rule_edit(window, cx),
                        cx,
                    )),
            )
    });

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            ui.section_header(
                ui.body_sm(ui.l.t("rules.sub")),
                [
                    ui.btn_secondary(
                        "rule-import",
                        ui.l.t("ui.rules_import"),
                        this.focus.get("rule-import", cx),
                    )
                    .on_activate(cx, |this, _w, cx| this.import_rules(cx))
                    .into_any_element(),
                    ui.btn_secondary(
                        "rule-export",
                        ui.l.t("ui.rules_export"),
                        this.focus.get("rule-export", cx),
                    )
                    .on_activate(cx, |this, _w, cx| this.export_rules(cx))
                    .into_any_element(),
                    ui.btn_secondary_state(
                        "rule-new-project",
                        ui.l.t("rules.new_project"),
                        s.project_key().is_some(),
                        this.focus.get("rule-new-project", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        this.edit_rule(None, true, window, cx)
                    })
                    .into_any_element(),
                    ui.btn_primary(
                        "rule-new",
                        ui.l.t("rules.new"),
                        None,
                        this.focus.get("rule-new", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        this.edit_rule(None, false, window, cx)
                    })
                    .into_any_element(),
                ],
            ),
        )
        .children(editor)
        .child(list)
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
    let all_structures: Vec<Structure> = built_in_structures()
        .into_iter()
        .chain(s.structures.iter().cloned())
        .collect();
    let list = ui
        .card()
        .flex()
        .flex_col()
        .children(all_structures.into_iter().enumerate().map(|(i, st)| {
            let builtin = is_built_in(&st.id);
            let is_default = default_id.as_deref() == Some(st.id.as_str());
            let id_default = st.id.clone();
            let id_delete = st.id.clone();
            let clone_st = st.clone();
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
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(ui.title_md(label))
                                .when(builtin, |d| {
                                    d.child(
                                        div()
                                            .px(px(6.))
                                            .py(px(1.))
                                            .rounded(px(9999.))
                                            .bg(p.hover())
                                            .child(
                                                ui.micro(ui.l.t("ui.built_in"))
                                                    .text_color(p.text2()),
                                            ),
                                    )
                                }),
                        )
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
                                ui.btn_ghost(
                                    ("st-default", i),
                                    ui.l.t("rules.set_default"),
                                    this.focus.get(format!("st-default:{}", st.id), cx),
                                )
                                .on_activate(
                                    cx,
                                    move |this, _w, cx| {
                                        let id = id_default.clone();
                                        this.st.update(cx, |s, cx| {
                                            s.set_default_structure(Some(id), cx)
                                        });
                                    },
                                ),
                            )
                        })
                        .child(
                            ui.btn_ghost(
                                ("st-clone", i),
                                ui.l.t("rules.duplicate"),
                                this.focus.get(format!("st-clone:{}", st.id), cx),
                            )
                            .on_activate(cx, move |this, window, cx| {
                                this.clone_structure(&clone_st, window, cx)
                            }),
                        )
                        .when(!builtin, |d| {
                            d.child(
                                ui.btn_ghost(
                                    ("st-edit", i),
                                    ui.l.t("ui.edit"),
                                    this.focus.get(format!("st-edit:{}", st.id), cx),
                                )
                                .on_activate(
                                    cx,
                                    move |this, window, cx| {
                                        this.edit_structure(Some(&edit_st), window, cx)
                                    },
                                ),
                            )
                            .child(
                                ui.btn_confirm(
                                    ("st-del", i),
                                    ui.l.t("ui.remove"),
                                    this.is_armed(&format!("st-del:{id_delete}")),
                                    this.focus.get(format!("st-del:{}", st.id), cx),
                                )
                                .on_activate(
                                    cx,
                                    move |this, _w, cx| {
                                        let id = id_delete.clone();
                                        if this.confirm_click(&format!("st-del:{id}"), cx) {
                                            this.st.update(cx, |s, cx| s.delete_structure(&id, cx));
                                        }
                                    },
                                ),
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
            .child(framed_input_state(
                ui,
                &this.inp.struct_label,
                edit.label_error.is_some(),
            ))
            .when_some(edit.label_error, |d, key| {
                d.child(ui.field_error(ui.l.t(key)))
            })
            .child(ui.field_label(ui.l.t("rules.struct_sections")))
            .child(
                ui.field_frame_state(edit.sections_error.is_some()).child(
                    Textarea::new(&this.inp.struct_sections)
                        .appearance(false)
                        .bordered(false),
                ),
            )
            .when_some(edit.sections_error, |d, key| {
                d.child(ui.field_error(ui.l.t(key)))
            })
            .child(
                editor_action_buttons(
                    this,
                    ui,
                    "discard-struct-edit",
                    "st-cancel",
                    "st-save",
                    ui.l.t("ui.save"),
                    this.focus.get("st-cancel", cx),
                    this.focus.get("st-save", cx),
                    |this, window, cx| this.cancel_struct_edit(window, cx),
                    |this, window, cx| this.save_structure_edit(window, cx),
                    cx,
                )
                .justify_end(),
            )
    });

    let (eval_a, eval_b) = s.effective_eval_structures();
    let eval_a_label = eval_a.as_ref().map_or_else(
        || ui.l.t("ui.structure_none").to_string(),
        |st| crate::views::shared::structure_label(ui.l.lang(), &st.id, &st.label),
    );
    let eval_b_label = eval_b.as_ref().map_or_else(
        || ui.l.t("ui.structure_none").to_string(),
        |st| crate::views::shared::structure_label(ui.l.lang(), &st.id, &st.label),
    );
    let can_eval = eval_a.is_some() && eval_b.is_some();

    let eval_select =
        |id: &'static str, title_key: &'static str, value: String, pop: crate::app::Pop| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .child(ui.micro(ui.l.t(title_key)).text_color(p.muted()))
                .child(
                    div()
                        .id(id)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(p.border_control())
                        .bg(p.surface())
                        .cursor_pointer()
                        .hover(move |d| d.bg(p.hover()))
                        .focusable_ring(this.focus.get(id, cx), p)
                        .child(ui.label(value).text_color(p.text()).min_w_0().truncate())
                        .child(ui.micro("▾").text_color(p.muted()).flex_none())
                        .on_activate(cx, move |this, window, cx| this.open_pop(pop, window, cx)),
                )
        };

    let render_eval_card = |report: &promptlens_core::eval_structure::StructureEvalReport| {
        let passed = report.passed();
        let display_label = crate::views::shared::structure_label(
            ui.l.lang(),
            &report.structure_id,
            &report.structure_label,
        );
        let check_badge = |ok: bool, key: &'static str| {
            let fg = if ok { p.success() } else { p.danger() };
            let bg = if ok {
                p.success_tint()
            } else {
                p.danger_tint()
            };
            let glyph = if ok { "✓" } else { "✕" };
            div()
                .px(px(6.))
                .py(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(fg)
                .bg(bg)
                .child(ui.micro(format!("{glyph} {}", ui.l.t(key))).text_color(fg))
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.surface())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(ui.title_md(display_label).truncate())
                    .child(ui.status_badge(
                        if passed { p.success() } else { p.danger() },
                        if passed {
                            p.success_tint()
                        } else {
                            p.danger_tint()
                        },
                        if passed {
                            ui.l.t("rules.eval_pass")
                        } else {
                            ui.l.t("rules.eval_fail")
                        },
                    )),
            )
            .children(report.cases.iter().map(|case| {
                let chars_text = ui.l.f(
                    "rules.eval_chars",
                    &[("count", &case.system_chars.to_string())],
                );
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(p.border())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                ui.mono(case.language_code.to_uppercase(), TEXT_MICRO)
                                    .text_color(p.text2()),
                            )
                            .child(ui.mono(chars_text, TEXT_MICRO).text_color(p.muted())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .child(check_badge(case.keeps_file, "rules.eval_check_file"))
                            .child(check_badge(
                                case.keeps_constraint,
                                "rules.eval_check_constraint",
                            ))
                            .child(check_badge(
                                case.keeps_language,
                                "rules.eval_check_language",
                            ))
                            .child(check_badge(
                                case.keeps_sections,
                                "rules.eval_check_sections",
                            )),
                    )
            }))
    };

    let evaluator_panel = ui
        .card()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(14.))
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
                        .flex_col()
                        .gap(px(2.))
                        .child(ui.title_md(ui.l.t("rules.eval_title")))
                        .child(ui.body_sm(ui.l.t("rules.eval_sub")).text_color(p.muted())),
                )
                .child(ui.status_badge(
                    p.success(),
                    p.success_tint(),
                    ui.l.t("rules.eval_offline_badge"),
                )),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_end()
                .gap(px(10.))
                .child(eval_select(
                    "eval-struct-a",
                    "rules.eval_struct_a",
                    eval_a_label,
                    crate::app::Pop::EvalStructureA,
                ))
                .child(eval_select(
                    "eval-struct-b",
                    "rules.eval_struct_b",
                    eval_b_label,
                    crate::app::Pop::EvalStructureB,
                ))
                .child(
                    ui.btn_primary_state(
                        "eval-struct-run",
                        ui.l.t("rules.eval_run"),
                        None,
                        can_eval,
                        this.focus.get("eval-struct-run", cx),
                    )
                    .when(can_eval, |b| {
                        b.on_activate(cx, |this, _w, cx| {
                            this.st.update(cx, |s, cx| s.run_structure_eval(cx));
                        })
                    }),
                ),
        )
        .when_some(s.eval_report.as_ref(), |d, (rep_a, rep_b)| {
            d.child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(render_eval_card(rep_a))
                    .child(render_eval_card(rep_b)),
            )
        });

    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            ui.section_header(
                ui.body_sm(ui.l.t("rules.struct_sub")),
                [
                    ui.btn_secondary(
                        "st-import",
                        ui.l.t("ui.structures_import"),
                        this.focus.get("st-import", cx),
                    )
                    .on_activate(cx, |this, _w, cx| this.import_structures(cx))
                    .into_any_element(),
                    ui.btn_secondary(
                        "st-export",
                        ui.l.t("ui.structures_export"),
                        this.focus.get("st-export", cx),
                    )
                    .on_activate(cx, |this, _w, cx| this.export_structures(cx))
                    .into_any_element(),
                    ui.btn_primary(
                        "st-new",
                        ui.l.t("rules.struct_new"),
                        None,
                        this.focus.get("st-new", cx),
                    )
                    .on_activate(cx, |this, window, cx| this.edit_structure(None, window, cx))
                    .into_any_element(),
                ],
            ),
        )
        .children(editor)
        .child(list)
        .child(evaluator_panel)
        .into_any_element()
}

fn prompt_preview_card(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let preview = build_rules_prompt_preview(s);
    let project_part = match &preview.project_name {
        Some(name) => format!("{}: {name}", ui.l.t("context.project")),
        None => ui.l.t("context.no_project").to_string(),
    };
    let rules_part = if preview.active_rules_count == 1 {
        ui.l.t("rules.preview_rules_one").to_string()
    } else {
        ui.l.f(
            "rules.preview_rules_many",
            &[("count", &preview.active_rules_count.to_string())],
        )
    };
    let meta = match (&preview.structure_id, &preview.structure_label) {
        (Some(id), Some(fallback)) => {
            let label = crate::views::shared::structure_label(ui.l.lang(), id, fallback);
            ui.l.f(
                "rules.preview_meta_structure",
                &[
                    ("project", &project_part),
                    ("structure", &label),
                    ("rules", &rules_part),
                ],
            )
        }
        _ => {
            let fallback_style = ui.l.t(crate::views::shared::style_key(preview.style));
            let style_label = preview
                .custom_style_name
                .as_deref()
                .unwrap_or(fallback_style.as_ref());
            ui.l.f(
                "rules.preview_meta_style",
                &[
                    ("project", &project_part),
                    ("style", style_label),
                    ("rules", &rules_part),
                ],
            )
        }
    };
    let prompt_for_copy = preview.prompt.clone();
    ui.card()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .min_w_0()
                        .child(ui.title_md(ui.l.t("rules.preview_title")))
                        .child(ui.body_sm(meta).text_color(p.muted())),
                )
                .child(
                    ui.btn_ghost(
                        "rules-preview-copy",
                        ui.l.t("ui.copy"),
                        this.focus.get("rules-preview-copy", cx),
                    )
                    .on_activate(cx, move |this, _w, cx| {
                        this.copy_text(prompt_for_copy.clone(), cx);
                    }),
                ),
        )
        .child(
            div()
                .id("rules-preview-body")
                .max_h(px(320.))
                .overflow_y_scroll()
                .p(px(12.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.border())
                .bg(p.surface())
                .child(ui.mono(preview.prompt, TEXT_SMALL).text_color(p.text())),
        )
        .into_any_element()
}

pub fn render(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    div()
        .id("rules-scroll")
        .track_scroll(&this.rules_scroll)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(ui.headline_lg(ui.l.t("rules.title")))
        .child(tabs(this, ui, s, cx))
        .child(match s.rules_tab {
            RulesTab::Rules => rules_list(this, ui, s, cx),
            RulesTab::Structures => structures_list(this, ui, s, cx),
        })
        .when(this.show_prompt_preview, |d| {
            d.child(prompt_preview_card(this, ui, s, cx))
        })
        .into_any_element()
}
