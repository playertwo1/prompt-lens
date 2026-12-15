//! Recuperação compartilhada para falhas (`ErrorClass`), usada tanto pela `failure_view`
//! (Workbench / Flutuante) quanto pela faixa de erro compacta do Modo Mini.

use crate::app::{ModalFocusTarget, Pop, PromptLens};
use crate::state::Tab;
use crate::theme::{RADIUS_MD, RADIUS_SM, TEXT_MICRO};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use promptlens_core::fallback::ErrorClass;

/// Ação de recuperação derivada de `Option<ErrorClass>` e do perfil que falhou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryActionKind {
    EditCredentials { failed_profile_id: Option<String> },
    IncreaseTimeout,
    SwitchModel,
    Retry,
}

/// Especificação ordenada de uma ação de recuperação para exibição em botões.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryAction {
    pub kind: RecoveryActionKind,
    pub primary: bool,
}

/// Mapeamento único de `Option<ErrorClass>` para a sequência de ações de recuperação.
///
/// A primeira ação é sempre a ação primária (usada também no Modo Mini).
pub fn recovery_actions_for_error(
    primary_class: Option<ErrorClass>,
    failed_profile_id: Option<&str>,
) -> Vec<RecoveryAction> {
    let failed_pid = failed_profile_id.map(str::to_string);
    match primary_class {
        Some(ErrorClass::Auth) => vec![
            RecoveryAction {
                kind: RecoveryActionKind::EditCredentials {
                    failed_profile_id: failed_pid,
                },
                primary: true,
            },
            RecoveryAction {
                kind: RecoveryActionKind::Retry,
                primary: false,
            },
            RecoveryAction {
                kind: RecoveryActionKind::SwitchModel,
                primary: false,
            },
        ],
        Some(ErrorClass::Timeout) => vec![
            RecoveryAction {
                kind: RecoveryActionKind::IncreaseTimeout,
                primary: true,
            },
            RecoveryAction {
                kind: RecoveryActionKind::Retry,
                primary: false,
            },
            RecoveryAction {
                kind: RecoveryActionKind::SwitchModel,
                primary: false,
            },
        ],
        Some(ErrorClass::RateLimited) => vec![
            RecoveryAction {
                kind: RecoveryActionKind::SwitchModel,
                primary: true,
            },
            RecoveryAction {
                kind: RecoveryActionKind::Retry,
                primary: false,
            },
        ],
        _ => vec![
            RecoveryAction {
                kind: RecoveryActionKind::Retry,
                primary: true,
            },
            RecoveryAction {
                kind: RecoveryActionKind::SwitchModel,
                primary: false,
            },
        ],
    }
}

fn recovery_action_button_meta(
    kind: &RecoveryActionKind,
    ui: &Ui,
) -> (&'static str, String, Option<&'static str>) {
    match kind {
        RecoveryActionKind::EditCredentials { .. } => (
            "edit-credentials",
            ui.l.t("ui.edit_credentials").to_string(),
            None,
        ),
        RecoveryActionKind::IncreaseTimeout => (
            "increase-timeout",
            ui.l.t("ui.increase_timeout").to_string(),
            None,
        ),
        RecoveryActionKind::SwitchModel => (
            "switch-model",
            format!("{} ▾", ui.l.t("ui.switch_model")),
            Some("Ctrl+Shift+R"),
        ),
        RecoveryActionKind::Retry => ("retry", ui.l.t("common.retry").to_string(), Some("Ctrl+R")),
    }
}

fn mini_action_id(kind: &RecoveryActionKind) -> &'static str {
    match kind {
        RecoveryActionKind::EditCredentials { .. } => "mini-err-edit-credentials",
        RecoveryActionKind::IncreaseTimeout => "mini-err-increase-timeout",
        RecoveryActionKind::SwitchModel => "mini-err-switch-model",
        RecoveryActionKind::Retry => "mini-err-retry",
    }
}

fn bind_recovery_callback(
    btn: gpui::Stateful<gpui::Div>,
    kind: RecoveryActionKind,
    anchored_model_popover: bool,
    cx: &Context<PromptLens>,
) -> AnyElement {
    match kind {
        RecoveryActionKind::EditCredentials { failed_profile_id } => btn
            .on_activate(cx, move |this, window, cx| {
                this.open_profile_modal_in_workbench(
                    failed_profile_id.as_deref(),
                    ModalFocusTarget::ApiKey,
                    window,
                    cx,
                )
            })
            .into_any_element(),
        RecoveryActionKind::IncreaseTimeout => btn
            .on_activate(cx, |this, window, cx| {
                this.open_timeout_settings(window, cx)
            })
            .into_any_element(),
        RecoveryActionKind::SwitchModel => {
            if anchored_model_popover {
                btn.on_activate_at(cx, |this, anchor, window, cx| {
                    if let Some(pos) = anchor {
                        this.open_pop_at(Pop::Model, pos, window, cx);
                    } else {
                        this.open_pop(Pop::Model, window, cx);
                    }
                })
                .into_any_element()
            } else {
                btn.on_activate(cx, |this, window, cx| this.open_pop(Pop::Model, window, cx))
                    .into_any_element()
            }
        }
        RecoveryActionKind::Retry => btn
            .on_activate(cx, |this, window, cx| this.enhance(window, cx))
            .into_any_element(),
    }
}

