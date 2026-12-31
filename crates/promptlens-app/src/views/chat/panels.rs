//! Etapas que ocupam a coluna principal: histórico, revisão, prévia, troca de modelo, fontes e
//! início de skill.

use super::model::{
    self, RETENTION_DAYS, chat_error_key, fits_attachments, source_state_key, tokens_of,
};
use super::{area, eid, focus_composer};
use crate::app::PromptLens;
use crate::state::{AppState, Tab, ago};
use crate::theme::TEXT_SMALL;
use crate::views::shared::{origins_panel, origins_toggle_button};
use crate::widgets::{KeyboardControl as _, Ui, reveal_input};
use gpui::{Context, Div, ParentElement, Styled, Window, div, prelude::*, px};
use gpui_component::input::Textarea;
use promptlens_core::agent_chat::Conversation;
use promptlens_core::agent_hub::{AgentHub, ChatDraft, DraftAttachment, account_of, payload_of};
use promptlens_core::context::secrets::redact_secrets;
use promptlens_core::providers::ChatRole;
use promptlens_core::remote::{
    SourceAttachmentId, SourceKind, SourceReadResult, SourceRef, SourceState, excerpts_of,
    join_excerpts,
};
use promptlens_core::skills::catalog::SkillCapability;
use promptlens_core::skills::origins::{InstructionOrigin, sanitize_project_label};
use promptlens_core::skills::sections::{
    self, ALLOWED_ANCHOR, ALLOWED_BASE, SectionApplyResult, SectionExtraction,
    SectionPreviewResult, SectionSaveOutcome,
};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A prévia mostra o começo de um envio muito grande.
const PREVIEW_CHARS: usize = 20_000;

#[derive(PartialEq, Default)]
pub(super) enum Panel {
    #[default]
    None,
    /// Guardar conversas e prazo.
    Settings,
    /// O último pedido, antes de repetir.
    Review {
        origins: Vec<InstructionOrigin>,
        origins_expanded: bool,
    },
    /// O que será enviado, fixado no momento em que a pessoa pediu para ver.
    Preview {
        draft: Box<ChatDraft>,
        payload: String,
        origins: Vec<InstructionOrigin>,
        origins_expanded: bool,
        changed: bool,
        origins_changed: bool,
    },
    Switch {
        profile: String,
        model: String,
    },
    Sources(Sources),
    Start {
        skill: String,
    },
    CustomizeSection {
        conversation_id: String,
        saving: bool,
        feedback: Option<SectionFeedback>,
    },
}

#[derive(PartialEq, Eq)]
pub(super) struct SectionFeedback {
    key: &'static str,
    with_anchor: bool,
    is_error: bool,
}

#[derive(PartialEq)]
pub(super) enum Sources {
    List,
    Loading(String),
    Offline {
        source: Box<SourceRef>,
        copy_ms: i64,
    },
    Failed {
        source: Box<SourceRef>,
        key: &'static str,
    },
    Excerpts(Box<Excerpts>),
}

#[derive(PartialEq)]
pub(super) struct Excerpts {
    source: SourceRef,
    parts: Vec<String>,
    selected: BTreeSet<usize>,
    selected_tokens: usize,
    stale: bool,
    truncated: bool,
    first_sheet_only: bool,
    changed: bool,
    masked: usize,
    error: Option<&'static str>,
}

impl Excerpts {
    fn recompute_selected_tokens(&mut self) {
        if self.selected.is_empty() {
            self.selected_tokens = 0;
            return;
        }
        let picked: Vec<usize> = self.selected.iter().copied().collect();
        self.selected_tokens = tokens_of(&join_excerpts(&self.parts, &picked));
    }

    fn update_selection(&mut self, change: impl FnOnce(&mut Self)) {
        self.error = None;
        change(self);
        self.recompute_selected_tokens();
    }
}

fn excerpts_budget_tokens(chosen: &Excerpts) -> usize {
    chosen.selected_tokens
}

fn open(
    this: &mut PromptLens,
    panel: Panel,
    focus: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.areas.chat.panel = panel;
    this.areas.chat.load_seq += 1;
    this.areas.chat.scroll.set_offset(Default::default());
    this.focus.get(focus.to_string(), cx).focus(window, cx);
    cx.notify();
}

pub(super) fn open_settings(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.areas.chat.retention = this.st.read(cx).prefs.agent_retention_days;
    let focus = if this.st.read(cx).prefs.agent_history {
        "chat-days:0"
    } else {
        "chat-keep"
    };
    open(this, Panel::Settings, focus, window, cx);
}

pub(super) fn open_review(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let origins = this
        .agents(cx)
        .and_then(|hub| {
            let id = hub.chat().current_id()?;
            hub.preview_origins(&id).ok()
        })
        .unwrap_or_default();
    open(
        this,
        Panel::Review {
            origins,
            origins_expanded: false,
        },
        "chat-repeat",
        window,
        cx,
    );
}

pub(super) fn open_preview(
    this: &mut PromptLens,
    id: &str,
    changed: bool,
    origins_changed: bool,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let draft = hub.draft(id);
    let payload = payload_of(&draft.text, &draft.attachments);
    let origins = hub.preview_origins(id).unwrap_or_default();
    let panel = Panel::Preview {
        draft: Box::new(draft),
        payload,
        origins,
        origins_expanded: false,
        changed,
        origins_changed,
    };
    open(this, panel, "chat-preview-confirm", window, cx);
}

pub(super) fn open_switch(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(c) = hub.chat().current_id().and_then(|id| hub.chat().get(&id)) else {
        return;
    };
    let panel = Panel::Switch {
        profile: c.account.account.clone(),
        model: c.model_id.clone(),
    };
    open(this, panel, "chat-switch-confirm", window, cx);
}

pub(super) fn open_sources(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let first = this.agents(cx).and_then(|hub| {
        let id = hub.chat().current_id()?;
        let project = hub.chat().get(&id)?.project_key?;
        let linked = hub.sources()?.sources_for(&project);
        linked.first().map(|s| format!("chat-source:{}", s.id))
    });
    let focus = first.unwrap_or_else(|| "chat-sources-back".to_string());
    open(this, Panel::Sources(Sources::List), &focus, window, cx);
}

pub(super) fn open_start(
    this: &mut PromptLens,
    skill: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(id) = hub.chat().current_id() else {
        return;
    };
    let mut goal = hub.draft(&id).text;
    if goal.trim().is_empty() {
        goal = this.composer_text(cx);
    }
    let field = this.areas.chat.goal.clone();
    field.update(cx, |i, cx| i.set_value(goal, window, cx));
    let panel = Panel::Start {
        skill: skill.to_string(),
    };
    open(this, panel, "chat-start", window, cx);
    let guides = hub.catalog(|catalog| {
        catalog
            .find(skill)
            .is_some_and(|s| s.capability == SkillCapability::GuidesChat)
    });
    if !guides && hub.skill(&id).is_ok_and(|s| s.interview.is_none()) {
        field.update(cx, |i, cx| i.focus(window, cx));
    }
}

