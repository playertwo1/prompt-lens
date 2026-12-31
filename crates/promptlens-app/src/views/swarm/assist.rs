//! "Qual modo usar?" (R2), avisos de fatias e contrato por worker (R3).

use super::logic;
use crate::app::PromptLens;
use crate::i18n::L;
use crate::theme::{RADIUS_MD, RADIUS_SM};
use crate::views::area;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{Context, Div, ParentElement, Styled, Window, div, px};
use gpui_component::input::Input;
use promptlens_core::swarm::SwarmTemplateId;
use promptlens_core::swarm::advisor::{
    Answers, GoalKind, Horizon, Mode, Nature, SliceWarning, Split, recommend_mode,
};
use promptlens_core::swarm::templates::WorkerSlice;

/// Respostas do painel "Qual modo usar?".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quiz {
    pub open: bool,
    pub split: Option<Split>,
    pub nature: Option<Nature>,
    pub horizon: Option<Horizon>,
    pub goal_kind: Option<GoalKind>,
}

impl Quiz {
    /// A quarta pergunta só aparece quando muda o resultado.
    pub fn needs_goal_kind(&self) -> bool {
        self.split == Some(Split::Independent)
            && self.nature == Some(Nature::Broad)
            && self.horizon.is_some_and(|h| h != Horizon::Days)
    }

    pub fn answers(&self) -> Option<Answers> {
        let goal_kind = if self.needs_goal_kind() {
            self.goal_kind?
        } else {
            GoalKind::Build
        };
        Some(Answers {
            split: self.split?,
            nature: self.nature?,
            horizon: self.horizon?,
            goal_kind,
        })
    }
}

/// Modelo do Criador para o modo recomendado. `None`: um agente basta.
pub fn template_of(mode: Mode) -> Option<SwarmTemplateId> {
    Some(match mode {
        Mode::SingleAgent => return None,
        Mode::Subagent => SwarmTemplateId::Subagents,
        Mode::Boost => SwarmTemplateId::Boost,
        Mode::SwarmParallelImpl => SwarmTemplateId::SwarmParallelImpl,
        Mode::SwarmInvestigation => SwarmTemplateId::SwarmInvestigation,
        Mode::SwarmTestRepair => SwarmTemplateId::SwarmTestRepair,
        Mode::Teamwork => SwarmTemplateId::Teamwork,
    })
}

/// Modelos que mostram os campos opcionais de cada fatia.
pub fn has_contract(id: SwarmTemplateId) -> bool {
    matches!(
        id,
        SwarmTemplateId::SwarmParallelImpl
            | SwarmTemplateId::SwarmCrossModel
            | SwarmTemplateId::SwarmTestRepair
    )
}

/// Texto de um aviso, citando as fatias (numeradas a partir de 1).
pub fn warning_text(l: L, warning: &SliceWarning, slices: &[WorkerSlice]) -> String {
    let owns = |i: usize| slices.get(i).map_or("", |s| s.owns.as_str());
    let n = |i: usize| (i + 1).to_string();
    match *warning {
        SliceWarning::SamePath { first, second } => l.f(
            "ui.swarm_warn_same",
            &[("a", &n(first)), ("b", &n(second)), ("path", owns(first))],
        ),
        SliceWarning::Nested { outer, inner } => l.f(
            "ui.swarm_warn_nested",
            &[
                ("a", &n(inner)),
                ("inner", owns(inner)),
                ("b", &n(outer)),
                ("outer", owns(outer)),
            ],
        ),
        SliceWarning::TooMany { count } => l.f("ui.swarm_warn_many", &[("n", &count.to_string())]),
    }
}

const CONTRACT_LABELS: [&str; 5] = [
    "ui.swarm_contract_name",
    "ui.swarm_contract_avoid",
    "ui.swarm_contract_depends",
    "ui.swarm_contract_done",
    "ui.swarm_contract_returns",
];

/// Exemplo de cada campo; é também o nome que o leitor de tela anuncia.
pub const CONTRACT_HINTS: [&str; 5] = [
    "ui.swarm_contract_name_hint",
    "ui.swarm_contract_avoid_hint",
    "ui.swarm_contract_depends_hint",
    "ui.swarm_contract_done_hint",
    "ui.swarm_contract_returns_hint",
];

pub fn contract_field(slice: &mut WorkerSlice, index: usize) -> &mut String {
    match index {
        0 => &mut slice.name,
        1 => &mut slice.avoid,
        2 => &mut slice.depends_on,
        3 => &mut slice.done_when,
        _ => &mut slice.returns,
    }
}

