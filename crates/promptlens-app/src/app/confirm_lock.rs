use super::*;

fn clear_matching_inline_edit<T>(
    edit: &mut Option<T>,
    deleted_id: &str,
    id_of: impl FnOnce(&T) -> Option<&str>,
) -> bool {
    if edit.as_ref().and_then(id_of) == Some(deleted_id) {
        *edit = None;
        true
    } else {
        false
    }
}

pub(super) fn invalidate_rule_edit(edit: &mut Option<RuleEdit>, deleted_id: &str) -> bool {
    clear_matching_inline_edit(edit, deleted_id, |e| e.id.as_deref())
}

pub(super) fn invalidate_struct_edit(edit: &mut Option<StructEdit>, deleted_id: &str) -> bool {
    clear_matching_inline_edit(edit, deleted_id, |e| e.id.as_deref())
}

pub(super) fn invalidate_eval_case_edit(edit: &mut Option<EvalCaseEdit>, deleted_id: &str) -> bool {
    clear_matching_inline_edit(edit, deleted_id, |e| e.id.as_deref())
}

pub(super) fn invalidate_quick_edit(edit: &mut Option<QuickEdit>, deleted_id: &str) -> bool {
    clear_matching_inline_edit(edit, deleted_id, |e| e.id.as_deref())
}

pub(super) fn invalidate_folder_edit(
    folder_edit: &mut Option<FolderEdit>,
    quick_edit: &mut Option<QuickEdit>,
    deleted_id: &str,
) -> bool {
    let cleared_folder = clear_matching_inline_edit(folder_edit, deleted_id, |e| e.id.as_deref());
    let mut cleared_quick_folder = false;
    if let Some(edit) = quick_edit.as_mut() {
        if edit.folder_id.as_deref() == Some(deleted_id) {
            edit.folder_id = None;
            cleared_quick_folder = true;
        }
        if edit.initial.folder_id.as_deref() == Some(deleted_id) {
            edit.initial.folder_id = None;
            cleared_quick_folder = true;
        }
    }
    cleared_folder || cleared_quick_folder
}

pub(super) fn invalidate_custom_style_edit(
    edit: &mut Option<CustomStyleEdit>,
    deleted_id: &str,
) -> bool {
    clear_matching_inline_edit(edit, deleted_id, |e| e.id.as_deref())
}

impl PromptLens {
    pub fn delete_custom_style_confirmed(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.confirm_click(&format!("custom-style-del:{id}"), cx) {
            return false;
        }
        invalidate_custom_style_edit(&mut self.custom_style_edit, id);
        self.st.update(cx, |s, cx| s.delete_custom_style(id, cx));
        true
    }

    pub fn delete_rule_confirmed(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.confirm_click(&format!("rule-del:{id}"), cx) {
            return false;
        }
        invalidate_rule_edit(&mut self.rule_edit, id);
        self.st.update(cx, |s, cx| s.delete_rule(id, cx));
        true
    }

    pub fn delete_structure_confirmed(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.confirm_click(&format!("st-del:{id}"), cx) {
            return false;
        }
        invalidate_struct_edit(&mut self.struct_edit, id);
        self.st.update(cx, |s, cx| s.delete_structure(id, cx));
        true
    }

    pub fn delete_eval_case_confirmed(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.confirm_click(&format!("eval-case-del:{id}"), cx) {
            return false;
        }
        invalidate_eval_case_edit(&mut self.eval_case_edit, id);
        self.st.update(cx, |s, cx| s.delete_eval_case(id, cx));
        true
    }

    pub fn delete_quick_prompt_confirmed(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.confirm_click(&format!("quick-del:{id}"), cx) {
            return false;
        }
        invalidate_quick_edit(&mut self.quick_edit, id);
        self.st.update(cx, |s, cx| s.delete_quick_prompt(id, cx));
        true
    }

