//! Área **Agentes**: conversas, histórico, retomada e entrevistas.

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
pub fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some((id, text)) = this.agents(cx).and_then(|hub| {
        let id = hub.chat().current_id()?;
        let text = hub.draft(&id).text;
        Some((id, text))
    }) else {
        return;
    };
    this.run_agent(
        window,
        cx,
        |hub| async move { hub.send(&id, &text).await },
        |_, _, _, _| {},
    );
}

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
    let Some(hub) = s.agents() else {
        return area::frame("chat", ui, width, div(), area::unavailable(ui, s));
    };
    let current = hub.chat().current_id();
    let side = div()
        .child(area::side_header(
            ui,
            ui.l.t("ui.chat_title"),
            s.project_name(),
        ))
        .children(hub.chat().list().into_iter().map(|c| {
            let id = c.id.clone();
            area::side_item(
                ui,
                gpui::ElementId::Name(format!("chat:{}", c.id).into()),
                "◈",
                c.title,
                current.as_deref() == Some(&c.id),
                this.focus.get(format!("chat:{}", c.id), cx),
            )
            .on_activate(cx, move |this, window, cx| this.open_chat(&id, window, cx))
        }))
        .child(
            area::side_action(
                ui,
                "chat-new",
                ui.l.t("ui.chat_new"),
                this.focus.get("chat-new", cx),
            )
            .on_activate(cx, |this, window, cx| {
                this.new_chat(false, window, cx);
            }),
        )
        .child(area::project_context(ui, s));
    let main = div()
        .child(area::main_title(ui, ui.l.t("ui.chat_title")))
        .child(
            div().flex().gap(px(8.)).child(
                area::chip(
                    ui,
                    "chat-tools",
                    "⚙",
                    ui.l.t("ui.nav_tools"),
                    false,
                    this.focus.get("chat-tools", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    this.set_tab(crate::state::Tab::Tools, window, cx)
                }),
            ),
        );
    area::frame("chat", ui, width, side, main)
}
