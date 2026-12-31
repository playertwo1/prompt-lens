use super::*;

/// Registro persistente de `FocusHandle`s indexados por chave estável entre re-renders.
///
/// Reutiliza o mesmo `FocusHandle` para cada chave enquanto o elemento estiver montado e
/// descarta chaves obsoletas ao final de cada frame (`prune`) para manter o uso de memória limitado.
///
/// Mantém uma janela de carência de 1 frame (`last_seen >= frame - 1`) para que listas
/// virtualizadas (`gpui::list`, cujos itens são construídos durante layout/prepaint depois de
/// `PromptLens::render`) e foco disparado por navegação de teclado sobrevivam ao `prune()` do
/// próximo frame, sem acumular handles de linhas fora da viewport.
#[derive(Clone, Default)]
pub struct FocusRegistry {
    inner: Rc<RefCell<FocusRegistryInner<FocusHandle>>>,
}

pub(super) struct FocusRegistryInner<H> {
    frame: u64,
    handles: HashMap<String, (H, u64)>,
}

impl<H> Default for FocusRegistryInner<H> {
    fn default() -> Self {
        Self {
            frame: 0,
            handles: HashMap::new(),
        }
    }
}

impl<H: Clone> FocusRegistryInner<H> {
    pub(super) fn begin_frame(&mut self) {
        self.frame = self.frame.saturating_add(1);
    }

    pub(super) fn get_or_insert_with(&mut self, key: String, make: impl FnOnce() -> H) -> H {
        let frame = self.frame;
        let entry = self.handles.entry(key).or_insert_with(|| (make(), frame));
        entry.1 = frame;
        entry.0.clone()
    }

    #[cfg(test)]
    pub(super) fn lookup(&self, key: &str) -> Option<H> {
        self.handles.get(key).map(|(handle, _)| handle.clone())
    }

    pub(super) fn prune(&mut self) {
        let min_frame = self.frame.saturating_sub(1);
        self.handles
            .retain(|_, (_, last_seen)| *last_seen >= min_frame);
    }
}

impl FocusRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inicia um frame de renderização, avançando o contador de frame.
    pub fn begin_frame(&self) {
        self.inner.borrow_mut().begin_frame();
    }

    /// Obtém ou aloca um `FocusHandle` com `tab_stop(true)` para `key`.
    pub fn get(&self, key: impl Into<String>, cx: &App) -> FocusHandle {
        self.inner
            .borrow_mut()
            .get_or_insert_with(key.into(), || cx.focus_handle().tab_stop(true))
    }

    /// Obtém ou aloca um `FocusHandle` com `tab_stop(false)` (contêineres de modal/overlay).
    pub fn get_non_tab(&self, key: impl Into<String>, cx: &App) -> FocusHandle {
        self.inner
            .borrow_mut()
            .get_or_insert_with(key.into(), || cx.focus_handle().tab_stop(false))
    }

    /// Remove chaves dinâmicas que não foram renderizadas no frame atual nem no prepaint anterior.
    pub fn prune(&self) {
        self.inner.borrow_mut().prune();
    }
}

actions!(
    promptlens,
    [
        CloseToTray,
        PasteToPrevious,
        ToggleSkills,
        ToggleProjects,
        ToggleQuickPrompts,
        ToggleLevel,
        ToggleStyles,
        AddFolder,
        OpenTerminal,
        ToggleMode,
        RetryEnhance,
        SwitchModel
    ]
);

// Slots fixos 1–8 do Quick Prompts (`Ctrl+1..8` e `Ctrl+Shift+1..8` para Append).
actions!(
    promptlens_quick,
    [
        Slot1,
        Slot2,
        Slot3,
        Slot4,
        Slot5,
        Slot6,
        Slot7,
        Slot8,
        SlotAppend1,
        SlotAppend2,
        SlotAppend3,
        SlotAppend4,
        SlotAppend5,
        SlotAppend6,
        SlotAppend7,
        SlotAppend8
    ]
);

// Abas do Workbench (`Alt+1..9` e `Alt+0`), sem conflito com `Ctrl+1..8`.
actions!(
    promptlens_tabs,
    [Tab1, Tab2, Tab3, Tab4, Tab5, Tab6, Tab7, Tab8, Tab9, Tab0]
);

pub fn mode_size(mode: Mode) -> Size<Pixels> {
    let (w, h) = match mode {
        Mode::Floating => FLOATING_SIZE,
        Mode::Workbench => WORKBENCH_SIZE,
        Mode::Mini => MINI_SIZE,
    };
    size(px(w), px(h))
}

/// Piso de redimensionamento em pixels lógicos; `(0, 0)` = sem piso (a aba do Mini tem 44×36).
pub(super) fn mode_min_size(mode: Mode) -> (f32, f32) {
    match mode {
        Mode::Floating => FLOATING_SIZE,
        Mode::Workbench => WORKBENCH_MIN_SIZE,
        Mode::Mini => (0.0, 0.0),
    }
}

