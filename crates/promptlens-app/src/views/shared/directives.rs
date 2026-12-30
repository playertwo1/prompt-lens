//! Badges compactos de diretivas ativas (Skills e Enxame) para Flutuante e Mini,
//! além dos popovers leves para alternar modo ou abrir a prévia de origens.

use super::*;
use crate::views::swarm::template_title_key;
use promptlens_core::skills::enhance::SkillSelectionMode;
use promptlens_core::swarm::{SwarmSelectionMode, SwarmTemplateId};

/// Rótulo compacto da badge de Skill ativa (`Skill: Planejar`, `Skill: Auto`, etc.), ou `None` em `Off`.
pub fn skill_directive_badge_label(l: L, s: &AppState) -> Option<String> {
    let value = match &s.improve_skill_mode {
        SkillSelectionMode::Off => return None,
        SkillSelectionMode::Auto => l.t("ui.skills_gen_mode_auto").to_string(),
        SkillSelectionMode::Manual(id) => {
            let trimmed = id.trim();
            s.prompt_skill_catalog()
                .into_iter()
                .find(|sk| sk.id == trimmed)
                .map(|sk| sk.title(l.lang()).to_string())
                .unwrap_or_else(|| trimmed.to_string())
        }
        SkillSelectionMode::Combined(ids) => {
            let catalog = s.prompt_skill_catalog();
            let mut unique: Vec<&str> = Vec::new();
            for raw in ids {
                let id = raw.trim();
                if !id.is_empty() && !unique.contains(&id) {
                    unique.push(id);
                }
            }
            if unique.is_empty() {
                l.t("ui.skills_gen_mode_combined").to_string()
            } else {
                let first = catalog
                    .iter()
                    .find(|sk| sk.id == unique[0])
                    .map(|sk| sk.title(l.lang()).to_string())
                    .unwrap_or_else(|| unique[0].to_string());
                if unique.len() == 1 {
                    first
                } else {
                    format!("{first} +{}", unique.len() - 1)
                }
            }
        }
    };
    Some(l.f("ui.directive_badge_skill", &[("value", &value)]))
}

/// Rótulo compacto da badge de Enxame ativo (`Enxame: Automático`, `Swarm: Auto`, etc.), ou `None` em `Off`.
pub fn swarm_directive_badge_label(l: L, s: &AppState) -> Option<String> {
    let value = match &s.improve_swarm_mode {
        SwarmSelectionMode::Off => return None,
        SwarmSelectionMode::Auto => l.t("ui.swarm_mode_auto").to_string(),
        SwarmSelectionMode::Manual(id) => l.t(template_title_key(*id)).to_string(),
        SwarmSelectionMode::Combined(ids) => {
            let mut unique: Vec<SwarmTemplateId> = Vec::new();
            for id in ids {
                if !unique.contains(id) {
                    unique.push(*id);
                }
            }
            if unique.is_empty() {
                l.t("ui.swarm_mode_combined").to_string()
            } else {
                let first = l.t(template_title_key(unique[0])).to_string();
                if unique.len() == 1 {
                    first
                } else {
                    format!("{first} +{}", unique.len() - 1)
                }
            }
        }
    };
    Some(l.f("ui.directive_badge_swarm", &[("value", &value)]))
}

struct DirectiveChipSpec {
    body_id: &'static str,
    dismiss_id: &'static str,
    label: String,
    compact: bool,
    pop: Pop,
}

fn directive_chip(
    this: &PromptLens,
    ui: &Ui,
    spec: DirectiveChipSpec,
    on_dismiss: impl Fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>) + 'static,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let DirectiveChipSpec {
        body_id,
        dismiss_id,
        label,
        compact,
        pop,
    } = spec;
    let p = ui.p;
    let inspect_tip = ui.l.f("ui.directive_inspect_tip", &[("label", &label)]);
    let dismiss_tip = ui.l.f("ui.directive_dismiss_tip", &[("label", &label)]);
    let open = this.pop == Some(pop);
    let (px_body, py_chip) = if compact { (6., 2.) } else { (8., 3.) };

    div()
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.primary())
        .bg(p.primary_tint())
        .when(open, |d| d.shadow(focus_ring(p)))
        .child(
            div()
                .id(body_id)
                .flex()
                .items_center()
                .pl(px(px_body))
                .pr(px(4.))
                .py(px(py_chip))
                .cursor_pointer()
                .hover(|h| h.opacity(0.88))
                .focusable_ring(this.focus.get(body_id, cx), p)
                .aria_label(inspect_tip.clone())
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(inspect_tip.clone()).build(window, cx)
                })
                .child(
                    ui.mono(label, TEXT_MICRO)
                        .line_height(px(14.))
                        .text_color(p.primary()),
                )
                .on_activate(cx, move |this, window, cx| {
                    this.open_pop(pop, window, cx);
                }),
        )
        .child(
            div()
                .id(dismiss_id)
                .flex()
                .items_center()
                .justify_center()
                .pl(px(3.))
                .pr(px(px_body))
                .py(px(py_chip))
                .cursor_pointer()
                .text_size(px(TEXT_MICRO))
                .line_height(px(14.))
                .text_color(p.primary())
                .hover(move |h| h.text_color(p.text()))
                .focusable_ring(this.focus.get(dismiss_id, cx), p)
                .aria_label(dismiss_tip.clone())
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(dismiss_tip.clone()).build(window, cx)
                })
                .child("×")
                .on_activate(cx, on_dismiss),
        )
        .into_any_element()
}

