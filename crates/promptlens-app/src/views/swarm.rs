//! Área **Enxame**: Criador de Prompts reutilizáveis para `/swarm`, `/boost`, `/teamwork` e `@subagent`,
//! com acesso somente leitura ao histórico de enxames já salvos em disco.
//!
//! A IA configurada monta o prompt a partir do pedido; nada aqui inicia agentes. Falha vira erro com
//! **Tentar de novo**, nunca um molde fixo.

mod assist;
mod logic;
mod plan;
mod run;

use super::area;
use crate::app::{self, PromptLens};
use crate::i18n::L;
use crate::markdown::IncrementalMarkdown;
use crate::state::{AppState, Tab};
use crate::theme::{RADIUS_MD, RADIUS_SM};
use crate::widgets::Ui;
use gpui::{
    AnyElement, ClipboardItem, Context, Div, ElementId, Entity, EventEmitter, ParentElement,
    SharedString, Styled, Subscription, Window, div, px,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use logic::{GenMode, Screen};
pub use logic::{needs_improve_overwrite_confirm, template_glyph, template_title_key};
use promptlens_core::agent_chat::Conversation;
use promptlens_core::agent_hub::AgentHub;
use promptlens_core::context::CancellationToken;
use promptlens_core::quick::MAX_QUICK_TEXT_CHARS;
use promptlens_core::storage::{Storage, load_swarm_draft, save_swarm_draft};
use promptlens_core::swarm::advisor::SliceWarning;
use promptlens_core::swarm::{
    SwarmEnhanceError, SwarmEnhanceRequest, SwarmEnhanceResult, SwarmPromptDraft, SwarmTemplateId,
    TeamworkPath, swarm_context_blocks,
};
use std::cell::RefCell;
use std::time::Duration;

pub(super) const CLEAR_CONFIRM_KEY: &str = "swarm-clear";
pub(super) const IMPROVE_CONFIRM_KEY: &str = "swarm-open-improve";

/// Campos e rascunho local do Criador de Prompts de Enxame e estado da leitura de histórico.
pub struct View {
    pub(super) screen: Screen,
    draft: SwarmPromptDraft,
    draft_revision: u64,
    cache: RefCell<logic::BuilderCache>,
    /// Última sequência de revogação de fontes já aplicada a `draft.context_notes`.
    pub(super) drop_cursor: u64,
    pub(super) goal: Entity<TextareaState>,
    pub(super) slices: Entity<TextareaState>,
    pub(super) constraints: Entity<TextareaState>,
    pub(super) verification: Entity<TextareaState>,
    pub(super) verifier_model: Entity<InputState>,
    pub(super) teamwork_done: Entity<InputState>,
    pub(super) teamwork_keep: Entity<InputState>,
    pub(super) teamwork_check: Entity<InputState>,
    pub(super) subagent_target: Entity<InputState>,
    pub(super) quiz: assist::Quiz,
    /// Campos opcionais da única linha de contrato aberta: nome, não tocar, depende, pronto, entrega.
    pub(super) contract: [Entity<InputState>; 5],
    pub(super) contract_open: Option<usize>,
    pub(super) sources_open: bool,
    pub(super) copied_feedback: bool,
    copied_feedback_gen: u64,
    pub(super) notice: Option<&'static str>,
    pub(super) gen_mode: GenMode,
    /// Modelos marcados no modo Combinado, na ordem da escolha.
    pub(super) combined: Vec<SwarmTemplateId>,
    pub(super) details_open: bool,
    pub(super) refinement: Entity<InputState>,
    pub(super) result_editor: Entity<TextareaState>,
    /// Geração em andamento. Cancelada e descartada quando os campos são limpos.
    pub(super) generating: Option<CancellationToken>,
    pub(super) error: Option<SwarmEnhanceError>,
    /// Último resultado e a `draft_revision` que o gerou.
    pub(super) result: Option<(u64, SwarmEnhanceResult)>,
    /// Só um texto do histórico aparece por vez.
    pub(super) markdown: RefCell<IncrementalMarkdown>,
}

impl View {
    pub fn new(window: &mut Window, cx: &mut Context<PromptLens>, l: L) -> Self {
        let draft = load_swarm_draft(&Storage::default_dir())
            .ok()
            .flatten()
            .unwrap_or_default();
        let goal_val = draft.goal.clone();
        let slices_val = draft
            .slices
            .iter()
            .map(|s| s.owns.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let constraints_val = draft.constraints.join("\n");
        let verification_val = draft.verification.clone();
        let verifier_model_val = draft.verifier_model.clone();
        let teamwork_done_val = draft.teamwork_done.clone();
        let teamwork_keep_val = draft.teamwork_keep.clone();
        let teamwork_check_val = draft.teamwork_check.clone();
        let subagent_target_val = if draft.subagent_target.trim().is_empty() {
            "research".to_string()
        } else {
            draft.subagent_target.clone()
        };
        let view = Self {
            screen: Screen::default(),
            goal: app::textarea(window, cx, &l.t("ui.swarm_goal_hint"), (2, 6)),
            slices: app::textarea(
                window,
                cx,
                &l.t(logic::slices_hint_key(draft.template, draft.teamwork_path)),
                (2, 8),
            ),
            constraints: app::textarea(window, cx, &l.t("ui.swarm_constraints_hint"), (2, 6)),
            verification: app::textarea(window, cx, &l.t("ui.swarm_verification_hint"), (2, 5)),
            verifier_model: app::input(window, cx, &l.t("ui.swarm_verifier_model_hint")),
            teamwork_done: app::input(window, cx, &l.t("ui.swarm_tw_done_hint")),
            teamwork_keep: app::input(window, cx, &l.t("ui.swarm_tw_keep_hint")),
            teamwork_check: app::input(window, cx, &l.t("ui.swarm_tw_check_hint")),
            subagent_target: app::input(window, cx, &l.t("ui.swarm_subagent_target_hint")),
            draft,
            draft_revision: 0,
            cache: RefCell::default(),
            drop_cursor: 0,
            quiz: assist::Quiz::default(),
            contract: assist::CONTRACT_HINTS.map(|key| app::input(window, cx, &l.t(key))),
            contract_open: None,
            sources_open: false,
            copied_feedback: false,
            copied_feedback_gen: 0,
            notice: None,
            gen_mode: GenMode::Manual,
            combined: Vec::new(),
            details_open: false,
            refinement: app::input(window, cx, &l.t("ui.swarm_refinement_hint")),
            result_editor: app::textarea(window, cx, "", (8, 20)),
            generating: None,
            error: None,
            result: None,
            markdown: RefCell::default(),
        };
        if !goal_val.is_empty() {
            view.goal
                .update(cx, |i, cx| i.set_value(goal_val, window, cx));
        }
        if !slices_val.is_empty() {
            view.slices
                .update(cx, |i, cx| i.set_value(slices_val, window, cx));
        }
        if !constraints_val.is_empty() {
            view.constraints
                .update(cx, |i, cx| i.set_value(constraints_val, window, cx));
        }
        if !verification_val.is_empty() {
            view.verification
                .update(cx, |i, cx| i.set_value(verification_val, window, cx));
        }
        if !verifier_model_val.is_empty() {
            view.verifier_model
                .update(cx, |i, cx| i.set_value(verifier_model_val, window, cx));
        }
        if !teamwork_done_val.is_empty() {
            view.teamwork_done
                .update(cx, |i, cx| i.set_value(teamwork_done_val, window, cx));
        }
        if !teamwork_keep_val.is_empty() {
            view.teamwork_keep
                .update(cx, |i, cx| i.set_value(teamwork_keep_val, window, cx));
        }
        if !teamwork_check_val.is_empty() {
            view.teamwork_check
                .update(cx, |i, cx| i.set_value(teamwork_check_val, window, cx));
        }
        view.subagent_target
            .update(cx, |i, cx| i.set_value(subagent_target_val, window, cx));
        view
    }

    pub(super) fn draft(&self) -> &SwarmPromptDraft {
        &self.draft
    }

    pub(super) fn draft_mut(&mut self) -> &mut SwarmPromptDraft {
        self.draft_revision = self.draft_revision.wrapping_add(1);
        self.clear_copied_feedback();
        &mut self.draft
    }

    pub(super) fn clear_copied_feedback(&mut self) {
        self.copied_feedback = false;
        self.copied_feedback_gen = self.copied_feedback_gen.wrapping_add(1);
    }

    pub(super) fn reset_feedback(&mut self) {
        self.clear_copied_feedback();
        self.notice = None;
    }

    /// O modelo aparece marcado no modo atual?
    pub(super) fn is_picked(&self, id: SwarmTemplateId) -> bool {
        match self.gen_mode {
            GenMode::Manual => self.draft.template == id,
            GenMode::Combined => self.combined.contains(&id),
            GenMode::Auto => false,
        }
    }

    pub(super) fn slice_warnings(&self) -> Vec<SliceWarning> {
        self.cache
            .borrow_mut()
            .slice_warnings(self.draft_revision, &self.draft.slices)
    }

    pub(super) fn cached_runs(
        &self,
        hub: &AgentHub,
    ) -> std::sync::Arc<[std::sync::Arc<promptlens_core::swarm::SwarmRun>]> {
        let rev = hub.swarm().revision();
        self.cache
            .borrow_mut()
            .cached_runs(rev, || hub.swarm().runs())
    }
    pub fn subscribe(
        &self,
        window: &mut Window,
        cx: &mut Context<PromptLens>,
    ) -> Vec<Subscription> {
        let mut subscriptions = vec![
            on_change(&self.goal, window, cx, |this, _, cx| {
                let value = this.areas.swarm.goal.read(cx).value().to_string();
                this.areas.swarm.draft_mut().goal = value;
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
            on_change(&self.slices, window, cx, |this, _, cx| {
                let raw = this.areas.swarm.slices.read(cx).value().to_string();
                let view = &mut this.areas.swarm;
                let merged = logic::merge_slices(&view.draft().slices, &logic::parse_lines(&raw));
                if let Some(open) = view.contract_open
                    && view.draft().slices.get(open) != merged.get(open)
                {
                    view.contract_open = None;
                }
                view.draft_mut().slices = merged;
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
            on_change(&self.constraints, window, cx, |this, _, cx| {
                let raw = this.areas.swarm.constraints.read(cx).value().to_string();
                this.areas.swarm.draft_mut().constraints = logic::parse_lines(&raw);
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
            on_change(&self.verification, window, cx, |this, _, cx| {
                let value = this.areas.swarm.verification.read(cx).value().to_string();
                this.areas.swarm.draft_mut().verification = value;
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
            on_change(&self.verifier_model, window, cx, |this, _, cx| {
                let value = this.areas.swarm.verifier_model.read(cx).value().to_string();
                this.areas.swarm.draft_mut().verifier_model = value;
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
            on_change(&self.teamwork_done, window, cx, |this, _, cx| {
                let value = this.areas.swarm.teamwork_done.read(cx).value().to_string();
                this.areas.swarm.draft_mut().teamwork_done = value;
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
            on_change(&self.teamwork_keep, window, cx, |this, _, cx| {
                let value = this.areas.swarm.teamwork_keep.read(cx).value().to_string();
                this.areas.swarm.draft_mut().teamwork_keep = value;
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
            on_change(&self.teamwork_check, window, cx, |this, _, cx| {
                let value = this.areas.swarm.teamwork_check.read(cx).value().to_string();
                this.areas.swarm.draft_mut().teamwork_check = value;
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
            on_change(&self.subagent_target, window, cx, |this, _, cx| {
                let value = this
                    .areas
                    .swarm
                    .subagent_target
                    .read(cx)
                    .value()
                    .to_string();
                this.areas.swarm.draft_mut().subagent_target = value;
                this.areas.swarm.copied_feedback = false;
                this.areas.swarm.notice = None;
                persist_draft(this, cx);
            }),
        ];
        subscriptions.push(on_change(&self.result_editor, window, cx, |this, _, _| {
            this.areas.swarm.clear_copied_feedback();
        }));
        for (field, input) in self.contract.iter().enumerate() {
            subscriptions.push(on_change(input, window, cx, move |this, _, cx| {
                let view = &mut this.areas.swarm;
                let value = view.contract[field].read(cx).value().to_string();
                if let Some(open) = view.contract_open
                    && open < view.draft().slices.len()
                {
                    *assist::contract_field(&mut view.draft_mut().slices[open], field) = value;
                    view.copied_feedback = false;
                    view.notice = None;
                    persist_draft(this, cx);
                }
            }));
        }
        subscriptions
    }

    pub fn set_placeholders(&self, l: L, window: &mut Window, cx: &mut Context<PromptLens>) {
        self.goal.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_goal_hint"), window, cx)
        });
        self.slices.update(cx, |i, cx| {
            i.set_placeholder(
                l.t(logic::slices_hint_key(
                    self.draft.template,
                    self.draft.teamwork_path,
                )),
                window,
                cx,
            )
        });
        self.constraints.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_constraints_hint"), window, cx)
        });
        self.verification.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_verification_hint"), window, cx)
        });
        self.verifier_model.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_verifier_model_hint"), window, cx)
        });
        self.teamwork_done.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_tw_done_hint"), window, cx)
        });
        self.teamwork_keep.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_tw_keep_hint"), window, cx)
        });
        self.teamwork_check.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_tw_check_hint"), window, cx)
        });
        self.subagent_target.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_subagent_target_hint"), window, cx)
        });
        self.refinement.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.swarm_refinement_hint"), window, cx)
        });
        for (input, key) in self.contract.iter().zip(assist::CONTRACT_HINTS) {
            input.update(cx, |i, cx| i.set_placeholder(l.t(key), window, cx));
        }
    }

    /// Aplica revogações de fontes pendentes às notas do rascunho atual.
    pub(crate) fn sync_dropped_sources(&mut self, hub: &AgentHub) {
        let (next_cursor, dropped) = hub.swarm().dropped_sources_since(self.drop_cursor);
        self.drop_cursor = next_cursor;
        if self.draft.drop_sources(&dropped) {
            self.draft_revision = self.draft_revision.wrapping_add(1);
            self.clear_copied_feedback();
        }
    }
}

