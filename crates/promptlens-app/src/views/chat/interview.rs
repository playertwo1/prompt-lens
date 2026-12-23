//! Entrevista dentro da conversa: pergunta, decisões e proposta.

use super::model::{
    InterviewStep, InterviewView, at_cycle_limit, choice_key, confirm_label, impact_key,
    initial_choice, interview_step, options_of, percent,
};
use super::{area, eid, panels, step};
use crate::app::PromptLens;
use crate::markdown::render_block;
use crate::state::{Mode, Tab};
use crate::theme::{RADIUS_MD, TEXT_SMALL};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{Context, Div, ParentElement, Styled, Window, div, prelude::*, px};
use gpui_component::input::{Input, Textarea};
use promptlens_core::agent_chat::{Conversation, Turn, TurnState};
use promptlens_core::agent_hub::AgentHub;
use promptlens_core::providers::ChatRole;
use promptlens_core::skills::catalog::{BRAINSTORM, GRILL_ME, SkillResolution, built_in};
use promptlens_core::skills::export::{DiffKind, InterviewExportLabels, line_diff};
use promptlens_core::skills::interview::{Decision, DecisionStatus, Interview};
use promptlens_core::skills::protocol::{parse_reply, with_open_items};
use promptlens_core::skills::session::{SkillError, SkillState};
use std::sync::Arc;

/// Escolha marcada na pergunta aberta.
#[derive(Default)]
pub(super) struct Choice {
    key: String,
    /// `None` é "Outra resposta".
    picked: Option<usize>,
    show_reason: bool,
}

#[derive(Default, PartialEq, Clone, Copy)]
pub(super) enum ProposalTab {
    #[default]
    Proposal,
    Original,
    Edit,
}

/// Preenche os campos quando a pergunta ou a proposta muda.
pub(super) fn load_fields(
    this: &mut PromptLens,
    conversation: &str,
    state: &SkillState,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(interview) = &state.interview else {
        return;
    };
    if let Some(decision) = interview.current() {
        let key = choice_key(conversation, decision);
        if this.areas.chat.choice.key != key {
            let options = options_of(decision);
            let picked = initial_choice(decision, &options);
            let custom = match picked {
                None => decision.answer.clone().unwrap_or_default(),
                Some(_) => String::new(),
            };
            let reason = decision.reason.clone().unwrap_or_default();
            this.areas.chat.choice = Choice {
                key,
                picked,
                show_reason: !reason.is_empty(),
            };
            let answer_field = this.areas.chat.answer.clone();
            answer_field.update(cx, |i, cx| i.set_value(custom, window, cx));
            this.areas
                .chat
                .reason
                .clone()
                .update(cx, |i, cx| i.set_value(reason, window, cx));
        }
    }
    if let Some(proposal) = &interview.proposal
        && this.areas.chat.proposal_for.as_deref() != Some(proposal.message_id.as_str())
        && let Some(text) = proposal_text(this, conversation, state, cx)
    {
        this.areas.chat.proposal_for = Some(proposal.message_id.clone());
        this.areas
            .chat
            .proposal
            .clone()
            .update(cx, |i, cx| i.set_value(text, window, cx));
    }
}

/// Pergunta e passo que estão na tela, para o foco só andar quando um deles muda.
#[derive(PartialEq)]
pub(super) struct StepMark {
    question: String,
    step: InterviewStep,
}

/// O passo da entrevista à vista na conversa, se houver.
fn visible_step(this: &PromptLens, cx: &Context<PromptLens>) -> Option<InterviewStep> {
    if this.areas.chat.interview_view == InterviewView::Messages {
        return None;
    }
    let hub = this.agents(cx)?;
    let id = this.areas.chat.shown.as_deref()?;
    let (c, state) = (hub.chat().get(id)?, hub.skill(id).ok()?);
    let interview = state.interview.as_ref()?;
    let writes = hub.catalog(|catalog| {
        catalog
            .find(&interview.skill.id)
            .is_some_and(|s| s.writes_document())
    });
    let proposal = writes
        && interview.proposal.is_some()
        && last_reply(&c).is_some_and(|t| t.state == TurnState::Completed);
    Some(interview_step(
        this.areas.chat.interview_view,
        &state,
        c.active_request().is_some(),
        proposal,
    ))
}

/// Leva o foco ao passo novo, só com a conversa na tela.
pub(super) fn follow_step(
    this: &mut PromptLens,
    conversation: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let mark = visible_step(this, cx).map(|step| StepMark {
        question: match step {
            InterviewStep::Question => this.areas.chat.choice.key.clone(),
            _ => conversation.to_string(),
        },
        step,
    });
    if mark == this.areas.chat.focused_step {
        return;
    }
    this.areas.chat.focused_step = mark;
    let st = this.st.read(cx);
    if st.tab == Tab::Agent
        && st.mode == Mode::Workbench
        && this.areas.chat.panel == panels::Panel::None
    {
        focus_step(this, window, cx);
    }
}

/// Foco no controle principal do passo; falso quando a entrevista não está na tela.
pub(super) fn focus_step(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) -> bool {
    let Some(step) = visible_step(this, cx) else {
        return false;
    };
    let key = match step {
        InterviewStep::Question => {
            let answer = this.areas.chat.answer.clone();
            let no_options = this
                .agents(cx)
                .zip(this.areas.chat.shown.as_deref())
                .and_then(|(hub, id)| hub.skill(id).ok())
                .and_then(|state| state.interview)
                .and_then(|i| i.current().map(|d| options_of(d).is_empty()))
                .unwrap_or(false);
            if no_options {
                answer.update(cx, |i, cx| i.focus(window, cx));
                return true;
            }
            option_key(this.areas.chat.choice.picked)
        }
        InterviewStep::Decisions => "chat-back-interview".to_string(),
        InterviewStep::Working => "chat-cancel".to_string(),
        InterviewStep::Paused => "chat-resume".to_string(),
        InterviewStep::Proposal => "chat-use-editor".to_string(),
        InterviewStep::Next => "chat-next".to_string(),
    };
    this.focus.get(key, cx).focus(window, cx);
    true
}