fn toggle_row(
    this: &mut PromptLens,
    index: usize,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let view = &mut this.areas.swarm;
    if view.contract_open == Some(index) {
        view.contract_open = None;
    } else if let Some(slice) = view.draft().slices.get(index) {
        let mut slice = slice.clone();
        view.contract_open = Some(index);
        for (field, input) in view.contract.clone().into_iter().enumerate() {
            let value = contract_field(&mut slice, field).clone();
            input.update(cx, |i, cx| i.set_value(value, window, cx));
        }
    }
    cx.notify();
}

fn disclosure(open: bool, text: &str) -> String {
    format!("{} {text}", if open { "▾" } else { "▸" })
}

#[allow(clippy::too_many_arguments)]
fn question<T: Copy + PartialEq + 'static>(
    this: &PromptLens,
    ui: &Ui,
    cx: &Context<PromptLens>,
    id: &'static str,
    label: &'static str,
    options: [(T, &'static str); 3],
    selected: Option<T>,
    set: fn(&mut Quiz, T),
) -> Div {
    let mut row = div().flex().flex_wrap().gap(px(8.));
    for (index, (value, text)) in options.into_iter().enumerate() {
        let key = format!("{id}:{index}");
        let active = selected == Some(value);
        row = row.child(
            area::chip(
                ui,
                super::element_id(key.clone()),
                if active { "●" } else { "○" },
                ui.l.t(text),
                active,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                set(&mut this.areas.swarm.quiz, value);
                cx.notify();
            }),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(ui.label(ui.l.t(label)).text_color(ui.p.text()))
        .child(row)
}

/// Painel recolhido por padrão; nunca troca o modelo sozinho.
pub fn advisor_panel(this: &PromptLens, ui: &Ui, lang: &str, cx: &Context<PromptLens>) -> Div {
    let l = ui.l;
    let quiz = this.areas.swarm.quiz;
    let mut panel = area::panel(ui).child(
        ui.btn_ghost(
            "swarm-advisor-toggle",
            disclosure(quiz.open, &l.t("ui.swarm_advisor_title")),
            this.focus.get("swarm-advisor-toggle", cx),
        )
        .on_activate(cx, |this, _, cx| {
            this.areas.swarm.quiz.open = !this.areas.swarm.quiz.open;
            cx.notify();
        }),
    );
    if !quiz.open {
        return panel;
    }
    panel = panel
        .child(question(
            this,
            ui,
            cx,
            "swarm-q-split",
            "ui.swarm_q_split",
            [
                (Split::Independent, "ui.swarm_q_independent"),
                (Split::Coupled, "ui.swarm_q_coupled"),
                (Split::SideTask, "ui.swarm_q_side"),
            ],
            quiz.split,
            |q, v| q.split = Some(v),
        ))
        .child(question(
            this,
            ui,
            cx,
            "swarm-q-nature",
            "ui.swarm_q_nature",
            [
                (Nature::Routine, "ui.swarm_q_routine"),
                (Nature::Hard, "ui.swarm_q_hard"),
                (Nature::Broad, "ui.swarm_q_broad"),
            ],
            quiz.nature,
            |q, v| q.nature = Some(v),
        ))
        .child(question(
            this,
            ui,
            cx,
            "swarm-q-horizon",
            "ui.swarm_q_horizon",
            [
                (Horizon::Minutes, "ui.swarm_q_minutes"),
                (Horizon::Hours, "ui.swarm_q_hours"),
                (Horizon::Days, "ui.swarm_q_days"),
            ],
            quiz.horizon,
            |q, v| q.horizon = Some(v),
        ));
    if quiz.needs_goal_kind() {
        panel = panel.child(question(
            this,
            ui,
            cx,
            "swarm-q-goal",
            "ui.swarm_q_goal",
            [
                (GoalKind::Build, "ui.swarm_q_build"),
                (GoalKind::Investigate, "ui.swarm_q_investigate"),
                (GoalKind::FixTests, "ui.swarm_q_fix"),
            ],
            quiz.goal_kind,
            |q, v| q.goal_kind = Some(v),
        ));
    }
    let Some(answers) = quiz.answers() else {
        return panel;
    };
    let advice = recommend_mode(answers);
    let template = template_of(advice.mode);
    let name = template.map_or_else(
        || l.t("ui.swarm_advisor_single").to_string(),
        |id| l.t(logic::template_title_key(id)).to_string(),
    );
    panel = panel
        .child(ui.title_md(l.f("ui.swarm_advisor_recommended", &[("name", &name)])))
        .child(ui.body_sm(advice.reason.text(lang)).text_color(ui.p.text()));
    for warning in advice.warnings {
        panel = panel.child(
            ui.body_sm(format!("⚠ {}", warning.text(lang)))
                .text_color(ui.p.warning()),
        );
    }
    match template {
        None => panel.child(super::muted(ui, l.t("ui.swarm_advisor_single_note"))),
        Some(id) => panel.child(
            div().flex().child(
                ui.btn_secondary(
                    "swarm-advisor-use",
                    l.t("ui.swarm_advisor_use"),
                    this.focus.get("swarm-advisor-use", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    super::set_mode(this, logic::GenMode::Manual, cx);
                    super::select_template(this, id, window, cx);
                }),
            ),
        ),
    }
}

/// Avisos e contrato por worker, sob o campo de fatias. `None` quando não há o que mostrar.
pub fn slices_extra(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Option<Div> {
    let l = ui.l;
    let p = ui.p;
    let view = &this.areas.swarm;
    let slices = &view.draft().slices;
    let warnings = view.slice_warnings();
    let contract = has_contract(view.draft().template) && !slices.is_empty();
    if warnings.is_empty() && !contract {
        return None;
    }
    let mut block = div().flex().flex_col().gap(px(4.));
    for warning in &warnings {
        block = block.child(
            ui.body_sm(format!("⚠ {}", warning_text(l, warning, slices)))
                .text_color(p.warning()),
        );
    }
    if !contract {
        return Some(block);
    }
    block = block.child(super::muted(ui, l.t("ui.swarm_contract_title")));
    for (index, slice) in slices.iter().enumerate() {
        let open = view.contract_open == Some(index);
        let key = format!("swarm-contract:{index}");
        let title = l.f(
            "ui.swarm_contract_row",
            &[("n", &(index + 1).to_string()), ("owns", &slice.owns)],
        );
        block = block.child(
            div().flex().child(
                ui.btn_ghost(
                    super::element_id(key.clone()),
                    disclosure(open, &title),
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    toggle_row(this, index, window, cx)
                }),
            ),
        );
        if open {
            let mut fields = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(8.))
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(p.border());
            for (input, label) in view.contract.iter().zip(CONTRACT_LABELS) {
                fields = fields.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(ui.label(l.t(label)).text_color(p.text()))
                        .child(
                            div()
                                .rounded(px(RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.surface())
                                .px(px(8.))
                                .py(px(4.))
                                .child(
                                    Input::new(input)
                                        .cleanable(false)
                                        .appearance(false)
                                        .bordered(false),
                                ),
                        ),
                );
            }
            block = block.child(fields);
        }
    }
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    fn quiz(split: Split, nature: Nature, horizon: Horizon) -> Quiz {
        Quiz {
            split: Some(split),
            nature: Some(nature),
            horizon: Some(horizon),
            ..Default::default()
        }
    }

    #[test]
    fn quarta_pergunta_so_quando_muda_o_resultado() {
        let asks = quiz(Split::Independent, Nature::Broad, Horizon::Hours);
        assert!(asks.needs_goal_kind());
        assert_eq!(asks.answers(), None);
        for other in [
            quiz(Split::Independent, Nature::Broad, Horizon::Days),
            quiz(Split::Coupled, Nature::Broad, Horizon::Hours),
            quiz(Split::SideTask, Nature::Broad, Horizon::Minutes),
            quiz(Split::Independent, Nature::Hard, Horizon::Hours),
        ] {
            assert!(!other.needs_goal_kind());
            assert!(other.answers().is_some());
        }
        assert!(!Quiz::default().needs_goal_kind());
        assert_eq!(Quiz::default().answers(), None);
    }

    #[test]
    fn mapa_de_modo_para_modelo() {
        assert_eq!(template_of(Mode::SingleAgent), None);
        for (mode, id) in [
            (Mode::Subagent, SwarmTemplateId::Subagents),
            (Mode::Boost, SwarmTemplateId::Boost),
            (Mode::Teamwork, SwarmTemplateId::Teamwork),
        ] {
            assert_eq!(template_of(mode), Some(id));
        }
        for mode in [
            Mode::SwarmParallelImpl,
            Mode::SwarmInvestigation,
            Mode::SwarmTestRepair,
        ] {
            assert_eq!(
                template_of(mode).map(SwarmTemplateId::as_str),
                Some(mode.wire_name())
            );
        }
    }

    #[test]
    fn avisos_citam_as_fatias() {
        let slices: Vec<WorkerSlice> = vec!["./src".into(), "src/a.rs".into()];
        let owners: Vec<String> = slices.iter().map(|s| s.owns.clone()).collect();
        let text = warning_text(
            L(Lang::En),
            &promptlens_core::swarm::advisor::slice_warnings(&owners)[0],
            &slices,
        );
        assert_eq!(text, "Slice 2 (src/a.rs) is inside slice 1 (./src).");
    }
}