fn on_change<T: EventEmitter<InputEvent> + 'static>(
    entity: &Entity<T>,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    handler: impl Fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>) + 'static,
) -> Subscription {
    cx.subscribe_in(
        entity,
        window,
        move |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                handler(this, window, cx);
                cx.notify();
            }
        },
    )
}

/// Ação principal da tela (`Ctrl+Enter`).
pub fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    match this.areas.swarm.screen.clone() {
        Screen::Builder => generate(this, window, cx),
        Screen::Runs => {}
        Screen::Run(id) => run::confirm_run(this, &id, window, cx),
        Screen::Output { run, target } => run::confirm_output(this, &run, &target, window, cx),
    }
}

/// `Esc`: verdadeiro se voltou um passo dentro da área.
pub fn back(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) -> bool {
    let Some(previous) = logic::back_of(&this.areas.swarm.screen) else {
        return false;
    };
    go(this, previous, window, cx);
    true
}

/// A área acabou de ser aberta.
pub fn entered(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let screen = this.areas.swarm.screen.clone();
    let fallback = match (&screen, this.agents(cx)) {
        (Screen::Builder, _) => None,
        (Screen::Runs, Some(hub)) => (hub.swarm().runs().is_empty()
            && hub.swarm().unreadable() == 0)
            .then_some(Screen::Builder),
        (Screen::Run(id) | Screen::Output { run: id, .. }, Some(hub)) => {
            if hub.swarm().run(id).is_some() {
                None
            } else if !hub.swarm().runs().is_empty() || hub.swarm().unreadable() > 0 {
                Some(Screen::Runs)
            } else {
                Some(Screen::Builder)
            }
        }
        (_, None) => Some(Screen::Builder),
    };
    let next = fallback.unwrap_or(screen);
    if next == Screen::Builder {
        this.areas.swarm.screen = Screen::Builder;
        this.areas
            .swarm
            .goal
            .clone()
            .update(cx, |i, cx| i.focus(window, cx));
    } else {
        go(this, next, window, cx);
    }
}

