use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SecretsBannerData {
    pub(super) count: usize,
    pub(super) redactions: Vec<crate::engine::RedactionGroup>,
    pub(super) masked_labels: Vec<String>,
    pub(super) pre_send: bool,
}

pub(super) fn secrets_banner_data(s: &AppState) -> Option<SecretsBannerData> {
    if let Some(result) = s.result.as_ref() {
        if result.secrets == 0 {
            return None;
        }
        Some(SecretsBannerData {
            count: result.secrets,
            redactions: result.redactions.clone(),
            masked_labels: result.masked_labels.clone(),
            pre_send: false,
        })
    } else {
        let count = s.active_context_secrets();
        if count == 0 {
            return None;
        }
        Some(SecretsBannerData {
            count,
            redactions: s.active_context_redactions(),
            masked_labels: s.active_context_masked_labels(),
            pre_send: true,
        })
    }
}

pub(super) const BANNER_DETAIL_MAX_H: f32 = 96.0;

pub fn paste_recovery_banner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let reason = s.paste_recovery.as_ref()?;
    let p = ui.p;
    let message = reason.message(ui.l.lang());
    Some(
        div()
            .flex()
            .flex_wrap()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.danger())
            .bg(p.danger_tint())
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
                            .text_color(p.danger())
                            .child("!"),
                    )
                    .child(ui.label(message).text_color(p.text())),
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
                            "retry-paste-recovery",
                            ui.l.t("ui.paste_retry"),
                            this.focus.get("retry-paste-recovery", cx),
                        )
                        .flex_none()
                        .border_1()
                        .border_color(p.danger())
                        .bg(p.danger_tint())
                        .text_color(p.danger())
                        .on_activate(cx, |this, window, cx| this.paste_back(window, cx)),
                    )
                    .child(
                        ui.btn_secondary(
                            "copy-paste-recovery",
                            ui.l.t("ui.copy"),
                            this.focus.get("copy-paste-recovery", cx),
                        )
                        .flex_none()
                        .on_activate(cx, |this, window, cx| this.copy_delivery(window, cx)),
                    )
                    .child(
                        ui.btn_ghost(
                            "dismiss-paste-recovery",
                            ui.l.t("ui.dismiss_error"),
                            this.focus.get("dismiss-paste-recovery", cx),
                        )
                        .flex_none()
                        .on_activate(cx, |this, window, cx| {
                            this.dismiss_paste_recovery(window, cx)
                        }),
                    ),
            )
            .into_any_element(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DroppedBannerAction {
    Regenerate,
    SwitchModel,
    ConfigureModels,
}

pub(super) fn dropped_banner_action(
    dropped: &[crate::engine::DroppedAttachment],
    profiles: &[promptlens_core::presets::Profile],
) -> DroppedBannerAction {
    let has_model_unsupported_image = dropped.iter().any(|item| {
        matches!(
            item.reason,
            crate::engine::DroppedAttachmentReason::ModelUnsupportedImage
        )
    });
    if !has_model_unsupported_image {
        return DroppedBannerAction::Regenerate;
    }
    let has_vision_profile = profiles.iter().any(|profile| {
        promptlens_core::attachments::image_support(profile)
            != promptlens_core::attachments::ImageSupport::None
    });
    if has_vision_profile {
        DroppedBannerAction::SwitchModel
    } else {
        DroppedBannerAction::ConfigureModels
    }
}

pub fn dropped_attachments_banner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let result = s.result.as_ref()?;
    let lang = ui.l.lang();
    let summary = crate::engine::summarize_dropped_attachments(lang, &result.dropped_attachments)?;
    let p = ui.p;
    let action = dropped_banner_action(&result.dropped_attachments, &s.profiles);
    let inline_hint = (result.dropped_attachments.len() == 1)
        .then(|| result.dropped_attachments[0].reason.hint(lang));
    let detail: Option<AnyElement> = if this.inspect_dropped {
        Some(
            div()
                .id("dropped-attachments-detail")
                .max_h(px(BANNER_DETAIL_MAX_H))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.))
                .pt(px(6.))
                .border_t_1()
                .border_color(p.border())
                .children(result.dropped_attachments.iter().map(|item| {
                    let reason = item.reason.label(lang);
                    let hint = item.reason.hint(lang);
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.))
                                .child(
                                    ui.mono(item.path.clone(), TEXT_MICRO)
                                        .min_w_0()
                                        .truncate()
                                        .text_color(p.text2()),
                                )
                                .child(
                                    ui.mono(reason, TEXT_MICRO)
                                        .flex_none()
                                        .text_color(p.warning()),
                                ),
                        )
                        .child(ui.micro(hint).text_color(p.muted()))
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
            .gap(px(4.))
            .px(px(12.))
            .py(px(8.))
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
                                    .text_color(p.warning())
                                    .child(crate::icons::mark("⚠")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .gap(px(2.))
                                    .child(ui.label(summary).text_color(p.text()))
                                    .children(
                                        inline_hint
                                            .map(|hint| ui.micro(hint).text_color(p.muted())),
                                    ),
                            ),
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
                                    "inspect-dropped-attachments",
                                    ui.l.t("ui.attach_details"),
                                    this.focus.get("inspect-dropped-attachments", cx),
                                )
                                .flex_none()
                                .text_color(p.warning())
                                .on_activate(
                                    cx,
                                    |this, _window, cx| {
                                        this.inspect_dropped = !this.inspect_dropped;
                                        cx.notify();
                                    },
                                ),
                            )
                            .child(match action {
                                DroppedBannerAction::SwitchModel => ui
                                    .btn_ghost(
                                        "dropped-switch-model",
                                        format!("{} ▾", ui.l.t("ui.switch_model")),
                                        this.focus.get("dropped-switch-model", cx),
                                    )
                                    .flex_none()
                                    .border_1()
                                    .border_color(p.primary())
                                    .bg(p.primary_tint())
                                    .text_color(p.primary())
                                    .on_activate_at(cx, |this, anchor, window, cx| {
                                        this.open_pop_at(Pop::Model, anchor, window, cx);
                                    })
                                    .into_any_element(),
                                DroppedBannerAction::ConfigureModels => ui
                                    .btn_ghost(
                                        "dropped-configure-models",
                                        ui.l.t("ui.configure_models"),
                                        this.focus.get("dropped-configure-models", cx),
                                    )
                                    .flex_none()
                                    .border_1()
                                    .border_color(p.primary())
                                    .bg(p.primary_tint())
                                    .text_color(p.primary())
                                    .on_activate(cx, |this, window, cx| {
                                        this.open_workbench_at(Tab::Models, window, cx)
                                    })
                                    .into_any_element(),
                                DroppedBannerAction::Regenerate => ui
                                    .btn_ghost(
                                        "dropped-regenerate",
                                        ui.l.t("ui.regenerate"),
                                        this.focus.get("dropped-regenerate", cx),
                                    )
                                    .flex_none()
                                    .border_1()
                                    .border_color(p.warning())
                                    .bg(p.warning_tint())
                                    .text_color(p.warning())
                                    .on_activate(cx, |this, _window, cx| this.regenerate(cx))
                                    .into_any_element(),
                            }),
                    ),
            )
            .children(detail)
            .into_any_element(),
    )
}

