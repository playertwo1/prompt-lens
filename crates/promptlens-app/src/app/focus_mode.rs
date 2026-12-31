use super::*;

impl PromptLens {
    pub fn focus_scope(&self, cx: &App) -> FocusScope {
        let s = self.st.read(cx);
        resolve_focus_scope(
            self.hotkey_rec.is_some(),
            self.quick_form.is_some(),
            s.draft.is_some(),
            self.pop.is_some(),
            is_editing_draft_visible(
                self.editing_draft,
                s.mode,
                s.tab,
                s.has_visible_result(),
                self.comparing,
            ),
            s.phase.busy(),
        )
    }

    /// Apaga o erro de validação do campo `field` (o erro vive no editor aberto).
    pub(super) fn clear_field_error(&mut self, field: &str, cx: &mut Context<Self>) {
        let cleared = match field {
            "rule_body" => self.rule_edit.as_mut().and_then(|e| e.error.take()),
            "struct_label" => self.struct_edit.as_mut().and_then(|e| e.label_error.take()),
            "struct_sections" => self
                .struct_edit
                .as_mut()
                .and_then(|e| e.sections_error.take()),
            "eval_case_request" => self
                .eval_case_edit
                .as_mut()
                .and_then(|e| e.request_error.take()),
            "eval_case_forbidden" => self
                .eval_case_edit
                .as_mut()
                .and_then(|e| e.regex_error.take())
                .map(|_| "eval_case_forbidden"),
            "eval_case_max_chars" => self
                .eval_case_edit
                .as_mut()
                .and_then(|e| e.max_chars_error.take()),
            "eval_case_out_forbidden" => self
                .eval_case_edit
                .as_mut()
                .and_then(|e| e.out_regex_error.take())
                .map(|_| "eval_case_out_forbidden"),
            "ab_assert_forbidden" => self
                .ab_assert_forbidden_error
                .take()
                .map(|_| "ab_assert_forbidden"),
            "eval_case_out_max_chars" => self
                .eval_case_edit
                .as_mut()
                .and_then(|e| e.out_max_chars_error.take()),
            "eval_case_out_max_latency" => self
                .eval_case_edit
                .as_mut()
                .and_then(|e| e.out_max_latency_error.take()),
            "quick_text" => self.quick_edit.as_mut().and_then(|e| e.error.take()),
            "quick_trigger" | "quick_include_apps" | "quick_exclude_apps" => self
                .quick_edit
                .as_mut()
                .and_then(|e| e.trigger_error.take()),
            "quick_folder" => self.folder_edit.as_mut().and_then(|e| e.error.take()),
            "custom_style_name" => self
                .custom_style_edit
                .as_mut()
                .and_then(|e| e.name_error.take()),
            "custom_style_instructions" => self
                .custom_style_edit
                .as_mut()
                .and_then(|e| e.instructions_error.take()),
            provider => self.st.update(cx, |s, _| {
                let draft = s.draft.as_mut()?;
                crate::views::models::clear_provider_field_error(draft, provider)
            }),
        };
        let regex_trigger_live_preview = field == "quick_trigger"
            && self
                .quick_edit
                .as_ref()
                .is_some_and(|e| e.trigger_mode.is_regex());
        if cleared.is_some()
            || regex_trigger_live_preview
            || crate::views::models::should_notify_on_field_change(field)
        {
            cx.notify();
        }
    }

    pub fn capture_session_snapshot(&self, cx: &App) -> SessionSnapshot {
        let s = self.st.read(cx);
        let draft_override = self
            .editing_draft
            .then(|| self.inp.draft.read(cx).value().to_string());
        build_session_snapshot(s, self.composer_text(cx), draft_override)
    }

    pub(crate) fn storage_dir(&self, cx: &App) -> std::path::PathBuf {
        self.st
            .read(cx)
            .backend
            .as_ref()
            .map(|b| b.storage.dir().to_path_buf())
            .unwrap_or_else(Storage::default_dir)
    }

    pub fn capture_disk_draft_for_exit(
        &self,
        cx: &App,
    ) -> (std::path::PathBuf, Option<SessionDraft>) {
        let snapshot = self.capture_session_snapshot(cx);
        let private_mode = self.st.read(cx).agent.private_mode;
        let draft = disk_draft_for_snapshot(self.draft_delivered, private_mode, &snapshot);
        (self.storage_dir(cx), draft)
    }

