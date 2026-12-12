//! Peças visuais compartilhadas (pills, botões, keycaps, toggles...) feitas só com os tokens do
//! `theme.rs`. Nada aqui usa cor fora da paleta nem texto abaixo de `11px`.

use crate::i18n::L;
use crate::theme::{
    Fonts, Palette, RADIUS_FULL, RADIUS_MD, RADIUS_SM, TEXT_BODY, TEXT_MICRO, TEXT_SMALL,
};
use gpui::{
    App, BoxShadow, ClickEvent, Context, Div, FocusHandle, FontWeight, KeyDownEvent, ParentElement,
    Rgba, SharedString, Stateful, Styled, Window, div, point, prelude::*, px,
};
use std::rc::Rc;

/// Anel de foco tangerina (`p.primary()`) sem deslocar o layout.
pub fn focus_ring(p: &'static Palette) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: p.primary().into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.5),
        inset: false,
    }]
}

/// Anel de foco para botões primários (fundo `p.primary()`): separador + anel tangerina externo.
pub fn focus_ring_primary(p: &'static Palette) -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: p.surface().into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: false,
        },
        BoxShadow {
            color: p.primary().into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(2.5),
            inset: false,
        },
    ]
}

/// Índice do próximo item ao ciclar `Tab` / `Shift+Tab` dentro de um modal.
pub fn next_tab_index(current: Option<usize>, len: usize, shift: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(match (current, shift) {
        (Some(i), false) => (i + 1) % len,
        (Some(i), true) => (i + len - 1) % len,
        (None, false) => 0,
        (None, true) => len - 1,
    })
}

/// Mantém `Tab` e `Shift+Tab` presos na lista ordenada de controles de um modal.
pub fn trap_modal_tab(handles: &[FocusHandle], shift: bool, window: &mut Window, cx: &mut App) {
    let current = handles.iter().position(|h| h.is_focused(window));
    if let Some(next) = next_tab_index(current, handles.len(), shift) {
        handles[next].focus(window, cx);
    }
}

fn is_activate_key(event: &KeyDownEvent) -> bool {
    !event.keystroke.modifiers.control
        && !event.keystroke.modifiers.alt
        && !event.keystroke.modifiers.platform
        && matches!(event.keystroke.key.as_str(), "enter" | "space")
}

/// Extensões de foco e ativação por teclado (`Enter`/`Space`) para controles `Stateful<Div>`.
pub trait KeyboardControl: Sized {
    /// Registra o `FocusHandle` como `tab_stop(true)` e desenha o anel tangerina ao focar.
    fn focusable_ring(self, focus: FocusHandle, p: &'static Palette) -> Self;

    /// Variante para botões com fundo `p.primary()`.
    fn focusable_primary_ring(self, focus: FocusHandle, p: &'static Palette) -> Self;

    /// Dispara no clique do mouse e ao pressionar `Enter` ou `Space` enquanto focado.
    fn on_activate<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self;

    /// Como `on_activate`, mas informa se `Shift` estava pressionado.
    fn on_activate_shift<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, bool, &mut Window, &mut Context<V>) + 'static,
    ) -> Self;
}

impl KeyboardControl for Stateful<Div> {
    fn focusable_ring(self, focus: FocusHandle, p: &'static Palette) -> Self {
        let focus = focus.tab_stop(true);
        self.track_focus(&focus)
            .focus(move |s| s.border_color(p.primary()).shadow(focus_ring(p)))
    }

    fn focusable_primary_ring(self, focus: FocusHandle, p: &'static Palette) -> Self {
        let focus = focus.tab_stop(true);
        self.track_focus(&focus)
            .focus(move |s| s.shadow(focus_ring_primary(p)))
    }

    fn on_activate<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let handler = Rc::new(handler);
        let on_click_fn = handler.clone();
        self.on_click(cx.listener(move |this, _, window, cx| on_click_fn(this, window, cx)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if is_activate_key(event) {
                    cx.stop_propagation();
                    handler(this, window, cx);
                }
            }))
    }

    fn on_activate_shift<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, bool, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let handler = Rc::new(handler);
        let on_click_fn = handler.clone();
        self.on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
            on_click_fn(this, ev.modifiers().shift, window, cx)
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            if is_activate_key(event) {
                cx.stop_propagation();
                handler(this, event.keystroke.modifiers.shift, window, cx);
            }
        }))
    }
}