pub(super) fn open_section_editor(
    this: &mut PromptLens,
    conversation_id: &str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    if !hub.can_customize_section(conversation_id) {
        return;
    }
    let base_body = base_section_body(&hub).unwrap_or_default();
    let initial = hub
        .section_override_for(conversation_id)
        .map(|item| item.replacement)
        .unwrap_or(base_body);
    let field = this.areas.chat.section_local.clone();
    field.update(cx, |i, cx| i.set_value(initial, window, cx));
    let panel = Panel::CustomizeSection {
        conversation_id: conversation_id.to_string(),
        saving: false,
        feedback: None,
    };
    open(this, panel, "chat-section-save", window, cx);
    field.update(cx, |i, cx| i.focus(window, cx));
}

pub(super) fn clear_section_feedback(this: &mut PromptLens) {
    if let Panel::CustomizeSection { feedback, .. } = &mut this.areas.chat.panel {
        *feedback = None;
    }
}

fn base_section_body(hub: &Arc<AgentHub>) -> Option<String> {
    hub.catalog(|catalog| {
        let skill = catalog.find(ALLOWED_BASE)?;
        match sections::extract_section(&skill.instructions, ALLOWED_ANCHOR) {
            SectionExtraction::Found { body, .. } => Some(body),
            SectionExtraction::Missing | SectionExtraction::Duplicated => None,
        }
    })
}

fn section_message(ui: &Ui, key: &'static str, with_anchor: bool) -> String {
    if with_anchor {
        ui.l.f(key, &[("anchor", ALLOWED_ANCHOR)])
    } else {
        ui.l.t(key).to_string()
    }
}

fn save_section(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let Panel::CustomizeSection {
        conversation_id,
        saving,
        feedback,
    } = &mut this.areas.chat.panel
    else {
        return;
    };
    if *saving {
        return;
    }
    let id = conversation_id.clone();
    let Some(conversation) = hub.chat().get(&id) else {
        return;
    };
    let is_private = conversation.is_private();
    if model::section_storage_blocked(is_private, hub.sections_status()) {
        return;
    }
    *saving = true;
    *feedback = None;
    let draft = this.areas.chat.section_local.read(cx).value().to_string();
    let id_run = id.clone();
    cx.notify();
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            promptlens_core::runtime::shared()
                .spawn_blocking(move || hub.save_section_override(&id_run, &draft))
                .await
                .unwrap_or(SectionSaveOutcome::SaveFailed)
        },
        move |this, outcome, _, cx| {
            let Panel::CustomizeSection {
                conversation_id,
                saving,
                feedback,
            } = &mut this.areas.chat.panel
            else {
                return;
            };
            if *conversation_id != id {
                return;
            }
            *saving = false;
            *feedback = match model::section_save_error(&outcome) {
                Some((key, with_anchor)) => Some(SectionFeedback {
                    key,
                    with_anchor,
                    is_error: true,
                }),
                None => Some(SectionFeedback {
                    key: if is_private {
                        "ui.section_editor_saved_private"
                    } else {
                        "ui.section_editor_saved"
                    },
                    with_anchor: false,
                    is_error: false,
                }),
            };
            cx.notify();
        },
    );
}

fn restore_section(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let Panel::CustomizeSection {
        conversation_id,
        saving,
        feedback,
    } = &mut this.areas.chat.panel
    else {
        return;
    };
    if *saving {
        return;
    }
    let id = conversation_id.clone();
    let Some(conversation) = hub.chat().get(&id) else {
        return;
    };
    let is_private = conversation.is_private();
    let base_body = base_section_body(&hub).unwrap_or_default();
    if hub.section_override_for(&id).is_none() {
        *feedback = Some(SectionFeedback {
            key: "ui.section_editor_restored",
            with_anchor: false,
            is_error: false,
        });
        let field = this.areas.chat.section_local.clone();
        field.update(cx, |i, cx| i.set_value(base_body, window, cx));
        cx.notify();
        return;
    }
    if model::section_storage_blocked(is_private, hub.sections_status()) {
        return;
    }
    *saving = true;
    *feedback = None;
    let id_run = id.clone();
    cx.notify();
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            promptlens_core::runtime::shared()
                .spawn_blocking(move || hub.restore_section_original(&id_run))
                .await
                .unwrap_or(SectionSaveOutcome::SaveFailed)
        },
        move |this, outcome, window, cx| {
            let Panel::CustomizeSection {
                conversation_id,
                saving,
                feedback,
            } = &mut this.areas.chat.panel
            else {
                return;
            };
            if *conversation_id != id {
                return;
            }
            *saving = false;
            match model::section_save_error(&outcome) {
                Some((key, with_anchor)) => {
                    *feedback = Some(SectionFeedback {
                        key,
                        with_anchor,
                        is_error: true,
                    });
                }
                None => {
                    *feedback = Some(SectionFeedback {
                        key: "ui.section_editor_restored",
                        with_anchor: false,
                        is_error: false,
                    });
                    let field = this.areas.chat.section_local.clone();
                    field.update(cx, |i, cx| i.set_value(base_body.clone(), window, cx));
                }
            }
            cx.notify();
        },
    );
}

/// Um passo atrás: dos trechos para a lista de fontes, do resto para a conversa.
pub(super) fn back(this: &mut PromptLens) {
    let v = &mut this.areas.chat;
    v.load_seq += 1;
    v.panel = match &v.panel {
        Panel::Sources(sources) if *sources != Sources::List => Panel::Sources(Sources::List),
        _ => Panel::None,
    };
}

fn close(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    this.areas.chat.panel = Panel::None;
    this.areas.chat.load_seq += 1;
    focus_composer(this, window, cx);
    cx.notify();
}

/// `Ctrl+Enter` na etapa aberta.
pub(super) fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    match &this.areas.chat.panel {
        Panel::None => {}
        Panel::Settings => apply_retention(this, window, cx),
        Panel::Review { .. } => repeat(this, window, cx),
        Panel::Preview { .. } => send_previewed(this, window, cx),
        Panel::Switch { .. } => apply_switch(this, window, cx),
        Panel::Sources(_) => use_excerpts(this, window, cx),
        Panel::Start { .. } => start(this, None, window, cx),
        Panel::CustomizeSection { .. } => save_section(this, window, cx),
    }
}