fn option_key(index: Option<usize>) -> String {
    match index {
        Some(i) => format!("chat-option:{i}"),
        None => "chat-option:other".to_string(),
    }
}

fn open_heading(this: &PromptLens, cx: &Context<PromptLens>) -> String {
    this.st.read(cx).l().t("ui.chat_open_heading").to_string()
}

/// Resposta do modelo que virou proposta.
fn proposal_reply(c: &Conversation, interview: &Interview) -> Option<String> {
    let id = &interview.proposal.as_ref()?.message_id;
    c.turns.iter().find(|t| t.id == *id).map(|t| t.text.clone())
}

fn proposal_text(
    this: &PromptLens,
    conversation: &str,
    state: &SkillState,
    cx: &Context<PromptLens>,
) -> Option<String> {
    let c = this.agents(cx)?.chat().get(conversation)?;
    let reply = proposal_reply(&c, state.interview.as_ref()?);
    state.proposal_text(reply.as_deref(), &open_heading(this, cx))
}

/// Guarda a edição da proposta.
pub(super) fn save_proposal(this: &mut PromptLens, cx: &mut Context<PromptLens>) {
    let (Some(hub), Some(id), Some(message)) = (
        this.agents(cx),
        this.areas.chat.shown.clone(),
        this.areas.chat.proposal_for.clone(),
    ) else {
        return;
    };
    let text = this.areas.chat.proposal.read(cx).value().to_string();
    // Carregar o campo não é editar.
    let current = hub
        .skill(&id)
        .ok()
        .and_then(|state| proposal_text(this, &id, &state, cx));
    if current.as_deref() == Some(text.as_str()) {
        return;
    }
    let _ = hub.edit_skill(&id, |state, catalog| {
        state.edit_proposal(catalog, &message, &text)
    });
    cx.notify();
}

struct Facts {
    busy: bool,
    asks: bool,
    writes: bool,
    skill_name: String,
}

fn facts(ui: &Ui, hub: &Arc<AgentHub>, c: &Conversation, interview: &Interview) -> Facts {
    let lang = ui.l.lang();
    let (asks, writes, skill_name) = hub.catalog(|catalog| {
        catalog.find(&interview.skill.id).map_or_else(
            || (false, false, interview.skill.id.clone()),
            |s| {
                (
                    s.asks_questions(),
                    s.writes_document(),
                    s.title(lang).to_string(),
                )
            },
        )
    });
    Facts {
        busy: c.active_request().is_some(),
        asks,
        writes,
        skill_name,
    }
}

fn last_reply(c: &Conversation) -> Option<&Turn> {
    c.turns.last().filter(|t| t.role != ChatRole::User)
}

fn shows_proposal(c: &Conversation, interview: &Interview, facts: &Facts) -> bool {
    facts.writes
        && interview.proposal.is_some()
        && last_reply(c).is_some_and(|t| t.state == TurnState::Completed)
}

fn current_step(
    this: &PromptLens,
    state: &SkillState,
    c: &Conversation,
    interview: &Interview,
    facts: &Facts,
) -> InterviewStep {
    interview_step(
        this.areas.chat.interview_view,
        state,
        facts.busy,
        shows_proposal(c, interview, facts),
    )
}

/// Resposta escrita na pergunta atual.
fn answer_text(this: &PromptLens, decision: &Decision, cx: &Context<PromptLens>) -> String {
    match this.areas.chat.choice.picked {
        Some(i) => options_of(decision)
            .get(i)
            .map(|o| o.title.clone())
            .unwrap_or_default(),
        None => this.areas.chat.answer.read(cx).value().trim().to_string(),
    }
}

fn skill_of(interview: &Interview, decision: &Decision) -> String {
    decision
        .skill_id
        .clone()
        .unwrap_or_else(|| interview.skill.id.clone())
}

fn confirm_answer(
    this: &mut PromptLens,
    id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(interview) = hub.skill(id).ok().and_then(|s| s.interview) else {
        return;
    };
    let Some(decision) = interview.current() else {
        return;
    };
    let answer = answer_text(this, decision, cx);
    if answer.is_empty() {
        return;
    }
    let reason = this.areas.chat.reason.read(cx).value().trim().to_string();
    let reason = (!reason.is_empty()).then_some(reason);
    // O Brainstorm para na escolha: a pessoa decide para onde levar o caminho.
    let ask_next = skill_of(&interview, decision) != BRAINSTORM;
    let decision_id = decision.id.clone();
    step(
        this,
        id.to_string(),
        move |state, catalog| {
            state.answer(catalog, &decision_id, &answer, reason.as_deref(), ask_next)
        },
        window,
        cx,
    );
}

fn ask_next(
    this: &mut PromptLens,
    id: &str,
    turn: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    step(
        this,
        id.to_string(),
        move |state, catalog| state.ask_next(catalog, &turn),
        window,
        cx,
    );
}

fn resume(this: &mut PromptLens, id: &str, window: &mut Window, cx: &mut Context<PromptLens>) {
    if let Some(hub) = this.agents(cx) {
        let _ = hub.edit_skill(id, |state, _| state.resume());
        super::show_view(this, InterviewView::Interview, window, cx);
    }
}

fn next_turn(this: &PromptLens, writes: bool, cx: &Context<PromptLens>) -> String {
    this.st
        .read(cx)
        .l()
        .t(if writes {
            "ui.chat_regenerate"
        } else {
            "ui.chat_next_question"
        })
        .to_string()
}

fn new_round(this: &mut PromptLens, id: &str, window: &mut Window, cx: &mut Context<PromptLens>) {
    let turn = this.st.read(cx).l().t("ui.chat_new_round_turn").to_string();
    step(
        this,
        id.to_string(),
        move |state, catalog| state.new_round(catalog, &turn),
        window,
        cx,
    );
}

fn version_choice_key(conversation_id: &str, state: &SkillState) -> Option<String> {
    let r = state.skill.as_ref()?;
    Some(format!(
        "{conversation_id}:{}:{}:{}",
        r.id,
        r.version,
        r.digest.as_deref().unwrap_or("")
    ))
}