/// Abre uma subtela da área e limpa avisos transitórios.
pub(super) fn go(
    this: &mut PromptLens,
    screen: Screen,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let view = &mut this.areas.swarm;
    view.screen = screen;
    view.reset_feedback();
    if matches!(view.screen, Screen::Builder | Screen::Runs) {
        view.sources_open = false;
    }
    if view.screen == Screen::Builder {
        view.goal.clone().update(cx, |i, cx| i.focus(window, cx));
    }
    cx.notify();
}

pub(super) fn open_runs(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    go(this, Screen::Runs, window, cx);
}

pub(super) fn open_run(
    this: &mut PromptLens,
    id: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    go(this, Screen::Run(id), window, cx);
}

/// Leva um pedido da conversa aberta para o Criador de Prompts com o objetivo pré-preenchido,
/// sem executar nada nem chamar LLM.
pub(super) fn delegate(
    this: &mut PromptLens,
    goal: &str,
    conversation: &Conversation,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let l = this.st.read(cx).l();
    this.set_tab(Tab::Swarm, window, cx);
    this.areas.swarm.screen = Screen::Builder;
    let notes = plan::conversation_notes(conversation, l);
    let next = logic::delegated_draft(this.areas.swarm.draft(), goal, notes);
    *this.areas.swarm.draft_mut() = next;
    reset_builder_inputs(this, goal, window, cx);
    persist_draft(this, cx);
    cx.notify();
}

