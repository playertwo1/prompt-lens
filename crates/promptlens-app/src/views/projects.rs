//! Área **Projetos**: fontes do Google Drive e do GitHub vinculadas ao projeto.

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
        return area::frame("projects", ui, width, div(), area::unavailable(ui, s));
    };
    let side = div()
        .child(area::side_header(
            ui,
            ui.l.t("ui.projects_sources"),
            s.project_name(),
        ))
        .child(
            area::side_item(
                ui,
                "projects-drive",
                "▤",
                "Google Drive",
                true,
                this.focus.get("projects-drive", cx),
            )
            .on_activate(cx, |_, _, _| {}),
        )
        .child(area::project_context(ui, s));
    let main = div()
        .child(area::main_title(ui, ui.l.t("ui.projects_sources")))
        .child(
            area::panel(ui)
                .gap(px(4.))
                .child(ui.body_sm(ui.l.t("ui.projects_read_only"))),
        );
    area::frame("projects", ui, width, side, main)
}
