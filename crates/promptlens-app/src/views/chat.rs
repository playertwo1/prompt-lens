//! Área **Agentes**: conversas, histórico, retomada e entrevistas.

mod interview;
mod model;
mod panels;
mod side;
mod thread;

use super::area;
use crate::app::{PromptLens, input, textarea};
use crate::i18n::L;
use crate::markdown::{IncrementalMarkdown, has_vertical_scroll_more};
use crate::state::AppState;
use crate::widgets::{Ui, reveal_scroll};
use gpui::{
    AnyElement, Context, Div, ElementId, Entity, IntoElement, ParentElement, ScrollHandle, Styled,
    Subscription, Window, div, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use model::{InterviewView, default_view};
use panels::Panel;
use promptlens_core::agent_hub::{Catalog, SendError};
use promptlens_core::skills::export::{DiffLine, line_diff};
use promptlens_core::skills::interview::AssessmentVerdict;
use promptlens_core::skills::origins::InstructionOrigin;
use promptlens_core::skills::sections::ALLOWED_ANCHOR;
use promptlens_core::skills::session::{SkillError, SkillState, Step};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Cache simples de `line_diff(before, after)` para evitar recalcular LCS O(N*M) a cada frame.
#[derive(Default)]
pub(super) struct CachedLineDiff {
    before: String,
    after: String,
    lines: Rc<Vec<DiffLine>>,
    valid: bool,
}

impl CachedLineDiff {
    pub(super) fn get_or_compute(&mut self, before: &str, after: &str) -> Rc<Vec<DiffLine>> {
        if !self.valid || self.before != before || self.after != after {
            self.before.clear();
            self.before.push_str(before);
            self.after.clear();
            self.after.push_str(after);
            self.lines = Rc::new(line_diff(before, after));
            self.valid = true;
        }
        Rc::clone(&self.lines)
    }

    pub(super) fn clear(&mut self) {
        self.before.clear();
        self.after.clear();
        self.lines = Rc::default();
        self.valid = false;
    }
}

/// Mesmas medidas das colunas de `area::frame`; a conversa precisa da própria rolagem.
const SIDE_WIDTH: f32 = 280.;
const SIDE_WIDTH_NARROW: f32 = 224.;
const NARROW: f32 = 1100.;
const MAIN_MAX_WIDTH: f32 = 820.;

/// Campos e escolhas de tela.
pub struct View {
    composer: Entity<TextareaState>,
    search: Entity<InputState>,
    rename: Entity<InputState>,
    goal: Entity<TextareaState>,
    answer: Entity<TextareaState>,
    reason: Entity<InputState>,
    proposal: Entity<TextareaState>,
    /// Campos e estado local de S11 (Avaliar ideia).
    assess_reason: Entity<TextareaState>,
    assess_verdict: Option<AssessmentVerdict>,
    assess_key: String,
    /// Campos e estado local de S13 (Revisar qualidade).
    fixing_finding: Option<String>,
    finding_goal: Entity<TextareaState>,
    inapplicable_finding: Option<String>,
    finding_note: Entity<TextareaState>,
    /// Campos e estado local de S14 (Investigar bug).
    bug_editing: bool,
    bug_key: String,
    bug_version: Entity<InputState>,
    bug_environment: Entity<InputState>,
    bug_steps: Entity<TextareaState>,
    bug_expected: Entity<InputState>,
    bug_observed: Entity<TextareaState>,
    bug_frequency: Entity<InputState>,
    bug_proof_config: Entity<InputState>,
    /// Campo de edição da seção personalizada de saída (S16).
    section_local: Entity<TextareaState>,
    /// Conversa que a tela está mostrando; o campo de mensagem é o rascunho dela.
    shown: Option<String>,
    panel: Panel,
    interview_view: InterviewView,
    choice: interview::Choice,
    /// Passo da entrevista que já recebeu o foco.
    focused_step: Option<interview::StepMark>,
    proposal_tab: interview::ProposalTab,
    proposal_for: Option<String>,
    renaming: bool,
    archived: bool,
    /// Com entrevista na tela, a coluna mostra decisões; isto volta à lista de conversas.
    show_history: bool,
    hits: Option<HashSet<String>>,
    /// Aviso do último envio, preso à conversa em que aconteceu.
    notice: Option<(String, &'static str)>,
    /// Escolha de versão do roteiro dispensada (Cancelar) para esta conversa/referência (S8).
    version_choice_dismissed: Option<String>,
    invite_dismissed: bool,
    retention: u32,
    /// Ignora a leitura de fonte que a pessoa já abandonou.
    load_seq: u64,
    scroll: ScrollHandle,
    markdown: RefCell<HashMap<String, IncrementalMarkdown>>,
    proposal_diff: RefCell<CachedLineDiff>,
    finding_diff: RefCell<CachedLineDiff>,
    state_watch: Option<Subscription>,
}

impl View {
    pub fn new(window: &mut Window, cx: &mut Context<PromptLens>, l: L) -> Self {
        let hint = l.t("ui.chat_composer_hint");
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 6)
                .submit_on_enter(true)
                .placeholder(hint)
        });
        Self {
            composer,
            search: input(window, cx, &l.t("ui.chat_search")),
            rename: input(window, cx, &l.t("ui.chat_rename_hint")),
            goal: textarea(window, cx, &l.t("ui.chat_goal_label"), (2, 6)),
            answer: textarea(window, cx, &l.t("ui.chat_answer_label"), (2, 6)),
            reason: input(window, cx, &l.t("ui.chat_reason_label")),
            proposal: textarea(window, cx, &l.t("ui.chat_proposal_tab"), (8, 24)),
            assess_reason: textarea(window, cx, &l.t("ui.chat_assess_reason_label"), (2, 4)),
            assess_verdict: None,
            assess_key: String::new(),
            fixing_finding: None,
            finding_goal: textarea(window, cx, &l.t("ui.chat_quality_fix_label"), (3, 8)),
            inapplicable_finding: None,
            finding_note: textarea(
                window,
                cx,
                &l.t("ui.chat_quality_inapplicable_reason"),
                (2, 4),
            ),
            bug_editing: false,
            bug_key: String::new(),
            bug_version: input(window, cx, &l.t("ui.chat_bug_version")),
            bug_environment: input(window, cx, &l.t("ui.chat_bug_environment")),
            bug_steps: textarea(window, cx, &l.t("ui.chat_bug_steps"), (2, 6)),
            bug_expected: input(window, cx, &l.t("ui.chat_bug_expected")),
            bug_observed: textarea(window, cx, &l.t("ui.chat_bug_observed"), (2, 6)),
            bug_frequency: input(window, cx, &l.t("ui.chat_bug_frequency")),
            bug_proof_config: input(window, cx, &l.t("ui.chat_bug_proof_config")),
            section_local: textarea(
                window,
                cx,
                &l.f(
                    "ui.section_editor_local_label",
                    &[("anchor", ALLOWED_ANCHOR)],
                ),
                (4, 12),
            ),
            shown: None,
            panel: Panel::None,
            interview_view: InterviewView::Messages,
            choice: interview::Choice::default(),
            focused_step: None,
            proposal_tab: interview::ProposalTab::default(),
            proposal_for: None,
            renaming: false,
            archived: false,
            show_history: false,
            hits: None,
            notice: None,
            version_choice_dismissed: None,
            invite_dismissed: false,
            retention: 0,
            load_seq: 0,
            scroll: ScrollHandle::new(),
            markdown: RefCell::default(),
            proposal_diff: RefCell::default(),
            finding_diff: RefCell::default(),
            state_watch: None,
        }
    }

    pub fn subscribe(
        &self,
        window: &mut Window,
        cx: &mut Context<PromptLens>,
    ) -> Vec<Subscription> {
        // O estado do app só existe depois da construção da janela.
        cx.defer_in(window, |this, window, cx| {
            let st = this.st.clone();
            this.areas.chat.state_watch =
                Some(cx.observe_in(&st, window, |this, _, window, cx| {
                    sync(this, window, cx);
                }));
            sync(this, window, cx);
        });
        let notify = |this: &mut PromptLens,
                      _: &Entity<TextareaState>,
                      event: &InputEvent,
                      _: &mut Window,
                      cx: &mut Context<PromptLens>| {
            let _ = this;
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        };
        vec![
            cx.subscribe_in(
                &self.composer,
                window,
                |this, field, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        let text = field.read(cx).value().to_string();
                        if let (Some(hub), Some(id)) =
                            (this.agents(cx), this.areas.chat.shown.clone())
                        {
                            hub.edit_draft(&id, |draft| draft.text = text);
                        }
                    }
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    } => send(this, window, cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &self.search,
                window,
                |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        side::search(this, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &self.rename,
                window,
                |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        thread::save_rename(this, window, cx);
                    }
                },
            ),
            cx.subscribe_in(&self.goal, window, notify),
            cx.subscribe_in(&self.answer, window, notify),
            cx.subscribe_in(&self.assess_reason, window, notify),
            cx.subscribe_in(&self.finding_goal, window, notify),
            cx.subscribe_in(&self.finding_note, window, notify),
            cx.subscribe_in(&self.bug_steps, window, notify),
            cx.subscribe_in(&self.bug_observed, window, notify),
            cx.subscribe_in(
                &self.bug_proof_config,
                window,
                |_, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                },
            ),
            cx.subscribe_in(
                &self.proposal,
                window,
                |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        interview::save_proposal(this, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &self.section_local,
                window,
                |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        panels::clear_section_feedback(this);
                        cx.notify();
                    }
                },
            ),
        ]
    }

    pub fn set_placeholders(&self, l: L, window: &mut Window, cx: &mut Context<PromptLens>) {
        for (field, key) in [
            (&self.composer, "ui.chat_composer_hint"),
            (&self.goal, "ui.chat_goal_label"),
            (&self.answer, "ui.chat_answer_label"),
            (&self.proposal, "ui.chat_proposal_tab"),
            (&self.assess_reason, "ui.chat_assess_reason_label"),
            (&self.finding_goal, "ui.chat_quality_fix_label"),
            (&self.finding_note, "ui.chat_quality_inapplicable_reason"),
            (&self.bug_steps, "ui.chat_bug_steps"),
            (&self.bug_observed, "ui.chat_bug_observed"),
        ] {
            field.update(cx, |i, cx| i.set_placeholder(l.t(key), window, cx));
        }
        for (field, key) in [
            (&self.search, "ui.chat_search"),
            (&self.rename, "ui.chat_rename_hint"),
            (&self.reason, "ui.chat_reason_label"),
            (&self.bug_version, "ui.chat_bug_version"),
            (&self.bug_environment, "ui.chat_bug_environment"),
            (&self.bug_expected, "ui.chat_bug_expected"),
            (&self.bug_frequency, "ui.chat_bug_frequency"),
            (&self.bug_proof_config, "ui.chat_bug_proof_config"),
        ] {
            field.update(cx, |i, cx| i.set_placeholder(l.t(key), window, cx));
        }
        let section_hint = l.f(
            "ui.section_editor_local_label",
            &[("anchor", ALLOWED_ANCHOR)],
        );
        self.section_local
            .update(cx, |i, cx| i.set_placeholder(section_hint, window, cx));
    }
}