    pub fn delete_quick_folder_confirmed(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if !self.confirm_click(&format!("qf-del:{id}"), cx) {
            return false;
        }
        let result = self.st.update(cx, |s, cx| s.delete_quick_folder(id, cx));
        if let Err(conflicts) = result {
            let triggers = conflicts.join(", ");
            let msg = crate::i18n::trx(
                self.st.read(cx).lang,
                "ui.err_folder_delete_trigger_conflict",
                &[("triggers", &triggers)],
            );
            self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            return false;
        }
        invalidate_folder_edit(&mut self.folder_edit, &mut self.quick_edit, id);
        true
    }

    pub fn remove_mcp_server_confirmed(&mut self, server_id: &str, cx: &mut Context<Self>) -> bool {
        if !self.confirm_click(&format!("mcp-del:{server_id}"), cx) {
            return false;
        }
        self.st
            .update(cx, |s, cx| s.remove_mcp_server(server_id, cx));
        true
    }

    pub fn connect_local_mcp_server_confirmed(
        &mut self,
        server_id: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.confirm_click(&format!("mcp-connect:{server_id}"), cx) {
            return false;
        }
        self.st
            .update(cx, |s, cx| s.connect_mcp_server(server_id, cx));
        true
    }

    pub(super) fn visible_inline_edit(&self, cx: &App) -> Option<VisibleInlineEdit> {
        let s = self.st.read(cx);
        visible_inline_edit(
            s.mode,
            s.tab,
            s.rules_tab,
            InlineEditPresence {
                rule: self.rule_edit.is_some(),
                structure: self.struct_edit.is_some(),
                eval_case: self.eval_case_edit.is_some(),
                quick: self.quick_edit.is_some(),
                folder: self.folder_edit.is_some(),
                custom_style: self.custom_style_edit.is_some(),
            },
        )
    }

    /// Aplica ou limpa o orçamento personalizado de tokens e sincroniza o campo numérico.
    pub fn set_custom_token_budget(
        &mut self,
        budget: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let normalized = crate::state::normalize_custom_token_budget(budget);
        let value_text = normalized.map(|v| v.to_string()).unwrap_or_default();
        self.inp
            .custom_token_budget
            .update(cx, |i, cx| i.set_value(value_text, window, cx));
        let prompt = self.composer_text(cx);
        self.st.update(cx, |s, cx| {
            s.set_custom_token_budget(normalized, prompt, cx)
        });
        cx.notify();
    }

