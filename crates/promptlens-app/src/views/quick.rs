//! Aba **Quick Prompts** (P5.3) e a barra de **Slots Fixos 1–8** do Modo Flutuante.
//!
//! Disparar um snippet é local e instantâneo: expande `{{branch}}`/`{{workspace}}`/`{{clipboard}}`
//! (sem rede, sem LLM) e entrega no composer (`Insert`) ou direto no paste-back (`Send`).
//! `Shift+Clique` (ou o toggle Append) anexa ao rascunho em vez de substituí-lo; snippets de alto
//! impacto (`confirm_2_clicks`) pedem dois cliques, reutilizando a trava de D13.

use crate::app::{
    FolderEdit, FolderEditSnapshot, PromptLens, QuickEdit, QuickEditSnapshot, framed_input,
    framed_input_state,
};
use crate::i18n::{L, tx};
use crate::state::{AppState, Mode, Phase, QuickExportFormat, Tab, UndoEntry, ago};
use crate::theme::{Palette, RADIUS_MD, RADIUS_SM, SIDEBAR_WIDTH, TEXT_MICRO, TEXT_SMALL};
use crate::views::improve::comparison;
use crate::views::shared::{editor_action_buttons, quick_preview_line};
use crate::widgets::{KeyboardControl, Ui, next_tab_index, trap_modal_tab};
use gpui::{
    AnyElement, Context, FocusHandle, Focusable, FontWeight, HighlightStyle, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Pixels, Point, Rgba, SharedString, Size, Styled,
    StyledText, Subscription, Window, div, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState, Textarea, TextareaState};
use promptlens_core::quick::{
    AppFilter, DeliveryMode, QuickFolder, QuickImportWarningKind, QuickPrompt, QuickRun,
    QuickScopeFilter, RegexTriggerError, SLOT_COUNT, TriggerMode, app_filters_conflict,
    append_to_draft, effective_app_filter_for_prompt, extract_regex_capture_names,
    has_missing_starters, inline_prompt_snippets, lookup_snippet_in_prompts, replace_trigger_token,
    run_quick_with_library, sanitize_trigger, validate_regex_trigger, visible_folders,
    visible_prompts,
};
use promptlens_core::variables::{
    Variables, cursor_rewind_steps, expand, extract_cursor, mentions_clipboard_with_snippets,
};
use promptlens_platform::traits::{format_paste_override_apps, parse_paste_override_apps};
use std::collections::HashSet;
use std::ops::Range;

#[path = "quick_form.rs"]
mod quick_form;
use quick_form::{
    FormDelivery, FormField, FormValues, build_preview, form_delivery, form_fields, form_labels,
    resolve_form, select_context_hint,
};

const ICONS: [&str; 6] = ["✦", "★", "✎", "☰", "⚙", "❯"];
/// `""` = acento do tema.
const COLORS: [(&str, &str); 4] = [
    ("", "ui.quick_color_accent"),
    ("success", "ui.quick_color_ok"),
    ("warning", "ui.quick_color_warn"),
    ("muted", "ui.quick_color_muted"),
];

fn tone(p: &Palette, name: &str) -> Rgba {
    match name {
        "success" => p.success(),
        "warning" => p.warning(),
        "muted" => p.text2(),
        _ => p.primary(),
    }
}

/// Para onde vai o texto de um Quick Prompt expandido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// Paste-back direto (modo `Send` sem Append).
    Paste(String),
    /// Novo conteúdo do composer.
    Composer(String),
}

/// Decide a entrega. Append **nunca** apaga o rascunho: anexa o snippet ao fim dele (e vale
/// também para snippets `Send`, que então são só anexados em vez de enviados).
pub fn plan_delivery(draft: &str, run: QuickRun, append: bool) -> Delivery {
    match (run.mode, append) {
        (DeliveryMode::Send, false) => Delivery::Paste(run.text),
        (_, true) => Delivery::Composer(append_to_draft(draft, &run.text)),
        (_, false) => Delivery::Composer(run.text),
    }
}

fn prepare_direct_paste(text: &str) -> (String, usize) {
    let (clean, offset) = extract_cursor(text);
    let cursor_rewind = cursor_rewind_steps(&clean, offset);
    (clean, cursor_rewind)
}

// ------------------------------------------------------------------------------------------
// Ações (disparo, Append, trava de 2 cliques) e editores
// ------------------------------------------------------------------------------------------

const PLACEHOLDER_CHIPS: [&str; 11] = [
    "{{branch}}",
    "{{workspace}}",
    "{{clipboard}}",
    "{{date}}",
    "{{time}}",
    "{{datetime}}",
    "{{selection}}",
    "{{cursor}}",
    "{{input:name=default}}",
    "{{textarea:code}}",
    "{{select:label=A,B,C}}",
];

/// Campo do formulário, na ordem em que aparece no snippet.
pub enum PendingField {
    Input {
        name: String,
        input: gpui::Entity<InputState>,
        optional: bool,
        has_default: bool,
    },
    Textarea {
        name: String,
        input: gpui::Entity<TextareaState>,
        optional: bool,
        has_default: bool,
    },
    Select {
        key: String,
        label: String,
        options: Vec<String>,
    },
}

enum FormFocusTarget {
    Input(gpui::Entity<InputState>),
    Textarea(gpui::Entity<TextareaState>),
}

impl FormFocusTarget {
    fn focus(&self, window: &mut Window, cx: &mut Context<PromptLens>) {
        match self {
            FormFocusTarget::Input(input) => input.update(cx, |i, cx| i.focus(window, cx)),
            FormFocusTarget::Textarea(input) => input.update(cx, |i, cx| i.focus(window, cx)),
        }
    }
}

pub struct PendingForm {
    id: String,
    title: String,
    template: String,
    preview_vars: Variables,
    delivery_mode: DeliveryMode,
    append: bool,
    external_confirm: bool,
    trigger_replace: Option<Range<usize>>,
    fields: Vec<PendingField>,
    values: FormValues,
    missing_inputs: std::collections::BTreeSet<String>,
    _subs: Vec<Subscription>,
}

fn select_group_label(
    lang: crate::i18n::Lang,
    template: &str,
    key: &str,
    custom_label: Option<String>,
    select_total: usize,
    select_seen: usize,
) -> String {
    if let Some(label) = custom_label {
        return label;
    }
    if select_total > 1 {
        let base = L(lang).f("ui.quick_choice_group", &[("n", &select_seen.to_string())]);
        match select_context_hint(template, key) {
            Some(hint) => format!("{base} · {hint}"),
            None => base,
        }
    } else {
        form_labels(lang).select_hint.to_string()
    }
}

fn form_field_header(
    ui: &Ui,
    name: &str,
    optional: bool,
    has_default: bool,
    labels: quick_form::FormLabels,
) -> AnyElement {
    let label_text = if optional {
        format!("{name} ({})", labels.optional_badge)
    } else {
        name.to_string()
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .child(ui.label(label_text))
        .when(has_default, |d| {
            d.child(ui.micro(labels.default_badge).text_color(ui.p.muted()))
        })
        .into_any_element()
}

pub fn form_overlay(
    this: &PromptLens,
    ui: &Ui,
    viewport: Size<Pixels>,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let form = this.quick_form.as_ref()?;
    let labels = form_labels(ui.l.lang());
    let modal_focus = this.focus.get_non_tab("form-overlay", cx);
    let mut single_line_handles: Vec<(usize, FocusHandle)> = Vec::new();
    let mut tab_order: Vec<FocusHandle> = Vec::new();
    // Por grupo de opções: chave, valores e o foco de cada botão (setas navegam dentro do grupo).
    let mut groups: Vec<(String, Vec<String>, Vec<FocusHandle>)> = Vec::new();

    let delivery = form_delivery(form.delivery_mode, form.append);
    let is_direct_send = delivery == FormDelivery::SendDirectly;

    let has_multiline = form
        .fields
        .iter()
        .any(|f| matches!(f, PendingField::Textarea { .. }));

    let mut preview_values = form.values.clone();
    for field in &form.fields {
        match field {
            PendingField::Input {
                name,
                input,
                optional,
                ..
            } => {
                let value = input.read(cx).value().to_string();
                if !value.trim().is_empty() {
                    preview_values.insert(name.clone(), value);
                } else if *optional {
                    preview_values.insert(name.clone(), String::new());
                }
            }
            PendingField::Textarea {
                name,
                input,
                optional,
                ..
            } => {
                let value = input.read(cx).value().to_string();
                if !value.trim().is_empty() {
                    preview_values.insert(name.clone(), value);
                } else if *optional {
                    preview_values.insert(name.clone(), String::new());
                }
            }
            PendingField::Select { .. } => {}
        }
    }
    let preview_source = expand(&form.template, &form.preview_vars);
    let preview = build_preview(&preview_source, &preview_values);
    let (missing_fg, missing_bg) = if form.missing_inputs.is_empty() {
        (ui.p.warning(), ui.p.warning_tint())
    } else {
        (ui.p.danger(), ui.p.danger_tint())
    };
    let mut highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = preview
        .missing_ranges
        .iter()
        .cloned()
        .map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(missing_fg.into()),
                    background_color: Some(missing_bg.into()),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                },
            )
        })
        .chain(preview.runtime_ranges.iter().cloned().map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(ui.p.primary().into()),
                    background_color: Some(ui.p.primary_tint().into()),
                    ..Default::default()
                },
            )
        }))
        .collect();
    highlights.sort_by_key(|(range, _)| range.start);

    let preview_block = div()
        .mt(px(4.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(ui.micro(labels.preview_title).text_color(ui.p.muted()))
                .when(!preview.missing_ranges.is_empty(), |d| {
                    d.child(
                        ui.micro(labels.missing_required_hint)
                            .text_color(missing_fg),
                    )
                }),
        )
        .child(
            div()
                .id("quick-form-preview")
                .max_h(px(140.))
                .overflow_y_scroll()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(ui.p.border())
                .bg(ui.p.surface())
                .p(px(8.))
                .text_size(px(TEXT_SMALL))
                .line_height(px(18.))
                .text_color(ui.p.text())
                .child(StyledText::new(preview.text).with_highlights(highlights)),
        );

    let mut body = div().p(px(14.)).flex().flex_col().gap(px(8.));
    for (i, field) in form.fields.iter().enumerate() {
        match field {
            PendingField::Input {
                name,
                input,
                optional,
                has_default,
            } => {
                let handle = input.read(cx).focus_handle(cx);
                single_line_handles.push((i, handle.clone()));
                tab_order.push(handle);
                let invalid = form.missing_inputs.contains(name);
                body = body
                    .child(form_field_header(ui, name, *optional, *has_default, labels))
                    .child(framed_input_state(ui, name.clone(), input, invalid))
                    .when(invalid, |d| {
                        d.child(ui.field_error(ui.l.t("ui.err_field_required")))
                    });
            }
            PendingField::Textarea {
                name,
                input,
                optional,
                has_default,
            } => {
                let handle = input.read(cx).focus_handle(cx);
                tab_order.push(handle);
                let invalid = form.missing_inputs.contains(name);
                body = body
                    .child(form_field_header(ui, name, *optional, *has_default, labels))
                    .child(
                        ui.field_frame_state(invalid).child(
                            Textarea::new(input)
                                .aria_label(name.clone())
                                .appearance(false)
                                .bordered(false),
                        ),
                    )
                    .child(ui.micro(labels.multiline_hint).text_color(ui.p.muted()))
                    .when(invalid, |d| {
                        d.child(ui.field_error(ui.l.t("ui.err_field_required")))
                    });
            }
            PendingField::Select {
                key,
                label,
                options,
            } => {
                let mut handles = Vec::with_capacity(options.len());
                let choice_buttons: Vec<_> = options
                    .iter()
                    .enumerate()
                    .map(|(j, value)| {
                        let selected = form.values.get(key) == Some(value);
                        let (key, value) = (key.clone(), value.clone());
                        let focus = this.focus.get(format!("choice:{i}:{j}"), cx);
                        tab_order.push(focus.clone());
                        handles.push(focus.clone());
                        ui.btn_ghost(
                            (gpui::ElementId::from(("choice", i)), j.to_string()),
                            value.clone(),
                            focus,
                        )
                        .border_1()
                        .border_color(if selected {
                            ui.p.primary()
                        } else {
                            ui.p.border()
                        })
                        .when(selected, |d| {
                            d.bg(ui.p.primary_tint()).text_color(ui.p.primary())
                        })
                        .on_activate(cx, move |this, _w, cx| {
                            if let Some(form) = &mut this.quick_form {
                                form.values.insert(key.clone(), value.clone());
                            }
                            cx.notify();
                        })
                    })
                    .collect();
                groups.push((key.clone(), options.clone(), handles));
                body = body.child(ui.label(label.clone())).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(choice_buttons),
                );
            }
        }
    }
    let header = if form.title.trim().is_empty() {
        labels.title.to_string()
    } else {
        form.title.clone()
    };

    let cancel_focus = this.focus.get("form-cancel", cx);
    let insert_focus = is_direct_send.then(|| this.focus.get("form-insert-composer", cx));
    let go_focus = this.focus.get("form-go", cx);
    tab_order.push(cancel_focus.clone());
    if let Some(focus) = &insert_focus {
        tab_order.push(focus.clone());
    }
    tab_order.push(go_focus.clone());

    Some(
        div()
            .id("form-overlay-backdrop")
            .track_focus(&modal_focus)
            .absolute()
            .inset_0()
            .occlude()
            .bg(ui.p.overlay())
            .flex()
            .justify_center()
            .items_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| this.close_quick_form(w, cx)),
            )
            .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let m = &ev.keystroke.modifiers;
                if ev.keystroke.key == "tab" && !m.control && !m.alt && !m.platform {
                    cx.stop_propagation();
                    trap_modal_tab(&tab_order, m.shift, window, cx);
                } else if ev.keystroke.key == "enter"
                    && (m.control || m.platform)
                    && !m.alt
                    && !m.shift
                {
                    cx.stop_propagation();
                    this.submit_quick_form(window, cx);
                } else if ev.keystroke.key == "enter"
                    && !m.control
                    && !m.alt
                    && !m.platform
                    && !m.shift
                    && let Some(&(field_idx, _)) = single_line_handles
                        .iter()
                        .find(|(_, h)| h.is_focused(window))
                {
                    cx.stop_propagation();
                    this.enter_quick_form(field_idx, window, cx);
                } else if matches!(ev.keystroke.key.as_str(), "left" | "right" | "up" | "down")
                    && !m.control
                    && !m.alt
                    && !m.platform
                {
                    let focused = groups.iter().find_map(|(key, options, handles)| {
                        let at = handles.iter().position(|h| h.is_focused(window))?;
                        Some((key, options, handles, at))
                    });
                    let Some((key, options, handles, at)) = focused else {
                        return;
                    };
                    let back = matches!(ev.keystroke.key.as_str(), "left" | "up");
                    let Some(next) = next_tab_index(Some(at), handles.len(), back) else {
                        return;
                    };
                    cx.stop_propagation();
                    if let Some(form) = &mut this.quick_form {
                        form.values.insert(key.clone(), options[next].clone());
                    }
                    handles[next].focus(window, cx);
                    cx.notify();
                }
            }))
            .child(
                ui.modal_shell(
                    "quick-fields",
                    viewport,
                    (
                        if has_multiline {
                            480.0
                        } else if is_direct_send {
                            460.0
                        } else {
                            420.0
                        },
                        560.0,
                    ),
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .px(px(14.))
                        .py(px(12.))
                        .border_b_1()
                        .border_color(ui.p.border())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .child(ui.title_md(header).truncate())
                                .when(is_direct_send, |d| {
                                    d.child(div().flex_none().child(badge(
                                        ui,
                                        ui.l.t("ui.quick_badge_send"),
                                        ui.p.warning(),
                                        ui.p.warning_tint(),
                                    )))
                                }),
                        )
                        .when(!form.title.trim().is_empty(), |d| {
                            d.child(ui.micro(labels.title).text_color(ui.p.muted()))
                        }),
                    body.child(preview_block),
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_end()
                        .gap(px(8.))
                        .px(px(14.))
                        .py(px(10.))
                        .border_t_1()
                        .border_color(ui.p.border())
                        .child(
                            ui.btn_secondary("form-cancel", labels.cancel, cancel_focus)
                                .on_activate(cx, |this, w, cx| this.close_quick_form(w, cx)),
                        )
                        .when_some(insert_focus, |d, focus| {
                            d.child(
                                ui.btn_secondary(
                                    "form-insert-composer",
                                    labels.insert_action,
                                    focus,
                                )
                                .on_activate(cx, |this, w, cx| {
                                    this.submit_quick_form_to_composer(w, cx)
                                }),
                            )
                        })
                        .child(
                            ui.btn_primary(
                                "form-go",
                                labels.primary_action(delivery),
                                None,
                                go_focus,
                            )
                            .on_activate(cx, |this, w, cx| this.submit_quick_form(w, cx)),
                        ),
                ),
            )
            .into_any_element(),
    )
}