/// Aplica o piso do modo atual. A mesma janela troca de modo, e o `window_min_size` do GPUI só
/// vale na criação.
pub(super) fn apply_min_size(mode: Mode, window: &Window) {
    let (w, h) = mode_min_size(mode);
    if let Some(hwnd) = hwnd_of(window)
        && let Err(error) = set_window_min_size(hwnd, w as u16, h as u16)
    {
        eprintln!("PromptLens: {error}");
    }
}

/// Altura alvo do Modo Flutuante (460–560 px) conforme os blocos visíveis no momento e as
/// linhas do composer (que cresce sozinho de 3 a 6).
pub fn floating_height(s: &AppState, composer_lines: usize) -> f32 {
    if s.has_visible_result() || s.phase.busy() || matches!(s.phase, Phase::Failed { .. }) {
        return FLOATING_MAX_HEIGHT;
    }
    let mut h = FLOATING_SIZE.1;
    h += composer_lines.saturating_sub(3).min(3) as f32 * 20.0;
    // Cartão de configuração no lugar dos chips de contexto.
    if s.loaded && s.primary_model_line(s.lang).is_none() {
        h += 68.0;
    }
    let has_slots =
        promptlens_core::quick::resolve_slots(&s.quick_lib.prompts, s.project_key().as_deref())
            .iter()
            .any(|slot| slot.is_some());
    if has_slots {
        h += 36.0;
    }
    if !s.attachments.is_empty() {
        h += 30.0;
    }
    if s.paste_recovery.is_some() {
        h += 52.0;
    }
    if !s.clarify.questions.is_empty() {
        return FLOATING_MAX_HEIGHT;
    }
    if s.context.len() > 3 {
        h += 28.0;
    }
    if !s.clarify.questions.is_empty() {
        h += 88.0 + s.clarify.questions.len() as f32 * 56.0;
    }
    h.clamp(FLOATING_SIZE.1, FLOATING_MAX_HEIGHT)
}

pub fn bind_keys(cx: &mut App) {
    let both = ["PromptLens", "PromptLens > Input"];
    for ctx in both {
        cx.bind_keys([
            KeyBinding::new("escape", CloseToTray, Some(ctx)),
            KeyBinding::new("ctrl-enter", PasteToPrevious, Some(ctx)),
            KeyBinding::new("ctrl-/", ToggleSkills, Some(ctx)),
            KeyBinding::new("ctrl-o", AddFolder, Some(ctx)),
            KeyBinding::new("ctrl-t", OpenTerminal, Some(ctx)),
            KeyBinding::new("ctrl-p", ToggleProjects, Some(ctx)),
            KeyBinding::new("ctrl-k", ToggleQuickPrompts, Some(ctx)),
            KeyBinding::new("ctrl-shift-s", ToggleStyles, Some(ctx)),
            KeyBinding::new("ctrl-l", ToggleLevel, Some(ctx)),
            KeyBinding::new("ctrl-shift-e", ToggleMode, Some(ctx)),
            KeyBinding::new("ctrl-r", RetryEnhance, Some(ctx)),
            KeyBinding::new("ctrl-shift-r", SwitchModel, Some(ctx)),
            KeyBinding::new("ctrl-1", Slot1, Some(ctx)),
            KeyBinding::new("ctrl-2", Slot2, Some(ctx)),
            KeyBinding::new("ctrl-3", Slot3, Some(ctx)),
            KeyBinding::new("ctrl-4", Slot4, Some(ctx)),
            KeyBinding::new("ctrl-5", Slot5, Some(ctx)),
            KeyBinding::new("ctrl-6", Slot6, Some(ctx)),
            KeyBinding::new("ctrl-7", Slot7, Some(ctx)),
            KeyBinding::new("ctrl-8", Slot8, Some(ctx)),
            KeyBinding::new("ctrl-shift-1", SlotAppend1, Some(ctx)),
            KeyBinding::new("ctrl-shift-2", SlotAppend2, Some(ctx)),
            KeyBinding::new("ctrl-shift-3", SlotAppend3, Some(ctx)),
            KeyBinding::new("ctrl-shift-4", SlotAppend4, Some(ctx)),
            KeyBinding::new("ctrl-shift-5", SlotAppend5, Some(ctx)),
            KeyBinding::new("ctrl-shift-6", SlotAppend6, Some(ctx)),
            KeyBinding::new("ctrl-shift-7", SlotAppend7, Some(ctx)),
            KeyBinding::new("ctrl-shift-8", SlotAppend8, Some(ctx)),
            KeyBinding::new("alt-1", Tab1, Some(ctx)),
            KeyBinding::new("alt-2", Tab2, Some(ctx)),
            KeyBinding::new("alt-3", Tab3, Some(ctx)),
            KeyBinding::new("alt-4", Tab4, Some(ctx)),
            KeyBinding::new("alt-5", Tab5, Some(ctx)),
            KeyBinding::new("alt-6", Tab6, Some(ctx)),
            KeyBinding::new("alt-7", Tab7, Some(ctx)),
            KeyBinding::new("alt-8", Tab8, Some(ctx)),
            KeyBinding::new("alt-9", Tab9, Some(ctx)),
            KeyBinding::new("alt-0", Tab0, Some(ctx)),
        ]);
    }
}

