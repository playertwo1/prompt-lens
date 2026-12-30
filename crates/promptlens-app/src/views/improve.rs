//! Aba **Melhorar** do Workbench (T3 Dark / T8 Light): composer, opções e checklist de contexto à
//! esquerda; resultado, progresso, desfazer e entrega à direita.

use crate::app::{Pop, PromptLens};
use crate::state::{AbCompareMode, AppState, Phase};
use crate::theme::{RADIUS_FULL, RADIUS_MD, RADIUS_SM, SIDEBAR_WIDTH, TEXT_MICRO, TEXT_SMALL};
use crate::views::area;
use crate::views::shared::{
    composer_card, copy_context_button_label, delivery_bar, dropped_attachments_banner,
    failure_view, fallback_log, format_ctx_budget_chars, level_summary, omitted_context_strip,
    optimization_target_toggle, origins_panel, origins_toggle_button, packed_context_preview_panel,
    paste_recovery_banner, pre_send_redactions_panel, progress_view, quick_pills,
    render_parsed_code_preview, result_badge, result_card, secrets_banner, secrets_banner_for_ab,
    setup_card, should_show_token_tree, streaming_badge, structure_label, style_key,
    token_budget_pill, token_budget_popover_panel, token_tree_panel_for_state,
    token_tree_toggle_button, tokenizer_selector, truncation_banner,
};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, Div, IntoElement, ParentElement, Role, SharedString, Styled, Toggled, div,
    prelude::*, px,
};
use gpui_component::input::{Input, Textarea};
use promptlens_core::rules::find_structure;

pub(crate) const STACKED_BREAKPOINT: f32 = 960.0;
pub(crate) const STACKED_LEFT_HEIGHT: f32 = 440.0;
pub(crate) const STACKED_AB_BAR_EXTRA_HEIGHT: f32 = 100.0;
pub(crate) const STACKED_CONTEXT_CHECKLIST_MIN_H: f32 = 140.0;
pub(crate) const IMPROVE_BANNERS_MAX_H: f32 = 120.0;
pub(crate) const RESULT_WRAPPER_MIN_H: f32 = 240.0;
const RIGHT_COLUMN_PY: f32 = 14.0;
const RIGHT_COLUMN_GAP: f32 = 10.0;

pub(crate) fn has_ab_models(s: &AppState) -> bool {
    s.effective_ab_single_model().is_some()
}

pub(crate) fn show_ab_toggle(has_two: bool, ab_active: bool) -> bool {
    has_two || ab_active
}

pub(crate) fn show_ab_pair_bar(has_two: bool, ab_panel_open: bool, ab_active: bool) -> bool {
    (has_two && ab_panel_open) || ab_active
}

pub(crate) fn stacked_left_target_height(ab_bar_visible: bool) -> f32 {
    if ab_bar_visible {
        STACKED_LEFT_HEIGHT + STACKED_AB_BAR_EXTRA_HEIGHT
    } else {
        STACKED_LEFT_HEIGHT
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum StackedPhaseKind {
    #[default]
    Idle,
    Busy,
    Result,
    Failed,
}

impl StackedPhaseKind {
    pub(crate) fn from_state(
        phase: &Phase,
        has_visible_result: bool,
        ab_compare: Option<&crate::state::AbCompareState>,
    ) -> Self {
        if let Some(ab) = ab_compare {
            if ab.is_busy() {
                Self::Busy
            } else if matches!(ab.slot_a.phase, crate::state::AbSlotPhase::Failed { .. })
                && matches!(ab.slot_b.phase, crate::state::AbSlotPhase::Failed { .. })
            {
                Self::Failed
            } else {
                Self::Result
            }
        } else if phase.busy() {
            Self::Busy
        } else if matches!(phase, Phase::Failed { .. }) {
            Self::Failed
        } else if has_visible_result {
            Self::Result
        } else {
            Self::Idle
        }
    }
}

/// Limites de rolagem vertical do modo empilhado para reconciliação de auto-scroll.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StackedScrollBounds {
    pub offset_y: f32,
    pub max_offset_y: f32,
    pub target_height: f32,
}

/// Controla o auto-scroll do modo empilhado (`viewport_w < 960px`) para revelar o painel de
/// resultado sem sobrescrever a rolagem manual do usuário de volta ao composer.
#[derive(Debug, Default)]
pub(crate) struct StackedScrollTracker {
    last_gen: u64,
    last_kind: StackedPhaseKind,
    last_scroll_y: f32,
    manual_override: bool,
    pending_reveal: bool,
}

impl StackedScrollTracker {
    fn reveal_target_y(target_height: f32, max_offset_y: f32) -> f32 {
        let target = target_height.max(0.0);
        if max_offset_y > 0.0 {
            -(target.min(max_offset_y))
        } else {
            -target
        }
    }

    /// Reconcilia o estado de auto-scroll a cada frame.
    ///
    /// Retorna `(novo_offset_y_opcional, agendar_proximo_frame)`.
    pub(crate) fn reconcile(
        &mut self,
        stacked: bool,
        enhance_gen: u64,
        kind: StackedPhaseKind,
        result_changed: bool,
        bounds: StackedScrollBounds,
    ) -> (Option<f32>, bool) {
        let StackedScrollBounds {
            offset_y,
            max_offset_y,
            target_height,
        } = bounds;
        let gen_changed = enhance_gen != self.last_gen;
        let became_busy =
            kind == StackedPhaseKind::Busy && self.last_kind != StackedPhaseKind::Busy;
        let became_failed =
            kind == StackedPhaseKind::Failed && self.last_kind != StackedPhaseKind::Failed;
        let became_result =
            kind == StackedPhaseKind::Result && self.last_kind != StackedPhaseKind::Result;

        self.last_gen = enhance_gen;
        self.last_kind = kind;

        if !stacked {
            self.pending_reveal = false;
            self.last_scroll_y = offset_y;
            return (None, false);
        }

        let target_y = Self::reveal_target_y(target_height, max_offset_y);
        if offset_y > self.last_scroll_y + 1.0 && offset_y > target_y + 1.0 {
            self.manual_override = true;
            self.pending_reveal = false;
        }

        let reset_and_reveal =
            (gen_changed && kind != StackedPhaseKind::Idle) || became_busy || became_failed;
        let reveal_for_result =
            (result_changed && kind == StackedPhaseKind::Result) || became_result;

        if reset_and_reveal {
            self.manual_override = false;
            self.pending_reveal = true;
        } else if reveal_for_result && !self.manual_override {
            self.pending_reveal = true;
        }

        if self.pending_reveal {
            if max_offset_y <= 0.0 {
                self.last_scroll_y = offset_y;
                return (None, true);
            }
            self.pending_reveal = false;
            self.last_scroll_y = target_y;
            return (Some(target_y), false);
        }

        self.last_scroll_y = offset_y;
        (None, false)
    }

    pub(crate) fn mark_jump_to_composer(&mut self) -> f32 {
        self.manual_override = true;
        self.pending_reveal = false;
        self.last_scroll_y = 0.0;
        0.0
    }

    pub(crate) fn mark_jump_to_result(
        &mut self,
        max_offset_y: f32,
        target_height: f32,
    ) -> (f32, bool) {
        self.manual_override = false;
        let target_y = Self::reveal_target_y(target_height, max_offset_y);
        self.pending_reveal = max_offset_y <= 0.0;
        self.last_scroll_y = target_y;
        (target_y, self.pending_reveal)
    }
}

fn select_button(
    this: &PromptLens,
    ui: &Ui,
    id: &'static str,
    label: &'static str,
    value: String,
    pop: Pop,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(4.))
        .child(ui.micro(ui.l.t(label)).text_color(p.muted()))
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.border_control())
                .bg(p.card())
                .cursor_pointer()
                .hover(|d| d.bg(p.hover()))
                .focusable_ring(this.focus.get(id, cx), p)
                .child(ui.label(value).text_color(p.text()).truncate())
                .child(
                    div()
                        .text_size(px(TEXT_MICRO))
                        .text_color(p.muted())
                        .child("▾"),
                )
                .on_activate(cx, move |this, window, cx| this.open_pop(pop, window, cx)),
        )
}