pub(super) fn persist_draft(this: &PromptLens, cx: &Context<PromptLens>) {
    let dir = this.storage_dir(cx);
    let draft = this.areas.swarm.draft().without_context_notes();
    cx.background_executor()
        .spawn(async move {
            let _ = save_swarm_draft(&dir, &draft);
        })
        .detach();
}

pub(super) fn select_template(
    this: &mut PromptLens,
    template: SwarmTemplateId,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let l = this.st.read(cx).l();
    let teamwork_path = this.areas.swarm.draft().teamwork_path;
    this.areas.swarm.draft_mut().template = template;
    this.areas.swarm.reset_feedback();
    this.areas.swarm.slices.clone().update(cx, |i, cx| {
        i.set_placeholder(
            l.t(logic::slices_hint_key(template, teamwork_path)),
            window,
            cx,
        )
    });
    persist_draft(this, cx);
    cx.notify();
}

pub(super) fn select_teamwork_path(
    this: &mut PromptLens,
    path: TeamworkPath,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let l = this.st.read(cx).l();
    let template = this.areas.swarm.draft().template;
    this.areas.swarm.draft_mut().teamwork_path = path;
    this.areas.swarm.reset_feedback();
    this.areas.swarm.slices.clone().update(cx, |i, cx| {
        i.set_placeholder(l.t(logic::slices_hint_key(template, path)), window, cx)
    });
    persist_draft(this, cx);
    cx.notify();
}