pub(crate) struct QuickEditInit {
    pub title: String,
    pub trigger: String,
    pub text: String,
    pub include_apps: String,
    pub exclude_apps: String,
    pub edit: QuickEdit,
}

pub(crate) fn build_quick_edit_state(
    prompt: Option<&QuickPrompt>,
    folder_id: Option<String>,
    prefill_body: Option<String>,
) -> QuickEditInit {
    match prompt {
        Some(p) => {
            let project_only = !p.scope.is_global();
            let send = p.delivery_mode == DeliveryMode::Send;
            let trigger = p.trigger.clone().unwrap_or_default();
            let include_apps = format_paste_override_apps(&p.app_filter.include_apps);
            let exclude_apps = format_paste_override_apps(&p.app_filter.exclude_apps);
            let initial = QuickEditSnapshot {
                title: p.title.clone(),
                trigger: trigger.clone(),
                trigger_mode: p.trigger_mode,
                text: p.text.clone(),
                include_apps: include_apps.clone(),
                exclude_apps: exclude_apps.clone(),
                folder_id: p.folder_id.clone(),
                slot: p.pin_slot,
                icon: p.icon.clone(),
                color: p.color.clone(),
                project_only,
                confirm_2_clicks: p.confirm_2_clicks,
                send,
            };
            QuickEditInit {
                title: p.title.clone(),
                trigger,
                text: p.text.clone(),
                include_apps,
                exclude_apps,
                edit: QuickEdit {
                    id: Some(p.id.clone()),
                    folder_id: p.folder_id.clone(),
                    slot: p.pin_slot,
                    trigger_mode: p.trigger_mode,
                    icon: p.icon.clone(),
                    color: p.color.clone(),
                    project_only,
                    confirm_2_clicks: p.confirm_2_clicks,
                    send,
                    error: None,
                    trigger_error: None,
                    history_open: false,
                    selected_revision: None,
                    initial,
                },
            }
        }
        None => {
            let text = prefill_body.unwrap_or_default();
            let initial = QuickEditSnapshot {
                title: String::new(),
                trigger: String::new(),
                trigger_mode: TriggerMode::Literal,
                text: text.clone(),
                include_apps: String::new(),
                exclude_apps: String::new(),
                folder_id: folder_id.clone(),
                slot: None,
                icon: String::new(),
                color: String::new(),
                project_only: false,
                confirm_2_clicks: false,
                send: false,
            };
            QuickEditInit {
                title: String::new(),
                trigger: String::new(),
                text,
                include_apps: String::new(),
                exclude_apps: String::new(),
                edit: QuickEdit {
                    id: None,
                    folder_id,
                    slot: None,
                    trigger_mode: TriggerMode::Literal,
                    icon: String::new(),
                    color: String::new(),
                    project_only: false,
                    confirm_2_clicks: false,
                    send: false,
                    error: None,
                    trigger_error: None,
                    history_open: false,
                    selected_revision: None,
                    initial,
                },
            }
        }
    }
}

