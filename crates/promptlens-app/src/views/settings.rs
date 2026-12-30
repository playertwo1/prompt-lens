//! Aba **Configurações & Privacidade** (T7).

use crate::app::{
    CustomStyleEdit, HotkeyRebindError, HotkeyStatus, PromptLens, framed_input_state,
};
use crate::prefs::MiniAnchor;
use crate::state::{AppState, Mode, SyncAction, Tab, clamp_timeout_seconds};
use crate::theme::ThemePref;
use crate::views::shared::editor_action_buttons;
use crate::widgets::{KeyboardControl, Ui};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px};
use gpui_component::input::Textarea;
use promptlens_core::i18n::Lang;
use promptlens_core::storage::{CustomStyle, CustomStyleColor, new_id};
use promptlens_platform::traits::{
    BUILTIN_CTRL_SHIFT_V_APPS, BUILTIN_TRIGGER_BLOCKED_APPS, CaptureError, HotkeySpec,
    PRESET_HOTKEYS, PastePolicy, format_paste_override_apps, parse_paste_override_apps,
};

fn custom_style_color_key(color: CustomStyleColor) -> &'static str {
    match color {
        CustomStyleColor::Tangerine => "style.color.tangerine",
        CustomStyleColor::Amber => "style.color.amber",
        CustomStyleColor::Emerald => "style.color.emerald",
        CustomStyleColor::Coral => "style.color.coral",
        CustomStyleColor::Slate => "style.color.slate",
    }
}

pub(crate) type CustomStyleFieldErrors = (Option<&'static str>, Option<&'static str>);

pub(crate) fn validate_custom_style_input(
    name: &str,
    instructions: &str,
) -> Result<(String, String), CustomStyleFieldErrors> {
    let trimmed_name = name.trim();
    let trimmed_instructions = instructions.trim();
    let name_error = trimmed_name
        .is_empty()
        .then_some("style.custom_name_required");
    let instructions_error = trimmed_instructions
        .is_empty()
        .then_some("style.custom_instructions_required");
    if name_error.is_some() || instructions_error.is_some() {
        return Err((name_error, instructions_error));
    }
    Ok((trimmed_name.to_string(), trimmed_instructions.to_string()))
}

fn section(ui: &Ui, title: &'static str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(ui.headline_md(ui.l.t(title)))
}

fn toggle_row(
    this: &PromptLens,
    ui: &Ui,
    id: &'static str,
    label: &'static str,
    on: bool,
    handler: impl Fn(&mut PromptLens, &mut gpui::Window, &mut Context<PromptLens>) + 'static,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(14.))
        .py(px(10.))
        .child(ui.label(ui.l.t(label)))
        .child(
            ui.toggle(id, ui.l.t(label), on, this.focus.get(id, cx))
                .on_activate(cx, handler),
        )
}

pub(crate) fn is_text_setting_dirty(input_raw: &str, saved: &str) -> bool {
    input_raw.trim() != saved.trim()
}

pub(crate) fn pending_sync_path_to_apply(
    input_raw: &str,
    saved: Option<&str>,
) -> Option<Option<String>> {
    let trimmed = input_raw.trim();
    let saved_trimmed = saved.map(str::trim).unwrap_or("");
    if trimmed == saved_trimmed {
        return None;
    }
    Some((!trimmed.is_empty()).then(|| trimmed.to_string()))
}

pub(crate) fn sync_action_states(
    input_raw: &str,
    saved: Option<&str>,
    scope: promptlens_core::storage::SyncScope,
    in_flight: bool,
) -> (bool, bool) {
    let has_path =
        !input_raw.trim().is_empty() || saved.is_some_and(|path| !path.trim().is_empty());
    let can_sync_now = !in_flight && has_path && scope.any();
    let can_transfer = !in_flight && scope.any();
    (can_sync_now, can_transfer)
}

fn text_row(
    this: &PromptLens,
    ui: &Ui,
    (id, label, dirty): (&'static str, &'static str, bool),
    input: &gpui::Entity<gpui_component::input::InputState>,
    note: Option<String>,
    on_apply: impl Fn(&mut PromptLens, &mut gpui::Window, &mut Context<PromptLens>) + 'static,
    cx: &Context<PromptLens>,
) -> impl IntoElement {
    let p = ui.p;
    let apply_focus = this.focus.get(id, cx);
    let apply_btn = if dirty {
        ui.btn_primary(id, ui.l.t("ui.apply"), None, apply_focus)
    } else {
        ui.btn_secondary(id, ui.l.t("ui.apply"), apply_focus)
    }
    .on_activate(cx, on_apply);
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(14.))
        .py(px(10.))
        .child(ui.field_label(ui.l.t(label)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .child(framed_input_state(ui, ui.l.t(label), input, false)),
                )
                .child(apply_btn),
        )
        .children(note.map(|n| ui.micro(n).text_color(p.muted())))
}

fn divided(ui: &Ui, rows: Vec<AnyElement>) -> impl IntoElement {
    let p = ui.p;
    ui.card()
        .flex()
        .flex_col()
        .children(rows.into_iter().enumerate().map(move |(i, r)| {
            div()
                .when(i > 0, |d| d.border_t_1().border_color(p.border()))
                .child(r)
        }))
}

impl PromptLens {
    /// Atalho global realmente ativo (pode ser o de reserva `Ctrl+Alt+P`).
    pub fn hotkey_hint(&self) -> String {
        crate::app::active_hotkey().unwrap_or_else(|| HotkeySpec::default_hotkey().to_string())
    }

    pub(crate) fn start_new_custom_style(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if !self.confirm_discard_if_dirty(
            self.is_custom_style_edit_dirty(cx),
            "discard-custom-style-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return;
        }
        self.inp
            .custom_style_name
            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
        self.inp
            .custom_style_instructions
            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
        self.inp
            .custom_style_name
            .update(cx, |i, cx| i.focus(window, cx));
        self.custom_style_edit = Some(CustomStyleEdit {
            id: None,
            color: CustomStyleColor::Amber,
            name_error: None,
            instructions_error: None,
            initial_name: String::new(),
            initial_instructions: String::new(),
            initial_color: CustomStyleColor::Amber,
        });
        cx.notify();
    }

    pub(crate) fn edit_custom_style(
        &mut self,
        preset: &CustomStyle,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if !self.confirm_discard_if_dirty(
            self.is_custom_style_edit_dirty(cx),
            "discard-custom-style-edit",
            "ui.confirm_discard_edit",
            cx,
        ) {
            return;
        }
        let name = preset.name.clone();
        let instructions = preset.instructions.clone();
        self.inp
            .custom_style_name
            .update(cx, |i, cx| i.set_value(name.clone(), window, cx));
        self.inp
            .custom_style_instructions
            .update(cx, |i, cx| i.set_value(instructions.clone(), window, cx));
        self.inp
            .custom_style_name
            .update(cx, |i, cx| i.focus(window, cx));
        self.custom_style_edit = Some(CustomStyleEdit {
            id: Some(preset.id.clone()),
            color: preset.color,
            name_error: None,
            instructions_error: None,
            initial_name: name,
            initial_instructions: instructions,
            initial_color: preset.color,
        });
        cx.notify();
    }

    pub(crate) fn cancel_custom_style_edit(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let dirty = self.is_custom_style_edit_dirty(cx);
        self.cancel_inline_edit(
            dirty,
            "discard-custom-style-edit",
            |this| this.custom_style_edit = None,
            window,
            cx,
        );
    }