pub(super) fn set_mode(this: &mut PromptLens, mode: GenMode, cx: &mut Context<PromptLens>) {
    let view = &mut this.areas.swarm;
    if view.gen_mode == mode {
        return;
    }
    if mode == GenMode::Combined && view.combined.is_empty() {
        view.combined.push(view.draft.template);
    }
    view.gen_mode = mode;
    // Muda a revisão: um ajuste não reaproveita o resultado de outro modo.
    view.draft_mut();
    view.error = None;
    view.notice = None;
    cx.notify();
}

/// Escolhe o modelo no modo Manual, ou marca e desmarca no Combinado.
pub(super) fn pick_template(
    this: &mut PromptLens,
    id: SwarmTemplateId,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let view = &mut this.areas.swarm;
    view.error = None;
    if view.gen_mode == GenMode::Combined {
        logic::toggle(&mut view.combined, id);
        view.draft_mut();
        view.notice = None;
        cx.notify();
    } else {
        view.gen_mode = GenMode::Manual;
        select_template(this, id, window, cx);
    }
}

/// Gera, refaz ou tenta de novo com o que está na tela.
pub(super) fn generate(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if this.areas.swarm.generating.is_some() {
        return;
    }
    let lang = this.st.read(cx).l().0;
    let has_agents = this.agents(cx).is_some();
    let view = &mut this.areas.swarm;
    let revision = view.draft_revision;
    let mode = logic::selection(view.gen_mode, view.draft.template, &view.combined);
    let refinement = view.refinement.read(cx).value().trim().to_string();
    let previous_result = view
        .result
        .as_ref()
        .filter(|(made_at, _)| *made_at == revision)
        .map(|_| view.result_editor.read(cx).value().to_string());
    let request = SwarmEnhanceRequest {
        request: view.draft.goal.clone(),
        context: swarm_context_blocks(&view.draft, &mode),
        mode,
        refinement: (!refinement.is_empty()).then_some(refinement),
        previous_result,
        language: logic::lang_code(lang).to_string(),
    };
    view.reset_feedback();
    view.error = None;
    cx.notify();
    if !has_agents {
        view.error = Some(SwarmEnhanceError::NoProvider);
        return;
    }
    let cancel = CancellationToken::new();
    view.generating = Some(cancel.clone());
    let job = cancel.clone();
    this.run_agent(
        window,
        cx,
        move |hub| async move { hub.enhance_with_swarm(&request, &job).await },
        move |this, outcome, window, cx| {
            // Campos limpos durante a geração: o resultado não vale mais.
            if cancel.is_cancelled() {
                return;
            }
            let view = &mut this.areas.swarm;
            view.generating = None;
            match outcome {
                Ok(result) => {
                    let text = result.prompt_markdown.clone();
                    view.result = Some((revision, result));
                    view.result_editor
                        .clone()
                        .update(cx, |i, cx| i.set_value(text, window, cx));
                }
                Err(error) => view.error = Some(error),
            }
        },
    );
}