impl PromptLens {
    pub fn close_quick_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_form = None;
        self.refocus(window, cx);
        self.reconcile_mini_collapse(window, cx);
        cx.notify();
    }

    /// `Enter` num campo de texto simples: vai ao próximo campo obrigatório vazio ou envia o formulário.
    fn enter_quick_form(&mut self, current: usize, window: &mut Window, cx: &mut Context<Self>) {
        let next_empty = self.quick_form.as_ref().and_then(|form| {
            form.fields
                .iter()
                .skip(current + 1)
                .find_map(|field| match field {
                    PendingField::Input {
                        input,
                        optional: false,
                        ..
                    } if input.read(cx).value().trim().is_empty() => {
                        Some(FormFocusTarget::Input(input.clone()))
                    }
                    PendingField::Textarea {
                        input,
                        optional: false,
                        ..
                    } if input.read(cx).value().trim().is_empty() => {
                        Some(FormFocusTarget::Textarea(input.clone()))
                    }
                    _ => None,
                })
        });
        match next_empty {
            Some(target) => target.focus(window, cx),
            None => self.submit_quick_form(window, cx),
        }
    }

    pub fn submit_quick_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_quick_form_with_mode(false, window, cx);
    }

    fn submit_quick_form_to_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_quick_form_with_mode(true, window, cx);
    }

    fn submit_quick_form_with_mode(
        &mut self,
        force_composer: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &mut self.quick_form else {
            return;
        };
        form.missing_inputs.clear();
        let mut first_empty: Option<FormFocusTarget> = None;
        for field in &form.fields {
            match field {
                PendingField::Input {
                    name: key,
                    input,
                    optional,
                    ..
                } => {
                    let value = input.read(cx).value().to_string();
                    if !*optional && value.trim().is_empty() {
                        form.missing_inputs.insert(key.clone());
                        if first_empty.is_none() {
                            first_empty = Some(FormFocusTarget::Input(input.clone()));
                        }
                    } else {
                        form.values.insert(key.clone(), value);
                    }
                }
                PendingField::Textarea {
                    name: key,
                    input,
                    optional,
                    ..
                } => {
                    let value = input.read(cx).value().to_string();
                    if !*optional && value.trim().is_empty() {
                        form.missing_inputs.insert(key.clone());
                        if first_empty.is_none() {
                            first_empty = Some(FormFocusTarget::Textarea(input.clone()));
                        }
                    } else {
                        form.values.insert(key.clone(), value);
                    }
                }
                PendingField::Select { .. } => {}
            }
        }
        if let Some(target) = first_empty {
            target.focus(window, cx);
            cx.notify();
            return;
        }
        let Some((id, append, values, trigger_replace, external_confirm)) =
            self.quick_form.as_ref().map(|form| {
                (
                    form.id.clone(),
                    form.append,
                    form.values.clone(),
                    form.trigger_replace.clone(),
                    form.external_confirm,
                )
            })
        else {
            return;
        };
        if self.run_quick_with_form_delivery(
            &id,
            append,
            &values,
            force_composer,
            external_confirm,
            trigger_replace,
            window,
            cx,
        ) {
            self.quick_form = None;
            self.reconcile_mini_collapse(window, cx);
            cx.notify();
        }
    }
    /// Dispara um Quick Prompt. `append` (Shift+Clique) ou o toggle Append anexam ao rascunho.
    pub fn run_quick(
        &mut self,
        id: &str,
        append: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quick_form.is_some() {
            return;
        }
        self.run_quick_with_form(id, append, &FormValues::new(), window, cx);
    }

    /// Abre o overlay de formulário ou confirmação para um gatilho detectado fora do app.
    /// Ao confirmar, o texto expandido é colado de volta na janela externa (`self.previous`).
    pub fn open_external_trigger(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.st.read(cx).loaded {
            self.pending_external_trigger = Some(id.to_owned());
            return;
        }
        let (prompt, inlined_template) = {
            let s = self.st.read(cx);
            let Some(prompt) = s.find_quick(id) else {
                return;
            };
            let inlined = inline_prompt_snippets(&prompt, &s.quick_lib.prompts);
            (prompt, inlined)
        };
        let fields = form_fields(&inlined_template);
        if fields.is_empty() && !prompt.confirm_2_clicks {
            let _ = self.run_quick_with_form_delivery(
                id,
                false,
                &FormValues::new(),
                false,
                true,
                None,
                window,
                cx,
            );
            return;
        }
        self.open_quick_form_overlay(
            id,
            &prompt,
            inlined_template,
            fields,
            false,
            true,
            None,
            window,
            cx,
        );
    }

    /// Dispara um Quick Prompt a partir do autocomplete inline de gatilhos no composer,
    /// substituindo apenas `replace_range` e mantendo o restante do rascunho intacto.
    pub fn run_quick_inline_trigger(
        &mut self,
        id: &str,
        replace_range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quick_form.is_some() {
            return;
        }
        self.run_quick_with_form_delivery(
            id,
            false,
            &FormValues::new(),
            false,
            false,
            Some(replace_range),
            window,
            cx,
        );
    }

    /// Continuação do fluxo de formulário: chamar apenas após o usuário confirmar os campos.
    /// Cancelar o formulário não chama este método e, portanto, não toca no rascunho.
    pub fn run_quick_with_form(
        &mut self,
        id: &str,
        append: bool,
        values: &FormValues,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ =
            self.run_quick_with_form_delivery(id, append, values, false, false, None, window, cx);
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared quick form overlay builder for in-app forms and external trigger confirmations"
    )]
    fn open_quick_form_overlay(
        &mut self,
        id: &str,
        prompt: &QuickPrompt,
        inlined_template: String,
        fields: Vec<FormField>,
        append: bool,
        external_confirm: bool,
        trigger_replace: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (lang, effective_append, preview_vars) = {
            let s = self.st.read(cx);
            (
                s.lang,
                !external_confirm && (append || s.append_mode),
                s.quick_preview_vars(),
            )
        };
        let labels = form_labels(lang);
        let select_total = fields
            .iter()
            .filter_map(|f| match f {
                FormField::Select { key, .. } => Some(key),
                FormField::Input { .. } => None,
            })
            .collect::<std::collections::HashSet<_>>()
            .len();
        let mut select_seen = 0usize;
        let mut form = PendingForm {
            id: id.to_owned(),
            title: prompt.title.clone(),
            template: inlined_template,
            preview_vars,
            delivery_mode: if external_confirm {
                DeliveryMode::Send
            } else {
                prompt.delivery_mode
            },
            append: effective_append,
            external_confirm,
            trigger_replace,
            fields: vec![],
            values: FormValues::new(),
            missing_inputs: std::collections::BTreeSet::new(),
            _subs: vec![],
        };
        for field in fields {
            match field {
                FormField::Input {
                    name,
                    default,
                    optional,
                    multiline,
                } if !form.fields.iter().any(|f| {
                    matches!(
                        f,
                        PendingField::Input { name: n, .. }
                            | PendingField::Textarea { name: n, .. }
                            if n == &name
                    )
                }) =>
                {
                    let has_default = default.is_some();
                    let field_name = name.clone();
                    if multiline {
                        let input = cx.new(|cx| {
                            let state = TextareaState::new(window, cx)
                                .auto_grow(4, 8)
                                .placeholder(labels.input_hint);
                            match default {
                                Some(val) => state.default_value(val),
                                None => state,
                            }
                        });
                        form._subs.push(cx.subscribe_in(
                            &input,
                            window,
                            move |this, _, event: &InputEvent, _window, cx| {
                                if matches!(event, InputEvent::Change) {
                                    if let Some(form) = &mut this.quick_form {
                                        form.missing_inputs.remove(&field_name);
                                    }
                                    cx.notify();
                                }
                            },
                        ));
                        form.fields.push(PendingField::Textarea {
                            name,
                            input,
                            optional,
                            has_default,
                        });
                    } else {
                        let input = cx.new(|cx| {
                            let state = InputState::new(window, cx).placeholder(labels.input_hint);
                            match default {
                                Some(val) => state.default_value(val),
                                None => state,
                            }
                        });
                        form._subs.push(cx.subscribe_in(
                            &input,
                            window,
                            move |this, _, event: &InputEvent, _window, cx| {
                                if matches!(event, InputEvent::Change) {
                                    if let Some(form) = &mut this.quick_form {
                                        form.missing_inputs.remove(&field_name);
                                    }
                                    cx.notify();
                                }
                            },
                        ));
                        form.fields.push(PendingField::Input {
                            name,
                            input,
                            optional,
                            has_default,
                        });
                    }
                }
                FormField::Select {
                    key,
                    label: custom_label,
                    options,
                } if !form.values.contains_key(&key) => {
                    select_seen += 1;
                    let label = select_group_label(
                        lang,
                        &form.template,
                        &key,
                        custom_label,
                        select_total,
                        select_seen,
                    );
                    form.values.insert(key.clone(), options[0].clone());
                    form.fields.push(PendingField::Select {
                        key,
                        label,
                        options,
                    });
                }
                _ => {}
            }
        }
        self.pop = None;
        self.clear_inline_triggers();
        match form.fields.first() {
            Some(PendingField::Input { input, .. }) => {
                input.update(cx, |input, cx| input.focus(window, cx));
            }
            Some(PendingField::Textarea { input, .. }) => {
                input.update(cx, |input, cx| input.focus(window, cx));
            }
            Some(PendingField::Select { .. }) => {
                self.focus.get("choice:0:0", cx).focus(window, cx);
            }
            None => self.focus.get("form-go", cx).focus(window, cx),
        }
        self.quick_form = Some(form);
        cx.notify();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared quick prompt execution entry point for direct, form, external, and inline trigger delivery"
    )]
    fn run_quick_with_form_delivery(
        &mut self,
        id: &str,
        append: bool,
        values: &FormValues,
        force_composer: bool,
        external_confirm: bool,
        trigger_replace: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (prompt, inlined_template) = {
            let s = self.st.read(cx);
            let Some(prompt) = s.find_quick(id) else {
                return true;
            };
            let inlined = inline_prompt_snippets(&prompt, &s.quick_lib.prompts);
            (prompt, inlined)
        };
        // Trava de 2 cliques (D13): o 1º arma em vermelho, o 2º dispara.
        if !external_confirm
            && values.is_empty()
            && prompt.confirm_2_clicks
            && !self.confirm_click(&format!("quick:{id}"), cx)
        {
            let msg = self.st.read(cx).l().t("ui.quick_confirm_hint").to_string();
            self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            return false;
        }
        if !external_confirm && values.is_empty() {
            let fields = form_fields(&inlined_template);
            if !fields.is_empty() {
                self.open_quick_form_overlay(
                    id,
                    &prompt,
                    inlined_template,
                    fields,
                    append,
                    false,
                    trigger_replace,
                    window,
                    cx,
                );
                return false;
            }
        }
        let active_draft = self.composer_text(cx);
        let is_inline_replace = trigger_replace.is_some();
        let (mut vars, append_mode, quick_lib, mentions_clip) = {
            let s = self.st.read(cx);
            let lookup = |target: &str| lookup_snippet_in_prompts(&s.quick_lib.prompts, target);
            let mentions_clip = mentions_clipboard_with_snippets(&prompt.text, &lookup);
            (
                s.quick_vars(&prompt.text, cx),
                s.append_mode,
                s.quick_lib.clone(),
                mentions_clip,
            )
        };
        let append = if force_composer || external_confirm {
            false
        } else {
            append || append_mode
        };
        let effective_mode = if force_composer {
            DeliveryMode::Insert
        } else if external_confirm {
            DeliveryMode::Send
        } else {
            prompt.delivery_mode
        };
        if effective_mode == DeliveryMode::Insert && !append && !is_inline_replace && mentions_clip
        {
            if !active_draft.trim().is_empty() {
                vars.clipboard = Some(active_draft.clone());
            } else if vars
                .clipboard
                .as_deref()
                .is_none_or(|c| c.trim().is_empty())
            {
                vars.clipboard = Some("{{cursor}}".into());
            }
        }
        let mut run = run_quick_with_library(&prompt, &quick_lib, &vars);
        run.mode = effective_mode;
        // Text entered into a field must never trigger a second clipboard expansion.
        if !values.is_empty() {
            run.text = resolve_form(&run.text, values);
        }
        let (text, cursor_offset) = if let Some(range) = trigger_replace {
            match run.mode {
                DeliveryMode::Send => {
                    let (stripped, cursor) = replace_trigger_token(&active_draft, range, "");
                    self.set_composer(&stripped, window, cx);
                    if let Some(offset) = cursor {
                        self.inp.composer.update(cx, |input, cx| {
                            input.set_selections(vec![(offset..offset, false)], cx);
                        });
                    }
                    let caret = cursor
                        .or_else(|| self.composer_caret_offset(cx))
                        .unwrap_or(stripped.len());
                    self.inline_triggers.dismiss(stripped, caret);
                    let (clean, cursor_rewind) = prepare_direct_paste(&run.text);
                    self.paste_text_with_cursor_rewind(clean, cursor_rewind, window, cx);
                    return true;
                }
                DeliveryMode::Insert => replace_trigger_token(&active_draft, range, &run.text),
            }
        } else {
            match plan_delivery(&active_draft, run, append) {
                Delivery::Paste(text) => {
                    let (clean, cursor_rewind) = prepare_direct_paste(&text);
                    self.paste_text_with_cursor_rewind(clean, cursor_rewind, window, cx);
                    return true;
                }
                Delivery::Composer(text) => extract_cursor(&text),
            }
        };
        let has_visible_result = self.st.read(cx).has_visible_result();
        if has_visible_result
            && !self.confirm_discard_if_dirty(
                self.is_draft_dirty(cx),
                &format!("quick-discard-draft:{id}"),
                "ui.confirm_discard_edit",
                cx,
            )
        {
            return false;
        }
        if has_visible_result {
            self.editing_draft = false;
            self.comparing = false;
        }
        let undo_prev = (!active_draft.is_empty() && active_draft != text).then_some(active_draft);
        self.st.update(cx, |s, cx| {
            if let Some(prev) = undo_prev {
                s.push_undo(UndoEntry {
                    text: prev,
                    result: s.result.clone(),
                });
            }
            // O composer só aparece fora da tela de resultado.
            if s.has_visible_result() {
                s.result = None;
                s.phase = Phase::Idle;
                s.fresh_reader.clear();
                s.compare_base = crate::state::CompareBase::Original;
            }
            cx.notify();
        });
        self.set_composer(&text, window, cx);
        if let Some(offset) = cursor_offset {
            self.inp.composer.update(cx, |input, cx| {
                input.set_selections(vec![(offset..offset, false)], cx);
            });
        }
        if is_inline_replace {
            let caret = cursor_offset
                .or_else(|| self.composer_caret_offset(cx))
                .unwrap_or(text.len());
            self.inline_triggers.dismiss(text, caret);
        }
        if append && !is_inline_replace {
            let msg = self.st.read(cx).l().t("ui.quick_appended").to_string();
            self.st.update(cx, |s, cx| s.notify_user(msg, cx));
        }
        let (mode, tab) = {
            let s = self.st.read(cx);
            (s.mode, s.tab)
        };
        if mode == Mode::Workbench && tab != Tab::Improve {
            self.set_tab(Tab::Improve, window, cx);
        } else {
            self.focus_composer(window, cx);
        }
        true
    }

    /// `Ctrl+1..8`: dispara o snippet do slot `n` (1–8). Slot vazio não faz nada.
    pub fn run_slot(
        &mut self,
        n: usize,
        append: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self
            .st
            .read(cx)
            .quick_slots()
            .get(n.wrapping_sub(1))
            .and_then(|p| p.as_ref().map(|p| p.id.clone()));
        if let Some(id) = id {
            self.run_quick(&id, append, window, cx);
        }
    }

    pub fn edit_quick(
        &mut self,
        prompt: Option<&QuickPrompt>,
        folder_id: Option<String>,
        prefill_body: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.confirm_discard_if_dirty(
            self.is_folder_edit_dirty(cx),
            "discard-folder-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return false;
        }
        if !self.confirm_discard_if_dirty(
            self.is_quick_edit_dirty(cx),
            "discard-quick-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return false;
        }
        let init = build_quick_edit_state(prompt, folder_id, prefill_body);
        let trigger_placeholder = {
            let l = L(self.st.read(cx).lang);
            if init.edit.trigger_mode.is_regex() {
                l.t("ui.quick_trigger_regex_placeholder")
            } else {
                l.t("ui.quick_trigger_placeholder")
            }
        };
        self.folder_edit = None;
        self.quick_edit = Some(init.edit);
        self.inp
            .quick_title
            .update(cx, |i, cx| i.set_value(init.title, window, cx));
        self.inp.quick_trigger.update(cx, |i, cx| {
            i.set_placeholder(trigger_placeholder, window, cx);
            i.set_value(init.trigger, window, cx);
        });
        self.inp
            .quick_text
            .update(cx, |i, cx| i.set_value(init.text, window, cx));
        self.inp
            .quick_include_apps
            .update(cx, |i, cx| i.set_value(init.include_apps, window, cx));
        self.inp
            .quick_exclude_apps
            .update(cx, |i, cx| i.set_value(init.exclude_apps, window, cx));
        self.inp.quick_title.update(cx, |i, cx| i.focus(window, cx));
        self.quick_scroll.set_offset(Point::default());
        cx.notify();
        true
    }

    pub fn cancel_quick_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.is_quick_edit_dirty(cx);
        self.cancel_inline_edit(
            dirty,
            "discard-quick-edit",
            |this| this.quick_edit = None,
            window,
            cx,
        );
    }

    pub fn save_quick_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_edit.is_none() {
            return;
        }
        let title = self.inp.quick_title.read(cx).value().trim().to_string();
        let raw_trigger = self.inp.quick_trigger.read(cx).value().trim().to_string();
        let text = self.inp.quick_text.read(cx).value().to_string();
        let app_filter = AppFilter::new(
            parse_paste_override_apps(&self.inp.quick_include_apps.read(cx).value()),
            parse_paste_override_apps(&self.inp.quick_exclude_apps.read(cx).value()),
        );
        if text.trim().is_empty() {
            if let Some(edit) = &mut self.quick_edit {
                edit.error = Some("ui.err_quick_text_required");
            }
            self.inp.quick_text.update(cx, |i, cx| i.focus(window, cx));
            cx.notify();
            return;
        }
        let trigger_mode = self
            .quick_edit
            .as_ref()
            .map_or(TriggerMode::Literal, |e| e.trigger_mode);
        let trigger = if raw_trigger.is_empty() {
            None
        } else {
            let clean_trigger = match trigger_mode {
                TriggerMode::Literal => match sanitize_trigger(&raw_trigger) {
                    Some(valid) => valid,
                    None => {
                        if let Some(edit) = &mut self.quick_edit {
                            edit.trigger_error = Some("ui.err_quick_trigger_whitespace");
                        }
                        self.inp
                            .quick_trigger
                            .update(cx, |i, cx| i.focus(window, cx));
                        cx.notify();
                        return;
                    }
                },
                TriggerMode::Regex => match validate_regex_trigger(&raw_trigger) {
                    Ok(valid) => valid,
                    Err(err) => {
                        if let Some(edit) = &mut self.quick_edit {
                            edit.trigger_error = Some(regex_trigger_error_key(&err));
                        }
                        self.inp
                            .quick_trigger
                            .update(cx, |i, cx| i.focus(window, cx));
                        cx.notify();
                        return;
                    }
                },
            };
            let (edit_id, edit_folder_id, scope) = {
                let edit = self.quick_edit.as_ref().unwrap();
                (
                    edit.id.clone(),
                    edit.folder_id.clone(),
                    self.st.read(cx).quick_scope(edit.project_only),
                )
            };
            let clean_lower = clean_trigger.to_lowercase();
            let duplicate = {
                let st = self.st.read(cx);
                let candidate_filter = effective_app_filter_for_prompt(
                    &st.quick_lib.folders,
                    edit_folder_id.as_deref(),
                    &app_filter,
                );
                st.quick_lib.prompts.iter().any(|p| {
                    let same_trigger = match trigger_mode {
                        TriggerMode::Literal => p
                            .trigger
                            .as_deref()
                            .is_some_and(|t| t.to_lowercase() == clean_lower),
                        TriggerMode::Regex => p.trigger.as_deref() == Some(clean_trigger.as_str()),
                    };
                    edit_id.as_deref() != Some(p.id.as_str())
                        && p.scope == scope
                        && p.trigger_mode == trigger_mode
                        && same_trigger
                        && app_filters_conflict(
                            &candidate_filter,
                            &effective_app_filter_for_prompt(
                                &st.quick_lib.folders,
                                p.folder_id.as_deref(),
                                &p.app_filter,
                            ),
                        )
                })
            };
            if duplicate {
                if let Some(edit) = &mut self.quick_edit {
                    edit.trigger_error = Some("ui.err_quick_trigger_duplicate");
                }
                self.inp
                    .quick_trigger
                    .update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
                return;
            }
            Some(clean_trigger)
        };
        let Some(edit) = self.quick_edit.take() else {
            return;
        };
        let scope = self.st.read(cx).quick_scope(edit.project_only);
        let mut prompt = QuickPrompt::new(edit.id.unwrap_or_default(), title, text, 0);
        prompt.folder_id = edit.folder_id;
        prompt.pin_slot = edit.slot;
        prompt.trigger_mode = if trigger.is_some() {
            edit.trigger_mode
        } else {
            TriggerMode::Literal
        };
        prompt.trigger = trigger;
        prompt.icon = edit.icon;
        prompt.color = edit.color;
        prompt.scope = scope;
        prompt.app_filter = app_filter;
        prompt.confirm_2_clicks = edit.confirm_2_clicks;
        prompt.delivery_mode = if edit.send {
            DeliveryMode::Send
        } else {
            DeliveryMode::Insert
        };
        self.st.update(cx, |s, cx| s.save_quick_prompt(prompt, cx));
        self.refocus(window, cx);
        cx.notify();
    }

    pub fn restore_quick_revision(
        &mut self,
        id: String,
        revision_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let restored = self.st.update(cx, |s, cx| {
            s.restore_quick_prompt_revision(&id, revision_index, cx)
        });
        let Some(restored) = restored else {
            return;
        };
        let title = restored.title.clone();
        let text = restored.text.clone();
        let newest_rev = restored.revisions.len().checked_sub(1);
        if let Some(edit) = &mut self.quick_edit {
            edit.initial.title = title.clone();
            edit.initial.text = text.clone();
            edit.error = None;
            edit.selected_revision = newest_rev;
        }
        self.inp
            .quick_title
            .update(cx, |i, cx| i.set_value(title, window, cx));
        self.inp
            .quick_text
            .update(cx, |i, cx| i.set_value(text, window, cx));
        let msg = self
            .st
            .read(cx)
            .l()
            .t("ui.quick_history_restored")
            .to_string();
        self.st.update(cx, |s, cx| s.notify_user(msg, cx));
        cx.notify();
    }

    pub fn edit_folder(
        &mut self,
        folder: Option<&QuickFolder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.confirm_discard_if_dirty(
            self.is_quick_edit_dirty(cx),
            "discard-quick-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return;
        }
        if !self.confirm_discard_if_dirty(
            self.is_folder_edit_dirty(cx),
            "discard-folder-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return;
        }
        let (name, include_apps, exclude_apps, edit) = match folder {
            Some(f) => {
                let project_only = !f.scope.is_global();
                let include_apps = format_paste_override_apps(&f.app_filter.include_apps);
                let exclude_apps = format_paste_override_apps(&f.app_filter.exclude_apps);
                let initial = FolderEditSnapshot {
                    name: f.name.clone(),
                    include_apps: include_apps.clone(),
                    exclude_apps: exclude_apps.clone(),
                    icon: f.icon.clone(),
                    color: f.color.clone(),
                    project_only,
                };
                (
                    f.name.clone(),
                    include_apps,
                    exclude_apps,
                    FolderEdit {
                        id: Some(f.id.clone()),
                        icon: f.icon.clone(),
                        color: f.color.clone(),
                        project_only,
                        error: None,
                        initial,
                    },
                )
            }
            None => {
                let initial = FolderEditSnapshot {
                    name: String::new(),
                    include_apps: String::new(),
                    exclude_apps: String::new(),
                    icon: String::new(),
                    color: String::new(),
                    project_only: false,
                };
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    FolderEdit {
                        id: None,
                        icon: String::new(),
                        color: String::new(),
                        project_only: false,
                        error: None,
                        initial,
                    },
                )
            }
        };
        self.quick_edit = None;
        self.folder_edit = Some(edit);
        self.inp
            .quick_folder
            .update(cx, |i, cx| i.set_value(name, window, cx));
        self.inp
            .quick_folder_include_apps
            .update(cx, |i, cx| i.set_value(include_apps, window, cx));
        self.inp
            .quick_folder_exclude_apps
            .update(cx, |i, cx| i.set_value(exclude_apps, window, cx));
        self.inp
            .quick_folder
            .update(cx, |i, cx| i.focus(window, cx));
        self.quick_scroll.set_offset(Point::default());
        cx.notify();
    }

    pub fn cancel_folder_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = self.is_folder_edit_dirty(cx);
        self.cancel_inline_edit(
            dirty,
            "discard-folder-edit",
            |this| this.folder_edit = None,
            window,
            cx,
        );
    }

    pub fn save_folder_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder_edit.is_none() {
            return;
        }
        let name = self.inp.quick_folder.read(cx).value().trim().to_string();
        let app_filter = AppFilter::new(
            parse_paste_override_apps(&self.inp.quick_folder_include_apps.read(cx).value()),
            parse_paste_override_apps(&self.inp.quick_folder_exclude_apps.read(cx).value()),
        );
        if name.is_empty() {
            if let Some(edit) = &mut self.folder_edit {
                edit.error = Some("ui.err_folder_name_required");
            }
            self.inp
                .quick_folder
                .update(cx, |i, cx| i.focus(window, cx));
            cx.notify();
            return;
        }
        let Some(edit) = self.folder_edit.take() else {
            return;
        };
        let scope = self.st.read(cx).quick_scope(edit.project_only);
        let existing = edit.id.as_ref().and_then(|id| {
            self.st
                .read(cx)
                .quick_lib
                .folders
                .iter()
                .find(|f| &f.id == id)
                .cloned()
        });
        let mut folder =
            existing.unwrap_or_else(|| QuickFolder::new(String::new(), name.clone(), 0));
        folder.name = name;
        folder.icon = edit.icon;
        folder.color = edit.color;
        folder.scope = scope;
        folder.app_filter = app_filter;
        self.st.update(cx, |s, cx| s.save_quick_folder(folder, cx));
        self.refocus(window, cx);
        cx.notify();
    }

    pub fn import_quick_snippets(&mut self, cx: &mut Context<Self>) {
        let prompt: SharedString = tx(self.st.read(cx).lang, "ui.quick_import_prompt").into();
        self.pick_single_file_with_prompt(Some(prompt), cx, |s, path, cx| {
            s.import_quick_snippets(path, cx)
        });
    }

    pub fn export_quick_snippets(&mut self, format: QuickExportFormat, cx: &mut Context<Self>) {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let default_name = match format {
            QuickExportFormat::Json => "promptlens-snippets.json",
            QuickExportFormat::Yaml => "promptlens-snippets.yaml",
        };
        let rx = cx.prompt_for_new_path(&home, Some(default_name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.st
                        .update(cx, |s, cx| s.export_quick_snippets(path, format, cx));
                });
            }
        })
        .detach();
    }
}

