//! Chips compactos de diretivas ativas (Skills e Enxame) compartilhados entre Flutuante, Mini
//! e o painel A/B do Workbench (S4 / S5). Só renderizam quando pelo menos uma diretiva está ativa.

use super::*;
use promptlens_core::skills::enhance::SkillSelectionMode;
use promptlens_core::swarm::SwarmSelectionMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectiveBadgeKind {
    Skill,
    Swarm,
}

fn skill_mode_summary(ui: &Ui, s: &AppState) -> Option<String> {
    match &s.improve_skill_mode {
        SkillSelectionMode::Off => None,
        SkillSelectionMode::Auto => Some(ui.l.t("ui.directive_mode_auto").to_string()),
        SkillSelectionMode::Manual(id) => Some(id.clone()),
        SkillSelectionMode::Combined(ids) => {
            let count = ids.len().to_string();
            Some(ui.l.f("ui.directive_combined_count", &[("count", &count)]))
        }
    }
}

fn swarm_mode_summary(ui: &Ui, s: &AppState) -> Option<String> {
    match &s.improve_swarm_mode {
        SwarmSelectionMode::Off => None,
        SwarmSelectionMode::Auto => Some(ui.l.t("ui.directive_mode_auto").to_string()),
        SwarmSelectionMode::Manual(tid) => Some(tid.as_str().to_string()),
        SwarmSelectionMode::Combined(tids) => {
            let count = tids.len().to_string();
            Some(ui.l.f("ui.directive_combined_count", &[("count", &count)]))
        }
    }
}