    pub fn save_session(&self, cx: &App) {
        let snapshot = self.capture_session_snapshot(cx);
        let private_mode = self.st.read(cx).agent.private_mode;
        let disk_draft = disk_draft_for_snapshot(self.draft_delivered, private_mode, &snapshot);
        save_session_snapshot(snapshot);
        persist_session_draft_in_background(self.storage_dir(cx), disk_draft, cx);
    }

    pub fn flush_pending_history_clear(&self, cx: &mut Context<Self>) {
        let task = self
            .st
            .update(cx, |s, cx| s.flush_pending_history_clear_async(cx));
        if let Some(task) = task {
            crate::cache::track_history_clear_flush(cx, task);
        }
    }

    pub fn sync_process_cache(&self, cx: &mut App) {
        let snapshot = {
            let s = self.st.read(cx);
            (s.loaded && s.backend.is_some()).then(|| s.capture_snapshot())
        };
        if let Some(snapshot) = snapshot {
            crate::cache::sync_cached_snapshot(cx, snapshot);
        }
    }

    pub fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.inp
            .composer
            .update(cx, |input, cx| input.focus(window, cx));
    }

    /// Devolve o foco ao composer (ou à raiz quando a aba/tela atual não tem composer visível).
    pub fn refocus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (mode, tab, floating_non_composer) = {
            let s = self.st.read(cx);
            (
                s.mode,
                s.tab,
                s.mode == Mode::Floating && (s.phase.busy() || s.has_visible_result()),
            )
        };
        if floating_non_composer {
            self.root_focus.focus(window, cx);
        } else if mode != Mode::Workbench || tab == Tab::Improve {
            self.focus_composer(window, cx);
        } else {
            self.root_focus.focus(window, cx);
        }
    }

    /// Reconcilia o foco após transições de ciclo de vida sem roubá-lo de overlays ou rascunho.
    pub fn reconcile_focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_scope(cx).allows_focus_reconciliation() {
            self.refocus(window, cx);
        }
    }

    /// `Ctrl+Shift+E`: Flutuante ⇄ Workbench (do Modo Mini volta para o Flutuante).
    pub fn toggle_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if self.st.read(cx).mode == Mode::Floating {
            Mode::Workbench
        } else {
            Mode::Floating
        };
        self.set_mode(next, window, cx);
    }

    /// Encerra a edição de rascunho ao trocar de aba ou modo, salvando automaticamente alterações
    /// pendentes no resultado (preservando `s.undo` via `set_result_text`) com aviso não-bloqueante.
    pub(super) fn exit_draft_on_navigation(
        &mut self,
        destination_mode: Mode,
        destination_tab: Tab,
        mode_changed: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.editing_draft {
            return;
        }
        let draft_text = self.inp.draft.read(cx).value().to_string();
        let (action, lang) = {
            let s = self.st.read(cx);
            let result_text = s.result.as_ref().map(|r| r.text.as_str());
            (
                draft_action_on_navigation(
                    self.editing_draft,
                    destination_mode,
                    destination_tab,
                    mode_changed,
                    &draft_text,
                    result_text,
                ),
                s.lang,
            )
        };
        match action {
            DraftNavigationAction::KeepEditing => {}
            DraftNavigationAction::ExitSilently => {
                self.editing_draft = false;
            }
            DraftNavigationAction::CommitAndNotify => {
                self.commit_draft(cx);
                let msg = L(lang).t("ui.draft_saved_on_navigation").to_string();
                self.st.update(cx, |s, cx| s.notify_user(msg, cx));
            }
        }
    }

    /// Troca o modo da janela. Entrar no Mini encaixa no canto e liga o "sempre por cima"; sair
    /// dele cancela o timer de recolhimento e o "sempre por cima" e recentraliza a janela.
    pub fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        let (previous, tab) = {
            let s = self.st.read(cx);
            (s.mode, s.tab)
        };
        self.exit_draft_on_navigation(mode, tab, mode != previous, cx);
        self.st.update(cx, |s, cx| {
            s.mode = mode;
            s.mini_collapsed = false;
            cx.notify();
        });
        self.pop = None;
        // Antes de qualquer redimensionamento, para o piso antigo não prender o novo tamanho.
        apply_min_size(mode, window);
        if mode == Mode::Mini {
            if previous == Mode::Mini {
                self.reenter_mini(window, cx);
            } else {
                self.enter_mini(window, cx);
            }
        } else {
            if previous == Mode::Mini {
                self.mini_collapse_task = None;
                self.mini_hovered = false;
                if let Some(hwnd) = hwnd_of(window) {
                    let _ = set_mini_drag_snap_enabled(hwnd, false);
                }
            }
            if mode == Mode::Floating {
                self.last_floating_height = self.current_floating_height(cx);
            }
            self.apply_mode_geometry(mode, window, cx);
        }
        self.refocus(window, cx);
        cx.notify();
    }

    /// Atalho do Modo Flutuante: expande para o Workbench já na aba `tab`.
    pub fn open_workbench_at(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.st.read(cx).mode;
        self.exit_draft_on_navigation(Mode::Workbench, tab, previous != Mode::Workbench, cx);
        self.st.update(cx, |s, cx| {
            s.tab = tab;
            s.on_tab_entered(tab, cx);
            cx.notify();
        });
        if tab == Tab::Settings {
            self.fill_settings_inputs(window, cx);
        }
        if previous == Mode::Workbench {
            // Já está aqui: trocar de área não mexe no tamanho que a pessoa deu à janela.
            self.pop = None;
            self.refocus(window, cx);
            cx.notify();
        } else {
            self.set_mode(Mode::Workbench, window, cx);
        }
        self.area_entered(tab, window, cx);
    }

    /// Abre o Workbench na aba Modelos e, se houver perfil correspondente, abre o modal focado em `focus`.
    pub fn open_profile_modal_in_workbench(
        &mut self,
        profile_id: Option<&str>,
        focus: ModalFocusTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let profile = {
            let s = self.st.read(cx);
            let target_id = profile_id
                .or_else(|| s.result.as_ref().and_then(|r| r.profile_id.as_deref()))
                .or(s.settings.preferred_profile_id.as_deref());
            target_id
                .and_then(|id| s.profiles.iter().find(|p| p.id == id).cloned())
                .or_else(|| s.profiles.iter().find(|p| p.enabled).cloned())
                .or_else(|| s.profiles.first().cloned())
        };
        self.open_workbench_at(Tab::Models, window, cx);
        if let Some(profile) = profile {
            self.open_provider_modal_focused(Some(profile), focus, window, cx);
        }
    }

    /// Abre o Workbench na aba Configurações e foca o campo de timeout.
    pub fn open_timeout_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_workbench_at(Tab::Settings, window, cx);
        self.settings_scroll.set_offset(Point::default());
        self.inp
            .timeout_secs
            .update(cx, |i, cx| i.focus(window, cx));
        cx.notify();
    }

    /// Abre o Workbench na aba Modelos e imediatamente exibe o modal "Adicionar Provedor de IA".
    pub fn open_provider_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_workbench_at(Tab::Models, window, cx);
        self.open_provider_modal(None, window, cx);
    }

    // ---------------------------------------------------------------------------------------
    // Modo Mini: canto, sempre por cima, recolher/expandir guiado por eventos (zero polling)

    pub fn scroll_improve_to_composer(&mut self, cx: &mut Context<Self>) {
        let y = self.improve_scroll_tracker.mark_jump_to_composer();
        self.improve_scroll.set_offset(point(px(0.), px(y)));
        cx.notify();
    }

    pub fn scroll_improve_to_result(&mut self, cx: &mut Context<Self>) {
        let max_y = f32::from(self.improve_scroll.max_offset().y);
        let ab_bar_visible = {
            let s = self.st.read(cx);
            crate::views::improve::show_ab_pair_bar(
                crate::views::improve::has_ab_models(s),
                self.ab_panel_open,
                s.ab_compare.is_some(),
            )
        };
        let target_h = crate::views::improve::stacked_left_target_height(ab_bar_visible);
        let (y, _pending) = self
            .improve_scroll_tracker
            .mark_jump_to_result(max_y, target_h);
        self.improve_scroll.set_offset(point(px(0.), px(y)));
        cx.notify();
    }
}