// ------------------------------------------------------------------------------------------
// Barra de slots 1–8 (Modo Flutuante e topo da aba)
// ------------------------------------------------------------------------------------------

/// Barra dos slots fixos `1–8` (`Ctrl+1..8`) + toggle Append. Sem `show_empty` (Modo Flutuante)
/// só entram os slots preenchidos, e a barra some quando não há nenhum.
pub fn slots_bar(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    show_empty: bool,
    trailing: Option<AnyElement>,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let p = ui.p;
    let slots = s.quick_slots();
    if !show_empty && slots.iter().all(Option::is_none) {
        return None;
    }
    let slots_group = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .child(ui.micro(ui.l.t("ui.quick_slots_bar")).text_color(p.muted()))
        .children(slots.into_iter().enumerate().filter_map(|(i, slot)| {
            if !show_empty && slot.is_none() {
                return None;
            }
            let n = i + 1;
            let armed = slot
                .as_ref()
                .is_some_and(|q| this.is_armed(&format!("quick:{}", q.id)));
            let filled = slot.is_some();
            let id = slot.as_ref().map(|q| q.id.clone());
            let label = slot.as_ref().map_or_else(
                || ui.l.t("ui.quick_slot_empty").to_string(),
                |q| quick_preview_line(&q.title, 20),
            );
            let accent = slot.as_ref().map_or(p.primary(), |q| tone(p, &q.color));
            Some(
                div()
                    .id(("slot", i))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .max_w(px(160.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .cursor_pointer()
                    .when(filled && !armed, |d| {
                        d.border_color(p.border())
                            .bg(p.card())
                            .hover(|d| d.bg(p.primary_tint()).border_color(p.primary()))
                    })
                    .when(!filled, |d| {
                        d.border_color(p.border()).hover(|d| d.bg(p.hover()))
                    })
                    .when(armed, |d| d.border_color(p.danger()).bg(p.danger_tint()))
                    .focusable_ring(this.focus.get(format!("slot:{i}"), cx), p)
                    .aria_label(format!("{n}: {label}"))
                    .child(ui.kbd(n.to_string()))
                    .child(
                        div()
                            .min_w_0()
                            .text_size(px(TEXT_MICRO))
                            .text_color(if armed {
                                p.danger()
                            } else if filled {
                                accent
                            } else {
                                p.muted()
                            })
                            .truncate()
                            .child(label),
                    )
                    .on_activate_shift(cx, move |this, shift, window, cx| match &id {
                        Some(id) => this.run_quick(id, shift, window, cx),
                        None => {
                            // Slot vazio: leva para a aba Quick Prompts, onde se atribui o slot.
                            if this.st.read(cx).mode == Mode::Floating {
                                this.toggle_mode(window, cx);
                            }
                            this.set_tab(Tab::Quick, window, cx);
                        }
                    }),
            )
        }))
        .child(
            ui.check_chip(
                "append-toggle",
                ui.l.t("ui.quick_append"),
                s.append_mode,
                this.focus.get("append-toggle", cx),
            )
            .on_activate(cx, |this, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.append_mode = !s.append_mode;
                    cx.notify();
                });
            }),
        );
    let bar = match trailing {
        Some(el) => div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(slots_group)
            .child(el),
        None => slots_group,
    };
    Some(bar.into_any_element())
}

