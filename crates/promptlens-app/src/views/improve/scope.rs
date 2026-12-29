//! Prévia de ajuste de escopo (CPS26) exibida no popover compartilhado `Pop::Scope`.

use super::*;
use crate::state::AppState;
use crate::theme::{RADIUS_SM, TEXT_SMALL};
use crate::widgets::Ui;
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div, px};
use promptlens_core::scope::ScopeMode;
use promptlens_core::skills::export::DiffKind;

fn mode_label_key(mode: ScopeMode) -> &'static str {
    match mode {
        ScopeMode::Essencial => "ui.scope_mode_essencial",
        ScopeMode::Equilibrado => "ui.scope_mode_equilibrado",
        ScopeMode::Expandido => "ui.scope_mode_expandido",
        ScopeMode::Livre => "ui.scope_mode_livre",
    }
}

fn mode_desc_key(mode: ScopeMode) -> &'static str {
    match mode {
        ScopeMode::Essencial => "ui.scope_mode_essencial_desc",
        ScopeMode::Equilibrado => "ui.scope_mode_equilibrado_desc",
        ScopeMode::Expandido => "ui.scope_mode_expandido_desc",
        ScopeMode::Livre => "ui.scope_mode_livre_desc",
    }
}

fn parts_row(ui: &Ui, label_key: &'static str, items: &[String], warn: bool) -> AnyElement {
    let p = ui.p;
    let body = if items.is_empty() {
        ui.micro(ui.l.t("ui.scope_none"))
            .text_color(p.muted())
            .into_any_element()
    } else {
        ui.body_sm(items.join(" · "))
            .text_color(if warn { p.warning() } else { p.text() })
            .into_any_element()
    };
    div()
        .flex()
        .items_baseline()
        .gap(px(6.))
        .child(
            ui.micro(format!("{}:", ui.l.t(label_key)))
                .text_color(p.muted())
                .flex_none(),
        )
        .child(div().min_w_0().flex_1().child(body))
        .into_any_element()
}

pub(crate) fn panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    if s.phase.busy() {
        return None;
    }
    let preview = s.scope_preview.as_ref()?;
    let p = ui.p;
    let l = ui.l;
    let can_apply = preview.changed;
    let can_restore = preview.has_existing_scope;

    let mut diff_box = div()
        .id("scope-diff-list")
        .flex()
        .flex_col()
        .gap(px(2.))
        .max_h(px(160.))
        .overflow_y_scroll()
        .px(px(8.))
        .py(px(6.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.surface());

    if !preview.changed {
        let empty_key = if preview.is_short_continuation {
            "ui.scope_short_continuation"
        } else if preview.has_existing_scope {
            "ui.scope_already_applied"
        } else {
            "ui.scope_no_changes"
        };
        diff_box = diff_box.child(ui.body_sm(l.t(empty_key)).text_color(p.muted()));
    } else {
        let diff_lines = this.cached_line_diff(&preview.original, &preview.preview_text);
        for line in diff_lines.iter() {
            let (mark, color) = match line.kind {
                DiffKind::Same => (" ", p.text2()),
                DiffKind::Removed => ("−", p.danger()),
                DiffKind::Added => ("+", p.success()),
            };
            diff_box = diff_box.child(
                ui.mono(format!("{mark} {}", line.text), TEXT_SMALL)
                    .text_color(color),
            );
        }
    }

    let card = div()
        .id("scope-preview-panel")
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(8.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border_control())
        .bg(p.card())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.label(l.t("ui.scope_title")).text_color(p.text()))
                .child(ui.kbd("Esc")),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.))
                        .children(ScopeMode::ALL.into_iter().enumerate().map(|(i, mode)| {
                            ui.pill(
                                ("scope-mode", i),
                                l.t(mode_label_key(mode)),
                                preview.mode == mode,
                                this.focus.get(format!("scope-mode:{i}"), cx),
                            )
                            .on_activate(
                                cx,
                                move |this, _window, cx| {
                                    this.st.update(cx, |s, cx| s.select_scope_mode(mode, cx));
                                },
                            )
                        })),
                )
                .child(
                    ui.micro(l.t(mode_desc_key(preview.mode)))
                        .text_color(p.muted()),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(parts_row(
                    ui,
                    "ui.scope_requirements",
                    &preview.parts.requirements,
                    false,
                ))
                .child(parts_row(
                    ui,
                    "ui.scope_exclusions",
                    &preview.parts.exclusions,
                    true,
                ))
                .child(parts_row(
                    ui,
                    "ui.scope_suggestions",
                    &preview.parts.suggestions,
                    false,
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(ui.micro(l.t("ui.scope_diff")).text_color(p.muted()))
                .child(diff_box),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    ui.btn_primary_state(
                        "scope-apply",
                        l.t("ui.scope_apply"),
                        None,
                        can_apply,
                        this.focus.get("scope-apply", cx),
                    )
                    .when(can_apply, |b| {
                        b.on_activate(cx, |this, window, cx| {
                            this.st.update(cx, |s, cx| s.apply_scope_preview(cx));
                            this.close_pop(window, cx);
                            this.focus_composer(window, cx);
                        })
                    }),
                )
                .child(
                    ui.btn_secondary_state(
                        "scope-original",
                        l.t("ui.scope_original"),
                        can_restore,
                        this.focus.get("scope-original", cx),
                    )
                    .when(can_restore, |b| {
                        b.on_activate(cx, |this, window, cx| {
                            this.st.update(cx, |s, cx| s.restore_scope_original(cx));
                            this.close_pop(window, cx);
                            this.focus_composer(window, cx);
                        })
                    }),
                )
                .child(
                    ui.btn_ghost(
                        "scope-cancel",
                        l.t("ui.scope_cancel"),
                        this.focus.get("scope-cancel", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        this.close_pop(window, cx);
                        this.focus_composer(window, cx);
                    }),
                ),
        );

    Some(card.into_any_element())
}