fn result_text(this: &PromptLens, cx: &Context<PromptLens>) -> String {
    this.areas.swarm.result_editor.read(cx).value().to_string()
}

pub(super) fn copy_prompt(
    this: &mut PromptLens,
    _window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let prompt = result_text(this, cx);
    copy_text(this, prompt, "ui.swarm_copied_notice", cx);
}

pub(super) fn copy_text(
    this: &mut PromptLens,
    text: String,
    notice: &'static str,
    cx: &mut Context<PromptLens>,
) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    let view = &mut this.areas.swarm;
    view.copied_feedback = true;
    view.copied_feedback_gen = view.copied_feedback_gen.wrapping_add(1);
    let generation = view.copied_feedback_gen;
    view.notice = Some(notice);
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_secs(4)).await;
        let _ = this.update(cx, |this, cx| {
            let view = &mut this.areas.swarm;
            if view.copied_feedback && view.copied_feedback_gen == generation {
                view.copied_feedback = false;
                cx.notify();
            }
        });
    })
    .detach();
    cx.notify();
}

pub(super) fn open_in_improve(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let prompt = result_text(this, cx);
    let current = this.composer_text(cx);
    if logic::needs_improve_overwrite_confirm(&current, &prompt)
        && !this.confirm_click(IMPROVE_CONFIRM_KEY, cx)
    {
        this.areas.swarm.notice = Some("ui.swarm_open_improve_replace");
        cx.notify();
        return;
    }
    this.areas.swarm.notice = None;
    this.set_composer(&prompt, window, cx);
    this.set_tab(Tab::Improve, window, cx);
}

pub(super) fn save_to_quick(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let l = this.st.read(cx).l();
    let prompt = result_text(this, cx);
    if prompt.chars().count() > MAX_QUICK_TEXT_CHARS {
        this.areas.swarm.notice = Some("ui.swarm_too_long");
        cx.notify();
        return;
    }
    let view = &this.areas.swarm;
    let applied = view
        .result
        .as_ref()
        .and_then(|(_, r)| r.applied_templates.first().copied());
    let title = logic::quick_prompt_title(l, applied, &view.draft().goal);
    if this.edit_quick(None, None, Some(prompt), window, cx) {
        this.inp
            .quick_title
            .update(cx, |i, cx| i.set_value(title, window, cx));
        this.set_tab(Tab::Quick, window, cx);
    }
}

pub(super) fn clear_fields(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let view = &this.areas.swarm;
    if (view.result.is_some() || logic::has_clearable_content(view.draft()))
        && !this.confirm_click(CLEAR_CONFIRM_KEY, cx)
    {
        return;
    }
    let template = this.areas.swarm.draft().template;
    *this.areas.swarm.draft_mut() = SwarmPromptDraft::for_template(template);
    persist_draft(this, cx);
    reset_builder_inputs(this, "", window, cx);
    cx.notify();
}

