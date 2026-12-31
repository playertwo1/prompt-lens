use super::*;

impl PromptLens {
    pub fn composer_text(&self, cx: &App) -> String {
        self.inp.composer.read(cx).value().to_string()
    }

    /// Offset em bytes do cursor ativo no composer quando não há faixa selecionada (`None` quando
    /// o usuário está com texto selecionado).
    pub fn composer_caret_offset(&self, cx: &App) -> Option<usize> {
        let input = self.inp.composer.read(cx);
        input.selected_range().is_empty().then(|| input.cursor())
    }

    pub fn composer_lines(&self, cx: &App) -> usize {
        self.inp.composer.read(cx).value().split('\n').count()
    }

    pub(super) fn current_floating_height(&self, cx: &App) -> f32 {
        floating_height(self.st.read(cx), self.composer_lines(cx))
    }

    pub fn set_composer(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.inp
            .composer
            .update(cx, |input, cx| input.set_value(text.clone(), window, cx));
        self.st.update(cx, |s, cx| s.refresh_context(text, cx));
    }

    /// Texto capturado da seleção da janela anterior: substitui o composer e descarta o
    /// resultado de uma sessão restaurada, para que ele não esconda nem seja colado no lugar do
    /// texto novo.
    pub fn set_captured_selection(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_draft = false;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, _| {
            s.result = None;
            s.fresh_reader.clear();
            s.phase = Phase::Idle;
            s.mini_review_pending = false;
            s.clear_ephemeral_mentions();
            s.captured_selection = (!text.is_empty()).then(|| text.to_string());
        });
        self.set_composer(text, window, cx);
        if !self.mini_hovered {
            self.reconcile_mini_collapse(window, cx);
        }
    }

    /// Volta do cartão de resultado do Modo Flutuante para o composer preservando `result` e `undo`.
    pub fn return_to_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.comparing = false;
        self.st.update(cx, |s, _| {
            s.compare_base = CompareBase::Original;
        });
        if self.composer_text(cx).trim().is_empty()
            && let Some(original) = self
                .st
                .read(cx)
                .result
                .as_ref()
                .map(|r| r.original.clone())
                .filter(|text| !text.trim().is_empty())
        {
            self.set_composer(&original, window, cx);
        }
        self.st.update(cx, |s, cx| {
            if s.return_to_input_state() {
                cx.notify();
            }
        });
        self.focus_composer(window, cx);
        cx.notify();
    }

    fn enhance_direct(&mut self, text: String, _window: &mut Window, cx: &mut Context<Self>) {
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.clarify.questions.clear();
            s.enhance(text, cx);
        });
    }

    pub fn submit_clarify_answers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (original, questions, lang_code) = {
            let s = self.st.read(cx);
            let lang_code = match s.lang {
                crate::i18n::Lang::PtBr => "pt-BR",
                crate::i18n::Lang::En => "en",
            };
            (
                s.clarify.text.clone(),
                s.clarify.questions.clone(),
                lang_code,
            )
        };
        if questions.is_empty() {
            return;
        }
        let pairs: Vec<(promptlens_core::clarify::ClarifyQuestion, String)> = questions
            .into_iter()
            .enumerate()
            .map(|(i, q)| {
                let answer = self
                    .inp
                    .clarify_answers
                    .get(i)
                    .map(|inp| inp.read(cx).value().to_string())
                    .unwrap_or_default();
                (q, answer)
            })
            .collect();
        let final_text =
            promptlens_core::clarify::apply_clarify_answers(&original, &pairs, lang_code);
        for inp in &self.inp.clarify_answers {
            inp.update(cx, |i, cx| i.set_value("", window, cx));
        }
        self.set_composer(&final_text, window, cx);
        self.st.update(cx, |s, cx| {
            s.clarify.questions.clear();
            s.clarify.text.clear();
            s.clarify.dismissed_for = Some(final_text.clone());
            cx.notify();
        });
        self.enhance_direct(final_text, window, cx);
    }

    pub fn skip_clarify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let original = self.st.read(cx).clarify.text.clone();
        if original.trim().is_empty() {
            return;
        }
        for inp in &self.inp.clarify_answers {
            inp.update(cx, |i, cx| i.set_value("", window, cx));
        }
        self.st.update(cx, |s, cx| {
            s.clarify.questions.clear();
            s.clarify.text.clear();
            s.clarify.dismissed_for = Some(original.clone());
            s.clarify.clarify_dismissed = s.clarify.clarify_dismissed.saturating_add(1);
            cx.notify();
        });
        self.enhance_direct(original, window, cx);
    }

    pub fn dismiss_clarify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.st.read(cx).clarify.questions.is_empty() {
            return;
        }
        for inp in &self.inp.clarify_answers {
            inp.update(cx, |i, cx| i.set_value("", window, cx));
        }
        self.st.update(cx, |s, cx| {
            s.clarify.questions.clear();
            s.clarify.text.clear();
            cx.notify();
        });
        self.focus_composer(window, cx);
    }

    pub fn enhance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer_text(cx);
        let (unconfigured, is_mini, clarify_active_for_text) = {
            let s = self.st.read(cx);
            (
                s.loaded && s.primary_model_line(s.lang).is_none(),
                s.mode == Mode::Mini,
                !s.clarify.questions.is_empty() && s.clarify.text == text,
            )
        };
        if unconfigured {
            self.pop = None;
            self.st.update(cx, |s, cx| {
                s.mini_review_pending = false;
                let msg = s.l().t("ui.setup_required_notice").to_string();
                s.notify_user(msg, cx);
            });
            self.open_provider_setup(window, cx);
            return;
        }
        if is_mini {
            self.enhance_direct(text, window, cx);
            return;
        }
        if clarify_active_for_text {
            self.submit_clarify_answers(window, cx);
            return;
        }
        let questions = {
            let s = self.st.read(cx);
            if s.clarify.dismissed_for.as_deref() == Some(text.as_str())
                || !crate::state::ClarifyState::card_visible(s.mode, s.tab)
            {
                Vec::new()
            } else {
                let lang_code = match s.lang {
                    crate::i18n::Lang::PtBr => "pt-BR",
                    crate::i18n::Lang::En => "en",
                };
                promptlens_core::clarify::clarify_questions(&text, false, lang_code)
            }
        };
        if !questions.is_empty() {
            for inp in &self.inp.clarify_answers {
                inp.update(cx, |i, cx| i.set_value("", window, cx));
            }
            self.st.update(cx, |s, cx| {
                s.clarify.text = text;
                s.clarify.questions = questions;
                s.clarify.clarify_offered = s.clarify.clarify_offered.saturating_add(1);
                cx.notify();
            });
            if let Some(first) = self.inp.clarify_answers.first() {
                first.update(cx, |i, cx| i.focus(window, cx));
            }
            return;
        }
        self.enhance_direct(text, window, cx);
    }

    pub fn enhance_with_profile(&mut self, profile_id: String, cx: &mut Context<Self>) {
        let composer = self.composer_text(cx);
        let text = if !composer.trim().is_empty() {
            composer
        } else {
            self.st
                .read(cx)
                .visible_result()
                .map(|r| r.original.clone())
                .unwrap_or(composer)
        };
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.enhance_with_profile(text, profile_id, cx);
        });
    }

    pub fn copy_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.copy_text(message, cx);
    }

    pub fn dismiss_error(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| s.dismiss_error(cx));
        self.refocus(window, cx);
        self.reconcile_mini_collapse(window, cx);
    }

    pub fn regenerate(&mut self, cx: &mut Context<Self>) {
        let original = self
            .st
            .read(cx)
            .visible_result()
            .map(|r| r.original.clone());
        let text = original.unwrap_or_else(|| self.composer_text(cx));
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            // `enhance` empilha o resultado atual no desfazer: regenerar também pode ser desfeito.
            s.enhance(text, cx);
        });
    }

    /// Preenche o campo de refinamento sem enviar.
    pub(crate) fn set_followup(
        &mut self,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.followup_has_text = true;
        self.inp.followup.update(cx, |i, cx| {
            i.set_value(text, window, cx);
            i.focus(window, cx);
        });
        cx.notify();
    }

    pub fn refine(&mut self, cx: &mut Context<Self>) {
        let instruction = self.inp.followup.read(cx).value().to_string();
        if instruction.trim().is_empty() {
            return;
        }
        // Comita edições do rascunho antes de enviar o refinamento para o modelo partir do texto editado.
        self.commit_draft(cx);
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.refine(instruction, cx);
        });
    }

    /// Dispara manualmente o teste opcional do leitor novo (R13) apenas com o prompt final.
    pub fn run_fresh_reader(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        let Some(text) = self.st.read(cx).visible_result().map(|r| r.text.clone()) else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        self.st.update(cx, |s, cx| {
            s.run_fresh_reader(text, cx);
        });
    }

    pub fn cancel_fresh_reader(&mut self, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| {
            s.cancel_fresh_reader(cx);
        });
    }

    pub fn dismiss_fresh_reader(&mut self, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| {
            s.dismiss_fresh_reader(cx);
        });
    }

    /// Continua uma resposta truncada com o rascunho preservado na pilha de desfazer.
    pub fn continue_truncated(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.continue_truncated(cx);
        });
    }

    /// Preenche os campos rápidos de asserções do A/B a partir de um [`OutputAssertions`].
    pub fn fill_ab_assertion_inputs(
        &mut self,
        assertions: &promptlens_core::eval_structure::OutputAssertions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let contains = assertions.contains.join(", ");
        let forbidden =
            crate::views::rules::format_forbidden_regex_lines(&assertions.forbidden_regex);
        let max_chars = assertions
            .max_chars
            .map(|n| n.to_string())
            .unwrap_or_default();
        let max_latency = assertions
            .max_latency_ms
            .map(|n| n.to_string())
            .unwrap_or_default();
        self.ab_assert_forbidden_error = None;
        self.inp
            .ab_assert_contains
            .update(cx, |i, cx| i.set_value(contains, window, cx));
        self.inp
            .ab_assert_forbidden
            .update(cx, |i, cx| i.set_value(forbidden, window, cx));
        self.inp
            .ab_assert_max_chars
            .update(cx, |i, cx| i.set_value(max_chars, window, cx));
        self.inp
            .ab_assert_max_latency
            .update(cx, |i, cx| i.set_value(max_latency, window, cx));
    }

    /// Lê os campos rápidos de asserções do A/B, valida regexes proibidas e sincroniza com `AppState::ab_assertions`.
    pub fn sync_ab_assertions_from_inputs(&mut self, cx: &mut Context<Self>) -> bool {
        let contains_raw = self.inp.ab_assert_contains.read(cx).value().to_string();
        let forbidden_raw = self.inp.ab_assert_forbidden.read(cx).value().to_string();
        let max_chars_raw = self
            .inp
            .ab_assert_max_chars
            .read(cx)
            .value()
            .trim()
            .to_string();
        let max_latency_raw = self
            .inp
            .ab_assert_max_latency
            .read(cx)
            .value()
            .trim()
            .to_string();

        let contains: Vec<String> = contains_raw
            .split([',', '\n'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let forbidden_regex = crate::views::rules::parse_forbidden_regex_lines(&forbidden_raw);
        let l = self.st.read(cx).l();
        if let Err((pat, err)) =
            crate::views::rules::validate_forbidden_regex_list(&forbidden_regex)
        {
            self.ab_assert_forbidden_error = Some(l.f(
                "rules.eval_err_invalid_regex",
                &[("pattern", &pat), ("error", &err)],
            ));
            cx.notify();
            return false;
        }
        self.ab_assert_forbidden_error = None;
        let max_chars = max_chars_raw.parse::<usize>().ok().filter(|&n| n > 0);
        let max_latency_ms = max_latency_raw.parse::<u64>().ok().filter(|&n| n > 0);

        self.st.update(cx, |s, cx| {
            let mut next = s.ab_assertions.clone();
            next.contains = contains;
            next.forbidden_regex = forbidden_regex;
            next.max_chars = max_chars;
            next.max_latency_ms = max_latency_ms;
            s.ab_assertions = next.sanitize();
            cx.notify();
        });
        true
    }

    /// Inicia uma comparação A/B paralela a partir do texto atual do composer.
    pub fn start_ab_compare(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        if !self.sync_ab_assertions_from_inputs(cx) {
            return;
        }
        let text = self.composer_text(cx);
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.start_ab_compare(text, cx);
        });
        cx.notify();
    }

    /// Alterna o painel "Ver alterações" e dispara o carregamento assíncrono do histórico SQLite.
    pub fn toggle_comparing(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.comparing = !self.comparing;
        let opening = self.comparing;
        self.st.update(cx, |s, cx| {
            s.compare_base = CompareBase::Original;
            if opening && let Some(original) = s.result.as_ref().map(|r| r.original.clone()) {
                s.load_compare_history(original, cx);
            }
        });
        cx.notify();
    }

    /// Texto que será entregue: o rascunho em edição, o resultado visível ou, sem resultado, o composer.
    pub fn delivery_text(&self, cx: &App) -> String {
        let state = self.st.read(cx);
        let draft = self.inp.draft.read(cx).value();
        let composer = self.inp.composer.read(cx).value();
        let result = state.visible_result().map(|r| r.text.as_str());
        let editing_draft = is_draft_editing_active(
            self.editing_draft,
            state.mode,
            state.tab,
            state.has_visible_result(),
        );
        let text = resolve_delivery_source(editing_draft, &draft, result, &composer);
        state.expand_for_delivery(text, cx)
    }

    /// `true` quando há texto não vazio pronto para entrega (sem ler a área de transferência).
    pub fn has_delivery_text(&self, cx: &App) -> bool {
        let state = self.st.read(cx);
        let draft = self.inp.draft.read(cx).value();
        let composer = self.inp.composer.read(cx).value();
        let result = state.visible_result().map(|r| r.text.as_str());
        let editing_draft = is_draft_editing_active(
            self.editing_draft,
            state.mode,
            state.tab,
            state.has_visible_result(),
        );
        !resolve_delivery_source(editing_draft, &draft, result, &composer)
            .trim()
            .is_empty()
    }

    /// Mostra nos campos de texto das Configurações os valores salvos.
    pub fn fill_settings_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (terminal, editor, sync, template, paste_apps, blocked_apps, timeout) = {
            let s = self.st.read(cx);
            (
                s.prefs.external_terminal.clone(),
                s.prefs.editor.clone(),
                s.settings.sync_file_path.clone().unwrap_or_default(),
                s.prefs.cli_template.clone(),
                format_paste_override_apps(&s.prefs.paste_ctrl_shift_apps),
                format_paste_override_apps(&s.prefs.trigger_blocked_apps),
                s.settings.timeout_seconds.to_string(),
            )
        };
        for (input, value) in [
            (&self.inp.terminal, terminal),
            (&self.inp.editor, editor),
            (&self.inp.sync_path, sync),
            (&self.inp.cli_template, template),
            (&self.inp.paste_ctrl_shift_apps, paste_apps),
            (&self.inp.trigger_blocked_apps, blocked_apps),
            (&self.inp.timeout_secs, timeout),
        ] {
            input.update(cx, |i, cx| i.set_value(value, window, cx));
        }
        if crate::views::settings::clear_timeout_error(&mut self.timeout_error) {
            cx.notify();
        }
    }

    // ---------------------------------------------------------------------------------------
    // Trava de 2 cliques (D13): o 1º clique arma (destaque vermelho), o 2º executa

    pub fn sync_inline_triggers(&mut self, cx: &mut Context<Self>) {
        let prev = (
            self.inline_triggers.kind,
            self.inline_triggers.token.clone(),
            self.inline_triggers.range.clone(),
            self.inline_triggers.selected,
        );
        let (mode, mini_collapsed) = {
            let s = self.st.read(cx);
            (s.mode, s.mini_collapsed)
        };
        if !inline_triggers_allowed(
            mode,
            mini_collapsed,
            self.pop.is_some(),
            self.quick_form.is_some(),
        ) {
            self.clear_inline_triggers();
            if prev != (InlineTriggerKind::QuickPrompt, None, None, 0) {
                cx.notify();
            }
            return;
        }
        let Some(cursor) = self.composer_caret_offset(cx) else {
            self.inline_triggers.dismissed = None;
            self.clear_inline_triggers();
            if prev != (InlineTriggerKind::QuickPrompt, None, None, 0) {
                cx.notify();
            }
            return;
        };
        let text = self.composer_text(cx);
        if self.inline_triggers.is_dismissed(&text, cursor) {
            self.clear_inline_triggers();
            if prev != (InlineTriggerKind::QuickPrompt, None, None, 0) {
                cx.notify();
            }
            return;
        }
        self.inline_triggers.dismissed = None;
        let prev_mention_version = self.inline_triggers.cached_mention_index_version;
        let (matched, need_project_files, next_mention_cache) = {
            let s = self.st.read(cx);
            if let Some(lookup) = match_inline_triggers_at(
                &s.quick_lib.prompts,
                s.project_key().as_deref(),
                &text,
                cursor,
            ) {
                (
                    Some((
                        InlineTriggerKind::QuickPrompt,
                        lookup.token.to_string(),
                        lookup.range,
                        lookup.matches.len(),
                    )),
                    false,
                    None,
                )
            } else {
                let has_project = s.project.is_some();
                let should_load = has_project
                    && s.project_files_status == crate::state::ProjectFilesLoadStatus::Idle
                    && extract_mention_token(&text, cursor).is_some();
                let index_version = s.project_mention_index.version;
                let cache_hit = self.inline_triggers.cached_mention_index_version == index_version
                    && self
                        .inline_triggers
                        .cached_mention_key
                        .as_ref()
                        .is_some_and(|(d, c, hp)| d == &text && *c == cursor && *hp == has_project);
                let mention_lookup = if cache_hit {
                    self.inline_triggers.cached_mention.clone()
                } else {
                    match_mention_triggers_indexed(
                        &s.project_mention_index,
                        has_project,
                        &text,
                        cursor,
                    )
                };
                let matched = mention_lookup.as_ref().map(|lookup| {
                    (
                        InlineTriggerKind::Mention,
                        lookup.token.clone(),
                        lookup.range.clone(),
                        lookup.matches.len(),
                    )
                });
                (
                    matched,
                    should_load,
                    Some((mention_lookup, index_version, has_project)),
                )
            }
        };
        if need_project_files {
            self.st
                .update(cx, |s, cx| s.load_project_files_if_needed(cx));
        }
        match matched {
            Some((kind, token, range, count)) => {
                if self.inline_triggers.kind != kind
                    || self.inline_triggers.token.as_deref() != Some(token.as_str())
                    || self.inline_triggers.range.as_ref() != Some(&range)
                    || self.inline_triggers.selected >= count
                {
                    self.inline_triggers.selected = 0;
                    self.inline_trigger_scroll.set_offset(Point::default());
                    self.inline_trigger_scroll.scroll_to_item(0);
                }
                self.inline_triggers.kind = kind;
                self.inline_triggers.token = Some(token);
                self.inline_triggers.range = Some(range);
                if let Some((lookup, index_version, has_project)) = next_mention_cache {
                    self.inline_triggers.cached_mention = lookup;
                    self.inline_triggers.cached_mention_index_version = index_version;
                    self.inline_triggers.cached_mention_key = Some((text, cursor, has_project));
                } else {
                    self.inline_triggers.cached_mention = None;
                    self.inline_triggers.cached_mention_key = None;
                }
            }
            None => {
                self.clear_inline_triggers();
            }
        }
        if (
            self.inline_triggers.kind,
            self.inline_triggers.token.as_ref(),
            self.inline_triggers.range.as_ref(),
            self.inline_triggers.selected,
            self.inline_triggers.cached_mention_index_version,
        ) != (
            prev.0,
            prev.1.as_ref(),
            prev.2.as_ref(),
            prev.3,
            prev_mention_version,
        ) {
            cx.notify();
        }
    }

    pub fn inline_trigger_count(&self, cx: &App) -> usize {
        if self.inline_triggers.token.is_none() {
            return 0;
        }
        let s = self.st.read(cx);
        if !inline_triggers_allowed(
            s.mode,
            s.mini_collapsed,
            self.pop.is_some(),
            self.quick_form.is_some(),
        ) {
            return 0;
        }
        let Some(cursor) = self.composer_caret_offset(cx) else {
            return 0;
        };
        let text = self.composer_text(cx);
        if self.inline_triggers.is_dismissed(&text, cursor) {
            return 0;
        }
        if self.inline_triggers.kind == InlineTriggerKind::Mention {
            return self
                .inline_triggers
                .cached_mention
                .as_ref()
                .map_or(0, |lookup| lookup.matches.len());
        }
        match_inline_triggers_at(
            &s.quick_lib.prompts,
            s.project_key().as_deref(),
            &text,
            cursor,
        )
        .map_or(0, |lookup| lookup.matches.len())
    }

    pub fn has_active_inline_triggers(&self, cx: &App) -> bool {
        self.inline_trigger_count(cx) > 0
    }

    pub fn dismiss_inline_triggers(&mut self, cx: &mut Context<Self>) {
        if let Some(cursor) = self.composer_caret_offset(cx) {
            self.inline_triggers.dismiss(self.composer_text(cx), cursor);
        } else {
            self.clear_inline_triggers();
        }
        cx.notify();
    }

    pub fn clear_inline_triggers(&mut self) {
        self.inline_triggers.kind = InlineTriggerKind::QuickPrompt;
        self.inline_triggers.token = None;
        self.inline_triggers.range = None;
        self.inline_triggers.selected = 0;
        self.inline_triggers.cached_mention = None;
        self.inline_triggers.cached_mention_key = None;
        self.inline_trigger_scroll.set_offset(Point::default());
        self.inline_trigger_scroll.scroll_to_item(0);
    }

    pub fn select_inline_trigger_delta(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.inline_trigger_count(cx);
        if count == 0 {
            return;
        }
        let next = (self.inline_triggers.selected as isize + delta).rem_euclid(count as isize);
        self.inline_triggers.selected = next as usize;
        self.inline_trigger_scroll.scroll_to_item(next as usize);
        cx.notify();
    }

    pub fn confirm_inline_trigger(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (mode, mini_collapsed) = {
            let s = self.st.read(cx);
            (s.mode, s.mini_collapsed)
        };
        if !inline_triggers_allowed(
            mode,
            mini_collapsed,
            self.pop.is_some(),
            self.quick_form.is_some(),
        ) {
            self.clear_inline_triggers();
            cx.notify();
            return;
        }
        let Some(cursor) = self.composer_caret_offset(cx) else {
            self.clear_inline_triggers();
            cx.notify();
            return;
        };
        let text = self.composer_text(cx);
        let picked_quick = {
            let s = self.st.read(cx);
            match_inline_triggers_at(
                &s.quick_lib.prompts,
                s.project_key().as_deref(),
                &text,
                cursor,
            )
            .and_then(|lookup| {
                let chosen = lookup.matches.get(index)?;
                Some((chosen.prompt.id.clone(), lookup.range))
            })
        };
        if let Some((id, range)) = picked_quick {
            self.run_quick_inline_trigger(&id, range, window, cx);
            return;
        }

        let picked_mention = self
            .inline_triggers
            .cached_mention
            .as_ref()
            .and_then(|lookup| {
                let chosen = lookup.matches.get(index)?;
                Some((chosen.mention.clone(), lookup.range.clone()))
            });
        let Some((mention, range)) = picked_mention else {
            self.clear_inline_triggers();
            cx.notify();
            return;
        };

        if let promptlens_core::context::EphemeralMention::Url(ref url) = mention
            && (url == "https://" || url == "http://")
        {
            let replacement = format!("@{url}");
            let mut next_text = String::with_capacity(text.len() + replacement.len());
            next_text.push_str(&text[..range.start]);
            next_text.push_str(&replacement);
            next_text.push_str(&text[range.end..]);
            self.inp.composer.update(cx, |input, cx| {
                input.set_value(next_text, window, cx);
            });
            self.clear_inline_triggers();
            cx.notify();
            return;
        }

        let mut next_text = String::with_capacity(text.len());
        next_text.push_str(&text[..range.start]);
        next_text.push_str(&text[range.end..]);
        let next_for_state = next_text.clone();
        self.inp.composer.update(cx, |input, cx| {
            input.set_value(next_text, window, cx);
        });
        self.st.update(cx, |s, cx| {
            s.add_ephemeral_mention(mention, next_for_state, cx);
        });
        self.clear_inline_triggers();
        cx.notify();
    }

    pub fn dismiss_paste_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| {
            if s.clear_paste_recovery() {
                cx.notify();
            }
        });
        self.refocus(window, cx);
        self.reconcile_mini_collapse(window, cx);
    }
}