// ------------------------------------------------------------------------------------------
// Aba
// ------------------------------------------------------------------------------------------

fn badge(ui: &Ui, text: impl Into<gpui::SharedString>, color: Rgba, tint: Rgba) -> AnyElement {
    ui.status_badge(color, tint, text).into_any_element()
}

fn item_card(
    this: &PromptLens,
    ui: &Ui,
    q: &QuickPrompt,
    n: usize,
    card_w: Option<f32>,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let armed = this.is_armed(&format!("quick:{}", q.id));
    let accent = tone(p, &q.color);
    let icon = if q.icon.is_empty() {
        "✦"
    } else {
        q.icon.as_str()
    };
    let run_id = q.id.clone();
    let del_id = q.id.clone();
    let edit_q = q.clone();
    let run_label = ui.l.t("ui.quick_run");
    let run_focus = this.focus.get(format!("q-run:{}", q.id), cx);
    let run_btn = (if q.confirm_2_clicks {
        ui.btn_confirm(("q-run", n), run_label, armed, run_focus)
    } else {
        ui.btn_secondary(("q-run", n), run_label, run_focus)
    })
    .on_activate_shift(cx, move |this, shift, window, cx| {
        this.run_quick(&run_id, shift, window, cx)
    });

    let has_badges = q.trigger.is_some()
        || q.pin_slot.is_some()
        || q.confirm_2_clicks
        || q.delivery_mode == DeliveryMode::Send
        || !q.scope.is_global();

    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(if armed { p.danger() } else { p.border() })
        .bg(if armed { p.danger_tint() } else { p.card() })
        .when_some(card_w, |d, w| d.w(px(w)).min_w_0().flex_none())
        .when(card_w.is_none(), |d| d.w_full())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_SMALL))
                        .text_color(accent)
                        .child(crate::icons::mark(icon.to_string())),
                )
                .child(ui.label(q.title.clone()).min_w_0().truncate()),
        )
        .when(has_badges, |d| {
            d.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(4.))
                    .when_some(q.trigger.as_ref(), |d, trig| {
                        d.child(
                            div()
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.surface())
                                .font_family(ui.fonts.mono.clone())
                                .text_size(px(TEXT_MICRO))
                                .line_height(px(15.))
                                .text_color(p.primary())
                                .child(trig.clone()),
                        )
                    })
                    .when_some(q.pin_slot, |d, slot| {
                        d.child(badge(
                            ui,
                            format!("{} {slot}", ui.l.t("ui.quick_slots_bar")),
                            p.primary(),
                            p.primary_tint(),
                        ))
                    })
                    .when(q.confirm_2_clicks, |d| {
                        d.child(badge(
                            ui,
                            ui.l.t("ui.quick_confirm_2_badge"),
                            p.danger(),
                            p.danger_tint(),
                        ))
                    })
                    .when(q.delivery_mode == DeliveryMode::Send, |d| {
                        d.child(badge(
                            ui,
                            ui.l.t("ui.quick_badge_send"),
                            p.warning(),
                            p.warning_tint(),
                        ))
                    })
                    .when(!q.scope.is_global(), |d| {
                        d.child(badge(
                            ui,
                            ui.l.t("ui.quick_scope_badge_project"),
                            p.text2(),
                            p.hover(),
                        ))
                    }),
            )
        })
        .child(
            ui.mono(quick_preview_line(&q.text, 90), TEXT_MICRO)
                .text_color(p.muted())
                .truncate(),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(run_btn)
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .child(
                            ui.btn_ghost(
                                ("q-edit", n),
                                ui.l.t("ui.edit"),
                                this.focus.get(format!("q-edit:{}", q.id), cx),
                            )
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    this.edit_quick(Some(&edit_q), None, None, window, cx);
                                },
                            ),
                        )
                        .child(
                            ui.btn_confirm(
                                ("q-del", n),
                                ui.l.t("ui.remove"),
                                this.is_armed(&format!("quick-del:{del_id}")),
                                this.focus.get(format!("q-del:{}", q.id), cx),
                            )
                            .on_activate(cx, move |this, _w, cx| {
                                this.delete_quick_prompt_confirmed(&del_id, cx);
                            }),
                        ),
                ),
        )
        .into_any_element()
}

fn group(ui: &Ui, cards: Vec<AnyElement>, grid: bool) -> AnyElement {
    if grid {
        div()
            .flex()
            .flex_wrap()
            .gap(px(10.))
            .children(cards)
            .into_any_element()
    } else {
        let _ = ui;
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(cards)
            .into_any_element()
    }
}

fn pick_row<T: IntoElement>(ui: &Ui, label: &'static str, chips: Vec<T>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(ui.field_label(ui.l.t(label)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .children(chips),
        )
        .into_any_element()
}