pub fn secrets_banner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let data = secrets_banner_data(s)?;
    secrets_banner_from_data(
        this,
        ui,
        data.count,
        &data.redactions,
        &data.masked_labels,
        data.pre_send,
        false,
        cx,
    )
}

/// Banner de segredos mascarados durante uma comparação A/B ativa.
pub fn secrets_banner_for_ab(
    this: &PromptLens,
    ui: &Ui,
    ab: &crate::state::AbCompareState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    secrets_banner_from_data(
        this,
        ui,
        ab.secrets,
        &ab.redactions,
        &ab.masked_labels,
        false,
        false,
        cx,
    )
}

/// Versão compacta do banner de segredos para o Modo Mini (`380×320`).
pub fn secrets_banner_compact(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let data = secrets_banner_data(s)?;
    secrets_banner_from_data(
        this,
        ui,
        data.count,
        &data.redactions,
        &data.masked_labels,
        data.pre_send,
        true,
        cx,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "shares rendering between post-result, pre-send, compact, and A/B banners"
)]
pub(super) fn secrets_banner_from_data(
    this: &PromptLens,
    ui: &Ui,
    secrets: usize,
    redactions: &[crate::engine::RedactionGroup],
    masked_labels: &[String],
    pre_send: bool,
    compact: bool,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    if secrets == 0 {
        return None;
    }
    let p = ui.p;
    let count = secrets.to_string();
    let expanded = if pre_send {
        this.inspect_pre_send_secrets
    } else {
        this.inspect
    };
    let summary = if compact {
        ui.l.f("ui.secrets_banner_compact", &[("count", &count)])
    } else {
        let base_summary = ui.l.f("ui.secrets_banner", &[("count", &count)]);
        let label_summary = summarize_secret_labels(redactions);
        if label_summary.is_empty() {
            base_summary
        } else {
            format!("{base_summary} ({label_summary})")
        }
    };
    let detail: Option<AnyElement> = if expanded {
        if compact {
            let lang = ui.l.lang();
            let lines: Vec<String> = if !redactions.is_empty() {
                format_redaction_groups(redactions, lang)
                    .into_iter()
                    .map(|(source, entries)| format!("{source}: {entries}"))
                    .collect()
            } else if !masked_labels.is_empty() {
                vec![masked_labels.join(", ")]
            } else {
                vec![ui.l.t("ui.inspect_none").to_string()]
            };
            Some(
                div()
                    .id("mini-secrets-inspect")
                    .max_h(px(64.))
                    .overflow_y_scroll()
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(p.border())
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(
                        lines
                            .into_iter()
                            .map(|line| ui.mono(line, TEXT_MICRO).text_color(p.text2())),
                    )
                    .into_any_element(),
            )
        } else if !redactions.is_empty() {
            let lang = ui.l.lang();
            Some(
                div()
                    .id("secrets-banner-detail")
                    .max_h(px(BANNER_DETAIL_MAX_H))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(p.border())
                    .children(format_redaction_groups(redactions, lang).into_iter().map(
                        |(source, items)| {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    ui.micro(source)
                                        .text_color(p.text())
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(ui.mono(items, TEXT_MICRO).text_color(p.text2()))
                        },
                    ))
                    .into_any_element(),
            )
        } else {
            let names = if masked_labels.is_empty() {
                ui.l.t("ui.inspect_none").to_string()
            } else {
                masked_labels.join(", ")
            };
            Some(
                div()
                    .id("secrets-banner-detail")
                    .max_h(px(BANNER_DETAIL_MAX_H))
                    .overflow_y_scroll()
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(p.border())
                    .child(ui.mono(names, TEXT_MICRO).text_color(p.text2()))
                    .into_any_element(),
            )
        }
    } else {
        None
    };
    let pad_x = if compact { 8. } else { 12. };
    let pad_y = if compact { 4. } else { 8. };
    let row_gap = if compact { 6. } else { 8. };
    let icon_size = if compact { TEXT_MICRO } else { TEXT_SMALL };
    let btn_id = if compact {
        "mini-inspect-secrets"
    } else {
        "inspect-secrets"
    };
    let summary_el = if compact {
        ui.micro(summary).text_color(p.text()).min_w_0().truncate()
    } else {
        ui.label(summary).text_color(p.text())
    };

    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .px(px(pad_x))
            .py(px(pad_y))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.warning())
            .bg(p.warning_tint())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(row_gap))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .gap(px(row_gap))
                            .child(
                                div()
                                    .text_size(px(icon_size))
                                    .text_color(p.warning())
                                    .child(crate::icons::mark("⚠")),
                            )
                            .child(summary_el),
                    )
                    .child(
                        ui.btn_ghost(btn_id, ui.l.t("ui.inspect"), this.focus.get(btn_id, cx))
                            .flex_none()
                            .when(compact, |b| {
                                b.px(px(6.)).py(px(1.)).text_size(px(TEXT_MICRO))
                            })
                            .text_color(p.warning())
                            .on_activate(cx, move |this, _window, cx| {
                                if pre_send {
                                    this.inspect_pre_send_secrets = !this.inspect_pre_send_secrets;
                                } else {
                                    this.inspect = !this.inspect;
                                }
                                cx.notify();
                            }),
                    ),
            )
            .children(detail)
            .into_any_element(),
    )
}