/// `true` quando o autocomplete inline de gatilhos pode operar (desabilitado enquanto o Modo Mini
/// estiver recolhido ou enquanto um popover/formulário dinâmico estiver aberto).
pub(super) fn inline_triggers_allowed(
    mode: Mode,
    mini_collapsed: bool,
    pop_open: bool,
    quick_form_open: bool,
) -> bool {
    !(mode == Mode::Mini && mini_collapsed) && !pop_open && !quick_form_open
}

/// Candidato de contexto exibido no popover inline de `@`-menções.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MentionCandidate {
    pub mention: promptlens_core::context::EphemeralMention,
    pub label: String,
    pub kind_key: &'static str,
}

/// Resultado da detecção de um token `@query` na posição atual do cursor no composer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MentionLookup {
    pub token: String,
    pub range: std::ops::Range<usize>,
    pub matches: Vec<MentionCandidate>,
}

fn extract_mention_token(text: &str, cursor: usize) -> Option<(&str, std::ops::Range<usize>)> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let before = &text[..cursor];
    let start = before.rfind(char::is_whitespace).map_or(0, |idx| {
        idx + before[idx..].chars().next().map_or(0, char::len_utf8)
    });
    let token = &text[start..cursor];
    if !token.starts_with('@') {
        return None;
    }
    Some((token, start..cursor))
}

