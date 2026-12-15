use super::*;
use crate::cache::mutate_cached_snapshot;
use crate::engine::{RedactionGroup, RedactionSource, RunJob, RunOutcome, run_job};
use crate::i18n::{Lang, tx};
use gpui::Context;
use promptlens_core::context::{CancellationToken, ContextBlock};
use promptlens_core::fallback::{StreamEvent, classify_error};
use promptlens_core::pipeline::EnhanceOutput;
use promptlens_core::prompts::Style;
use promptlens_core::rules::{applicable_rules, find_structure};
use promptlens_core::storage::history::NewEntry;
use promptlens_core::stream::stream_channel;
use promptlens_core::variables::{Variables, expand, expand_all, expand_structure};

impl AppState {
    // ------------------------------------------------------------------------------------
    // Melhorar
    // ------------------------------------------------------------------------------------

    pub fn cancel_enhance(&mut self, cx: &mut Context<Self>) {
        self.begin_cancel_enhance();
        cx.emit(StateEvent::EnhanceFinished);
        cx.notify();
    }

    pub(super) fn begin_cancel_enhance(&mut self) {
        self.enhance_gen = self.enhance_gen.wrapping_add(1);
        if let Some(token) = self.cancel.take() {
            token.cancel();
        }
        self.stream = None;
        if self.phase.busy() {
            self.phase = Phase::Cancelled;
            if let Some(entry) = self.undo.pop() {
                self.result = entry.result;
            }
        }
    }

    pub(super) fn finish_cancelled_for_gen(&mut self, generation: u64) -> bool {
        if self.enhance_gen != generation {
            return false;
        }
        self.cancel = None;
        self.stream = None;
        if self.phase.busy() {
            self.phase = Phase::Cancelled;
            if let Some(entry) = self.undo.pop() {
                self.result = entry.result;
            }
        }
        true
    }

    pub(super) fn advance_gathered_for_gen(
        &mut self,
        generation: u64,
        block: &ContextBlock,
    ) -> bool {
        if self.enhance_gen != generation || self.phase != Phase::Gathering {
            return false;
        }
        self.apply_block(block);
        self.phase = Phase::Calling;
        true
    }