pub(super) fn keep_history(this: &mut PromptLens, on: bool, cx: &mut Context<PromptLens>) {
    this.st.update(cx, |s, cx| {
        s.prefs.agent_history = on;
        s.save_prefs(cx);
        cx.notify();
    });
    cx.notify();
}

fn apply_retention(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let days = this.areas.chat.retention;
    let prefs = &this.st.read(cx).prefs;
    if !prefs.agent_history || days == prefs.agent_retention_days {
        return;
    }
    if hub.expired_count(days) > 0 && !this.confirm_click("chat-retention", cx) {
        return;
    }
    this.st.update(cx, |s, cx| {
        s.prefs.agent_retention_days = days;
        s.save_prefs(cx);
    });
    this.run_agent(
        window,
        cx,
        move |hub| async move { hub.apply_retention(days).await },
        |this, ok, _, cx| {
            if !ok {
                let msg = this.st.read(cx).l().t("ui.chat_delete_failed").to_string();
                this.st.update(cx, |s, cx| s.notify_user(msg, cx));
            }
        },
    );
    close(this, window, cx);
}

fn repeat(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(id) = this.areas.chat.shown.clone() else {
        return;
    };
    let Some(hub) = this.agents(cx) else { return };
    let reattach = hub
        .chat()
        .get(&id)
        .is_some_and(|c| last_request(&c).is_some_and(|(_, attachments)| !attachments.is_empty()));
    if reattach {
        return;
    }
    super::resend(this, id, window, cx);
}

/// Texto e nomes dos anexos do último pedido.
fn last_request(c: &Conversation) -> Option<(String, Vec<String>)> {
    let turn = c.turns.iter().rev().find(|t| t.role == ChatRole::User)?;
    Some((
        turn.text.clone(),
        turn.attachments.iter().map(|a| a.name.clone()).collect(),
    ))
}

fn send_previewed(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(id) = this.areas.chat.shown.clone() else {
        return;
    };
    let Panel::Preview { draft, origins, .. } = &this.areas.chat.panel else {
        return;
    };
    // Um trecho pode ter saído por perda de acesso: a pessoa confere de novo.
    if hub.draft(&id) != **draft {
        open_preview(this, &id, true, false, window, cx);
        return;
    }
    let text = draft.text.clone();
    let expected_origins = origins.clone();
    this.areas.chat.panel = Panel::None;
    focus_composer(this, window, cx);
    super::dispatch_send_with_origins(this, id, text, expected_origins, window, cx);
}

fn apply_switch(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(id) = this.areas.chat.shown.clone() else {
        return;
    };
    let Panel::Switch { profile, model } = &this.areas.chat.panel else {
        return;
    };
    let s = this.st.read(cx);
    let Some(chosen) = s.profiles.iter().find(|p| p.enabled && p.id == *profile) else {
        return;
    };
    let name = s
        .catalog(&chosen.id, &chosen.preset, &chosen.base_url)
        .and_then(|(models, _)| models.iter().find(|m| m.id == *model))
        .map_or_else(|| model.clone(), |m| m.name.clone());
    let (account, label, model) = (account_of(chosen), chosen.label.clone(), model.clone());
    match hub.edit(|chat| chat.set_target(&id, account, label, model, name)) {
        Ok(()) => this.areas.chat.notice = None,
        Err(error) => this.areas.chat.notice = Some((id, chat_error_key(error))),
    }
    close(this, window, cx);
}

/// Começa a skill; `once` só vale para a skill de orientação.
fn start(
    this: &mut PromptLens,
    once: Option<bool>,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(id) = this.areas.chat.shown.clone() else {
        return;
    };
    let Panel::Start { skill } = &this.areas.chat.panel else {
        return;
    };
    let skill = skill.clone();
    let lang = this.st.read(cx).l().lang();
    let Some((name, guides)) = hub.catalog(|catalog| {
        catalog.find(&skill).map(|s| {
            (
                s.title(lang).to_string(),
                s.capability == SkillCapability::GuidesChat,
            )
        })
    }) else {
        return;
    };
    if guides {
        let used = hub.edit_skill(&id, |state, catalog| {
            state.guide(catalog, &skill, once.unwrap_or(false))
        });
        this.areas.chat.notice = match used {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some((id, model::send_error_key(error.into()))),
            Err(promptlens_core::agent_hub::SkillEditError::Missing) => Some((
                id,
                model::send_error_key(promptlens_core::agent_chat::ChatError::Missing.into()),
            )),
            Err(promptlens_core::agent_hub::SkillEditError::Locked) => {
                Some((id, "ui.chat_skill_locked"))
            }
        };
        close(this, window, cx);
        return;
    }
    let goal = this.areas.chat.goal.read(cx).value().to_string();
    let Ok(state) = hub.skill(&id) else {
        this.areas.chat.notice = Some((id, "ui.chat_skill_locked"));
        close(this, window, cx);
        return;
    };
    let turn = if state.interview.is_some() {
        this.st
            .read(cx)
            .l()
            .f("ui.chat_continue_turn", &[("name", &name)])
    } else if goal.trim().is_empty() {
        return;
    } else {
        String::new()
    };
    this.areas.chat.panel = Panel::None;
    this.areas.chat.interview_view = super::InterviewView::Interview;
    this.areas.chat.show_history = false;
    super::step(
        this,
        id,
        move |state, catalog| state.start(catalog, &skill, &goal, &turn),
        window,
        cx,
    );
    cx.notify();
}

fn read_source(
    this: &mut PromptLens,
    source: SourceRef,
    stale: bool,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    this.areas.chat.load_seq += 1;
    let seq = this.areas.chat.load_seq;
    this.areas.chat.panel = Panel::Sources(Sources::Loading(source.name.clone()));
    let asked = source.clone();
    this.run_agent(
        window,
        cx,
        |hub| async move {
            match hub.sources().cloned() {
                Some(sources) => Some(sources.read(&asked, stale).await),
                None => None,
            }
        },
        move |this, result, window, cx| {
            if this.areas.chat.load_seq != seq {
                return;
            }
            let next = loaded(source, result);
            let focus = match &next {
                Sources::Excerpts(_) => "chat-excerpts-all",
                Sources::Offline { .. } => "chat-source-copy",
                _ => "chat-source-retry",
            };
            this.areas.chat.panel = Panel::Sources(next);
            this.focus.get(focus, cx).focus(window, cx);
            cx.notify();
        },
    );
    cx.notify();
}

