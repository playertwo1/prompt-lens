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
            s.phase = Phase::Idle;
            s.mini_review_pending = false;
            s.ephemeral_mentions.clear();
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

    pub fn enhance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer_text(cx);
        let unconfigured = {
            let s = self.st.read(cx);
            s.loaded && s.primary_model_line(s.lang).is_none()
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
        self.editing_draft = false;
        self.pop = None;
        self.comparing = false;
        self.draft_delivered = false;
        self.st.update(cx, |s, cx| {
            s.mini_review_pending = false;
            s.enhance(text, cx);
        });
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
        let forbidden = assertions.forbidden_regex.join(", ");
        let max_chars = assertions
            .max_chars
            .map(|n| n.to_string())
            .unwrap_or_default();
        let max_latency = assertions
            .max_latency_ms
            .map(|n| n.to_string())
            .unwrap_or_default();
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

    /// Lê os campos rápidos de asserções do A/B e sincroniza com `AppState::ab_assertions`.
    pub fn sync_ab_assertions_from_inputs(&mut self, cx: &mut Context<Self>) {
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
        let forbidden_regex: Vec<String> = forbidden_raw
            .split([',', '\n'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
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
    }

    /// Inicia uma comparação A/B paralela a partir do texto atual do composer.
    pub fn start_ab_compare(&mut self, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.sync_ab_assertions_from_inputs(cx);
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
        let (terminal, editor, sync, template, paste_apps, timeout) = {
            let s = self.st.read(cx);
            (
                s.prefs.external_terminal.clone(),
                s.prefs.editor.clone(),
                s.settings.sync_file_path.clone().unwrap_or_default(),
                s.prefs.cli_template.clone(),
                format_paste_override_apps(&s.prefs.paste_ctrl_shift_apps),
                s.settings.timeout_seconds.to_string(),
            )
        };
        for (input, value) in [
            (&self.inp.terminal, terminal),
            (&self.inp.editor, editor),
            (&self.inp.sync_path, sync),
            (&self.inp.cli_template, template),
            (&self.inp.paste_ctrl_shift_apps, paste_apps),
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
        let (matched, need_project_files) = {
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
                )
            } else {
                let has_project = s.project.is_some();
                let should_load = has_project
                    && s.project_files.is_empty()
                    && extract_mention_token(&text, cursor).is_some();
                let mention =
                    match_mention_triggers_at(&s.project_files, has_project, &text, cursor).map(
                        |lookup| {
                            (
                                InlineTriggerKind::Mention,
                                lookup.token,
                                lookup.range,
                                lookup.matches.len(),
                            )
                        },
                    );
                (mention, should_load)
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
        ) != (prev.0, prev.1.as_ref(), prev.2.as_ref(), prev.3)
        {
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
        if let Some(lookup) = match_inline_triggers_at(
            &s.quick_lib.prompts,
            s.project_key().as_deref(),
            &text,
            cursor,
        ) {
            return lookup.matches.len();
        }
        match_mention_triggers_at(&s.project_files, s.project.is_some(), &text, cursor)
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

        let picked_mention = {
            let s = self.st.read(cx);
            match_mention_triggers_at(&s.project_files, s.project.is_some(), &text, cursor)
                .and_then(|lookup| {
                    let chosen = lookup.matches.get(index)?;
                    Some((chosen.mention.clone(), lookup.range))
                })
        };
        let Some((mention, range)) = picked_mention else {
            self.clear_inline_triggers();
            cx.notify();
            return;
        };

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

/// Detecta um token `@query` no cursor e devolve provedores de contexto (`@git-diff`, pastas e
/// arquivos do workspace). Retorna `None` quando não há projeto selecionado.
pub(crate) fn match_mention_triggers_at(
    files: &[String],
    has_project: bool,
    text: &str,
    cursor: usize,
) -> Option<MentionLookup> {
    const MAX_MENTION_RESULTS: usize = 12;

    if !has_project {
        return None;
    }
    let (token, range) = extract_mention_token(text, cursor)?;
    let query = token[1..].to_ascii_lowercase();

    let mut matches = Vec::new();
    if query.is_empty() || "git-diff".contains(&query) || "diff".contains(&query) {
        matches.push(MentionCandidate {
            mention: promptlens_core::context::EphemeralMention::GitDiff,
            label: "git-diff".to_owned(),
            kind_key: "ui.mention_kind_git",
        });
    }

    // Deriva prefixos de diretórios únicos a partir dos arquivos do projeto.
    let mut folders = std::collections::BTreeSet::new();
    for file in files {
        let mut rest = file.as_str();
        while let Some((dir, _)) = rest.rsplit_once('/') {
            if !dir.is_empty() {
                folders.insert(dir.to_owned());
            }
            rest = dir;
        }
    }

    let mut scored_folders: Vec<(u8, String)> = folders
        .into_iter()
        .filter_map(|dir| {
            let lower = dir.to_ascii_lowercase();
            let rank = if query.is_empty() {
                1
            } else if lower.starts_with(&query) {
                0
            } else if lower.contains(&query) {
                2
            } else {
                return None;
            };
            Some((rank, dir))
        })
        .collect();
    scored_folders.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut scored_files: Vec<(u8, &String)> = files
        .iter()
        .filter_map(|file| {
            let lower = file.to_ascii_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            let rank = if query.is_empty() {
                2
            } else if name.starts_with(&query) || lower.starts_with(&query) {
                0
            } else if name.contains(&query) {
                1
            } else if lower.contains(&query) {
                2
            } else {
                return None;
            };
            Some((rank, file))
        })
        .collect();
    scored_files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));

    let folder_quota = if query.ends_with('/') { 6 } else { 3 };
    for (_, dir) in scored_folders.into_iter().take(folder_quota) {
        if matches.len() >= MAX_MENTION_RESULTS {
            break;
        }
        let label = format!("{dir}/");
        matches.push(MentionCandidate {
            mention: promptlens_core::context::EphemeralMention::Folder(dir),
            label,
            kind_key: "ui.mention_kind_folder",
        });
    }

    for (_, file) in scored_files {
        if matches.len() >= MAX_MENTION_RESULTS {
            break;
        }
        matches.push(MentionCandidate {
            mention: promptlens_core::context::EphemeralMention::File(file.clone()),
            label: file.clone(),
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