/// Faixa compartilhada de badges de diretivas ativas para Flutuante e Mini.
/// Retorna `None` quando tanto Skills quanto Enxame estão em `Off`.
pub fn active_directive_badges(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    compact: bool,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    let skill_label = skill_directive_badge_label(ui.l, s);
    let swarm_label = swarm_directive_badge_label(ui.l, s);
    if skill_label.is_none() && swarm_label.is_none() {
        return None;
    }

    let mut row = div()
        .id(if compact {
            "mini-active-directives"
        } else {
            "floating-active-directives"
        })
        .flex()
        .flex_wrap()
        .flex_none()
        .items_center()
        .gap(px(if compact { 4. } else { 6. }));

    if let Some(label) = skill_label {
        row = row.child(directive_chip(
            this,
            ui,
            DirectiveChipSpec {
                body_id: if compact {
                    "mini-directive-skill"
                } else {
                    "floating-directive-skill"
                },
                dismiss_id: if compact {
                    "mini-directive-skill-dismiss"
                } else {
                    "floating-directive-skill-dismiss"
                },
                label,
                compact,
                pop: Pop::DirectiveSkill,
            },
            |this, _window, cx| {
                let prompt = this.composer_text(cx);
                this.st
                    .update(cx, |s, cx| s.clear_improve_skill_mode(&prompt, cx));
            },
            cx,
        ));
    }

    if let Some(label) = swarm_label {
        row = row.child(directive_chip(
            this,
            ui,
            DirectiveChipSpec {
                body_id: if compact {
                    "mini-directive-swarm"
                } else {
                    "floating-directive-swarm"
                },
                dismiss_id: if compact {
                    "mini-directive-swarm-dismiss"
                } else {
                    "floating-directive-swarm-dismiss"
                },
                label,
                compact,
                pop: Pop::DirectiveSwarm,
            },
            |this, _window, cx| {
                let prompt = this.composer_text(cx);
                this.st
                    .update(cx, |s, cx| s.clear_improve_swarm_mode(&prompt, cx));
            },
            cx,
        ));
    }

    Some(row.into_any_element())
}

/// Opções do popover leve de diretiva de Skill (`Off`, `Auto`, e cada skill utilizável).
pub(super) fn directive_skill_options(
    ui: &Ui,
    s: &AppState,
) -> Vec<(SharedString, SkillSelectionMode)> {
    let mut items = vec![
        (ui.l.t("ui.directive_mode_off"), SkillSelectionMode::Off),
        (ui.l.t("ui.skills_gen_mode_auto"), SkillSelectionMode::Auto),
    ];
    for skill in s
        .prompt_skill_catalog()
        .into_iter()
        .filter(|sk| sk.usable_for_prompt())
    {
        items.push((
            SharedString::from(skill.title(ui.l.lang()).to_string()),
            SkillSelectionMode::Manual(skill.id),
        ));
    }
    items
}

/// Opções do popover leve de diretiva de Enxame (`Off`, `Auto`, e cada modelo de enxame).
pub(super) fn directive_swarm_options(ui: &Ui) -> Vec<(SharedString, SwarmSelectionMode)> {
    let mut items = vec![
        (ui.l.t("ui.directive_mode_off"), SwarmSelectionMode::Off),
        (ui.l.t("ui.swarm_mode_auto"), SwarmSelectionMode::Auto),
    ];
    for id in SwarmTemplateId::ALL {
        items.push((
            ui.l.t(template_title_key(id)),
            SwarmSelectionMode::Manual(id),
        ));
    }
    items
}

pub(super) fn open_origins_from_directive_popover(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let prompt = this.composer_text(cx);
    this.close_pop(window, cx);
    this.st.update(cx, |s, cx| {
        s.origins_preview_open = true;
        let _ = s.record_previewed_origins(&prompt);
        cx.notify();
    });
    if this.st.read(cx).mode == Mode::Mini {
        this.set_mode(Mode::Floating, window, cx);
    }
}