/// Cartão de escolha de versão quando o roteiro mudou ou a sessão antiga não tem digest (S8).
/// Cancelar mantém o botão "Escolher a versão do roteiro" na tela. Nada é enviado sozinho.
pub(super) fn version_choice_card(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    state: &SkillState,
    cx: &Context<PromptLens>,
) -> Option<Div> {
    let reference = state.skill.as_ref()?;
    let lang = ui.l.lang();
    enum Kind {
        Changed {
            name: String,
            old_version: u32,
            new_version: u32,
            has_previous: bool,
        },
        Unknown {
            name: String,
            current_version: u32,
        },
    }
    let kind = hub.catalog(
        |catalog| match catalog.resolve(reference, state.skill_pinned) {
            SkillResolution::Changed { current, previous } => Some(Kind::Changed {
                name: current.title(lang).to_string(),
                old_version: reference.version,
                new_version: current.version,
                has_previous: previous.is_some(),
            }),
            SkillResolution::UnknownVersion { current } => Some(Kind::Unknown {
                name: current.title(lang).to_string(),
                current_version: current.version,
            }),
            SkillResolution::Matched { .. } | SkillResolution::Unavailable => None,
        },
    )?;
    let dismiss_key = version_choice_key(&c.id, state)?;
    if this.areas.chat.version_choice_dismissed.as_deref() == Some(dismiss_key.as_str()) {
        return Some(
            div().flex().child(
                ui.btn_ghost(
                    "chat-version-choose",
                    ui.l.t("ui.chat_skill_version_choose"),
                    this.focus.get("chat-version-choose", cx),
                )
                .on_activate(cx, |this, _, cx| {
                    this.areas.chat.version_choice_dismissed = None;
                    cx.notify();
                }),
            ),
        );
    }
    let id_use = c.id.clone();
    let cancel_key = dismiss_key.clone();
    let cancel_btn = ui
        .btn_secondary(
            "chat-version-cancel",
            ui.l.t("ui.skills_cancel"),
            this.focus.get("chat-version-cancel", cx),
        )
        .on_activate(cx, move |this, _, cx| {
            this.areas.chat.version_choice_dismissed = Some(cancel_key.clone());
            cx.notify();
        });
    let panel = match kind {
        Kind::Changed {
            name,
            old_version,
            new_version,
            has_previous,
        } => {
            let mut buttons = div().flex().flex_wrap().gap(px(8.));
            if has_previous {
                let id_prev = c.id.clone();
                buttons = buttons
                    .child(
                        ui.btn_primary(
                            "chat-version-keep-prev",
                            ui.l.t("ui.chat_skill_version_keep_previous"),
                            None,
                            this.focus.get("chat-version-keep-prev", cx),
                        )
                        .on_activate(cx, move |this, _, cx| {
                            if let Some(hub) = this.agents(cx) {
                                let _ = hub.edit_skill(&id_prev, |state, catalog| {
                                    state.keep_previous_skill(catalog)
                                });
                                this.areas.chat.version_choice_dismissed = None;
                                this.areas.chat.notice = None;
                                cx.notify();
                            }
                        }),
                    )
                    .child(
                        ui.btn_secondary(
                            "chat-version-use-new",
                            ui.l.t("ui.chat_skill_version_use_new"),
                            this.focus.get("chat-version-use-new", cx),
                        )
                        .on_activate(cx, move |this, _, cx| {
                            if let Some(hub) = this.agents(cx) {
                                let _ = hub.edit_skill(&id_use, |state, catalog| {
                                    state.use_current_skill(catalog)
                                });
                                this.areas.chat.version_choice_dismissed = None;
                                this.areas.chat.notice = None;
                                cx.notify();
                            }
                        }),
                    );
            } else {
                buttons = buttons.child(
                    ui.btn_primary(
                        "chat-version-use-new",
                        ui.l.t("ui.chat_skill_version_use_new"),
                        None,
                        this.focus.get("chat-version-use-new", cx),
                    )
                    .on_activate(cx, move |this, _, cx| {
                        if let Some(hub) = this.agents(cx) {
                            let _ = hub.edit_skill(&id_use, |state, catalog| {
                                state.use_current_skill(catalog)
                            });
                            this.areas.chat.version_choice_dismissed = None;
                            this.areas.chat.notice = None;
                            cx.notify();
                        }
                    }),
                );
            }
            area::panel(ui)
                .child(ui.title_md(ui.l.t("ui.chat_skill_version_changed_title")))
                .child(ui.body_sm(ui.l.f(
                    "ui.chat_skill_version_changed_body",
                    &[
                        ("old", &old_version.to_string()),
                        ("name", &name),
                        ("new", &new_version.to_string()),
                    ],
                )))
                .child(buttons.child(cancel_btn))
        }
        Kind::Unknown {
            name,
            current_version,
        } => area::panel(ui)
            .child(ui.title_md(ui.l.t("ui.chat_skill_version_unknown_title")))
            .child(ui.body_sm(ui.l.f(
                "ui.chat_skill_version_unknown_body",
                &[("name", &name), ("version", &current_version.to_string())],
            )))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        ui.btn_primary(
                            "chat-version-use-current",
                            ui.l.t("ui.chat_skill_version_use_current"),
                            None,
                            this.focus.get("chat-version-use-current", cx),
                        )
                        .on_activate(cx, move |this, _, cx| {
                            if let Some(hub) = this.agents(cx) {
                                let _ = hub.edit_skill(&id_use, |state, catalog| {
                                    state.use_current_skill(catalog)
                                });
                                this.areas.chat.version_choice_dismissed = None;
                                this.areas.chat.notice = None;
                                cx.notify();
                            }
                        }),
                    )
                    .child(cancel_btn),
            ),
    };
    Some(panel)
}