pub fn fallback_log(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    fallback_log_inner(this, ui, s, false, cx)
}

/// Versão compacta do log de fallback para o Modo Mini (`380×320`).
pub fn fallback_log_compact(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    fallback_log_inner(this, ui, s, true, cx)
}

pub(super) fn fallback_log_inner(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    compact: bool,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let (failed, to) = s.result.as_ref()?.fell_back.as_ref()?;
    let p = ui.p;
    let gap = if compact { 2. } else { 6. };
    let pad_x = if compact { 8. } else { 12. };
    let pad_y = if compact { 4. } else { 8. };
    let title: SharedString = if compact {
        ui.l.f("ui.fallback_compact", &[("to", to)]).into()
    } else {
        ui.l.t("ui.fallback_log")
    };
    let hops_label: SharedString = if failed.len() == 1 {
        ui.l.t("ui.fallback_hop_one")
    } else {
        ui.l.f("ui.fallback_hops", &[("count", &failed.len().to_string())])
            .into()
    };

    let header = if compact {
        let first_pid = failed.first().map(|l| l.profile_id.clone());
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(
                ui.micro(title)
                    .text_color(p.warning())
                    .font_weight(FontWeight::SEMIBOLD)
                    .min_w_0()
                    .truncate(),
            )
            .when_some(first_pid, |d, pid| {
                d.child(
                    ui.btn_ghost(
                        "fallback-edit-compact",
                        ui.l.t("ui.edit"),
                        this.focus.get("fallback-edit-compact", cx),
                    )
                    .px(px(6.))
                    .py(px(1.))
                    .text_size(px(TEXT_MICRO))
                    .line_height(px(14.))
                    .flex_none()
                    .on_activate(cx, move |this, window, cx| {
                        this.open_profile_modal_in_workbench(
                            Some(&pid),
                            ModalFocusTarget::Default,
                            window,
                            cx,
                        )
                    }),
                )
            })
    } else {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                ui.micro(title)
                    .text_color(p.warning())
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(ui.mono(hops_label, TEXT_MICRO).text_color(p.text2()))
    };

    let card = div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(gap))
        .px(px(pad_x))
        .py(px(pad_y))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border())
        .bg(p.card())
        .child(header);

    let total = failed.len();
    let card = if compact {
        let detail = failed
            .iter()
            .map(|line| {
                if line.reason.is_empty() {
                    format!("{} → {}", line.from, line.next_target)
                } else {
                    format!("{} ({}) → {}", line.from, line.reason, line.next_target)
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        card.when(!detail.is_empty(), |d| {
            d.child(
                ui.mono(detail, TEXT_MICRO)
                    .text_color(p.text2())
                    .min_w_0()
                    .truncate(),
            )
        })
    } else {
        card.child(
            div()
                .id("fallback-log-detail")
                .max_h(px(BANNER_DETAIL_MAX_H))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(p.border())
                .bg(p.surface())
                .children(failed.iter().enumerate().map(|(i, line)| {
                    let profile_id = line.profile_id.clone();
                    let is_final = i + 1 == total;
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(4.))
                        .when(i > 0, |row| row.border_t_1().border_color(p.border()))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.))
                                .min_w_0()
                                .child(
                                    ui.mono(format!("{:02}", i + 1), TEXT_MICRO)
                                        .text_color(p.muted()),
                                )
                                .child(ui.mono(line.from.clone(), TEXT_MICRO).text_color(p.text()))
                                .when(!line.reason.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .px(px(5.))
                                            .py(px(1.))
                                            .rounded(px(RADIUS_SM))
                                            .border_1()
                                            .border_color(p.border())
                                            .bg(p.card())
                                            .child(
                                                ui.mono(format!("({})", line.reason), TEXT_MICRO)
                                                    .text_color(p.warning()),
                                            ),
                                    )
                                })
                                .child(ui.mono("→", TEXT_MICRO).text_color(p.muted()))
                                .child(
                                    ui.mono(line.next_target.clone(), TEXT_MICRO)
                                        .text_color(if is_final { p.primary() } else { p.text() }),
                                ),
                        )
                        .child(
                            ui.btn_ghost(
                                ("fallback-edit", i),
                                ui.l.t("ui.edit"),
                                this.focus.get(format!("fallback-edit:{i}"), cx),
                            )
                            .px(px(6.))
                            .py(px(2.))
                            .text_size(px(TEXT_MICRO))
                            .line_height(px(14.))
                            .flex_none()
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    this.open_profile_modal_in_workbench(
                                        Some(&profile_id),
                                        ModalFocusTarget::Default,
                                        window,
                                        cx,
                                    )
                                },
                            ),
                        )
                })),
        )
    };

    Some(card.into_any_element())
}
