//! Área **Skills**: catálogo, importação e uso na conversa.

use super::area;
use crate::app::PromptLens;
use crate::i18n::L;
use crate::state::AppState;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, ParentElement, Styled, Subscription, Window, div, px};

/// Campos e escolhas de tela.
pub struct View {}

impl View {
    pub fn new(_window: &mut Window, _cx: &mut Context<PromptLens>, _l: L) -> Self {
        Self {}
    }

    pub fn subscribe(
        &self,
        _window: &mut Window,
        _cx: &mut Context<PromptLens>,
    ) -> Vec<Subscription> {
        Vec::new()
    }

    pub fn set_placeholders(&self, _l: L, _window: &mut Window, _cx: &mut Context<PromptLens>) {}
}

/// Ação principal da tela (`Ctrl+Enter`).
pub fn confirm(_this: &mut PromptLens, _window: &mut Window, _cx: &mut Context<PromptLens>) {}

/// `Esc`: verdadeiro se voltou um passo dentro da área.
pub fn back(_this: &mut PromptLens, _window: &mut Window, _cx: &mut Context<PromptLens>) -> bool {
    false
}

/// A área acabou de ser aberta.
pub fn entered(_this: &mut PromptLens, _window: &mut Window, _cx: &mut Context<PromptLens>) {}

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let Some(_hub) = s.agents() else {
        return area::frame("skills", ui, width, div(), area::unavailable(ui, s));
    };
    let lang = ui.l.lang();
    let side = div()
        .child(area::side_header(
            ui,
            ui.l.t("ui.nav_skills"),
            ui.l.t("ui.skills_subtitle"),
        ))
        .child(area::project_context(ui, s));
    let main = div()
        .child(area::main_title(ui, ui.l.t("ui.nav_skills")))
        .children(
            promptlens_core::skills::catalog::built_in()
                .iter()
                .map(|skill| {
                    area::row(
                        ui,
                        gpui::ElementId::Name(format!("skill:{}", skill.id).into()),
                        "⚡",
                        skill.title(lang).to_owned(),
                        skill.summary(lang).to_owned(),
                        this.focus.get(format!("skill:{}", skill.id), cx),
                    )
                    .on_activate(cx, |_, _, _| {})
                }),
        );
    area::frame("skills", ui, width, side, main.gap(px(4.)))
}
