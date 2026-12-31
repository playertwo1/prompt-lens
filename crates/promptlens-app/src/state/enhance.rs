use super::*;

pub(super) enum ClassifiedFailure {
    Cancelled,
    Failed {
        message: String,
        primary_class: Option<ErrorClass>,
        failed_profile_id: Option<String>,
    },
}

pub(super) fn classify_enhance_failure(
    lang: Lang,
    error: &promptlens_core::pipeline::EnhanceError,
    labels: &HashMap<String, String>,
    fallback_profile_id: Option<&str>,
) -> ClassifiedFailure {
    if error.error.code == promptlens_core::error::ErrorCode::Cancelled {
        return ClassifiedFailure::Cancelled;
    }
    let primary_attempt = error
        .attempts
        .iter()
        .find(|a| !a.ok && a.class.is_some())
        .or_else(|| error.attempts.iter().find(|a| !a.ok));
    let primary_class = primary_attempt
        .and_then(|a| a.class)
        .or_else(|| Some(classify_error(&error.error)));
    let failed_profile_id = primary_attempt
        .map(|a| a.profile_id.clone())
        .or_else(|| fallback_profile_id.map(str::to_string));
    let mut message = promptlens_core::i18n::error_text(lang, &error.error);
    for a in error.attempts.iter().filter(|a| !a.ok) {
        let raw = a.error.as_deref().unwrap_or("");
        if a.error.is_some() || a.error_key.is_some() || a.class.is_some() {
            let name = labels
                .get(&a.profile_id)
                .cloned()
                .unwrap_or_else(|| a.profile_id.clone());
            message.push_str(&format!("\n{name} — {}", attempt_reason(lang, a, raw)));
        }
    }
    ClassifiedFailure::Failed {
        message,
        primary_class,
        failed_profile_id,
    }
}

pub(super) fn structure_mentions_clipboard(structure: &Structure) -> bool {
    mentions_clipboard(&structure.label) || structure.sections.iter().any(|t| mentions_clipboard(t))
}

pub(super) async fn resolve_live_variables<F>(
    this: &gpui::WeakEntity<AppState>,
    cx: &mut gpui::AsyncApp,
    wants_clipboard: bool,
    var_root: Option<PathBuf>,
    var_workspace: String,
    live_vars_gen: u64,
    is_still_active: F,
) -> Option<Variables>
where
    F: FnOnce(&AppState) -> bool,
{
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
        .spawn(
            async move { Variables::from_project(var_root.as_deref(), &var_workspace, clipboard) },
        )
        .await;
    let live = Variables {
        clipboard: None,
        ..base_vars.clone()
    };
    let mut vars = base_vars.with_now();
    vars.selection = captured_selection;
    let still_active = this
        .update(cx, |state, _| {
            if !is_still_active(state) {
                return false;
            }
            state.apply_live_vars(live_vars_gen, live);
            true
        })
        .unwrap_or(false);
    still_active.then_some(vars)
}

/// Achados da conferência automática do último resultado (R5). Não é salvo nem registrado.
#[derive(Debug, Clone)]
pub struct Fidelity {
    /// Texto conferido: se o resultado mudar, os achados deixam de valer.
    pub text: String,
    pub report: FidelityReport,
    pub open: bool,
}

/// Parcial, cancelado, com erro ou sem chamada a modelo não é conferido.
pub(crate) fn should_check(phase: &Phase, truncated: bool, bypassed: bool) -> bool {
    *phase == Phase::Done && !truncated && !bypassed
}

/// Executa `check_fidelity` fora da thread de UI e aplica o relatório apenas se o estado atual
/// continuar na mesma geração e com o mesmo texto de resultado.
pub(super) async fn run_background_fidelity_check(
    this: gpui::WeakEntity<AppState>,
    cx: &mut gpui::AsyncApp,
    generation: u64,
    sent: String,
    context: String,
    result_text: String,
) {
    let expected_text = result_text.clone();
    let report = cx
        .background_executor()
        .spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                check_fidelity(&sent, &context, &result_text)
            }))
            .ok()
        })
        .await;
    let Some(report) = report else {
        return;
    };
    let _ = this.update(cx, |state, cx| {
        if state.apply_fidelity_report(generation, &expected_text, report) {
            cx.notify();
        }
    });
}