/// Faixa compacta com badges de diretivas ativas (`Skill: ... ×`, `Swarm: ... ×`) e popover leve.
/// Retorna `None` quando ambas as diretivas estão `Off`, sem ocupar espaço extra.
pub fn active_directives_strip(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    id_prefix: &'static str,
    compact: bool,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let skill_summary = skill_mode_summary(ui, s);
    let swarm_summary = swarm_mode_summary(ui, s);
    if skill_summary.is_none() && swarm_summary.is_none() {
        return None;
    }

    let p = ui.p;
    let pad_x = if compact { 6. } else { 8. };
    let pad_y = if compact { 2. } else { 3. };
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(if compact { 4. } else { 6. }));

    if let Some(label) = skill_summary {
        let chip_text = ui.l.f("ui.directive_skill_prefix", &[("label", &label)]);
        let body_id = format!("{id_prefix}-directive-skill");
        let clear_id = format!("{id_prefix}-directive-skill-clear");
        let clear_tip = ui.l.t("ui.directive_clear_tip");
        let open = this.active_directive_popover == Some(DirectiveBadgeKind::Skill);
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(pad_x))
                .py(px(pad_y))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(if open { p.primary() } else { p.warning() })
                .bg(p.warning_tint())
                .child(
                    div()
                        .id(SharedString::from(body_id.clone()))
                        .cursor_pointer()
                        .focusable_ring(this.focus.get(body_id, cx), p)
                        .child(
                            ui.micro(chip_text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.warning()),
                        )
                        .on_activate(cx, |this, _, cx| {
                            this.active_directive_popover = if this.active_directive_popover
                                == Some(DirectiveBadgeKind::Skill)
                            {
                                None
                            } else {
                                Some(DirectiveBadgeKind::Skill)
                            };
                            cx.notify();
                        }),
                )
                .child(
                    div()
                        .id(SharedString::from(clear_id.clone()))
                        .px(px(3.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .focusable_ring(this.focus.get(clear_id, cx), p)
                        .aria_label(clear_tip.clone())
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(clear_tip.clone())
                                .build(window, cx)
                        })
                        .hover(move |h| h.bg(p.hover()))
                        .child(
                            ui.micro("×")
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.warning()),
                        )
                        .on_activate(cx, |this, _, cx| {
                            let prompt = this.composer_text(cx);
                            this.active_directive_popover = None;
                            this.st.update(cx, |s, cx| {
                                s.improve_skill_mode = SkillSelectionMode::Off;
                                let _ = s.record_previewed_origins(&prompt);
                                cx.notify();
                            });
                        }),
                ),
        );
    }

    if let Some(label) = swarm_summary {
        let chip_text = ui.l.f("ui.directive_swarm_prefix", &[("label", &label)]);
        let body_id = format!("{id_prefix}-directive-swarm");
        let clear_id = format!("{id_prefix}-directive-swarm-clear");
        let clear_tip = ui.l.t("ui.directive_clear_tip");
        let open = this.active_directive_popover == Some(DirectiveBadgeKind::Swarm);
        row = row.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(pad_x))
                .py(px(pad_y))
                .rounded(px(RADIUS_SM))
                .border_1()
                .border_color(if open { p.primary() } else { p.warning() })
                .bg(p.warning_tint())
                .child(
                    div()
                        .id(SharedString::from(body_id.clone()))
                        .cursor_pointer()
                        .focusable_ring(this.focus.get(body_id, cx), p)
                        .child(
                            ui.micro(chip_text)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.warning()),
                        )
                        .on_activate(cx, |this, _, cx| {
                            this.active_directive_popover = if this.active_directive_popover
                                == Some(DirectiveBadgeKind::Swarm)
                            {
                                None
                            } else {
                                Some(DirectiveBadgeKind::Swarm)
                            };
                            cx.notify();
                        }),
                )
                .child(
                    div()
                        .id(SharedString::from(clear_id.clone()))
                        .px(px(3.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .focusable_ring(this.focus.get(clear_id, cx), p)
                        .aria_label(clear_tip.clone())
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(clear_tip.clone())
                                .build(window, cx)
                        })
                        .hover(move |h| h.bg(p.hover()))
                        .child(
                            ui.micro("×")
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.warning()),
                        )
                        .on_activate(cx, |this, _, cx| {
                            let prompt = this.composer_text(cx);
                            this.active_directive_popover = None;
                            this.st.update(cx, |s, cx| {
                                s.improve_swarm_mode = SwarmSelectionMode::Off;
                                let _ = s.record_previewed_origins(&prompt);
                                cx.notify();
                            });
                        }),
                ),
        );
    }

    let popover = this.active_directive_popover.map(|kind| {
        let is_auto = match kind {
            DirectiveBadgeKind::Skill => matches!(s.improve_skill_mode, SkillSelectionMode::Auto),
            DirectiveBadgeKind::Swarm => matches!(s.improve_swarm_mode, SwarmSelectionMode::Auto),
        };
        let off_id = format!("{id_prefix}-directive-pop-off");
        let auto_id = format!("{id_prefix}-directive-pop-auto");
        let origins_id = format!("{id_prefix}-directive-pop-origins");
        let wb_id = format!("{id_prefix}-directive-pop-wb");
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(6.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.card())
            .child(
                ui.btn_ghost(
                    SharedString::from(off_id.clone()),
                    ui.l.t("ui.directive_mode_off"),
                    this.focus.get(off_id, cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    let prompt = this.composer_text(cx);
                    this.active_directive_popover = None;
                    this.st.update(cx, |s, cx| {
                        match kind {
                            DirectiveBadgeKind::Skill => {
                                s.improve_skill_mode = SkillSelectionMode::Off;
                            }
                            DirectiveBadgeKind::Swarm => {
                                s.improve_swarm_mode = SwarmSelectionMode::Off;
                            }
                        }
                        let _ = s.record_previewed_origins(&prompt);
                        cx.notify();
                    });
                }),
            )
            .child(
                ui.btn_secondary(
                    SharedString::from(auto_id.clone()),
                    ui.l.t("ui.directive_mode_auto"),
                    this.focus.get(auto_id, cx),
                )
                .when(is_auto, |b| {
                    b.border_color(p.primary())
                        .bg(p.primary_tint())
                        .text_color(p.primary())
                })
                .on_activate(cx, move |this, _, cx| {
                    let prompt = this.composer_text(cx);
                    this.active_directive_popover = None;
                    this.st.update(cx, |s, cx| {
                        match kind {
                            DirectiveBadgeKind::Skill => {
                                s.improve_skill_mode = SkillSelectionMode::Auto;
                            }
                            DirectiveBadgeKind::Swarm => {
                                s.improve_swarm_mode = SwarmSelectionMode::Auto;
                            }
                        }
                        let _ = s.record_previewed_origins(&prompt);
                        cx.notify();
                    });
                }),
            )
            .child(
                ui.btn_ghost(
                    SharedString::from(origins_id.clone()),
                    ui.l.t("ui.origins_view_action"),
                    this.focus.get(origins_id, cx),
                )
                .on_activate(cx, |this, _, cx| {
                    let prompt = this.composer_text(cx);
                    this.active_directive_popover = None;
                    this.st.update(cx, |s, cx| {
                        s.toggle_origins_preview(&prompt, cx);
                    });
                }),
            )
            .child(
                ui.btn_ghost(
                    SharedString::from(wb_id.clone()),
                    ui.l.t("ui.directive_open_workbench"),
                    this.focus.get(wb_id, cx),
                )
                .on_activate(cx, |this, window, cx| {
                    this.active_directive_popover = None;
                    this.open_workbench_at(Tab::Improve, window, cx);
                }),
            )
    });

    Some(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(4.))
            .child(row)
            .children(popover)
            .into_any_element(),
    )
}