fn options_row(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport_w: f32,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let style_label = if let Some(preset) = s.active_custom_style() {
        preset.name.clone()
    } else {
        let (style, _) = s.resolve_active_style_and_custom();
        ui.l.t(style_key(style)).to_string()
    };
    let output = match s.settings.output_language.as_str() {
        "en" => ui.l.t("ui.output_en"),
        "pt" => ui.l.t("ui.output_pt"),
        _ => ui.l.t("ui.output_auto"),
    };
    let structure = s
        .settings
        .structure_id
        .as_deref()
        .and_then(|id| find_structure(id, &s.structures))
        .map_or_else(
            || ui.l.t("ui.structure_none").to_string(),
            |st| structure_label(ui.l.lang(), &st.id, &st.label),
        );
    let cols = promptlens_platform::geometry::improve_option_cols(viewport_w);
    div()
        .grid()
        .grid_cols(cols)
        .gap(px(10.))
        .child(select_button(
            this,
            ui,
            "opt-style",
            "ui.style",
            style_label,
            Pop::Style,
            cx,
        ))
        .child(select_button(
            this,
            ui,
            "opt-context",
            "ui.context",
            level_summary(ui, s.level),
            Pop::Level,
            cx,
        ))
        .child(select_button(
            this,
            ui,
            "opt-output",
            "ui.output",
            output.to_string(),
            Pop::Output,
            cx,
        ))
        .child(select_button(
            this,
            ui,
            "opt-structure",
            "ui.structure",
            structure,
            Pop::Structure,
            cx,
        ))
}

fn filter_drawer(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let excludes = s.effective_exclude_patterns();
    let ignore_notice = if s.ignore_files.files.is_empty() {
        None
    } else {
        let files = s.ignore_files.files.join(", ");
        let count = s.ignore_files.rule_count;
        let text = if count == 1 {
            ui.l.f("ui.ignore_file_detected_one", &[("files", &files)])
        } else {
            ui.l.f(
                "ui.ignore_file_detected",
                &[("files", &files), ("count", &count.to_string())],
            )
        };
        Some(text)
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(14.))
        .py(px(8.))
        .border_b_1()
        .border_color(p.border())
        .bg(p.surface())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .children(excludes.into_iter().enumerate().map(|(i, pat)| {
                    let remove_pat = pat.clone();
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(7.))
                        .py(px(2.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(p.border_control())
                        .bg(p.card())
                        .child(ui.mono(pat, TEXT_MICRO).text_color(p.text()))
                        .child(
                            div()
                                .id(("rm-excl", i))
                                .px(px(2.))
                                .rounded(px(3.))
                                .cursor_pointer()
                                .text_size(px(TEXT_MICRO))
                                .text_color(p.muted())
                                .hover(move |d| d.bg(p.danger_tint()).text_color(p.danger()))
                                .focusable_ring(this.focus.get(format!("rm-excl:{i}"), cx), p)
                                .aria_label(ui.l.f("ui.remove_exclusion", &[("name", &remove_pat)]))
                                .child("×")
                                .on_activate(cx, move |this, _window, cx| {
                                    let prompt = this.composer_text(cx);
                                    let pat = remove_pat.clone();
                                    this.st.update(cx, |s, cx| {
                                        s.remove_exclude_pattern(&pat, prompt, cx)
                                    });
                                }),
                        )
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(170.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(p.border_control())
                        .bg(p.card())
                        .child(
                            Input::new(&this.inp.exclude_glob)
                                .appearance(false)
                                .bordered(false),
                        ),
                )
                .child(
                    ui.btn_ghost(
                        "restore-default-excludes",
                        ui.l.t("ui.restore_defaults"),
                        this.focus.get("restore-default-excludes", cx),
                    )
                    .text_color(p.primary())
                    .on_activate(cx, |this, _window, cx| {
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.restore_default_excludes(prompt, cx));
                    }),
                ),
        )
        .when_some(ignore_notice, |d, notice| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(ui.micro("ⓘ").text_color(p.muted()))
                    .child(ui.mono(notice, TEXT_MICRO).text_color(p.muted())),
            )
        })
}