    pub(crate) fn save_custom_style_edit(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.custom_style_edit.as_mut() else {
            return;
        };
        let name_raw = self.inp.custom_style_name.read(cx).value().to_string();
        let instr_raw = self
            .inp
            .custom_style_instructions
            .read(cx)
            .value()
            .to_string();
        let (name, instructions) = match validate_custom_style_input(&name_raw, &instr_raw) {
            Ok(valid) => valid,
            Err((name_err, instr_err)) => {
                edit.name_error = name_err;
                edit.instructions_error = instr_err;
                if name_err.is_some() {
                    self.inp
                        .custom_style_name
                        .update(cx, |i, cx| i.focus(window, cx));
                } else {
                    self.inp
                        .custom_style_instructions
                        .update(cx, |i, cx| i.focus(window, cx));
                }
                cx.notify();
                return;
            }
        };
        let style = CustomStyle {
            id: edit.id.clone().unwrap_or_else(new_id),
            name,
            instructions,
            color: edit.color,
        };
        self.custom_style_edit = None;
        self.st.update(cx, |s, cx| s.upsert_custom_style(style, cx));
        self.refocus(window, cx);
        cx.notify();
    }

    pub(crate) fn apply_terminal_input(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let v = self.inp.terminal.read(cx).value().trim().to_string();
        self.inp
            .terminal
            .update(cx, |i, cx| i.set_value(v.clone(), window, cx));
        self.st.update(cx, |s, cx| {
            s.prefs.external_terminal = v;
            s.save_prefs(cx);
            let msg = s.l().t("ui.external_terminal_saved").to_string();
            s.notify_user(msg, cx);
        });
        cx.notify();
    }

    pub(crate) fn apply_editor_input(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let v = self.inp.editor.read(cx).value().trim().to_string();
        self.inp
            .editor
            .update(cx, |i, cx| i.set_value(v.clone(), window, cx));
        self.st.update(cx, |s, cx| {
            s.prefs.editor = v;
            s.save_prefs(cx);
            let msg = s.l().t("ui.editor_saved").to_string();
            s.notify_user(msg, cx);
        });
        cx.notify();
    }

    pub(crate) fn apply_cli_template_input(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let v = self.inp.cli_template.read(cx).value().trim().to_string();
        self.inp
            .cli_template
            .update(cx, |i, cx| i.set_value(v.clone(), window, cx));
        self.st.update(cx, |s, cx| {
            s.prefs.cli_template = v;
            s.save_prefs(cx);
            let msg = s.l().t("ui.cli_template_saved").to_string();
            s.notify_user(msg, cx);
        });
        cx.notify();
    }

    pub(crate) fn apply_sync_path_input(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let v = self.inp.sync_path.read(cx).value().trim().to_string();
        self.inp
            .sync_path
            .update(cx, |i, cx| i.set_value(v.clone(), window, cx));
        let cleared = v.is_empty();
        self.st.update(cx, |s, cx| {
            s.set_sync_path((!cleared).then_some(v), cx);
            let key = if cleared {
                "ui.sync_file_cleared"
            } else {
                "ui.sync_file_saved"
            };
            let msg = s.l().t(key).to_string();
            s.notify_user(msg, cx);
        });
        cx.notify();
    }

    pub(crate) fn browse_sync_path(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let current = self.inp.sync_path.read(cx).value().trim().to_string();
        let current_path = std::path::PathBuf::from(&current);
        let start_dir = current_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::Path::to_path_buf)
            .or_else(|| std::env::var_os("USERPROFILE").map(std::path::PathBuf::from))
            .unwrap_or_default();
        let suggested = current_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("promptlens-sync.json")
            .to_string();
        let rx = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let path_str = path.to_string_lossy().into_owned();
                let _ = this.update_in(cx, |this, window, cx| {
                    this.inp
                        .sync_path
                        .update(cx, |i, cx| i.set_value(path_str.clone(), window, cx));
                    this.st.update(cx, |s, cx| {
                        s.set_sync_path(Some(path_str), cx);
                        let msg = s.l().t("ui.sync_file_saved").to_string();
                        s.notify_user(msg, cx);
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn clear_sync_path(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.inp
            .sync_path
            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
        self.st.update(cx, |s, cx| {
            s.set_sync_path(None, cx);
            let msg = s.l().t("ui.sync_file_cleared").to_string();
            s.notify_user(msg, cx);
        });
        cx.notify();
    }

    pub(crate) fn apply_paste_ctrl_shift_apps_input(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self.inp.paste_ctrl_shift_apps.read(cx).value().to_string();
        let apps = parse_paste_override_apps(&raw);
        let normalized = format_paste_override_apps(&apps);
        self.inp
            .paste_ctrl_shift_apps
            .update(cx, |i, cx| i.set_value(normalized, window, cx));
        self.st.update(cx, |s, cx| {
            s.prefs.paste_ctrl_shift_apps = apps;
            s.save_prefs(cx);
            let msg = s.l().t("ui.paste_custom_apps_saved").to_string();
            s.notify_user(msg, cx);
        });
        cx.notify();
    }

    pub(crate) fn apply_trigger_blocked_apps_input(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let raw = self.inp.trigger_blocked_apps.read(cx).value().to_string();
        let apps = parse_paste_override_apps(&raw);
        let normalized = format_paste_override_apps(&apps);
        self.inp
            .trigger_blocked_apps
            .update(cx, |i, cx| i.set_value(normalized, window, cx));
        self.st.update(cx, |s, cx| {
            s.prefs.trigger_blocked_apps = apps;
            s.save_prefs(cx);
            let msg = s.l().t("ui.trigger_blocked_apps_saved").to_string();
            s.notify_user(msg, cx);
        });
        cx.notify();
    }

    pub(crate) fn sync_now(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let raw = self.inp.sync_path.read(cx).value().to_string();
        let pending = {
            let saved = self.st.read(cx).settings.sync_file_path.as_deref();
            pending_sync_path_to_apply(&raw, saved)
        };
        if let Some(next_path) = pending {
            let normalized = next_path.clone().unwrap_or_default();
            self.inp
                .sync_path
                .update(cx, |i, cx| i.set_value(normalized, window, cx));
            self.st.update(cx, |s, cx| {
                s.set_sync_path(next_path, cx);
                s.run_sync(SyncAction::Now, true, cx);
            });
            cx.notify();
            return;
        }
        self.st
            .update(cx, |s, cx| s.run_sync(SyncAction::Now, true, cx));
    }

    fn export_sync(&mut self, cx: &mut Context<Self>) {
        let home = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let rx = cx.prompt_for_new_path(&home, Some("promptlens-sync.json"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.st
                        .update(cx, |s, cx| s.run_sync(SyncAction::Export(path), true, cx))
                });
            }
        })
        .detach();
    }

    fn import_sync(&mut self, cx: &mut Context<Self>) {
        self.pick_single_file(cx, |s, path, cx| {
            s.run_sync(SyncAction::Import(path), true, cx)
        });
    }

    /// Liga/desliga o gravador: enquanto ligado, as teclas não chegam aos atalhos do app nem aos
    /// campos; viram a combinação do atalho global.
    fn toggle_recording(&mut self, cx: &mut Context<Self>) {
        if self.hotkey_rec.take().is_some() {
            cx.notify();
            return;
        }
        self.hotkey_status = None;
        let this = cx.entity().downgrade();
        self.hotkey_rec = Some(cx.intercept_keystrokes(move |event, _window, cx| {
            let handled = this
                .update(cx, |this, cx| this.on_record_key(&event.keystroke, cx))
                .unwrap_or(false);
            if handled {
                cx.stop_propagation();
            }
        }));
        cx.notify();
    }

    /// Tecla recebida durante a gravação; `true` quando foi consumida.
    fn on_record_key(&mut self, keystroke: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        if self.hotkey_rec.is_none() {
            return false;
        }
        if self.st.read(cx).tab != Tab::Settings {
            // Saiu da aba com o gravador ligado: solta o teclado.
            self.hotkey_rec = None;
            cx.notify();
            return false;
        }
        let key = keystroke.key.as_str();
        if matches!(
            key,
            "shift"
                | "control"
                | "ctrl"
                | "alt"
                | "platform"
                | "function"
                | "win"
                | "super"
                | "cmd"
        ) {
            return false; // só modificador: espera a tecla
        }
        if key == "escape" {
            self.hotkey_rec = None;
            cx.notify();
            return true;
        }
        let m = &keystroke.modifiers;
        match HotkeySpec::from_capture(m.control, m.alt, m.shift, m.platform, key) {
            Ok(spec) => self.apply_hotkey(spec, cx),
            Err(CaptureError::NeedsModifier) => {
                self.hotkey_status = Some(HotkeyStatus::NeedsModifier)
            }
            Err(CaptureError::UnsupportedKey(key)) => {
                self.hotkey_status = Some(HotkeyStatus::BadKey(key))
            }
        }
        cx.notify();
        true
    }

    /// Registra `spec` como atalho global **agora** (sem reiniciar) e, se o Windows aceitar, salva.
    /// Ocupado por outro programa: o atalho anterior continua valendo e a UI avisa.
    pub fn apply_hotkey(&mut self, spec: HotkeySpec, cx: &mut Context<Self>) {
        self.hotkey_rec = None;
        let wanted = spec.to_string();
        match crate::app::request_rebind(spec) {
            Ok(answer) => cx
                .spawn(async move |this, cx| {
                    let result = match answer.recv().await {
                        Ok(Ok(active)) => Ok(active),
                        Ok(Err(error)) => Err(HotkeyRebindError::Platform(error)),
                        Err(error) => {
                            eprintln!("PromptLens: hotkey rebind channel closed: {error}");
                            Err(HotkeyRebindError::ChannelClosed)
                        }
                    };
                    let _ = this.update(cx, |this, cx| this.finish_hotkey(wanted, result, cx));
                })
                .detach(),
            Err(reason) => {
                eprintln!("PromptLens: hotkey rebind request failed: {reason}");
                self.hotkey_status = Some(HotkeyStatus::Failed(reason));
            }
        }
        cx.notify();
    }

    fn finish_hotkey(
        &mut self,
        wanted: String,
        result: Result<String, HotkeyRebindError>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(active) => {
                self.hotkey_status = Some(HotkeyStatus::Active(active.clone()));
                self.st.update(cx, |s, cx| {
                    s.prefs.hotkey = active;
                    s.save_prefs(cx);
                });
            }
            Err(HotkeyRebindError::Platform(reason)) => {
                eprintln!("PromptLens: hotkey {wanted} rejected: {reason}");
                self.hotkey_status = Some(HotkeyStatus::Taken { wanted, reason });
            }
            Err(error) => {
                eprintln!("PromptLens: hotkey rebind failed: {error}");
                self.hotkey_status = Some(HotkeyStatus::Failed(error));
            }
        }
        cx.notify();
    }
}

