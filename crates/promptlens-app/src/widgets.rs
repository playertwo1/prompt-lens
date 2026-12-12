//! Peças visuais compartilhadas (pills, botões, keycaps, toggles...) feitas só com os tokens do
//! `theme.rs`. Nada aqui usa cor fora da paleta nem texto abaixo de `11px`.

use crate::i18n::L;
use crate::theme::{
    Fonts, Palette, RADIUS_FULL, RADIUS_MD, RADIUS_SM, TEXT_BODY, TEXT_MICRO, TEXT_SMALL,
};
use gpui::{
    Div, FontWeight, ParentElement, Rgba, SharedString, Stateful, Styled, div, prelude::*, px,
};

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

    /// Torna um controle navegável por `Tab`/`Shift+Tab` com anel de foco tangerina (`2px`).
    pub fn focusable(&self, el: Stateful<Div>) -> Stateful<Div> {
        let ring = self.p.primary();
        el.tab_index(0)
            .tab_stop(true)
            .focus_visible(move |s| s.border_2().border_color(ring))
    }

    /// Pill de modo rápido; ativa usa o tint do acento.
    pub fn pill(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        active: bool,
    ) -> Stateful<Div> {
        let p = self.p;
        self.focusable(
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
                .child(label.into()),
        )
    }

    /// Chip de contexto com caixa de seleção (`✓ AGENTS.md`).
    pub fn check_chip(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        checked: bool,
    ) -> Stateful<Div> {
        let p = self.p;
        self.focusable(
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
                .child(self.checkbox_mark(checked))
                .child(
                    self.mono(label, TEXT_MICRO)
                        .text_color(if checked { p.text() } else { p.muted() })
                        .when(!checked, |d| d.line_through()),
                ),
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
    ) -> Stateful<Div> {
        let p = self.p;
        self.focusable(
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
                }),
        )
    }

    pub fn btn_secondary(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let p = self.p;
        self.focusable(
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
                .child(label.into()),
        )
    }

    pub fn btn_ghost(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let p = self.p;
        self.ghost_base(id, label)
            .hover(|s| s.bg(p.hover()).text_color(p.text()))
    }

    fn ghost_base(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let p = self.p;
        self.focusable(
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
                .child(label.into()),
        )
    }

    /// Trava de 2 cliques (D13): desarmado é um `btn_danger`; armado (1º clique dado) fica com
    /// fundo vermelho e pede a confirmação. Quem chama decide o estado com `PromptLens::confirm_click`.
    pub fn btn_confirm(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        armed: bool,
    ) -> Stateful<Div> {
        let p = self.p;
        if !armed {
            return self.btn_danger(id, label);
        }
        self.ghost_base(id, self.l.t("ui.confirm_again"))
            .bg(p.danger())
            .text_color(p.on_semantic())
            .hover(move |s| s.bg(p.danger()).text_color(p.on_semantic()))
    }

    pub fn btn_danger(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let p = self.p;
        self.ghost_base(id, label)
            .text_color(p.danger())
            .hover(move |s| s.bg(p.danger_tint()).text_color(p.danger()))
    }

    /// Interruptor (`Switch`) de `36×20`.
    pub fn toggle(&self, id: impl Into<gpui::ElementId>, on: bool) -> Stateful<Div> {
        let p = self.p;
        self.focusable(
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
                .child(div().size(px(14.)).rounded(px(RADIUS_FULL)).bg(if on {
                    p.on_primary()
                } else {
                    p.text2()
                })),
        )
    }

    /// Linha de menu/lista (hover e seleção com o tint do acento).
    pub fn menu_row(&self, id: impl Into<gpui::ElementId>, active: bool) -> Stateful<Div> {
        let p = self.p;
        self.focusable(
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
                .hover(|s| s.bg(p.hover())),
        )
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
        self.field_frame_invalid(false)
    }

    /// Campo de texto com estado de erro inline (borda e tint `danger`).
    pub fn field_frame_invalid(&self, invalid: bool) -> Div {
        let p = self.p;
        div()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if invalid { p.danger() } else { p.border() })
            .bg(if invalid { p.danger_tint() } else { p.card() })
            .px(px(8.))
            .py(px(4.))
    }

    /// Mensagem curta de erro inline abaixo do campo (`11px`, cor `danger`).
    pub fn field_error(&self, message: impl Into<SharedString>) -> Div {
        self.micro(message).pt(px(3.)).text_color(self.p.danger())
    }
}