/// Escopo de foco ativo para rotear atalhos globais de teclado sem conflitos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusScope {
    HotkeyRecorder,
    QuickForm,
    ProviderModal,
    Popover,
    EditingDraft,
    Busy,
    Main,
}

impl FocusScope {
    /// `false` atrás de modais, popovers e do gravador de atalho: os atalhos raiz não disparam.
    pub fn allows_window_shortcuts(self) -> bool {
        matches!(self, Self::Main | Self::EditingDraft | Self::Busy)
    }

    /// `true` quando eventos de ciclo de vida podem reconciliar o foco sem roubá-lo de overlays
    /// ou da edição de rascunho.
    pub fn allows_focus_reconciliation(self) -> bool {
        matches!(self, Self::Main | Self::Busy)
    }
}

pub fn resolve_focus_scope(
    hotkey_rec: bool,
    quick_form: bool,
    provider_modal: bool,
    pop: bool,
    editing_draft: bool,
    busy: bool,
) -> FocusScope {
    if hotkey_rec {
        FocusScope::HotkeyRecorder
    } else if quick_form {
        FocusScope::QuickForm
    } else if provider_modal {
        FocusScope::ProviderModal
    } else if pop {
        FocusScope::Popover
    } else if editing_draft {
        FocusScope::EditingDraft
    } else if busy {
        FocusScope::Busy
    } else {
        FocusScope::Main
    }
}

/// Escolhe o texto fonte da entrega: rascunho em edição, resultado ou composer.
pub fn resolve_delivery_source<'a>(
    editing_draft: bool,
    draft_text: &'a str,
    result_text: Option<&'a str>,
    composer_text: &'a str,
) -> &'a str {
    if editing_draft {
        draft_text
    } else if let Some(result) = result_text {
        result
    } else {
        composer_text
    }
}

/// Indica se o editor de rascunho possui alterações ainda não confirmadas.
pub fn has_unsaved_draft_edits(
    editing_draft: bool,
    draft_text: &str,
    result_text: Option<&str>,
) -> bool {
    editing_draft && result_text != Some(draft_text)
}

/// `true` quando o modo e a aba atuais podem exibir o editor de rascunho do resultado.
pub fn draft_editor_visible_in(mode: Mode, tab: Tab) -> bool {
    match mode {
        Mode::Floating => true,
        Mode::Workbench => tab == Tab::Improve,
        Mode::Mini => false,
    }
}

/// `true` quando `editing_draft` está efetivamente ativo e visível no modo e na aba atuais.
pub fn is_draft_editing_active(
    editing_draft: bool,
    mode: Mode,
    tab: Tab,
    has_visible_result: bool,
) -> bool {
    editing_draft && has_visible_result && draft_editor_visible_in(mode, tab)
}

/// `true` quando `Ctrl+Enter` (`PasteToPrevious`) pode entregar o texto atual na janela anterior.
/// No Workbench só se aplica à aba Melhorar, evitando colar ou commitar rascunhos ocultos.
pub fn can_paste_to_previous(scope: FocusScope, mode: Mode, tab: Tab) -> bool {
    matches!(scope, FocusScope::Main | FocusScope::EditingDraft)
        && (mode != Mode::Workbench || tab == Tab::Improve)
}

/// Ação a tomar sobre o editor de rascunho ao trocar de aba ou modo da janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftNavigationAction {
    /// Mantém a edição ativa (ou não havia edição em curso).
    KeepEditing,
    /// Sai da edição sem aviso (nenhuma alteração não salva no rascunho).
    ExitSilently,
    /// Salva as alterações no resultado atual, sai da edição e exibe aviso não-bloqueante.
    CommitAndNotify,
}

/// Decide como encerrar `editing_draft` ao navegar para `(destination_mode, destination_tab)`.
pub fn draft_action_on_navigation(
    editing_draft: bool,
    destination_mode: Mode,
    destination_tab: Tab,
    mode_changed: bool,
    draft_text: &str,
    result_text: Option<&str>,
) -> DraftNavigationAction {
    if !editing_draft {
        return DraftNavigationAction::KeepEditing;
    }
    let should_exit = mode_changed || !draft_editor_visible_in(destination_mode, destination_tab);
    if !should_exit {
        return DraftNavigationAction::KeepEditing;
    }
    if has_unsaved_draft_edits(true, draft_text, result_text) {
        DraftNavigationAction::CommitAndNotify
    } else {
        DraftNavigationAction::ExitSilently
    }
}