fn loaded(source: SourceRef, result: Option<SourceReadResult>) -> Sources {
    let failed = |source: SourceRef, key| Sources::Failed {
        source: Box::new(source),
        key,
    };
    let Some(result) = result.filter(|r| !r.discarded) else {
        return failed(source, "ui.chat_source_failed");
    };
    if let Some(content) = &result.content {
        let parts = excerpts_of(content);
        if parts.is_empty() {
            return failed(source, "ui.chat_source_empty");
        }
        return Sources::Excerpts(Box::new(Excerpts {
            source: result.source,
            selected: BTreeSet::new(),
            selected_tokens: 0,
            parts,
            stale: result.stale,
            truncated: result.truncated,
            first_sheet_only: result.first_sheet_only,
            changed: result.revision_changed,
            masked: result.masked,
            error: None,
        }));
    }
    match result.state {
        SourceState::Offline {
            copy_from: Some(copy_ms),
        } => Sources::Offline {
            source: Box::new(source),
            copy_ms,
        },
        state => failed(source, source_state_key(state)),
    }
}

/// Os trechos marcados entram no rascunho como anexo.
fn use_excerpts(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(hub) = this.agents(cx) else { return };
    let Some(id) = this.areas.chat.shown.clone() else {
        return;
    };
    let Panel::Sources(Sources::Excerpts(chosen)) = &mut this.areas.chat.panel else {
        return;
    };
    if chosen.selected.is_empty() {
        return;
    }
    let picked: Vec<usize> = chosen.selected.iter().copied().collect();
    let text = join_excerpts(&chosen.parts, &picked);
    let draft = hub.draft(&id);
    if !fits_attachments(draft.attachments.iter().map(|a| a.text.as_str()), &text) {
        chosen.error = Some("ui.chat_source_over");
        cx.notify();
        return;
    }
    let attachment = DraftAttachment {
        id: SourceAttachmentId {
            source_id: chosen.source.id.clone(),
            stale_accepted: chosen.stale,
            nonce: promptlens_core::storage::new_id(),
        }
        .encode(),
        name: format!(
            "{} ({})",
            chosen.source.name,
            chosen.source.revision.chars().take(8).collect::<String>()
        ),
        text,
    };
    hub.edit_draft(&id, |draft| draft.attachments.push(attachment));
    close(this, window, cx);
}

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &Arc<AgentHub>,
    conversation: Option<&Conversation>,
    cx: &Context<PromptLens>,
) -> Div {
    let body = match (&this.areas.chat.panel, conversation) {
        (Panel::Settings, _) => settings(this, ui, s, hub, cx),
        (
            Panel::Review {
                origins,
                origins_expanded,
            },
            Some(c),
        ) => review(this, ui, c, origins, *origins_expanded, cx),
        (
            Panel::Preview {
                draft,
                payload,
                origins,
                origins_expanded,
                changed,
                origins_changed,
            },
            Some(c),
        ) => preview(
            this,
            ui,
            c,
            draft,
            payload,
            origins,
            *origins_expanded,
            *changed,
            *origins_changed,
            cx,
        ),
        (Panel::Switch { profile, model }, Some(c)) => switch(this, ui, s, c, profile, model, cx),
        (Panel::Sources(sources), Some(c)) => sources_view(this, ui, hub, c, sources, cx),
        (Panel::Start { skill }, Some(c)) => start_view(this, ui, hub, c, skill, cx),
        (
            Panel::CustomizeSection {
                saving, feedback, ..
            },
            Some(c),
        ) => customize_section_view(this, ui, hub, c, *saving, feedback.as_ref(), cx),
        _ => div().child(area::notice(ui, ui.l.t("ui.chat_missing"))),
    };
    body.flex().flex_col().gap(px(14.)).child(
        div().flex().child(
            ui.btn_ghost(
                "chat-panel-back",
                ui.l.t("ui.chat_back"),
                this.focus.get("chat-panel-back", cx),
            )
            .on_activate(cx, |this, window, cx| {
                back(this);
                if this.areas.chat.panel == Panel::None {
                    focus_composer(this, window, cx);
                }
                cx.notify();
            }),
        ),
    )
}

fn settings(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    hub: &Arc<AgentHub>,
    cx: &Context<PromptLens>,
) -> Div {
    let mut out = div()
        .child(area::main_title(ui, ui.l.t("ui.chat_settings_title")))
        .children(super::thread::history_notices(ui, hub));
    if !s.prefs.agent_history {
        return out.child(ui.body_sm(ui.l.t("ui.chat_invite_body"))).child(
            area::cta(
                ui,
                "chat-keep",
                ui.l.t("ui.chat_keep"),
                true,
                this.focus.get("chat-keep", cx),
            )
            .on_activate(cx, |this, _, cx| keep_history(this, true, cx)),
        );
    }
    let days = this.areas.chat.retention;
    let mut choices = div().flex().flex_wrap().gap(px(8.));
    for value in RETENTION_DAYS {
        let label = if value == 0 {
            ui.l.t("ui.chat_never").to_string()
        } else {
            ui.l.f("ui.chat_days", &[("n", &value.to_string())])
        };
        let key = format!("chat-days:{value}");
        choices = choices.child(
            area::chip(
                ui,
                eid(key.clone()),
                if value == days { "◉" } else { "○" },
                label,
                value == days,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                this.areas.chat.retention = value;
                cx.notify();
            }),
        );
    }
    let changed = days != s.prefs.agent_retention_days;
    out = out
        .child(ui.body_sm(ui.l.t("ui.chat_retention_note")))
        .child(choices);
    if changed {
        let n = hub.expired_count(days).to_string();
        out = out.child(area::notice(
            ui,
            ui.l.f("ui.chat_will_delete", &[("n", &n)]),
        ));
    }
    out.child(
        ui.btn_confirm_labeled(
            "chat-retention",
            ui.l.t("ui.chat_apply_retention"),
            ui.l.t("ui.confirm_again"),
            this.is_armed("chat-retention"),
            changed,
            this.focus.get("chat-retention", cx),
        )
        .when(changed, |b| b.on_activate(cx, apply_retention)),
    )
    .child(ui.body_sm(ui.l.t("ui.chat_stop_note")))
    .child(
        div().flex().child(
            ui.btn_secondary(
                "chat-stop-keeping",
                ui.l.t("ui.chat_stop_keeping"),
                this.focus.get("chat-stop-keeping", cx),
            )
            .on_activate(cx, |this, _, cx| keep_history(this, false, cx)),
        ),
    )
}