/// Tudo o que as views precisam para desenhar: paleta, fontes e idioma.
#[derive(Clone)]
pub struct Ui {
    pub p: &'static Palette,
    pub fonts: Fonts,
    pub l: L,
}

impl Ui {
    pub fn text(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_BODY))
            .line_height(px(20.))
            .text_color(self.p.text())
            .child(s.into())
    }

    pub fn body_sm(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_SMALL))
            .line_height(px(18.))
            .text_color(self.p.text2())
            .child(s.into())
    }

    /// `label-md`: 12px / 500.
    pub fn label(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.p.text2())
            .child(s.into())
    }

    /// `label-sm`: 11px / 500 (piso tipográfico).
    pub fn micro(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_MICRO))
            .line_height(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.p.text2())
            .child(s.into())
    }

    pub fn title_md(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_BODY))
            .line_height(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.p.text())
            .child(s.into())
    }

    pub fn headline_md(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(15.))
            .line_height(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.p.text())
            .child(s.into())
    }

    pub fn headline_lg(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(18.))
            .line_height(px(24.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.p.text())
            .child(s.into())
    }

    /// `mono-md`/`mono-sm`: caminhos, contadores e código.
    pub fn mono(&self, s: impl Into<SharedString>, size: f32) -> Div {
        div()
            .font_family(self.fonts.mono.clone())
            .text_size(px(size.max(TEXT_MICRO)))
            .line_height(px(size.max(TEXT_MICRO) + 6.))
            .text_color(self.p.text())
            .child(s.into())
    }

    /// Keycap (`Ctrl+Enter`, `Esc`...).
    pub fn kbd(&self, s: impl Into<SharedString>) -> Div {
        div()
            .px(px(6.))
            .py(px(1.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(self.p.border())
            .bg(self.p.hover())
            .font_family(self.fonts.mono.clone())
            .text_size(px(TEXT_MICRO))
            .line_height(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.p.text2())
            .child(s.into())
    }

    /// Cartão `10px` com hairline `1px`.
    pub fn card(&self) -> Div {
        div()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(self.p.border())
            .bg(self.p.card())
    }

    pub fn divider(&self) -> Div {
        div().h(px(1.)).w_full().bg(self.p.border())
    }

    /// Pill de modo rápido; ativa usa o tint do acento.
    pub fn pill(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        active: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .px(px(12.))
            .py(px(5.))
            .rounded(px(RADIUS_FULL))
            .border_1()
            .cursor_pointer()
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .when(active, |d| {
                d.bg(p.primary_tint())
                    .border_color(p.primary())
                    .text_color(p.primary())
            })
            .when(!active, |d| {
                d.border_color(p.border())
                    .text_color(p.text2())
                    .hover(|s| s.bg(p.hover()).text_color(p.text()))
            })
            .focusable_ring(focus, p)
            .child(label.into())
    }

    /// Chip de contexto com caixa de seleção (`✓ AGENTS.md`).
    pub fn check_chip(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        checked: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .cursor_pointer()
            .when(checked, |d| d.border_color(p.border()).bg(p.card()))
            .when(!checked, |d| d.border_color(p.border()).bg(p.surface()))
            .hover(|s| s.bg(p.hover()))
            .focusable_ring(focus, p)
            .child(self.checkbox_mark(checked))
            .child(
                self.mono(label, TEXT_MICRO)
                    .text_color(if checked { p.text() } else { p.muted() })
                    .when(!checked, |d| d.line_through()),
            )
    }

    pub fn checkbox_mark(&self, checked: bool) -> Div {
        let p = self.p;
        div()
            .size(px(14.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .text_size(px(TEXT_MICRO))
            .line_height(px(12.))
            .when(checked, |d| {
                d.bg(p.primary())
                    .border_color(p.primary())
                    .text_color(p.on_primary())
                    .child("✓")
            })
            .when(!checked, |d| d.border_color(p.border()))
    }

    pub fn btn_primary(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        key: Option<&str>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .py(px(7.))
            .rounded(px(RADIUS_SM))
            .bg(p.primary())
            .cursor_pointer()
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.on_primary())
            .hover(|s| s.opacity(0.9))
            .focusable_primary_ring(focus, p)
            .child(label.into())
            .when_some(key.map(str::to_string), |d, key| {
                d.child(
                    div()
                        .px(px(5.))
                        .rounded(px(4.))
                        .bg(p.alpha(p.on_primary, 0x26))
                        .font_family(self.fonts.mono.clone())
                        .text_size(px(TEXT_MICRO))
                        .line_height(px(14.))
                        .child(key),
                )
            })
    }

    pub fn btn_secondary(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(p.border())
            .bg(p.card())
            .cursor_pointer()
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text())
            .hover(|s| s.bg(p.hover()))
            .focusable_ring(focus, p)
            .child(label.into())
    }

    pub fn btn_ghost(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        self.ghost_base(id, label, focus)
            .hover(|s| s.bg(p.hover()).text_color(p.text()))
    }

    fn ghost_base(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.text2())
            .focusable_ring(focus, p)
            .child(label.into())
    }

    /// Trava de 2 cliques (D13): desarmado é um `btn_danger`; armado (1º clique dado) fica com
    /// fundo vermelho e pede a confirmação. Quem chama decide o estado com `PromptLens::confirm_click`.
    pub fn btn_confirm(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        armed: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        if !armed {
            return self.btn_danger(id, label, focus);
        }
        self.ghost_base(id, self.l.t("ui.confirm_again"), focus)
            .bg(p.danger())
            .text_color(p.on_semantic())
            .hover(move |s| s.bg(p.danger()).text_color(p.on_semantic()))
    }

    pub fn btn_danger(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        self.ghost_base(id, label, focus)
            .text_color(p.danger())
            .hover(move |s| s.bg(p.danger_tint()).text_color(p.danger()))
    }

    /// Interruptor (`Switch`) de `36×20`.
    pub fn toggle(
        &self,
        id: impl Into<gpui::ElementId>,
        on: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .w(px(36.))
            .h(px(20.))
            .rounded(px(RADIUS_FULL))
            .border_1()
            .cursor_pointer()
            .flex()
            .items_center()
            .px(px(2.))
            .when(on, |d| {
                d.bg(p.primary()).border_color(p.primary()).justify_end()
            })
            .when(!on, |d| {
                d.bg(p.hover()).border_color(p.border()).justify_start()
            })
            .focusable_ring(focus, p)
            .child(div().size(px(14.)).rounded(px(RADIUS_FULL)).bg(if on {
                p.on_primary()
            } else {
                p.text2()
            }))
    }

    /// Linha de menu/lista (hover e seleção com o tint do acento).
    pub fn menu_row(
        &self,
        id: impl Into<gpui::ElementId>,
        active: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(RADIUS_SM))
            .cursor_pointer()
            .when(active, |d| d.bg(p.primary_tint()))
            .hover(|s| s.bg(p.hover()))
            .focusable_ring(focus, p)
    }

    /// Selo com ponto colorido (`● Melhorado em 1.3s`).
    pub fn status_badge(&self, color: Rgba, tint: Rgba, text: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(RADIUS_FULL))
            .bg(tint)
            .child(div().size(px(6.)).rounded(px(RADIUS_FULL)).bg(color))
            .child(
                div()
                    .text_size(px(TEXT_MICRO))
                    .line_height(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color)
                    .child(text.into()),
            )
    }

    /// Popover/menu elevado: hairline, anel do acento e sombra suave.
    pub fn popover_surface(&self) -> Div {
        div()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(self.p.primary_ring())
            .bg(self.p.card())
            .shadow_lg()
            .occlude()
    }

    pub fn scroll_hint(&self) -> Div {
        self.micro(self.l.t("ui.scroll_more"))
            .text_color(self.p.muted())
    }

    pub fn field_label(&self, s: impl Into<SharedString>) -> Div {
        self.label(s).pb(px(4.))
    }

    /// Campo de texto com hairline (envolve um `Input`/`Textarea` do gpui-component).
    pub fn field_frame(&self) -> Div {
        div()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(self.p.border())
            .bg(self.p.card())
            .px(px(8.))
            .py(px(4.))
    }
}

#[cfg(test)]
mod tests {
    use super::next_tab_index;

    #[test]
    fn modal_tab_cycles_forward_and_backward_with_wraparound() {
        assert_eq!(next_tab_index(None, 0, false), None);
        assert_eq!(next_tab_index(None, 3, false), Some(0));
        assert_eq!(next_tab_index(None, 3, true), Some(2));
        assert_eq!(next_tab_index(Some(0), 3, false), Some(1));
        assert_eq!(next_tab_index(Some(2), 3, false), Some(0));
        assert_eq!(next_tab_index(Some(0), 3, true), Some(2));
        assert_eq!(next_tab_index(Some(2), 3, true), Some(1));
    }
}