pub(super) fn directive_skill_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let options = directive_skill_options(ui, s);
    let mut list_box = div()
        .id("pop-directive-skill-scroll")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(6.))
        .gap(px(2.));

    for (idx, (label, mode)) in options.into_iter().enumerate() {
        let active = s.improve_skill_mode == mode;
        let selected = this.pop_sel == idx;
        let key = format!("pop-directive-skill:{idx}");
        list_box = list_box.child(
            div()
                .id(SharedString::from(key.clone()))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .when(selected || active, |d| d.bg(p.hover()))
                .when(!selected && !active, |d| d.hover(move |h| h.bg(p.hover())))
                .focusable_ring(this.focus.get(key, cx), p)
                .child(
                    ui.body_sm(label)
                        .text_color(if active { p.primary() } else { p.text() }),
                )
                .when(active, |d| d.child(ui.micro("✓").text_color(p.primary())))
                .on_activate(cx, move |this, window, cx| {
                    let prompt = this.composer_text(cx);
                    let mode = mode.clone();
                    this.st
                        .update(cx, |s, cx| s.set_improve_skill_mode(mode, &prompt, cx));
                    this.close_pop(window, cx);
                }),
        );
    }

    let origins_key = "pop-directive-skill-origins";
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.directive_popover_skill_title"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(list_box)
        .child(
            div()
                .flex_none()
                .p(px(6.))
                .border_t_1()
                .border_color(p.border())
                .child(
                    div()
                        .id(origins_key)
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .hover(move |h| h.bg(p.hover()))
                        .focusable_ring(this.focus.get(origins_key, cx), p)
                        .child(
                            ui.micro(ui.l.t("ui.directive_open_origins"))
                                .text_color(p.primary()),
                        )
                        .on_activate(cx, open_origins_from_directive_popover),
                ),
        )
        .into_any_element()
}

pub(super) fn directive_swarm_popover(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    max_height: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let options = directive_swarm_options(ui);
    let mut list_box = div()
        .id("pop-directive-swarm-scroll")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(6.))
        .gap(px(2.));

    for (idx, (label, mode)) in options.into_iter().enumerate() {
        let active = s.improve_swarm_mode == mode;
        let selected = this.pop_sel == idx;
        let key = format!("pop-directive-swarm:{idx}");
        list_box = list_box.child(
            div()
                .id(SharedString::from(key.clone()))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(RADIUS_SM))
                .cursor_pointer()
                .when(selected || active, |d| d.bg(p.hover()))
                .when(!selected && !active, |d| d.hover(move |h| h.bg(p.hover())))
                .focusable_ring(this.focus.get(key, cx), p)
                .child(
                    ui.body_sm(label)
                        .text_color(if active { p.primary() } else { p.text() }),
                )
                .when(active, |d| d.child(ui.micro("✓").text_color(p.primary())))
                .on_activate(cx, move |this, window, cx| {
                    let prompt = this.composer_text(cx);
                    let mode = mode.clone();
                    this.st
                        .update(cx, |s, cx| s.set_improve_swarm_mode(mode, &prompt, cx));
                    this.close_pop(window, cx);
                }),
        );
    }

    let origins_key = "pop-directive-swarm-origins";
    ui.popover_surface()
        .w(px(width))
        .max_h(px(max_height))
        .flex()
        .flex_col()
        .child(popover_header(
            ui,
            ui.l.t("ui.directive_popover_swarm_title"),
            Some(ui.kbd("Esc").into_any_element()),
        ))
        .child(list_box)
        .child(
            div()
                .flex_none()
                .p(px(6.))
                .border_t_1()
                .border_color(p.border())
                .child(
                    div()
                        .id(origins_key)
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(RADIUS_SM))
                        .cursor_pointer()
                        .hover(move |h| h.bg(p.hover()))
                        .focusable_ring(this.focus.get(origins_key, cx), p)
                        .child(
                            ui.micro(ui.l.t("ui.directive_open_origins"))
                                .text_color(p.primary()),
                        )
                        .on_activate(cx, open_origins_from_directive_popover),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{L, Lang};
    use promptlens_core::skills::catalog::{PLAN, REVIEW};

    #[test]
    fn directive_badge_labels_return_none_when_off_and_format_active_modes() {
        let mut s = AppState::new();
        assert_eq!(skill_directive_badge_label(L(Lang::En), &s), None);
        assert_eq!(swarm_directive_badge_label(L(Lang::En), &s), None);

        s.improve_skill_mode = SkillSelectionMode::Manual(PLAN.to_string());
        s.improve_swarm_mode = SwarmSelectionMode::Auto;
        assert_eq!(
            skill_directive_badge_label(L(Lang::En), &s).as_deref(),
            Some("Skill: Plan")
        );
        assert_eq!(
            swarm_directive_badge_label(L(Lang::En), &s).as_deref(),
            Some("Swarm: Auto")
        );
        assert_eq!(
            swarm_directive_badge_label(L(Lang::PtBr), &s).as_deref(),
            Some("Enxame: Automático")
        );

        s.improve_skill_mode = SkillSelectionMode::Combined(vec![PLAN.into(), REVIEW.into()]);
        assert!(
            skill_directive_badge_label(L(Lang::En), &s)
                .unwrap()
                .contains("+1")
        );
    }
}