    /// Lê e aplica o valor digitado no campo de orçamento personalizado de tokens.
    pub fn apply_custom_token_budget_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.inp.custom_token_budget.read(cx).value().to_string();
        let parsed = crate::state::parse_custom_token_budget_input(&raw);
        self.set_custom_token_budget(parsed, window, cx);
    }

    /// Valida e salva o valor digitado no campo de timeout das Configurações.
    pub fn apply_timeout_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.inp.timeout_secs.read(cx).value().to_string();
        match crate::views::settings::apply_timeout_value(&raw, &mut self.timeout_error) {
            Ok(secs) => {
                self.inp
                    .timeout_secs
                    .update(cx, |i, cx| i.set_value(secs.to_string(), window, cx));
                self.st.update(cx, |s, cx| {
                    s.set_timeout_seconds(secs, cx);
                    let msg = s.l().f("ui.timeout_saved", &[("secs", &secs.to_string())]);
                    s.notify_user(msg, cx);
                });
                cx.notify();
            }
            Err(key) => {
                let msg = self.st.read(cx).l().t(key).to_string();
                self.st.update(cx, |s, cx| s.notify_user(msg, cx));
                cx.notify();
            }
        }
    }

    /// `true` no 2º clique (executa); no 1º só arma e some sozinho depois de 4 s.
    pub fn confirm_click(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        if self.armed.as_deref() == Some(id) {
            self.armed = None;
            cx.notify();
            return true;
        }
        self.armed = Some(id.to_string());
        let armed = id.to_string();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = this.update(cx, |this, cx| {
                if this.armed.as_deref() == Some(armed.as_str()) {
                    this.armed = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
        false
    }

    pub(crate) fn confirm_discard_if_dirty(
        &mut self,
        dirty: bool,
        confirm_id: &str,
        i18n_key: &'static str,
        cx: &mut Context<Self>,
    ) -> bool {
        if dirty && !self.confirm_click(confirm_id, cx) {
            let msg = self.st.read(cx).l().t(i18n_key).to_string();
            self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            return false;
        }
        true
    }

    pub(crate) fn cancel_inline_edit(
        &mut self,
        dirty: bool,
        confirm_id: &str,
        clear: impl FnOnce(&mut Self),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.confirm_discard_if_dirty(dirty, confirm_id, "ui.confirm_discard_edit", cx) {
            return;
        }
        clear(self);
        self.refocus(window, cx);
        cx.notify();
    }

    pub fn is_armed(&self, id: &str) -> bool {
        self.armed.as_deref() == Some(id)
    }

    pub(crate) fn is_draft_dirty(&self, cx: &App) -> bool {
        if !self.editing_draft {
            return false;
        }
        let s = self.st.read(cx);
        let Some(result) = s.visible_result() else {
            return false;
        };
        let draft = self.inp.draft.read(cx).value();
        has_unsaved_draft_edits(true, &draft, Some(result.text.as_str()))
    }

    pub fn is_provider_draft_dirty(&self, cx: &App) -> bool {
        let s = self.st.read(cx);
        let Some(draft) = s.draft.as_ref() else {
            return false;
        };
        let label = self.inp.prov_label.read(cx).value();
        let model = self.inp.prov_model.read(cx).value();
        let base_url = self.inp.prov_url.read(cx).value();
        let api_key = self.inp.prov_key.read(cx).value();
        let command = self.inp.prov_cmd.read(cx).value();
        let custom_args = self.inp.prov_args.read(cx).value();
        let max_tokens = self.inp.prov_max_tokens.read(cx).value();
        draft.is_dirty(
            &label,
            &model,
            &base_url,
            &api_key,
            &command,
            &custom_args,
            &max_tokens,
        )
    }

    pub fn is_rule_edit_dirty(&self, cx: &App) -> bool {
        self.rule_edit
            .as_ref()
            .is_some_and(|edit| edit.is_dirty(&self.inp.rule_body.read(cx).value()))
    }

    pub fn is_struct_edit_dirty(&self, cx: &App) -> bool {
        self.struct_edit.as_ref().is_some_and(|edit| {
            edit.is_dirty(
                &self.inp.struct_label.read(cx).value(),
                &self.inp.struct_sections.read(cx).value(),
            )
        })
    }

    pub fn is_quick_edit_dirty(&self, cx: &App) -> bool {
        self.quick_edit.as_ref().is_some_and(|edit| {
            edit.is_dirty(
                &self.inp.quick_title.read(cx).value(),
                &self.inp.quick_trigger.read(cx).value(),
                &self.inp.quick_text.read(cx).value(),
                &self.inp.quick_include_apps.read(cx).value(),
                &self.inp.quick_exclude_apps.read(cx).value(),
            )
        })
    }

    pub fn is_folder_edit_dirty(&self, cx: &App) -> bool {
        self.folder_edit.as_ref().is_some_and(|edit| {
            edit.is_dirty(
                &self.inp.quick_folder.read(cx).value(),
                &self.inp.quick_folder_include_apps.read(cx).value(),
                &self.inp.quick_folder_exclude_apps.read(cx).value(),
            )
        })
    }

    pub fn is_eval_case_edit_dirty(&self, cx: &App) -> bool {
        self.eval_case_edit.as_ref().is_some_and(|edit| {
            edit.is_dirty(
                &self.inp.eval_case_request.read(cx).value(),
                &self.inp.eval_case_must_keep.read(cx).value(),
                &self.inp.eval_case_forbidden.read(cx).value(),
                &self.inp.eval_case_lead_cmd.read(cx).value(),
                &self.inp.eval_case_language.read(cx).value(),
                &self.inp.eval_case_max_chars.read(cx).value(),
                &self.inp.eval_case_out_contains.read(cx).value(),
                &self.inp.eval_case_out_forbidden.read(cx).value(),
                &self.inp.eval_case_out_sections.read(cx).value(),
                &self.inp.eval_case_out_max_chars.read(cx).value(),
                &self.inp.eval_case_out_max_latency.read(cx).value(),
            )
        })
    }

    pub fn is_custom_style_edit_dirty(&self, cx: &App) -> bool {
        self.custom_style_edit.as_ref().is_some_and(|edit| {
            edit.is_dirty(
                &self.inp.custom_style_name.read(cx).value(),
                &self.inp.custom_style_instructions.read(cx).value(),
            )
        })
    }

    pub(super) fn is_inline_edit_dirty(&self, edit: VisibleInlineEdit, cx: &App) -> bool {
        match edit {
            VisibleInlineEdit::Rule => self.is_rule_edit_dirty(cx),
            VisibleInlineEdit::Struct => self.is_struct_edit_dirty(cx),
            VisibleInlineEdit::EvalCase => self.is_eval_case_edit_dirty(cx),
            VisibleInlineEdit::Quick => self.is_quick_edit_dirty(cx),
            VisibleInlineEdit::Folder => self.is_folder_edit_dirty(cx),
            VisibleInlineEdit::CustomStyle => self.is_custom_style_edit_dirty(cx),
        }
    }

    pub(super) fn clear_inline_edit(&mut self, edit: VisibleInlineEdit) {
        match edit {
            VisibleInlineEdit::Rule => self.rule_edit = None,
            VisibleInlineEdit::Struct => self.struct_edit = None,
            VisibleInlineEdit::EvalCase => self.eval_case_edit = None,
            VisibleInlineEdit::Quick => self.quick_edit = None,
            VisibleInlineEdit::Folder => self.folder_edit = None,
            VisibleInlineEdit::CustomStyle => self.custom_style_edit = None,
        }
    }

    pub fn active_dirty_inline_confirm_id(&self, cx: &App) -> Option<&'static str> {
        let visible_edit = self.visible_inline_edit(cx);
        let is_dirty = visible_edit.is_some_and(|edit| self.is_inline_edit_dirty(edit, cx));
        dirty_inline_confirm_id(visible_edit, is_dirty)
    }

    pub fn undo_result(&mut self, cx: &mut Context<Self>) {
        if self.st.read(cx).undo.is_empty() {
            return;
        }
        if !self.confirm_discard_if_dirty(
            self.is_draft_dirty(cx),
            "undo-discard-draft",
            "ui.confirm_undo_discard_draft",
            cx,
        ) {
            return;
        }
        self.editing_draft = false;
        self.comparing = false;
        self.st.update(cx, |s, cx| s.undo(cx));
        cx.notify();
    }

    pub fn start_editing_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .st
            .read(cx)
            .result
            .as_ref()
            .map(|r| r.text.clone())
            .unwrap_or_default();
        self.inp.draft.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
        });
        self.comparing = false;
        self.editing_draft = true;
        cx.notify();
    }

    pub fn commit_draft(&mut self, cx: &mut Context<Self>) {
        if !self.editing_draft {
            return;
        }
        let text = self.inp.draft.read(cx).value().to_string();
        self.st.update(cx, |s, cx| s.set_result_text(text, cx));
        self.editing_draft = false;
        cx.notify();
    }

    pub fn finish_editing_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        self.refocus(window, cx);
    }

    pub fn copy_text(&mut self, text: String, cx: &mut Context<Self>) {
        if text.trim().is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let msg = self.st.read(cx).l().t("ui.copied").to_string();
        self.st.update(cx, |s, cx| s.notify_user(msg, cx));
    }

    pub fn copy_packed_context(&mut self, cx: &mut Context<Self>) {
        let (xml, format, items, tokens, secrets) = {
            let s = self.st.read(cx);
            let xml = self.packed_context_xml(s);
            let format = s.context_export_format;
            let items = s.active_context_count();
            let tokens = promptlens_core::tokens::count_tokens(&xml, s.token_encoding());
            let secrets = s.active_context_secrets();
            (xml, format, items, tokens, secrets)
        };
        if xml.trim().is_empty() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(xml));
        let msg = {
            let s = self.st.read(cx);
            crate::views::shared::format_packed_context_copied_toast_for(
                s.l(),
                format,
                items,
                tokens,
                secrets,
            )
        };
        self.st.update(cx, |s, cx| s.notify_user(msg, cx));
    }

    pub fn copy_delivery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, _| s.mini_review_pending = false);
        self.commit_draft(cx);
        let text = self.delivery_text(cx);
        let has_text = !text.trim().is_empty();
        if has_text {
            self.draft_delivered = true;
            persist_session_draft_in_background(self.storage_dir(cx), None, cx);
        }
        self.copy_text(text, cx);
        if has_text {
            self.st.update(cx, |s, cx| {
                if s.clear_paste_recovery() {
                    cx.notify();
                }
            });
        }
        self.reconcile_mini_collapse(window, cx);
    }

    pub fn paste_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, _| s.mini_review_pending = false);
        self.commit_draft(cx);
        let text = self.delivery_text(cx);
        self.paste_text(text, window, cx);
        self.reconcile_mini_collapse(window, cx);
    }

    pub(super) fn report_paste_error(
        &mut self,
        error: &PasteError,
        text: String,
        cx: &mut Context<Self>,
    ) {
        eprintln!("PromptLens: paste failed: {error}");
        let msg = crate::i18n::format_paste_error(self.st.read(cx).lang, error);
        // O texto continua no composer/resultado; só avisamos e deixamos copiar.
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.st.update(cx, |s, cx| s.notify_user(msg, cx));
    }

    pub fn paste_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_text_with_cursor_rewind(text, 0, window, cx);
    }

    pub fn paste_text_with_cursor_rewind(
        &mut self,
        text: String,
        cursor_rewind: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.trim().is_empty() || !begin_paste_in_flight(&mut self.paste_in_flight) {
            return;
        }
        self.commit_draft(cx);
        let (policy, custom_apps, preserve_clipboard, lang) = {
            let s = self.st.read(cx);
            (
                PastePolicy::from_pref(&s.prefs.paste_shortcut),
                s.prefs.paste_ctrl_shift_apps.clone(),
                s.prefs.preserve_clipboard,
                s.lang,
            )
        };
        let previous = self.previous;
        let owner = previous.validate_target().and_then(|()| {
            let handle =
                window
                    .window_handle()
                    .map_err(|e| PasteError::WindowHandleUnavailable {
                        detail: Some(e.to_string()),
                    })?;
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return Err(PasteError::WindowHandleUnavailable { detail: None });
            };
            Ok(handle.hwnd.get())
        });
        let owner = match owner {
            Ok(owner) => owner,
            Err(error) => {
                self.paste_in_flight = false;
                self.report_paste_error(&error, text, cx);
                return;
            }
        };
        let paste_payload = text.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mode = resolve_paste_mode_with(policy, &custom_apps, || {
                        previous.target_executable_name()
                    });
                    prepare_paste_clipboard(previous, owner, &paste_payload, preserve_clipboard)
                        .map(|(elevated, backup)| (elevated, backup, mode))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.paste_in_flight = false;
                match result {
                    // Janela elevada (UIPI): o Windows descartaria o Ctrl+V. O texto fica no clipboard
                    // e a janela do PromptLens continua aberta com o aviso, sem fingir que colou.
                    Ok((true, _, _)) => {
                        let msg = L(this.st.read(cx).lang).t("ui.paste_elevated").to_string();
                        this.st.update(cx, |s, cx| s.notify_user(msg, cx));
                    }
                    Ok((false, backup, mode)) => {
                        let (window_mode, guards) = this.st.update(cx, |s, _| {
                            s.paste_recovery = None;
                            s.paste_manual_retry_only = false;
                            let guards = s
                                .result
                                .as_ref()
                                .map(|r| r.redacted_files.clone())
                                .unwrap_or_default();
                            (s.mode, guards)
                        });
                        this.flush_pending_history_clear(cx);
                        this.save_session(cx);
                        retain_delivered_redacted_files(guards);
                        this.sync_process_cache(cx);
                        close_window(
                            window,
                            cx,
                            previous,
                            PasteKind::Paste {
                                mode,
                                window_mode,
                                lang,
                                backup,
                                cursor_rewind,
                            },
                        );
                    }
                    Err(error) => {
                        this.report_paste_error(&error, text, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// `Disparar CLI`: copia o prompt (reserva) e abre o terminal externo na pasta do projeto com
    /// o agente escolhido. Nunca pressiona Enter por você.
    pub fn launch_cli(&mut self, kind: Option<CliKind>, cx: &mut Context<Self>) {
        self.commit_draft(cx);
        let text = self.delivery_text(cx);
        if !text.trim().is_empty() {
            self.draft_delivered = true;
            persist_session_draft_in_background(self.storage_dir(cx), None, cx);
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        let (dir, lang, terminal, template) = {
            let s = self.st.read(cx);
            (
                s.project_path(),
                s.lang,
                s.prefs.external_terminal.clone(),
                s.prefs.cli_template.clone(),
            )
        };
        let target = kind
            .and_then(|k| {
                k.binary().map(|binary| LaunchTarget::Binary {
                    binary: binary.to_string(),
                    prompt_flag: k.interactive_prompt_flag().map(str::to_string),
                })
            })
            .or_else(|| {
                (!template.trim().is_empty())
                    .then(|| LaunchTarget::CustomTemplate(template.clone()))
            });
        // Sem CLI escolhida e sem template: só abre o terminal (o prompt está no clipboard).
        let request = LaunchRequest {
            dir,
            target,
            terminal,
            prompt: text,
            messages: crate::i18n::terminal_messages(lang),
        };
        self.pop = None;
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { WindowsTerminalLauncher.launch(&request) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let msg = match outcome {
                    Ok(()) => L(lang).t("ui.cli_copied_note").to_string(),
                    Err(error) => {
                        eprintln!("PromptLens: terminal launch failed: {error}");
                        crate::i18n::format_terminal_launch_error(lang, &error)
                    }
                };
                this.st.update(cx, |s, cx| s.notify_user(msg, cx));
            });
        })
        .detach();
        cx.notify();
    }

    pub fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        if self.pop.take().is_some() {
            self.reconcile_mini_collapse(window, cx);
        }
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| {
                    let text = this.composer_text(cx);
                    this.st.update(cx, |s, cx| s.add_project(path, text, cx));
                    this.refocus(window, cx);
                });
            }
        })
        .detach();
    }

    pub fn pick_attachments(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.st
                        .update(cx, |s, cx| s.add_attachment_paths(paths, cx))
                });
            }
        })
        .detach();
    }

    pub fn pick_mcp_json_files(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.st
                        .update(cx, |s, cx| s.import_mcp_json_paths(paths, cx))
                });
            }
        })
        .detach();
    }

    pub(crate) fn pick_single_file(
        &mut self,
        cx: &mut Context<Self>,
        on_pick: impl FnOnce(&mut AppState, PathBuf, &mut Context<AppState>) + 'static,
    ) {
        self.pick_single_file_with_prompt(None, cx, on_pick);
    }

    pub(crate) fn pick_single_file_with_prompt(
        &mut self,
        prompt: Option<SharedString>,
        cx: &mut Context<Self>,
        on_pick: impl FnOnce(&mut AppState, PathBuf, &mut Context<AppState>) + 'static,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.st.update(cx, |s, cx| on_pick(s, path, cx));
                });
            }
        })
        .detach();
    }

    pub fn on_drop_paths(&mut self, paths: &ExternalPaths, cx: &mut Context<Self>) {
        let list = paths.paths().to_vec();
        if !list.is_empty() {
            self.st.update(cx, |s, cx| s.add_attachment_paths(list, cx));
        }
    }

    // ---------------------------------------------------------------------------------------
    // Teclado dos popovers (o foco fica no `overlay_focus` enquanto um popover está aberto)
}
