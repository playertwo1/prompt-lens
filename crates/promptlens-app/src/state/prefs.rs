use super::*;

impl AppState {
    pub fn set_lang(&mut self, lang: Lang, cx: &mut Context<Self>) {
        self.lang = lang;
        self.refresh_history_no_project_labels();
        self.refresh_scope_preview();
        self.settings.ui_language = lang.tag().to_string();
        self.save_settings(cx);
        crate::app::update_tray_labels(lang);
        cx.emit(StateEvent::Appearance);
        cx.notify();
    }

    pub fn set_github_oauth_client_id(&mut self, value: Option<String>, cx: &mut Context<Self>) {
        self.prefs.github_oauth_client_id =
            crate::agents::normalize_github_client_id(value.as_deref());
        self.save_prefs(cx);
        self.configure_agents();
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: ThemePref, cx: &mut Context<Self>) {
        self.theme = theme;
        self.prefs.theme = theme.tag().to_string();
        self.save_prefs(cx);
        cx.emit(StateEvent::Appearance);
        cx.notify();
    }

    pub fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_gen += 1;
        self.sync_process_cache(cx);
        let settings = self.settings.clone();
        self.run_bg(
            cx,
            move |b| {
                let res = b.storage.save_settings(&settings).map_err(SaveError::from);
                let stamp = FileStamp::read(&b.storage.dir().join("settings.json"));
                (res, stamp)
            },
            |state, (result, stamp), cx| {
                state.sync_warm_stamps(cx, |stamps| stamps.settings = stamp);
                state.report_save(result, cx);
            },
        );
    }

    pub(super) fn sync_expander_prefs(&self) {
        crate::app::sync_expander(crate::app::ExpanderSync::Prefs {
            enabled: self.prefs.system_trigger_expansion,
            paste_shortcut: self.prefs.paste_shortcut.clone(),
            paste_ctrl_shift_apps: self.prefs.paste_ctrl_shift_apps.clone(),
            preserve_clipboard: self.prefs.preserve_clipboard,
            trigger_blocked_apps: self.prefs.trigger_blocked_apps.clone(),
            trigger_undo_backspace: self.prefs.trigger_undo_backspace,
        });
    }

    pub fn save_prefs(&mut self, cx: &mut Context<Self>) {
        self.prefs_gen += 1;
        set_capture_selection(self.prefs.capture_selection);
        self.sync_expander_prefs();
        self.sync_process_cache(cx);
        let prefs = self.prefs.clone();
        self.run_bg(
            cx,
            move |b| {
                let res = prefs.save(b.storage.dir()).map_err(SaveError::from);
                let stamp = FileStamp::read(&b.storage.dir().join(Prefs::FILE));
                (res, stamp)
            },
            |state, (result, stamp), cx| {
                state.sync_warm_stamps(cx, |stamps| stamps.prefs = stamp);
                state.report_save(result, cx);
            },
        );
    }

    /// "Iniciar com o Windows": valor em `HKCU\...\Run` (ver `promptlens_platform::autostart`).
    pub fn set_start_with_windows(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.start_with_windows = on;
        self.save_prefs(cx);
        let lang = self.lang;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let exe = std::env::current_exe().map_err(|e| {
                        AutostartError::ExecutablePathUnavailable {
                            detail: Some(e.to_string()),
                        }
                    })?;
                    set_autostart(&RegistryRunKey::default(), on, &exe)
                })
                .await;
            if let Err(error) = result {
                eprintln!("PromptLens: autostart update failed: {error}");
                let _ = this.update(cx, |state, cx| {
                    // O registro recusou: o toggle volta ao estado real.
                    state.prefs.start_with_windows = !on;
                    state.save_prefs(cx);
                    let text = crate::i18n::format_autostart_error(lang, &error);
                    state.notify_user(text, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------------------------------
    // Variáveis vivas, sync JSON e arquivos de contexto (P4.3 / P4.4)
}