impl AppState {
    /// Extrai os dados para a conferência de fidelidade fora da thread de UI quando o resultado
    /// atual ainda pertence a `generation` e atende `should_check`.
    pub(super) fn pending_fidelity_check(
        &self,
        generation: u64,
        sent: String,
        context: Option<String>,
    ) -> Option<(String, String, String)> {
        let result = self.result.as_ref()?;
        if self.enhance_gen != generation
            || !should_check(&self.phase, result.truncated, result.bypassed)
        {
            return None;
        }
        let context = context?;
        Some((sent, context, result.text.clone()))
    }

    /// Aplica o relatório de fidelidade calculado em segundo plano apenas se o pedido e o texto
    /// do resultado continuarem atuais; sem achados, nada é guardado.
    pub(super) fn apply_fidelity_report(
        &mut self,
        generation: u64,
        expected_text: &str,
        report: FidelityReport,
    ) -> bool {
        let Some(result) = &self.result else {
            return false;
        };
        if self.enhance_gen != generation
            || !should_check(&self.phase, result.truncated, result.bypassed)
            || result.text != expected_text
        {
            return false;
        }
        if report.missing.is_empty() && report.added.is_empty() {
            return false;
        }
        self.fidelity = Some(Fidelity {
            text: result.text.clone(),
            report,
            open: false,
        });
        true
    }

    /// Achados que ainda valem para o resultado visível.
    pub fn current_fidelity(&self) -> Option<&Fidelity> {
        let result = self.visible_result()?;
        self.fidelity.as_ref().filter(|f| f.text == result.text)
    }

    /// Estado do leitor novo válido para o resultado visível atual.
    pub fn current_fresh_reader(&self) -> Option<&FreshReaderUiState> {
        let result = self.visible_result()?;
        self.fresh_reader
            .has_content()
            .then_some(&self.fresh_reader)
            .filter(|fr| fr.for_text == result.text)
    }

