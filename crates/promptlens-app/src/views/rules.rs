//! Aba **Regras & Estruturas** (T5 + T14): regras globais/do projeto e estruturas de prompt,
//! com editor markdown.

use crate::app::{
    EvalCaseEdit, EvalCaseEditSnapshot, PromptLens, RuleEdit, StructEdit, framed_input_state,
};
use crate::state::{AppState, EvalMode, QuickSel, RulesTab};
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO, TEXT_SMALL};
use crate::views::shared::editor_action_buttons;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, PathPromptOptions, Point, Styled,
    Window, div, prelude::*, px,
};
use gpui_component::input::Textarea;
use promptlens_core::eval_live::LiveStructureEvalReport;
use promptlens_core::eval_structure::{
    AssertionKind, CaseCheckResult, EvalCase, OutputAssertions, StructureEvalReport,
    validate_forbidden_pattern,
};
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
        target: s.settings.optimization_target,
        style,
        structure: structure.as_ref(),
        agent: s.settings.agent.as_deref(),
        active_command: None,
        has_skills_catalog: false,
        language: &s.settings.output_language,
        request_for_lang: "",
        custom: &custom_instructions,
        rules: &rules,
        skill_directive: None,
        swarm_directive: None,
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

    fn prompt_export_json(
        &mut self,
        default_filename: &'static str,
        on_path: fn(&mut AppState, std::path::PathBuf, &mut Context<AppState>),
        cx: &mut Context<Self>,
    ) {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let rx = cx.prompt_for_new_path(&home, Some(default_filename));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.st.update(cx, |s, cx| on_path(s, path, cx));
                });
            }
        })
        .detach();
    }

    fn prompt_import_json(
        &mut self,
        on_path: fn(&mut AppState, std::path::PathBuf, &mut Context<AppState>),
        cx: &mut Context<Self>,
    ) {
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
                    this.st.update(cx, |s, cx| on_path(s, path, cx));
                });
            }
        })
        .detach();
    }

    pub fn export_rules(&mut self, cx: &mut Context<Self>) {
        self.prompt_export_json("promptlens-rules.json", AppState::export_rules_json, cx);
    }

    pub fn import_rules(&mut self, cx: &mut Context<Self>) {
        self.prompt_import_json(AppState::import_rules_json, cx);
    }

    pub fn export_structures(&mut self, cx: &mut Context<Self>) {
        self.prompt_export_json(
            "promptlens-structures.json",
            AppState::export_structures_json,
            cx,
        );
    }

    pub fn import_structures(&mut self, cx: &mut Context<Self>) {
        self.prompt_import_json(AppState::import_structures_json, cx);
    }

    pub fn edit_eval_case(
        &mut self,
        case: Option<&EvalCase>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.confirm_discard_if_dirty(
            self.is_eval_case_edit_dirty(cx),
            "discard-eval-case-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return;
        }
        let (
            id,
            name,
            enabled,
            request,
            terms,
            forbidden,
            lead_cmd,
            lang,
            max_chars,
            out_contains,
            out_forbidden,
            out_sections,
            out_max_chars,
            out_max_latency,
            out_must_be_json,
        ) = match case {
            Some(c) => (
                Some(c.id.clone()),
                c.name.clone(),
                c.enabled,
                c.request.clone(),
                c.must_keep.join(", "),
                format_forbidden_regex_lines(&c.forbidden_patterns),
                c.expected_lead_command.clone().unwrap_or_default(),
                c.language.clone(),
                c.max_chars.map(|n| n.to_string()).unwrap_or_default(),
                c.output_assertions.contains.join(", "),
                format_forbidden_regex_lines(&c.output_assertions.forbidden_regex),
                c.output_assertions.required_sections.join(", "),
                c.output_assertions
                    .max_chars
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                c.output_assertions
                    .max_latency_ms
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                c.output_assertions.must_be_json,
            ),
            None => (
                None,
                String::new(),
                true,
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                "auto".to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                false,
            ),
        };
        self.eval_case_edit = Some(EvalCaseEdit {
            id,
            name,
            enabled,
            out_must_be_json,
            request_error: None,
            regex_error: None,
            max_chars_error: None,
            out_regex_error: None,
            out_max_chars_error: None,
            out_max_latency_error: None,
            initial: EvalCaseEditSnapshot {
                request: request.clone(),
                must_keep: terms.clone(),
                forbidden: forbidden.clone(),
                lead_cmd: lead_cmd.clone(),
                language: lang.clone(),
                max_chars: max_chars.clone(),
                out_contains: out_contains.clone(),
                out_forbidden: out_forbidden.clone(),
                out_sections: out_sections.clone(),
                out_max_chars: out_max_chars.clone(),
                out_max_latency: out_max_latency.clone(),
                out_must_be_json,
            },
        });
        self.inp
            .eval_case_request
            .update(cx, |i, cx| i.set_value(request, window, cx));
        self.inp
            .eval_case_must_keep
            .update(cx, |i, cx| i.set_value(terms, window, cx));
        self.inp
            .eval_case_forbidden
            .update(cx, |i, cx| i.set_value(forbidden, window, cx));
        self.inp
            .eval_case_lead_cmd
            .update(cx, |i, cx| i.set_value(lead_cmd, window, cx));
        self.inp
            .eval_case_language
            .update(cx, |i, cx| i.set_value(lang, window, cx));
        self.inp
            .eval_case_max_chars
            .update(cx, |i, cx| i.set_value(max_chars, window, cx));
        self.inp
            .eval_case_out_contains
            .update(cx, |i, cx| i.set_value(out_contains, window, cx));
        self.inp
            .eval_case_out_forbidden
            .update(cx, |i, cx| i.set_value(out_forbidden, window, cx));
        self.inp
            .eval_case_out_sections
            .update(cx, |i, cx| i.set_value(out_sections, window, cx));
        self.inp
            .eval_case_out_max_chars
            .update(cx, |i, cx| i.set_value(out_max_chars, window, cx));
        self.inp
            .eval_case_out_max_latency
            .update(cx, |i, cx| i.set_value(out_max_latency, window, cx));
        self.inp
            .eval_case_request
            .update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    pub fn cancel_eval_case_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.is_eval_case_edit_dirty(cx);
        self.cancel_inline_edit(
            dirty,
            "discard-eval-case-edit",
            |this| this.eval_case_edit = None,
            window,
            cx,
        );
    }

    pub fn save_eval_case_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(current) = self.eval_case_edit.clone() else {
            return;
        };
        let l = self.st.read(cx).l();
        let request = self
            .inp
            .eval_case_request
            .read(cx)
            .value()
            .trim()
            .to_string();
        let terms_raw = self.inp.eval_case_must_keep.read(cx).value().to_string();
        let forbidden_raw = self.inp.eval_case_forbidden.read(cx).value().to_string();
        let lead_cmd_raw = self
            .inp
            .eval_case_lead_cmd
            .read(cx)
            .value()
            .trim()
            .to_string();
        let lang_raw = self
            .inp
            .eval_case_language
            .read(cx)
            .value()
            .trim()
            .to_string();
        let max_raw = self
            .inp
            .eval_case_max_chars
            .read(cx)
            .value()
            .trim()
            .to_string();
        let out_contains_raw = self.inp.eval_case_out_contains.read(cx).value().to_string();
        let out_forbidden_raw = self
            .inp
            .eval_case_out_forbidden
            .read(cx)
            .value()
            .to_string();
        let out_sections_raw = self.inp.eval_case_out_sections.read(cx).value().to_string();
        let out_max_raw = self
            .inp
            .eval_case_out_max_chars
            .read(cx)
            .value()
            .trim()
            .to_string();
        let out_latency_raw = self
            .inp
            .eval_case_out_max_latency
            .read(cx)
            .value()
            .trim()
            .to_string();

        let request_error = request
            .is_empty()
            .then_some("rules.eval_err_request_required");

        let forbidden_patterns = parse_forbidden_regex_lines(&forbidden_raw);
        let regex_error = validate_forbidden_regex_list(&forbidden_patterns)
            .err()
            .map(|(pat, err)| {
                l.f(
                    "rules.eval_err_invalid_regex",
                    &[("pattern", &pat), ("error", &err)],
                )
            });

        let out_forbidden_patterns = parse_forbidden_regex_lines(&out_forbidden_raw);
        let out_regex_error = validate_forbidden_regex_list(&out_forbidden_patterns)
            .err()
            .map(|(pat, err)| {
                l.f(
                    "rules.eval_err_invalid_regex",
                    &[("pattern", &pat), ("error", &err)],
                )
            });

        let (max_chars, max_chars_error) = if max_raw.is_empty() {
            (None, None)
        } else {
            match max_raw.parse::<usize>() {
                Ok(n) if n > 0 => (Some(n), None),
                _ => (None, Some("rules.eval_err_invalid_max_chars")),
            }
        };

        let (out_max_chars, out_max_chars_error) = if out_max_raw.is_empty() {
            (None, None)
        } else {
            match out_max_raw.parse::<usize>() {
                Ok(n) if n > 0 => (Some(n), None),
                _ => (None, Some("rules.eval_err_invalid_max_chars")),
            }
        };

        let (out_max_latency_ms, out_max_latency_error) = if out_latency_raw.is_empty() {
            (None, None)
        } else {
            match out_latency_raw.parse::<u64>() {
                Ok(n) if n > 0 => (Some(n), None),
                _ => (None, Some("rules.eval_err_invalid_max_latency")),
            }
        };

        if request_error.is_some()
            || regex_error.is_some()
            || max_chars_error.is_some()
            || out_regex_error.is_some()
            || out_max_chars_error.is_some()
            || out_max_latency_error.is_some()
        {
            if let Some(edit) = &mut self.eval_case_edit {
                edit.request_error = request_error;
                edit.regex_error = regex_error;
                edit.max_chars_error = max_chars_error;
                edit.out_regex_error = out_regex_error;
                edit.out_max_chars_error = out_max_chars_error;
                edit.out_max_latency_error = out_max_latency_error;
            }
            if request_error.is_some() {
                self.inp
                    .eval_case_request
                    .update(cx, |i, cx| i.focus(window, cx));
            } else if self
                .eval_case_edit
                .as_ref()
                .is_some_and(|e| e.regex_error.is_some())
            {
                self.inp
                    .eval_case_forbidden
                    .update(cx, |i, cx| i.focus(window, cx));
            } else if max_chars_error.is_some() {
                self.inp
                    .eval_case_max_chars
                    .update(cx, |i, cx| i.focus(window, cx));
            } else if self
                .eval_case_edit
                .as_ref()
                .is_some_and(|e| e.out_regex_error.is_some())
            {
                self.inp
                    .eval_case_out_forbidden
                    .update(cx, |i, cx| i.focus(window, cx));
            } else if out_max_chars_error.is_some() {
                self.inp
                    .eval_case_out_max_chars
                    .update(cx, |i, cx| i.focus(window, cx));
            } else {
                self.inp
                    .eval_case_out_max_latency
                    .update(cx, |i, cx| i.focus(window, cx));
            }
            cx.notify();
            return;
        }

        let must_keep: Vec<String> = terms_raw
            .split([',', '\n'])
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let out_contains: Vec<String> = out_contains_raw
            .split([',', '\n'])
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let out_sections: Vec<String> = out_sections_raw
            .split([',', '\n'])
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let expected_lead_command = (!lead_cmd_raw.is_empty()).then_some(lead_cmd_raw);
        let language = if lang_raw.is_empty() {
            "auto".to_string()
        } else {
            lang_raw
        };

        let case = EvalCase {
            id: current.id.unwrap_or_default(),
            name: current.name,
            request,
            language,
            must_keep,
            forbidden_patterns,
            expected_lead_command,
            max_chars,
            enabled: current.enabled,
            output_assertions: OutputAssertions {
                contains: out_contains,
                forbidden_regex: out_forbidden_patterns,
                must_be_json: current.out_must_be_json,
                required_sections: out_sections,
                max_chars: out_max_chars,
                max_latency_ms: out_max_latency_ms,
            }
            .sanitize(),
        };
        self.eval_case_edit = None;
        self.st.update(cx, |s, cx| s.save_eval_case(case, cx));
        self.refocus(window, cx);
        cx.notify();
    }

    pub fn export_eval_cases(&mut self, cx: &mut Context<Self>) {
        self.prompt_export_json(
            "promptlens-eval-cases.json",
            AppState::export_eval_cases_json,
            cx,
        );
    }

    pub fn import_eval_cases(&mut self, cx: &mut Context<Self>) {
        self.prompt_import_json(AppState::import_eval_cases_json, cx);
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
                            s.cancel_live_structure_eval(cx);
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
                .aria_toggled(gpui::Toggled::from(preview_on))
                .child(crate::widgets::spoken(ui.l.t("rules.preview_toggle")))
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
                            rule.text.clone(),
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
                            this.delete_rule_confirmed(&id_delete, cx);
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
                ui.field_frame_state(invalid)
                    .child(crate::widgets::reveal_input(&this.inp.rule_body))
                    .child(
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
                                        this.delete_structure_confirmed(&id_delete, cx);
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
                ui.l.t("rules.struct_name"),
                &this.inp.struct_label,
                edit.label_error.is_some(),
            ))
            .when_some(edit.label_error, |d, key| {
                d.child(ui.field_error(ui.l.t(key)))
            })
            .child(ui.field_label(ui.l.t("rules.struct_sections")))
            .child(
                ui.field_frame_state(edit.sections_error.is_some())
                    .child(crate::widgets::reveal_input(&this.inp.struct_sections))
                    .child(
                        Textarea::new(&this.inp.struct_sections)
                            .aria_label(ui.l.t("rules.struct_sections"))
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
    let eval_mode = s.eval_mode;
    let eval_profile_id = s.effective_eval_profile();
    let eval_profile_label = s
        .ab_model_label(eval_profile_id.as_deref())
        .unwrap_or_else(|| ui.l.t("rules.eval_select_profile").to_string());
    let live_running = s.is_live_eval_running();
    let eval_a_label = eval_a.as_ref().map_or_else(
        || ui.l.t("ui.structure_none").to_string(),
        |st| crate::views::shared::structure_label(ui.l.lang(), &st.id, &st.label),
    );
    let eval_b_label = eval_b.as_ref().map_or_else(
        || ui.l.t("ui.structure_none").to_string(),
        |st| crate::views::shared::structure_label(ui.l.lang(), &st.id, &st.label),
    );
    let enabled_cases_count = s.eval_cases.iter().filter(|c| c.enabled).count();
    let eval_disabled_hint = match eval_mode {
        EvalMode::Offline => {
            eval_run_disabled_hint(eval_a.is_some(), eval_b.is_some(), enabled_cases_count)
        }
        EvalMode::Live => eval_live_run_disabled_hint(
            eval_a.is_some(),
            eval_b.is_some(),
            eval_profile_id.is_some(),
            enabled_cases_count,
        ),
    };
    let can_eval = eval_disabled_hint.is_none() && !live_running;
    let eval_ctx = s.build_eval_context();
    let active_rules_text = if eval_ctx.rules.len() == 1 {
        ui.l.t("rules.preview_rules_one").to_string()
    } else {
        ui.l.f(
            "rules.preview_rules_many",
            &[("count", &eval_ctx.rules.len().to_string())],
        )
    };
    let active_agent_text = eval_ctx
        .agent
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| ui.l.t("rules.eval_agent_auto").to_string());
    let context_summary = if eval_ctx.custom_instructions.trim().is_empty() {
        ui.l.f(
            "rules.eval_context_summary",
            &[("rules", &active_rules_text), ("agent", &active_agent_text)],
        )
    } else {
        ui.l.f(
            "rules.eval_context_summary_custom",
            &[("rules", &active_rules_text), ("agent", &active_agent_text)],
        )
    };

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

    let render_eval_card = |slot: &'static str, report: &StructureEvalReport| {
        let passed = report.passed();
        let passed_cases = report.passed_cases_count();
        let total_cases = report.cases.len();
        let display_label = crate::views::shared::structure_label(
            ui.l.lang(),
            &report.structure_id,
            &report.structure_label,
        );
        let status_label = if passed {
            ui.l.f(
                "rules.eval_pass_count",
                &[
                    ("passed", &passed_cases.to_string()),
                    ("total", &total_cases.to_string()),
                ],
            )
        } else {
            ui.l.f(
                "rules.eval_fail_count",
                &[
                    ("passed", &passed_cases.to_string()),
                    ("total", &total_cases.to_string()),
                ],
            )
        };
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .child(
                                div()
                                    .px(px(5.))
                                    .py(px(1.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(p.border())
                                    .bg(p.surface())
                                    .child(ui.mono(slot, TEXT_MICRO).text_color(p.muted())),
                            )
                            .child(ui.title_md(display_label).min_w_0().truncate()),
                    )
                    .child(ui.status_badge(
                        if passed { p.success() } else { p.danger() },
                        if passed {
                            p.success_tint()
                        } else {
                            p.danger_tint()
                        },
                        status_label,
                    )),
            )
            .children(report.cases.iter().map(|case| {
                let chars_text = match case.max_chars {
                    Some(max) => ui.l.f(
                        "rules.eval_chars_budget",
                        &[
                            ("count", &case.prompt_chars.to_string()),
                            ("max", &max.to_string()),
                        ],
                    ),
                    None => ui.l.f(
                        "rules.eval_chars",
                        &[("count", &case.prompt_chars.to_string())],
                    ),
                };
                let chars_color = if case.within_budget {
                    p.muted()
                } else {
                    p.danger()
                };
                let reasons = eval_failure_reasons(ui.l, case);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(p.border())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                ui.body_sm(case.request.clone())
                                    .text_color(p.text())
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(
                                ui.mono(chars_text, TEXT_MICRO)
                                    .text_color(chars_color)
                                    .flex_none(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .child(check_badge(case.keeps_terms, "rules.eval_check_terms"))
                            .when(case.has_forbidden_patterns || !case.no_forbidden, |d| {
                                d.child(check_badge(
                                    case.no_forbidden,
                                    "rules.eval_check_forbidden",
                                ))
                            })
                            .when(
                                case.has_expected_lead_command || !case.keeps_lead_command,
                                |d| {
                                    d.child(check_badge(
                                        case.keeps_lead_command,
                                        "rules.eval_check_command",
                                    ))
                                },
                            )
                            .child(check_badge(case.keeps_rules, "rules.eval_check_rules"))
                            .child(check_badge(
                                case.keeps_language,
                                "rules.eval_check_language",
                            ))
                            .child(check_badge(
                                case.keeps_sections,
                                "rules.eval_check_sections",
                            ))
                            .when(case.max_chars.is_some() || !case.within_budget, |d| {
                                d.child(check_badge(case.within_budget, "rules.eval_check_budget"))
                            }),
                    )
                    .when(!reasons.is_empty(), |d| {
                        d.child(
                            div().flex().flex_col().gap(px(2.)).children(
                                reasons
                                    .into_iter()
                                    .map(|reason| ui.micro(reason).text_color(p.danger())),
                            ),
                        )
                    })
            }))
    };

    let meta_chip = |text: String| {
        div()
            .px(px(6.))
            .py(px(2.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.surface())
            .child(ui.mono(text, TEXT_MICRO).text_color(p.muted()))
    };

    let render_eval_case_editor = |edit: &EvalCaseEdit, has_top_border: bool| {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .bg(p.surface())
            .when(has_top_border, |d| d.border_t_1().border_color(p.border()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(220.))
                            .child(ui.field_label(ui.l.t("rules.eval_case_request_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_case_request_label"),
                                &this.inp.eval_case_request,
                                edit.request_error.is_some(),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(210.))
                            .child(ui.field_label(ui.l.t("rules.eval_case_terms_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_case_terms_label"),
                                &this.inp.eval_case_must_keep,
                                false,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(120.))
                            .child(ui.field_label(ui.l.t("rules.eval_case_max_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_case_max_label"),
                                &this.inp.eval_case_max_chars,
                                edit.max_chars_error.is_some(),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(200.))
                            .child(ui.field_label(ui.l.t("rules.eval_case_regex_label")))
                            .child(
                                ui.field_frame_state(edit.regex_error.is_some())
                                    .child(crate::widgets::reveal_input(
                                        &this.inp.eval_case_forbidden,
                                    ))
                                    .child(
                                        Textarea::new(&this.inp.eval_case_forbidden)
                                            .aria_label(ui.l.t("rules.eval_case_regex_label"))
                                            .appearance(false)
                                            .bordered(false),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(160.))
                            .child(ui.field_label(ui.l.t("rules.eval_case_cmd_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_case_cmd_label"),
                                &this.inp.eval_case_lead_cmd,
                                false,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(140.))
                            .child(ui.field_label(ui.l.t("rules.eval_case_lang_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_case_lang_label"),
                                &this.inp.eval_case_language,
                                false,
                            )),
                    )
                    .child(editor_action_buttons(
                        this,
                        ui,
                        "discard-eval-case-edit",
                        "eval-case-cancel",
                        "eval-case-save",
                        ui.l.t("ui.save"),
                        this.focus.get("eval-case-cancel", cx),
                        this.focus.get("eval-case-save", cx),
                        |this, window, cx| this.cancel_eval_case_edit(window, cx),
                        |this, window, cx| this.save_eval_case_edit(window, cx),
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_end()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(180.))
                            .child(ui.field_label(ui.l.t("rules.eval_out_contains_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_out_contains_label"),
                                &this.inp.eval_case_out_contains,
                                false,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(180.))
                            .child(ui.field_label(ui.l.t("rules.eval_out_forbidden_label")))
                            .child(
                                ui.field_frame_state(edit.out_regex_error.is_some())
                                    .child(crate::widgets::reveal_input(
                                        &this.inp.eval_case_out_forbidden,
                                    ))
                                    .child(
                                        Textarea::new(&this.inp.eval_case_out_forbidden)
                                            .aria_label(ui.l.t("rules.eval_out_forbidden_label"))
                                            .appearance(false)
                                            .bordered(false),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(160.))
                            .child(ui.field_label(ui.l.t("rules.eval_out_sections_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_out_sections_label"),
                                &this.inp.eval_case_out_sections,
                                false,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(110.))
                            .child(ui.field_label(ui.l.t("rules.eval_out_max_chars_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_out_max_chars_label"),
                                &this.inp.eval_case_out_max_chars,
                                edit.out_max_chars_error.is_some(),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(110.))
                            .child(ui.field_label(ui.l.t("rules.eval_out_max_latency_label")))
                            .child(framed_input_state(
                                ui,
                                ui.l.t("rules.eval_out_max_latency_label"),
                                &this.inp.eval_case_out_max_latency,
                                edit.out_max_latency_error.is_some(),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .pb(px(5.))
                            .child(
                                ui.toggle(
                                    "eval-case-out-json",
                                    ui.l.t("rules.eval_out_json_label"),
                                    edit.out_must_be_json,
                                    this.focus.get("eval-case-out-json", cx),
                                )
                                .on_activate(cx, |this, _w, cx| {
                                    if let Some(edit) = &mut this.eval_case_edit {
                                        edit.out_must_be_json = !edit.out_must_be_json;
                                        cx.notify();
                                    }
                                }),
                            )
                            .child(
                                ui.micro(ui.l.t("rules.eval_out_json_label"))
                                    .text_color(p.text2()),
                            ),
                    ),
            )
            .when_some(edit.request_error, |d, key| {
                d.child(ui.field_error(ui.l.t(key)))
            })
            .when_some(edit.regex_error.clone(), |d, msg| {
                d.child(ui.field_error(msg))
            })
            .when_some(edit.max_chars_error, |d, key| {
                d.child(ui.field_error(ui.l.t(key)))
            })
            .when_some(edit.out_regex_error.clone(), |d, msg| {
                d.child(ui.field_error(msg))
            })
            .when_some(edit.out_max_chars_error, |d, key| {
                d.child(ui.field_error(ui.l.t(key)))
            })
            .when_some(edit.out_max_latency_error, |d, key| {
                d.child(ui.field_error(ui.l.t(key)))
            })
    };

    let show_editor_at_top = this.eval_case_edit.as_ref().is_some_and(|edit| {
        edit.id.is_none()
            || !s
                .eval_cases
                .iter()
                .any(|case| edit.id.as_deref() == Some(case.id.as_str()))
    });

    let cases_list = div()
        .flex()
        .flex_col()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.surface())
        .when(
            s.eval_cases.is_empty() && this.eval_case_edit.is_none(),
            |d| {
                d.child(
                    div().p(px(12.)).child(
                        ui.body_sm(ui.l.t("rules.eval_cases_empty"))
                            .text_color(p.muted()),
                    ),
                )
            },
        )
        .when_some(
            this.eval_case_edit.as_ref().filter(|_| show_editor_at_top),
            |d, edit| d.child(render_eval_case_editor(edit, false)),
        )
        .children(s.eval_cases.iter().enumerate().map(|(i, case)| {
            let has_top_border = show_editor_at_top || i > 0;
            if let Some(edit) = &this.eval_case_edit
                && edit.id.as_deref() == Some(case.id.as_str())
            {
                return render_eval_case_editor(edit, has_top_border);
            }
            let id_toggle = case.id.clone();
            let id_delete = case.id.clone();
            let case_for_edit = case.clone();
            let mut chips = Vec::new();
            if !case.must_keep.is_empty() {
                let terms = case.must_keep.join(", ");
                chips.push(meta_chip(
                    ui.l.f("rules.eval_case_terms_chip", &[("terms", &terms)]),
                ));
            }
            if !case.forbidden_patterns.is_empty() {
                let pats = case.forbidden_patterns.join(", ");
                chips.push(meta_chip(
                    ui.l.f("rules.eval_case_regex_chip", &[("patterns", &pats)]),
                ));
            }
            if let Some(cmd) = &case.expected_lead_command {
                chips.push(meta_chip(
                    ui.l.f("rules.eval_case_cmd_chip", &[("cmd", cmd)]),
                ));
            }
            if let Some(max) = case.max_chars {
                chips.push(meta_chip(
                    ui.l.f("rules.eval_case_max_chip", &[("max", &max.to_string())]),
                ));
            }
            if !case.output_assertions.is_empty() {
                chips.push(meta_chip(ui.l.f(
                    "rules.eval_case_assertions_chip",
                    &[(
                        "count",
                        &case.output_assertions.assertion_count().to_string(),
                    )],
                )));
            }
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .when(has_top_border, |d| d.border_t_1().border_color(p.border()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .flex_1()
                        .min_w_0()
                        .child(
                            ui.toggle(
                                ("eval-case-toggle", i),
                                case.name.clone(),
                                case.enabled,
                                this.focus.get(format!("eval-case-toggle:{}", case.id), cx),
                            )
                            .on_activate(cx, move |this, _w, cx| {
                                let id = id_toggle.clone();
                                this.st.update(cx, |s, cx| s.toggle_eval_case(&id, cx));
                            }),
                        )
                        .child(
                            ui.body_sm(case.request.clone())
                                .text_color(if case.enabled { p.text() } else { p.muted() })
                                .min_w_0()
                                .truncate(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .children(chips)
                        .child(
                            ui.btn_ghost(
                                ("eval-case-edit", i),
                                ui.l.t("ui.edit"),
                                this.focus.get(format!("eval-case-edit:{}", case.id), cx),
                            )
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    this.edit_eval_case(Some(&case_for_edit), window, cx);
                                },
                            ),
                        )
                        .child(
                            ui.btn_confirm(
                                ("eval-case-del", i),
                                ui.l.t("ui.delete"),
                                this.is_armed(&format!("eval-case-del:{id_delete}")),
                                this.focus.get(format!("eval-case-del:{}", case.id), cx),
                            )
                            .on_activate(cx, move |this, _w, cx| {
                                this.delete_eval_case_confirmed(&id_delete, cx);
                            }),
                        ),
                )
        }));

    let render_live_eval_card = |slot: &'static str, report: &LiveStructureEvalReport| {
        let passed = report.passed();
        let passed_cases = report.passed_cases_count();
        let total_cases = report.cases.len();
        let pass_rate = report.pass_rate().round() as usize;
        let display_label = crate::views::shared::structure_label(
            ui.l.lang(),
            &report.structure_id,
            &report.structure_label,
        );
        let status_label = if report.cancelled {
            ui.l.t("rules.eval_live_cancelled").to_string()
        } else {
            ui.l.f(
                "rules.eval_live_pass_rate",
                &[
                    ("passed", &passed_cases.to_string()),
                    ("total", &total_cases.to_string()),
                    ("rate", &pass_rate.to_string()),
                ],
            )
        };
        let avg_ms_label = ui.l.f(
            "rules.eval_live_avg_ms",
            &[("ms", &report.avg_latency_ms().to_string())],
        );
        let badge_fg = if report.cancelled {
            p.muted()
        } else if passed {
            p.success()
        } else {
            p.danger()
        };
        let badge_bg = if report.cancelled {
            p.surface()
        } else if passed {
            p.success_tint()
        } else {
            p.danger_tint()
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .child(
                                div()
                                    .px(px(5.))
                                    .py(px(1.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(p.border())
                                    .bg(p.surface())
                                    .child(ui.mono(slot, TEXT_MICRO).text_color(p.muted())),
                            )
                            .child(ui.title_md(display_label).min_w_0().truncate()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .flex_none()
                            .child(ui.mono(avg_ms_label, TEXT_MICRO).text_color(p.muted()))
                            .child(ui.status_badge(badge_fg, badge_bg, status_label)),
                    ),
            )
            .children(report.cases.iter().map(|case| {
                let case_ok = case.passed();
                let case_fg = if case.cancelled {
                    p.muted()
                } else if case_ok {
                    p.success()
                } else {
                    p.danger()
                };
                let case_bg = if case.cancelled {
                    p.surface()
                } else if case_ok {
                    p.success_tint()
                } else {
                    p.danger_tint()
                };
                let case_glyph = if case.cancelled {
                    "–"
                } else if case_ok {
                    "✓"
                } else {
                    "✕"
                };
                let reasons: Vec<String> = case
                    .assertions
                    .failure_reasons()
                    .into_iter()
                    .map(str::to_string)
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(p.border())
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
                                    .gap(px(6.))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .px(px(5.))
                                            .py(px(1.))
                                            .rounded(px(RADIUS_SM))
                                            .border_1()
                                            .border_color(case_fg)
                                            .bg(case_bg)
                                            .flex_none()
                                            .child(ui.micro(case_glyph).text_color(case_fg)),
                                    )
                                    .child(
                                        ui.body_sm(case.request.clone())
                                            .text_color(p.text())
                                            .min_w_0()
                                            .truncate(),
                                    ),
                            )
                            .child(
                                ui.mono(format!("{} ms", case.latency_ms), TEXT_MICRO)
                                    .text_color(p.muted())
                                    .flex_none(),
                            ),
                    )
                    .child(if case.assertions.is_empty() {
                        div()
                            .child(
                                ui.micro(ui.l.t("rules.eval_live_no_assertions"))
                                    .text_color(p.muted()),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .children(case.assertions.checks.iter().map(|chk| {
                                let fg = if chk.passed { p.success() } else { p.danger() };
                                let bg = if chk.passed {
                                    p.success_tint()
                                } else {
                                    p.danger_tint()
                                };
                                let glyph = if chk.passed { "✓" } else { "✕" };
                                let kind_label = ui.l.t(assertion_kind_key(chk.kind));
                                div()
                                    .px(px(6.))
                                    .py(px(2.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(fg)
                                    .bg(bg)
                                    .child(
                                        ui.micro(format!("{glyph} {kind_label}: {}", chk.target))
                                            .text_color(fg),
                                    )
                            }))
                            .into_any_element()
                    })
                    .when(!case.raw_output_preview.is_empty(), |d| {
                        d.child(
                            div()
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.card())
                                .child(
                                    ui.micro(case.raw_output_preview.clone())
                                        .text_color(p.text2()),
                                ),
                        )
                    })
                    .when_some(case.error.as_ref(), |d, err| {
                        d.child(ui.micro(err.clone()).text_color(p.danger()))
                    })
                    .when(!reasons.is_empty(), |d| {
                        d.child(
                            div().flex().flex_col().gap(px(2.)).children(
                                reasons
                                    .into_iter()
                                    .map(|reason| ui.micro(reason).text_color(p.danger())),
                            ),
                        )
                    })
            }))
    };

    let eval_mode_btn = |id: &'static str, label_key: &'static str, target: EvalMode| {
        let active = eval_mode == target;
        div()
            .id(id)
            .px(px(8.))
            .py(px(4.))
            .rounded(px(4.))
            .cursor_pointer()
            .focusable_ring(this.focus.get(id, cx), p)
            .when(active, |d| d.bg(p.primary()).text_color(p.on_primary()))
            .when(!active, |d| {
                d.text_color(p.text2())
                    .hover(move |h| h.bg(p.hover()).text_color(p.text()))
            })
            .child(ui.micro(ui.l.t(label_key)).text_color(if active {
                p.on_primary()
            } else {
                p.text2()
            }))
            .on_activate(cx, move |this, _w, cx| {
                this.st.update(cx, |s, cx| s.set_eval_mode(target, cx));
            })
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
                .flex_col()
                .gap(px(4.))
                .pb(px(10.))
                .border_b_1()
                .border_color(p.border())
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
                                .gap(px(8.))
                                .child(ui.title_md(ui.l.t("rules.eval_title")))
                                .child(if eval_mode == EvalMode::Offline {
                                    ui.status_badge(
                                        p.success(),
                                        p.success_tint(),
                                        ui.l.t("rules.eval_offline_badge"),
                                    )
                                } else {
                                    ui.status_badge(
                                        p.primary(),
                                        p.primary_tint(),
                                        ui.l.t("rules.eval_live_badge"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .p(px(2.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.surface())
                                .child(eval_mode_btn(
                                    "eval-mode-offline",
                                    "rules.eval_mode_offline",
                                    EvalMode::Offline,
                                ))
                                .child(eval_mode_btn(
                                    "eval-mode-live",
                                    "rules.eval_mode_live",
                                    EvalMode::Live,
                                )),
                        ),
                )
                .child(ui.body_sm(context_summary).text_color(p.muted()))
                .child(ui.micro(ui.l.t("rules.eval_sub")).text_color(p.muted())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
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
                        .when(eval_mode == EvalMode::Live, |d| {
                            d.child(eval_select(
                                "eval-profile",
                                "rules.eval_profile",
                                eval_profile_label,
                                crate::app::Pop::EvalProfile,
                            ))
                        })
                        .child(if eval_mode == EvalMode::Live && live_running {
                            let progress_text = s.eval_live_run.as_ref().map_or_else(
                                || ui.l.t("rules.eval_cancel").to_string(),
                                |r| {
                                    ui.l.f(
                                        "rules.eval_live_progress",
                                        &[
                                            ("completed", &r.completed.to_string()),
                                            ("total", &r.total.to_string()),
                                        ],
                                    )
                                },
                            );
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(ui.micro(progress_text).text_color(p.primary()))
                                .child(
                                    ui.btn_secondary(
                                        "eval-live-cancel",
                                        ui.l.t("rules.eval_cancel"),
                                        this.focus.get("eval-live-cancel", cx),
                                    )
                                    .text_color(p.danger())
                                    .on_activate(
                                        cx,
                                        |this, _w, cx| {
                                            this.st.update(cx, |s, cx| {
                                                s.cancel_live_structure_eval(cx)
                                            });
                                        },
                                    ),
                                )
                                .into_any_element()
                        } else {
                            let run_label = if eval_mode == EvalMode::Live {
                                ui.l.t("rules.eval_run_live")
                            } else {
                                ui.l.t("rules.eval_run")
                            };
                            ui.btn_primary_state(
                                "eval-struct-run",
                                run_label,
                                None,
                                can_eval,
                                this.focus.get("eval-struct-run", cx),
                            )
                            .when(can_eval, |b| {
                                b.on_activate(cx, move |this, _w, cx| {
                                    this.st.update(cx, |s, cx| match s.eval_mode {
                                        EvalMode::Offline => s.run_structure_eval(cx),
                                        EvalMode::Live => s.run_live_structure_eval(cx),
                                    });
                                })
                            })
                            .into_any_element()
                        }),
                )
                .when_some(eval_disabled_hint, |d, hint_key| {
                    d.child(ui.micro(ui.l.t(hint_key)).text_color(p.muted()))
                }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            ui.label(ui.l.t("rules.eval_cases_title"))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.text()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    ui.btn_secondary(
                                        "eval-load-starters",
                                        ui.l.t("rules.eval_load_starters"),
                                        this.focus.get("eval-load-starters", cx),
                                    )
                                    .on_activate(
                                        cx,
                                        |this, _w, cx| {
                                            this.st
                                                .update(cx, |s, cx| s.load_starter_eval_cases(cx));
                                        },
                                    ),
                                )
                                .child(
                                    ui.btn_secondary(
                                        "eval-import-cases",
                                        ui.l.t("rules.eval_import"),
                                        this.focus.get("eval-import-cases", cx),
                                    )
                                    .on_activate(
                                        cx,
                                        |this, _w, cx| {
                                            this.import_eval_cases(cx);
                                        },
                                    ),
                                )
                                .child(
                                    ui.btn_secondary(
                                        "eval-export-cases",
                                        ui.l.t("rules.eval_export"),
                                        this.focus.get("eval-export-cases", cx),
                                    )
                                    .on_activate(
                                        cx,
                                        |this, _w, cx| {
                                            this.export_eval_cases(cx);
                                        },
                                    ),
                                )
                                .child(
                                    ui.btn_secondary(
                                        "eval-new-case",
                                        ui.l.t("rules.eval_new_case"),
                                        this.focus.get("eval-new-case", cx),
                                    )
                                    .on_activate(
                                        cx,
                                        |this, window, cx| {
                                            this.edit_eval_case(None, window, cx);
                                        },
                                    ),
                                ),
                        ),
                )
                .child(cases_list),
        )
        .when_some(
            (eval_mode == EvalMode::Offline)
                .then_some(s.eval_report.as_ref())
                .flatten(),
            |d, (rep_a, rep_b)| {
                d.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(render_eval_card("A", rep_a))
                        .child(render_eval_card("B", rep_b)),
                )
            },
        )
        .when_some(
            (eval_mode == EvalMode::Live)
                .then_some(s.eval_live_run.as_ref().and_then(|r| r.error.as_ref()))
                .flatten(),
            |d, err| d.child(ui.field_error(err.clone())),
        )
        .when_some(
            (eval_mode == EvalMode::Live)
                .then_some(s.eval_live_run.as_ref().and_then(|r| r.report.as_ref()))
                .flatten(),
            |d, (rep_a, rep_b)| {
                d.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(render_live_eval_card("A", rep_a))
                        .child(render_live_eval_card("B", rep_b)),
                )
            },
        );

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

fn eval_run_disabled_hint(
    has_eval_a: bool,
    has_eval_b: bool,
    enabled_cases_count: usize,
) -> Option<&'static str> {
    if !has_eval_a || !has_eval_b {
        Some("rules.eval_disabled_missing_structures")
    } else if enabled_cases_count == 0 {
        Some("rules.eval_disabled_no_cases")
    } else {
        None
    }
}

fn eval_live_run_disabled_hint(
    has_eval_a: bool,
    has_eval_b: bool,
    has_profile: bool,
    enabled_cases_count: usize,
) -> Option<&'static str> {
    if !has_eval_a || !has_eval_b {
        Some("rules.eval_disabled_missing_structures")
    } else if !has_profile {
        Some("rules.eval_disabled_no_profile")
    } else if enabled_cases_count == 0 {
        Some("rules.eval_disabled_no_cases")
    } else {
        None
    }
}

pub(crate) fn assertion_kind_key(kind: AssertionKind) -> &'static str {
    match kind {
        AssertionKind::Contains => "rules.eval_assert_contains",
        AssertionKind::ForbiddenRegex => "rules.eval_assert_regex",
        AssertionKind::ValidJson => "rules.eval_assert_json",
        AssertionKind::RequiredSection => "rules.eval_assert_section",
        AssertionKind::MaxChars => "rules.eval_assert_max_chars",
        AssertionKind::MaxLatencyMs => "rules.eval_assert_latency",
    }
}

fn eval_failure_reasons(l: crate::i18n::L, case: &CaseCheckResult) -> Vec<String> {
    let mut reasons = Vec::new();
    if !case.missing_terms.is_empty() {
        let items = case.missing_terms.join(", ");
        reasons.push(l.f("rules.eval_reason_missing_terms", &[("items", &items)]));
    }
    if !case.matched_forbidden.is_empty() {
        let items = case.matched_forbidden.join(", ");
        reasons.push(l.f("rules.eval_reason_forbidden", &[("items", &items)]));
    }
    if !case.invalid_patterns.is_empty() {
        let items = case.invalid_patterns.join(", ");
        reasons.push(l.f("rules.eval_reason_invalid_regex", &[("items", &items)]));
    }
    if let Some(cmd) = &case.lead_command_mismatch {
        reasons.push(l.f("rules.eval_reason_command", &[("cmd", cmd)]));
    }
    if !case.missing_rules.is_empty() {
        let items = case.missing_rules.join(", ");
        reasons.push(l.f("rules.eval_reason_rules", &[("items", &items)]));
    }
    if case.missing_custom_instructions {
        reasons.push(l.t("rules.eval_reason_custom").to_string());
    }
    if case.missing_agent_hint {
        reasons.push(l.t("rules.eval_reason_agent").to_string());
    }
    if !case.keeps_language {
        reasons.push(l.t("rules.eval_reason_language").to_string());
    }
    if !case.keeps_sections {
        reasons.push(l.t("rules.eval_reason_sections").to_string());
    }
    if !case.within_budget
        && let Some(max) = case.max_chars
    {
        reasons.push(l.f(
            "rules.eval_reason_budget",
            &[
                ("count", &case.prompt_chars.to_string()),
                ("max", &max.to_string()),
            ],
        ));
    }
    reasons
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
    let content = div()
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
        });
    crate::widgets::reveal_scroll(
        div().id("rules-scroll").flex_1().min_h_0(),
        &this.rules_scroll,
        content,
    )
    .into_any_element()
}

pub(crate) fn format_forbidden_regex_lines(patterns: &[String]) -> String {
    patterns.join("\n")
}

pub(crate) fn parse_forbidden_regex_lines(raw: &str) -> Vec<String> {
    raw.lines()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect()
}

pub(crate) fn validate_forbidden_regex_list(patterns: &[String]) -> Result<(), (String, String)> {
    for pat in patterns {
        if let Err(err) = validate_forbidden_pattern(pat) {
            return Err((pat.clone(), err));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        eval_run_disabled_hint, format_forbidden_regex_lines, parse_forbidden_regex_lines,
        validate_forbidden_regex_list,
    };
    use promptlens_core::eval_structure::{EvalCase, OutputAssertions, evaluate_output_assertions};

    fn sample_case(id: &str, enabled: bool) -> EvalCase {
        EvalCase {
            id: id.to_string(),
            name: id.to_string(),
            request: "Refactor parser".to_string(),
            must_keep: Vec::new(),
            forbidden_patterns: Vec::new(),
            expected_lead_command: None,
            language: "auto".to_string(),
            max_chars: None,
            enabled,
            output_assertions: Default::default(),
        }
    }

    #[test]
    fn eval_run_disabled_hint_covers_missing_structures_cases_and_runnable_state() {
        // Missing structure A, B, or both takes precedence even when enabled cases exist.
        assert_eq!(
            eval_run_disabled_hint(false, true, 1),
            Some("rules.eval_disabled_missing_structures")
        );
        assert_eq!(
            eval_run_disabled_hint(true, false, 1),
            Some("rules.eval_disabled_missing_structures")
        );
        assert_eq!(
            eval_run_disabled_hint(false, false, 0),
            Some("rules.eval_disabled_missing_structures")
        );

        // Empty cases list -> zero enabled cases hint.
        let empty_cases: Vec<EvalCase> = Vec::new();
        let enabled_empty = empty_cases.iter().filter(|c| c.enabled).count();
        assert_eq!(
            eval_run_disabled_hint(true, true, enabled_empty),
            Some("rules.eval_disabled_no_cases")
        );

        // All-disabled cases list -> zero enabled cases hint.
        let all_disabled = [sample_case("c1", false), sample_case("c2", false)];
        let enabled_disabled = all_disabled.iter().filter(|c| c.enabled).count();
        assert_eq!(
            eval_run_disabled_hint(true, true, enabled_disabled),
            Some("rules.eval_disabled_no_cases")
        );

        // Both structures present and at least one enabled case -> runnable (no hint).
        let mixed = [sample_case("c1", false), sample_case("c2", true)];
        let enabled_mixed = mixed.iter().filter(|c| c.enabled).count();
        assert_eq!(eval_run_disabled_hint(true, true, enabled_mixed), None);
    }

    #[test]
    fn forbidden_regex_round_trip_preserves_quantifiers_commas_and_handles_crlf() {
        let original = vec![
            r"\d{2,4}".to_string(),
            r"(?m)^#{1,4}".to_string(),
            r"foo,bar".to_string(),
        ];
        let joined = format_forbidden_regex_lines(&original);
        assert_eq!(joined, "\\d{2,4}\n(?m)^#{1,4}\nfoo,bar");
        let parsed = parse_forbidden_regex_lines(&joined);
        assert_eq!(parsed, original);
        assert!(validate_forbidden_regex_list(&parsed).is_ok());

        // Windows CRLF, blank lines, and surrounding whitespace are handled cleanly.
        let crlf_input = "  \\d{2,4}  \r\n\r\n   \r\n(?m)^#{1,4}\r\nfoo,bar\r\n";
        let crlf_parsed = parse_forbidden_regex_lines(crlf_input);
        assert_eq!(crlf_parsed, original);

        // Output assertions evaluate the parsed regexes without syntax errors.
        let assertions = OutputAssertions {
            forbidden_regex: crlf_parsed,
            ..Default::default()
        };
        let report = evaluate_output_assertions("plain output without matches", 10, &assertions);
        assert!(report.passed());
    }

    #[test]
    fn forbidden_regex_validation_rejects_invalid_pattern() {
        let parsed = parse_forbidden_regex_lines("\\d{2,4}\n[unclosed\nfoo,bar");
        let err = validate_forbidden_regex_list(&parsed).expect_err("invalid regex must fail");
        assert_eq!(err.0, "[unclosed");
        assert!(!err.1.is_empty());
    }
}