fn app_filter_inputs(
    ui: &Ui,
    include_input: &gpui::Entity<InputState>,
    exclude_input: &gpui::Entity<InputState>,
) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .child(
            div()
                .flex_1()
                .min_w(px(160.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(ui.field_label(ui.l.t("ui.quick_include_apps_label")))
                .child(
                    div()
                        .font_family(ui.fonts.mono.clone())
                        .child(framed_input_state(
                            ui,
                            ui.l.t("ui.quick_include_apps_label"),
                            include_input,
                            false,
                        )),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(160.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(ui.field_label(ui.l.t("ui.quick_exclude_apps_label")))
                .child(
                    div()
                        .font_family(ui.fonts.mono.clone())
                        .child(framed_input_state(
                            ui,
                            ui.l.t("ui.quick_exclude_apps_label"),
                            exclude_input,
                            false,
                        )),
                ),
        )
        .into_any_element()
}

fn quick_history_drawer(
    this: &PromptLens,
    ui: &Ui,
    prompt: &QuickPrompt,
    edit: &QuickEdit,
    viewport_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let revisions = &prompt.revisions;
    if revisions.is_empty() {
        return div()
            .p(px(10.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.surface())
            .child(
                ui.micro(ui.l.t("ui.quick_history_empty"))
                    .text_color(p.muted()),
            )
            .into_any_element();
    }

    let selected_idx = edit
        .selected_revision
        .filter(|&i| i < revisions.len())
        .unwrap_or(revisions.len() - 1);
    let selected = &revisions[selected_idx];
    let current_title = this.inp.quick_title.read(cx).value().trim().to_string();
    let current_text = this.inp.quick_text.read(cx).value().to_string();
    let diff = this.cached_diff(&selected.text, &current_text);
    let stack_sides = comparison::should_stack_sides((viewport_w - SIDEBAR_WIDTH - 96.0).max(0.0));
    let prompt_id = prompt.id.clone();

    let rev_rows: Vec<_> = revisions
        .iter()
        .enumerate()
        .rev()
        .map(|(idx, rev)| {
            let active = idx == selected_idx;
            let when = ago(ui.l.lang(), rev.saved_at);
            let preview = quick_preview_line(&rev.text, 90);
            div()
                .id(("qe-rev", idx))
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(if active { p.primary() } else { p.border() })
                .bg(if active { p.hover() } else { p.surface() })
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover()).border_color(p.border_control()))
                .focusable_ring(this.focus.get(format!("qe-rev:{idx}"), cx), p)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(ui.label(rev.title.clone()).text_color(if active {
                            p.text()
                        } else {
                            p.text2()
                        }))
                        .child(ui.micro(when).text_color(p.muted())),
                )
                .child(
                    ui.micro(preview)
                        .text_color(p.muted())
                        .overflow_hidden()
                        .whitespace_nowrap(),
                )
                .on_activate(cx, move |this, _w, cx| {
                    if let Some(e) = &mut this.quick_edit {
                        e.selected_revision = Some(idx);
                    }
                    cx.notify();
                })
        })
        .collect();

    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(10.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.surface())
        .child(
            div()
                .id("qe-rev-list")
                .flex()
                .flex_col()
                .gap(px(6.))
                .max_h(px(180.))
                .overflow_y_scroll()
                .children(rev_rows),
        )
        .when(selected.title != current_title, |d| {
            let label = ui.l.f(
                "ui.quick_history_title_changed",
                &[("title", &selected.title)],
            );
            d.child(ui.micro(label).text_color(p.text2()))
        })
        .when(diff.truncated_large, |d| {
            d.child(comparison::large_diff_banner(ui, 10., 6.))
        })
        .child(comparison::side_by_side_diff_cards(
            ui,
            &diff.edits,
            ui.l.t("ui.quick_history_before"),
            &selected.text,
            ui.l.t("ui.quick_history_after"),
            &current_text,
            stack_sides,
        ))
        .child(
            div().flex().justify_end().child(
                ui.btn_primary(
                    "qe-rev-restore",
                    ui.l.t("ui.quick_history_restore"),
                    None,
                    this.focus.get("qe-rev-restore", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    this.restore_quick_revision(prompt_id.clone(), selected_idx, window, cx);
                }),
            ),
        )
        .into_any_element()
}

fn quick_editor(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    edit: &QuickEdit,
    viewport_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let key = s.project_key();
    let folders: Vec<QuickFolder> = visible_folders(&s.quick_lib.folders, key.as_deref())
        .into_iter()
        .cloned()
        .collect();

    let folder_chips: Vec<_> =
        std::iter::once((None::<String>, ui.l.t("ui.quick_folder_none").to_string()))
            .chain(folders.iter().map(|f| (Some(f.id.clone()), f.name.clone())))
            .enumerate()
            .map(|(i, (fid, name))| {
                let active = edit.folder_id == fid;
                ui.pill(
                    ("qe-folder", i),
                    name,
                    active,
                    this.focus.get(format!("qe-folder:{i}"), cx),
                )
                .on_activate(cx, move |this, _w, cx| {
                    if let Some(e) = &mut this.quick_edit {
                        e.folder_id = fid.clone();
                    }
                    cx.notify();
                })
            })
            .collect();

    let slots = s.quick_slots();
    let slot_chips: Vec<_> = std::iter::once(None::<u8>)
        .chain((1..=SLOT_COUNT as u8).map(Some))
        .enumerate()
        .map(|(i, slot)| {
            let label = slot.map_or_else(
                || ui.l.t("ui.quick_slot_none").to_string(),
                |n| n.to_string(),
            );
            // Um slot ocupado por outro snippet é trocado (o ocupante só é desafixado).
            let taken = slot.is_some_and(|n| {
                slots[usize::from(n) - 1]
                    .as_ref()
                    .is_some_and(|q| Some(&q.id) != edit.id.as_ref())
            });
            ui.pill(
                ("qe-slot", i),
                label,
                edit.slot == slot,
                this.focus.get(format!("qe-slot:{i}"), cx),
            )
            .when(taken, |d| d.opacity(0.7))
            .on_activate(cx, move |this, _w, cx| {
                if let Some(e) = &mut this.quick_edit {
                    e.slot = slot;
                }
                cx.notify();
            })
        })
        .collect();

    let icon_chips: Vec<_> = std::iter::once("")
        .chain(ICONS)
        .enumerate()
        .map(|(i, icon)| {
            let label = if icon.is_empty() { "—" } else { icon };
            ui.pill(
                ("qe-icon", i),
                label,
                edit.icon == icon,
                this.focus.get(format!("qe-icon:{i}"), cx),
            )
            .on_activate(cx, move |this, _w, cx| {
                if let Some(e) = &mut this.quick_edit {
                    e.icon = icon.to_string();
                }
                cx.notify();
            })
        })
        .collect();

    let color_chips: Vec<_> = COLORS
        .iter()
        .enumerate()
        .map(|(i, (name, key))| {
            ui.pill(
                ("qe-color", i),
                ui.l.t(key),
                edit.color == *name,
                this.focus.get(format!("qe-color:{i}"), cx),
            )
            .on_activate(cx, move |this, _w, cx| {
                if let Some(e) = &mut this.quick_edit {
                    e.color = (*name).to_string();
                }
                cx.notify();
            })
        })
        .collect();

    let placeholder_chips: Vec<_> = PLACEHOLDER_CHIPS
        .iter()
        .enumerate()
        .map(|(i, token)| {
            let token = *token;
            div()
                .id(("qe-placeholder", i))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.border())
                .bg(p.surface())
                .cursor_pointer()
                .font_family(ui.fonts.mono.clone())
                .text_size(px(TEXT_MICRO))
                .line_height(px(16.))
                .text_color(p.text2())
                .hover(move |s| {
                    s.bg(p.hover())
                        .border_color(p.border_control())
                        .text_color(p.text())
                })
                .focusable_ring(this.focus.get(format!("qe-placeholder:{i}"), cx), p)
                .child(crate::widgets::spoken(token))
                .on_activate(cx, move |this, window, cx| {
                    this.inp.quick_text.update(cx, |input, cx| {
                        input.insert(token, window, cx);
                        input.focus(window, cx);
                    });
                    cx.notify();
                })
        })
        .collect();

    let has_project = s.project.is_some();
    let existing_prompt = edit
        .id
        .as_deref()
        .and_then(|id| s.quick_lib.prompts.iter().find(|p| p.id == id));
    let (live_regex_error, regex_capture_chips) = if edit.trigger_mode.is_regex() {
        let raw_trigger = this.inp.quick_trigger.read(cx).value().to_string();
        if raw_trigger.trim().is_empty() {
            (None, Vec::new())
        } else {
            match extract_regex_capture_names(&raw_trigger) {
                Ok(names) => {
                    let chips: Vec<_> = names
                        .into_iter()
                        .enumerate()
                        .map(|(i, name)| {
                            let token = format!("{{{{{name}}}}}");
                            let token_insert = token.clone();
                            div()
                                .id(("qe-regex-capture", i))
                                .px(px(8.))
                                .py(px(3.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.surface())
                                .cursor_pointer()
                                .font_family(ui.fonts.mono.clone())
                                .text_size(px(TEXT_MICRO))
                                .line_height(px(16.))
                                .text_color(p.text2())
                                .hover(move |s| {
                                    s.bg(p.hover())
                                        .border_color(p.border_control())
                                        .text_color(p.text())
                                })
                                .focusable_ring(
                                    this.focus.get(format!("qe-regex-capture:{i}"), cx),
                                    p,
                                )
                                .child(crate::widgets::spoken(token))
                                .on_activate(cx, move |this, window, cx| {
                                    let insert_val = token_insert.clone();
                                    this.inp.quick_text.update(cx, |input, cx| {
                                        input.insert(insert_val, window, cx);
                                        input.focus(window, cx);
                                    });
                                    cx.notify();
                                })
                        })
                        .collect();
                    (None, chips)
                }
                Err(err) => (Some(regex_trigger_error_key(&err)), Vec::new()),
            }
        }
    } else {
        (None, Vec::new())
    };
    let effective_trigger_error = edit.trigger_error.or(live_regex_error);
    let literal_placeholder = ui.l.t("ui.quick_trigger_placeholder");
    let regex_placeholder = ui.l.t("ui.quick_trigger_regex_placeholder");
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(14.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.primary())
        .bg(p.card())
        .when_some(existing_prompt, |d, prompt| {
            let count = prompt.revisions.len().to_string();
            let label = ui.l.f("ui.quick_history", &[("n", &count)]);
            let newest = prompt.revisions.len().checked_sub(1);
            d.child(
                div().flex().items_center().justify_end().child(
                    ui.pill(
                        "qe-history-toggle",
                        label,
                        edit.history_open,
                        this.focus.get("qe-history-toggle", cx),
                    )
                    .on_activate(cx, move |this, _w, cx| {
                        if let Some(e) = &mut this.quick_edit {
                            e.history_open = !e.history_open;
                            if e.history_open && e.selected_revision.is_none() {
                                e.selected_revision = newest;
                            }
                        }
                        cx.notify();
                    }),
                ),
            )
            .when(edit.history_open, |d| {
                d.child(quick_history_drawer(this, ui, prompt, edit, viewport_w, cx))
            })
        })
        .child(ui.field_label(ui.l.t("ui.quick_title_label")))
        .child(framed_input(ui, &this.inp.quick_title))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.field_label(ui.l.t("ui.quick_trigger_label")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            ui.pill(
                                "qe-trigger-mode-literal",
                                ui.l.t("ui.quick_trigger_mode_literal"),
                                edit.trigger_mode.is_literal(),
                                this.focus.get("qe-trigger-mode-literal", cx),
                            )
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    if let Some(e) = &mut this.quick_edit {
                                        e.trigger_mode = TriggerMode::Literal;
                                        e.trigger_error = None;
                                    }
                                    let ph = literal_placeholder.clone();
                                    this.inp.quick_trigger.update(cx, |i, cx| {
                                        i.set_placeholder(ph, window, cx);
                                    });
                                    cx.notify();
                                },
                            ),
                        )
                        .child(
                            ui.pill(
                                "qe-trigger-mode-regex",
                                ui.l.t("ui.quick_trigger_mode_regex"),
                                edit.trigger_mode.is_regex(),
                                this.focus.get("qe-trigger-mode-regex", cx),
                            )
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    if let Some(e) = &mut this.quick_edit {
                                        e.trigger_mode = TriggerMode::Regex;
                                        e.trigger_error = None;
                                    }
                                    let ph = regex_placeholder.clone();
                                    this.inp.quick_trigger.update(cx, |i, cx| {
                                        i.set_placeholder(ph, window, cx);
                                    });
                                    cx.notify();
                                },
                            ),
                        ),
                ),
        )
        .child(
            div()
                .font_family(ui.fonts.mono.clone())
                .child(framed_input_state(
                    ui,
                    ui.l.t("ui.quick_trigger_label"),
                    &this.inp.quick_trigger,
                    effective_trigger_error.is_some(),
                )),
        )
        .when_some(effective_trigger_error, |d, key| {
            d.child(ui.field_error(ui.l.t(key)))
        })
        .when(!regex_capture_chips.is_empty(), |d| {
            d.child(pick_row(
                ui,
                "ui.quick_trigger_captures_label",
                regex_capture_chips,
            ))
        })
        .child(pick_row(
            ui,
            "ui.quick_insert_placeholder",
            placeholder_chips,
        ))
        .child(ui.field_label(ui.l.t("ui.quick_text_label")))
        .child(
            ui.field_frame_state(edit.error.is_some())
                .child(crate::widgets::reveal_input(&this.inp.quick_text))
                .child(
                    Textarea::new(&this.inp.quick_text)
                        .aria_label(ui.l.t("ui.quick_text_label"))
                        .appearance(false)
                        .bordered(false),
                ),
        )
        .when_some(edit.error, |d, key| d.child(ui.field_error(ui.l.t(key))))
        .child(pick_row(ui, "ui.quick_folder_label", folder_chips))
        .child(app_filter_inputs(
            ui,
            &this.inp.quick_include_apps,
            &this.inp.quick_exclude_apps,
        ))
        .child(pick_row(ui, "ui.quick_slot_label", slot_chips))
        .child(pick_row(ui, "ui.quick_icon_label", icon_chips))
        .child(pick_row(ui, "ui.quick_color_label", color_chips))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    ui.check_chip(
                        "qe-confirm",
                        ui.l.t("ui.quick_confirm_2"),
                        edit.confirm_2_clicks,
                        this.focus.get("qe-confirm", cx),
                    )
                    .on_activate(cx, |this, _w, cx| {
                        if let Some(e) = &mut this.quick_edit {
                            e.confirm_2_clicks = !e.confirm_2_clicks;
                        }
                        cx.notify();
                    }),
                )
                .child(
                    ui.check_chip(
                        "qe-send",
                        ui.l.t("ui.quick_mode_send"),
                        edit.send,
                        this.focus.get("qe-send", cx),
                    )
                    .on_activate(cx, |this, _w, cx| {
                        if let Some(e) = &mut this.quick_edit {
                            e.send = !e.send;
                        }
                        cx.notify();
                    }),
                )
                .child(
                    ui.check_chip(
                        "qe-scope",
                        ui.l.t("ui.quick_scope_project"),
                        edit.project_only && has_project,
                        this.focus.get("qe-scope", cx),
                    )
                    .on_activate(cx, |this, _w, cx| {
                        let has_project = this.st.read(cx).project.is_some();
                        if let Some(e) = &mut this.quick_edit {
                            e.project_only = has_project && !e.project_only;
                        }
                        cx.notify();
                    }),
                )
                .when(!has_project, |d| {
                    d.child(
                        ui.micro(ui.l.t("ui.quick_no_project"))
                            .text_color(p.muted()),
                    )
                }),
        )
        .child(
            editor_action_buttons(
                this,
                ui,
                "discard-quick-edit",
                "qe-cancel",
                "qe-save",
                ui.l.t("ui.save"),
                this.focus.get("qe-cancel", cx),
                this.focus.get("qe-save", cx),
                |this, window, cx| this.cancel_quick_edit(window, cx),
                |this, window, cx| this.save_quick_edit(window, cx),
                cx,
            )
            .justify_end(),
        )
        .into_any_element()
}