fn eid(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// Ajusta os campos ao estado do serviço: troca de conversa, rascunho, pergunta e rolagem.
fn sync(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let current = hub.chat().current_id();
    let switched = current != this.areas.chat.shown;
    // Lido antes de trocar o conteúdo: quem estava no fim continua no fim.
    let at_end = {
        let scroll = &this.areas.chat.scroll;
        !has_vertical_scroll_more(
            f32::from(scroll.max_offset().y),
            f32::from(scroll.offset().y),
        )
    };
    let state = current.as_deref().map(|id| hub.skill(id));
    if switched {
        // Conversa vazia e sem nada escrito não fica para trás na lista.
        if let Some(old) = this.areas.chat.shown.take()
            && let Some(c) = hub.chat().get(&old)
            && c.turns.is_empty()
            && !c.is_private()
            && c.skill_state.is_none()
            && hub.draft(&old) == Default::default()
        {
            hub.close_conversation(&old);
        }
        let v = &mut this.areas.chat;
        v.shown.clone_from(&current);
        v.panel = Panel::None;
        v.renaming = false;
        v.show_history = false;
        v.proposal_tab = Default::default();
        v.proposal_for = None;
        v.choice = Default::default();
        v.focused_step = None;
        v.version_choice_dismissed = None;
        v.assess_verdict = None;
        v.assess_key.clear();
        v.fixing_finding = None;
        v.inapplicable_finding = None;
        v.bug_editing = false;
        v.bug_key.clear();
        let proof_config = v.bug_proof_config.clone();
        let section_local = v.section_local.clone();
        v.load_seq += 1;
        v.markdown.borrow_mut().clear();
        v.proposal_diff.borrow_mut().clear();
        v.finding_diff.borrow_mut().clear();
        v.interview_view = match &state {
            Some(Ok(state)) => default_view(state),
            _ => InterviewView::Messages,
        };
        // A configuração da prova e o trecho local são da conversa anterior; limpa ao trocar.
        proof_config.update(cx, |i, cx| i.set_value("", window, cx));
        section_local.update(cx, |i, cx| i.set_value("", window, cx));
    }
    let draft = current
        .as_deref()
        .map(|id| hub.draft(id).text)
        .unwrap_or_default();
    let composer = this.areas.chat.composer.clone();
    if composer.read(cx).value() != draft.as_str() {
        composer.update(cx, |i, cx| i.set_value(draft, window, cx));
    }
    let mut running = false;
    if let Some(id) = current.as_deref() {
        running = hub
            .chat()
            .get(id)
            .is_some_and(|c| c.active_request().is_some());
        if let Some(Ok(state)) = &state {
            interview::load_fields(this, id, state, window, cx);
            interview::follow_step(this, id, window, cx);
        }
    }
    if switched || (running && at_end) {
        this.areas.chat.scroll.scroll_to_bottom();
    }
    cx.notify();
}

/// Foco no passo da entrevista, se ela estiver na tela; senão, no campo de mensagem.
fn focus_main(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if !interview::focus_step(this, window, cx) {
        focus_composer(this, window, cx);
    }
}

fn show_view(
    this: &mut PromptLens,
    view: InterviewView,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.areas.chat.interview_view = view;
    this.areas.chat.show_history = false;
    focus_main(this, window, cx);
    cx.notify();
}

fn focus_composer(this: &PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let composer = this.areas.chat.composer.clone();
    composer.update(cx, |i, cx| i.focus(window, cx));
}

/// Envia o rascunho da conversa. Com anexos, mostra antes o que vai sair.
fn send(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(id) = hub.chat().current_id() else {
        return;
    };
    let draft = hub.draft(&id);
    if !draft.attachments.is_empty() {
        panels::open_preview(this, &id, false, false, window, cx);
        return;
    }
    dispatch_send(this, id, draft.text, window, cx);
}

fn dispatch_send(
    this: &mut PromptLens,
    id: String,
    text: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.areas.chat.notice = None;
    this.areas.chat.scroll.scroll_to_bottom();
    let conversation = id.clone();
    this.run_agent(
        window,
        cx,
        |hub| async move { hub.send(&id, &text).await },
        move |this, result, _, _| report(this, conversation, result),
    );
}

fn dispatch_send_with_origins(
    this: &mut PromptLens,
    id: String,
    text: String,
    expected_origins: Vec<InstructionOrigin>,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.areas.chat.notice = None;
    this.areas.chat.scroll.scroll_to_bottom();
    let conversation = id.clone();
    this.run_agent(
        window,
        cx,
        move |hub| async move { hub.send_with_origins(&id, &text, &expected_origins).await },
        move |this, result, window, cx| {
            if matches!(result, Err(SendError::OriginsChanged))
                && this.areas.chat.shown.as_deref() == Some(conversation.as_str())
            {
                panels::open_preview(this, &conversation, false, true, window, cx);
                return;
            }
            report(this, conversation, result);
        },
    );
}

fn resend(this: &mut PromptLens, id: String, window: &mut Window, cx: &mut Context<PromptLens>) {
    this.areas.chat.notice = None;
    this.areas.chat.panel = Panel::None;
    this.areas.chat.scroll.scroll_to_bottom();
    let conversation = id.clone();
    this.run_agent(
        window,
        cx,
        |hub| async move { hub.resend(&id).await },
        move |this, result, _, _| report(this, conversation, result),
    );
}

/// Ação de skill que pode pedir a próxima resposta.
fn step<F>(
    this: &mut PromptLens,
    id: String,
    action: F,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) where
    F: FnOnce(&mut SkillState, &Catalog) -> Result<Step, SkillError> + Send + 'static,
{
    this.areas.chat.notice = None;
    let conversation = id.clone();
    this.run_agent(
        window,
        cx,
        |hub| async move { hub.step_skill(&id, action).await },
        move |this, result, _, _| report(this, conversation, result),
    );
}

fn report(this: &mut PromptLens, conversation: String, result: Result<(), SendError>) {
    if matches!(
        result,
        Err(SendError::Skill(SkillError::SkillVersionChanged))
    ) {
        this.areas.chat.version_choice_dismissed = None;
        this.areas.chat.notice = None;
        return;
    }
    this.areas.chat.notice = result
        .err()
        .map(|e| (conversation, model::send_error_key(e)));
}

/// Abre a escolha de começar uma skill na conversa atual.
pub(super) fn start_skill(
    this: &mut PromptLens,
    skill_id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    sync(this, window, cx);
    panels::open_start(this, skill_id, window, cx);
}

/// Ação principal da tela (`Ctrl+Enter`).
pub fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    if this.areas.chat.renaming {
        thread::save_rename(this, window, cx);
        return;
    }
    if this.areas.chat.panel != Panel::None {
        panels::confirm(this, window, cx);
        return;
    }
    let Some(id) = hub.chat().current_id() else {
        return;
    };
    let interviewing = this.areas.chat.interview_view != InterviewView::Messages
        && hub.skill(&id).is_ok_and(|s| s.interview.is_some());
    if interviewing {
        interview::primary(this, &id, window, cx);
    } else {
        send(this, window, cx);
    }
}