/// Ação principal do passo aberto (`Ctrl+Enter`).
pub(super) fn primary(
    this: &mut PromptLens,
    id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let (Some(c), Ok(state)) = (hub.chat().get(id), hub.skill(id)) else {
        return;
    };
    let Some(interview) = &state.interview else {
        return;
    };
    let writes = hub.catalog(|catalog| {
        catalog
            .find(&interview.skill.id)
            .is_some_and(|s| s.writes_document())
    });
    let busy = c.active_request().is_some();
    let proposal = writes
        && interview.proposal.is_some()
        && last_reply(&c).is_some_and(|t| t.state == TurnState::Completed);
    match interview_step(this.areas.chat.interview_view, &state, busy, proposal) {
        InterviewStep::Question => confirm_answer(this, id, window, cx),
        InterviewStep::Paused => resume(this, id, window, cx),
        InterviewStep::Next if !interview.exhausted && state.skill.is_some() => {
            if at_cycle_limit(interview) {
                new_round(this, id, window, cx);
            } else {
                let turn = next_turn(this, writes, cx);
                ask_next(this, id, turn, window, cx);
            }
        }
        InterviewStep::Proposal => use_in_editor(this, id, window, cx),
        InterviewStep::Decisions => {
            super::show_view(this, InterviewView::Interview, window, cx);
        }
        InterviewStep::Next | InterviewStep::Working => {}
    }
}

fn revisit(
    this: &mut PromptLens,
    id: &str,
    decision: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    if hub
        .chat()
        .get(id)
        .is_none_or(|c| c.active_request().is_some())
    {
        this.areas.chat.notice = Some((id.to_string(), "ui.chat_busy"));
        cx.notify();
        return;
    }
    let decision = decision.to_string();
    let _ = hub.edit_skill(id, |state, _| {
        let paused = state.skill.is_none()
            || state.interview.as_ref().is_some_and(|i| {
                i.status == promptlens_core::skills::interview::InterviewStatus::Paused
            });
        if paused {
            state.resume();
        }
        state.revisit(&decision)
    });
    this.areas.chat.choice = Choice::default();
    this.areas.chat.interview_view = InterviewView::Interview;
    this.areas.chat.show_history = false;
    super::sync(this, window, cx);
}

fn count_label(ui: &Ui, n: usize, one: &'static str, many: &'static str) -> String {
    ui.l.f(if n == 1 { one } else { many }, &[("n", &n.to_string())])
}

fn decision_line(ui: &Ui, decision: &Decision) -> (&'static str, String) {
    let answer = decision.answer.clone().unwrap_or_default();
    match decision.status {
        DecisionStatus::Decided => ("✓", answer),
        DecisionStatus::Review => ("↺", ui.l.f("ui.chat_in_review", &[("answer", &answer)])),
        DecisionStatus::Pending => ("○", ui.l.t("ui.chat_open").to_string()),
    }
}

/// Coluna da entrevista: as decisões tomadas até aqui.
pub(super) fn side(
    this: &PromptLens,
    ui: &Ui,
    interview: &Interview,
    cx: &Context<PromptLens>,
) -> Div {
    let id = this.areas.chat.shown.clone().unwrap_or_default();
    let mut out = div().child(area::side_header(
        ui,
        ui.l.t("ui.chat_decisions"),
        interview.goal.chars().take(90).collect::<String>(),
    ));
    if interview.decisions.is_empty() {
        out = out.child(ui.body_sm(ui.l.t("ui.chat_decisions_empty")));
    }
    for decision in &interview.decisions {
        let (glyph, line) = decision_line(ui, decision);
        let (conversation, target) = (id.clone(), decision.id.clone());
        let key = format!("chat-side-decision:{}", decision.id);
        out = out.child(
            area::row(
                ui,
                eid(key.clone()),
                glyph,
                decision.question.clone(),
                line,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                revisit(this, &conversation, &target, window, cx);
            }),
        );
    }
    out.child(
        area::side_action(
            ui,
            "chat-see-decisions",
            ui.l.t("ui.chat_see_decisions"),
            this.focus.get("chat-see-decisions", cx),
        )
        .on_activate(cx, |this, window, cx| {
            super::show_view(this, InterviewView::Decisions, window, cx);
        }),
    )
    .child(
        area::side_action(
            ui,
            "chat-see-history",
            ui.l.t("ui.chat_see_history"),
            this.focus.get("chat-see-history", cx),
        )
        .on_activate(cx, |this, _, cx| {
            this.areas.chat.show_history = true;
            cx.notify();
        }),
    )
}

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    state: &SkillState,
    cx: &Context<PromptLens>,
) -> Div {
    let Some(interview) = &state.interview else {
        return div();
    };
    let facts = facts(ui, hub, c, interview);
    let step = current_step(this, state, c, interview, &facts);
    let mut out = div().flex().flex_col().gap(px(14.));
    if step != InterviewStep::Decisions
        && !facts.busy
        && let Some(card) = version_choice_card(this, ui, hub, c, state, cx)
    {
        out = out.child(card);
    }
    if let Some(refusal) = hub.catalog(|catalog| state.refusal(catalog))
        && refusal != SkillError::SkillVersionChanged
    {
        let key = super::model::send_error_key(refusal.into());
        out = out.child(area::notice(ui, ui.l.t(key)));
    }
    // Documento pedido sem entrevista antes: não há andamento nem origem de decisão para mostrar.
    let without_decisions = step == InterviewStep::Proposal && interview.decisions.is_empty();
    if step != InterviewStep::Decisions && !without_decisions {
        out = out.child(progress(this, ui, interview, &facts, cx));
    }
    let body = match step {
        InterviewStep::Decisions => decisions(this, ui, c, interview, cx),
        InterviewStep::Working => working(this, ui, c, &facts, cx),
        InterviewStep::Paused => paused(this, ui, c, cx),
        InterviewStep::Question => question(this, ui, c, state, interview, cx),
        InterviewStep::Proposal => proposal(this, ui, c, state, interview, cx),
        InterviewStep::Next => next(this, ui, hub, c, state, interview, &facts, cx),
    };
    out.child(body)
}

fn progress(
    this: &PromptLens,
    ui: &Ui,
    interview: &Interview,
    facts: &Facts,
    cx: &Context<PromptLens>,
) -> Div {
    let decided = interview.decided().count();
    let open = interview.open().count();
    let mut counts = if decided == 0 {
        ui.l.t("ui.chat_none_decided").to_string()
    } else {
        count_label(ui, decided, "ui.chat_decided_one", "ui.chat_decided_n")
    };
    if open > 0 {
        counts = format!(
            "{counts} · {}",
            count_label(ui, open, "ui.chat_open_one", "ui.chat_open_n")
        );
    }
    let title = format!(
        "{}% {}",
        percent(decided, interview.decisions.len()),
        facts.skill_name
    );
    div().child(
        area::row(
            ui,
            "chat-progress",
            "◔",
            title,
            counts,
            this.focus.get("chat-progress", cx),
        )
        .on_activate(cx, |this, window, cx| {
            super::show_view(this, InterviewView::Decisions, window, cx);
        }),
    )
}