fn folder_editor(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    edit: &FolderEdit,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let icon_chips: Vec<_> = std::iter::once("")
        .chain(ICONS)
        .enumerate()
        .map(|(i, icon)| {
            let label = if icon.is_empty() { "—" } else { icon };
            ui.pill(
                ("fe-icon", i),
                label,
                edit.icon == icon,
                this.focus.get(format!("fe-icon:{i}"), cx),
            )
            .on_activate(cx, move |this, _w, cx| {
                if let Some(e) = &mut this.folder_edit {
                    e.icon = icon.to_string();
                }
                cx.notify();
            })
        })
        .collect();
    let has_project = s.project.is_some();
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(14.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.primary())
        .bg(p.card())
        .child(ui.field_label(ui.l.t("ui.quick_folder_name")))
        .child(framed_input_state(
            ui,
            ui.l.t("ui.quick_folder_name"),
            &this.inp.quick_folder,
            edit.error.is_some(),
        ))
        .when_some(edit.error, |d, key| d.child(ui.field_error(ui.l.t(key))))
        .child(app_filter_inputs(
            ui,
            &this.inp.quick_folder_include_apps,
            &this.inp.quick_folder_exclude_apps,
        ))
        .child(pick_row(ui, "ui.quick_icon_label", icon_chips))
        .child(
            div().flex().items_center().gap(px(8.)).child(
                ui.check_chip(
                    "fe-scope",
                    ui.l.t("ui.quick_scope_project"),
                    edit.project_only && has_project,
                    this.focus.get("fe-scope", cx),
                )
                .on_activate(cx, |this, _w, cx| {
                    let has_project = this.st.read(cx).project.is_some();
                    if let Some(e) = &mut this.folder_edit {
                        e.project_only = has_project && !e.project_only;
                    }
                    cx.notify();
                }),
            ),
        )
        .child(
            editor_action_buttons(
                this,
                ui,
                "discard-folder-edit",
                "fe-cancel",
                "fe-save",
                ui.l.t("ui.save"),
                this.focus.get("fe-cancel", cx),
                this.focus.get("fe-save", cx),
                |this, window, cx| this.cancel_folder_edit(window, cx),
                |this, window, cx| this.save_folder_edit(window, cx),
                cx,
            )
            .justify_end(),
        )
        .into_any_element()
}

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let key = s.project_key();
    let folders: Vec<&QuickFolder> = visible_folders(&s.quick_lib.folders, key.as_deref());
    let prompts: Vec<&QuickPrompt> = visible_prompts(&s.quick_lib.prompts, key.as_deref());
    let grid = s.quick_grid;
    let card_w = grid.then(|| {
        promptlens_platform::geometry::quick_card_width(
            viewport_w,
            SIDEBAR_WIDTH,
            48.0,
            10.0,
            260.0,
        )
    });
    let query = this.inp.quick_library_search.read(cx).value().to_string();
    let scope = s.quick_library_scope;
    let query_active = !query.trim().is_empty();
    let filtering = query_active || scope != QuickScopeFilter::All;
    let matched_ids: HashSet<&str> = if filtering {
        s.quick_search_index
            .search(&s.quick_lib, key.as_deref(), scope, &query)
            .into_iter()
            .map(|m| m.prompt.id.as_str())
            .collect()
    } else {
        HashSet::new()
    };

    let scopes = [
        (QuickScopeFilter::All, "ui.quick_scope_all", "ql-scope-all"),
        (
            QuickScopeFilter::Project,
            "ui.quick_scope_badge_project",
            "ql-scope-project",
        ),
        (
            QuickScopeFilter::Global,
            "ui.quick_scope_global",
            "ql-scope-global",
        ),
    ];

    let toolbar = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .w(px(280.))
                                .child(framed_input(ui, &this.inp.quick_library_search)),
                        )
                        .children(scopes.into_iter().map(|(target, label_key, id)| {
                            ui.pill(
                                id,
                                ui.l.t(label_key),
                                scope == target,
                                this.focus.get(id, cx),
                            )
                            .on_activate(cx, move |this, _w, cx| {
                                this.st.update(cx, |s, cx| {
                                    s.quick_library_scope = target;
                                    cx.notify();
                                });
                            })
                        })),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .when(
                            !s.quick_lib.prompts.is_empty() && has_missing_starters(&s.quick_lib),
                            |d| {
                                d.child(
                                    ui.btn_secondary(
                                        "q-toolbar-restore",
                                        ui.l.t("ui.quick_restore_starters"),
                                        this.focus.get("q-toolbar-restore", cx),
                                    )
                                    .on_activate(
                                        cx,
                                        |this, _w, cx| {
                                            this.st.update(cx, |s, cx| {
                                                s.restore_starter_quick_prompts(cx)
                                            });
                                        },
                                    ),
                                )
                            },
                        )
                        .child({
                            let import_tip = ui.l.t("ui.quick_import_tooltip");
                            ui.btn_secondary(
                                "q-import",
                                ui.l.t("ui.quick_import"),
                                this.focus.get("q-import", cx),
                            )
                            .tooltip(move |window, cx| {
                                gpui_component::tooltip::Tooltip::new(import_tip.clone())
                                    .build(window, cx)
                            })
                            .on_activate(cx, |this, _w, cx| this.import_quick_snippets(cx))
                        })
                        .child(
                            ui.btn_secondary(
                                "q-export-json",
                                ui.l.t("ui.quick_export_json"),
                                this.focus.get("q-export-json", cx),
                            )
                            .on_activate(cx, |this, _w, cx| {
                                this.export_quick_snippets(QuickExportFormat::Json, cx)
                            }),
                        )
                        .child(
                            ui.btn_secondary(
                                "q-export-yaml",
                                ui.l.t("ui.quick_export_yaml"),
                                this.focus.get("q-export-yaml", cx),
                            )
                            .on_activate(cx, |this, _w, cx| {
                                this.export_quick_snippets(QuickExportFormat::Yaml, cx)
                            }),
                        )
                        .child(
                            ui.btn_secondary(
                                "q-new-folder",
                                ui.l.t("ui.quick_new_folder"),
                                this.focus.get("q-new-folder", cx),
                            )
                            .on_activate(cx, |this, window, cx| this.edit_folder(None, window, cx)),
                        )
                        .child(
                            ui.btn_primary(
                                "q-new",
                                ui.l.t("ui.quick_new"),
                                None,
                                this.focus.get("q-new", cx),
                            )
                            .on_activate(cx, |this, window, cx| {
                                this.edit_quick(None, None, None, window, cx);
                            }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    ui.pill(
                        "qv-grid",
                        ui.l.t("ui.quick_grid"),
                        grid,
                        this.focus.get("qv-grid", cx),
                    )
                    .on_activate(cx, |this, _w, cx| {
                        this.st.update(cx, |s, cx| {
                            s.quick_grid = true;
                            cx.notify();
                        })
                    }),
                )
                .child(
                    ui.pill(
                        "qv-list",
                        ui.l.t("ui.quick_list"),
                        !grid,
                        this.focus.get("qv-list", cx),
                    )
                    .on_activate(cx, |this, _w, cx| {
                        this.st.update(cx, |s, cx| {
                            s.quick_grid = false;
                            cx.notify();
                        })
                    }),
                )
                .child(
                    ui.micro(ui.l.t("ui.quick_append_hint"))
                        .text_color(p.muted()),
                ),
        );

    let mut sections: Vec<AnyElement> = Vec::new();
    let mut n = 0usize;
    let last_folder = folders.len().saturating_sub(1);
    for (fi, folder) in folders.iter().enumerate() {
        let items: Vec<&&QuickPrompt> = prompts
            .iter()
            .filter(|q| {
                q.folder_id.as_deref() == Some(folder.id.as_str())
                    && (!filtering || matched_ids.contains(q.id.as_str()))
            })
            .collect();
        if filtering && items.is_empty() {
            continue;
        }
        // Enquanto há busca textual ativa, expande pastas com resultados sem sobrescrever
        // `folder.collapsed`, para que limpar a busca restaure o estado original.
        let collapsed = !query_active && folder.collapsed;
        let cards: Vec<AnyElement> = if collapsed {
            Vec::new()
        } else {
            items
                .iter()
                .map(|q| {
                    n += 1;
                    item_card(this, ui, q, n, card_w, cx)
                })
                .collect()
        };
        let (id_toggle, id_up, id_down, id_new, id_del) = (
            folder.id.clone(),
            folder.id.clone(),
            folder.id.clone(),
            folder.id.clone(),
            folder.id.clone(),
        );
        let edit_folder = (*folder).clone();
        let icon = if folder.icon.is_empty() {
            "▣"
        } else {
            folder.icon.as_str()
        };
        let can_up = fi > 0;
        let can_down = fi < last_folder;
        let header = ui.section_header(
            div()
                .id(("qf-toggle", fi))
                .flex()
                .items_center()
                .gap(px(8.))
                .min_w_0()
                .px(px(4.))
                .py(px(2.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(gpui::transparent_black())
                .cursor_pointer()
                .focusable_ring(this.focus.get(format!("qf-toggle:{}", folder.id), cx), p)
                .child(
                    div()
                        .flex_none()
                        .w(px(12.))
                        .text_size(px(TEXT_SMALL))
                        .text_color(p.text2())
                        .child(crate::icons::mark(if collapsed { "▸" } else { "▾" })),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(TEXT_SMALL))
                        .text_color(p.primary())
                        .child(crate::icons::mark(icon.to_string())),
                )
                .child(ui.title_md(folder.name.clone()).min_w_0().truncate())
                .child(
                    ui.micro(items.len().to_string())
                        .flex_none()
                        .text_color(p.muted()),
                )
                .when(!folder.scope.is_global(), |d| {
                    d.child(badge(
                        ui,
                        ui.l.t("ui.quick_scope_badge_project"),
                        p.text2(),
                        p.hover(),
                    ))
                })
                .on_activate(cx, move |this, _w, cx| {
                    let id = id_toggle.clone();
                    this.st.update(cx, |s, cx| s.toggle_quick_folder(&id, cx));
                }),
            [
                ui.icon_btn(
                    ("qf-up", fi),
                    "▲",
                    ui.l.t("ui.move_up"),
                    can_up,
                    this.focus.get(format!("qf-up:{}", folder.id), cx),
                )
                .when(can_up, |d| {
                    d.on_activate(cx, move |this, _w, cx| {
                        let id = id_up.clone();
                        this.st.update(cx, |s, cx| s.move_quick_folder(&id, -1, cx));
                    })
                })
                .into_any_element(),
                ui.icon_btn(
                    ("qf-down", fi),
                    "▼",
                    ui.l.t("ui.move_down"),
                    can_down,
                    this.focus.get(format!("qf-down:{}", folder.id), cx),
                )
                .when(can_down, |d| {
                    d.on_activate(cx, move |this, _w, cx| {
                        let id = id_down.clone();
                        this.st.update(cx, |s, cx| s.move_quick_folder(&id, 1, cx));
                    })
                })
                .into_any_element(),
                ui.btn_ghost(
                    ("qf-add", fi),
                    format!("+ {}", ui.l.t("ui.quick_new")),
                    this.focus.get(format!("qf-add:{}", folder.id), cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    this.edit_quick(None, Some(id_new.clone()), None, window, cx);
                })
                .into_any_element(),
                ui.btn_ghost(
                    ("qf-edit", fi),
                    ui.l.t("ui.edit"),
                    this.focus.get(format!("qf-edit:{}", folder.id), cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    this.edit_folder(Some(&edit_folder), window, cx)
                })
                .into_any_element(),
                ui.btn_confirm(
                    ("qf-del", fi),
                    ui.l.t("ui.remove"),
                    this.is_armed(&format!("qf-del:{id_del}")),
                    this.focus.get(format!("qf-del:{}", folder.id), cx),
                )
                .on_activate(cx, move |this, _w, cx| {
                    this.delete_quick_folder_confirmed(&id_del, cx);
                })
                .into_any_element(),
            ],
        );
        sections.push(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(header)
                .when(!cards.is_empty(), |d| d.child(group(ui, cards, grid)))
                .into_any_element(),
        );
    }

    // Snippets sem pasta (ou cuja pasta não vale neste projeto).
    let known: Vec<&str> = folders.iter().map(|f| f.id.as_str()).collect();
    let root: Vec<&&QuickPrompt> = prompts
        .iter()
        .filter(|q| {
            q.folder_id.as_deref().is_none_or(|id| !known.contains(&id))
                && (!filtering || matched_ids.contains(q.id.as_str()))
        })
        .collect();
    if !root.is_empty() {
        let cards: Vec<AnyElement> = root
            .iter()
            .map(|q| {
                n += 1;
                item_card(this, ui, q, n, card_w, cx)
            })
            .collect();
        sections.push(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .when(!folders.is_empty(), |d| {
                    d.child(ui.title_md(ui.l.t("ui.quick_root")))
                })
                .child(group(ui, cards, grid))
                .into_any_element(),
        );
    }

    let empty = !filtering && prompts.is_empty() && folders.is_empty();
    let filtered_empty = filtering && sections.is_empty();
    let content = div()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(ui.headline_lg(ui.l.t("ui.quick_title")))
        .child(ui.body_sm(ui.l.t("ui.quick_sub")))
        .children(slots_bar(this, ui, s, true, None, cx))
        .child(toolbar)
        .children(quick_import_warnings_banner(this, ui, s, cx))
        .children(
            this.quick_edit
                .as_ref()
                .map(|e| quick_editor(this, ui, s, e, viewport_w, cx)),
        )
        .children(
            this.folder_edit
                .as_ref()
                .map(|e| folder_editor(this, ui, s, e, cx)),
        )
        .when(empty, |d| {
            d.child(
                ui.card()
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(ui.body_sm(ui.l.t("ui.quick_empty")))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                ui.btn_primary(
                                    "q-empty-new",
                                    ui.l.t("ui.quick_new"),
                                    None,
                                    this.focus.get("q-empty-new", cx),
                                )
                                .on_activate(
                                    cx,
                                    |this, window, cx| {
                                        this.edit_quick(None, None, None, window, cx);
                                    },
                                ),
                            )
                            .child(
                                ui.btn_secondary(
                                    "q-empty-restore",
                                    ui.l.t("ui.quick_restore_starters"),
                                    this.focus.get("q-empty-restore", cx),
                                )
                                .on_activate(cx, |this, _w, cx| {
                                    this.st
                                        .update(cx, |s, cx| s.restore_starter_quick_prompts(cx));
                                }),
                            )
                            .child({
                                let import_tip = ui.l.t("ui.quick_import_tooltip");
                                ui.btn_secondary(
                                    "q-empty-import",
                                    ui.l.t("ui.quick_import"),
                                    this.focus.get("q-empty-import", cx),
                                )
                                .tooltip(move |window, cx| {
                                    gpui_component::tooltip::Tooltip::new(import_tip.clone())
                                        .build(window, cx)
                                })
                                .on_activate(cx, |this, _w, cx| this.import_quick_snippets(cx))
                            }),
                    ),
            )
        })
        .when(filtered_empty, |d| {
            d.child(
                ui.card()
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(ui.body_sm(ui.l.t("ui.quick_search_empty")))
                    .child(
                        ui.btn_secondary(
                            "q-clear-filters",
                            ui.l.t("ui.clear_filters"),
                            this.focus.get("q-clear-filters", cx),
                        )
                        .on_activate(cx, |this, window, cx| {
                            this.inp
                                .quick_library_search
                                .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                            this.st.update(cx, |s, cx| {
                                s.quick_library_scope = QuickScopeFilter::All;
                                cx.notify();
                            });
                        }),
                    ),
            )
        })
        .children(sections);
    crate::widgets::reveal_scroll(
        div().id("quick-scroll").flex_1().min_h_0(),
        &this.quick_scroll,
        content,
    )
    .into_any_element()
}