fn review(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    origins: &[InstructionOrigin],
    origins_expanded: bool,
    cx: &Context<PromptLens>,
) -> Div {
    let (text, attachments) = last_request(c).unwrap_or_default();
    let mut out = div()
        .child(area::main_title(ui, ui.l.t("ui.chat_review_request")))
        .child(ui.label(format!("{} · {}", c.account_name, c.model_name)))
        .child(area::panel(ui).child(ui.text(text.clone())));
    for name in &attachments {
        out = out.child(ui.micro(format!("⎘ {name}")));
    }
    out = out.child(div().flex().child(origins_toggle_button(
        this,
        ui,
        "chat-review-origins-btn",
        origins_expanded,
        |this, _, cx| {
            if let Panel::Review {
                origins_expanded, ..
            } = &mut this.areas.chat.panel
            {
                *origins_expanded = !*origins_expanded;
                cx.notify();
            }
        },
        cx,
    )));
    if origins_expanded {
        out = out.child(origins_panel(
            ui,
            "chat-review-origins-panel",
            origins,
            200.0,
        ));
    }
    out = out.child(area::notice(ui, ui.l.t("ui.chat_repeat_warning")));
    if attachments.is_empty() {
        return out.child(
            area::cta(
                ui,
                "chat-repeat",
                ui.l.t("ui.chat_repeat"),
                true,
                this.focus.get("chat-repeat", cx),
            )
            .on_activate(cx, repeat),
        );
    }
    let id = c.id.clone();
    out.child(ui.body_sm(ui.l.t("ui.chat_reattach"))).child(
        area::cta(
            ui,
            "chat-repeat",
            ui.l.t("ui.chat_copy_to_field"),
            true,
            this.focus.get("chat-repeat", cx),
        )
        .on_activate(cx, move |this, window, cx| {
            if let Some(hub) = this.agents(cx) {
                hub.edit_draft(&id, |draft| draft.text.clone_from(&text));
                super::sync(this, window, cx);
                close(this, window, cx);
            }
        }),
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "chat send preview renders frozen draft, payload, origins state, and change flags"
)]
fn preview(
    this: &PromptLens,
    ui: &Ui,
    c: &Conversation,
    draft: &ChatDraft,
    payload: &str,
    origins: &[InstructionOrigin],
    origins_expanded: bool,
    changed: bool,
    origins_changed: bool,
    cx: &Context<PromptLens>,
) -> Div {
    let shown: String = payload.chars().take(PREVIEW_CHARS).collect();
    let cut = shown.len() < payload.len();
    let target = format!("{} · {}", c.account_name, c.model_name);
    let count = draft.attachments.len().to_string();
    let mut out = div()
        .child(area::main_title(ui, ui.l.t("ui.chat_preview_title")))
        .child(ui.label(ui.l.f("ui.chat_destination", &[("target", &target)])))
        .child(ui.label(ui.l.f("ui.chat_attachments_n", &[("n", &count)])))
        .child(ui.body_sm(ui.l.t("ui.chat_preview_masked")));
    if changed {
        out = out.child(area::notice(ui, ui.l.t("ui.chat_preview_changed")));
    }
    if origins_changed {
        out = out.child(area::notice(ui, ui.l.t("ui.origins_changed_review")));
    }
    out = out.child(div().flex().child(origins_toggle_button(
        this,
        ui,
        "chat-preview-origins-btn",
        origins_expanded,
        |this, _, cx| {
            if let Panel::Preview {
                origins_expanded, ..
            } = &mut this.areas.chat.panel
            {
                *origins_expanded = !*origins_expanded;
                cx.notify();
            }
        },
        cx,
    )));
    if origins_expanded {
        out = out.child(origins_panel(
            ui,
            "chat-preview-origins-panel",
            origins,
            200.0,
        ));
    }
    out = out.child(area::panel(ui).child(ui.mono(shown, TEXT_SMALL)));
    if cut {
        out = out.child(ui.body_sm(ui.l.t("ui.chat_preview_cut")));
    }
    out.child(
        area::cta(
            ui,
            "chat-preview-confirm",
            ui.l.t("ui.chat_confirm_send"),
            true,
            this.focus.get("chat-preview-confirm", cx),
        )
        .on_activate(cx, send_previewed),
    )
}

fn switch(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    c: &Conversation,
    profile: &str,
    model: &str,
    cx: &Context<PromptLens>,
) -> Div {
    let mut out = div().child(area::main_title(ui, ui.l.t("ui.chat_switch_open")));
    let enabled: Vec<_> = s.profiles.iter().filter(|p| p.enabled).collect();
    if enabled.is_empty() {
        return out.child(ui.body_sm(ui.l.t("ui.chat_no_account"))).child(
            area::cta(
                ui,
                "chat-switch-confirm",
                ui.l.t("ui.chat_connect"),
                true,
                this.focus.get("chat-switch-confirm", cx),
            )
            .on_activate(cx, |this, window, cx| this.open_provider_setup(window, cx)),
        );
    }
    out = out.child(ui.label(ui.l.t("ui.chat_account")));
    for p in &enabled {
        let (id, default_model) = (p.id.clone(), p.model.clone());
        let key = format!("chat-account:{}", p.id);
        let picked = p.id == profile;
        out = out.child(
            area::chip(
                ui,
                eid(key.clone()),
                if picked { "◉" } else { "○" },
                p.label.clone(),
                picked,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, _, cx| {
                this.areas.chat.panel = Panel::Switch {
                    profile: id.clone(),
                    model: default_model.clone(),
                };
                cx.notify();
            }),
        );
    }
    if let Some(chosen) = enabled.iter().find(|p| p.id == profile) {
        let mut models = vec![(chosen.model.clone(), chosen.model.clone())];
        if let Some((catalog, _)) = s.catalog(&chosen.id, &chosen.preset, &chosen.base_url) {
            models.retain(|(id, _)| !catalog.iter().any(|m| m.id == *id));
            models.extend(catalog.iter().map(|m| (m.id.clone(), m.name.clone())));
        }
        out = out.child(ui.label(ui.l.t("ui.chat_model")));
        let mut list = div().flex().flex_wrap().gap(px(6.));
        for (id, name) in models {
            let name = if name.is_empty() {
                ui.l.t("ui.chat_model_default").to_string()
            } else {
                name
            };
            let key = format!("chat-model:{id}");
            let picked = id == model;
            let account = chosen.id.clone();
            list = list.child(
                area::chip(
                    ui,
                    eid(key.clone()),
                    if picked { "◉" } else { "○" },
                    name,
                    picked,
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, _, cx| {
                    this.areas.chat.panel = Panel::Switch {
                        profile: account.clone(),
                        model: id.clone(),
                    };
                    cx.notify();
                }),
            );
        }
        out = out.child(list);
    }
    let previous = c.context().len();
    let note = if previous == 0 {
        ui.l.t("ui.chat_switch_nothing").to_string()
    } else {
        ui.l.f("ui.chat_switch_count", &[("n", &previous.to_string())])
    };
    let changed = profile != c.account.account || model != c.model_id;
    let ready = changed && enabled.iter().any(|p| p.id == profile);
    out.child(area::notice(ui, note)).child(
        area::cta(
            ui,
            "chat-switch-confirm",
            ui.l.t("ui.chat_switch_confirm"),
            ready,
            this.focus.get("chat-switch-confirm", cx),
        )
        .when(ready, |b| b.on_activate(cx, apply_switch)),
    )
}