fn context_checklist(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    stacked: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let used = s.context_tokens();
    let used_chars = s.context_chars();
    let budget = s.effective_context_budget();
    let secrets = s.active_context_secrets();
    let has_project = s.project.is_some();
    let has_payload = !s.context.is_empty() && !s.context_busy;
    let has_active_payload = !s.context_busy && s.active_context_count() > 0;
    let has_omitted = !s.omitted_context.is_empty();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .when(stacked, |d| d.min_h(px(STACKED_CONTEXT_CHECKLIST_MIN_H)))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .px(px(14.))
                .py(px(10.))
                .border_b_1()
                .border_color(p.border())
                .child(ui.label(ui.l.t("ui.project_context")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .when(has_project, |d| {
                            d.child(
                                div()
                                    .id("pin-file-btn")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(p.border_control())
                                    .bg(p.surface())
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.hover()))
                                    .focusable_ring(this.focus.get("pin-file-btn", cx), p)
                                    .child(ui.micro(ui.l.t("ui.pin_file")).text_color(p.text()))
                                    .on_activate(cx, |this, window, cx| {
                                        this.open_pop(Pop::PinFile, window, cx)
                                    }),
                            )
                            .child(
                                div()
                                    .id("toggle-filters-btn")
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .cursor_pointer()
                                    .when(this.filters_open, |d| {
                                        d.border_color(p.primary())
                                            .bg(p.primary_tint())
                                            .text_color(p.primary())
                                    })
                                    .when(!this.filters_open, |d| {
                                        d.border_color(p.border_control())
                                            .bg(p.surface())
                                            .text_color(p.text())
                                            .hover(move |s| s.bg(p.hover()))
                                    })
                                    .focusable_ring(this.focus.get("toggle-filters-btn", cx), p)
                                    .child(
                                        ui.micro(format!("▽ {}", ui.l.t("ui.filters"))).text_color(
                                            if this.filters_open {
                                                p.primary()
                                            } else {
                                                p.text()
                                            },
                                        ),
                                    )
                                    .on_activate(cx, |this, _window, cx| {
                                        this.filters_open = !this.filters_open;
                                        cx.notify();
                                    }),
                            )
                        })
                        .when(has_payload, |d| {
                            let active = this.preview_context_payload;
                            let label = if active {
                                ui.l.t("ui.hide_payload")
                            } else {
                                ui.l.t("ui.view_payload")
                            };
                            d.child(
                                div()
                                    .id("toggle-payload-preview-btn")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .cursor_pointer()
                                    .when(active, |d| {
                                        d.border_color(p.primary())
                                            .bg(p.primary_tint())
                                            .text_color(p.primary())
                                    })
                                    .when(!active, |d| {
                                        d.border_color(p.border_control())
                                            .bg(p.surface())
                                            .text_color(p.text())
                                            .hover(move |s| s.bg(p.hover()))
                                    })
                                    .focusable_ring(
                                        this.focus.get("toggle-payload-preview-btn", cx),
                                        p,
                                    )
                                    .child(ui.micro(label).text_color(if active {
                                        p.primary()
                                    } else {
                                        p.text()
                                    }))
                                    .on_activate(cx, |this, _window, cx| {
                                        this.preview_context_payload =
                                            !this.preview_context_payload;
                                        if this.preview_context_payload {
                                            let prompt = this.composer_text(cx);
                                            this.st.update(cx, |s, _| {
                                                let _ = s.record_previewed_origins(&prompt);
                                            });
                                        }
                                        cx.notify();
                                    }),
                            )
                        })
                        .when(has_active_payload, |d| {
                            d.child(
                                div()
                                    .id("workbench-copy-context-btn")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(p.border_control())
                                    .bg(p.surface())
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.hover()))
                                    .focusable_ring(
                                        this.focus.get("workbench-copy-context-btn", cx),
                                        p,
                                    )
                                    .child(
                                        ui.micro(copy_context_button_label(
                                            ui.l,
                                            s.context_export_format,
                                        ))
                                        .text_color(p.text()),
                                    )
                                    .on_activate(cx, |this, _window, cx| {
                                        this.copy_packed_context(cx);
                                    }),
                            )
                        })
                        .child(origins_toggle_button(
                            this,
                            ui,
                            "workbench-origins-btn",
                            s.origins_preview_open,
                            |this, _window, cx| {
                                let prompt = this.composer_text(cx);
                                this.st
                                    .update(cx, |s, cx| s.toggle_origins_preview(&prompt, cx));
                            },
                            cx,
                        ))
                        .when(secrets > 0, |d| {
                            let label = format!(
                                "⚠ {} ({})",
                                ui.l.f("ui.secrets_masked_n", &[("count", &secrets.to_string())],),
                                ui.l.t("ui.inspect")
                            );
                            d.child(
                                div()
                                    .id("toggle-presend-secrets-btn")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(RADIUS_SM))
                                    .border_1()
                                    .border_color(p.warning())
                                    .bg(p.warning_tint())
                                    .cursor_pointer()
                                    .focusable_ring(
                                        this.focus.get("toggle-presend-secrets-btn", cx),
                                        p,
                                    )
                                    .child(ui.micro(label).text_color(p.warning()))
                                    .on_activate(cx, |this, _window, cx| {
                                        this.inspect_pre_send_secrets =
                                            !this.inspect_pre_send_secrets;
                                        cx.notify();
                                    }),
                            )
                        })
                        .child(tokenizer_selector(this, ui, s, "workbench-ctx", cx))
                        .when(has_payload, |d| {
                            d.child(token_tree_toggle_button(
                                this,
                                ui,
                                "workbench-token-tree-btn",
                                cx,
                            ))
                        })
                        .child(token_budget_pill(
                            this,
                            ui,
                            "workbench-budget-btn",
                            format_ctx_budget_chars(ui.l, used, budget, used_chars),
                            used > 0 && used >= budget,
                            cx,
                        )),
                ),
        )
        .when(this.show_budget_popover, |d| {
            d.child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(p.border())
                    .child(token_budget_popover_panel(this, ui, s, "workbench", cx)),
            )
        })
        .when(
            should_show_token_tree(this.show_token_tree, has_payload),
            |d| {
                d.child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .border_b_1()
                        .border_color(p.border())
                        .child(token_tree_panel_for_state(
                            this,
                            ui,
                            s,
                            "workbench-token-tree",
                            cx,
                        )),
                )
            },
        )
        .when(this.filters_open && has_project, |d| {
            d.child(filter_drawer(this, ui, s, cx))
        })
        .when(this.inspect_pre_send_secrets && secrets > 0, |d| {
            d.child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(p.border())
                    .child(pre_send_redactions_panel(
                        ui,
                        s,
                        "workbench-presend-secrets",
                        120.0,
                    )),
            )
        })
        .when(s.origins_preview_open, |d| {
            let prompt = this.composer_text(cx);
            let resolved = s.resolve_editor_instructions(&prompt);
            d.child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(p.border())
                    .child(origins_panel(
                        ui,
                        "workbench-origins-preview",
                        &resolved.origins,
                        180.0,
                    )),
            )
        })
        .when(this.preview_context_payload && has_payload, |d| {
            d.child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(p.border())
                    .child(packed_context_preview_panel(
                        this,
                        ui,
                        s,
                        "workbench-payload-preview",
                        200.0,
                        cx,
                    )),
            )
        })
        .when(has_omitted, |d| {
            d.child(omitted_context_strip(this, ui, s, cx))
        })
        .child(
            div()
                .id("context-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(6.))
                .flex()
                .flex_col()
                .when(s.context.is_empty(), |d| {
                    let text = if s.context_busy {
                        ui.l.t("ui.ctx_gathering")
                    } else {
                        ui.l.t("ui.ctx_empty")
                    };
                    d.child(div().p(px(10.)).child(ui.body_sm(text)))
                })
                .children(s.context.iter().enumerate().map(|(i, c)| {
                    let checked = !s.excluded.contains(&c.id);
                    let id = c.id.clone();
                    let preview_id = c.id.clone();
                    let is_previewed = this.preview_context_id.as_deref() == Some(c.id.as_str());
                    let pinned = c.pinned;
                    let openable =
                        matches!(c.kind.as_str(), "file" | "spec" | "rules") && s.project.is_some();
                    let open_label = c.label.clone();
                    let unpin_label = c.label.clone();
                    let trimmed = c.note.as_deref() == Some("trimmed");
                    let suffix = if trimmed {
                        ui.l.t("ui.truncated").to_string()
                    } else {
                        c.note.clone().unwrap_or_default()
                    };
                    let base = ui.l.f(
                        "ui.ctx_item_tokens",
                        &[
                            ("chars", &c.chars.to_string()),
                            ("tokens", &c.tokens.to_string()),
                        ],
                    );
                    let note = if suffix.is_empty() {
                        base
                    } else {
                        format!("{base}  {suffix}")
                    };
                    let row = ui
                        .menu_row(
                            ("ctx-row", i),
                            is_previewed,
                            this.focus.get(format!("ctx-row:{}", c.id), cx),
                        )
                        .role(Role::CheckBox)
                        .aria_toggled(Toggled::from(checked))
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .min_w_0()
                                .child(ui.checkbox_mark(checked))
                                .when(pinned, |d| {
                                    d.child(
                                        ui.micro(ui.l.t("ui.pinned_badge"))
                                            .text_color(p.primary())
                                            .flex_none(),
                                    )
                                })
                                .child(
                                    ui.mono(c.label.clone(), TEXT_SMALL)
                                        .text_color(if checked { p.text() } else { p.muted() })
                                        .truncate(),
                                )
                                .when(c.secrets_masked > 0, |d| {
                                    d.child(
                                        div()
                                            .px(px(5.))
                                            .py(px(1.))
                                            .rounded(px(RADIUS_SM))
                                            .border_1()
                                            .border_color(p.warning())
                                            .bg(p.warning_tint())
                                            .flex_none()
                                            .child(
                                                ui.mono(
                                                    format!("⚠ {}", c.secrets_masked),
                                                    TEXT_MICRO,
                                                )
                                                .text_color(p.warning()),
                                            ),
                                    )
                                })
                                .when(c.masked && c.secrets_masked == 0, |d| {
                                    d.child(ui.micro("●").text_color(p.warning()))
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(ui.mono(note, TEXT_MICRO).text_color(if trimmed {
                                    p.warning()
                                } else {
                                    p.muted()
                                }))
                                .child(
                                    ui.icon_btn(
                                        ("ctx-preview", i),
                                        if is_previewed { "◉" } else { "◎" },
                                        ui.l.t("ui.preview_context"),
                                        true,
                                        this.focus.get(format!("ctx-preview:{}", c.id), cx),
                                    )
                                    .when(is_previewed, |d| {
                                        d.bg(p.primary_tint()).text_color(p.primary())
                                    })
                                    .on_activate(
                                        cx,
                                        move |this, _w, cx| {
                                            cx.stop_propagation();
                                            if this.preview_context_id.as_deref()
                                                == Some(preview_id.as_str())
                                            {
                                                this.preview_context_id = None;
                                            } else {
                                                this.preview_context_id = Some(preview_id.clone());
                                            }
                                            cx.notify();
                                        },
                                    ),
                                )
                                .when(openable, |d| {
                                    d.child(
                                        ui.icon_btn(
                                            ("ctx-open", i),
                                            "↗",
                                            ui.l.t("ui.open_file"),
                                            true,
                                            this.focus.get(format!("ctx-open:{}", c.id), cx),
                                        )
                                        .on_activate(
                                            cx,
                                            move |this, _w, cx| {
                                                cx.stop_propagation();
                                                let label = open_label.clone();
                                                this.st.update(cx, |s, cx| {
                                                    s.open_context_file(label, cx)
                                                });
                                            },
                                        ),
                                    )
                                })
                                .when(pinned, |d| {
                                    d.child(
                                        ui.icon_btn_danger(
                                            ("ctx-unpin", i),
                                            "×",
                                            ui.l.t("ui.unpin_file"),
                                            this.focus.get(format!("ctx-unpin:{}", c.id), cx),
                                        )
                                        .on_activate(
                                            cx,
                                            move |this, _w, cx| {
                                                cx.stop_propagation();
                                                let prompt = this.composer_text(cx);
                                                let label = unpin_label.clone();
                                                this.st.update(cx, |s, cx| {
                                                    s.unpin_context_item(&label, prompt, cx)
                                                });
                                            },
                                        ),
                                    )
                                }),
                        )
                        .on_activate(cx, move |this, _window, cx| {
                            let id = id.clone();
                            let prompt = this.composer_text(cx);
                            this.st
                                .update(cx, |s, cx| s.toggle_context(&id, prompt, cx));
                        });
                    div().flex().flex_col().child(row).when(is_previewed, |d| {
                        let preview = this.cached_item_code_preview(&c.id, &c.content);
                        d.child(
                            div()
                                .px(px(8.))
                                .pb(px(6.))
                                .child(render_parsed_code_preview(
                                    ui,
                                    ("ctx-preview-pane", i),
                                    &preview,
                                    180.0,
                                )),
                        )
                    })
                })),
        )
        .when(s.context.len() > 9, |d| {
            d.child(
                div()
                    .px(px(14.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(p.border())
                    .child(ui.scroll_hint()),
            )
        })
}

fn ab_model_pair_bar(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let mode = s.ab_mode;
    let (model_a_id, model_b_id) = s.effective_ab_models();
    let single_model_id = s.effective_ab_single_model();
    let (label_a, label_b, blocker_key) = match mode {
        AbCompareMode::Models => {
            let a = s
                .ab_model_label(model_a_id.as_deref())
                .unwrap_or_else(|| ui.l.t("improve.ab_select_model").to_string());
            let b = s
                .ab_model_label(model_b_id.as_deref())
                .unwrap_or_else(|| ui.l.t("improve.ab_select_model").to_string());
            let blocker = (!(model_a_id.is_some() && model_b_id.is_some()))
                .then_some("improve.ab_need_two_models");
            (a, b, blocker)
        }
        AbCompareMode::Style => {
            let (style_a, style_b) = s.effective_ab_styles();
            let a = style_a
                .map(|st| ui.l.t(style_key(st)).to_string())
                .unwrap_or_else(|| ui.l.t("improve.ab_select_style").to_string());
            let b = style_b
                .map(|st| ui.l.t(style_key(st)).to_string())
                .unwrap_or_else(|| ui.l.t("improve.ab_select_style").to_string());
            let blocker = single_model_id
                .is_none()
                .then_some("improve.ab_need_one_model");
            (a, b, blocker)
        }
        AbCompareMode::Structure => {
            let (struct_a, struct_b) = s.effective_ab_structures();
            let a = struct_a
                .map(|st| structure_label(ui.l.lang(), &st.id, &st.label))
                .unwrap_or_else(|| ui.l.t("improve.ab_select_structure").to_string());
            let b = struct_b
                .map(|st| structure_label(ui.l.lang(), &st.id, &st.label))
                .unwrap_or_else(|| ui.l.t("improve.ab_select_structure").to_string());
            let blocker = single_model_id
                .is_none()
                .then_some("improve.ab_need_one_model");
            (a, b, blocker)
        }
    };
    let can_compare = s.can_start_ab_compare();
    let active_model_pill = (mode != AbCompareMode::Models).then(|| {
        let model_name = s
            .ab_model_label(single_model_id.as_deref())
            .unwrap_or_else(|| ui.l.t("improve.ab_select_model").to_string());
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.surface())
            .min_w_0()
            .child(
                div()
                    .size(px(6.))
                    .rounded(px(RADIUS_FULL))
                    .bg(p.primary())
                    .flex_none(),
            )
            .child(
                ui.mono(model_name, TEXT_MICRO)
                    .text_color(p.text2())
                    .min_w_0()
                    .truncate(),
            )
    });

    let axis_btn = |id: &'static str, label_key: &'static str, target: AbCompareMode| {
        let active = mode == target;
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
            .on_activate(cx, move |this, _window, cx| {
                this.st.update(cx, |s, cx| s.set_ab_mode(target, cx));
            })
    };

    let slot_btn = |id: &'static str, prefix_key: &'static str, value: String, pop: Pop| {
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border_control())
            .bg(p.surface())
            .cursor_pointer()
            .hover(move |d| d.bg(p.hover()))
            .focusable_ring(this.focus.get(id, cx), p)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .min_w_0()
                    .child(
                        ui.micro(format!("{}:", ui.l.t(prefix_key)))
                            .text_color(p.muted())
                            .flex_none(),
                    )
                    .child(ui.label(value).text_color(p.text()).min_w_0().truncate()),
            )
            .child(ui.micro("▾").text_color(p.muted()).flex_none())
            .on_activate(cx, move |this, window, cx| this.open_pop(pop, window, cx))
    };

    ui.card()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(10.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.))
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
                        .child(axis_btn(
                            "ab-axis-models",
                            "improve.ab_mode_models",
                            AbCompareMode::Models,
                        ))
                        .child(axis_btn(
                            "ab-axis-style",
                            "improve.ab_mode_style",
                            AbCompareMode::Style,
                        ))
                        .child(axis_btn(
                            "ab-axis-structure",
                            "improve.ab_mode_structure",
                            AbCompareMode::Structure,
                        )),
                )
                .children(active_model_pill),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(slot_btn(
                    "ab-model-a",
                    "improve.ab_slot_a",
                    label_a,
                    Pop::AbModelA,
                ))
                .child(ui.micro("vs").text_color(p.muted()).flex_none())
                .child(slot_btn(
                    "ab-model-b",
                    "improve.ab_slot_b",
                    label_b,
                    Pop::AbModelB,
                )),
        )
        .child({
            let preset_label = s
                .ab_assertions_case_id
                .as_deref()
                .and_then(|id| s.eval_cases.iter().find(|c| c.id == id))
                .map(|c| {
                    if c.name.trim().is_empty() {
                        c.request.trim().to_string()
                    } else {
                        c.name.trim().to_string()
                    }
                })
                .unwrap_or_else(|| {
                    if s.ab_assertions.is_empty() {
                        ui.l.t("improve.ab_assertions_none").to_string()
                    } else {
                        ui.l.f(
                            "improve.ab_assertions_custom",
                            &[("count", &s.ab_assertions.assertion_count().to_string())],
                        )
                    }
                });
            let json_on = s.ab_assertions.must_be_json;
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
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .min_w_0()
                                .child(
                                    ui.micro(ui.l.t("improve.ab_assertions_label"))
                                        .text_color(p.muted())
                                        .flex_none(),
                                )
                                .child(
                                    div()
                                        .id("ab-assertion-case")
                                        .focusable_ring(this.focus.get("ab-assertion-case", cx), p)
                                        .cursor_pointer()
                                        .h(px(24.))
                                        .px(px(8.))
                                        .rounded(px(RADIUS_SM))
                                        .border_1()
                                        .border_color(p.border())
                                        .bg(p.surface())
                                        .hover(move |s| s.border_color(p.border_control()))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .min_w_0()
                                        .max_w(px(200.))
                                        .child(
                                            ui.micro(preset_label)
                                                .text_color(p.text())
                                                .min_w_0()
                                                .truncate(),
                                        )
                                        .child(ui.micro("▾").text_color(p.muted()).flex_none())
                                        .on_activate(cx, |this, window, cx| {
                                            this.open_pop(Pop::AbAssertionCase, window, cx)
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("ab-assert-json-toggle")
                                .focusable_ring(this.focus.get("ab-assert-json-toggle", cx), p)
                                .role(Role::CheckBox)
                                .aria_toggled(Toggled::from(json_on))
                                .cursor_pointer()
                                .h(px(24.))
                                .px(px(8.))
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(if json_on { p.primary() } else { p.border() })
                                .bg(if json_on {
                                    p.alpha(p.primary, 24)
                                } else {
                                    p.surface()
                                })
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .child(
                                    ui.micro(format!(
                                        "{} {}",
                                        if json_on { "☑" } else { "☐" },
                                        ui.l.t("rules.eval_out_json_label")
                                    ))
                                    .text_color(if json_on { p.primary() } else { p.text2() }),
                                )
                                .on_activate(cx, |this, _, cx| {
                                    this.st.update(cx, |s, cx| {
                                        let mut next = s.ab_assertions.clone();
                                        next.must_be_json = !next.must_be_json;
                                        s.set_ab_assertions(next, cx);
                                    });
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(140.))
                                .child(Input::new(&this.inp.ab_assert_contains)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(140.))
                                .gap(px(2.))
                                .child(
                                    ui.field_frame_state(this.ab_assert_forbidden_error.is_some())
                                        .child(crate::widgets::reveal_input(
                                            &this.inp.ab_assert_forbidden,
                                        ))
                                        .child(
                                            Textarea::new(&this.inp.ab_assert_forbidden)
                                                .aria_label(
                                                    ui.l.t("improve.ab_assert_forbidden_ph"),
                                                )
                                                .appearance(false)
                                                .bordered(false),
                                        ),
                                )
                                .when_some(this.ab_assert_forbidden_error.clone(), |d, err| {
                                    d.child(ui.field_error(err))
                                }),
                        )
                        .child(
                            div()
                                .w(px(100.))
                                .child(Input::new(&this.inp.ab_assert_max_chars)),
                        )
                        .child(
                            div()
                                .w(px(110.))
                                .child(Input::new(&this.inp.ab_assert_max_latency)),
                        ),
                )
        })
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .when_some(blocker_key, |d, key| {
                    d.child(ui.micro(ui.l.t(key)).text_color(p.muted()).min_w_0())
                })
                .child(
                    ui.btn_secondary_state(
                        "ab-compare-run",
                        format!("⇄  {}", ui.l.t("improve.ab_compare")),
                        can_compare,
                        this.focus.get("ab-compare-run", cx),
                    )
                    .when(blocker_key.is_none(), |b| b.w_full().justify_center())
                    .when(can_compare, |b| {
                        b.border_color(p.primary())
                            .text_color(p.primary())
                            .on_activate(cx, |this, _window, cx| this.start_ab_compare(cx))
                    }),
                ),
        )
}