const IMPORT_WARNINGS_MAX_H: f32 = 180.0;

fn regex_trigger_error_key(err: &RegexTriggerError) -> &'static str {
    match err {
        RegexTriggerError::TooLong { .. } => "ui.err_quick_trigger_regex_too_long",
        RegexTriggerError::MatchesEmpty => "ui.err_quick_trigger_regex_empty_match",
        RegexTriggerError::InvalidSyntax(_) | RegexTriggerError::Empty => {
            "ui.err_quick_trigger_regex_invalid"
        }
    }
}

fn format_import_warning_detail(l: L, kind: &QuickImportWarningKind) -> String {
    match kind {
        QuickImportWarningKind::InvalidTrigger { trigger } => l.f(
            "ui.quick_import_warn_invalid_trigger",
            &[("trigger", trigger)],
        ),
        QuickImportWarningKind::InvalidRegexTrigger { trigger, reason } => l.f(
            "ui.quick_import_warn_invalid_regex_trigger",
            &[("trigger", trigger), ("reason", reason)],
        ),
        QuickImportWarningKind::DuplicateTriggerInFile { trigger } => l.f(
            "ui.quick_import_warn_duplicate_trigger",
            &[("trigger", trigger)],
        ),
        QuickImportWarningKind::CollidingTriggerInLibrary { trigger } => l.f(
            "ui.quick_import_warn_colliding_trigger",
            &[("trigger", trigger)],
        ),
        QuickImportWarningKind::UnsupportedPlaceholders { tokens } => {
            let joined = tokens.join(", ");
            l.f(
                "ui.quick_import_warn_unsupported_placeholders",
                &[("tokens", &joined)],
            )
        }
    }
}

fn quick_import_warnings_banner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let summary = s.quick_import_warnings.as_ref()?;
    if summary.warnings.is_empty() {
        return None;
    }
    let p = ui.p;
    let count_str = summary.imported_count.to_string();
    let warnings_str = summary.warnings.len().to_string();
    let headline = ui.l.f(
        "ui.quick_import_warnings_banner",
        &[("count", &count_str), ("warnings", &warnings_str)],
    );
    let toggle_label = if summary.expanded {
        ui.l.t("ui.quick_import_warnings_hide")
    } else {
        ui.l.t("ui.quick_import_warnings_show")
    };

    let detail: Option<AnyElement> = if summary.expanded {
        Some(
            div()
                .id("quick-import-warnings-list")
                .max_h(px(IMPORT_WARNINGS_MAX_H))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(8.))
                .border_t_1()
                .border_color(p.border())
                .children(summary.warnings.iter().enumerate().map(|(idx, warning)| {
                    let detail_text = format_import_warning_detail(ui.l, &warning.kind);
                    let snippet_id = warning.snippet_id.clone();
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    ui.label(warning.snippet_title.clone())
                                        .min_w_0()
                                        .truncate()
                                        .text_color(p.text()),
                                )
                                .child(ui.micro(detail_text).text_color(p.text2())),
                        )
                        .child(
                            ui.btn_secondary(
                                ("q-import-warn-edit", idx),
                                ui.l.t("ui.edit"),
                                this.focus.get(format!("q-import-warn-edit:{idx}"), cx),
                            )
                            .flex_none()
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    let prompt = this.st.read(cx).find_quick(&snippet_id);
                                    if let Some(prompt) = prompt {
                                        this.edit_quick(Some(&prompt), None, None, window, cx);
                                    }
                                },
                            ),
                        )
                }))
                .into_any_element(),
        )
    } else {
        None
    };

    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.warning())
            .bg(p.warning_tint())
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
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(TEXT_SMALL))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.warning())
                                    .child(crate::icons::mark("⚠")),
                            )
                            .child(ui.label(headline).text_color(p.text())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .max_w_full()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                ui.btn_ghost(
                                    "toggle-import-warnings",
                                    toggle_label,
                                    this.focus.get("toggle-import-warnings", cx),
                                )
                                .flex_none()
                                .text_color(p.warning())
                                .on_activate(
                                    cx,
                                    |this, _window, cx| {
                                        this.st.update(cx, |s, cx| {
                                            if s.toggle_quick_import_warnings_expanded() {
                                                cx.notify();
                                            }
                                        });
                                    },
                                ),
                            )
                            .child(
                                ui.btn_ghost(
                                    "dismiss-import-warnings",
                                    ui.l.t("ui.dismiss_error"),
                                    this.focus.get("dismiss-import-warnings", cx),
                                )
                                .flex_none()
                                .on_activate(
                                    cx,
                                    |this, _window, cx| {
                                        this.st.update(cx, |s, cx| {
                                            if s.clear_quick_import_warnings() {
                                                cx.notify();
                                            }
                                        });
                                    },
                                ),
                            ),
                    ),
            )
            .children(detail)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_import_warning_detail_covers_all_reasons_in_pt_and_en() {
        use crate::i18n::Lang;

        let kinds = [
            (
                QuickImportWarningKind::InvalidTrigger {
                    trigger: "bad trigger".into(),
                },
                "bad trigger",
            ),
            (
                QuickImportWarningKind::DuplicateTriggerInFile {
                    trigger: ";dup".into(),
                },
                ";dup",
            ),
            (
                QuickImportWarningKind::CollidingTriggerInLibrary {
                    trigger: ";sig".into(),
                },
                ";sig",
            ),
            (
                QuickImportWarningKind::UnsupportedPlaceholders {
                    tokens: vec!["{uuid}".into(), "{date offset=\"+1d\"}".into()],
                },
                "{uuid}, {date offset=\"+1d\"}",
            ),
        ];

        for lang in [Lang::PtBr, Lang::En] {
            let l = L(lang);
            for (kind, expected_fragment) in &kinds {
                let text = format_import_warning_detail(l, kind);
                assert!(
                    text.contains(expected_fragment),
                    "missing {expected_fragment} in {text} ({lang:?})"
                );
            }
        }
    }

    fn run(text: &str, mode: DeliveryMode) -> QuickRun {
        QuickRun {
            text: text.into(),
            mode,
        }
    }

    #[test]
    fn append_keeps_the_existing_draft_and_plain_insert_replaces_it() {
        assert_eq!(
            plan_delivery("meu rascunho", run("snippet", DeliveryMode::Insert), true),
            Delivery::Composer("meu rascunho\n\nsnippet".into())
        );
        assert_eq!(
            plan_delivery("meu rascunho", run("snippet", DeliveryMode::Insert), false),
            Delivery::Composer("snippet".into())
        );
        assert_eq!(
            plan_delivery("", run("snippet", DeliveryMode::Insert), true),
            Delivery::Composer("snippet".into())
        );
    }

    #[test]
    fn send_pastes_directly_unless_append_is_on() {
        assert_eq!(
            plan_delivery("x", run("s", DeliveryMode::Send), false),
            Delivery::Paste("s".into())
        );
        assert_eq!(
            plan_delivery("x", run("s", DeliveryMode::Send), true),
            Delivery::Composer("x\n\ns".into())
        );
    }

    #[test]
    fn direct_paste_computes_cursor_rewind_steps_and_zero_when_absent() {
        assert_eq!(
            prepare_direct_paste("Hello {{cursor}}world"),
            ("Hello world".into(), 5)
        );
        assert_eq!(
            prepare_direct_paste("A{{cursor}}🚀\r\ncafé"),
            ("A🚀\r\ncafé".into(), 6)
        );
        assert_eq!(prepare_direct_paste("end{{cursor}}"), ("end".into(), 0));
        assert_eq!(prepare_direct_paste("plain text"), ("plain text".into(), 0));
    }

    #[test]
    fn slot_label_uses_the_first_non_empty_line() {
        assert_eq!(
            quick_preview_line("\n  Revisar PR  \nresto", 40),
            "Revisar PR"
        );
        assert_eq!(quick_preview_line("abcdefghij", 4), "abcd…");
    }

    #[test]
    fn select_group_label_prefers_custom_label_and_hints_multiple_legacy_groups() {
        use crate::i18n::Lang;

        let named = select_group_label(
            Lang::En,
            "Review {{select:Focus=Regression,Performance}}",
            "Focus=Regression,Performance",
            Some("Focus".into()),
            1,
            1,
        );
        assert_eq!(named, "Focus");

        let single_legacy = select_group_label(
            Lang::En,
            "Priority: {{select:High,Low}}",
            "High,Low",
            None,
            1,
            1,
        );
        assert_eq!(single_legacy, "Choose an option");

        let multi_legacy = select_group_label(
            Lang::PtBr,
            "Prioridade: {{select:Alta,Baixa}}\nTom: {{select:Direto,Didático}}",
            "Direto,Didático",
            None,
            2,
            2,
        );
        assert_eq!(multi_legacy, "Opções 2 · Tom");

        let multi_bare =
            select_group_label(Lang::En, "{{select:A,B}} {{select:C,D}}", "C,D", None, 2, 2);
        assert_eq!(multi_bare, "Options 2");
    }

    #[test]
    fn delivery_cta_labels_align_with_plan_delivery() {
        use crate::i18n::Lang;

        let en = form_labels(Lang::En);
        let pt = form_labels(Lang::PtBr);

        assert_eq!(
            en.primary_action(form_delivery(DeliveryMode::Send, false)),
            "Send directly"
        );
        assert_eq!(
            pt.primary_action(form_delivery(DeliveryMode::Send, false)),
            "Enviar direto"
        );
        assert_eq!(
            en.primary_action(form_delivery(DeliveryMode::Send, true)),
            "Append to draft"
        );
        assert_eq!(
            pt.primary_action(form_delivery(DeliveryMode::Send, true)),
            "Anexar ao rascunho"
        );
        assert_eq!(
            en.primary_action(form_delivery(DeliveryMode::Insert, false)),
            "Insert in composer"
        );
        assert_eq!(
            pt.primary_action(form_delivery(DeliveryMode::Insert, false)),
            "Inserir no composer"
        );
    }
}