/// Renderiza os botões completos de recuperação para `failure_view`.
pub fn render_recovery_actions(
    this: &PromptLens,
    ui: &Ui,
    primary_class: Option<ErrorClass>,
    failed_profile_id: Option<&str>,
    cx: &Context<PromptLens>,
) -> Vec<AnyElement> {
    let p = ui.p;
    let model_open = this.pop == Some(Pop::Model);
    recovery_actions_for_error(primary_class, failed_profile_id)
        .into_iter()
        .map(|action| {
            let (id, label, shortcut) = recovery_action_button_meta(&action.kind, ui);
            let is_switch_model = matches!(action.kind, RecoveryActionKind::SwitchModel);
            let btn = if action.primary {
                ui.btn_primary(id, label, shortcut, this.focus.get(id, cx))
                    .flex_none()
            } else {
                let mut secondary = ui
                    .btn_secondary(id, label, this.focus.get(id, cx))
                    .flex_none();
                if let Some(kbd) = shortcut {
                    secondary = secondary.child(ui.kbd(kbd));
                }
                secondary.when(is_switch_model && model_open, |b| {
                    b.border_color(p.primary())
                })
            };
            bind_recovery_callback(btn, action.kind, true, cx)
        })
        .collect()
}

/// Renderiza o botão primário compacto de recuperação usado no Modo Mini.
pub fn render_mini_primary_recovery_action(
    this: &PromptLens,
    ui: &Ui,
    primary_class: Option<ErrorClass>,
    failed_profile_id: Option<&str>,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let action = recovery_actions_for_error(primary_class, failed_profile_id)
        .into_iter()
        .next()
        .unwrap_or(RecoveryAction {
            kind: RecoveryActionKind::Retry,
            primary: true,
        });
    let id = mini_action_id(&action.kind);
    let (_, label, _) = recovery_action_button_meta(&action.kind, ui);
    let btn = ui
        .btn_primary(id, label, None, this.focus.get(id, cx))
        .px(px(8.))
        .py(px(3.))
        .text_size(px(TEXT_MICRO))
        .line_height(px(14.))
        .flex_none();
    bind_recovery_callback(btn, action.kind, false, cx)
}

pub fn failure_view(
    this: &PromptLens,
    ui: &Ui,
    message: &str,
    primary_class: Option<ErrorClass>,
    failed_profile_id: Option<&str>,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let has_prev_result = this.st.read(cx).result.is_some();
    let mut lines = message.lines().map(str::trim).filter(|l| !l.is_empty());
    let primary = lines.next().unwrap_or(message).to_string();
    let attempts: Vec<String> = lines.map(str::to_string).collect();
    let full_error = message.to_string();
    let dismiss_label = if has_prev_result {
        ui.l.t("ui.back_to_result")
    } else {
        ui.l.t("ui.dismiss_error")
    };
    let actions = render_recovery_actions(this, ui, primary_class, failed_profile_id, cx);

    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.danger())
        .bg(p.danger_tint())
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
                        .child(ui.label("⚠").text_color(p.danger()))
                        .child(
                            ui.title_md(ui.l.t("ui.failed_title"))
                                .text_color(p.danger()),
                        ),
                )
                .child(
                    ui.btn_secondary(
                        "copy-error",
                        format!("⧉ {}", ui.l.t("ui.copy_error")),
                        this.focus.get("copy-error", cx),
                    )
                    .flex_none()
                    .on_activate(cx, move |this, _window, cx| {
                        this.copy_error(full_error.clone(), cx)
                    }),
                ),
        )
        .child(ui.body_sm(primary).text_color(p.text()))
        .when(!attempts.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(RADIUS_SM))
                    .border_1()
                    .border_color(p.border())
                    .bg(p.surface())
                    .overflow_hidden()
                    .children(attempts.into_iter().enumerate().map(|(i, line)| {
                        div()
                            .px(px(10.))
                            .py(px(6.))
                            .when(i > 0, |row| row.border_t_1().border_color(p.border()))
                            .child(ui.mono(line, TEXT_MICRO).text_color(p.text2()))
                    })),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .children(actions)
                .child(
                    ui.btn_secondary(
                        "dismiss-error",
                        dismiss_label,
                        this.focus.get("dismiss-error", cx),
                    )
                    .flex_none()
                    .on_activate(cx, |this, window, cx| this.dismiss_error(window, cx)),
                )
                .child(
                    ui.btn_ghost(
                        "configure-models",
                        ui.l.t("ui.configure_models"),
                        this.focus.get("configure-models", cx),
                    )
                    .ml_auto()
                    .flex_none()
                    .on_activate(cx, |this, window, cx| {
                        this.open_workbench_at(Tab::Models, window, cx)
                    }),
                ),
        )
        .into_any_element()
}