fn sources_view(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    sources: &Sources,
    cx: &Context<PromptLens>,
) -> Div {
    let out = div().child(area::main_title(ui, ui.l.t("ui.chat_attach")));
    let list_focus = || this.focus.get("chat-sources-back", cx);
    let back_to_list = || {
        ui.btn_secondary(
            "chat-sources-back",
            ui.l.t("ui.chat_other_source"),
            list_focus(),
        )
        .on_activate(cx, |this, _, cx| {
            this.areas.chat.load_seq += 1;
            this.areas.chat.panel = Panel::Sources(Sources::List);
            cx.notify();
        })
    };
    match sources {
        Sources::List => {
            let linked = c
                .project_key
                .as_deref()
                .and_then(|key| hub.sources().map(|s| s.sources_for(key)))
                .unwrap_or_default();
            if linked.is_empty() {
                return out
                    .child(ui.body_sm(ui.l.t("ui.chat_sources_empty")))
                    .child(
                        area::cta(
                            ui,
                            "chat-sources-back",
                            ui.l.t("ui.chat_open_projects"),
                            true,
                            list_focus(),
                        )
                        .on_activate(cx, |this, window, cx| {
                            this.areas.chat.panel = Panel::None;
                            this.set_tab(Tab::Projects, window, cx);
                        }),
                    );
            }
            out.children(linked.into_iter().map(|source| {
                let (glyph, kind) = match source.kind {
                    SourceKind::Drive => ("▤", "ui.chat_source_drive"),
                    SourceKind::GitHub => ("⑂", "ui.chat_source_github"),
                };
                let key = format!("chat-source:{}", source.id);
                area::row(
                    ui,
                    eid(key.clone()),
                    glyph,
                    source.name.clone(),
                    ui.l.t(kind),
                    this.focus.get(key, cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    read_source(this, source.clone(), false, window, cx);
                })
            }))
        }
        Sources::Loading(name) => out
            .child(ui.title_md(name.clone()))
            .child(ui.body_sm(ui.l.t("ui.chat_source_loading")))
            .child(div().flex().child(back_to_list())),
        Sources::Offline { source, copy_ms } => {
            let source = (**source).clone();
            let when = ago(ui.l.lang(), *copy_ms);
            out.child(ui.title_md(source.name.clone()))
                .child(area::notice(
                    ui,
                    ui.l.f("ui.chat_source_offline_copy", &[("when", &when)]),
                ))
                .child(
                    area::cta(
                        ui,
                        "chat-source-copy",
                        ui.l.t("ui.chat_source_use_copy"),
                        true,
                        this.focus.get("chat-source-copy", cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        read_source(this, source.clone(), true, window, cx);
                    }),
                )
                .child(div().flex().child(back_to_list()))
        }
        Sources::Failed { source, key } => {
            let again = (**source).clone();
            out.child(ui.title_md(source.name.clone()))
                .child(area::notice(ui, ui.l.t(key)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(
                            ui.btn_secondary(
                                "chat-source-retry",
                                ui.l.t("ui.retry"),
                                this.focus.get("chat-source-retry", cx),
                            )
                            .on_activate(
                                cx,
                                move |this, window, cx| {
                                    read_source(this, again.clone(), false, window, cx);
                                },
                            ),
                        )
                        .child(back_to_list()),
                )
        }
        Sources::Excerpts(chosen) => {
            excerpts(this, ui, out, chosen, cx).child(div().flex().child(back_to_list()))
        }
    }
}

fn set_selection(this: &mut PromptLens, change: impl FnOnce(&mut Excerpts)) {
    if let Panel::Sources(Sources::Excerpts(chosen)) = &mut this.areas.chat.panel {
        chosen.update_selection(change);
    }
}

fn excerpts(
    this: &PromptLens,
    ui: &Ui,
    mut out: Div,
    chosen: &Excerpts,
    cx: &Context<PromptLens>,
) -> Div {
    out = out.child(ui.title_md(chosen.source.name.clone()));
    for (shown, key) in [
        (chosen.stale, "ui.chat_source_stale"),
        (chosen.changed, "ui.chat_source_changed"),
        (chosen.truncated, "ui.chat_source_truncated"),
        (chosen.first_sheet_only, "ui.chat_source_first_tab"),
    ] {
        if shown {
            out = out.child(area::notice(ui, ui.l.t(key)));
        }
    }
    if chosen.masked > 0 {
        out = out.child(ui.body_sm(ui.l.f(
            "ui.chat_source_masked",
            &[("n", &chosen.masked.to_string())],
        )));
    }
    out = out.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                ui.btn_secondary(
                    "chat-excerpts-all",
                    ui.l.t("ui.chat_select_all"),
                    this.focus.get("chat-excerpts-all", cx),
                )
                .on_activate(cx, |this, _, cx| {
                    set_selection(this, |e| e.selected = (0..e.parts.len()).collect());
                    cx.notify();
                }),
            )
            .child(
                ui.btn_secondary(
                    "chat-excerpts-none",
                    ui.l.t("ui.chat_clear_all"),
                    this.focus.get("chat-excerpts-none", cx),
                )
                .on_activate(cx, |this, _, cx| {
                    set_selection(this, |e| e.selected.clear());
                    cx.notify();
                }),
            ),
    );
    for (index, part) in chosen.parts.iter().enumerate() {
        let checked = chosen.selected.contains(&index);
        let key = format!("chat-excerpt:{index}");
        out = out.child(
            ui.menu_row(("chat-excerpt", index), checked, this.focus.get(key, cx))
                .items_start()
                .border_1()
                .border_color(ui.p.border())
                .child(ui.label(if checked { "☑" } else { "☐" }).flex_none())
                .child(ui.body_sm(part.clone()).flex_1().min_w_0())
                .on_activate(cx, move |this, _, cx| {
                    set_selection(this, |e| {
                        if !e.selected.remove(&index) {
                            e.selected.insert(index);
                        }
                    });
                    cx.notify();
                }),
        );
    }
    let n = excerpts_budget_tokens(chosen).to_string();
    out = out
        .child(ui.micro(ui.l.f("ui.chat_source_budget", &[("n", &n)])))
        .child(ui.body_sm(ui.l.t("ui.chat_source_only_selected")));
    if let Some(key) = chosen.error {
        out = out.child(area::notice(ui, ui.l.t(key)));
    }
    let ready = !chosen.selected.is_empty();
    out.child(
        area::cta(
            ui,
            "chat-excerpts-use",
            ui.l.t("ui.chat_source_use"),
            ready,
            this.focus.get("chat-excerpts-use", cx),
        )
        .when(ready, |b| b.on_activate(cx, use_excerpts)),
    )
}

