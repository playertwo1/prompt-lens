//! Entrevista dentro da conversa: pergunta, decisões e proposta.

use super::model::{
    InterviewStep, InterviewView, at_cycle_limit, choice_key, confirm_label, finding_kind_key,
    finding_status_key, impact_key, initial_choice, interview_step, options_of, percent,
    verdict_key,
};
use super::{area, eid, panels, step};
use crate::app::PromptLens;
use crate::markdown::render_block;
use crate::state::{Mode, Tab};
use crate::theme::{RADIUS_MD, TEXT_SMALL};
use crate::views::swarm;
use crate::widgets::{KeyboardControl as _, Ui, reveal_input};
use gpui::{Context, Div, ParentElement, Styled, Window, div, prelude::*, px};
use gpui_component::input::{Input, Textarea};
use promptlens_core::agent_chat::{Conversation, NewConversation, Turn, TurnState};
use promptlens_core::agent_hub::AgentHub;
use promptlens_core::providers::ChatRole;
use promptlens_core::skills::catalog::{
    ASSESS, BRAINSTORM, GRILL_ME, INVESTIGATE_BUG, PLAN, QUALITY_REVIEW, SkillResolution, built_in,
};
use promptlens_core::skills::export::{DiffKind, InterviewExportLabels};
use promptlens_core::skills::interview::{
    AssessmentVerdict, BugInvestigation, BugReport, Decision, DecisionStatus, FindingStatus,
    IdeaAssessment, Interview, InterviewStatus, RegressionProof,
};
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
    if let Some(assessment) = &interview.assessment {
        let key = format!(
            "{conversation}/assess/{}/{}",
            assessment.based_on,
            assessment.verdict.map_or("", AssessmentVerdict::wire)
        );
        if this.areas.chat.assess_key != key {
            this.areas.chat.assess_key = key;
            this.areas.chat.assess_verdict = assessment.verdict;
            let reason = assessment.reason.clone().unwrap_or_default();
            this.areas
                .chat
                .assess_reason
                .clone()
                .update(cx, |i, cx| i.set_value(reason, window, cx));
        }
    }
    if let Some(bug) = &interview.bug {
        let b = bug.normalized();
        let key = format!("{conversation}/bug/{}/{}", interview.revision, b.approved);
        if this.areas.chat.bug_key != key {
            this.areas.chat.bug_key = key;
            let cfg = b
                .before
                .as_ref()
                .map(|p| p.config.clone())
                .or_else(|| b.after.as_ref().map(|p| p.config.clone()))
                .or_else(|| b.environment.clone())
                .unwrap_or_default();
            if this.areas.chat.bug_proof_config.read(cx).value().is_empty() && !cfg.is_empty() {
                this.areas
                    .chat
                    .bug_proof_config
                    .clone()
                    .update(cx, |i, cx| i.set_value(cfg, window, cx));
            }
        }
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
        .aria_toggled(gpui::Toggled::from(picked))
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
                ui.field_frame()
                    .child(reveal_input(&this.areas.chat.answer))
                    .child(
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
                ui.field_frame()
                    .child(reveal_input(&this.areas.chat.reason))
                    .child(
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
    let mut results = Vec::new();
    if let Some(assessment) = &interview.assessment {
        let card = assessment_card(this, ui, c, assessment, cx);
        results.push((ASSESS, card.into_any_element()));
    }
    if !interview.findings.is_empty() {
        let card = quality_review_card(this, ui, c, interview, cx);
        results.push((QUALITY_REVIEW, card.into_any_element()));
    }
    if let Some(bug) = &interview.bug {
        let card = bug_investigation_card(this, ui, c, interview, bug, cx);
        results.push((INVESTIGATE_BUG, card.into_any_element()));
    }
    // O resultado da skill em uso vem antes dos que sobraram das anteriores.
    results.sort_by_key(|(id, _)| *id != interview.skill.id);
    out = out.children(results.into_iter().map(|(_, card)| card));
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
        assessment: &l.t("ui.chat_assess_title"),
        facts: &l.t("ui.chat_assess_facts"),
        assumptions: &l.t("ui.chat_assess_assumptions"),
        gaps: &l.t("ui.chat_assess_gaps"),
        experiment: &l.t("ui.chat_assess_experiment"),
        abandon: &l.t("ui.chat_assess_abandon_label"),
        verdict: &l.t("ui.chat_assess_verdict_label"),
        pending_findings: &l.t("ui.chat_quality_pending_title"),
        bug_investigation: &l.t("ui.chat_bug_title"),
        regression_proven: &l.t("ui.chat_bug_regression_proven"),
        regression_missing: &l.t("ui.chat_bug_regression_missing"),
        bug_version: &l.t("ui.chat_bug_version"),
        bug_environment: &l.t("ui.chat_bug_environment"),
        bug_steps: &l.t("ui.chat_bug_steps"),
        bug_expected: &l.t("ui.chat_bug_expected"),
        bug_observed: &l.t("ui.chat_bug_observed"),
        bug_frequency: &l.t("ui.chat_bug_frequency"),
        bug_evidence: &l.t("ui.chat_bug_evidence"),
        bug_hypothesis: &l.t("ui.chat_bug_hypothesis"),
        bug_rival: &l.t("ui.chat_bug_rival"),
        bug_collect: &l.t("ui.chat_bug_collect_title"),
        verdict_avancar: &l.t("ui.chat_assess_verdict_avancar"),
        verdict_experimentar: &l.t("ui.chat_assess_verdict_experimentar"),
        verdict_adiar: &l.t("ui.chat_assess_verdict_adiar"),
        verdict_encerrar: &l.t("ui.chat_assess_verdict_encerrar"),
        kind_ausencia: &l.t("ui.chat_quality_kind_ausencia"),
        kind_ambiguidade: &l.t("ui.chat_quality_kind_ambiguidade"),
        kind_contradicao: &l.t("ui.chat_quality_kind_contradicao"),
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
            ui.field_frame()
                .child(reveal_input(&this.areas.chat.proposal))
                .child(
                    Textarea::new(&this.areas.chat.proposal)
                        .appearance(false)
                        .bordered(false),
                ),
        ),
    };
    if tab != ProposalTab::Original && current.trim() != original.trim() {
        let mut diff = area::panel(ui).child(ui.label(ui.l.t("ui.chat_changes")));
        let diff_lines = this
            .areas
            .chat
            .proposal_diff
            .borrow_mut()
            .get_or_compute(&original, &current);
        for line in diff_lines.iter() {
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

/// Abre a especificação (Planejar) manualmente a partir de um veredito `avancar` (S11).
/// Chamar duas vezes reabre a mesma especificação (`spec_session_id`) sem duplicar nem enviar nada.
fn open_specification_from_assessment(
    this: &mut PromptLens,
    source_id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(current) = hub.chat().get(source_id) else {
        return;
    };
    let Ok(state) = hub.skill(source_id) else {
        return;
    };
    let Some(interview) = state.interview else {
        return;
    };
    let Some(assessment) = interview.assessment.clone() else {
        return;
    };
    if assessment.verdict != Some(AssessmentVerdict::Avancar) {
        return;
    }
    if let Some(existing_id) = assessment.spec_session_id.as_deref()
        && hub.chat().get(existing_id).is_some()
    {
        this.open_chat(existing_id, window, cx);
        return;
    }
    let Some(plan_ref) = hub.catalog(|c| {
        c.find(PLAN)
            .filter(|s| s.compatible())
            .map(|s| s.skill_ref())
    }) else {
        return;
    };
    let new_conv = NewConversation {
        project_key: current.project_key.clone(),
        project_name: current.project_name.clone(),
        account: current.account.clone(),
        account_name: current.account_name.clone(),
        model_id: current.model_id.clone(),
        model_name: current.model_name.clone(),
    };
    let spec_id = hub.edit(|chat| {
        if current.is_private() {
            chat.create_private(new_conv)
        } else {
            chat.create(new_conv)
        }
    });
    let mut linked_assessment = assessment;
    linked_assessment.spec_session_id = Some(spec_id.clone());
    let spec_interview = Interview {
        skill: plan_ref.clone(),
        goal: interview.goal,
        status: InterviewStatus::Active,
        decisions: interview.decisions,
        current_id: None,
        exhausted: false,
        revision: interview.revision,
        script_revision: 0,
        proposal: None,
        dimensions: Vec::new(),
        cycle: None,
        assessment: Some(linked_assessment),
        findings: Vec::new(),
        bug: None,
        reevaluate_ids: Vec::new(),
    };
    let initialized = hub
        .edit_skill(&spec_id, |spec_state, _| {
            spec_state.skill = Some(plan_ref);
            spec_state.skill_once = false;
            spec_state.skill_pinned = false;
            spec_state.interview = Some(spec_interview);
        })
        .is_ok();
    if !initialized {
        hub.close_conversation(&spec_id);
        return;
    }
    let _ = hub.edit_skill(source_id, |src_state, _| {
        src_state.link_spec_session(&spec_id)
    });
    this.open_chat(&spec_id, window, cx);
}

/// Envia texto estruturado (S13 pendências / S14 prompt de correção) para o editor.
fn send_text_to_editor(
    this: &mut PromptLens,
    text: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.set_composer(text, window, cx);
    this.set_tab(Tab::Improve, window, cx);
}

/// Parecer da avaliação de ideia (S11). A recomendação da IA nunca vira veredito; avançar abre Planejar só por toque.
fn assessment_card(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    assessment: &IdeaAssessment,
    cx: &Context<PromptLens>,
) -> Div {
    let p = ui.p;
    let normalized = assessment.normalized();
    let chosen = this.areas.chat.assess_verdict;
    let mut out = area::panel(ui)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(ui.title_md(ui.l.t("ui.chat_assess_title")));
    if let Some(rec) = normalized.recommendation {
        let label = ui.l.t(verdict_key(rec));
        out = out.child(
            ui.micro(ui.l.f("ui.chat_assess_recommendation", &[("verdict", &label)]))
                .text_color(p.muted()),
        );
    }
    if !normalized.facts.is_empty() {
        out = out.child(ui.label(ui.l.t("ui.chat_assess_facts")));
        for f in &normalized.facts {
            out = out.child(ui.body_sm(format!("• {} ({})", f.text, f.source)));
        }
    }
    if !normalized.assumptions.is_empty() {
        out = out.child(ui.label(ui.l.t("ui.chat_assess_assumptions")));
        for item in &normalized.assumptions {
            out = out.child(ui.body_sm(format!("• {item}")).text_color(p.muted()));
        }
    }
    if !normalized.gaps.is_empty() {
        out = out.child(ui.label(ui.l.t("ui.chat_assess_gaps")));
        for item in &normalized.gaps {
            out = out.child(ui.body_sm(format!("• {item}")).text_color(p.muted()));
        }
    }
    if let Some(exp) = &normalized.experiment {
        out = out.child(ui.label(ui.l.t("ui.chat_assess_experiment")));
        if !exp.action.is_empty() {
            out = out.child(ui.body_sm(exp.action.clone()));
        }
        if !exp.abandon.is_empty() {
            out = out.child(
                ui.micro(ui.l.f("ui.chat_assess_abandon", &[("text", &exp.abandon)]))
                    .text_color(p.muted()),
            );
        }
    }
    out = out.child(ui.label(ui.l.t("ui.chat_assess_verdict_label")));
    let mut choices = div().flex().flex_wrap().gap(px(6.));
    for option in AssessmentVerdict::ALL {
        let key = format!("chat-assess-verdict:{}", option.wire());
        let selected = chosen == Some(option);
        choices = choices.child(
            area::chip(
                ui,
                eid(key.clone()),
                if selected { "◉" } else { "○" },
                ui.l.t(verdict_key(option)),
                selected,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                this.areas.chat.assess_verdict = Some(option);
                cx.notify();
            }),
        );
    }
    out = out
        .child(choices)
        .child(ui.field_label(ui.l.t("ui.chat_assess_reason_label")))
        .child(
            ui.field_frame()
                .child(reveal_input(&this.areas.chat.assess_reason))
                .child(
                    Textarea::new(&this.areas.chat.assess_reason)
                        .appearance(false)
                        .bordered(false),
                ),
        );
    let id_save = c.id.clone();
    let ready = chosen.is_some();
    out = out.child(
        area::cta(
            ui,
            "chat-assess-save",
            ui.l.t("ui.chat_assess_save_verdict"),
            ready,
            this.focus.get("chat-assess-save", cx),
        )
        .when(ready, |b| {
            b.on_activate(cx, move |this, _, cx| {
                if let Some(hub) = this.agents(cx) {
                    let verdict = this.areas.chat.assess_verdict;
                    let reason = this.areas.chat.assess_reason.read(cx).value().to_string();
                    let _ = hub.edit_skill(&id_save, |state, catalog| {
                        state.record_assessment_verdict(catalog, verdict, Some(&reason))
                    });
                    cx.notify();
                }
            })
        }),
    );
    if let Some(saved) = normalized.verdict {
        let saved_label = ui.l.t(verdict_key(saved));
        out = out.child(area::notice(
            ui,
            ui.l.f(
                "ui.chat_assess_verdict_saved",
                &[
                    ("rev", &normalized.based_on.to_string()),
                    ("verdict", &saved_label),
                ],
            ),
        ));
        if saved == AssessmentVerdict::Avancar {
            let id_plan = c.id.clone();
            let btn_key = if normalized.spec_session_id.is_some() {
                "ui.chat_assess_reopen_plan"
            } else {
                "ui.chat_assess_open_plan"
            };
            out = out.child(
                div().flex().child(
                    ui.btn_secondary(
                        "chat-assess-open-plan",
                        ui.l.t(btn_key),
                        this.focus.get("chat-assess-open-plan", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        open_specification_from_assessment(this, &id_plan, window, cx);
                    }),
                ),
            );
        }
    }
    out
}

/// Achados de revisão de qualidade (S13): corrigir com diff antes de aceitar, inaplicável com motivo ou manter pendente.
fn quality_review_card(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    interview: &Interview,
    cx: &Context<PromptLens>,
) -> Div {
    let p = ui.p;
    let mut out = area::panel(ui)
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(ui.title_md(ui.l.t("ui.chat_quality_title")));
    let pending_count = interview.pending_findings().count();
    for finding in &interview.findings {
        let mut header = ui.l.t(finding_kind_key(finding.kind)).to_string();
        if !finding.domain.is_empty() {
            header.push_str(" · ");
            header.push_str(&finding.domain);
        }
        header.push_str(" · ");
        header.push_str(&ui.l.t(finding_status_key(finding.status)));
        let mut item = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(ui.micro(header).text_color(p.muted()));
        if let Some(q) = &finding.quote {
            item = item.child(
                ui.micro(ui.l.f("ui.chat_quality_quote", &[("quote", q)]))
                    .text_color(p.muted()),
            );
        }
        if !finding.why.is_empty() {
            item = item.child(ui.body_sm(finding.why.clone()));
        }
        if !finding.question.is_empty() {
            item = item.child(ui.body_sm(finding.question.clone()).text_color(p.muted()));
        }
        if let Some(n) = &finding.note {
            item = item.child(ui.micro(n.clone()).text_color(p.muted()));
        }
        let fid = finding.id.clone();
        if this.areas.chat.fixing_finding.as_deref() == Some(fid.as_str()) {
            let edited = this.areas.chat.finding_goal.read(cx).value();
            item = item
                .child(ui.field_label(ui.l.t("ui.chat_quality_fix_label")))
                .child(
                    ui.field_frame()
                        .child(reveal_input(&this.areas.chat.finding_goal))
                        .child(
                            Textarea::new(&this.areas.chat.finding_goal)
                                .appearance(false)
                                .bordered(false),
                        ),
                )
                .child(
                    ui.micro(ui.l.t("ui.chat_quality_fix_diff"))
                        .text_color(p.muted()),
                );
            let mut diff_box = area::panel(ui);
            let diff_lines = this
                .areas
                .chat
                .finding_diff
                .borrow_mut()
                .get_or_compute(&interview.goal, edited.as_ref());
            for line in diff_lines.iter() {
                let (mark, color) = match line.kind {
                    DiffKind::Same => (" ", p.muted()),
                    DiffKind::Removed => ("−", p.danger()),
                    DiffKind::Added => ("+", p.success()),
                };
                if line.kind == DiffKind::Same || !line.text.trim().is_empty() {
                    diff_box = diff_box.child(
                        ui.mono(format!("{mark} {}", line.text), TEXT_SMALL)
                            .text_color(color),
                    );
                }
            }
            let can_accept = !edited.trim().is_empty() && edited.trim() != interview.goal.trim();
            let id_fix = c.id.clone();
            let fid_fix = fid.clone();
            item = item.child(diff_box).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        area::cta(
                            ui,
                            "chat-quality-fix-accept",
                            ui.l.t("ui.chat_quality_fix_accept"),
                            can_accept,
                            this.focus.get("chat-quality-fix-accept", cx),
                        )
                        .when(can_accept, |b| {
                            b.on_activate(cx, move |this, _, cx| {
                                if let Some(hub) = this.agents(cx) {
                                    let updated =
                                        this.areas.chat.finding_goal.read(cx).value().to_string();
                                    let _ = hub.edit_skill(&id_fix, |state, catalog| {
                                        state.fix_finding(catalog, &fid_fix, &updated, None)
                                    });
                                    this.areas.chat.fixing_finding = None;
                                    this.areas.chat.finding_diff.borrow_mut().clear();
                                    cx.notify();
                                }
                            })
                        }),
                    )
                    .child(
                        ui.btn_secondary(
                            "chat-quality-fix-cancel",
                            ui.l.t("ui.skills_cancel"),
                            this.focus.get("chat-quality-fix-cancel", cx),
                        )
                        .on_activate(cx, |this, _, cx| {
                            this.areas.chat.fixing_finding = None;
                            this.areas.chat.finding_diff.borrow_mut().clear();
                            cx.notify();
                        }),
                    ),
            );
        } else if this.areas.chat.inapplicable_finding.as_deref() == Some(fid.as_str()) {
            let note = this.areas.chat.finding_note.read(cx).value().to_string();
            let can_confirm = !note.trim().is_empty();
            let id_inapp = c.id.clone();
            let fid_inapp = fid.clone();
            item = item
                .child(ui.field_label(ui.l.t("ui.chat_quality_inapplicable_reason")))
                .child(
                    ui.field_frame()
                        .child(reveal_input(&this.areas.chat.finding_note))
                        .child(
                            Textarea::new(&this.areas.chat.finding_note)
                                .appearance(false)
                                .bordered(false),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(
                            area::cta(
                                ui,
                                "chat-quality-inapp-confirm",
                                ui.l.t("ui.chat_quality_inapplicable_confirm"),
                                can_confirm,
                                this.focus.get("chat-quality-inapp-confirm", cx),
                            )
                            .when(can_confirm, |b| {
                                b.on_activate(cx, move |this, _, cx| {
                                    if let Some(hub) = this.agents(cx) {
                                        let reason = this
                                            .areas
                                            .chat
                                            .finding_note
                                            .read(cx)
                                            .value()
                                            .to_string();
                                        let _ = hub.edit_skill(&id_inapp, |state, catalog| {
                                            state.mark_finding_inapplicable(
                                                catalog, &fid_inapp, &reason,
                                            )
                                        });
                                        this.areas.chat.inapplicable_finding = None;
                                        cx.notify();
                                    }
                                })
                            }),
                        )
                        .child(
                            ui.btn_secondary(
                                "chat-quality-inapp-cancel",
                                ui.l.t("ui.skills_cancel"),
                                this.focus.get("chat-quality-inapp-cancel", cx),
                            )
                            .on_activate(cx, |this, _, cx| {
                                this.areas.chat.inapplicable_finding = None;
                                cx.notify();
                            }),
                        ),
                );
        } else {
            let goal_copy = interview.goal.clone();
            let fid_start_fix = fid.clone();
            let fid_start_inapp = fid.clone();
            let note_copy = finding.note.clone().unwrap_or_default();
            let mut actions = div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .child(
                    ui.btn_ghost(
                        eid(format!("chat-quality-fix:{fid}")),
                        ui.l.t("ui.chat_quality_fix"),
                        this.focus.get(format!("chat-quality-fix:{fid}"), cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        this.areas.chat.inapplicable_finding = None;
                        this.areas.chat.fixing_finding = Some(fid_start_fix.clone());
                        let val = goal_copy.clone();
                        this.areas
                            .chat
                            .finding_goal
                            .clone()
                            .update(cx, |i, cx| i.set_value(val, window, cx));
                        cx.notify();
                    }),
                )
                .child(
                    ui.btn_ghost(
                        eid(format!("chat-quality-inapp:{fid}")),
                        ui.l.t("ui.chat_quality_inapplicable"),
                        this.focus.get(format!("chat-quality-inapp:{fid}"), cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        this.areas.chat.fixing_finding = None;
                        this.areas.chat.inapplicable_finding = Some(fid_start_inapp.clone());
                        let val = note_copy.clone();
                        this.areas
                            .chat
                            .finding_note
                            .clone()
                            .update(cx, |i, cx| i.set_value(val, window, cx));
                        cx.notify();
                    }),
                );
            if finding.status != FindingStatus::Pendente {
                let id_pend = c.id.clone();
                let fid_pend = fid.clone();
                actions = actions.child(
                    ui.btn_ghost(
                        eid(format!("chat-quality-pend:{fid}")),
                        ui.l.t("ui.chat_quality_keep_pending"),
                        this.focus.get(format!("chat-quality-pend:{fid}"), cx),
                    )
                    .on_activate(cx, move |this, _, cx| {
                        if let Some(hub) = this.agents(cx) {
                            let _ = hub.edit_skill(&id_pend, |state, _| {
                                state.keep_finding_pending(&fid_pend)
                            });
                            cx.notify();
                        }
                    }),
                );
            }
            if finding.status == FindingStatus::Pendente && pending_count > 1 {
                let id_one = c.id.clone();
                let ids = vec![fid.clone()];
                let turn = ui.l.t("ui.chat_quality_reevaluate_turn").to_string();
                actions = actions.child(
                    ui.btn_ghost(
                        eid(format!("chat-quality-reevaluate:{fid}")),
                        ui.l.t("ui.chat_quality_reevaluate_one"),
                        this.focus.get(format!("chat-quality-reevaluate:{fid}"), cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        let (ids, turn) = (ids.clone(), turn.clone());
                        step(
                            this,
                            id_one.clone(),
                            move |state, catalog| state.reevaluate_findings(catalog, &ids, &turn),
                            window,
                            cx,
                        );
                    }),
                );
            }
            item = item.child(actions);
        }
        out = out.child(item);
    }
    let pending_ids: Vec<String> = interview.pending_findings().map(|f| f.id.clone()).collect();
    if !pending_ids.is_empty() {
        let id_re = c.id.clone();
        let turn = ui.l.t("ui.chat_quality_reevaluate_turn").to_string();
        out = out.child(
            area::cta(
                ui,
                "chat-quality-reevaluate",
                ui.l.t("ui.chat_quality_reevaluate"),
                true,
                this.focus.get("chat-quality-reevaluate", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                let ids = pending_ids.clone();
                let turn = turn.clone();
                step(
                    this,
                    id_re.clone(),
                    move |state, catalog| state.reevaluate_findings(catalog, &ids, &turn),
                    window,
                    cx,
                );
            }),
        );
    }
    let exported = interview.export_prompt_with_pending_findings(&ui.l.t("ui.chat_open_heading"));
    out.child(
        div().flex().child(
            ui.btn_secondary(
                "chat-quality-export-editor",
                ui.l.t("ui.chat_quality_export_editor"),
                this.focus.get("chat-quality-export-editor", cx),
            )
            .on_activate(cx, move |this, window, cx| {
                send_text_to_editor(this, &exported, window, cx);
            }),
        ),
    )
}

/// Investigação de bug (S14): relato visível e editável; sem passos e observado só coleta; correção exige aprovação.
fn bug_investigation_card(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    interview: &Interview,
    bug: &BugInvestigation,
    cx: &Context<PromptLens>,
) -> Div {
    let p = ui.p;
    let normalized = bug.normalized();
    let diagnosis = normalized.diagnosis.as_ref();
    let mut out = area::panel(ui)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(ui.title_md(ui.l.t("ui.chat_bug_title")))
        .child(bug_report_section(this, ui, c, &normalized, cx));
    if !normalized.has_reproduction() {
        out = out.child(area::notice(ui, ui.l.t("ui.chat_bug_collect_only")));
    }
    if diagnosis.is_none_or(|d| !d.certain) {
        out = out.child(area::notice(ui, ui.l.t("ui.chat_bug_uncertain")));
    }
    if let Some(d) = diagnosis {
        if !d.evidence.is_empty() {
            out = out.child(ui.label(ui.l.t("ui.chat_bug_evidence")));
            for item in &d.evidence {
                out = out.child(ui.body_sm(format!("• {item}")));
            }
        }
        if normalized.has_reproduction() {
            if let Some(h) = &d.hypothesis {
                out = out
                    .child(ui.label(ui.l.t("ui.chat_bug_hypothesis")))
                    .child(ui.body_sm(h.clone()));
            }
            if let Some(r) = &d.rival {
                out = out
                    .child(ui.label(ui.l.t("ui.chat_bug_rival")))
                    .child(ui.body_sm(r.clone()).text_color(p.muted()));
            }
        }
        if !d.collect.is_empty() {
            out = out.child(ui.label(ui.l.t("ui.chat_bug_collect_title")));
            for item in &d.collect {
                out = out.child(ui.body_sm(format!("• {item}")).text_color(p.muted()));
            }
        }
    }
    if normalized.can_approve() && !normalized.approved {
        let id_approve = c.id.clone();
        let id_reject = c.id.clone();
        out = out.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    area::cta(
                        ui,
                        "chat-bug-approve",
                        ui.l.t("ui.chat_bug_approve"),
                        true,
                        this.focus.get("chat-bug-approve", cx),
                    )
                    .on_activate(cx, move |this, _, cx| {
                        if let Some(hub) = this.agents(cx) {
                            let _ = hub.edit_skill(&id_approve, |state, _| {
                                state.approve_bug_diagnosis(true)
                            });
                            cx.notify();
                        }
                    }),
                )
                .child(
                    ui.btn_secondary(
                        "chat-bug-reject",
                        ui.l.t("ui.chat_bug_reject"),
                        this.focus.get("chat-bug-reject", cx),
                    )
                    .on_activate(cx, move |this, _, cx| {
                        if let Some(hub) = this.agents(cx) {
                            let _ = hub.edit_skill(&id_reject, |state, _| {
                                state.approve_bug_diagnosis(false)
                            });
                            cx.notify();
                        }
                    }),
                ),
        );
    }
    if normalized.approved {
        let cfg = this
            .areas
            .chat
            .bug_proof_config
            .read(cx)
            .value()
            .to_string();
        let has_cfg = !cfg.trim().is_empty();
        let id_before = c.id.clone();
        let id_after = c.id.clone();
        out = out
            .child(area::notice(ui, ui.l.t("ui.chat_bug_approved_note")))
            .child(area::notice(
                ui,
                ui.l.t(if normalized.regression_proven() {
                    "ui.chat_bug_regression_proven"
                } else {
                    "ui.chat_bug_regression_missing"
                }),
            ))
            .child(ui.field_label(ui.l.t("ui.chat_bug_proof_config")))
            .child(
                ui.field_frame()
                    .child(reveal_input(&this.areas.chat.bug_proof_config))
                    .child(
                        Input::new(&this.areas.chat.bug_proof_config)
                            .appearance(false)
                            .bordered(false),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        ui.btn_secondary_state(
                            "chat-bug-before-fail",
                            ui.l.t("ui.chat_bug_proof_before_fail"),
                            has_cfg,
                            this.focus.get("chat-bug-before-fail", cx),
                        )
                        .when(has_cfg, |b| {
                            b.on_activate(cx, move |this, _, cx| {
                                if let Some(hub) = this.agents(cx) {
                                    let config = this
                                        .areas
                                        .chat
                                        .bug_proof_config
                                        .read(cx)
                                        .value()
                                        .to_string();
                                    let _ = hub.edit_skill(&id_before, |state, catalog| {
                                        state.record_bug_proof(
                                            catalog,
                                            Some(RegressionProof {
                                                config,
                                                result: "fail".into(),
                                            }),
                                            None,
                                        )
                                    });
                                    cx.notify();
                                }
                            })
                        }),
                    )
                    .child(
                        ui.btn_secondary_state(
                            "chat-bug-after-pass",
                            ui.l.t("ui.chat_bug_proof_after_pass"),
                            has_cfg,
                            this.focus.get("chat-bug-after-pass", cx),
                        )
                        .when(has_cfg, |b| {
                            b.on_activate(cx, move |this, _, cx| {
                                if let Some(hub) = this.agents(cx) {
                                    let config = this
                                        .areas
                                        .chat
                                        .bug_proof_config
                                        .read(cx)
                                        .value()
                                        .to_string();
                                    let _ = hub.edit_skill(&id_after, |state, catalog| {
                                        state.record_bug_proof(
                                            catalog,
                                            None,
                                            Some(RegressionProof {
                                                config,
                                                result: "pass".into(),
                                            }),
                                        )
                                    });
                                    cx.notify();
                                }
                            })
                        }),
                    ),
            );
        if let Some(prompt) = interview.bug_fix_prompt(ui.l.lang()) {
            let goal = prompt.clone();
            let conversation = c.clone();
            out = out.child(
                area::cta(
                    ui,
                    "chat-bug-use-fix",
                    ui.l.t("ui.chat_bug_use_fix_prompt"),
                    true,
                    this.focus.get("chat-bug-use-fix", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    send_text_to_editor(this, &prompt, window, cx);
                }),
            );
            out = out.child(
                div().flex().child(
                    ui.btn_secondary(
                        "chat-bug-delegate",
                        ui.l.t("ui.chat_bug_delegate"),
                        this.focus.get("chat-bug-delegate", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        swarm::delegate(this, &goal, &conversation, window, cx);
                    }),
                ),
            );
        }
    }
    out
}