/// Linha "Atalho global": gravador, status ao vivo e chips de atalhos prontos.
fn hotkey_row(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let recording = this.hotkey_rec.is_some();
    let active = crate::app::active_hotkey();
    let (status, color) = match (&this.hotkey_status, &active) {
        (Some(HotkeyStatus::Active(a)), _) | (None, Some(a)) => {
            (ui.l.f("ui.hotkey_active", &[("hotkey", a)]), p.success())
        }
        (Some(HotkeyStatus::Taken { wanted, reason }), _) => (
            crate::i18n::format_hotkey_taken(ui.l.lang(), wanted, reason, active.as_deref()),
            p.warning(),
        ),
        (Some(HotkeyStatus::NeedsModifier), _) => {
            (ui.l.t("ui.hotkey_need_modifier").to_string(), p.warning())
        }
        (Some(HotkeyStatus::BadKey(key)), _) => {
            (ui.l.f("ui.hotkey_bad_key", &[("key", key)]), p.warning())
        }
        (Some(HotkeyStatus::Failed(error)), _) => (
            crate::i18n::format_hotkey_failed(ui.l.lang(), error),
            p.danger(),
        ),
        (None, None) => (ui.l.t("ui.hotkey_inactive").to_string(), p.muted()),
    };
    let record_label = if recording {
        ui.l.t("ui.hotkey_recording")
    } else {
        ui.l.t("ui.hotkey_record")
    };
    let record = ui
        .btn_secondary(
            "hotkey-record",
            record_label,
            this.focus.get("hotkey-record", cx),
        )
        .when(recording, |d| {
            d.border_color(p.primary())
                .bg(p.primary_tint())
                .text_color(p.primary())
        })
        .on_activate(cx, |this, _w, cx| this.toggle_recording(cx));
    let chips = PRESET_HOTKEYS.into_iter().map(|preset| {
        let on = active.as_deref() == Some(preset);
        let key = format!("hotkey-chip-{preset}");
        ui.pill(
            gpui::SharedString::from(key.clone()),
            preset,
            on,
            this.focus.get(key, cx),
        )
        .on_activate(cx, move |this, _w, cx| match HotkeySpec::parse(preset) {
            Ok(spec) => this.apply_hotkey(spec, cx),
            Err(error) => {
                eprintln!("PromptLens: preset hotkey parse failed: {error}");
                this.hotkey_status = Some(HotkeyStatus::Failed(HotkeyRebindError::Parse(error)));
            }
        })
    });
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(14.))
        .py(px(10.))
        .child(ui.field_label(ui.l.t("ui.global_hotkey")))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.))
                .child(record)
                .child(ui.micro(status).text_color(color)),
        )
        .child(div().flex().flex_wrap().gap(px(8.)).children(chips))
        .child(ui.micro(ui.l.t("ui.hotkey_note")).text_color(p.muted()))
        .into_any_element()
}

const TIMEOUT_PRESETS: [u64; 4] = [30, 60, 120, 300];

pub(crate) fn parse_timeout_seconds(raw: &str) -> Result<u64, &'static str> {
    raw.trim()
        .parse::<u64>()
        .map(clamp_timeout_seconds)
        .map_err(|_| "ui.timeout_invalid")
}

pub(crate) fn apply_timeout_value(
    raw: &str,
    timeout_error: &mut Option<&'static str>,
) -> Result<u64, &'static str> {
    match parse_timeout_seconds(raw) {
        Ok(secs) => {
            *timeout_error = None;
            Ok(secs)
        }
        Err(key) => {
            *timeout_error = Some(key);
            Err(key)
        }
    }
}

pub(crate) fn clear_timeout_error(timeout_error: &mut Option<&'static str>) -> bool {
    timeout_error.take().is_some()
}