/// `Esc`: verdadeiro se voltou um passo dentro da área.
pub fn back(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) -> bool {
    let Some(hub) = this.agents(cx) else {
        return false;
    };
    if this.areas.chat.renaming {
        this.areas.chat.renaming = false;
        focus_main(this, window, cx);
    } else if this.areas.chat.panel != Panel::None {
        panels::back(this);
        if this.areas.chat.panel == Panel::None {
            focus_main(this, window, cx);
        }
    } else {
        let state = hub.chat().current_id().and_then(|id| hub.skill(&id).ok());
        let home = state.as_ref().map(default_view);
        let view = this.areas.chat.interview_view;
        let next = match view {
            InterviewView::Decisions => Some(InterviewView::Interview),
            InterviewView::Messages if home == Some(InterviewView::Interview) => home,
            _ => None,
        };
        let Some(next) = next else {
            return false;
        };
        show_view(this, next, window, cx);
    }
    cx.notify();
    true
}

/// A área acabou de ser aberta.
pub fn entered(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    sync(this, window, cx);
    if this.areas.chat.panel == Panel::None {
        focus_main(this, window, cx);
    }
}

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let Some(hub) = s.agents() else {
        return area::frame("chat", ui, width, div(), area::unavailable(ui, s));
    };
    let side = side::render(this, ui, s, hub, cx);
    let conversation = hub.chat().current_id().and_then(|id| hub.chat().get(&id));
    let (main, footer) = if this.areas.chat.panel != Panel::None {
        (
            panels::render(this, ui, s, hub, conversation.as_ref(), cx),
            None,
        )
    } else {
        thread::render(this, ui, s, hub, conversation.as_ref(), cx)
    };
    layout(this, ui, width, side, main, footer)
}

