use super::platform::*;
use super::types::*;
use super::window::*;
use super::*;
use crate::i18n::L;
use crate::state::{Mode, Phase, Tab};
use crate::theme::{self, FLOATING_SIZE};
use crate::windows::{floating, mini, workbench};
use gpui::{
    AnyElement, App, Context, FocusHandle, Focusable, IntoElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, point, px, size,
};

impl PromptLens {
    // ---------------------------------------------------------------------------------------
    // Teclado dos popovers (o foco fica no `overlay_focus` enquanto um popover está aberto)
    // ---------------------------------------------------------------------------------------

    pub fn on_overlay_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pop) = self.pop else { return };
        let key = event.keystroke.key.as_str();
        let no_mods = !event.keystroke.modifiers.control
            && !event.keystroke.modifiers.alt
            && !event.keystroke.modifiers.platform;
        if pop == Pop::Style && !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt
        {
            if key == "backspace" {
                self.style_query.pop();
                self.pop_sel = 0;
                cx.stop_propagation();
            } else if key == "space" {
                self.style_query.push(' ');
                self.pop_sel = 0;
                cx.stop_propagation();
            } else if key.chars().count() == 1 && key.chars().all(char::is_alphanumeric) {
                self.style_query.push_str(key);
                self.pop_sel = 0;
                cx.stop_propagation();
            }
        }
        let count = crate::views::shared::pop_len(self, pop, cx);
        if count > 0 && self.pop_sel >= count {
            self.pop_sel = 0;
        }
        match key {
            "down" if count > 0 && no_mods => {
                self.pop_sel = (self.pop_sel + 1) % count;
                self.focus_pop_container(pop, window, cx);
                cx.stop_propagation();
            }
            "up" if count > 0 && no_mods => {
                self.pop_sel = (self.pop_sel + count - 1) % count;
                self.focus_pop_container(pop, window, cx);
                cx.stop_propagation();
            }
            "enter"
                if no_mods
                    && should_capture_popover_enter(
                        pop,
                        self.overlay_focus.is_focused(window),
                        self.inp
                            .project_filter
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                        self.inp
                            .pin_file_query
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                        self.inp
                            .quick_search
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                    ) =>
            {
                cx.stop_propagation();
                if count > 0 {
                    crate::views::shared::pop_apply_with_shift(
                        self,
                        pop,
                        self.pop_sel,
                        event.keystroke.modifiers.shift,
                        window,
                        cx,
                    );
                }
            }
            "1" | "2" | "3" | "4" | "5" if pop == Pop::Level && no_mods => {
                let index = key.parse::<usize>().unwrap_or(1) - 1;
                cx.stop_propagation();
                crate::views::shared::pop_apply(self, pop, index, window, cx);
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"
                if matches!(pop, Pop::Cli | Pop::Model) && no_mods =>
            {
                let index = key.parse::<usize>().unwrap_or(1) - 1;
                let max = match pop {
                    Pop::Cli => self.st.read(cx).clis.len(),
                    Pop::Model => self.st.read(cx).profiles.len(),
                    _ => 0,
                };
                if index < max {
                    cx.stop_propagation();
                    crate::views::shared::pop_apply(self, pop, index, window, cx);
                }
            }
            "escape" => {
                cx.stop_propagation();
                self.close_pop(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

/// Tolerância vertical em px para considerar o streaming colado ao final.
const STREAM_FOLLOW_THRESHOLD: f32 = 16.0;

/// Reconcilia o estado de auto-follow do streaming com as métricas atuais do `ScrollHandle`.
///
/// Retorna `(novo_auto_follow, novo_offset_y_opcional)`. No GPUI, `max_offset().y >= 0` e rolar
/// para baixo torna `offset().y` negativo até `-max_offset().y`.
pub(crate) fn reconcile_stream_follow(
    auto_follow: bool,
    max_offset_y: f32,
    offset_y: f32,
    prev_offset_y: f32,
) -> (bool, Option<f32>) {
    let distance_from_bottom = max_offset_y + offset_y;
    if auto_follow {
        if offset_y > prev_offset_y + 1.0 && distance_from_bottom > STREAM_FOLLOW_THRESHOLD {
            (false, None)
        } else if max_offset_y > 0.0 && distance_from_bottom > 1.0 {
            (true, Some(-max_offset_y))
        } else {
            (true, None)
        }
    } else if max_offset_y > 1.0 && distance_from_bottom <= STREAM_FOLLOW_THRESHOLD {
        (true, None)
    } else {
        (false, None)
    }
}

impl Focusable for PromptLens {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for PromptLens {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame();
        let ui = self.ui(window, cx);
        let (mode, notice, target_floating_h, result_changed, stream_info) = {
            let s = self.st.read(cx);
            let current_result = s.result.as_ref().map(|r| r.text.as_str());
            let changed = if current_result != self.last_result_text.as_deref() {
                self.last_result_text = current_result.map(str::to_string);
                self.result_scroll.set_offset(point(px(0.), px(0.)));
                true
            } else {
                false
            };
            let stream_info = (s.phase == Phase::Calling)
                .then(|| s.stream.as_ref().map(|st| (s.enhance_gen, st.text.len())))
                .flatten();
            (
                s.mode,
                s.notice.clone(),
                (s.mode == Mode::Floating).then(|| floating_height(s, self.composer_lines(cx))),
                changed,
                stream_info,
            )
        };
        let mut schedule_next_frame = false;
        if let Some((stream_gen, stream_len)) = stream_info {
            if stream_gen != self.last_stream_gen || stream_len < self.last_stream_len {
                self.last_stream_gen = stream_gen;
                self.last_stream_len = stream_len;
                self.stream_auto_follow = true;
                self.stream_scroll.set_offset(point(px(0.), px(0.)));
                self.last_stream_scroll_y = 0.0;
                if stream_len > 0 {
                    schedule_next_frame = true;
                }
            } else {
                let text_grew = stream_len > self.last_stream_len;
                self.last_stream_len = stream_len;
                let max_y = f32::from(self.stream_scroll.max_offset().y);
                let offset_y = f32::from(self.stream_scroll.offset().y);
                let (next_follow, target_y) = reconcile_stream_follow(
                    self.stream_auto_follow,
                    max_y,
                    offset_y,
                    self.last_stream_scroll_y,
                );
                self.stream_auto_follow = next_follow;
                if let Some(y) = target_y {
                    self.stream_scroll.set_offset(point(px(0.), px(y)));
                    self.last_stream_scroll_y = y;
                } else {
                    self.last_stream_scroll_y = offset_y;
                }
                if text_grew && self.stream_auto_follow {
                    schedule_next_frame = true;
                }
            }
        } else {
            self.stream_auto_follow = true;
            self.last_stream_len = 0;
            self.last_stream_scroll_y = 0.0;
        }
        let bounds = window.bounds().size;
        let layout_key = (
            mode,
            self.editing_draft,
            f32::from(bounds.width).round() as i32,
            f32::from(bounds.height).round() as i32,
        );
        if result_changed
            || schedule_next_frame
            || self.result_scroll_layout_key != Some(layout_key)
        {
            self.result_scroll_layout_key = Some(layout_key);
            let view_id = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(view_id));
        }
        if let Some(h) = target_floating_h
            && (h - self.last_floating_height).abs() >= 1.0
        {
            self.last_floating_height = h;
            window.resize(size(px(FLOATING_SIZE.0), px(h)));
        }
        // No Windows o GPUI não emite `MouseExited` ao sair da janela, então `on_hover(false)` não
        // dispara; `WM_MOUSELEAVE` só atualiza `is_window_hovered` e redesenha.
        if mode == Mode::Mini {
            let hovered = window.is_window_hovered();
            if hovered != self.mini_hovered {
                self.on_mini_hover(hovered, window, cx);
            }
        }
        let p = ui.p;
        let body: AnyElement = match mode {
            Mode::Floating => floating::render(self, &ui, window, cx),
            Mode::Workbench => workbench::render(self, &ui, window, cx),
            Mode::Mini => mini::render(self, &ui, window, cx),
        };
        let quick_form = crate::views::quick::form_overlay(self, &ui, window.viewport_size(), cx);
        self.focus.prune();
        div()
            .id("promptlens-root")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(p.surface())
            .text_color(p.text())
            .font_family(self.fonts.ui.clone())
            .text_size(px(theme::TEXT_BODY))
            .key_context("PromptLens")
            .track_focus(&self.root_focus)
            .capture_action(cx.listener(|this, _: &CloseToTray, window, cx| {
                if this.focus_scope(cx) != FocusScope::HotkeyRecorder {
                    this.on_escape(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &PasteToPrevious, window, cx| {
                let (mode, tab) = {
                    let s = this.st.read(cx);
                    (s.mode, s.tab)
                };
                if can_paste_to_previous(this.focus_scope(cx), mode, tab) {
                    this.paste_back(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleSkills, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Skills, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleProjects, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Projects, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleQuickPrompts, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    if this.st.read(cx).mini_collapsed {
                        this.mini_expand(window, cx);
                    }
                    this.open_pop(Pop::QuickPrompts, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleStyles, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Style, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleLevel, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Level, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &AddFolder, window, cx| {
                if this.focus_scope(cx).allows_window_shortcuts() {
                    this.pick_folder(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &OpenTerminal, _window, cx| {
                if !this.focus_scope(cx).allows_window_shortcuts() {
                    return;
                }
                if this.confirm_click("cli-key", cx) {
                    this.launch_cli(None, cx);
                } else {
                    let text = L(this.st.read(cx).lang)
                        .t("ui.confirm_launch_key")
                        .to_string();
                    this.st.update(cx, |s, cx| s.notify_user(text, cx));
                }
            }))
            .capture_action(cx.listener(|this, _: &ToggleMode, window, cx| {
                if this.focus_scope(cx).allows_window_shortcuts() {
                    this.toggle_mode(window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &RetryEnhance, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    let s = this.st.read(cx);
                    if s.phase.busy() {
                        return;
                    }
                    let has_visible = s.has_visible_result();
                    if has_visible {
                        this.regenerate(cx);
                    } else {
                        this.enhance(window, cx);
                    }
                }
            }))
            .capture_action(cx.listener(|this, _: &SwitchModel, window, cx| {
                if !matches!(
                    this.focus_scope(cx),
                    FocusScope::HotkeyRecorder | FocusScope::QuickForm | FocusScope::ProviderModal
                ) {
                    this.open_pop(Pop::Model, window, cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &Slot1, window, cx| {
                this.run_slot_shortcut(1, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot2, window, cx| {
                this.run_slot_shortcut(2, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot3, window, cx| {
                this.run_slot_shortcut(3, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot4, window, cx| {
                this.run_slot_shortcut(4, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot5, window, cx| {
                this.run_slot_shortcut(5, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot6, window, cx| {
                this.run_slot_shortcut(6, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot7, window, cx| {
                this.run_slot_shortcut(7, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Slot8, window, cx| {
                this.run_slot_shortcut(8, false, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend1, window, cx| {
                this.run_slot_shortcut(1, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend2, window, cx| {
                this.run_slot_shortcut(2, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend3, window, cx| {
                this.run_slot_shortcut(3, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend4, window, cx| {
                this.run_slot_shortcut(4, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend5, window, cx| {
                this.run_slot_shortcut(5, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend6, window, cx| {
                this.run_slot_shortcut(6, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend7, window, cx| {
                this.run_slot_shortcut(7, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &SlotAppend8, window, cx| {
                this.run_slot_shortcut(8, true, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab1, window, cx| {
                this.switch_workbench_tab(Tab::Improve, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab2, window, cx| {
                this.switch_workbench_tab(Tab::Quick, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab3, window, cx| {
                this.switch_workbench_tab(Tab::Models, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab4, window, cx| {
                this.switch_workbench_tab(Tab::Rules, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab5, window, cx| {
                this.switch_workbench_tab(Tab::History, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &Tab6, window, cx| {
                this.switch_workbench_tab(Tab::Settings, window, cx)
            }))
            .child(body)
            .children(quick_form)
            .when_some(notice, |root, text| {
                root.child(
                    div()
                        .absolute()
                        .bottom(px(14.))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .max_w(px(560.))
                                .px(px(12.))
                                .py(px(7.))
                                .rounded(px(theme::RADIUS_SM))
                                .border_1()
                                .border_color(p.border())
                                .bg(p.card())
                                .shadow_lg()
                                .text_size(px(theme::TEXT_SMALL))
                                .text_color(p.text())
                                .child(text),
                        ),
                )
            })
    }
}