/// Snapshot volátil em memória preservado ao fechar sem entrega (`PasteKind::None`)
/// ou durante o fechamento de `PasteKind::Paste` até a confirmação da colagem.
#[derive(Debug, Clone)]
pub struct SessionSnapshot {
    pub composer: String,
    pub attachments: Vec<SavedAttachment>,
    pub excluded: HashSet<String>,
    pub project: Option<Project>,
    pub level: Level,
    pub quick: QuickSel,
    pub result: Option<Enhanced>,
    pub phase: Phase,
    pub undo: VecDeque<UndoEntry>,
    pub paste_recovery: Option<PasteFailureReason>,
    pub manual_retry_only: bool,
}

pub(super) static SESSION_SNAPSHOT: std::sync::Mutex<Option<SessionSnapshot>> =
    std::sync::Mutex::new(None);

pub fn save_session_snapshot(snapshot: SessionSnapshot) {
    if let Ok(mut slot) = SESSION_SNAPSHOT.lock() {
        *slot = Some(snapshot);
    }
}

pub fn mark_session_snapshot_paste_failure(reason: PasteFailureReason) {
    if let Ok(mut slot) = SESSION_SNAPSHOT.lock()
        && let Some(snap) = slot.as_mut()
    {
        snap.paste_recovery = Some(reason);
        snap.manual_retry_only = true;
    }
}

pub fn take_session_snapshot() -> Option<SessionSnapshot> {
    SESSION_SNAPSHOT.lock().ok()?.take()
}

pub fn clear_session_snapshot() {
    if let Ok(mut slot) = SESSION_SNAPSHOT.lock() {
        *slot = None;
    }
}

pub(super) fn build_session_snapshot(
    s: &AppState,
    composer: String,
    draft_override: Option<String>,
) -> SessionSnapshot {
    let mut result = s.result.clone();
    if let Some(draft_text) = draft_override
        && let Some(res) = result.as_mut()
    {
        res.text = draft_text;
    }
    let phase = if s.phase.busy() {
        if result.is_some() {
            Phase::Cancelled
        } else {
            Phase::Idle
        }
    } else {
        s.phase.clone()
    };
    SessionSnapshot {
        composer,
        attachments: s.attachments.clone(),
        excluded: s.excluded.clone(),
        project: s.project.clone(),
        level: s.level,
        quick: s.quick.clone(),
        result,
        phase,
        undo: VecDeque::new(),
        paste_recovery: s.paste_recovery.clone(),
        manual_retry_only: s.paste_manual_retry_only,
    }
}

pub(super) fn session_draft_from_snapshot(snap: &SessionSnapshot) -> SessionDraft {
    SessionDraft {
        composer: snap.composer.clone(),
        project: snap.project.clone(),
        context_level: snap.level.as_str().to_string(),
        quick_mode: snap.quick.to_draft_str(),
    }
}

pub(super) fn disk_draft_for_snapshot(
    draft_delivered: bool,
    private_mode: bool,
    snap: &SessionSnapshot,
) -> Option<SessionDraft> {
    (!draft_delivered && !private_mode && !snap.composer.trim().is_empty())
        .then(|| session_draft_from_snapshot(snap))
}

pub(super) fn persist_session_draft_in_background(
    dir: std::path::PathBuf,
    draft: Option<SessionDraft>,
    cx: &App,
) {
    cx.background_executor()
        .spawn(async move {
            let result = match draft {
                Some(draft) => save_session_draft(&dir, &draft),
                None => clear_session_draft(&dir),
            };
            match result {
                Ok(()) | Err(StorageError::SecretDetected(SecretGuardTarget::SessionDraft)) => {}
                Err(error) => {
                    eprintln!("PromptLens: failed to persist session draft: {error}");
                }
            }
        })
        .detach();
}

pub(super) static DELIVERED_REDACTED_FILES: std::sync::Mutex<Vec<Arc<RedactedFileGuard>>> =
    std::sync::Mutex::new(Vec::new());

pub fn retain_delivered_redacted_files(guards: Vec<Arc<RedactedFileGuard>>) {
    if let Ok(mut slot) = DELIVERED_REDACTED_FILES.lock() {
        *slot = guards;
    }
}

pub fn clear_delivered_redacted_files() {
    if let Ok(mut slot) = DELIVERED_REDACTED_FILES.lock() {
        slot.clear();
    }
}