fn reset_builder_inputs(
    this: &mut PromptLens,
    goal: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let l = this.st.read(cx).l();
    let template = this.areas.swarm.draft().template;
    let teamwork_path = this.areas.swarm.draft().teamwork_path;
    this.areas.swarm.reset_feedback();
    if let Some(running) = this.areas.swarm.generating.take() {
        running.cancel();
    }
    this.areas.swarm.error = None;
    this.areas.swarm.result = None;
    this.areas.swarm.quiz = assist::Quiz::default();
    this.areas.swarm.contract_open = None;
    let view = &this.areas.swarm;
    view.refinement
        .clone()
        .update(cx, |i, cx| i.set_value("", window, cx));
    view.result_editor
        .clone()
        .update(cx, |i, cx| i.set_value("", window, cx));
    view.goal
        .clone()
        .update(cx, |i, cx| i.set_value(goal.to_string(), window, cx));
    view.slices.clone().update(cx, |i, cx| {
        i.set_value("", window, cx);
        i.set_placeholder(
            l.t(logic::slices_hint_key(template, teamwork_path)),
            window,
            cx,
        );
    });
    view.constraints
        .clone()
        .update(cx, |i, cx| i.set_value("", window, cx));
    view.verification
        .clone()
        .update(cx, |i, cx| i.set_value("", window, cx));
    view.verifier_model
        .clone()
        .update(cx, |i, cx| i.set_value("", window, cx));
    view.teamwork_done
        .clone()
        .update(cx, |i, cx| i.set_value("", window, cx));
    view.teamwork_keep
        .clone()
        .update(cx, |i, cx| i.set_value("", window, cx));
    view.teamwork_check
        .clone()
        .update(cx, |i, cx| i.set_value("", window, cx));
    view.subagent_target
        .clone()
        .update(cx, |i, cx| i.set_value("research", window, cx));
}

/// Apaga uma execução salva, com confirmação de dois cliques.
pub(super) fn delete_run(
    this: &mut PromptLens,
    id: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if !this.confirm_click(&delete_key(&id), cx) {
        return;
    }
    let remaining_after = this
        .agents(cx)
        .map(|hub| {
            hub.swarm()
                .runs()
                .into_iter()
                .filter(|r| r.id != id)
                .count()
        })
        .unwrap_or(0);
    if matches!(&this.areas.swarm.screen, Screen::Run(open) | Screen::Output { run: open, .. } if *open == id)
    {
        let next = if remaining_after > 0 {
            Screen::Runs
        } else {
            Screen::Builder
        };
        go(this, next, window, cx);
    } else if this.areas.swarm.screen == Screen::Runs && remaining_after == 0 {
        let unreadable = this
            .agents(cx)
            .map(|hub| hub.swarm().unreadable())
            .unwrap_or(0);
        if unreadable == 0 {
            go(this, Screen::Builder, window, cx);
        }
    }
    this.run_agent(
        window,
        cx,
        move |hub| async move { hub.swarm().delete(&id).await.is_ok() },
        |this, deleted, _, _| {
            if !deleted {
                this.areas.swarm.notice = Some("ui.swarm_delete_failed");
            }
        },
    );
}

pub(super) fn delete_key(id: &str) -> String {
    format!("swarm-delete:{id}")
}

pub(super) fn element_id(key: String) -> ElementId {
    ElementId::Name(key.into())
}

pub(super) fn muted(ui: &Ui, text: impl Into<SharedString>) -> Div {
    ui.body_sm(text).text_color(ui.p.muted())
}

pub(super) fn actions() -> Div {
    div().flex().flex_wrap().items_center().gap(px(8.))
}

pub(super) fn tag(ui: &Ui, glyph: &'static str, label: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .min_w_0()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(ui.p.border())
        .bg(ui.p.card())
        .child(ui.label(glyph).flex_none())
        .child(ui.label(label).min_w_0().truncate().text_color(ui.p.text()))
}

pub(super) fn line(
    ui: &Ui,
    glyph: &'static str,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(5.))
        .py(px(11.))
        .child(
            div()
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_SM))
                .bg(ui.p.card())
                .text_color(ui.p.text())
                .child(crate::icons::mark(glyph)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(ui.title_md(title).truncate())
                .child(ui.body_sm(subtitle)),
        )
}

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let (id, columns) = match (&this.areas.swarm.screen, s.agents()) {
        (Screen::Runs, Some(hub)) if hub.swarm().has_runs() || hub.swarm().unreadable() > 0 => {
            ("swarm-runs", Some(run::render_runs(this, ui, s, hub, cx)))
        }
        (Screen::Run(run_id), Some(hub)) => (
            "swarm-run",
            run::render_run(this, ui, s, hub, run_id, None, cx),
        ),
        (
            Screen::Output {
                run: run_id,
                target,
            },
            Some(hub),
        ) => (
            "swarm-output",
            run::render_run(this, ui, s, hub, run_id, Some(target), cx),
        ),
        _ => ("swarm-builder", None),
    };
    let (side, main) = columns.unwrap_or_else(|| {
        (
            plan::render_side(this, ui, s, cx),
            plan::render_main(this, ui, s, cx),
        )
    });
    area::frame(id, ui, width, side, main)
}
