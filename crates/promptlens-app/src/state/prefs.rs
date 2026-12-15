use super::*;
use crate::app::set_capture_selection;
use crate::backend::FileStamp;
use crate::i18n::Lang;
use crate::prefs::Prefs;
use crate::theme::ThemePref;
use gpui::Context;
use promptlens_platform::autostart::{AutostartError, set_autostart};
use promptlens_platform::windows::RegistryRunKey;

impl AppState {
    // ------------------------------------------------------------------------------------
    // Tema, idioma e preferências
    // ------------------------------------------------------------------------------------

    pub fn set_lang(&mut self, lang: Lang, cx: &mut Context<Self>) {
        self.lang = lang;
        self.refresh_history_no_project_labels();
        self.settings.ui_language = lang.tag().to_string();
        self.save_settings(cx);
        crate::app::update_tray_labels(lang);
        cx.emit(StateEvent::Appearance);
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

    pub fn save_prefs(&mut self, cx: &mut Context<Self>) {
        self.prefs_gen += 1;
        set_capture_selection(self.prefs.capture_selection);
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
}