/// Coluna de conversas, leitura com rolagem própria e o campo de mensagem fixo embaixo.
fn layout(
    this: &PromptLens,
    ui: &Ui,
    width: f32,
    side: Div,
    main: Div,
    footer: Option<Div>,
) -> AnyElement {
    let side_width = if width < NARROW {
        SIDE_WIDTH_NARROW
    } else {
        SIDE_WIDTH
    };
    let column = |d: Div| {
        d.flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .max_w(px(MAIN_MAX_WIDTH))
            .px(px(28.))
    };
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .child(area::FocusScroll {
            id: "chat-side".into(),
            area: div()
                .w(px(side_width))
                .flex_none()
                .h_full()
                .border_r_1()
                .border_color(ui.p.border()),
            content: side.flex().flex_col().gap(px(8.)).p(px(18.)),
        })
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(reveal_scroll(
                    div().id("chat-scroll").flex_1().min_h_0(),
                    &this.areas.chat.scroll,
                    column(main).gap(px(14.)).py(px(18.)),
                ))
                .children(footer.map(|f| {
                    div()
                        .flex_none()
                        .border_t_1()
                        .border_color(ui.p.border())
                        .child(column(f).gap(px(8.)).py(px(10.)))
                })),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::CachedLineDiff;
    use std::rc::Rc;

    #[test]
    fn cached_line_diff_reuses_rc_on_identical_inputs_and_invalidates_on_change() {
        let mut cache = CachedLineDiff::default();
        let first = cache.get_or_compute("a\nb", "a\nc");
        let second = cache.get_or_compute("a\nb", "a\nc");
        assert!(Rc::ptr_eq(&first, &second));

        let third = cache.get_or_compute("a\nb", "a\nd");
        assert!(!Rc::ptr_eq(&first, &third));

        cache.clear();
        let fourth = cache.get_or_compute("a\nb", "a\nd");
        assert!(!Rc::ptr_eq(&third, &fourth));
    }
}