/// Pausar, ver a conversa e desfazer.
fn quiet_actions(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    state: &SkillState,
    cx: &Context<PromptLens>,
) -> Div {
    let pause_id = c.id.clone();
    let undo_id = c.id.clone();
    div()
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .child(
            ui.btn_ghost(
                "chat-pause",
                ui.l.t("ui.chat_pause"),
                this.focus.get("chat-pause", cx),
            )
            .on_activate(cx, move |this, _, cx| {
                if let Some(hub) = this.agents(cx) {
                    let _ = hub.edit_skill(&pause_id, |state, _| state.pause());
                    cx.notify();
                }
            }),
        )
        .child(show_messages(this, ui, cx))
        .when(state.can_undo(), |d| {
            d.child(
                ui.btn_ghost(
                    "chat-undo",
                    ui.l.t("ui.chat_undo"),
                    this.focus.get("chat-undo", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    if let Some(hub) = this.agents(cx) {
                        let _ = hub.edit_skill(&undo_id, |state, _| state.undo());
                        this.areas.chat.choice = Choice::default();
                        super::sync(this, window, cx);
                    }
                }),
            )
        })
}

fn show_messages(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> impl IntoElement {
    ui.btn_ghost(
        "chat-messages",
        ui.l.t("ui.chat_show_messages"),
        this.focus.get("chat-messages", cx),
    )
    .on_activate(cx, |this, window, cx| {
        super::show_view(this, InterviewView::Messages, window, cx);
    })
}

fn working(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    facts: &Facts,
    cx: &Context<PromptLens>,
) -> Div {
    let id = c.id.clone();
    let mut out = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(ui.title_md(ui.l.t(if facts.writes {
            "ui.chat_writing"
        } else {
            "ui.chat_asking"
        })));
    if facts.writes
        && let Some(turn) = last_reply(c).filter(|t| !t.text.is_empty())
    {
        out = out.child(area::panel(ui).child(ui.text(turn.text.clone())));
    }
    out.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                ui.btn_secondary(
                    "chat-cancel",
                    ui.l.t("ui.chat_cancel"),
                    this.focus.get("chat-cancel", cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    if let Some(hub) = this.agents(cx) {
                        hub.cancel(&id);
                    }
                }),
            )
            .child(show_messages(this, ui, cx)),
    )
}

fn paused(this: &PromptLens, ui: &Ui, c: &Conversation, cx: &Context<PromptLens>) -> Div {
    let id = c.id.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(ui.title_md(ui.l.t("ui.chat_paused")))
        .child(
            area::cta(
                ui,
                "chat-resume",
                ui.l.t("ui.chat_resume"),
                true,
                this.focus.get("chat-resume", cx),
            )
            .on_activate(cx, move |this, window, cx| resume(this, &id, window, cx)),
        )
        .child(div().flex().child(show_messages(this, ui, cx)))
}

