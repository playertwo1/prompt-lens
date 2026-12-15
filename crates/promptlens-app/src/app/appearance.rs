use super::*;
use crate::theme::{self, Palette};
use crate::widgets::Ui;
use gpui::{App, Context, Window};

impl PromptLens {
    // ---------------------------------------------------------------------------------------
    // Tema
    // ---------------------------------------------------------------------------------------

    pub fn palette(&self, window: &Window, cx: &App) -> &'static Palette {
        self.st.read(cx).theme.resolve(window.appearance())
    }

    pub fn ui(&self, window: &Window, cx: &App) -> Ui {
        Ui {
            p: self.palette(window, cx),
            fonts: self.fonts.clone(),
            l: self.st.read(cx).l(),
        }
    }

    pub fn sync_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.palette(window, cx);
        theme::apply_component_theme(cx, p, &self.fonts);
        cx.notify();
    }
}
