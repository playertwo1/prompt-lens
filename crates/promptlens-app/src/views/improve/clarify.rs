//! Cartão compacto inline com até 3 perguntas curtas antes de Melhorar (R7).

use crate::app::PromptLens;
use crate::state::AppState;
use crate::theme::RADIUS_SM;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled, div, px};
use gpui_component::input::Input;

pub(crate) fn panel(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    cx: &Context<PromptLens>,
) -> Option<AnyElement> {
    if s.phase.busy() || s.clarify.questions.is_empty() {
        return None;
    }
    let p = ui.p;
    let l = ui.l;
    let mut card = div()
        .id("clarify-panel")
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(8.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.border_control())
        .bg(p.card())
        .child(ui.label(l.t("ui.clarify_title")).text_color(p.text()));

    for (idx, question) in s.clarify.questions.iter().enumerate() {
        let Some(input) = this.inp.clarify_answers.get(idx) else {
            break;
        };
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(ui.body_sm(question.prompt.clone()).text_color(p.text2()))
                .child(
                    div()
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(p.border_control())
                        .bg(p.surface())
                        .child(
                            Input::new(input)
                                .aria_label(question.prompt.clone())
                                .appearance(false)
                                .bordered(false),
                        ),
                ),
        );
    }

    card = card.child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                ui.btn_primary(
                    "clarify-submit",
                    l.t("ui.clarify_submit"),
                    None,
                    this.focus.get("clarify-submit", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    this.submit_clarify_answers(window, cx);
                }),
            )
            .child(
                ui.btn_secondary(
                    "clarify-skip",
                    l.t("ui.clarify_skip"),
                    this.focus.get("clarify-skip", cx),
                )
                .on_activate(cx, |this, window, cx| {
                    this.skip_clarify(window, cx);
                }),
            ),
    );

    Some(card.into_any_element())
}