#[expect(clippy::too_many_arguments, reason = "uma linha de opção da pergunta")]
fn option_card(
    this: &PromptLens,
    ui: &Ui,
    index: Option<usize>,
    title: String,
    detail: String,
    badge: Option<&'static str>,
    why: Option<String>,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let picked = this.areas.chat.choice.picked == index;
    let key = option_key(index);
    let mut text = div().flex().flex_col().gap(px(4.)).flex_1().min_w_0();
    if let Some(badge) = badge {
        text = text.child(
            ui.micro(format!("✓ {}", ui.l.t(badge)))
                .text_color(p.primary()),
        );
    }
    text = text.child(ui.label(title).text_color(p.text()));
    if !detail.is_empty() {
        text = text.child(ui.body_sm(detail));
    }
    if let Some(why) = why {
        text = text.child(ui.body_sm(why));
    }
    div()
        .id(eid(key.clone()))
        .flex()
        .gap(px(10.))
        .px(px(14.))
        .py(px(10.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(if picked { p.primary() } else { p.border() })
        .when(picked, |d| d.bg(p.primary_tint()))
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(this.focus.get(key, cx), p)
        .child(
            ui.label(if picked { "◉" } else { "○" })
                .flex_none()
                .text_color(if picked { p.primary() } else { p.text2() }),
        )
        .child(text)
        .on_activate(cx, move |this, window, cx| {
            this.areas.chat.choice.picked = index;
            if index.is_none() {
                let field = this.areas.chat.answer.clone();
                field.update(cx, |i, cx| i.focus(window, cx));
            }
            cx.notify();
        })
}

fn question(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    state: &SkillState,
    interview: &Interview,
    cx: &Context<PromptLens>,
) -> Div {
    let Some(decision) = interview.current() else {
        return div();
    };
    let skill = skill_of(interview, decision);
    let grill = skill == GRILL_ME;
    let brainstorm = skill == BRAINSTORM;
    let options = options_of(decision);
    let mut out = div().flex().flex_col().gap(px(10.));
    if grill {
        out = out.child(
            ui.micro(ui.l.t("ui.chat_grill_premise"))
                .text_color(ui.p.muted()),
        );
    }
    if let Some(impact) = decision.impact {
        out = out.child(
            ui.micro(ui.l.t(impact_key(impact)))
                .text_color(ui.p.muted()),
        );
    }
    out = out.child(ui.headline_md(decision.question.clone()));
    if !decision.context.is_empty() {
        out = if grill {
            out.child(
                area::panel(ui)
                    .child(ui.micro(ui.l.t("ui.chat_grill_counterexample")))
                    .child(ui.text(decision.context.clone())),
            )
        } else {
            out.child(ui.body_sm(decision.context.clone()))
        };
    }
    if brainstorm && !options.is_empty() {
        out = out.child(ui.body_sm(count_label(
            ui,
            options.len(),
            "ui.chat_alternatives_one",
            "ui.chat_alternatives_n",
        )));
    }
    if decision.status == DecisionStatus::Review {
        out = out.child(area::notice(ui, ui.l.t("ui.chat_review_note")));
    }
    for (index, option) in options.iter().enumerate() {
        let recommended = decision.recommendation.as_ref() == Some(&option.title);
        let badge = recommended.then_some(if grill {
            "ui.chat_grill_suggestion"
        } else {
            "ui.chat_recommended"
        });
        let title = if brainstorm {
            format!("{:02} · {}", index + 1, option.title)
        } else {
            option.title.clone()
        };
        let why = recommended.then(|| decision.why.clone()).flatten();
        out = out.child(option_card(
            this,
            ui,
            Some(index),
            title,
            option.detail.clone(),
            badge,
            why,
            cx,
        ));
    }
    let (other, detail) = if grill {
        ("ui.chat_grill_other", "ui.chat_other_detail")
    } else if brainstorm {
        ("ui.chat_other", "ui.chat_brainstorm_other_detail")
    } else {
        ("ui.chat_other", "ui.chat_other_detail")
    };
    if !options.is_empty() {
        out = out.child(option_card(
            this,
            ui,
            None,
            ui.l.t(other).to_string(),
            ui.l.t(detail).to_string(),
            None,
            None,
            cx,
        ));
    }
    if this.areas.chat.choice.picked.is_none() {
        out = out
            .child(ui.field_label(ui.l.t("ui.chat_answer_label")))
            .child(
                ui.field_frame().child(
                    Textarea::new(&this.areas.chat.answer)
                        .appearance(false)
                        .bordered(false),
                ),
            );
    }
    if this.areas.chat.choice.show_reason {
        out = out
            .child(ui.field_label(ui.l.t("ui.chat_reason_label")))
            .child(
                ui.field_frame().child(
                    Input::new(&this.areas.chat.reason)
                        .appearance(false)
                        .bordered(false),
                ),
            );
    }
    let answer = answer_text(this, decision, cx);
    if decision
        .answer
        .as_ref()
        .is_some_and(|previous| !answer.is_empty() && *previous != answer)
    {
        let n = interview.dependents_of(&decision.id).len();
        if n > 0 {
            out = out.child(area::notice(
                ui,
                count_label(ui, n, "ui.chat_affects_one", "ui.chat_affects_n"),
            ));
        }
    }
    let (label, number) = confirm_label(&skill, decision, this.areas.chat.choice.picked, &answer);
    let ready = !answer.is_empty();
    let id = c.id.clone();
    out = out.child(
        area::cta(
            ui,
            "chat-confirm-answer",
            ui.l.f(label, &[("n", &number.to_string())]),
            ready,
            this.focus.get("chat-confirm-answer", cx),
        )
        .when(ready, |b| {
            b.on_activate(cx, move |this, window, cx| {
                confirm_answer(this, &id, window, cx)
            })
        }),
    );
    let mut secondary = div().flex().flex_wrap().gap(px(8.));
    if decision.answer.is_none() {
        if brainstorm {
            let id = c.id.clone();
            secondary = secondary.child(
                ui.btn_secondary(
                    "chat-reject",
                    ui.l.t("ui.chat_brainstorm_reject"),
                    this.focus.get("chat-reject", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    let turn = this
                        .st
                        .read(cx)
                        .l()
                        .t("ui.chat_brainstorm_reject_turn")
                        .to_string();
                    ask_next(this, &id, turn, window, cx);
                }),
            );
        }
        let id = c.id.clone();
        let decision_id = decision.id.clone();
        secondary = secondary.child(
            ui.btn_secondary(
                "chat-leave-open",
                ui.l.t("ui.chat_leave_open"),
                this.focus.get("chat-leave-open", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                let label = this.st.read(cx).l().t("ui.chat_leave_open").to_string();
                let decision_id = decision_id.clone();
                step(
                    this,
                    id.clone(),
                    move |state, catalog| state.skip(catalog, &decision_id, &label),
                    window,
                    cx,
                );
            }),
        );
    }
    if !this.areas.chat.choice.show_reason {
        secondary = secondary.child(
            ui.btn_ghost(
                "chat-add-reason",
                ui.l.t("ui.chat_add_reason"),
                this.focus.get("chat-add-reason", cx),
            )
            .on_activate(cx, |this, window, cx| {
                this.areas.chat.choice.show_reason = true;
                let field = this.areas.chat.reason.clone();
                field.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
            }),
        );
    }
    out.child(secondary)
        .child(quiet_actions(this, ui, c, state, cx))
}

#[expect(
    clippy::too_many_arguments,
    reason = "passo que junta conversa, registro e catálogo"
)]
fn next(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    state: &SkillState,
    interview: &Interview,
    facts: &Facts,
    cx: &Context<PromptLens>,
) -> Div {
    let mut out = div().flex().flex_col().gap(px(10.));
    let reply = last_reply(c);
    let failed = reply.filter(|t| t.state.can_resend());
    let mut unreadable = false;
    if let Some(turn) = failed {
        if let Some(key) = super::model::turn_state_key(turn.state) {
            out = out.child(area::notice(ui, ui.l.t(key)));
        }
        let id = c.id.clone();
        let uncertain = matches!(turn.state, TurnState::Uncertain | TurnState::Interrupted);
        out = out.child(
            div().flex().child(
                ui.btn_secondary(
                    "chat-retry",
                    ui.l.t(if uncertain {
                        "ui.chat_review_request"
                    } else {
                        "ui.chat_retry"
                    }),
                    this.focus.get("chat-retry", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    if uncertain {
                        panels::open_review(this, window, cx);
                    } else {
                        super::resend(this, id.clone(), window, cx);
                    }
                }),
            ),
        );
    } else if facts.asks
        && let Some(turn) =
            reply.filter(|t| t.state == TurnState::Completed && parse_reply(&t.text).is_none())
    {
        unreadable = true;
        out = out
            .child(area::notice(ui, ui.l.t("ui.chat_unreadable_reply")))
            .child(area::panel(ui).child(ui.text(turn.text.clone())));
    }
    let cycle_limit = at_cycle_limit(interview);
    if failed.is_none() && !unreadable {
        if interview.exhausted {
            out = out.child(ui.title_md(ui.l.t("ui.chat_done")));
            if let Some(summary) = reply
                .and_then(|t| parse_reply(&t.text))
                .map(|r| r.summary)
                .filter(|s| !s.is_empty())
            {
                out = out.child(ui.text(summary));
            }
        } else if cycle_limit && let Some(cycle) = interview.cycle {
            out = out
                .child(ui.title_md(ui.l.f(
                    "ui.chat_cycle_limit_title",
                    &[
                        ("asked", &cycle.asked.to_string()),
                        ("limit", &cycle.limit.to_string()),
                    ],
                )))
                .child(ui.body_sm(ui.l.t("ui.chat_cycle_limit_body")));
            let remaining = interview.pending_by_impact();
            if !remaining.is_empty() {
                out = out.child(
                    ui.micro(ui.l.t("ui.chat_remaining_gaps"))
                        .text_color(ui.p.muted()),
                );
                for gap in remaining {
                    out = out.child(ui.body_sm(format!("• {}", gap.question)));
                }
            }
        } else {
            out = out.child(ui.title_md(ui.l.t("ui.chat_registered")));
        }
    }
    if failed.is_none() && !interview.exhausted && state.skill.is_some() {
        let id = c.id.clone();
        if cycle_limit {
            out = out.child(
                area::cta(
                    ui,
                    "chat-next",
                    ui.l.t("ui.chat_new_round"),
                    true,
                    this.focus.get("chat-next", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    new_round(this, &id, window, cx);
                }),
            );
        } else {
            let writes = facts.writes;
            out = out.child(
                area::cta(
                    ui,
                    "chat-next",
                    ui.l.t(if writes {
                        "ui.chat_regenerate"
                    } else {
                        "ui.chat_next_question"
                    }),
                    true,
                    this.focus.get("chat-next", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    let turn = next_turn(this, writes, cx);
                    ask_next(this, &id, turn, window, cx);
                }),
            );
        }
    }
    out = out.child(
        ui.micro(ui.l.t("ui.chat_continue_with"))
            .text_color(ui.p.muted()),
    );
    let lang = ui.l.lang();
    for skill in built_in() {
        let other = hub.catalog(|catalog| {
            catalog
                .find(&skill.id)
                .filter(|s| s.compatible() && (s.asks_questions() || s.writes_document()))
                .map(|s| (s.title(lang).to_string(), s.summary(lang).to_string()))
        });
        let Some((name, summary)) = other.filter(|_| skill.id != interview.skill.id) else {
            continue;
        };
        let id = c.id.clone();
        let skill_id = skill.id.clone();
        let turn = ui.l.f("ui.chat_continue_turn", &[("name", &name)]);
        let key = format!("chat-continue:{}", skill.id);
        out = out.child(
            area::row(
                ui,
                eid(key.clone()),
                "⚡",
                name,
                summary,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                let (skill_id, turn) = (skill_id.clone(), turn.clone());
                step(
                    this,
                    id.clone(),
                    move |state, catalog| state.start(catalog, &skill_id, "", &turn),
                    window,
                    cx,
                );
            }),
        );
    }
    out.child(quiet_actions(this, ui, c, state, cx))
}