/// Insere um candidato `(rank, path)` em um vetor já ordenado limitado a `limit` itens,
/// evitando alocações por item e ordenações `O(N log N)`.
fn insert_top_k<'a>(top: &mut Vec<(u8, &'a str)>, limit: usize, rank: u8, path: &'a str) {
    if limit == 0 {
        return;
    }
    let key = (rank, path);
    if top.len() == limit && top.last().is_some_and(|last| key >= *last) {
        return;
    }
    let pos = top.partition_point(|item| *item <= key);
    if pos < limit {
        top.insert(pos, key);
        if top.len() > limit {
            top.pop();
        }
    }
}

fn match_url_mention_candidate(raw_query: &str) -> Option<MentionCandidate> {
    let lower = raw_query.to_ascii_lowercase();
    let (candidate_url, template_scheme) = if let Some(rest) = lower.strip_prefix("url:") {
        let orig_rest = &raw_query[4..];
        if rest.is_empty() {
            (None, Some("https://"))
        } else if rest.starts_with("http://") || rest.starts_with("https://") {
            (Some(orig_rest), None)
        } else if rest == "http:" || rest == "http:/" {
            (None, Some("http://"))
        } else if rest == "https:" || rest == "https:/" {
            (None, Some("https://"))
        } else {
            return None;
        }
    } else if lower == "url" {
        (None, Some("https://"))
    } else if lower == "http://" {
        (None, Some("http://"))
    } else if lower == "https://" {
        (None, Some("https://"))
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        (Some(raw_query), None)
    } else {
        return None;
    };

    if let Some(raw_url) = candidate_url {
        let parsed = promptlens_core::context::validate_url(raw_url).ok()?;
        let normalized: String = parsed.into();
        return Some(MentionCandidate {
            mention: promptlens_core::context::EphemeralMention::Url(normalized.clone()),
            label: normalized,
            kind_key: "ui.mention_kind_url",
        });
    }

    let scheme = template_scheme?;
    Some(MentionCandidate {
        mention: promptlens_core::context::EphemeralMention::Url(scheme.to_owned()),
        label: format!("{scheme}..."),
        kind_key: "ui.mention_kind_url",
    })
}