fn start_view(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    skill: &str,
    cx: &Context<PromptLens>,
) -> Div {
    let lang = ui.l.lang();
    let found = hub.catalog(|catalog| {
        catalog.find(skill).map(|s| {
            (
                s.title(lang).to_string(),
                s.summary(lang).to_string(),
                s.capability,
                s.compatible(),
            )
        })
    });
    let Some((name, summary, capability, compatible)) = found else {
        return div().child(area::notice(ui, ui.l.t("ui.chat_skill_unavailable")));
    };
    let mut out = div()
        .child(area::main_title(ui, name))
        .child(ui.body_sm(summary))
        .child(ui.body_sm(ui.l.t(match capability {
            SkillCapability::AsksQuestions => "ui.skills_capability_asks",
            SkillCapability::WritesDocument => "ui.skills_capability_writes",
            SkillCapability::GuidesChat => "ui.skills_capability_guides",
        })));
    if !compatible {
        return out.child(area::notice(ui, ui.l.t("ui.skills_inactive")));
    }
    let busy = c.active_request().is_some();
    if busy {
        out = out.child(area::notice(ui, ui.l.t("ui.chat_busy")));
    }
    if capability == SkillCapability::GuidesChat {
        return out
            .child(
                area::cta(
                    ui,
                    "chat-start",
                    ui.l.t("ui.chat_guide_session"),
                    true,
                    this.focus.get("chat-start", cx),
                )
                .on_activate(cx, |this, window, cx| start(this, Some(false), window, cx)),
            )
            .child(
                div().flex().child(
                    ui.btn_secondary(
                        "chat-start-once",
                        ui.l.t("ui.chat_guide_once"),
                        this.focus.get("chat-start-once", cx),
                    )
                    .on_activate(cx, |this, window, cx| start(this, Some(true), window, cx)),
                ),
            );
    }
    let record = hub.skill(&c.id).ok().and_then(|s| s.interview);
    let mut ready = !busy;
    match record {
        Some(record) => {
            out = out
                .child(area::notice(ui, ui.l.t("ui.chat_carries_decisions")))
                .child(ui.body_sm(ui.l.f("ui.chat_goal_preview", &[("goal", &record.goal)])));
        }
        None => {
            ready &= !this.areas.chat.goal.read(cx).value().trim().is_empty();
            out = out
                .child(ui.field_label(ui.l.t("ui.chat_goal_label")))
                .child(
                    ui.field_frame()
                        .child(reveal_input(&this.areas.chat.goal))
                        .child(
                            Textarea::new(&this.areas.chat.goal)
                                .appearance(false)
                                .bordered(false),
                        ),
                );
        }
    }
    out.child(
        area::cta(
            ui,
            "chat-start",
            ui.l.t("ui.chat_start"),
            ready,
            this.focus.get("chat-start", cx),
        )
        .when(ready, |b| {
            b.on_activate(cx, |this, window, cx| start(this, None, window, cx))
        }),
    )
}