fn decisions(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    interview: &Interview,
    cx: &Context<PromptLens>,
) -> Div {
    let p = ui.p;
    let mut out = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(ui.headline_md(ui.l.t("ui.chat_decisions")))
        .child(ui.body_sm(interview.goal.clone()));
    if interview.decisions.is_empty() {
        out = out.child(ui.body_sm(ui.l.t("ui.chat_decisions_empty")));
    }
    for decision in &interview.decisions {
        let (glyph, line) = decision_line(ui, decision);
        let (conversation, target) = (c.id.clone(), decision.id.clone());
        let key = format!("chat-decision:{}", decision.id);
        let mut card = div()
            .id(eid(key.clone()))
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border())
            .cursor_pointer()
            .hover(|d| d.bg(p.hover()))
            .focusable_ring(this.focus.get(key, cx), p)
            .child(
                ui.label(format!("{glyph} {}", decision.question))
                    .text_color(p.text()),
            )
            .child(ui.body_sm(line));
        if let Some(reason) = &decision.reason {
            card = card.child(ui.body_sm(format!("{}: {reason}", ui.l.t("ui.chat_reason"))));
        }
        let discarded: Vec<&str> = decision.discarded().map(|o| o.title.as_str()).collect();
        if !discarded.is_empty() {
            card = card.child(ui.body_sm(format!(
                "{}: {}",
                ui.l.t("ui.chat_discarded"),
                discarded.join("; ")
            )));
        }
        out = out.child(card.on_activate(cx, move |this, window, cx| {
            revisit(this, &conversation, &target, window, cx);
        }));
    }
    let id = c.id.clone();
    out.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                ui.btn_secondary(
                    "chat-back-interview",
                    ui.l.t("ui.chat_back_interview"),
                    this.focus.get("chat-back-interview", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    super::show_view(this, InterviewView::Interview, window, cx);
                }),
            )
            .child(
                ui.btn_secondary(
                    "chat-export",
                    ui.l.t("ui.chat_export"),
                    this.focus.get("chat-export", cx),
                )
                .on_activate(cx, move |this, _, cx| export(this, &id, cx)),
            )
            .child(show_messages(this, ui, cx)),
    )
}

/// Grava o registro de decisões no arquivo que a pessoa escolher.
fn export(this: &mut PromptLens, id: &str, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(interview) = hub.skill(id).ok().and_then(|s| s.interview) else {
        return;
    };
    let l = this.st.read(cx).l();
    let markdown = interview.to_markdown(&InterviewExportLabels {
        title: &l.t("ui.chat_decisions"),
        goal: &l.t("ui.chat_export_goal"),
        decided: &l.t("ui.chat_export_decided"),
        open: &l.t("ui.chat_open_heading"),
        reason: &l.t("ui.chat_reason"),
        discarded: &l.t("ui.chat_discarded"),
        review: &l.t("ui.chat_export_review"),
    });
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let name = l.t("ui.chat_export_file").to_string();
    let rx = cx.prompt_for_new_path(&home, Some(&name));
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(path))) = rx.await else { return };
        let saved = cx
            .background_executor()
            .spawn(async move { std::fs::write(path, markdown).is_ok() })
            .await;
        let _ = this.update(cx, |this, cx| {
            let key = if saved {
                "ui.chat_export_done"
            } else {
                "ui.chat_export_failed"
            };
            let msg = this.st.read(cx).l().t(key).to_string();
            this.st.update(cx, |s, cx| s.notify_user(msg, cx));
        });
    })
    .detach();
}