    /// Executa o teste opcional do leitor novo (R13) apenas com o prompt final melhorado.
    pub fn run_fresh_reader(&mut self, candidate: String, cx: &mut Context<Self>) {
        if self.fresh_reader.busy || candidate.trim().is_empty() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        if !self.guard_provider_setup(cx) {
            return;
        }
        if let Some(prev) = self.fresh_reader.cancel.take() {
            prev.cancel();
        }
        let next_gen = self.fresh_reader.generation.wrapping_add(1);
        let cancel = CancellationToken::new();
        self.fresh_reader = FreshReaderUiState {
            busy: true,
            output: None,
            error: None,
            for_text: candidate.clone(),
            generation: next_gen,
            cancel: Some(cancel.clone()),
        };
        let preferred = self
            .active_profile_override
            .clone()
            .or_else(|| self.settings.preferred_profile_id.clone());
        let job = crate::engine::FreshReaderJob {
            backend,
            candidate,
            lang: self.lang,
            profiles: self.profiles.clone(),
            clis: self.clis.clone(),
            preferred,
            fallback: self.settings.fallback_enabled,
            fallback_on: self.settings.fallback_on,
            timeout_s: self.settings.timeout_seconds,
            allow_env: self.settings.allow_env_keys,
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = promptlens_core::runtime::shared()
                .spawn(crate::engine::run_fresh_reader_job(job, cancel))
                .await;
            let _ = this.update(cx, |state, cx| {
                if state.fresh_reader.generation != next_gen {
                    return;
                }
                state.fresh_reader.busy = false;
                state.fresh_reader.cancel = None;
                match outcome {
                    Ok(Ok(text)) => {
                        state.fresh_reader.output = Some(text);
                        state.fresh_reader.error = None;
                    }
                    Ok(Err(crate::engine::FreshReaderError::Cancelled)) => {
                        state.fresh_reader.clear();
                    }
                    Ok(Err(err)) => {
                        state.fresh_reader.output = None;
                        state.fresh_reader.error = Some(err);
                    }
                    Err(_join_err) => {
                        state.fresh_reader.output = None;
                        state.fresh_reader.error =
                            Some(crate::engine::FreshReaderError::Unexpected);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Cancela a consulta em andamento do leitor novo e limpa o cartão sem alterar o prompt.
    pub fn cancel_fresh_reader(&mut self, cx: &mut Context<Self>) {
        if !self.fresh_reader.has_content() {
            return;
        }
        self.fresh_reader.clear();
        cx.notify();
    }

    /// Dispensa o cartão do leitor novo sem alterar o prompt melhorado.
    pub fn dismiss_fresh_reader(&mut self, cx: &mut Context<Self>) {
        if !self.fresh_reader.has_content() {
            return;
        }
        self.fresh_reader.clear();
        cx.notify();
    }

    pub fn cancel_enhance(&mut self, cx: &mut Context<Self>) {
        self.begin_cancel_enhance();
        cx.emit(StateEvent::EnhanceFinished);
        cx.notify();
    }

    pub(super) fn begin_cancel_enhance(&mut self) {
        self.enhance_gen = self.enhance_gen.wrapping_add(1);
        if let Some(handle) = self.enhance_active_turn.take() {
            self.agent
                .cancel_turn_in_session(&handle.session_id, handle.turn_id);
        } else {
            let _ = self.agent.cancel_active_turn();
        }
        if let Some(token) = self.cancel.take() {
            token.cancel();
        }
        self.stream = None;
        self.stream_continuation = None;
        if self.phase.busy() {
            self.phase = Phase::Cancelled;
            if let Some(entry) = self.undo.pop_back() {
                self.result = entry.result;
            }
        }
    }

    pub(super) fn finish_cancelled_for_gen(&mut self, generation: u64) -> bool {
        if self.enhance_gen != generation {
            return false;
        }
        if let Some(handle) = self.enhance_active_turn.take() {
            self.agent
                .cancel_turn_in_session(&handle.session_id, handle.turn_id);
        }
        self.cancel = None;
        self.stream = None;
        self.stream_continuation = None;
        if self.phase.busy() {
            self.phase = Phase::Cancelled;
            if let Some(entry) = self.undo.pop_back() {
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
                    let text = if let Some((prefix, suffix)) = &mut self.stream_continuation {
                        suffix.clear();
                        prefix.clone()
                    } else {
                        String::new()
                    };
                    self.stream = Some(StreamingState {
                        profile_id: profile_id.clone(),
                        model: display,
                        text,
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
                            let text = self
                                .stream_continuation
                                .as_ref()
                                .map(|(prefix, _)| prefix.clone())
                                .unwrap_or_default();
                            self.stream = Some(StreamingState {
                                profile_id: String::new(),
                                model,
                                text,
                                started_at: std::time::Instant::now(),
                                truncated: false,
                            });
                        }
                        if let Some(st) = &mut self.stream {
                            if let Some((prefix, suffix)) = &mut self.stream_continuation {
                                suffix.push_str(chunk);
                                st.text = stitch_continuation(prefix, suffix);
                            } else {
                                st.text.push_str(chunk);
                            }
                        }
                        if let Some(handle) = self.enhance_active_turn.as_ref() {
                            self.agent.append_active_turn_chunk(handle, chunk);
                        }
                        changed = true;
                    }
                }
                StreamEvent::Reset => {
                    if let Some(st) = &mut self.stream {
                        if let Some((prefix, suffix)) = &mut self.stream_continuation {
                            suffix.clear();
                            st.text = prefix.clone();
                        } else {
                            st.text.clear();
                        }
                        st.truncated = false;
                        changed = true;
                    }
                    if let Some(handle) = self.enhance_active_turn.as_ref()
                        && self.agent.reset_active_turn_content(handle)
                    {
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
        if let Some(handle) = self.enhance_active_turn.take() {
            self.agent.fail_active_turn(&handle);
        }
        self.cancel = None;
        self.stream = None;
        self.stream_continuation = None;
        self.phase = Phase::failed(error);
        self.mini_review_pending = true;
        if let Some(entry) = self.undo.pop_back() {
            self.result = entry.result;
        }
        true
    }

    /// Coleta o catálogo atual de skills (embutidas + importadas) para resolução de diretivas e origens.
    pub(crate) fn prompt_skill_catalog(&self) -> Vec<promptlens_core::skills::catalog::Skill> {
        self.agents
            .as_ref()
            .map(|hub| {
                hub.catalog(|c| {
                    promptlens_core::skills::catalog::built_in()
                        .iter()
                        .chain(c.imported().iter())
                        .cloned()
                        .collect()
                })
            })
            .unwrap_or_else(|| promptlens_core::skills::catalog::built_in().to_vec())
    }

    /// Atualiza o modo de Skills do Melhorar e refresca `previewed_origins` para manter a prévia sincronizada.
    pub fn set_improve_skill_mode_state(
        &mut self,
        mode: promptlens_core::skills::enhance::SkillSelectionMode,
        prompt: &str,
    ) {
        self.improve_skill_mode = mode;
        let _ = self.record_previewed_origins(prompt);
    }

    /// Atualiza o modo de Skills do Melhorar e refresca `previewed_origins` para manter a prévia sincronizada.
    pub fn set_improve_skill_mode(
        &mut self,
        mode: promptlens_core::skills::enhance::SkillSelectionMode,
        prompt: &str,
        cx: &mut Context<Self>,
    ) {
        self.set_improve_skill_mode_state(mode, prompt);
        cx.notify();
    }

    /// Desativa a diretiva de Skills do Melhorar (`Off`) e refresca `previewed_origins`.
    pub fn clear_improve_skill_mode(&mut self, prompt: &str, cx: &mut Context<Self>) {
        self.set_improve_skill_mode(
            promptlens_core::skills::enhance::SkillSelectionMode::Off,
            prompt,
            cx,
        );
    }

    /// Atualiza o modo de Enxame do Melhorar e refresca `previewed_origins` para manter a prévia sincronizada.
    pub fn set_improve_swarm_mode_state(
        &mut self,
        mode: promptlens_core::swarm::SwarmSelectionMode,
        prompt: &str,
    ) {
        self.improve_swarm_mode = mode;
        let _ = self.record_previewed_origins(prompt);
    }

    /// Atualiza o modo de Enxame do Melhorar e refresca `previewed_origins` para manter a prévia sincronizada.
    pub fn set_improve_swarm_mode(
        &mut self,
        mode: promptlens_core::swarm::SwarmSelectionMode,
        prompt: &str,
        cx: &mut Context<Self>,
    ) {
        self.set_improve_swarm_mode_state(mode, prompt);
        cx.notify();
    }

    /// Desativa a diretiva de Enxame do Melhorar (`Off`) e refresca `previewed_origins`.
    pub fn clear_improve_swarm_mode(&mut self, prompt: &str, cx: &mut Context<Self>) {
        self.set_improve_swarm_mode(promptlens_core::swarm::SwarmSelectionMode::Off, prompt, cx);
    }

    /// Resolve as diretivas de Skills e Enxame para o Melhorar. Seleção inválida retorna erro
    /// visível em vez de seguir silenciosamente sem a diretiva pedida.
    pub(super) fn resolve_improve_directives(
        &self,
    ) -> Result<(Option<String>, Option<String>), String> {
        let skill_directive = if self.improve_skill_mode.is_off() {
            None
        } else {
            let catalog = self.prompt_skill_catalog();
            promptlens_core::skills::enhance::try_build_skill_system_directive(
                &self.improve_skill_mode,
                &catalog,
                self.lang,
            )
            .map_err(|err| err.to_string())?
        };
        let swarm_directive = promptlens_core::swarm::try_build_swarm_system_directive(
            &self.improve_swarm_mode,
            self.lang,
        )
        .map_err(|err| err.message(self.lang))?;
        Ok((skill_directive, swarm_directive))
    }

    pub fn enhance(&mut self, prompt: String, cx: &mut Context<Self>) {
        self.enhance_inner(prompt, None, cx);
    }

    pub fn enhance_with_profile(
        &mut self,
        prompt: String,
        profile_id: String,
        cx: &mut Context<Self>,
    ) {
        self.enhance_inner(prompt, Some(profile_id), cx);
    }

    /// Continua uma resposta truncada preservando o rascunho atual na pilha de desfazer.
    pub fn continue_truncated(&mut self, cx: &mut Context<Self>) {
        if self.phase.busy() || self.visible_result().is_none() {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };
        if !self.guard_provider_setup(cx) {
            return;
        }
        let Some((generation, original, partial, profile_id, cancel)) = self.begin_continue_state()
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
                profile_override: profile_id,
                prior_result: Some(partial),
                refinement: None,
                continuation: true,
            },
            cx,
        );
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
        if !self.guard_provider_setup(cx) {
            return;
        }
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
                prompt: original.clone(),
                original_prompt: original,
                profile_override: None,
                prior_result: Some(prior_result),
                refinement: Some(instruction),
                continuation: false,
            },
            cx,
        );
    }

    pub(super) fn begin_enhance_state(&mut self, prompt: String) -> (u64, CancellationToken) {
        if let Some(ab) = self.ab_compare.take() {
            ab.gather_cancel.cancel();
            ab.slot_a.cancel.cancel();
            ab.slot_b.cancel.cancel();
        }
        if let Some(prev) = self.enhance_active_turn.take() {
            self.agent
                .cancel_turn_in_session(&prev.session_id, prev.turn_id);
        }
        self.enhance_gen = self.enhance_gen.wrapping_add(1);
        self.fidelity = None;
        self.scope_preview = None;
        self.fresh_reader.clear();
        let generation = self.enhance_gen;
        self.enhance_active_turn = self.agent.begin_assistant_turn("");
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());
        let previous = self.result.take();
        self.push_undo(UndoEntry {
            text: prompt,
            result: previous,
        });
        self.stream = None;
        self.stream_continuation = None;
        self.paste_recovery = None;
        self.paste_manual_retry_only = false;
        self.mini_review_pending = false;
        self.phase = Phase::Gathering;
        (generation, cancel)
    }

    pub(super) fn begin_continue_state(
        &mut self,
    ) -> Option<(u64, String, String, Option<String>, CancellationToken)> {
        if self.phase.busy() {
            return None;
        }
        let current = self.visible_result()?;
        let original = current.original.clone();
        let partial = current.text.clone();
        if partial.trim().is_empty() {
            return None;
        }
        let profile_id = current.profile_id.clone();
        let model = if current.model.trim().is_empty() {
            self.chain_labels()
                .first()
                .cloned()
                .unwrap_or_else(|| "…".into())
        } else {
            current.model.clone()
        };
        let (generation, cancel) = self.begin_enhance_state(original.clone());
        self.stream_continuation = Some((partial.clone(), String::new()));
        self.stream = Some(StreamingState {
            profile_id: profile_id.clone().unwrap_or_default(),
            model,
            text: partial.clone(),
            started_at: std::time::Instant::now(),
            truncated: false,
        });
        Some((generation, original, partial, profile_id, cancel))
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

    pub(super) fn needs_provider_setup(&self) -> bool {
        self.backend.is_some() && self.loaded && self.primary_model_line(self.lang).is_none()
    }

    pub(super) fn guard_provider_setup(&mut self, cx: &mut Context<Self>) -> bool {
        if self.needs_provider_setup() {
            let text = tx(self.lang, "ui.setup_required_notice").to_string();
            self.notify_user(text, cx);
            cx.emit(StateEvent::OpenProviderSetup);
            return false;
        }
        true
    }

    pub(super) fn prepare_enhance_context(
        &self,
        original_prompt: &str,
        is_refinement: bool,
    ) -> (Request, Option<ContextBlock>) {
        let request = self.context_request(original_prompt);
        let preview =
            self.cached_preview_for(original_prompt, request.root.as_deref(), is_refinement);
        (request, preview)
    }

    /// Confere se projeto ou regra mudou depois da última prévia vista no editor (S15.3).
    /// Recusa uma vez (`None`) limpando a marca; repetir envia com as origens atuais.
    /// Modo e estrutura são escolhas do rascunho e não pedem revisão.
    pub(crate) fn check_editor_origins(&mut self, prompt: &str) -> Option<ResolvedEditor> {
        let resolved = self.resolve_editor_instructions(prompt);
        let current_project = self.project_key();
        if let Some((prev_project, prev_origins)) = &self.previewed_origins
            && editor_origins_changed(
                prev_project.as_deref(),
                prev_origins,
                current_project.as_deref(),
                &resolved.origins,
            )
        {
            self.previewed_origins = None;
            return None;
        }
        Some(resolved)
    }

    pub(super) fn enhance_inner(
        &mut self,
        prompt: String,
        profile_override: Option<String>,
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
            let text = tx(self.lang, "ui.loading").to_string();
            self.notify_user(text, cx);
            return;
        };
        if !self.guard_provider_setup(cx) {
            return;
        }
        if self.check_editor_origins(&prompt).is_none() {
            let text = tx(self.lang, "ui.origins_changed_review").to_string();
            self.notify_user(text, cx);
            return;
        }
        let original_prompt = prompt.clone();
        self.agent.record_user_turn(&original_prompt);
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
                continuation: false,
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
            continuation,
        } = run;
        let live_vars_gen = self.live_vars_gen;
        let is_refinement = should_reuse_cached_preview(
            prior_result.as_deref(),
            refinement.as_deref(),
            continuation,
        );
        let (request, preview) = self.prepare_enhance_context(&original_prompt, is_refinement);
        let excluded = self.excluded.clone();
        let quick = self.quick.clone();
        let structure = match &quick {
            QuickSel::Structure(id) => find_structure(id, &self.structures),
            _ => None,
        };
        let (style, custom_instructions) = self.resolve_active_style_and_custom();
        let (skill_directive, swarm_directive) = match self.resolve_improve_directives() {
            Ok(directives) => directives,
            Err(err) => {
                if self.apply_join_error_for_gen(generation, err) {
                    cx.emit(StateEvent::EnhanceFinished);
                    cx.notify();
                }
                return;
            }
        };
        let resolved = self.resolve_editor_instructions(&prompt);
        let rules = resolved.raw_active_rules;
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
                || structure.as_ref().is_some_and(structure_mentions_clipboard);
            let Some(vars) = resolve_live_variables(
                &this,
                cx,
                wants_clipboard,
                var_root,
                var_workspace,
                live_vars_gen,
                |state| state.enhance_gen == generation,
            )
            .await
            else {
                return;
            };
            let rules = expand_all(&rules, &vars);
            let structure = structure.map(|s| expand_structure(&s, &vars));
            let expanded_refinement = refinement.map(|instr| expand(&instr, &vars));
            let job = RunJob {
                backend: backend.clone(),
                prompt: expand(&prompt, &vars),
                prior_result,
                refinement: expanded_refinement,
                continuation,
                context: block.clone(),
                target: settings.optimization_target,
                style,
                structure,
                agent: settings.agent.clone(),
                output_language: settings.output_language.clone(),
                custom_instructions,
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
                skill_directive,
                swarm_directive,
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
            let fidelity_job = this
                .update(cx, |state, cx| match outcome {
                    Ok(mut outcome) => {
                        let sent = outcome.sent_prompt.clone();
                        let fidelity_context = outcome.fidelity_context.take();
                        state.finish_enhance(
                            generation,
                            outcome,
                            block,
                            original_prompt,
                            quick,
                            cx,
                        );
                        state.pending_fidelity_check(generation, sent, fidelity_context)
                    }
                    Err(error) => {
                        if state.apply_join_error_for_gen(generation, error.to_string()) {
                            cx.emit(StateEvent::EnhanceFinished);
                            cx.notify();
                        }
                        None
                    }
                })
                .ok()
                .flatten();
            if let Some((sent, context, result_text)) = fidelity_job {
                run_background_fidelity_check(this, cx, generation, sent, context, result_text)
                    .await;
            }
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
        let active_turn = self.enhance_active_turn.take();
        self.cancel = None;
        self.stream = None;
        self.stream_continuation = None;
        match &outcome.result {
            Ok(out) => {
                if let Some(pid) = &out.profile_id {
                    self.conn.insert(pid.clone(), Conn::Ok(out.ms));
                }
                let enhanced = self.build_enhanced(out, block, outcome, original, quick, lang);
                if let Some(handle) = active_turn.as_ref() {
                    self.agent.complete_active_turn(handle, &out.text);
                } else {
                    self.agent.record_assistant_turn(&out.text);
                }
                self.result = Some(enhanced);
                self.phase = Phase::Done;
                self.mini_review_pending = true;
                Some(out.clone())
            }
            Err(error) => {
                match classify_enhance_failure(lang, error, &outcome.labels, None) {
                    ClassifiedFailure::Cancelled => {
                        if let Some(handle) = active_turn.as_ref() {
                            self.agent
                                .cancel_turn_in_session(&handle.session_id, handle.turn_id);
                        }
                        self.phase = Phase::Cancelled;
                    }
                    ClassifiedFailure::Failed {
                        message,
                        primary_class,
                        failed_profile_id,
                    } => {
                        if let Some(handle) = active_turn.as_ref() {
                            self.agent.fail_active_turn(handle);
                        }
                        self.phase = Phase::Failed {
                            message,
                            primary_class,
                            failed_profile_id,
                        };
                        self.mini_review_pending = true;
                    }
                }
                if let Some(entry) = self.undo.pop_back() {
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
        let masked_labels = self.active_context_masked_labels();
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

    pub(super) fn collect_redactions_summary(
        block: &ContextBlock,
        prompt_secrets: usize,
        base_redactions: &[RedactionGroup],
    ) -> (usize, Vec<String>, Vec<RedactionGroup>) {
        let mut redactions = base_redactions.to_vec();
        let mut masked_labels = Vec::new();
        for item in &block.items {
            if !item.masked_secrets.is_empty() {
                masked_labels.push(item.label.clone());
                redactions.push(RedactionGroup {
                    source: RedactionSource::Context(item.label.clone()),
                    entries: item.masked_secrets.clone(),
                });
            }
        }
        (
            block.secrets_masked + prompt_secrets,
            masked_labels,
            redactions,
        )
    }

    pub(super) fn history_style_for_quick(&self, quick: &QuickSel) -> String {
        match quick {
            QuickSel::Style(style) => style.as_str().to_string(),
            QuickSel::CustomStyle(id) => format!("custom:{id}"),
            QuickSel::Structure(id) => format!("structure:{id}"),
            QuickSel::Auto => self.settings.style.clone(),
        }
    }

    pub(super) fn save_history_entry(
        &mut self,
        out: &EnhanceOutput,
        sent_prompt: &str,
        cx: &mut Context<Self>,
    ) {
        let style = self.settings.style.clone();
        self.save_history_entry_with_style(out, sent_prompt, style, cx);
    }

    pub(super) fn save_history_entry_with_style(
        &mut self,
        out: &EnhanceOutput,
        sent_prompt: &str,
        style: String,
        cx: &mut Context<Self>,
    ) {
        if !self.prefs.save_history || out.bypassed || self.agent.private_mode {
            return;
        }
        if let Some(task) = self.flush_pending_history_clear_async(cx) {
            track_history_clear_flush(cx, task);
        }
        let entry = NewEntry {
            project: self.project_key(),
            model: out.model.clone().unwrap_or_default(),
            profile_id: out.profile_id.clone().unwrap_or_default(),
            style,
            original: sent_prompt.to_string(),
            enhanced: out.text.clone(),
            duration_ms: i64::try_from(out.ms).unwrap_or(i64::MAX),
        };
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let wait_clear = self.inflight_history_clear.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    if let Some(barrier) = wait_clear {
                        let _ = barrier.wait();
                    }
                    backend.storage.history().and_then(|h| h.add(&entry))
                })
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
                    state.compare_history_for = None;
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

    /// Limite padrão de entradas retidas na pilha de desfazer.
    pub const UNDO_MAX_ENTRIES: usize = 20;
    /// Orçamento padrão de memória aproximada (2 MiB) para a pilha de desfazer.
    pub const UNDO_MAX_BYTES: usize = 2 * 1024 * 1024;

    pub(crate) fn undo_bytes(&self) -> usize {
        self.undo.iter().fold(0usize, |acc, entry| {
            acc.saturating_add(entry.approx_bytes())
        })
    }

    /// Empilha uma entrada de desfazer removendo `redacted_files` do snapshot e
    /// descartando as entradas mais antigas quando os limites de quantidade ou bytes forem excedidos.
    pub(crate) fn push_undo(&mut self, mut entry: UndoEntry) {
        if let Some(result) = &mut entry.result {
            result.redacted_files.clear();
        }
        self.undo.push_back(entry);
        while self.undo.len() > Self::UNDO_MAX_ENTRIES {
            self.undo.pop_front();
        }
        let mut total_bytes = self.undo_bytes();
        while self.undo.len() > 1 && total_bytes > Self::UNDO_MAX_BYTES {
            if let Some(evicted) = self.undo.pop_front() {
                total_bytes = total_bytes.saturating_sub(evicted.approx_bytes());
            }
        }
    }

    pub(super) fn undo_state(&mut self) -> Option<String> {
        let entry = self.undo.pop_back()?;
        self.fresh_reader.clear();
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
            if result.text != text {
                result.text = text;
                self.fresh_reader.clear();
            }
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

    /// Substitui o resultado ativo por uma versão anterior empilhando o estado atual em `undo`.
    pub fn switch_result_version_undoable(&mut self, next: Enhanced, cx: &mut Context<Self>) {
        self.switch_result_version_state(next);
        cx.notify();
    }

    pub(crate) fn switch_result_version_state(&mut self, next: Enhanced) {
        self.fresh_reader.clear();
        if let Some(current) = self.result.replace(next) {
            self.push_undo(UndoEntry {
                text: current.original.clone(),
                result: Some(current),
            });
        }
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
        self.fresh_reader.clear();
        self.push_undo(UndoEntry {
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

    // ------------------------------------------------------------------------------------
    // Histórico
    // ------------------------------------------------------------------------------------

    pub const HISTORY_PAGE_SIZE: usize = 100;
}