fn customize_section_view(
    this: &PromptLens,
    ui: &Ui,
    hub: &Arc<AgentHub>,
    c: &Conversation,
    saving: bool,
    feedback: Option<&SectionFeedback>,
    cx: &Context<PromptLens>,
) -> Div {
    if !hub.can_customize_section(&c.id) {
        return div().child(area::notice(
            ui,
            ui.l.t("ui.section_reject_missing_project"),
        ));
    }
    let Some((base_instructions, base_extraction)) = hub.catalog(|catalog| {
        let skill = catalog.find(ALLOWED_BASE)?;
        let extracted = sections::extract_section(&skill.instructions, ALLOWED_ANCHOR);
        Some((skill.instructions.clone(), extracted))
    }) else {
        return div().child(area::notice(ui, ui.l.t("ui.chat_skill_unavailable")));
    };
    let base_body = match &base_extraction {
        SectionExtraction::Found { body, .. } => body.clone(),
        SectionExtraction::Missing | SectionExtraction::Duplicated => String::new(),
    };
    let store_status = hub.sections_status();
    let storage_blocked = model::section_storage_blocked(c.is_private(), store_status);
    let saved_override = hub.section_override_for(&c.id);
    let saved_status = hub.section_status_for(&c.id);
    let draft = this.areas.chat.section_local.read(cx).value().to_string();
    let preview = hub.preview_section(&c.id, &draft);
    let project_label = sanitize_project_label(
        c.project_name.as_deref().or(c.project_key.as_deref()),
        redact_secrets,
    )
    .unwrap_or_else(|| ui.l.t("ui.chat_no_project").to_string());

    let mut out = div()
        .child(area::main_title(ui, ui.l.t("ui.section_editor_title")))
        .child(ui.body_sm(ui.l.f("ui.section_editor_subtitle", &[("anchor", ALLOWED_ANCHOR)])))
        .child(ui.micro(ui.l.f("ui.section_editor_project", &[("project", &project_label)])));

    if c.is_private() {
        out = out.child(area::notice(ui, ui.l.t("ui.section_editor_private_note")));
    }
    if let Some(key) = model::section_store_banner_key(c.is_private(), store_status) {
        out = out.child(area::notice(ui, ui.l.t(key)));
    }
    if let Some(SectionApplyResult::Conflict { reason, .. }) = saved_status {
        let (key, with_anchor) = model::section_conflict_key(&reason);
        let redo_body = match &base_extraction {
            SectionExtraction::Found { body, .. } => Some(body.clone()),
            SectionExtraction::Missing | SectionExtraction::Duplicated => None,
        };
        let can_discard = !saving && !storage_blocked;
        out = out.child(
            area::panel(ui)
                .child(area::notice(ui, section_message(ui, key, with_anchor)))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .child(
                            ui.btn_secondary(
                                "chat-section-redo",
                                ui.l.t("ui.section_conflict_redo"),
                                this.focus.get("chat-section-redo", cx),
                            )
                            .when(!saving, |b| {
                                b.on_activate(cx, move |this, window, cx| {
                                    if let Some(body) = redo_body.clone() {
                                        let field = this.areas.chat.section_local.clone();
                                        field.update(cx, |i, cx| i.set_value(body, window, cx));
                                        if let Panel::CustomizeSection { feedback, .. } =
                                            &mut this.areas.chat.panel
                                        {
                                            *feedback = Some(SectionFeedback {
                                                key: "ui.section_conflict_redo_hint",
                                                with_anchor: false,
                                                is_error: false,
                                            });
                                        }
                                    } else if let Panel::CustomizeSection { feedback, .. } =
                                        &mut this.areas.chat.panel
                                    {
                                        *feedback = Some(SectionFeedback {
                                            key: "ui.section_conflict_redo_unavailable",
                                            with_anchor: true,
                                            is_error: true,
                                        });
                                    }
                                    cx.notify();
                                })
                            }),
                        )
                        .child(
                            ui.btn_secondary(
                                "chat-section-discard",
                                ui.l.t("ui.section_conflict_discard"),
                                this.focus.get("chat-section-discard", cx),
                            )
                            .when(can_discard, |b| b.on_activate(cx, restore_section)),
                        ),
                ),
        );
    }
    if let Some(fb) = feedback {
        let mut msg = area::notice(ui, section_message(ui, fb.key, fb.with_anchor));
        if fb.is_error {
            msg = msg.border_color(ui.p.danger());
        }
        out = out.child(msg);
    }

    let base_display = if base_body.is_empty() {
        base_instructions
    } else {
        base_body.clone()
    };
    let columns = div()
        .flex()
        .flex_wrap()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(260.))
                .gap(px(6.))
                .child(ui.field_label(ui.l.t("ui.section_editor_base_title")))
                .child(
                    area::panel(ui)
                        .child(ui.micro(ALLOWED_ANCHOR).text_color(ui.p.muted()))
                        .child(ui.mono(base_display, TEXT_SMALL)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(260.))
                .gap(px(6.))
                .child(ui.field_label(ui.l.t("ui.section_editor_local_title")))
                .child(
                    ui.micro(ui.l.f(
                        "ui.section_editor_local_label",
                        &[("anchor", ALLOWED_ANCHOR)],
                    ))
                    .text_color(ui.p.muted()),
                )
                .child(
                    ui.field_frame()
                        .child(reveal_input(&this.areas.chat.section_local))
                        .child(
                            Textarea::new(&this.areas.chat.section_local)
                                .appearance(false)
                                .bordered(false),
                        ),
                ),
        );
    out = out.child(columns);

    out = out.child(ui.field_label(ui.l.t("ui.section_editor_result_title")));
    match preview {
        Some(SectionPreviewResult::Ready { result_text, .. }) => {
            out = out.child(area::panel(ui).child(ui.mono(result_text, TEXT_SMALL)));
        }
        Some(SectionPreviewResult::Invalid(rejection)) => {
            let key = model::section_rejection_key(rejection);
            out = out.child(area::notice(ui, ui.l.t(key)));
        }
        Some(SectionPreviewResult::BaseUnavailable(reason)) => {
            let (key, with_anchor) = model::section_conflict_key(&reason);
            out = out.child(area::notice(ui, section_message(ui, key, with_anchor)));
        }
        None => {}
    }

    let can_save = !saving && !storage_blocked;
    let can_restore = !saving
        && (saved_override.is_some() || draft != base_body)
        && (saved_override.is_none() || !storage_blocked);

    out.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(
                area::cta(
                    ui,
                    "chat-section-save",
                    ui.l.t("ui.section_editor_save"),
                    can_save,
                    this.focus.get("chat-section-save", cx),
                )
                .when(can_save, |b| b.on_activate(cx, save_section)),
            )
            .child(
                ui.btn_secondary(
                    "chat-section-restore",
                    ui.l.t("ui.section_editor_restore"),
                    this.focus.get("chat-section-restore", cx),
                )
                .when(can_restore, |b| b.on_activate(cx, restore_section)),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use promptlens_core::agent_chat::AccountRef;

    fn sample_source() -> SourceRef {
        SourceRef {
            id: "src-1".into(),
            project_key: "proj-1".into(),
            kind: SourceKind::GitHub,
            account: AccountRef::new("github", "octocat"),
            item_id: "owner/repo:README.md".into(),
            name: "README.md".into(),
            path: Some("README.md".into()),
            revision: "abc1234".into(),
            mime_type: "text/markdown".into(),
            linked_at: 1_700_000_000_000,
            read_at: Some(1_700_000_000_000),
            container: Some("owner/repo".into()),
            branch: Some("main".into()),
        }
    }

    fn sample_excerpts() -> Excerpts {
        let content = "First paragraph with several words.\n\nSecond paragraph with more words.\n\nThird paragraph at the end.";
        let result = SourceReadResult {
            state: SourceState::Ok,
            source: sample_source(),
            content: Some(content.into()),
            masked: 0,
            truncated: false,
            first_sheet_only: false,
            from_cache: false,
            revision_changed: false,
            stale: false,
            discarded: false,
        };
        match loaded(sample_source(), Some(result)) {
            Sources::Excerpts(excerpts) => *excerpts,
            _ => panic!("expected Sources::Excerpts"),
        }
    }

    #[test]
    fn excerpts_selected_tokens_updates_on_select_all_toggle_and_clear() {
        let mut excerpts = sample_excerpts();
        assert!(excerpts.parts.len() >= 2);
        assert_eq!(excerpts.selected_tokens, 0);

        // Select all updates cached token count to match exact BPE count of joined parts.
        excerpts.error = Some("ui.chat_source_too_large");
        excerpts.update_selection(|e| e.selected = (0..e.parts.len()).collect());
        let all_indices: Vec<usize> = (0..excerpts.parts.len()).collect();
        let expected_all = tokens_of(&join_excerpts(&excerpts.parts, &all_indices));
        assert!(expected_all > 0);
        assert_eq!(excerpts.selected_tokens, expected_all);
        assert_eq!(excerpts.error, None);

        // Toggling off a single excerpt recomputes the cached count for remaining excerpts.
        excerpts.update_selection(|e| {
            e.selected.remove(&0);
        });
        let without_first: Vec<usize> = excerpts.selected.iter().copied().collect();
        let expected_without_first = tokens_of(&join_excerpts(&excerpts.parts, &without_first));
        assert_eq!(excerpts.selected_tokens, expected_without_first);
        assert!(excerpts.selected_tokens < expected_all);

        // Toggling that excerpt back on restores the full token count.
        excerpts.update_selection(|e| {
            e.selected.insert(0);
        });
        assert_eq!(excerpts.selected_tokens, expected_all);

        // Clearing all resets selected_tokens to 0.
        excerpts.update_selection(|e| e.selected.clear());
        assert_eq!(excerpts.selected_tokens, 0);
    }

    #[test]
    fn excerpts_render_budget_reads_cached_selected_tokens_without_recomputing() {
        let mut excerpts = sample_excerpts();
        excerpts.selected.insert(0);
        // Set a sentinel value that does not match tokens_of(parts[0]) to prove
        // render budget reads the cached field directly instead of calling tokens_of.
        excerpts.selected_tokens = 9_999;
        assert_eq!(excerpts_budget_tokens(&excerpts), 9_999);
    }
}