/// Leva a proposta ao editor; um rascunho diferente pede um segundo clique.
fn use_in_editor(
    this: &mut PromptLens,
    id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let Ok(state) = hub.skill(id) else { return };
    let Some(text) = proposal_text(this, id, &state, cx) else {
        return;
    };
    let draft = this.composer_text(cx);
    if !draft.trim().is_empty() && draft != text && !this.confirm_click("chat-use-editor", cx) {
        return;
    }
    this.set_composer(&text, window, cx);
    this.set_tab(Tab::Improve, window, cx);
}

fn proposal(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    state: &SkillState,
    interview: &Interview,
    cx: &Context<PromptLens>,
) -> Div {
    let heading = ui.l.t("ui.chat_open_heading");
    let reply = proposal_reply(c, interview);
    let original = reply
        .as_deref()
        .map(|r| with_open_items(r, interview, &heading))
        .unwrap_or_default();
    let current = state
        .proposal_text(reply.as_deref(), &heading)
        .unwrap_or_default();
    let tab = this.areas.chat.proposal_tab;
    let mut tabs = div().flex().flex_wrap().gap(px(6.));
    for (value, key, label) in [
        (
            ProposalTab::Proposal,
            "chat-tab-proposal",
            "ui.chat_proposal_tab",
        ),
        (
            ProposalTab::Original,
            "chat-tab-original",
            "ui.chat_original_tab",
        ),
        (ProposalTab::Edit, "chat-tab-edit", "ui.chat_edit_tab"),
    ] {
        tabs = tabs.child(
            area::chip(
                ui,
                key,
                if tab == value { "◉" } else { "○" },
                ui.l.t(label),
                tab == value,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                this.areas.chat.proposal_tab = value;
                if value == ProposalTab::Edit {
                    let field = this.areas.chat.proposal.clone();
                    field.update(cx, |i, cx| i.focus(window, cx));
                }
                cx.notify();
            }),
        );
    }
    let mut out = div().flex().flex_col().gap(px(10.)).child(tabs);
    if interview.proposal_stale() {
        let id = c.id.clone();
        out = out.child(
            area::notice(ui, ui.l.t("ui.chat_stale")).child(
                div().flex().pt(px(6.)).child(
                    ui.btn_secondary(
                        "chat-regenerate",
                        ui.l.t("ui.chat_regenerate"),
                        this.focus.get("chat-regenerate", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        let turn = next_turn(this, true, cx);
                        this.areas.chat.proposal_for = None;
                        ask_next(this, &id, turn, window, cx);
                    }),
                ),
            ),
        );
    }
    let decided = interview.decided().count();
    out = out.children((!interview.decisions.is_empty()).then(|| {
        area::row(
            ui,
            "chat-origin",
            "☰",
            count_label(ui, decided, "ui.chat_decided_one", "ui.chat_decided_n"),
            ui.l.t("ui.chat_origin"),
            this.focus.get("chat-origin", cx),
        )
        .on_activate(cx, |this, window, cx| {
            super::show_view(this, InterviewView::Decisions, window, cx);
        })
    }));
    let open: Vec<&str> = interview.open().map(|d| d.question.as_str()).collect();
    if !open.is_empty() {
        out = out.child(area::notice(
            ui,
            ui.l.f("ui.chat_open_list", &[("list", &open.join(" · "))]),
        ));
    }
    let markdown = |key: &str, text: &str| {
        let parsed = this
            .areas
            .chat
            .markdown
            .borrow_mut()
            .entry(key.to_string())
            .or_default()
            .update(text);
        let mut blocks = div().flex().flex_col().gap(px(4.)).w_full().min_w_0();
        for (index, block) in parsed.blocks.iter().enumerate() {
            blocks = blocks.child(render_block(ui.p, &ui.fonts, index, block));
        }
        blocks
    };
    out = match tab {
        ProposalTab::Proposal => out.child(markdown("proposal", &current)),
        ProposalTab::Original => out.child(markdown("original", &original)),
        ProposalTab::Edit => out.child(
            ui.field_frame().child(
                Textarea::new(&this.areas.chat.proposal)
                    .appearance(false)
                    .bordered(false),
            ),
        ),
    };
    if tab != ProposalTab::Original && current.trim() != original.trim() {
        let mut diff = area::panel(ui).child(ui.label(ui.l.t("ui.chat_changes")));
        for line in line_diff(&original, &current) {
            let (mark, color) = match line.kind {
                DiffKind::Same => continue,
                DiffKind::Removed => ("−", ui.p.danger()),
                DiffKind::Added => ("+", ui.p.success()),
            };
            diff = diff.child(
                ui.mono(format!("{mark} {}", line.text), TEXT_SMALL)
                    .text_color(color),
            );
        }
        out = out.child(diff);
    }
    let id = c.id.clone();
    let replacing = this.is_armed("chat-use-editor");
    out = out.child(
        area::cta(
            ui,
            "chat-use-editor",
            ui.l.t(if replacing {
                "ui.chat_use_editor_replace"
            } else {
                "ui.chat_use_editor"
            }),
            true,
            this.focus.get("chat-use-editor", cx),
        )
        .on_activate(cx, move |this, window, cx| {
            use_in_editor(this, &id, window, cx)
        }),
    );
    let mut secondary = div().flex().flex_wrap().gap(px(8.));
    if !c.is_private() {
        let text = current.clone();
        secondary = secondary.child(
            ui.btn_secondary(
                "chat-save-library",
                ui.l.t("ui.chat_save_library"),
                this.focus.get("chat-save-library", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                this.set_tab(Tab::Quick, window, cx);
                this.edit_quick(None, None, Some(text.clone()), window, cx);
            }),
        );
    }
    out.child(secondary.child(show_messages(this, ui, cx)))
}