fn timeout_row(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let current = s.settings.timeout_seconds;
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(14.))
        .py(px(10.))
        .child(ui.field_label(ui.l.t("ui.timeout_label")))
        .child(div().flex().flex_wrap().gap(px(8.)).children(
            TIMEOUT_PRESETS.into_iter().enumerate().map(|(i, secs)| {
                ui.pill(
                    ("timeout-preset", i),
                    format!("{secs}s"),
                    current == secs,
                    this.focus.get(format!("timeout-preset:{i}"), cx),
                )
                .on_activate(cx, move |this, window, cx| {
                    let cleared = clear_timeout_error(&mut this.timeout_error);
                    this.inp
                        .timeout_secs
                        .update(cx, |i, cx| i.set_value(secs.to_string(), window, cx));
                    this.st.update(cx, |s, cx| {
                        s.set_timeout_seconds(secs, cx);
                        let msg = s.l().f("ui.timeout_saved", &[("secs", &secs.to_string())]);
                        s.notify_user(msg, cx);
                    });
                    if cleared {
                        cx.notify();
                    }
                })
            }),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().child(framed_input_state(
                    ui,
                    ui.l.t("ui.timeout_label"),
                    &this.inp.timeout_secs,
                    this.timeout_error.is_some(),
                )))
                .child(
                    ui.btn_secondary(
                        "apply-timeout",
                        ui.l.t("ui.apply"),
                        this.focus.get("apply-timeout", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        this.apply_timeout_input(window, cx);
                    }),
                ),
        )
        .when_some(this.timeout_error, |d, key| {
            d.child(ui.field_error(ui.l.t(key)))
        })
        .child(ui.micro(ui.l.t("ui.timeout_hint")).text_color(p.muted()))
        .into_any_element()
}

fn paste_shortcut_row(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let policy = PastePolicy::from_pref(&s.prefs.paste_shortcut);
    let pills = div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .child(
            ui.pill(
                "paste-auto",
                ui.l.t("ui.paste_auto"),
                policy == PastePolicy::Auto,
                this.focus.get("paste-auto", cx),
            )
            .on_activate(cx, |this, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.prefs.paste_shortcut = PastePolicy::Auto.as_pref().into();
                    s.save_prefs(cx);
                })
            }),
        )
        .child(
            ui.pill(
                "paste-v",
                "Ctrl+V",
                policy == PastePolicy::CtrlV,
                this.focus.get("paste-v", cx),
            )
            .on_activate(cx, |this, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.prefs.paste_shortcut = PastePolicy::CtrlV.as_pref().into();
                    s.save_prefs(cx);
                })
            }),
        )
        .child(
            ui.pill(
                "paste-sv",
                "Ctrl+Shift+V",
                policy == PastePolicy::CtrlShiftV,
                this.focus.get("paste-sv", cx),
            )
            .on_activate(cx, |this, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.prefs.paste_shortcut = PastePolicy::CtrlShiftV.as_pref().into();
                    s.save_prefs(cx);
                })
            }),
        );

    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(14.))
        .py(px(10.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.label(ui.l.t("ui.paste_shortcut")))
                .child(pills),
        )
        .child(
            ui.micro(ui.l.t("ui.paste_shortcut_hint"))
                .text_color(p.muted()),
        )
        .when(policy == PastePolicy::Auto, |d| {
            let saved_custom_apps = format_paste_override_apps(&s.prefs.paste_ctrl_shift_apps);
            let custom_apps_dirty = is_text_setting_dirty(
                &this.inp.paste_ctrl_shift_apps.read(cx).value(),
                &saved_custom_apps,
            );
            let apply_focus = this.focus.get("apply-paste-apps", cx);
            let apply_btn = if custom_apps_dirty {
                ui.btn_primary("apply-paste-apps", ui.l.t("ui.apply"), None, apply_focus)
            } else {
                ui.btn_secondary("apply-paste-apps", ui.l.t("ui.apply"), apply_focus)
            }
            .on_activate(cx, |this, window, cx| {
                this.apply_paste_ctrl_shift_apps_input(window, cx);
            });
            let builtin_apps = BUILTIN_CTRL_SHIFT_V_APPS.join(", ");
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(4.))
                    .child(ui.field_label(ui.l.t("ui.paste_custom_apps")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().child(framed_input_state(
                                ui,
                                ui.l.t("ui.paste_custom_apps"),
                                &this.inp.paste_ctrl_shift_apps,
                                false,
                            )))
                            .child(apply_btn),
                    )
                    .child(
                        ui.micro(ui.l.t("ui.paste_custom_apps_hint"))
                            .text_color(p.muted()),
                    )
                    .child(
                        ui.micro(ui.l.f("ui.paste_builtin_apps", &[("apps", &builtin_apps)]))
                            .text_color(p.muted()),
                    ),
            )
        })
        .into_any_element()
}

fn system_trigger_expansion_row(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let p = ui.p;
    let enabled = s.prefs.system_trigger_expansion;
    let undo_backspace = s.prefs.trigger_undo_backspace;
    let saved_blocked = format_paste_override_apps(&s.prefs.trigger_blocked_apps);
    let blocked_dirty = is_text_setting_dirty(
        &this.inp.trigger_blocked_apps.read(cx).value(),
        &saved_blocked,
    );
    let apply_focus = this.focus.get("apply-trigger-blocked-apps", cx);
    let apply_btn = if blocked_dirty {
        ui.btn_primary(
            "apply-trigger-blocked-apps",
            ui.l.t("ui.apply"),
            None,
            apply_focus,
        )
    } else {
        ui.btn_secondary(
            "apply-trigger-blocked-apps",
            ui.l.t("ui.apply"),
            apply_focus,
        )
    }
    .on_activate(cx, |this, window, cx| {
        this.apply_trigger_blocked_apps_input(window, cx);
    });
    let builtin_blocked = BUILTIN_TRIGGER_BLOCKED_APPS.join(", ");

    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(14.))
        .py(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(ui.label(ui.l.t("ui.system_trigger_expansion")))
                .child(
                    ui.toggle(
                        "t-system-trigger-expansion",
                        ui.l.t("ui.system_trigger_expansion"),
                        enabled,
                        this.focus.get("t-system-trigger-expansion", cx),
                    )
                    .on_activate(cx, |this, _w, cx| {
                        this.st.update(cx, |s, cx| {
                            s.prefs.system_trigger_expansion = !s.prefs.system_trigger_expansion;
                            s.save_prefs(cx);
                        })
                    }),
                ),
        )
        .child(
            ui.micro(ui.l.t("ui.system_trigger_expansion_hint"))
                .text_color(p.muted()),
        )
        .when(enabled, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pt(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(ui.label(ui.l.t("ui.trigger_undo_backspace")))
                            .child(
                                ui.toggle(
                                    "t-trigger-undo-backspace",
                                    ui.l.t("ui.trigger_undo_backspace"),
                                    undo_backspace,
                                    this.focus.get("t-trigger-undo-backspace", cx),
                                )
                                .on_activate(cx, |this, _w, cx| {
                                    this.st.update(cx, |s, cx| {
                                        s.prefs.trigger_undo_backspace =
                                            !s.prefs.trigger_undo_backspace;
                                        s.save_prefs(cx);
                                    })
                                }),
                            ),
                    )
                    .child(
                        ui.micro(ui.l.t("ui.trigger_undo_backspace_hint"))
                            .text_color(p.muted()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(4.))
                    .child(ui.field_label(ui.l.t("ui.trigger_blocked_apps")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().child(framed_input_state(
                                ui,
                                ui.l.t("ui.trigger_blocked_apps"),
                                &this.inp.trigger_blocked_apps,
                                false,
                            )))
                            .child(apply_btn),
                    )
                    .child(
                        ui.micro(ui.l.t("ui.trigger_blocked_apps_hint"))
                            .text_color(p.muted()),
                    )
                    .child(
                        ui.micro(ui.l.f(
                            "ui.trigger_builtin_blocked_apps",
                            &[("apps", &builtin_blocked)],
                        ))
                        .text_color(p.muted()),
                    ),
            )
        })
        .into_any_element()
}