fn left_column(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport_w: f32,
    stacked: bool,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let busy = s.phase.busy();
    let has_two = has_ab_models(s);
    let ab_active = s.ab_compare.is_some();
    let ab_toggle_visible = show_ab_toggle(has_two, ab_active);
    let ab_toggle_active = this.ab_panel_open || ab_active;
    let ab_bar_visible = show_ab_pair_bar(has_two, this.ab_panel_open, ab_active);
    let primary_action = if busy {
        ui.btn_secondary(
            "improve-cancel",
            ui.l.t("improve.cancel"),
            this.focus.get("improve-cancel", cx),
        )
        .on_activate(cx, |this, _window, cx| {
            this.st.update(cx, |s, cx| s.cancel_enhance(cx))
        })
        .into_any_element()
    } else if s.loaded && s.primary_model_line(ui.l.lang()).is_none() {
        ui.btn_primary(
            "improve",
            ui.l.t("ui.setup_configure"),
            Some("Enter"),
            this.focus.get("improve", cx),
        )
        .on_activate(cx, |this, window, cx| this.open_provider_setup(window, cx))
        .into_any_element()
    } else {
        ui.btn_primary(
            "improve",
            deepen::picked_name(this, ui, s).map_or_else(
                || ui.l.t("ui.improve"),
                |name| ui.l.f("ui.deepen_start", &[("name", &name)]).into(),
            ),
            Some("Enter"),
            this.focus.get("improve", cx),
        )
        .on_activate(cx, |this, window, cx| this.submit_composer(window, cx))
        .into_any_element()
    };
    div()
        .id("improve-left-col")
        .flex()
        .flex_col()
        .when(!stacked, |d| d.flex_1().h_full().overflow_y_scroll())
        .when(stacked, |d| d.flex_none().min_h(px(STACKED_LEFT_HEIGHT)))
        .min_w_0()
        .gap(px(12.))
        .p(px(20.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.original_idea")))
                .when(stacked, |d| {
                    d.child(
                        ui.btn_ghost(
                            "improve-jump-result",
                            format!("↓ {}", ui.l.t("ui.result")),
                            this.focus.get("improve-jump-result", cx),
                        )
                        .flex_none()
                        .on_activate(cx, |this, _window, cx| this.scroll_improve_to_result(cx)),
                    )
                }),
        )
        .child(composer_card(this, ui, s, cx))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(optimization_target_toggle(this, ui, s, cx))
                        .child(quick_pills(this, ui, s, cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .when(
                            !busy && !s.has_visible_result() && !s.undo.is_empty(),
                            |d| {
                                d.child(
                                    ui.btn_ghost(
                                        "composer-undo",
                                        format!("↶ {}", ui.l.t("ui.undo")),
                                        this.focus.get("composer-undo", cx),
                                    )
                                    .on_activate(cx, |this, _window, cx| this.undo_result(cx)),
                                )
                            },
                        )
                        .when(!busy, |d| {
                            let scope_open = this.pop == Some(Pop::Scope);
                            let has_draft = !this.composer_text(cx).trim().is_empty();
                            d.child(
                                ui.btn_secondary_state(
                                    "scope-panel-toggle",
                                    ui.l.t("ui.scope_btn"),
                                    has_draft,
                                    this.focus.get("scope-panel-toggle", cx),
                                )
                                .when(scope_open, |b| {
                                    b.border_color(p.primary())
                                        .bg(p.primary_tint())
                                        .text_color(p.primary())
                                })
                                .when(has_draft, |b| {
                                    b.on_activate(cx, |this, window, cx| {
                                        this.open_pop(Pop::Scope, window, cx);
                                    })
                                }),
                            )
                        })
                        .when(ab_toggle_visible, |d| {
                            d.child(
                                ui.btn_secondary(
                                    "ab-panel-toggle",
                                    format!("⇄ {}", ui.l.t("improve.ab_compare")),
                                    this.focus.get("ab-panel-toggle", cx),
                                )
                                .when(ab_toggle_active, |b| {
                                    b.border_color(p.primary())
                                        .bg(p.primary_tint())
                                        .text_color(p.primary())
                                })
                                .on_activate(
                                    cx,
                                    |this, _window, cx| {
                                        this.ab_panel_open = !this.ab_panel_open;
                                        cx.notify();
                                    },
                                ),
                            )
                        })
                        .when(s.phase.busy() || s.clarify.questions.is_empty(), |d| {
                            d.child(primary_action)
                        }),
                ),
        )
        .when(ab_bar_visible, |d| {
            d.child(ab_model_pair_bar(this, ui, s, cx))
        })
        .children(clarify::panel(this, ui, s, cx))
        .children(deepen::strip(this, ui, s, cx))
        .child(skills_mode_strip(this, ui, s, cx))
        .child(swarm_mode_strip(this, ui, s, cx))
        .child(options_row(this, ui, s, viewport_w, cx))
        .child(context_checklist(this, ui, s, stacked, cx))
}

/// Rótulo alinhado + linha de chips de modo para as faixas de Skills e Enxame no Melhorar.
fn mode_strip_row(ui: &Ui, label: SharedString) -> Div {
    div().flex().flex_wrap().items_center().gap(px(6.)).child(
        ui.micro(label)
            .w(px(58.))
            .flex_none()
            .text_color(ui.p.muted()),
    )
}

/// Seleção rápida do motor dinâmico de Skills no Melhorar (`Off`, `Manual`, `Combinado`, `Automático`).
fn skills_mode_strip(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> Div {
    use promptlens_core::skills::catalog::{PLAN, REVIEW, Skill, built_in};
    use promptlens_core::skills::enhance::SkillSelectionMode;

    let mode = &s.improve_skill_mode;
    let is_manual = matches!(mode, SkillSelectionMode::Manual(_));
    let is_combined = matches!(mode, SkillSelectionMode::Combined(_));
    let default_manual_id = this.areas.skills.selected_id().unwrap_or(PLAN).to_string();

    let mut row = mode_strip_row(ui, ui.l.t("ui.skills_improve_label"));
    for (key, glyph, label, next) in [
        (
            "improve-skill-off",
            "○",
            ui.l.t("ui.skills_gen_mode_off"),
            SkillSelectionMode::Off,
        ),
        (
            "improve-skill-manual",
            "⚡",
            ui.l.t("ui.skills_gen_mode_manual"),
            SkillSelectionMode::Manual(default_manual_id),
        ),
        (
            "improve-skill-combined",
            "⇄",
            ui.l.t("ui.skills_gen_mode_combined"),
            SkillSelectionMode::Combined(vec![PLAN.into(), REVIEW.into()]),
        ),
        (
            "improve-skill-auto",
            "✦",
            ui.l.t("ui.skills_gen_mode_auto"),
            SkillSelectionMode::Auto,
        ),
    ] {
        let active = std::mem::discriminant(mode) == std::mem::discriminant(&next);
        row = row.child(
            area::chip(ui, key, glyph, label, active, this.focus.get(key, cx)).on_activate(
                cx,
                move |this, _, cx| {
                    if !active {
                        let next = next.clone();
                        this.st.update(cx, |s, cx| {
                            s.improve_skill_mode = next;
                            cx.notify();
                        });
                    }
                },
            ),
        );
    }

    if !is_manual && !is_combined {
        return row;
    }

    // Só coleta o catálogo quando o seletor de skills está visível.
    let catalog: Vec<(String, String)> = s
        .agents()
        .map(|hub| {
            hub.catalog(|c| {
                built_in()
                    .iter()
                    .chain(c.imported().iter())
                    .filter(|sk: &&Skill| sk.usable_for_prompt())
                    .map(|sk| (sk.id.clone(), sk.title(ui.l.lang()).to_string()))
                    .collect()
            })
        })
        .unwrap_or_else(|| {
            built_in()
                .iter()
                .map(|sk| (sk.id.clone(), sk.title(ui.l.lang()).to_string()))
                .collect()
        });

    let mut picker = div().flex().flex_wrap().items_center().gap(px(4.));
    for (id, title) in catalog {
        let active = match mode {
            SkillSelectionMode::Manual(cur) => cur == &id,
            SkillSelectionMode::Combined(list) => list.iter().any(|x| x == &id),
            _ => false,
        };
        let key = format!("improve-skill-pick:{id}");
        let focus = this.focus.get(key.clone(), cx);
        picker = picker.child(
            area::chip(
                ui,
                SharedString::from(key),
                if active { "✓" } else { "+" },
                title,
                active,
                focus,
            )
            .on_activate(cx, move |this, _, cx| {
                let id = id.clone();
                this.st.update(cx, |s, cx| {
                    match &mut s.improve_skill_mode {
                        SkillSelectionMode::Manual(cur) => cur.clone_from(&id),
                        SkillSelectionMode::Combined(list) => {
                            if let Some(pos) = list.iter().position(|x| x == &id) {
                                if list.len() > 1 {
                                    list.remove(pos);
                                }
                            } else {
                                list.push(id);
                            }
                        }
                        _ => {}
                    }
                    cx.notify();
                });
            }),
        );
    }
    div().flex().flex_col().gap(px(6.)).child(row).child(picker)
}

/// Alterna um modelo de Enxame no modo Combinado sem permitir esvaziar a seleção.
pub(crate) fn toggle_combined_swarm(
    ids: &mut Vec<promptlens_core::swarm::SwarmTemplateId>,
    id: promptlens_core::swarm::SwarmTemplateId,
) {
    if let Some(pos) = ids.iter().position(|item| *item == id) {
        if ids.len() > 1 {
            ids.remove(pos);
        }
    } else {
        ids.push(id);
    }
}

/// Seleção rápida do Enxame no Melhorar, independente da faixa de Skills.
fn swarm_mode_strip(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> Div {
    use crate::views::swarm::{template_glyph, template_title_key};
    use promptlens_core::swarm::{SwarmSelectionMode, SwarmTemplateId};

    let l = ui.l;
    let mode = &s.improve_swarm_mode;
    // Trocar entre Manual e Combinado mantém o que já estava escolhido.
    let picked = match mode {
        SwarmSelectionMode::Manual(id) => vec![*id],
        SwarmSelectionMode::Combined(ids) if !ids.is_empty() => ids.clone(),
        _ => vec![this.areas.swarm.draft().template],
    };
    let mut row = mode_strip_row(ui, l.t("ui.swarm_improve_label"));
    for (key, glyph, label, next) in [
        (
            "improve-swarm-off",
            "○",
            l.t("ui.swarm_mode_off"),
            SwarmSelectionMode::Off,
        ),
        (
            "improve-swarm-manual",
            "⚡",
            l.t("ui.swarm_mode_manual"),
            SwarmSelectionMode::Manual(picked[0]),
        ),
        (
            "improve-swarm-combined",
            "⇄",
            l.t("ui.swarm_mode_combined"),
            SwarmSelectionMode::Combined(picked),
        ),
        (
            "improve-swarm-auto",
            "✦",
            l.t("ui.swarm_mode_auto"),
            SwarmSelectionMode::Auto,
        ),
    ] {
        let active = std::mem::discriminant(mode) == std::mem::discriminant(&next);
        row = row.child(
            area::chip(ui, key, glyph, label, active, this.focus.get(key, cx)).on_activate(
                cx,
                move |this, _, cx| {
                    if !active {
                        let next = next.clone();
                        this.st.update(cx, |s, cx| {
                            s.improve_swarm_mode = next;
                            cx.notify();
                        });
                    }
                },
            ),
        );
    }
    if matches!(mode, SwarmSelectionMode::Off | SwarmSelectionMode::Auto) {
        return row;
    }

    let mut picker = div().flex().flex_wrap().items_center().gap(px(4.));
    for id in SwarmTemplateId::ALL {
        let active = match mode {
            SwarmSelectionMode::Manual(current) => *current == id,
            SwarmSelectionMode::Combined(ids) => ids.contains(&id),
            _ => false,
        };
        let key = format!("improve-swarm-pick:{}", id.as_str());
        picker = picker.child(
            area::chip(
                ui,
                SharedString::from(key.clone()),
                if active { "✓" } else { template_glyph(id) },
                l.t(template_title_key(id)),
                active,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                this.st.update(cx, |s, cx| {
                    match &mut s.improve_swarm_mode {
                        SwarmSelectionMode::Manual(current) => *current = id,
                        SwarmSelectionMode::Combined(ids) => toggle_combined_swarm(ids, id),
                        _ => {}
                    }
                    cx.notify();
                });
            }),
        );
    }
    div().flex().flex_col().gap(px(6.)).child(row).child(picker)
}

pub(crate) mod clarify;
pub(crate) mod comparison;
mod deepen;
pub(crate) mod fidelity;
pub(crate) mod scope;

pub(crate) fn right_pane_width(viewport_w: f32, stacked: bool) -> f32 {
    let content_w = (viewport_w - SIDEBAR_WIDTH).max(0.0);
    if stacked { content_w } else { content_w / 2.0 }
}

fn right_column(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    stacked: bool,
    pane_w: f32,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let has_result = s.has_visible_result();
    let mut banners: Vec<AnyElement> = Vec::new();
    if let Some(banner) = paste_recovery_banner(this, ui, s, cx) {
        banners.push(banner);
    }
    if s.ab_compare.is_none() && !s.phase.busy() && has_result {
        banners.extend(
            [
                truncation_banner(this, ui, s, cx),
                dropped_attachments_banner(this, ui, s, cx),
                secrets_banner(this, ui, s, cx),
                fallback_log(this, ui, s, cx),
            ]
            .into_iter()
            .flatten(),
        );
        banners.extend(fidelity::panel(this, ui, s, cx));
    }
    let body: AnyElement = if let Some(ab) = &s.ab_compare {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .children(secrets_banner_for_ab(this, ui, ab, cx))
            .child(comparison::ab_panel(this, ui, ab, pane_w, cx))
            .into_any_element()
    } else if s.phase.busy() {
        progress_view(this, ui, s, true, cx)
    } else if has_result {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(
                        ui.btn_secondary(
                            "compare",
                            if this.comparing {
                                ui.l.t("ui.result")
                            } else {
                                ui.l.t("ui.compare")
                            },
                            this.focus.get("compare", cx),
                        )
                        .on_activate(cx, |this, _, cx| {
                            this.toggle_comparing(cx);
                        }),
                    )
                    .child(
                        ui.btn_ghost(
                            "save-result-quick",
                            ui.l.t("ui.save_quick_prompt"),
                            this.focus.get("save-result-quick", cx),
                        )
                        .on_activate(cx, |this, window, cx| {
                            this.commit_draft(cx);
                            let Some(text) =
                                this.st.read(cx).result.as_ref().map(|r| r.text.clone())
                            else {
                                return;
                            };
                            this.set_tab(crate::state::Tab::Quick, window, cx);
                            this.edit_quick(None, None, Some(text), window, cx);
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(RESULT_WRAPPER_MIN_H))
                    .child(if this.comparing {
                        comparison::panel(this, ui, s, pane_w, cx)
                    } else {
                        result_card(this, ui, s, cx)
                    }),
            )
            .into_any_element()
    } else if let Phase::Failed {
        message,
        primary_class,
        failed_profile_id,
    } = &s.phase
    {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .child(failure_view(
                this,
                ui,
                message,
                *primary_class,
                failed_profile_id.as_deref(),
                cx,
            ))
            .into_any_element()
    } else if s.loaded && s.primary_model_line(ui.l.lang()).is_none() {
        div()
            .flex()
            .flex_1()
            .flex_col()
            .justify_center()
            .child(setup_card(this, ui, s, "improve", cx))
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_1()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border())
            .child(ui.text(ui.l.t("ui.result_empty")).text_color(p.text2()))
            .child(ui.body_sm(ui.l.t("ui.result_hint")).text_color(p.muted()))
            .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .when(!stacked, |d| d.flex_1().h_full().border_l_1())
        .when(stacked, |d| d.flex_none().min_h(px(560.)).border_t_1())
        .min_w_0()
        .gap(px(RIGHT_COLUMN_GAP))
        .px(px(20.))
        .py(px(RIGHT_COLUMN_PY))
        .border_color(p.border())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.headline_md(ui.l.t("ui.result")).flex_none())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap(px(8.))
                        .children(if s.phase.busy() {
                            streaming_badge(ui, s)
                        } else if has_result {
                            result_badge(ui, s)
                        } else {
                            None
                        })
                        .when(has_result, |d| {
                            d.child(
                                ui.btn_ghost(
                                    "regenerate",
                                    format!("↻ {}", ui.l.t("ui.regenerate")),
                                    this.focus.get("regenerate", cx),
                                )
                                .flex_none()
                                .on_activate(cx, |this, _window, cx| this.regenerate(cx)),
                            )
                        })
                        .when(stacked, |d| {
                            d.child(
                                ui.btn_ghost(
                                    "improve-jump-composer",
                                    format!("↑ {}", ui.l.t("ui.original_idea")),
                                    this.focus.get("improve-jump-composer", cx),
                                )
                                .flex_none()
                                .on_activate(cx, |this, _window, cx| {
                                    this.scroll_improve_to_composer(cx)
                                }),
                            )
                        }),
                ),
        )
        .when(!banners.is_empty(), |d| {
            d.child(
                div()
                    .id("improve-result-banners")
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(8.))
                    .max_h(px(IMPROVE_BANNERS_MAX_H))
                    .overflow_y_scroll()
                    .children(banners),
            )
        })
        .child(body)
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(6.))
                .pt(px(8.))
                .border_t_1()
                .border_color(p.border())
                .child(ui.micro(ui.l.t("ui.paste_hint")).text_color(p.muted()))
                .child(delivery_bar(
                    this,
                    ui,
                    !s.is_enhance_or_ab_busy() && this.has_delivery_text(cx),
                    cx,
                )),
        )
}
pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    viewport_w: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let stacked = viewport_w < STACKED_BREAKPOINT;
    let pane_w = right_pane_width(viewport_w, stacked);
    if stacked {
        crate::widgets::reveal_scroll(
            div().id("improve-stacked-scroll").flex_1().min_h_0(),
            &this.improve_scroll,
            div()
                .flex()
                .flex_col()
                .child(left_column(this, ui, s, viewport_w, true, cx))
                .child(right_column(this, ui, s, true, pane_w, cx)),
        )
        .into_any_element()
    } else {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(left_column(this, ui, s, viewport_w, false, cx))
            .child(right_column(this, ui, s, false, pane_w, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        IMPROVE_BANNERS_MAX_H, RESULT_WRAPPER_MIN_H, RIGHT_COLUMN_GAP, RIGHT_COLUMN_PY,
        STACKED_AB_BAR_EXTRA_HEIGHT, STACKED_CONTEXT_CHECKLIST_MIN_H, STACKED_LEFT_HEIGHT,
        StackedPhaseKind, StackedScrollBounds, StackedScrollTracker, comparison, right_pane_width,
        show_ab_pair_bar, show_ab_toggle, stacked_left_target_height,
    };
    use crate::state::Phase;
    use crate::theme::{TITLEBAR_HEIGHT, WORKBENCH_MIN_SIZE};

    #[test]
    fn right_pane_width_triggers_vertical_diff_stack_at_960px_and_side_by_side_at_520px_pane() {
        // 960px Workbench (two columns): (960 - 200) / 2 = 380px < 520px -> stacked
        let w_960 = right_pane_width(960.0, false);
        assert_eq!(w_960, 380.0);
        assert!(comparison::should_stack_sides(w_960));

        // 1080px Workbench (two columns): (1080 - 200) / 2 = 440px < 520px -> stacked
        let w_1080 = right_pane_width(1080.0, false);
        assert_eq!(w_1080, 440.0);
        assert!(comparison::should_stack_sides(w_1080));

        // 1240px Workbench (two columns): (1240 - 200) / 2 = 520px -> side-by-side
        let w_1240 = right_pane_width(1240.0, false);
        assert_eq!(w_1240, 520.0);
        assert!(!comparison::should_stack_sides(w_1240));

        // 840px Workbench (single stacked column): 840 - 200 = 640px >= 520px -> side-by-side
        let w_840 = right_pane_width(840.0, true);
        assert_eq!(w_840, 640.0);
        assert!(!comparison::should_stack_sides(w_840));
    }

    #[test]
    fn improve_right_column_retains_at_least_160px_result_scroll_at_960x600_with_all_banners() {
        let content_h = WORKBENCH_MIN_SIZE.1 - TITLEBAR_HEIGHT;
        let column_py = RIGHT_COLUMN_PY * 2.0;
        let header = 28.0;
        let delivery_footer = 62.0;
        let column_gaps = RIGHT_COLUMN_GAP * 3.0;
        let action_row = 28.0;
        let body_gap = 8.0;

        let wrapper_h = content_h
            - column_py
            - header
            - IMPROVE_BANNERS_MAX_H
            - delivery_footer
            - column_gaps
            - action_row
            - body_gap;
        assert!(
            wrapper_h >= RESULT_WRAPPER_MIN_H,
            "result wrapper height {wrapper_h}px < {RESULT_WRAPPER_MIN_H}px floor"
        );

        let card_head = 28.0;
        let card_gaps = 14.0;
        let followup_bar = 38.0;
        let result_scroll_h = wrapper_h - card_head - card_gaps - followup_bar;
        assert!(
            result_scroll_h >= 160.0,
            "result-scroll remaining height {result_scroll_h}px < 160px floor"
        );
    }

    #[test]
    fn stacked_left_column_leaves_right_header_peek_in_minimum_viewport() {
        let content_h = WORKBENCH_MIN_SIZE.1 - TITLEBAR_HEIGHT;
        let peek = content_h - STACKED_LEFT_HEIGHT;
        assert!(
            peek >= 100.0,
            "stacked right_column peek {peek}px should clearly show the Result header"
        );
    }

    #[test]
    fn stacked_tracker_reveals_on_busy_result_and_failure_and_respects_manual_scroll() {
        let mut tracker = StackedScrollTracker::default();
        let max_y = 440.0;
        let bounds = |offset_y: f32| StackedScrollBounds {
            offset_y,
            max_offset_y: max_y,
            target_height: STACKED_LEFT_HEIGHT,
        };

        // Initial idle state does not scroll.
        assert_eq!(
            tracker.reconcile(true, 0, StackedPhaseKind::Idle, false, bounds(0.0)),
            (None, false)
        );

        // Starting an enhancement (busy) reveals right_column.
        assert_eq!(
            tracker.reconcile(true, 1, StackedPhaseKind::Busy, false, bounds(0.0)),
            (Some(-STACKED_LEFT_HEIGHT), false)
        );

        // Result arriving while still following does not snap back if already at right_column,
        // and reveals right_column cleanly.
        assert_eq!(
            tracker.reconcile(
                true,
                1,
                StackedPhaseKind::Result,
                true,
                bounds(-STACKED_LEFT_HEIGHT),
            ),
            (Some(-STACKED_LEFT_HEIGHT), false)
        );

        // User manually scrolls up to edit the composer: must not snap back on subsequent renders.
        assert_eq!(
            tracker.reconcile(true, 1, StackedPhaseKind::Result, false, bounds(-120.0)),
            (None, false)
        );
        assert_eq!(
            tracker.reconcile(true, 1, StackedPhaseKind::Result, false, bounds(0.0)),
            (None, false)
        );
        // Even if result_changed fires without a new generation, manual scroll is respected.
        assert_eq!(
            tracker.reconcile(true, 1, StackedPhaseKind::Result, true, bounds(0.0)),
            (None, false)
        );

        // Starting a new enhancement generation clears manual override and reveals right_column.
        assert_eq!(
            tracker.reconcile(true, 2, StackedPhaseKind::Busy, false, bounds(0.0)),
            (Some(-STACKED_LEFT_HEIGHT), false)
        );

        // User manually scrolls up while busy, then enhancement fails -> reveals failure_view.
        assert_eq!(
            tracker.reconcile(true, 2, StackedPhaseKind::Busy, false, bounds(0.0)),
            (None, false)
        );
        assert_eq!(
            tracker.reconcile(true, 2, StackedPhaseKind::Failed, false, bounds(0.0)),
            (Some(-STACKED_LEFT_HEIGHT), false)
        );

        // Jump to composer returns to 0.0 and prevents snap-back until next run.
        assert_eq!(tracker.mark_jump_to_composer(), 0.0);
        assert_eq!(
            tracker.reconcile(true, 2, StackedPhaseKind::Failed, false, bounds(0.0)),
            (None, false)
        );

        // Jump to result scrolls back to right_column.
        assert_eq!(
            tracker.mark_jump_to_result(max_y, STACKED_LEFT_HEIGHT),
            (-STACKED_LEFT_HEIGHT, false)
        );
    }

    #[test]
    fn stacked_tracker_defers_reveal_until_layout_computes_max_offset_and_skips_two_column() {
        let mut tracker = StackedScrollTracker::default();

        // Two-column mode never triggers stacked scrolling.
        assert_eq!(
            tracker.reconcile(
                false,
                1,
                StackedPhaseKind::Busy,
                false,
                StackedScrollBounds {
                    offset_y: 0.0,
                    max_offset_y: 440.0,
                    target_height: STACKED_LEFT_HEIGHT,
                },
            ),
            (None, false)
        );

        // In stacked mode with max_offset_y == 0 (pre-layout), defers reveal to next frame.
        assert_eq!(
            tracker.reconcile(
                true,
                2,
                StackedPhaseKind::Busy,
                false,
                StackedScrollBounds {
                    offset_y: 0.0,
                    max_offset_y: 0.0,
                    target_height: STACKED_LEFT_HEIGHT,
                },
            ),
            (None, true)
        );

        // Next frame once layout computes max_offset_y, applies clamped reveal offset.
        assert_eq!(
            tracker.reconcile(
                true,
                2,
                StackedPhaseKind::Busy,
                false,
                StackedScrollBounds {
                    offset_y: 0.0,
                    max_offset_y: 320.0,
                    target_height: STACKED_LEFT_HEIGHT,
                },
            ),
            (Some(-320.0), false)
        );

        // StackedPhaseKind classification covers all phases.
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::Idle, false, None),
            StackedPhaseKind::Idle
        );
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::Gathering, false, None),
            StackedPhaseKind::Busy
        );
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::Calling, true, None),
            StackedPhaseKind::Busy
        );
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::Done, true, None),
            StackedPhaseKind::Result
        );
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::failed("err"), false, None),
            StackedPhaseKind::Failed
        );
    }

    #[test]
    fn ab_disclosure_predicates_hide_single_model_and_reveal_on_toggle_or_active_compare() {
        // No enabled models and no active A/B compare: hide both toggle and pair bar.
        assert!(!show_ab_toggle(false, false));
        assert!(!show_ab_pair_bar(false, false, false));
        assert!(!show_ab_pair_bar(false, true, false));

        // Available A/B models: show toggle; pair bar follows ab_panel_open by default.
        assert!(show_ab_toggle(true, false));
        assert!(!show_ab_pair_bar(true, false, false));
        assert!(show_ab_pair_bar(true, true, false));

        // Active A/B comparison keeps pair bar visible even if ab_panel_open is false.
        assert!(show_ab_toggle(true, true));
        assert!(show_ab_pair_bar(true, false, true));
        assert!(show_ab_toggle(false, true));
        assert!(show_ab_pair_bar(false, false, true));
    }

    #[test]
    fn stacked_tracker_aligns_with_collapsed_and_expanded_ab_left_column_targets() {
        let collapsed_h = stacked_left_target_height(false);
        let expanded_h = stacked_left_target_height(true);
        assert_eq!(collapsed_h, STACKED_LEFT_HEIGHT);
        assert_eq!(
            expanded_h,
            STACKED_LEFT_HEIGHT + STACKED_AB_BAR_EXTRA_HEIGHT
        );
        const { assert!(STACKED_CONTEXT_CHECKLIST_MIN_H >= 140.0) };

        let mut tracker = StackedScrollTracker::default();
        let max_y = 620.0;

        // Auto-reveal with expanded A/B pair bar targets the expanded left_column height.
        assert_eq!(
            tracker.reconcile(
                true,
                1,
                StackedPhaseKind::Busy,
                false,
                StackedScrollBounds {
                    offset_y: 0.0,
                    max_offset_y: max_y,
                    target_height: expanded_h,
                },
            ),
            (Some(-expanded_h), false)
        );

        // Jump to result uses expanded target when A/B bar is open and collapsed target when closed.
        assert_eq!(
            tracker.mark_jump_to_result(max_y, expanded_h),
            (-expanded_h, false)
        );
        assert_eq!(
            tracker.mark_jump_to_result(max_y, collapsed_h),
            (-collapsed_h, false)
        );

        // Clamps to max_offset_y when scrollable range is smaller than expanded target.
        assert_eq!(
            tracker.mark_jump_to_result(480.0, expanded_h),
            (-480.0, false)
        );
    }

    #[test]
    fn stacked_phase_kind_classifies_ab_compare_states() {
        use crate::state::{
            AbCompareMode, AbCompareState, AbSlot, AbSlotId, AbSlotPhase, Enhanced, QuickSel,
        };
        use promptlens_core::context::CancellationToken;

        let make_ab = |phase_a: AbSlotPhase, phase_b: AbSlotPhase| AbCompareState {
            generation: 1,
            mode: AbCompareMode::Models,
            original_prompt: "Original".into(),
            sent_prompt: "Original".into(),
            slot_a: AbSlot {
                slot: AbSlotId::A,
                profile_id: "a".into(),
                label: "Model A".into(),
                variant_label: "Balanced".into(),
                quick: QuickSel::Auto,
                phase: phase_a,
                cancel: CancellationToken::new(),
            },
            slot_b: AbSlot {
                slot: AbSlotId::B,
                profile_id: "b".into(),
                label: "Model B".into(),
                variant_label: "Balanced".into(),
                quick: QuickSel::Auto,
                phase: phase_b,
                cancel: CancellationToken::new(),
            },
            adopted: None,
            secrets: 0,
            masked_labels: vec![],
            redactions: vec![],
            dropped_attachments: vec![],
            gather_cancel: CancellationToken::new(),
            prepared: None,
            context_block: None,
            assertions: promptlens_core::eval_structure::OutputAssertions::default(),
            origins: vec![],
            skill_label: None,
            swarm_label: None,
        };

        let done_slot = || AbSlotPhase::Done {
            enhanced: Box::new(Enhanced {
                text: "Improved".into(),
                original: "Original".into(),
                model: "Model A".into(),
                profile_id: Some("a".into()),
                ms: 250,
                bypassed: false,
                truncated: false,
                quick: QuickSel::Auto,
                fell_back: None,
                secrets: 0,
                masked_labels: vec![],
                redactions: vec![],
                notes: vec![],
                redacted_files: vec![],
                dropped_attachments: vec![],
            }),
            raw_model: Some("model-a".into()),
            assertion_report: None,
        };

        let ab_busy = make_ab(AbSlotPhase::Gathering, done_slot());
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::Idle, false, Some(&ab_busy)),
            StackedPhaseKind::Busy
        );

        let ab_both_failed = make_ab(AbSlotPhase::failed("err a"), AbSlotPhase::failed("err b"));
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::Idle, false, Some(&ab_both_failed)),
            StackedPhaseKind::Failed
        );

        let ab_partial = make_ab(done_slot(), AbSlotPhase::failed("err b"));
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::Idle, false, Some(&ab_partial)),
            StackedPhaseKind::Result
        );

        let ab_done = make_ab(done_slot(), done_slot());
        assert_eq!(
            StackedPhaseKind::from_state(&Phase::Idle, false, Some(&ab_done)),
            StackedPhaseKind::Result
        );
    }

    #[test]
    fn mode_strips_off_labels_are_localized() {
        use crate::i18n::{L, Lang};

        let pt = L(Lang::PtBr);
        assert_eq!(pt.t("ui.skills_gen_mode_off").as_ref(), "Desligado");
        assert_eq!(pt.t("ui.swarm_mode_off").as_ref(), "Desligado");

        let en = L(Lang::En);
        assert_eq!(en.t("ui.skills_gen_mode_off").as_ref(), "Off");
        assert_eq!(en.t("ui.swarm_mode_off").as_ref(), "Off");
    }

    #[test]
    fn toggle_combined_swarm_keeps_last_selected_template() {
        use super::toggle_combined_swarm;
        use promptlens_core::swarm::SwarmTemplateId::{Boost, SwarmParallelImpl, Teamwork};

        let mut ids = vec![SwarmParallelImpl];
        toggle_combined_swarm(&mut ids, SwarmParallelImpl);
        assert_eq!(ids, vec![SwarmParallelImpl]);

        toggle_combined_swarm(&mut ids, Boost);
        assert_eq!(ids, vec![SwarmParallelImpl, Boost]);

        toggle_combined_swarm(&mut ids, SwarmParallelImpl);
        assert_eq!(ids, vec![Boost]);

        toggle_combined_swarm(&mut ids, Boost);
        assert_eq!(ids, vec![Boost]);

        toggle_combined_swarm(&mut ids, Teamwork);
        assert_eq!(ids, vec![Boost, Teamwork]);
    }
}