impl PromptLens {
    pub fn new(
        mode: Mode,
        previous: WindowsPasteBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let st = cx.new(|_| {
            let mut s = AppState::new();
            s.mode = mode;
            s
        });
        let lang = L(st.read(cx).lang);
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 6)
                .submit_on_enter(true)
                .placeholder(lang.t("improve.placeholder"))
        });
        let inp = Inputs {
            composer,
            draft: textarea(window, cx, "", (8, 16)),
            followup: input(window, cx, &lang.t("ui.refine_placeholder")),
            project_filter: input(window, cx, &lang.t("ui.projects_search")),
            pin_file_query: input(window, cx, &lang.t("ui.pin_file_placeholder")),
            exclude_glob: input(window, cx, &lang.t("ui.exclude_glob_placeholder")),
            custom_token_budget: input(window, cx, &lang.t("ui.token_budget_placeholder")),
            quick_search: input(window, cx, &lang.t("ui.quick_search_placeholder")),
            quick_library_search: input(window, cx, &lang.t("ui.quick_search_placeholder")),
            history_search: input(window, cx, &lang.t("ui.search_history")),
            rule_body: textarea(window, cx, &lang.t("rules.placeholder"), (6, 12)),
            struct_label: input(window, cx, &lang.t("ui.struct_name")),
            struct_sections: textarea(window, cx, "", (6, 12)),
            eval_case_request: input(window, cx, &lang.t("rules.eval_case_request_ph")),
            eval_case_must_keep: input(window, cx, &lang.t("rules.eval_case_terms_ph")),
            eval_case_forbidden: textarea(window, cx, &lang.t("rules.eval_case_regex_ph"), (2, 5)),
            eval_case_lead_cmd: input(window, cx, &lang.t("rules.eval_case_cmd_ph")),
            eval_case_language: input(window, cx, &lang.t("rules.eval_case_lang_ph")),
            eval_case_max_chars: input(window, cx, &lang.t("rules.eval_case_max_ph")),
            eval_case_out_contains: input(window, cx, &lang.t("rules.eval_out_contains_ph")),
            eval_case_out_forbidden: textarea(
                window,
                cx,
                &lang.t("rules.eval_out_forbidden_ph"),
                (2, 5),
            ),
            eval_case_out_sections: input(window, cx, &lang.t("rules.eval_out_sections_ph")),
            eval_case_out_max_chars: input(window, cx, &lang.t("rules.eval_case_max_ph")),
            eval_case_out_max_latency: input(window, cx, &lang.t("rules.eval_out_max_latency_ph")),
            ab_assert_contains: input(window, cx, &lang.t("improve.ab_assert_contains_ph")),
            ab_assert_forbidden: textarea(
                window,
                cx,
                &lang.t("improve.ab_assert_forbidden_ph"),
                (2, 4),
            ),
            ab_assert_max_chars: input(window, cx, &lang.t("improve.ab_assert_max_chars_ph")),
            ab_assert_max_latency: input(window, cx, &lang.t("improve.ab_assert_max_ms_ph")),
            clarify_answers: [
                input(window, cx, &lang.t("ui.clarify_answer_ph")),
                input(window, cx, &lang.t("ui.clarify_answer_ph")),
                input(window, cx, &lang.t("ui.clarify_answer_ph")),
            ],
            quick_title: input(window, cx, &lang.t("ui.quick_title_label")),
            quick_trigger: input(window, cx, &lang.t("ui.quick_trigger_placeholder")),
            quick_text: textarea(window, cx, "", (6, 12)),
            quick_include_apps: input(window, cx, &lang.t("ui.quick_app_filter_placeholder")),
            quick_exclude_apps: input(window, cx, &lang.t("ui.quick_app_filter_placeholder")),
            quick_folder: input(window, cx, &lang.t("ui.quick_folder_name")),
            quick_folder_include_apps: input(
                window,
                cx,
                &lang.t("ui.quick_app_filter_placeholder"),
            ),
            quick_folder_exclude_apps: input(
                window,
                cx,
                &lang.t("ui.quick_app_filter_placeholder"),
            ),
            prov_label: input(window, cx, &lang.t("ui.display_name_placeholder")),
            prov_key: cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("sk-…")),
            prov_model: input(window, cx, ""),
            prov_model_search: input(window, cx, &lang.t("ui.model_search_placeholder")),
            account_model_search: input(window, cx, &lang.t("ui.models_search_placeholder")),
            prov_url: input(window, cx, "https://"),
            prov_cmd: input(window, cx, "claude"),
            prov_args: input(window, cx, "--model ..."),
            prov_max_tokens: input(window, cx, "8000"),
            terminal: input(window, cx, "Windows Terminal"),
            editor: input(window, cx, "VS Code"),
            sync_path: input(window, cx, &lang.t("ui.sync_path_placeholder")),
            cli_template: input(window, cx, "aider --message {{prompt}}"),
            paste_ctrl_shift_apps: input(window, cx, &lang.t("ui.paste_custom_apps_placeholder")),
            trigger_blocked_apps: input(window, cx, &lang.t("ui.trigger_blocked_apps_placeholder")),
            timeout_secs: input(window, cx, "60"),
            custom_style_name: input(window, cx, &lang.t("style.custom_name_placeholder")),
            custom_style_instructions: textarea(
                window,
                cx,
                &lang.t("style.custom_instructions_placeholder"),
                (3, 6),
            ),
        };
        let fonts = Fonts::cached(cx);
        let areas = Areas::new(window, cx, lang);
        let mut subs = areas.subscribe(window, cx);
        subs.push(cx.observe(&st, |this, st, cx| {
            let s = st.read(cx);
            if let Some(id) = this.preview_context_id.as_deref()
                && !s.context.iter().any(|c| c.id == id)
            {
                this.preview_context_id = None;
            }
            if s.active_context_secrets() == 0 {
                this.inspect_pre_send_secrets = false;
            }
            if s.context.is_empty() {
                this.preview_context_payload = false;
                this.show_token_tree = false;
            }
            if s.omitted_context.is_empty() {
                this.show_omitted_context = false;
            }
            if let Some(hub) = s.agents() {
                this.areas.swarm.sync_dropped_sources(hub);
            }
            let mention_index_changed = this.inline_triggers.kind == InlineTriggerKind::Mention
                && this.inline_triggers.token.is_some()
                && this.inline_triggers.cached_mention_index_version
                    != s.project_mention_index.version;
            if mention_index_changed {
                this.sync_inline_triggers(cx);
            }
            cx.notify();
        }));
        subs.push(cx.subscribe_in(
            &st,
            window,
            |this, _, event: &StateEvent, window, cx| match event {
                StateEvent::SetComposer(text) => {
                    this.set_composer(text, window, cx);
                    this.reconcile_focus(window, cx);
                }
                StateEvent::Appearance => {
                    this.sync_theme(window, cx);
                    this.sync_placeholders(window, cx);
                }
                StateEvent::Loaded => {
                    this.fill_settings_inputs(window, cx);
                    this.sync_placeholders(window, cx);
                    this.reconcile_mini_collapse(window, cx);
                    if this.st.read(cx).mode == Mode::Mini {
                        this.apply_mini_window_geometry(window, cx);
                    }
                    if let Some(prompt_id) = this.pending_external_trigger.take() {
                        this.open_external_trigger(&prompt_id, window, cx);
                    }
                }
                StateEvent::EnhanceStarted => this.reconcile_focus(window, cx),
                StateEvent::EnhanceFinished => {
                    let succeeded = this.st.read(cx).phase == Phase::Done;
                    if succeeded {
                        this.followup_has_text = false;
                        this.inp
                            .followup
                            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
                    }
                    this.st.update(cx, |s, _| {
                        if matches!(s.phase, Phase::Done | Phase::Failed { .. }) {
                            s.mini_review_pending = true;
                        }
                    });
                    this.reconcile_mini_collapse(window, cx);
                    this.reconcile_focus(window, cx);
                }
                StateEvent::OpenProviderSetup => {
                    this.open_provider_setup(window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.composer,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.draft_delivered = false;
                    this.last_typed = Some(Instant::now());
                    let text = this.composer_text(cx);
                    this.st.update(cx, |s, cx| {
                        if !s.phase.busy() {
                            s.mini_review_pending = false;
                        }
                        s.clarify.clear_if_text_changed(&text);
                        s.clear_scope_preview_if_text_changed(&text);
                        s.refresh_context(text, cx);
                    });
                    this.sync_inline_triggers(cx);
                    if !this.mini_hovered {
                        this.reconcile_mini_collapse(window, cx);
                    }
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } => {
                    if this.has_active_inline_triggers(cx) {
                        this.confirm_inline_trigger(this.inline_triggers.selected, window, cx);
                    } else {
                        this.submit_composer(window, cx);
                    }
                }
                _ => {}
            },
        ));
        subs.push(cx.observe(&inp.composer, |this, _, cx| {
            this.sync_inline_triggers(cx);
        }));
        subs.push(cx.subscribe_in(
            &inp.followup,
            window,
            |this, state, event: &InputEvent, _window, cx| match event {
                InputEvent::Change => {
                    let has_text = !state.read(cx).value().trim().is_empty();
                    if should_notify_followup_change(&mut this.followup_has_text, has_text) {
                        cx.notify();
                    }
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } => this.refine(cx),
                _ => {}
            },
        ));
        for (idx, answer_inp) in inp.clarify_answers.iter().enumerate() {
            subs.push(cx.subscribe_in(
                answer_inp,
                window,
                move |this, _, event: &InputEvent, window, cx| {
                    if matches!(
                        event,
                        InputEvent::PressEnter {
                            secondary: false,
                            shift: false,
                        }
                    ) {
                        let count = this.st.read(cx).clarify.questions.len();
                        if idx + 1 < count
                            && let Some(next) = this.inp.clarify_answers.get(idx + 1)
                        {
                            next.update(cx, |i, cx| i.focus(window, cx));
                        } else {
                            this.submit_clarify_answers(window, cx);
                        }
                    }
                },
            ));
        }
        subs.push(cx.subscribe_in(
            &inp.history_search,
            window,
            |this, state, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = state.read(cx).value().to_string();
                    this.st.update(cx, |s, cx| {
                        s.history_query = text;
                        s.search_history_debounced(cx);
                    });
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.project_filter,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    this.reset_pop_scroll();
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.pin_file_query,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    this.reset_pop_scroll();
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.quick_search,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.pop_sel = 0;
                    this.reset_pop_scroll();
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.exclude_glob,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(
                    event,
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    }
                ) {
                    let pattern = state.read(cx).value().to_string();
                    if !pattern.trim().is_empty() {
                        let prompt = this.composer_text(cx);
                        this.st
                            .update(cx, |s, cx| s.add_exclude_pattern(pattern, prompt, cx));
                        state.update(cx, |i, cx| i.set_value(String::new(), window, cx));
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.quick_library_search,
            window,
            |_this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.prov_model_search,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.st.update(cx, |s, _| {
                        if let Some(d) = &mut s.draft {
                            d.model_highlight = 0;
                        }
                    });
                    this.modal_model_scroll.set_offset(Point::default());
                    this.modal_model_scroll.scroll_to_item(0);
                    cx.notify();
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &inp.account_model_search,
            window,
            |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.models_account_visible_limit =
                        crate::views::models::MODEL_PICKER_MAX_VISIBLE;
                    cx.notify();
                }
            },
        ));
        // Digitar em um campo apaga o erro inline dele.
        for (field, entity) in [
            ("struct_label", &inp.struct_label),
            ("eval_case_request", &inp.eval_case_request),
            ("eval_case_max_chars", &inp.eval_case_max_chars),
            ("eval_case_out_max_chars", &inp.eval_case_out_max_chars),
            ("eval_case_out_max_latency", &inp.eval_case_out_max_latency),
            ("quick_trigger", &inp.quick_trigger),
            ("quick_include_apps", &inp.quick_include_apps),
            ("quick_exclude_apps", &inp.quick_exclude_apps),
            ("quick_folder", &inp.quick_folder),
            ("quick_folder_include_apps", &inp.quick_folder_include_apps),
            ("quick_folder_exclude_apps", &inp.quick_folder_exclude_apps),
            ("prov_url", &inp.prov_url),
            ("prov_key", &inp.prov_key),
            ("prov_model", &inp.prov_model),
            ("prov_cmd", &inp.prov_cmd),
            ("prov_args", &inp.prov_args),
            ("prov_max_tokens", &inp.prov_max_tokens),
            ("custom_style_name", &inp.custom_style_name),
        ] {
            subs.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.clear_field_error(field, cx);
                        if matches!(field, "prov_cmd" | "prov_args") {
                            cx.notify();
                        }
                    }
                },
            ));
        }
        subs.push(cx.subscribe_in(
            &inp.timeout_secs,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if crate::views::settings::clear_timeout_error(&mut this.timeout_error) {
                        cx.notify();
                    }
                }
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false,
                } => this.apply_timeout_input(window, cx),
                _ => {}
            },
        ));
        for (entity, apply) in [
            (
                &inp.terminal,
                PromptLens::apply_terminal_input
                    as fn(&mut PromptLens, &mut Window, &mut Context<PromptLens>),
            ),
            (&inp.editor, PromptLens::apply_editor_input),
            (&inp.cli_template, PromptLens::apply_cli_template_input),
            (&inp.sync_path, PromptLens::apply_sync_path_input),
            (
                &inp.paste_ctrl_shift_apps,
                PromptLens::apply_paste_ctrl_shift_apps_input,
            ),
            (
                &inp.custom_token_budget,
                PromptLens::apply_custom_token_budget_input,
            ),
        ] {
            subs.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    } => apply(this, window, cx),
                    _ => {}
                },
            ));
        }
        for (field, entity) in [
            ("rule_body", &inp.rule_body),
            ("struct_sections", &inp.struct_sections),
            ("eval_case_forbidden", &inp.eval_case_forbidden),
            ("eval_case_out_forbidden", &inp.eval_case_out_forbidden),
            ("ab_assert_forbidden", &inp.ab_assert_forbidden),
            ("quick_text", &inp.quick_text),
            ("custom_style_instructions", &inp.custom_style_instructions),
        ] {
            subs.push(cx.subscribe_in(
                entity,
                window,
                move |this, _, event: &InputEvent, _window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.clear_field_error(field, cx);
                    }
                },
            ));
        }
        subs.push(
            cx.observe_window_appearance(window, |this, window, cx| this.sync_theme(window, cx)),
        );

        let result_list = ListState::new(0, ListAlignment::Top, px(STREAM_LIST_OVERDRAW));
        let mut this = Self {
            st: st.clone(),
            inp,
            previous,
            pop: None,
            pop_anchor: None,
            style_query: String::new(),
            quick_pop_scope: QuickScopeFilter::All,
            quick_form: None,
            pending_external_trigger: None,
            inline_triggers: InlineTriggerState::default(),
            comparing: false,
            ab_panel_open: false,
            ab_assert_forbidden_error: None,
            agent_skill: None,
            models_account: None,
            models_account_visible_limit: crate::views::models::MODEL_PICKER_MAX_VISIBLE,
            ab_diff_mode: AbDiffMode::VsOriginal,
            history_diff: false,
            filters_open: false,
            context_strip_expanded: false,
            preview_context_id: None,
            preview_context_payload: false,
            show_omitted_context: false,
            show_token_tree: false,
            show_budget_popover: false,
            collapsed_token_dirs: std::collections::HashSet::new(),
            token_tree_min_tokens: 0,
            inspect_pre_send_secrets: false,
            pop_sel: 0,
            overlay_focus: cx.focus_handle(),
            root_focus: cx.focus_handle(),
            focus: FocusRegistry::new(),
            editing_draft: false,
            inspect: false,
            inspect_dropped: false,
            rule_edit: None,
            struct_edit: None,
            eval_case_edit: None,
            show_prompt_preview: false,
            quick_edit: None,
            folder_edit: None,
            custom_style_edit: None,
            rules_scroll: ScrollHandle::new(),
            quick_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            modal_model_scroll: ScrollHandle::new(),
            pop_scroll: ScrollHandle::new(),
            inline_trigger_scroll: ScrollHandle::new(),
            timeout_error: None,
            improve_scroll: ScrollHandle::new(),
            improve_scroll_tracker: crate::views::improve::StackedScrollTracker::default(),
            hotkey_status: None,
            hotkey_rec: None,
            armed: None,
            mini_hovered: false,
            mini_collapse_task: None,
            last_typed: None,
            last_floating_height: FLOATING_SIZE.1,
            paste_in_flight: false,
            draft_delivered: false,
            markdown_cache: RefCell::new(IncrementalMarkdown::new()),
            stream_list: ListState::new(0, ListAlignment::Top, px(STREAM_LIST_OVERDRAW)),
            stream_list_sync: Cell::new(None),
            result_list,
            result_list_sync: Cell::new(None),
            followup_has_text: false,
            diff_cache: RefCell::new(VecDeque::with_capacity(DIFF_CACHE_CAPACITY)),
            line_diff_cache: RefCell::new(VecDeque::with_capacity(LINE_DIFF_CACHE_CAPACITY)),
            packed_preview_cache: RefCell::new(None),
            item_preview_cache: RefCell::new(None),
            model_picker_cache: RefCell::new(None),
            account_model_picker_cache: RefCell::new(None),
            result_scroll: ScrollHandle::new(),
            last_result_text: None,
            result_scroll_layout_key: None,
            stream_scroll: ScrollHandle::new(),
            stream_auto_follow: true,
            last_stream_gen: 0,
            last_stream_len: 0,
            last_stream_scroll_y: 0.0,
            fonts,
            areas,
            _subs: subs,
        };
        if let Some(snap) = take_session_snapshot() {
            let composer = snap.composer.clone();
            this.inp
                .composer
                .update(cx, |input, cx| input.set_value(composer, window, cx));
            st.update(cx, |s, _| {
                s.session_hydrated = true;
                s.attachments = snap.attachments;
                s.excluded = snap.excluded;
                s.project = snap.project;
                s.level = snap.level;
                s.quick = snap.quick;
                s.result = snap.result;
                s.phase = snap.phase;
                s.undo = snap.undo;
                s.paste_recovery = snap.paste_recovery;
                s.paste_manual_retry_only = snap.manual_retry_only;
            });
        } else if let Ok(Some(draft)) = load_session_draft(&Storage::default_dir())
            && !draft.composer.trim().is_empty()
        {
            let composer = draft.composer.clone();
            this.inp
                .composer
                .update(cx, |input, cx| input.set_value(composer, window, cx));
            st.update(cx, |s, _| {
                s.session_hydrated = true;
                s.project = draft.project;
                s.level = crate::backend::level_from_str(&draft.context_level);
                s.quick = QuickSel::from_draft_str(&draft.quick_mode);
            });
        }
        let initial_prompt = this.composer_text(cx);
        st.update(cx, |s, cx| s.load(initial_prompt, cx));
        if st.read(cx).loaded {
            this.fill_settings_inputs(window, cx);
            this.sync_placeholders(window, cx);
        }
        this.sync_theme(window, cx);
        apply_min_size(mode, window);
        if mode == Mode::Mini {
            this.enter_mini(window, cx);
        }
        this
    }
}