/// Detecta um token `@query` no cursor usando um `ProjectMentionIndex` pré-normalizado e
/// seleção top-K limitada (sem reconstruir `BTreeSet`, sem `to_ascii_lowercase` por item e sem
/// ordenação completa `O(N log N)`). Menções `@http://`, `@https://` e `@url` funcionam também
/// no modo sem projeto.
pub(crate) fn match_mention_triggers_indexed(
    index: &crate::state::ProjectMentionIndex,
    has_project: bool,
    text: &str,
    cursor: usize,
) -> Option<MentionLookup> {
    const MAX_MENTION_RESULTS: usize = 12;

    let (token, range) = extract_mention_token(text, cursor)?;
    let raw_query = &token[1..];
    let query = raw_query.to_ascii_lowercase();

    let mut matches = Vec::with_capacity(MAX_MENTION_RESULTS);
    if let Some(url_candidate) = match_url_mention_candidate(raw_query) {
        matches.push(url_candidate);
    }

    if !has_project {
        if matches.is_empty() {
            return None;
        }
        return Some(MentionLookup {
            token: token.to_owned(),
            range,
            matches,
        });
    }

    if query.is_empty() || "git-diff".contains(&query) || "diff".contains(&query) {
        matches.push(MentionCandidate {
            mention: promptlens_core::context::EphemeralMention::GitDiff,
            label: "git-diff".to_owned(),
            kind_key: "ui.mention_kind_git",
        });
    }

    let folder_quota = if query.ends_with('/') { 6 } else { 3 };
    let folder_limit = folder_quota.min(MAX_MENTION_RESULTS.saturating_sub(matches.len()));
    let mut top_folders: Vec<(u8, &str)> = Vec::with_capacity(folder_limit + 1);
    for folder in &index.folders {
        let rank = if query.is_empty() {
            1
        } else if folder.lower.starts_with(&query) {
            0
        } else if folder.lower.contains(&query) {
            2
        } else {
            continue;
        };
        insert_top_k(&mut top_folders, folder_limit, rank, &folder.path);
    }

    for (_, dir) in top_folders {
        if matches.len() >= MAX_MENTION_RESULTS {
            break;
        }
        let label = format!("{dir}/");
        matches.push(MentionCandidate {
            mention: promptlens_core::context::EphemeralMention::Folder(dir.to_owned()),
            label,
            kind_key: "ui.mention_kind_folder",
        });
    }

    let file_limit = MAX_MENTION_RESULTS.saturating_sub(matches.len());
    let mut top_files: Vec<(u8, &str)> = Vec::with_capacity(file_limit + 1);
    for file in &index.files {
        let name = &file.lower[file.basename_offset..];
        let rank = if query.is_empty() {
            2
        } else if name.starts_with(&query) || file.lower.starts_with(&query) {
            0
        } else if name.contains(&query) {
            1
        } else if file.lower.contains(&query) {
            2
        } else {
            continue;
        };
        insert_top_k(&mut top_files, file_limit, rank, &file.path);
    }

    for (_, file) in top_files {
        if matches.len() >= MAX_MENTION_RESULTS {
            break;
        }
        matches.push(MentionCandidate {
            mention: promptlens_core::context::EphemeralMention::File(file.to_owned()),
            label: file.to_owned(),
            kind_key: "ui.mention_kind_file",
        });
    }

    if matches.is_empty() {
        return None;
    }

    Some(MentionLookup {
        token: token.to_owned(),
        range,
        matches,
    })
}

/// Detecta um token `@query` no cursor e devolve provedores de contexto (`@url`, `@git-diff`,
/// pastas e arquivos do workspace). Menções URL funcionam também sem projeto selecionado.
#[cfg(test)]
pub(crate) fn match_mention_triggers_at(
    files: &[String],
    has_project: bool,
    text: &str,
    cursor: usize,
) -> Option<MentionLookup> {
    let index = crate::state::ProjectMentionIndex::from_files(files, 0);
    match_mention_triggers_indexed(&index, has_project, text, cursor)
}