    /// Aplica um lote de eventos de streaming pertencentes a `generation`.
    pub fn apply_stream_events(&mut self, generation: u64, events: &[StreamEvent]) -> bool {
        if self.enhance_gen != generation || self.phase != Phase::Calling || events.is_empty() {
            return false;
        }
        let mut changed = false;
        for ev in events {
            match ev {
                StreamEvent::Started { profile_id, model } => {
                    let display = self.streaming_model_label(profile_id, model);
                    self.stream = Some(StreamingState {
                        profile_id: profile_id.clone(),
                        model: display,
                        text: String::new(),
                        started_at: std::time::Instant::now(),
                        truncated: false,
                    });
                    changed = true;
                }
                StreamEvent::Delta(chunk) => {
                    if !chunk.is_empty() {
                        if self.stream.is_none() {
                            let model = self
                                .chain_labels()
                                .first()
                                .cloned()
                                .unwrap_or_else(|| "…".into());
                            self.stream = Some(StreamingState {
                                profile_id: String::new(),
                                model,
                                text: String::new(),
                                started_at: std::time::Instant::now(),
                                truncated: false,
                            });
                        }
                        if let Some(st) = &mut self.stream {
                            st.text.push_str(chunk);
                        }
                        changed = true;
                    }
                }
                StreamEvent::Reset => {
                    if let Some(st) = &mut self.stream {
                        st.text.clear();
                        st.truncated = false;
                        changed = true;
                    }
                }
                StreamEvent::Truncated => {
                    if let Some(st) = &mut self.stream {
                        st.truncated = true;
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    pub(super) fn streaming_model_label(&self, profile_id: &str, model: &str) -> String {
        let profile_label = self
            .profiles
            .iter()
            .find(|p| p.id == profile_id)
            .map(|p| p.label.trim())
            .filter(|l| !l.is_empty());
        let model_trimmed = model.trim();
        match (profile_label, model_trimmed.is_empty()) {
            (Some(label), false) if !label.eq_ignore_ascii_case(model_trimmed) => {
                format!("{label} · {model_trimmed}")
            }
            (Some(label), _) => label.to_string(),
            (None, false) => model_trimmed.to_string(),
            (None, true) => profile_id.to_string(),
        }
    }

    pub(super) fn apply_join_error_for_gen(&mut self, generation: u64, error: String) -> bool {
        if self.enhance_gen != generation {
            return false;
        }
        self.cancel = None;
        self.stream = None;
        self.phase = Phase::failed(error);
        self.mini_review_pending = true;
        if let Some(entry) = self.undo.pop() {
            self.result = entry.result;
        }
        true
    }

    pub fn enhance(&mut self, prompt: String, cx: &mut Context<Self>) {
        self.enhance_inner(prompt, None, None, cx);
    }

    pub fn enhance_with_profile(
        &mut self,
        prompt: String,
        profile_id: String,
        cx: &mut Context<Self>,
    ) {
        self.enhance_inner(prompt, Some(profile_id), None, cx);
    }

    /// Continua uma resposta truncada preservando o rascunho atual na pilha de desfazer.
    pub fn continue_truncated(&mut self, cx: &mut Context<Self>) {
        let Some(result) = self.visible_result() else {
            return;
        };
        let original = result.original.clone();
        let partial = result.text.clone();
        let profile_id = result.profile_id.clone();
        let prompt = build_continuation_prompt(self.lang, &original, &partial);
        self.enhance_inner(prompt, profile_id, Some(original), cx);
    }

    pub fn refine(&mut self, instruction: String, cx: &mut Context<Self>) {
        if self.phase.busy() || instruction.trim().is_empty() || self.result.is_none() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };
        let Some((generation, original, prior_result, instruction, cancel)) =
            self.begin_refine_state(instruction)
        else {
            return;
        };
        self.spawn_enhance_job(
            EnhanceRun {
                backend,
                generation,
                cancel,
                original_prompt: original.clone(),
                prompt: original,
                profile_override: None,
                prior_result: Some(prior_result),
                refinement: Some(instruction),
            },
            cx,
        );
    }

    pub(super) fn begin_enhance_state(&mut self, prompt: String) -> (u64, CancellationToken) {
        self.enhance_gen = self.enhance_gen.wrapping_add(1);
        let generation = self.enhance_gen;
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());
        self.undo.push(UndoEntry {
            text: prompt,
            result: self.result.take(),
        });
        self.stream = None;
        self.paste_recovery = None;
        self.paste_manual_retry_only = false;
        self.mini_review_pending = false;
        self.phase = Phase::Gathering;
        (generation, cancel)
    }

    pub(super) fn begin_refine_state(
        &mut self,
        instruction: String,
    ) -> Option<(u64, String, String, String, CancellationToken)> {
        if self.phase.busy() || instruction.trim().is_empty() {
            return None;
        }
        let current = self.result.as_ref()?;
        let original = current.original.clone();
        let prior_result = current.text.clone();
        let (generation, cancel) = self.begin_enhance_state(original.clone());
        Some((generation, original, prior_result, instruction, cancel))
    }

    pub(super) fn cached_preview_for(
        &self,
        prompt: &str,
        root: Option<&std::path::Path>,
        is_refinement: bool,
    ) -> Option<ContextBlock> {
        let expected_root = root.map(|p| p.display().to_string());
        self.preview
            .as_ref()
            .filter(|(text, block)| {
                (is_refinement || text == prompt)
                    && block.level == Some(self.level)
                    && block.root == expected_root
            })
            .map(|(_, block)| block.clone())
    }

    pub(super) fn enhance_inner(
        &mut self,
        prompt: String,
        profile_override: Option<String>,
        undo_text: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.phase.busy() {
            return;
        }
        if prompt.trim().is_empty() {
            let text = tx(self.lang, "ui.empty_prompt").to_string();
            self.notify_user(text, cx);
            return;
        }
        let Some(backend) = self.backend.clone() else {
            if self.loaded && self.primary_model_line(self.lang).is_none() {
                let text = tx(self.lang, "ui.setup_required_notice").to_string();
                self.notify_user(text, cx);
                cx.emit(StateEvent::OpenProviderSetup);
                return;
            }
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };
        let original_prompt = undo_text.unwrap_or_else(|| prompt.clone());
        let (generation, cancel) = self.begin_enhance_state(original_prompt.clone());
        self.spawn_enhance_job(
            EnhanceRun {
                backend,
                generation,
                cancel,
                prompt,
                original_prompt,
                profile_override,
                prior_result: None,
                refinement: None,
            },
            cx,
        );
    }

    pub(super) fn spawn_enhance_job(&mut self, run: EnhanceRun, cx: &mut Context<Self>) {
        let EnhanceRun {
            backend,
            generation,
            cancel,
            prompt,
            original_prompt,
            profile_override,
            prior_result,
            refinement,
        } = run;
        let live_vars_gen = self.live_vars_gen;
        let is_refinement = prior_result.is_some() && refinement.is_some();
        let request = self.context_request(&prompt);
        let preview = self.cached_preview_for(&prompt, request.root.as_deref(), is_refinement);
        let excluded = self.excluded.clone();
        let quick = self.quick.clone();
        let structure = match &quick {
            QuickSel::Structure(id) => find_structure(id, &self.structures),
            _ => None,
        };
        let style = match &quick {
            QuickSel::Style(s) => *s,
            _ => Style::parse(&self.settings.style).unwrap_or(Style::Balanced),
        };
        let project_key = self.project_key();
        let rules = applicable_rules(&self.rules, &request.workspace_name, project_key.as_deref());
        let (var_root, var_workspace) = (request.root.clone(), request.workspace_name.clone());
        let (settings, prefs, profiles, clis, attachments) = (
            self.settings.clone(),
            self.prefs.clone(),
            self.profiles.clone(),
            self.clis.clone(),
            self.attachments.clone(),
        );
        let effective_profile_override =
            profile_override.or_else(|| self.active_profile_override.clone());
        cx.emit(StateEvent::EnhanceStarted);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let gathered = match preview {
                Some(block) => Ok(block),
                None => backend.engine.gather_async(request, cancel.clone()).await,
            };
            let Ok(mut block) = gathered else {
                let _ = this.update(cx, |state, cx| {
                    if state.finish_cancelled_for_gen(generation) {
                        cx.emit(StateEvent::EnhanceFinished);
                        cx.notify();
                    }
                });
                return;
            };
            let active = this
                .update(cx, |state, cx| {
                    if !state.advance_gathered_for_gen(generation, &block) {
                        return false;
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !active {
                return;
            }
            // Excluir depois do orçamento evita enviar material que ficou fora da prévia.
            filter_preview(&mut block, &excluded);
            // Variáveis vivas: expandidas em regras, estrutura, prompt e instrução de refinamento.
            let wants_clipboard = mentions_clipboard(&prompt)
                || refinement.as_deref().is_some_and(mentions_clipboard)
                || rules.iter().any(|r| mentions_clipboard(r))
                || structure.as_ref().is_some_and(|s| {
                    mentions_clipboard(&s.label) || s.sections.iter().any(|t| mentions_clipboard(t))
                });
            let clipboard = if wants_clipboard {
                this.update(cx, |_, cx| {
                    cx.read_from_clipboard().and_then(|item| item.text())
                })
                .ok()
                .flatten()
            } else {
                None
            };
            let captured_selection = this
                .update(cx, |state, _| state.captured_selection.clone())
                .ok()
                .flatten();
            let base_vars = cx
                .background_executor()
                .spawn(async move {
                    Variables::from_project(var_root.as_deref(), &var_workspace, clipboard)
                })
                .await;
            let live = Variables {
                clipboard: None,
                ..base_vars.clone()
            };
            let mut vars = base_vars.with_now();
            vars.selection = captured_selection;
            let still_active = this
                .update(cx, |state, _| {
                    if state.enhance_gen != generation {
                        return false;
                    }
                    state.apply_live_vars(live_vars_gen, live);
                    true
                })
                .unwrap_or(false);
            if !still_active {
                return;
            }
            let rules = expand_all(&rules, &vars);
            let structure = structure.map(|s| expand_structure(&s, &vars));
            let expanded_refinement = refinement.map(|instr| expand(&instr, &vars));
            let job = RunJob {
                backend: backend.clone(),
                prompt: expand(&prompt, &vars),
                prior_result,
                refinement: expanded_refinement,
                context: block.clone(),
                style,
                structure,
                agent: settings.agent.clone(),
                output_language: settings.output_language.clone(),
                custom_instructions: settings.custom_instructions.clone(),
                rules,
                attachments,
                mask_secrets: prefs.mask_secrets,
                profiles,
                clis,
                preferred: effective_profile_override
                    .or_else(|| settings.preferred_profile_id.clone()),
                fallback: settings.fallback_enabled,
                fallback_on: settings.fallback_on,
                timeout_s: settings.timeout_seconds,
                allow_env: settings.allow_env_keys,
            };
            let (stream_tx, stream_rx) = stream_channel();
            let handle = promptlens_core::runtime::shared().spawn(run_job(
                job,
                cancel.clone(),
                Some(stream_tx),
            ));
            let stream_this = this.clone();
            let stream_cancel = cancel.clone();
            cx.spawn(async move |cx| {
                let executor = cx.background_executor().clone();
                drive_stream_consumer(
                    stream_rx,
                    stream_cancel,
                    |dur| executor.timer(dur),
                    |action| match action {
                        StreamConsumerAction::Batch(batch) => stream_this
                            .update(cx, |state, cx| {
                                if state.enhance_gen != generation {
                                    return false;
                                }
                                if state.apply_stream_events(generation, &batch) {
                                    cx.notify();
                                }
                                true
                            })
                            .unwrap_or(false),
                        StreamConsumerAction::IdleTick => stream_this
                            .update(cx, |state, cx| {
                                if state.enhance_gen != generation || state.phase != Phase::Calling
                                {
                                    return false;
                                }
                                cx.notify();
                                true
                            })
                            .unwrap_or(false),
                    },
                )
                .await;
            })
            .detach();
            let outcome = handle.await;
            let _ = this.update(cx, |state, cx| match outcome {
                Ok(outcome) => {
                    state.finish_enhance(generation, outcome, block, original_prompt, quick, cx)
                }
                Err(error) => {
                    if state.apply_join_error_for_gen(generation, error.to_string()) {
                        cx.emit(StateEvent::EnhanceFinished);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn apply_enhance_outcome(
        &mut self,
        generation: u64,
        outcome: &RunOutcome,
        block: &ContextBlock,
        original: String,
        quick: QuickSel,
        lang: Lang,
    ) -> Option<EnhanceOutput> {
        if self.enhance_gen != generation || self.phase == Phase::Cancelled {
            return None;
        }
        self.cancel = None;
        self.stream = None;
        match &outcome.result {
            Ok(out) => {
                if let Some(pid) = &out.profile_id {
                    self.conn.insert(pid.clone(), Conn::Ok(out.ms));
                }
                let enhanced = self.build_enhanced(out, block, outcome, original, quick, lang);
                self.result = Some(enhanced);
                self.phase = Phase::Done;
                self.mini_review_pending = true;
                Some(out.clone())
            }
            Err(error) => {
                let mut text = promptlens_core::i18n::error_text(lang, &error.error);
                if error.error.code == promptlens_core::error::ErrorCode::Cancelled {
                    self.phase = Phase::Cancelled;
                } else {
                    let primary_attempt = error
                        .attempts
                        .iter()
                        .find(|a| !a.ok && a.class.is_some())
                        .or_else(|| error.attempts.iter().find(|a| !a.ok));
                    let primary_class = primary_attempt
                        .and_then(|a| a.class)
                        .or_else(|| Some(classify_error(&error.error)));
                    let failed_profile_id = primary_attempt.map(|a| a.profile_id.clone());
                    for a in error.attempts.iter().filter(|a| !a.ok) {
                        let raw = a.error.as_deref().unwrap_or("");
                        if a.error.is_some() || a.error_key.is_some() || a.class.is_some() {
                            let name = outcome
                                .labels
                                .get(&a.profile_id)
                                .cloned()
                                .unwrap_or_else(|| a.profile_id.clone());
                            text.push_str(&format!("\n{name} — {}", attempt_reason(lang, a, raw)));
                        }
                    }
                    self.phase = Phase::Failed {
                        message: text,
                        primary_class,
                        failed_profile_id,
                    };
                    self.mini_review_pending = true;
                }
                if let Some(entry) = self.undo.pop() {
                    self.result = entry.result;
                }
                None
            }
        }
    }

    pub(super) fn finish_enhance(
        &mut self,
        generation: u64,
        outcome: RunOutcome,
        block: ContextBlock,
        original: String,
        quick: QuickSel,
        cx: &mut Context<Self>,
    ) {
        if self.enhance_gen != generation || self.phase == Phase::Cancelled {
            return;
        }
        if let Some(telemetry) = outcome.telemetry.clone() {
            self.telemetry = telemetry;
            self.sync_process_cache(cx);
        }
        if let Some(out) =
            self.apply_enhance_outcome(generation, &outcome, &block, original, quick, self.lang)
        {
            self.save_history_entry(&out, &outcome.sent_prompt, cx);
            if let Some(summary) = crate::engine::summarize_dropped_attachments(
                self.lang,
                &outcome.dropped_attachments,
            ) {
                self.notify_user(summary, cx);
            }
        }
        cx.emit(StateEvent::EnhanceFinished);
        cx.notify();
    }

    pub(super) fn build_enhanced(
        &self,
        out: &EnhanceOutput,
        block: &ContextBlock,
        outcome: &RunOutcome,
        original: String,
        quick: QuickSel,
        lang: Lang,
    ) -> Enhanced {
        let label_of = |id: &str| {
            outcome
                .labels
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.to_string())
        };
        let model = out.profile_id.as_deref().map(label_of).unwrap_or_default();
        let failed: Vec<FallbackLine> = out
            .attempts
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.ok)
            .map(|(idx, a)| {
                let next_target = out
                    .attempts
                    .get(idx + 1)
                    .map(|next| label_of(&next.profile_id))
                    .unwrap_or_else(|| model.clone());
                FallbackLine {
                    profile_id: a.profile_id.clone(),
                    from: label_of(&a.profile_id),
                    reason: a
                        .error
                        .as_deref()
                        .map(|e| attempt_reason(lang, a, e))
                        .unwrap_or_default(),
                    next_target,
                }
            })
            .collect();
        let fell_back =
            (!failed.is_empty() && out.profile_id.is_some()).then(|| (failed, model.clone()));
        let masked_labels: Vec<String> = self
            .context
            .iter()
            .filter(|c| c.masked && !self.excluded.contains(&c.id))
            .map(|c| c.label.clone())
            .collect();
        let mut redactions = outcome.redactions.clone();
        for item in &block.items {
            if !item.masked_secrets.is_empty() {
                redactions.push(RedactionGroup {
                    source: RedactionSource::Context(item.label.clone()),
                    entries: item.masked_secrets.clone(),
                });
            }
        }
        Enhanced {
            text: out.text.clone(),
            original,
            model,
            profile_id: out.profile_id.clone(),
            ms: out.ms,
            bypassed: out.bypassed,
            truncated: out.truncated,
            quick,
            fell_back,
            secrets: block.secrets_masked + outcome.prompt_secrets,
            masked_labels,
            redactions,
            notes: block.notes.clone(),
            redacted_files: outcome.redacted_files.clone(),
            dropped_attachments: outcome.dropped_attachments.clone(),
        }
    }

    pub(super) fn save_history_entry(
        &mut self,
        out: &EnhanceOutput,
        sent_prompt: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.prefs.save_history || out.bypassed {
            return;
        }
        let entry = NewEntry {
            project: self.project_key(),
            model: out.model.clone().unwrap_or_default(),
            profile_id: out.profile_id.clone().unwrap_or_default(),
            style: self.settings.style.clone(),
            original: sent_prompt.to_string(),
            enhanced: out.text.clone(),
            duration_ms: i64::try_from(out.ms).unwrap_or(i64::MAX),
        };
        let Some(backend) = self.backend.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { backend.storage.history().and_then(|h| h.add(&entry)) })
                .await;
            let added = result.is_ok();
            let updated = this.update(cx, |state, cx| match result {
                Ok(_) => {
                    state.history_count += 1;
                    if !state.has_history_filters() {
                        state.history_match_count += 1;
                    }
                    state.history_filters_dirty = true;
                    state.history_filters_gen += 1;
                    state.sync_process_cache(cx);
                    cx.notify();
                }
                Err(error) => state.report_save(Err(error.into()), cx),
            });
            if updated.is_err() && added {
                cx.update(|cx| {
                    mutate_cached_snapshot(cx, |snap| snap.history_count += 1);
                });
            }
        })
        .detach();
    }

    pub(super) fn undo_state(&mut self) -> Option<String> {
        let entry = self.undo.pop()?;
        self.result = entry.result;
        self.phase = if self.result.is_some() {
            Phase::Done
        } else {
            Phase::Idle
        };
        Some(entry.text)
    }

    /// `Desfazer`: volta ao texto e ao resultado anteriores ao último "Melhorar".
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.undo_state() {
            cx.emit(StateEvent::SetComposer(text));
            cx.notify();
        }
    }

    /// Edição do rascunho: o texto do resultado muda, o original e o desfazer continuam.
    pub fn set_result_text(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(result) = &mut self.result {
            result.text = text;
            cx.notify();
        }
    }

    pub fn active_context_secrets(&self) -> usize {
        self.context
            .iter()
            .filter(|c| !self.excluded.contains(&c.id))
            .map(|c| c.secrets_masked)
            .sum()
    }

    /// Substitui o texto do resultado empilhando o estado atual em `undo` (usado por reversões do diff).
    pub fn replace_result_text_undoable(&mut self, text: String, cx: &mut Context<Self>) {
        if self.push_result_undo_and_replace(text) {
            cx.notify();
        }
    }

    pub(super) fn push_result_undo_and_replace(&mut self, text: String) -> bool {
        let Some(current) = self.result.clone() else {
            return false;
        };
        if current.text == text {
            return false;
        }
        self.undo.push(UndoEntry {
            text: current.original.clone(),
            result: Some(current),
        });
        if let Some(result) = &mut self.result {
            result.text = text;
        }
        true
    }

    pub fn secrets_total(&self) -> usize {
        self.result
            .as_ref()
            .map_or_else(|| self.active_context_secrets(), |r| r.secrets)
    }
}

/// Monta o prompt de continuação preservando o pedido original e o rascunho parcial gerado.
pub fn build_continuation_prompt(lang: Lang, original: &str, partial: &str) -> String {
    match lang {
        Lang::PtBr => format!(
            "Continue e conclua o prompt estruturado abaixo a partir de onde ele foi interrompido pelo limite de tokens, preservando todo o conteúdo já produzido e mantendo a mesma estrutura.\n\nPedido original:\n{original}\n\nRascunho parcial preservado:\n{partial}"
        ),
        Lang::En => format!(
            "Continue and finish the structured prompt below from where it stopped at the token limit, preserving all content already produced and keeping the same structure.\n\nOriginal request:\n{original}\n\nPreserved partial draft:\n{partial}"
        ),
    }
}