/// Relato de bug sempre visível e corrigível pela pessoa antes de aprovar (S14).
fn bug_report_section(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    bug: &BugInvestigation,
    cx: &Context<PromptLens>,
) -> Div {
    let p = ui.p;
    if !this.areas.chat.bug_editing {
        let missing = ui.l.t("ui.chat_bug_field_missing");
        let mut out = div().flex().flex_col().gap(px(4.));
        for (label_key, val) in [
            ("ui.chat_bug_version", bug.version.as_deref()),
            ("ui.chat_bug_environment", bug.environment.as_deref()),
            ("ui.chat_bug_steps", bug.steps.as_deref()),
            ("ui.chat_bug_expected", bug.expected.as_deref()),
            ("ui.chat_bug_observed", bug.observed.as_deref()),
            ("ui.chat_bug_frequency", bug.frequency.as_deref()),
        ] {
            out = out.child(ui.micro(ui.l.t(label_key)).text_color(p.muted()));
            let shown = val.unwrap_or(&missing).to_string();
            let line = ui.body_sm(shown);
            out = out.child(if val.is_none() {
                line.text_color(p.muted())
            } else {
                line
            });
        }
        let snapshot = bug.clone();
        return out.child(
            div().flex().child(
                ui.btn_ghost(
                    "chat-bug-report-edit",
                    ui.l.t("ui.chat_bug_report_edit"),
                    this.focus.get("chat-bug-report-edit", cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    let s = snapshot.clone();
                    this.areas.chat.bug_version.clone().update(cx, |i, cx| {
                        i.set_value(s.version.unwrap_or_default(), window, cx)
                    });
                    this.areas.chat.bug_environment.clone().update(cx, |i, cx| {
                        i.set_value(s.environment.unwrap_or_default(), window, cx)
                    });
                    this.areas.chat.bug_steps.clone().update(cx, |i, cx| {
                        i.set_value(s.steps.unwrap_or_default(), window, cx)
                    });
                    this.areas.chat.bug_expected.clone().update(cx, |i, cx| {
                        i.set_value(s.expected.unwrap_or_default(), window, cx)
                    });
                    this.areas.chat.bug_observed.clone().update(cx, |i, cx| {
                        i.set_value(s.observed.unwrap_or_default(), window, cx)
                    });
                    this.areas.chat.bug_frequency.clone().update(cx, |i, cx| {
                        i.set_value(s.frequency.unwrap_or_default(), window, cx)
                    });
                    this.areas.chat.bug_editing = true;
                    cx.notify();
                }),
            ),
        );
    }
    let id_save = c.id.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(ui.field_label(ui.l.t("ui.chat_bug_version")))
        .child(
            ui.field_frame()
                .child(reveal_input(&this.areas.chat.bug_version))
                .child(
                    Input::new(&this.areas.chat.bug_version)
                        .appearance(false)
                        .bordered(false),
                ),
        )
        .child(ui.field_label(ui.l.t("ui.chat_bug_environment")))
        .child(
            ui.field_frame()
                .child(reveal_input(&this.areas.chat.bug_environment))
                .child(
                    Input::new(&this.areas.chat.bug_environment)
                        .appearance(false)
                        .bordered(false),
                ),
        )
        .child(ui.field_label(ui.l.t("ui.chat_bug_steps")))
        .child(
            ui.field_frame()
                .child(reveal_input(&this.areas.chat.bug_steps))
                .child(
                    Textarea::new(&this.areas.chat.bug_steps)
                        .appearance(false)
                        .bordered(false),
                ),
        )
        .child(ui.field_label(ui.l.t("ui.chat_bug_expected")))
        .child(
            ui.field_frame()
                .child(reveal_input(&this.areas.chat.bug_expected))
                .child(
                    Input::new(&this.areas.chat.bug_expected)
                        .appearance(false)
                        .bordered(false),
                ),
        )
        .child(ui.field_label(ui.l.t("ui.chat_bug_observed")))
        .child(
            ui.field_frame()
                .child(reveal_input(&this.areas.chat.bug_observed))
                .child(
                    Textarea::new(&this.areas.chat.bug_observed)
                        .appearance(false)
                        .bordered(false),
                ),
        )
        .child(ui.field_label(ui.l.t("ui.chat_bug_frequency")))
        .child(
            ui.field_frame()
                .child(reveal_input(&this.areas.chat.bug_frequency))
                .child(
                    Input::new(&this.areas.chat.bug_frequency)
                        .appearance(false)
                        .bordered(false),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    area::cta(
                        ui,
                        "chat-bug-report-save",
                        ui.l.t("ui.chat_bug_report_save"),
                        true,
                        this.focus.get("chat-bug-report-save", cx),
                    )
                    .on_activate(cx, move |this, _, cx| {
                        if let Some(hub) = this.agents(cx) {
                            let report = BugReport {
                                version: Some(
                                    this.areas.chat.bug_version.read(cx).value().to_string(),
                                ),
                                environment: Some(
                                    this.areas.chat.bug_environment.read(cx).value().to_string(),
                                ),
                                steps: Some(this.areas.chat.bug_steps.read(cx).value().to_string()),
                                expected: Some(
                                    this.areas.chat.bug_expected.read(cx).value().to_string(),
                                ),
                                observed: Some(
                                    this.areas.chat.bug_observed.read(cx).value().to_string(),
                                ),
                                frequency: Some(
                                    this.areas.chat.bug_frequency.read(cx).value().to_string(),
                                ),
                            };
                            let _ = hub.edit_skill(&id_save, |state, catalog| {
                                state.update_bug_report(catalog, report)
                            });
                            this.areas.chat.bug_editing = false;
                            cx.notify();
                        }
                    }),
                )
                .child(
                    ui.btn_secondary(
                        "chat-bug-report-cancel",
                        ui.l.t("ui.skills_cancel"),
                        this.focus.get("chat-bug-report-cancel", cx),
                    )
                    .on_activate(cx, |this, _, cx| {
                        this.areas.chat.bug_editing = false;
                        cx.notify();
                    }),
                ),
        )
}