pub fn render(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> AnyElement {
    let p = ui.p;
    let theme = s.theme;
    let lang = s.lang;

    let limits: Vec<AnyElement> = vec![timeout_row(this, ui, s, cx)];

    let windows: Vec<AnyElement> = vec![
        hotkey_row(this, ui, cx),
        paste_shortcut_row(this, ui, s, cx),
        system_trigger_expansion_row(this, ui, s, cx),
        toggle_row(
            this,
            ui,
            "t-capture",
            "ui.capture_selection",
            s.prefs.capture_selection,
            |this, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.prefs.capture_selection = !s.prefs.capture_selection;
                    s.save_prefs(cx);
                })
            },
            cx,
        )
        .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-preserve-clipboard",
            "ui.preserve_clipboard",
            s.prefs.preserve_clipboard,
            |this, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.prefs.preserve_clipboard = !s.prefs.preserve_clipboard;
                    s.save_prefs(cx);
                })
            },
            cx,
        )
        .into_any_element(),
        text_row(
            this,
            ui,
            (
                "apply-terminal",
                "ui.external_terminal",
                is_text_setting_dirty(
                    &this.inp.terminal.read(cx).value(),
                    &s.prefs.external_terminal,
                ),
            ),
            &this.inp.terminal,
            None,
            |this, window, cx| this.apply_terminal_input(window, cx),
            cx,
        )
        .into_any_element(),
        text_row(
            this,
            ui,
            (
                "apply-editor",
                "ui.editor",
                is_text_setting_dirty(&this.inp.editor.read(cx).value(), &s.prefs.editor),
            ),
            &this.inp.editor,
            None,
            |this, window, cx| this.apply_editor_input(window, cx),
            cx,
        )
        .into_any_element(),
        text_row(
            this,
            ui,
            (
                "apply-cli-template",
                "ui.cli_template",
                is_text_setting_dirty(
                    &this.inp.cli_template.read(cx).value(),
                    &s.prefs.cli_template,
                ),
            ),
            &this.inp.cli_template,
            Some(ui.l.t("ui.cli_template_note").to_string()),
            |this, window, cx| this.apply_cli_template_input(window, cx),
            cx,
        )
        .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-start",
            "ui.start_windows",
            s.prefs.start_with_windows,
            |this, _w, cx| {
                let on = !this.st.read(cx).prefs.start_with_windows;
                this.st.update(cx, |s, cx| s.set_start_with_windows(on, cx))
            },
            cx,
        )
        .into_any_element(),
    ];

    let mini: Vec<AnyElement> = vec![
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(14.))
            .py(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(240.))
                    .child(ui.body_sm(ui.l.t("ui.mini_hint"))),
            )
            .child(
                ui.btn_secondary(
                    "open-mini-settings",
                    format!("◱  {}", ui.l.t("ui.mini_mode")),
                    this.focus.get("open-mini-settings", cx),
                )
                .flex_none()
                .on_activate(cx, |this, window, cx| this.set_mode(Mode::Mini, window, cx)),
            )
            .into_any_element(),
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .px(px(14.))
            .py(px(10.))
            .child(ui.label(ui.l.t("ui.mini_corner_label")))
            .child(div().flex().flex_wrap().gap(px(8.)).children(
                MiniAnchor::ALL.into_iter().enumerate().map(|(i, anchor)| {
                    ui.pill(
                        ("mini-corner-pill", i),
                        format!("{}  {}", anchor.glyph(), ui.l.t(anchor.label_key())),
                        s.prefs.effective_mini_anchor() == anchor,
                        this.focus.get(format!("mini-corner-pill:{i}"), cx),
                    )
                    .on_activate(cx, move |this, window, cx| {
                        this.set_mini_anchor(anchor, 500, window, cx)
                    })
                }),
            ))
            .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-mini-auto",
            "ui.mini_auto_hide_label",
            s.prefs.mini_auto_hide,
            |this, window, cx| {
                let on = !this.st.read(cx).prefs.mini_auto_hide;
                this.set_mini_auto_hide(on, window, cx)
            },
            cx,
        )
        .into_any_element(),
    ];

    let privacy: Vec<AnyElement> = vec![
        toggle_row(
            this,
            ui,
            "t-mask",
            "ui.mask_secrets",
            s.prefs.mask_secrets,
            |this, _w, cx| {
                let on = !this.st.read(cx).prefs.mask_secrets;
                let prompt = this.composer_text(cx);
                this.st
                    .update(cx, |s, cx| s.set_mask_secrets(on, prompt, cx));
            },
            cx,
        )
        .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-history",
            "ui.save_history",
            s.prefs.save_history,
            |this, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.prefs.save_history = !s.prefs.save_history;
                    s.save_prefs(cx);
                })
            },
            cx,
        )
        .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-env",
            "ui.use_env",
            s.settings.allow_env_keys,
            |this, _w, cx| {
                let on = !this.st.read(cx).settings.allow_env_keys;
                this.st.update(cx, |s, cx| s.set_allow_env_keys(on, cx))
            },
            cx,
        )
        .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-online",
            "ui.online_models",
            s.prefs.online_models,
            |this, _w, cx| {
                this.st.update(cx, |s, cx| {
                    s.prefs.online_models = !s.prefs.online_models;
                    s.save_prefs(cx);
                })
            },
            cx,
        )
        .into_any_element(),
    ];

    let appearance: Vec<AnyElement> = vec![
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(14.))
            .py(px(10.))
            .child(ui.label(ui.l.t("ui.theme_label")))
            .child(
                div().flex().gap(px(8.)).children(
                    [
                        (ThemePref::Dark, "theme-dark", "ui.theme_dark"),
                        (ThemePref::Light, "theme-light", "ui.theme_light"),
                        (ThemePref::System, "theme-system", "ui.theme_system"),
                    ]
                    .into_iter()
                    .map(|(pref, id, key)| {
                        ui.pill(id, ui.l.t(key), theme == pref, this.focus.get(id, cx))
                            .on_activate(cx, move |this, _w, cx| {
                                this.st.update(cx, |s, cx| s.set_theme(pref, cx))
                            })
                    }),
                ),
            )
            .into_any_element(),
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(14.))
            .py(px(10.))
            .child(ui.label(ui.l.t("ui.language")))
            .child(
                div().flex().gap(px(8.)).children(
                    [
                        (Lang::PtBr, "lang-pt", "ui.lang_pt"),
                        (Lang::En, "lang-en", "ui.lang_en"),
                    ]
                    .into_iter()
                    .map(|(l, id, key)| {
                        ui.pill(id, ui.l.t(key), lang == l, this.focus.get(id, cx))
                            .on_activate(cx, move |this, _w, cx| {
                                this.st.update(cx, |s, cx| s.set_lang(l, cx))
                            })
                    }),
                ),
            )
            .into_any_element(),
    ];

    let sync_raw = this.inp.sync_path.read(cx).value().to_string();
    let sync_saved = s.settings.sync_file_path.as_deref();
    let sync_dirty = is_text_setting_dirty(&sync_raw, sync_saved.unwrap_or(""));
    let sync_has_path =
        !sync_raw.trim().is_empty() || sync_saved.is_some_and(|path| !path.trim().is_empty());
    let (can_sync_now, can_sync_transfer) = sync_action_states(
        &sync_raw,
        sync_saved,
        s.settings.sync_scope,
        s.sync_ui.in_flight,
    );
    let sync_apply_focus = this.focus.get("apply-sync", cx);
    let sync_apply_btn = if sync_dirty {
        ui.btn_primary("apply-sync", ui.l.t("ui.apply"), None, sync_apply_focus)
    } else {
        ui.btn_secondary("apply-sync", ui.l.t("ui.apply"), sync_apply_focus)
    }
    .on_activate(cx, |this, window, cx| {
        this.apply_sync_path_input(window, cx)
    });
    let sync_status_el = if s.sync_ui.in_flight {
        ui.micro(ui.l.t("ui.syncing")).text_color(p.text2())
    } else if let Some(err) = &s.sync_ui.last_error {
        ui.micro(ui.l.f("ui.sync_status_error", &[("error", err)]))
            .text_color(p.danger())
    } else if !sync_has_path {
        ui.micro(ui.l.t("ui.sync_status_unconfigured"))
            .text_color(p.muted())
    } else if !s.settings.sync_scope.any() {
        ui.micro(ui.l.t("ui.sync_status_no_scope"))
            .text_color(p.muted())
    } else if let (Some(at), Some(summary)) = (&s.sync_ui.last_synced_at, &s.sync_ui.last_summary) {
        ui.micro(ui.l.f("ui.sync_status_last", &[("at", at), ("summary", summary)]))
            .text_color(p.text2())
    } else {
        ui.micro(ui.l.t("ui.sync_status_ready"))
            .text_color(p.muted())
    };
    let sync_rows: Vec<AnyElement> = vec![
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(14.))
            .py(px(10.))
            .child(ui.field_label(ui.l.t("ui.sync_file")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().child(framed_input_state(
                        ui,
                        ui.l.t("ui.sync_file"),
                        &this.inp.sync_path,
                        false,
                    )))
                    .child(sync_apply_btn)
                    .child(
                        ui.btn_secondary(
                            "sync-browse",
                            ui.l.t("ui.sync_browse"),
                            this.focus.get("sync-browse", cx),
                        )
                        .on_activate(cx, |this, window, cx| this.browse_sync_path(window, cx)),
                    )
                    .when(sync_has_path, |d| {
                        d.child(
                            ui.btn_secondary(
                                "sync-clear",
                                ui.l.t("ui.sync_clear"),
                                this.focus.get("sync-clear", cx),
                            )
                            .on_activate(cx, |this, window, cx| this.clear_sync_path(window, cx)),
                        )
                    }),
            )
            .child(ui.micro(ui.l.t("ui.sync_note")).text_color(p.muted()))
            .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-sync-rules",
            "ui.sync_scope_rules",
            s.settings.sync_scope.rules,
            |this, _w, cx| {
                let mut scope = this.st.read(cx).settings.sync_scope;
                scope.rules = !scope.rules;
                this.st.update(cx, |s, cx| s.set_sync_scope(scope, cx));
            },
            cx,
        )
        .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-sync-structures",
            "ui.sync_scope_structures",
            s.settings.sync_scope.structures,
            |this, _w, cx| {
                let mut scope = this.st.read(cx).settings.sync_scope;
                scope.structures = !scope.structures;
                this.st.update(cx, |s, cx| s.set_sync_scope(scope, cx));
            },
            cx,
        )
        .into_any_element(),
        toggle_row(
            this,
            ui,
            "t-sync-quick",
            "ui.sync_scope_quick",
            s.settings.sync_scope.quick_prompts,
            |this, _w, cx| {
                let mut scope = this.st.read(cx).settings.sync_scope;
                scope.quick_prompts = !scope.quick_prompts;
                this.st.update(cx, |s, cx| s.set_sync_scope(scope, cx));
            },
            cx,
        )
        .into_any_element(),
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(14.))
            .py(px(10.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(
                        ui.btn_primary_state(
                            "sync-now",
                            if s.sync_ui.in_flight {
                                ui.l.t("ui.syncing")
                            } else {
                                ui.l.t("ui.sync_now")
                            },
                            None,
                            can_sync_now,
                            this.focus.get("sync-now", cx),
                        )
                        .when(can_sync_now, |d| {
                            d.on_activate(cx, |this, window, cx| this.sync_now(window, cx))
                        }),
                    )
                    .child(
                        ui.btn_secondary_state(
                            "sync-export",
                            ui.l.t("ui.sync_export"),
                            can_sync_transfer,
                            this.focus.get("sync-export", cx),
                        )
                        .when(can_sync_transfer, |d| {
                            d.on_activate(cx, |this, _w, cx| this.export_sync(cx))
                        }),
                    )
                    .child(
                        ui.btn_secondary_state(
                            "sync-import",
                            ui.l.t("ui.sync_import"),
                            can_sync_transfer,
                            this.focus.get("sync-import", cx),
                        )
                        .when(can_sync_transfer, |d| {
                            d.on_activate(cx, |this, _w, cx| this.import_sync(cx))
                        }),
                    ),
            )
            .child(sync_status_el)
            .into_any_element(),
    ];

    let data_dir = promptlens_core::storage::Storage::default_dir()
        .to_string_lossy()
        .into_owned();

    let render_custom_style_editor = |title: String, edit: &CustomStyleEdit| -> AnyElement {
        let selected_color = edit.color;
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .bg(p.hover())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .w(px(10.))
                            .h(px(10.))
                            .rounded_full()
                            .flex_none()
                            .bg(p.custom_style_color(selected_color)),
                    )
                    .child(ui.label(title)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(ui.field_label(ui.l.t("style.custom_name")))
                    .child(framed_input_state(
                        ui,
                        ui.l.t("style.custom_name"),
                        &this.inp.custom_style_name,
                        edit.name_error.is_some(),
                    ))
                    .when_some(edit.name_error, |d, key| {
                        d.child(ui.field_error(ui.l.t(key)))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(ui.field_label(ui.l.t("style.custom_instructions")))
                    .child(
                        ui.field_frame_state(edit.instructions_error.is_some())
                            .child(crate::widgets::reveal_input(
                                &this.inp.custom_style_instructions,
                            ))
                            .child(
                                Textarea::new(&this.inp.custom_style_instructions)
                                    .appearance(false)
                                    .bordered(false),
                            ),
                    )
                    .when_some(edit.instructions_error, |d, key| {
                        d.child(ui.field_error(ui.l.t(key)))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(ui.micro(ui.l.t("style.custom_color")).text_color(p.muted()))
                            .children(CustomStyleColor::ALL.into_iter().map(|c| {
                                let active = c == selected_color;
                                let swatch_id = format!("custom-style-color-{}", c.as_str());
                                let color_label = ui.l.t(custom_style_color_key(c));
                                div()
                                    .id(gpui::SharedString::from(swatch_id.clone()))
                                    .w(px(20.))
                                    .h(px(20.))
                                    .rounded_full()
                                    .cursor_pointer()
                                    .bg(p.custom_style_color(c))
                                    .border_2()
                                    .border_color(if active { p.text() } else { p.border() })
                                    .focusable_ring(this.focus.get(swatch_id, cx), p)
                                    .tooltip(move |window, cx| {
                                        gpui_component::tooltip::Tooltip::new(color_label.clone())
                                            .build(window, cx)
                                    })
                                    .on_activate(cx, move |this, _w, cx| {
                                        if let Some(e) = &mut this.custom_style_edit {
                                            e.color = c;
                                            cx.notify();
                                        }
                                    })
                            }))
                            .child(
                                ui.micro(ui.l.t(custom_style_color_key(selected_color)))
                                    .text_color(p.muted()),
                            ),
                    )
                    .child(editor_action_buttons(
                        this,
                        ui,
                        "discard-custom-style-edit",
                        "custom-style-cancel",
                        "custom-style-save",
                        ui.l.t("ui.save"),
                        this.focus.get("custom-style-cancel", cx),
                        this.focus.get("custom-style-save", cx),
                        |this, window, cx| this.cancel_custom_style_edit(window, cx),
                        |this, window, cx| this.save_custom_style_edit(window, cx),
                        cx,
                    )),
            )
            .into_any_element()
    };

    let mut custom_style_rows: Vec<AnyElement> = vec![
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(14.))
            .py(px(10.))
            .child(ui.label(ui.l.t("style.custom_section")))
            .child(
                ui.btn_primary(
                    "custom-style-new",
                    ui.l.t("style.custom_new"),
                    None,
                    this.focus.get("custom-style-new", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    this.start_new_custom_style(window, cx)
                }),
            )
            .into_any_element(),
    ];

    if s.settings.custom_styles.is_empty() && this.custom_style_edit.is_none() {
        custom_style_rows.push(
            div()
                .px(px(14.))
                .py(px(12.))
                .child(
                    ui.body_sm(ui.l.t("style.custom_empty"))
                        .text_color(p.muted()),
                )
                .into_any_element(),
        );
    } else {
        for preset in &s.settings.custom_styles {
            if let Some(edit) = &this.custom_style_edit
                && edit.id.as_deref() == Some(preset.id.as_str())
            {
                custom_style_rows.push(render_custom_style_editor(preset.name.clone(), edit));
                continue;
            }
            let preset_for_edit = preset.clone();
            let id_for_delete = preset.id.clone();
            let edit_key = format!("custom-style-edit:{}", preset.id);
            let del_key = format!("custom-style-del:{}", preset.id);
            custom_style_rows.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(14.))
                    .py(px(10.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .w(px(10.))
                                    .h(px(10.))
                                    .rounded_full()
                                    .flex_none()
                                    .bg(p.custom_style_color(preset.color)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .min_w_0()
                                    .flex_1()
                                    .child(ui.label(preset.name.clone()).truncate())
                                    .child(
                                        ui.body_sm(preset.instructions.clone())
                                            .text_color(p.muted())
                                            .truncate(),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .flex_none()
                            .child(
                                ui.btn_ghost(
                                    gpui::SharedString::from(edit_key.clone()),
                                    ui.l.t("style.custom_edit"),
                                    this.focus.get(edit_key, cx),
                                )
                                .on_activate(
                                    cx,
                                    move |this, window, cx| {
                                        this.edit_custom_style(&preset_for_edit, window, cx)
                                    },
                                ),
                            )
                            .child(
                                ui.btn_confirm(
                                    gpui::SharedString::from(del_key.clone()),
                                    ui.l.t("style.custom_delete"),
                                    this.is_armed(&del_key),
                                    this.focus.get(del_key, cx),
                                )
                                .on_activate(
                                    cx,
                                    move |this, _w, cx| {
                                        this.delete_custom_style_confirmed(&id_for_delete, cx);
                                    },
                                ),
                            ),
                    )
                    .into_any_element(),
            );
        }
    }

    if let Some(edit) = &this.custom_style_edit
        && edit.id.is_none()
    {
        custom_style_rows.push(render_custom_style_editor(
            ui.l.t("style.custom_new").to_string(),
            edit,
        ));
    }

    let content = div()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(20.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(ui.headline_lg(ui.l.t("ui.settings_title")))
                .child(ui.body_sm(ui.l.t("ui.settings_sub"))),
        )
        .child(section(ui, "style.custom_section").child(divided(ui, custom_style_rows)))
        .child(section(ui, "ui.sec_limits").child(divided(ui, limits)))
        .child(section(ui, "ui.sec_windows").child(divided(ui, windows)))
        .child(section(ui, "ui.sec_mini").child(divided(ui, mini)))
        .child(section(ui, "ui.sec_sync").child(divided(ui, sync_rows)))
        .child(section(ui, "ui.sec_privacy").child(divided(ui, privacy)))
        .child(section(ui, "ui.sec_appearance").child(divided(ui, appearance)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(ui.field_label(ui.l.t("ui.data_folder")))
                .child(ui.mono(data_dir, 12.).text_color(p.text2()))
                .child(
                    ui.micro(ui.l.t("ui.privacy_footer"))
                        .text_color(p.success()),
                ),
        );
    crate::widgets::reveal_scroll(
        div().id("settings-scroll").flex_1().min_h_0(),
        &this.settings_scroll,
        content,
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{
        apply_timeout_value, clear_timeout_error, is_text_setting_dirty, parse_timeout_seconds,
        pending_sync_path_to_apply, sync_action_states, validate_custom_style_input,
    };
    use crate::i18n::L;
    use crate::state::{MAX_TIMEOUT_SECONDS, MIN_TIMEOUT_SECONDS};
    use promptlens_core::i18n::Lang;

    #[test]
    fn is_text_setting_dirty_compares_trimmed_values() {
        assert!(!is_text_setting_dirty(
            "Windows Terminal",
            "Windows Terminal"
        ));
        assert!(!is_text_setting_dirty(
            "  Windows Terminal  ",
            "Windows Terminal"
        ));
        assert!(!is_text_setting_dirty("   ", ""));
        assert!(is_text_setting_dirty("wt.exe", "Windows Terminal"));
        assert!(is_text_setting_dirty("", "Windows Terminal"));
        assert!(is_text_setting_dirty("  code  ", ""));
    }

    #[test]
    fn pending_sync_path_to_apply_commits_dirty_and_skips_clean() {
        assert_eq!(pending_sync_path_to_apply("", None), None);
        assert_eq!(pending_sync_path_to_apply("   ", None), None);
        assert_eq!(
            pending_sync_path_to_apply(
                r"  C:\OneDrive\sync.json  ",
                Some(r"C:\OneDrive\sync.json"),
            ),
            None
        );
        assert_eq!(
            pending_sync_path_to_apply(r"  C:\OneDrive\sync.json  ", None),
            Some(Some(r"C:\OneDrive\sync.json".to_string()))
        );
        assert_eq!(
            pending_sync_path_to_apply(r"C:\New\sync.json", Some(r"C:\Old\sync.json")),
            Some(Some(r"C:\New\sync.json".to_string()))
        );
        assert_eq!(
            pending_sync_path_to_apply("   ", Some(r"C:\Old\sync.json")),
            Some(None)
        );
    }

    #[test]
    fn sync_action_states_respect_path_scope_and_in_flight() {
        let all = promptlens_core::storage::SyncScope::default();
        let none = promptlens_core::storage::SyncScope {
            rules: false,
            structures: false,
            quick_prompts: false,
        };
        assert_eq!(sync_action_states("", None, all, false), (false, true));
        assert_eq!(
            sync_action_states(r"C:\sync.json", None, all, false),
            (true, true)
        );
        assert_eq!(
            sync_action_states("", Some(r"C:\sync.json"), all, false),
            (true, true)
        );
        assert_eq!(
            sync_action_states(r"C:\sync.json", None, none, false),
            (false, false)
        );
        assert_eq!(
            sync_action_states(r"C:\sync.json", None, all, true),
            (false, false)
        );
    }

    #[test]
    fn settings_save_toast_strings_exist_in_both_languages() {
        let builtin_apps = super::BUILTIN_CTRL_SHIFT_V_APPS.join(", ");
        for lang in [Lang::PtBr, Lang::En] {
            let l = L(lang);
            for key in [
                "ui.external_terminal_saved",
                "ui.editor_saved",
                "ui.cli_template_saved",
                "ui.sync_file_saved",
                "ui.sync_file_cleared",
                "ui.sync_browse",
                "ui.sync_clear",
                "ui.syncing",
                "ui.sync_status_unconfigured",
                "ui.sync_status_no_scope",
                "ui.sync_status_ready",
                "ui.paste_custom_apps_saved",
            ] {
                let text = l.t(key);
                assert_ne!(text.as_ref(), key, "missing translation for {key}");
                assert!(!text.is_empty());
            }

            let builtin_note = l.f("ui.paste_builtin_apps", &[("apps", &builtin_apps)]);
            assert_ne!(builtin_note, "ui.paste_builtin_apps");
            assert!(
                !builtin_note.contains('{') && !builtin_note.contains('}'),
                "unresolved placeholder in ui.paste_builtin_apps for {lang:?}: {builtin_note}"
            );
            for app in super::BUILTIN_CTRL_SHIFT_V_APPS {
                assert!(
                    builtin_note.contains(app),
                    "ui.paste_builtin_apps missing built-in {app} for {lang:?}"
                );
            }

            let placeholder = l.t("ui.paste_custom_apps_placeholder");
            let placeholder_lower = placeholder.to_ascii_lowercase();
            for app in super::BUILTIN_CTRL_SHIFT_V_APPS {
                assert!(
                    !placeholder_lower.contains(&app.to_ascii_lowercase()),
                    "ui.paste_custom_apps_placeholder cites built-in {app} for {lang:?}: {placeholder}"
                );
            }
        }
    }

    #[test]
    fn validate_custom_style_input_rejects_blank_name_or_instructions() {
        assert_eq!(
            validate_custom_style_input("  PR Review  ", "  List risks by severity.  "),
            Ok((
                "PR Review".to_string(),
                "List risks by severity.".to_string()
            ))
        );
        assert_eq!(
            validate_custom_style_input("   ", "Valid instructions"),
            Err((Some("style.custom_name_required"), None))
        );
        assert_eq!(
            validate_custom_style_input("Valid name", " \n\t "),
            Err((None, Some("style.custom_instructions_required")))
        );
        assert_eq!(
            validate_custom_style_input("", ""),
            Err((
                Some("style.custom_name_required"),
                Some("style.custom_instructions_required")
            ))
        );
    }

    #[test]
    fn parse_timeout_seconds_clamps_and_rejects_invalid() {
        assert_eq!(parse_timeout_seconds("0"), Ok(MIN_TIMEOUT_SECONDS));
        assert_eq!(parse_timeout_seconds("30"), Ok(30));
        assert_eq!(parse_timeout_seconds(" 120 "), Ok(120));
        assert_eq!(parse_timeout_seconds("9999"), Ok(MAX_TIMEOUT_SECONDS));
        assert_eq!(parse_timeout_seconds(""), Err("ui.timeout_invalid"));
        assert_eq!(parse_timeout_seconds("abc"), Err("ui.timeout_invalid"));
        assert_eq!(parse_timeout_seconds("-10"), Err("ui.timeout_invalid"));
    }

    #[test]
    fn timeout_error_transitions_across_submit_preset_and_edit() {
        let mut timeout_error = None;

        // Invalid submit sets inline error.
        assert_eq!(
            apply_timeout_value("abc", &mut timeout_error),
            Err("ui.timeout_invalid")
        );
        assert_eq!(timeout_error, Some("ui.timeout_invalid"));

        // Valid submit clears inline error.
        assert_eq!(apply_timeout_value("90", &mut timeout_error), Ok(90));
        assert_eq!(timeout_error, None);

        // Out-of-range numeric submit clamps and clears any prior error.
        timeout_error = Some("ui.timeout_invalid");
        assert_eq!(
            apply_timeout_value("0", &mut timeout_error),
            Ok(MIN_TIMEOUT_SECONDS)
        );
        assert_eq!(timeout_error, None);

        timeout_error = Some("ui.timeout_invalid");
        assert_eq!(
            apply_timeout_value("9999", &mut timeout_error),
            Ok(MAX_TIMEOUT_SECONDS)
        );
        assert_eq!(timeout_error, None);

        // Editing or clicking a preset clears the inline error and reports whether it changed.
        assert_eq!(
            apply_timeout_value("", &mut timeout_error),
            Err("ui.timeout_invalid")
        );
        assert!(clear_timeout_error(&mut timeout_error));
        assert_eq!(timeout_error, None);
        assert!(!clear_timeout_error(&mut timeout_error));
    }

    #[test]
    fn paste_override_apps_round_trip_normalizes_paths_and_duplicates() {
        let apps = super::parse_paste_override_apps(
            r#" C:\Apps\MyTerm.exe , myterm.exe ;  CustomTerm.EXE ,  "#,
        );
        assert_eq!(apps, vec!["MyTerm.exe", "CustomTerm.EXE"]);
        assert_eq!(
            super::format_paste_override_apps(&apps),
            "MyTerm.exe, CustomTerm.EXE"
        );
        assert_eq!(
            super::PastePolicy::Auto.resolve(Some("MYTERM.EXE"), &apps),
            promptlens_platform::traits::PasteMode::CtrlShiftV
        );
        assert_eq!(
            super::PastePolicy::CtrlV.resolve(Some("MYTERM.EXE"), &apps),
            promptlens_platform::traits::PasteMode::CtrlV
        );
    }

    #[test]
    fn paste_custom_apps_dirty_check_tracks_formatted_saved_list() {
        let saved = vec!["myterm.exe".to_string(), "cmder.exe".to_string()];
        let formatted = super::format_paste_override_apps(&saved);
        assert!(!is_text_setting_dirty(&formatted, &formatted));
        assert!(!is_text_setting_dirty(
            "  myterm.exe, cmder.exe  ",
            &formatted
        ));
        assert!(is_text_setting_dirty("myterm.exe", &formatted));
        assert!(is_text_setting_dirty("", &formatted));
        assert!(!is_text_setting_dirty(
            "   ",
            &super::format_paste_override_apps(&[])
        ));
        assert!(is_text_setting_dirty(
            "cmder.exe",
            &super::format_paste_override_apps(&[])
        ));
    }
}
