use super::*;

#[derive(Clone, Copy)]
enum MonitorTarget {
    Active,
    Window,
}

impl PromptLens {
    pub(super) fn enter_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.enter_mini_on(MonitorTarget::Active, window, cx);
    }

    pub(super) fn reenter_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.enter_mini_on(MonitorTarget::Window, window, cx);
    }

    fn enter_mini_on(
        &mut self,
        target: MonitorTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mini_hovered = false;
        self.mini_collapse_task = None;
        self.clear_inline_triggers();
        self.inline_triggers.dismissed = None;
        if let Some(hwnd) = hwnd_of(window)
            && let Err(error) = set_mini_drag_snap_enabled(hwnd, true)
        {
            eprintln!("PromptLens: {error}");
        }
        self.apply_mode_geometry_on(Mode::Mini, target, window, cx);
        // Antes de `Loaded` as preferências ainda são as padrão; o evento reavalia depois.
        if self.st.read(cx).loaded {
            self.schedule_mini_collapse(window, cx);
        }
    }

    pub fn reposition_on_active_monitor(&self, mode: Mode, window: &Window, cx: &App) {
        self.apply_mode_geometry(mode, window, cx);
    }

    pub(super) fn apply_mode_geometry(&self, mode: Mode, window: &Window, cx: &App) {
        self.apply_mode_geometry_on(mode, MonitorTarget::Active, window, cx);
    }

    pub(super) fn apply_mini_window_geometry(&self, window: &Window, cx: &App) {
        self.apply_mode_geometry_on(Mode::Mini, MonitorTarget::Window, window, cx);
    }

    fn apply_mode_geometry_on(&self, mode: Mode, target: MonitorTarget, window: &Window, cx: &App) {
        let state = self.st.clone();
        let composer_lines = self.composer_lines(cx);
        let previous_hwnd = self.previous.previous().0 as isize;
        window
            .spawn(cx, async move |cx| {
                let Ok(Some((hwnd, size, dock))) = cx.update(|window, cx| {
                    let state = state.read(cx);
                    if state.mode != mode {
                        return None;
                    }
                    let anchor = state.prefs.effective_mini_anchor();
                    let size = if mode == Mode::Mini && state.mini_collapsed {
                        let (w, h) = if anchor.is_vertical_peek() {
                            MINI_PEEK_VERTICAL_SIZE
                        } else {
                            MINI_PEEK_HORIZONTAL_SIZE
                        };
                        size(px(w), px(h))
                    } else if mode == Mode::Floating {
                        size(
                            px(FLOATING_SIZE.0),
                            px(floating_height(state, composer_lines)),
                        )
                    } else {
                        mode_size(mode)
                    };
                    let dock = (mode == Mode::Mini).then(|| {
                        (
                            anchor.platform(),
                            permille_to_ratio(state.prefs.mini_anchor_pos),
                        )
                    });
                    Some((hwnd_of(window)?, size, dock))
                }) else {
                    return;
                };
                let monitor_result = match target {
                    MonitorTarget::Active => active_monitor(previous_hwnd, hwnd),
                    MonitorTarget::Window => window_monitor(hwnd, previous_hwnd),
                };
                let monitor = match monitor_result {
                    Ok(monitor) => monitor,
                    Err(error) => {
                        eprintln!("PromptLens: {error}");
                        let _ = cx.update(|window, _| window.resize(size));
                        return;
                    }
                };
                let (width, height) = logical_to_physical_size(
                    f32::from(size.width),
                    f32::from(size.height),
                    monitor.dpi,
                );

                // SetWindowPos chama WM_SIZE/WM_MOVE de forma síncrona. Fora de cx.update, o
                // callback do GPUI pode acessar a janela e atualizar o viewport antes de desenhar.
                let result = if let Some((anchor, ratio)) = dock {
                    position_window_dock(
                        hwnd,
                        monitor.work_area,
                        anchor,
                        ratio,
                        width,
                        height,
                        0,
                        true,
                    )
                } else {
                    center_window(hwnd, monitor.work_area, width, height)
                };
                if let Err(error) = result {
                    eprintln!("PromptLens: {error}");
                    let _ = cx.update(|window, _| window.resize(size));
                }
            })
            .detach();
    }

    pub fn mini_expand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mini_collapse_task = None;
        if self.st.read(cx).mini_collapsed {
            self.st.update(cx, |s, cx| {
                s.mini_collapsed = false;
                cx.notify();
            });
            self.apply_mini_window_geometry(window, cx);
            self.focus_composer(window, cx);
            // Aberto pelo atalho com o cursor longe: volta a recolher, como antes.
            self.reconcile_mini_collapse(window, cx);
            cx.notify();
        }
    }

    pub(super) fn mini_collapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mini_collapse_task = None;
        self.mini_hovered = false;
        self.st.update(cx, |s, cx| {
            s.mini_collapsed = true;
            cx.notify();
        });
        self.pop = None;
        self.apply_mini_window_geometry(window, cx);
        cx.notify();
    }

    /// Entrada/saída do cursor na janela Mini: entrar cancela o recolhimento; sair agenda um único timer.
    pub fn on_mini_hover(&mut self, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.mini_hovered = hovered;
        if hovered {
            self.mini_collapse_task = None;
        } else {
            self.schedule_mini_collapse(window, cx);
        }
    }

    /// Reavalia o auto-ocultar do Modo Mini quando um bloqueador termina (popover, form, melhoria).
    pub fn reconcile_mini_collapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini_hovered {
            self.mini_collapse_task = None;
            return;
        }
        self.schedule_mini_collapse(window, cx);
    }

    pub(super) fn schedule_mini_collapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const HOVER_EXIT_DELAY: Duration = Duration::from_millis(400);
        const TYPING_GRACE: Duration = Duration::from_millis(1500);

        if !can_auto_collapse_mini(
            self.st.read(cx),
            self.mini_hovered,
            self.pop.is_some(),
            self.quick_form.is_some(),
        ) {
            self.mini_collapse_task = None;
            return;
        }

        let typing_wait = self
            .last_typed
            .and_then(|t| TYPING_GRACE.checked_sub(t.elapsed()))
            .unwrap_or(Duration::ZERO);
        let delay = HOVER_EXIT_DELAY.max(typing_wait);

        self.mini_collapse_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !can_auto_collapse_mini(
                    this.st.read(cx),
                    this.mini_hovered,
                    this.pop.is_some(),
                    this.quick_form.is_some(),
                ) {
                    this.mini_collapse_task = None;
                    return;
                }
                if let Some(remaining) = this
                    .last_typed
                    .and_then(|t| TYPING_GRACE.checked_sub(t.elapsed()))
                    && !remaining.is_zero()
                {
                    this.schedule_mini_collapse(window, cx);
                    return;
                }
                // Verificação pontual (one-shot): se o cursor estiver na `drag_region()` do cabeçalho,
                // o GPUI pode não disparar hover, mas o cursor ainda está dentro da janela.
                if let (Some(hwnd), Some((cx_px, cy_px))) = (hwnd_of(window), cursor_pos())
                    && window_rect(hwnd).is_some_and(|rect| point_in_rect(cx_px, cy_px, rect))
                {
                    // Sair direto da `drag_region()` para fora não gera novo evento de hover,
                    // então reagenda em vez de desistir.
                    this.schedule_mini_collapse(window, cx);
                    return;
                }
                this.mini_collapse(window, cx);
            });
        }));
    }

    pub fn set_mini_anchor(
        &mut self,
        anchor: MiniAnchor,
        pos: u16,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.st.update(cx, |s, cx| {
            s.prefs.set_mini_anchor(anchor, pos);
            s.save_prefs(cx);
            cx.notify();
        });
        if self.st.read(cx).mode == Mode::Mini {
            self.apply_mini_window_geometry(window, cx);
        }
        cx.notify();
    }

    pub fn set_mini_auto_hide(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.st.update(cx, |s, cx| {
            s.prefs.mini_auto_hide = on;
            s.save_prefs(cx);
            cx.notify();
        });
        if !on {
            self.mini_expand(window, cx);
        } else {
            self.reconcile_mini_collapse(window, cx);
        }
        cx.notify();
    }

    pub fn switch_workbench_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_scope(cx).allows_window_shortcuts() {
            return;
        }
        if self.st.read(cx).mode == Mode::Workbench {
            self.set_tab(tab, window, cx);
        }
    }

    /// `Ctrl+1..8` (`append = false`) e `Ctrl+Shift+1..8` (`append = true`) só disparam na tela
    /// principal (nunca durante uma edição ou melhoria).
    pub fn run_slot_shortcut(
        &mut self,
        n: usize,
        append: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.focus_scope(cx) == FocusScope::Main {
            self.run_slot(n, append, window, cx);
        }
    }

    pub fn set_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.st.read(cx).mode;
        self.exit_draft_on_navigation(mode, tab, false, cx);
        self.st.update(cx, |s, cx| {
            s.tab = tab;
            s.on_tab_entered(tab, cx);
            cx.notify();
        });
        if tab == Tab::Settings {
            self.fill_settings_inputs(window, cx);
        }
        self.pop = None;
        self.refocus(window, cx);
        self.area_entered(tab, window, cx);
        cx.notify();
    }

    pub fn open_pop(&mut self, pop: Pop, window: &mut Window, cx: &mut Context<Self>) {
        self.open_pop_at(pop, None, window, cx);
    }

    pub fn open_pop_at(
        &mut self,
        pop: Pop,
        anchor: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hotkey_rec.is_some()
            || self.quick_form.is_some()
            || self.st.read(cx).draft.is_some()
        {
            return;
        }
        if self.pop == Some(pop) {
            return self.close_pop(window, cx);
        }
        self.style_query.clear();
        self.clear_inline_triggers();
        self.pop = Some(pop);
        self.pop_anchor = anchor;
        self.pop_sel = 0;
        self.mini_collapse_task = None;
        if pop == Pop::Level {
            let rank = self.st.read(cx).level.rank() as usize;
            self.pop_sel = rank;
        }
        if pop == Pop::PinFile {
            self.st
                .update(cx, |s, cx| s.load_project_files_if_needed(cx));
            self.inp
                .pin_file_query
                .update(cx, |input, cx| input.set_value(String::new(), window, cx));
        }
        if pop == Pop::Model {
            let s = self.st.read(cx);
            if let Some(active_id) = s.active_profile_id()
                && let Some(pos) = s.profiles.iter().position(|p| p.id == active_id)
            {
                self.pop_sel = pos;
            }
        }
        if let Pop::AbSlotRecoveryModel(slot_id) = pop {
            let s = self.st.read(cx);
            if let Some(active_id) = s
                .ab_compare
                .as_ref()
                .map(|ab| ab.slot(slot_id).profile_id.as_str())
                && let Some(pos) = s
                    .profiles
                    .iter()
                    .filter(|p| p.enabled)
                    .position(|p| p.id == active_id)
            {
                self.pop_sel = pos;
            }
        }
        if pop == Pop::QuickPrompts {
            self.inp
                .quick_search
                .update(cx, |input, cx| input.set_value(String::new(), window, cx));
        }
        if pop == Pop::MiniAnchor {
            let effective = self.st.read(cx).prefs.effective_mini_anchor();
            if let Some(pos) = MiniAnchor::ALL.iter().position(|&a| a == effective) {
                self.pop_sel = pos;
            }
        }
        if pop == Pop::Scope {
            let draft = self.composer_text(cx);
            let opened = self.st.update(cx, |s, cx| {
                let ok = s.open_scope_preview_state(&draft);
                if ok {
                    cx.notify();
                }
                ok
            });
            if !opened {
                self.pop = None;
                self.pop_anchor = None;
                return;
            }
        }
        self.pop_scroll.set_offset(Point::default());
        if self.pop_sel > 0 {
            self.scroll_pop_to_selection(pop, cx);
        } else {
            self.pop_scroll.scroll_to_item(0);
        }
        self.focus_pop_container(pop, window, cx);
        cx.notify();
    }

    pub(super) fn focus_pop_container(
        &mut self,
        pop: Pop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if pop == Pop::Projects {
            if !self
                .inp
                .project_filter
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            {
                self.inp
                    .project_filter
                    .update(cx, |input, cx| input.focus(window, cx));
            }
        } else if pop == Pop::PinFile {
            if !self
                .inp
                .pin_file_query
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            {
                self.inp
                    .pin_file_query
                    .update(cx, |input, cx| input.focus(window, cx));
            }
        } else if pop == Pop::QuickPrompts {
            if !self
                .inp
                .quick_search
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
            {
                self.inp
                    .quick_search
                    .update(cx, |input, cx| input.focus(window, cx));
            }
        } else if pop == Pop::Scope {
            let active_idx = self
                .st
                .read(cx)
                .scope_preview
                .as_ref()
                .and_then(|p| {
                    promptlens_core::scope::ScopeMode::ALL
                        .iter()
                        .position(|&m| m == p.mode)
                })
                .unwrap_or(0);
            self.focus
                .get(format!("scope-mode:{active_idx}"), cx)
                .focus(window, cx);
        } else if !self.overlay_focus.is_focused(window) {
            self.overlay_focus.focus(window, cx);
        }
    }

    pub fn close_pop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(closed) = self.pop.take() {
            if closed == Pop::Scope {
                self.st.update(cx, |s, cx| s.cancel_scope_preview(cx));
            }
            self.pop_anchor = None;
            self.inspect = false;
            self.refocus(window, cx);
            self.reconcile_mini_collapse(window, cx);
            cx.notify();
        }
    }

    /// Remove um anexo a partir do popover `Pop::Attachments`. Ao remover o último, fecha o
    /// popover limpamente e devolve o foco ao composer.
    pub fn remove_attachment_from_pop(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let remaining = self.st.update(cx, |s, cx| {
            s.remove_attachment(index, cx);
            s.attachments.len()
        });
        if remaining == 0 {
            self.close_pop(window, cx);
        } else {
            if self.pop_sel >= remaining {
                self.pop_sel = remaining.saturating_sub(1);
                self.scroll_pop_to_selection(Pop::Attachments, cx);
            }
            cx.notify();
        }
    }

    pub fn on_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hotkey_rec.is_some() {
            return;
        }
        if should_dismiss_inline_trigger_on_escape(
            self.quick_form.is_some(),
            self.pop.is_some(),
            self.has_active_inline_triggers(cx),
        ) {
            self.dismiss_inline_triggers(cx);
            return;
        }
        if self.area_escape(window, cx) {
            return;
        }
        if self.st.read(cx).scope_preview.is_some()
            && self.quick_form.is_none()
            && self.pop.is_none()
        {
            self.st.update(cx, |s, cx| s.cancel_scope_preview(cx));
            self.focus_composer(window, cx);
            return;
        }
        let (draft_open, mode, tab, has_visible_result, busy, clarify_open, ab_busy, ab_open) = {
            let s = self.st.read(cx);
            (
                s.draft.is_some(),
                s.mode,
                s.tab,
                s.has_visible_result(),
                s.phase.busy(),
                !s.phase.busy() && !s.clarify.questions.is_empty(),
                s.ab_compare_busy(),
                s.ab_compare.is_some(),
            )
        };
        let editing_draft_visible = is_editing_draft_visible(
            self.editing_draft,
            mode,
            tab,
            has_visible_result,
            self.comparing,
        );
        let active_inline_edit = self.visible_inline_edit(cx);
        match escape_action(
            self.quick_form.is_some(),
            self.pop.is_some(),
            draft_open,
            editing_draft_visible,
            active_inline_edit.is_some(),
            busy,
            clarify_open,
            ab_busy,
            ab_open,
            self.comparing,
            has_visible_result,
            mode,
            tab,
        ) {
            EscapeAction::CloseQuickForm => {
                self.quick_form = None;
                self.refocus(window, cx);
                self.reconcile_mini_collapse(window, cx);
                cx.notify();
            }
            EscapeAction::ClosePop => self.close_pop(window, cx),
            EscapeAction::CloseDraft => self.close_provider_modal(window, cx),
            EscapeAction::StopEditingDraft => {
                // Rascunho alterado só é descartado no 2º `Esc`.
                if !self.confirm_discard_if_dirty(
                    self.is_draft_dirty(cx),
                    "discard-draft",
                    "ui.confirm_discard_draft",
                    cx,
                ) {
                    return;
                }
                self.editing_draft = false;
                self.refocus(window, cx);
                cx.notify();
            }
            EscapeAction::CloseInlineEdit => {
                if let Some(confirm_id) = self.active_dirty_inline_confirm_id(cx)
                    && !self.confirm_discard_if_dirty(
                        true,
                        confirm_id,
                        "ui.confirm_discard_edit",
                        cx,
                    )
                {
                    return;
                }
                if let Some(edit) = active_inline_edit {
                    self.clear_inline_edit(edit);
                }
                self.refocus(window, cx);
                cx.notify();
            }
            EscapeAction::CancelEnhance => {
                self.st.update(cx, |s, cx| s.cancel_enhance(cx));
                self.refocus(window, cx);
            }
            EscapeAction::DismissClarify => self.dismiss_clarify(window, cx),
            EscapeAction::CancelAbCompare => {
                self.st.update(cx, |s, cx| s.cancel_ab_compare(cx));
                self.refocus(window, cx);
            }
            EscapeAction::DismissAbCompare => {
                self.st.update(cx, |s, cx| s.dismiss_ab_compare(cx));
                self.refocus(window, cx);
            }
            EscapeAction::ExitCompare => {
                self.comparing = false;
                self.st.update(cx, |s, _| {
                    s.compare_base = CompareBase::Original;
                });
                self.refocus(window, cx);
                cx.notify();
            }
            EscapeAction::ReturnToInput => self.return_to_input(window, cx),
            EscapeAction::CloseWindow => {
                self.flush_pending_history_clear(cx);
                self.save_session(cx);
                self.sync_process_cache(cx);
                close_window(window, cx, self.previous, PasteKind::None)
            }
            EscapeAction::None => {}
        }
    }

    // ---------------------------------------------------------------------------------------
    // Composer e ações
}
