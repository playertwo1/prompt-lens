//! Peças visuais compartilhadas (pills, botões, keycaps, toggles...) feitas só com os tokens do
//! `theme.rs`. Nada aqui usa cor fora da paleta nem texto abaixo de `11px`.

use crate::i18n::L;
use crate::icons::{labeled, mark, mono_text};
use crate::theme::{
    Fonts, Palette, RADIUS_FULL, RADIUS_MD, RADIUS_SM, TEXT_BODY, TEXT_HEADLINE_LG,
    TEXT_HEADLINE_MD, TEXT_MICRO, TEXT_SMALL,
};
use gpui::{
    AccessibleAction, AnyElement, App, Bounds, BoxShadow, Canvas, ClickEvent, Context, Div, Entity,
    FocusHandle, Focusable, FontWeight, Global, KeyDownEvent, MouseButton, ParentElement, Pixels,
    Point, Rgba, Role, ScrollHandle, SharedString, Size, Stateful, Styled, Text, Toggled,
    WeakFocusHandle, Window, canvas, div, point, prelude::*, px,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

thread_local! {
    static SPOKEN: RefCell<HashMap<u64, usize>> = RefCell::default();
    static MODAL_OPEN: Cell<bool> = const { Cell::new(false) };
    static BUILDING_MODAL: Cell<bool> = const { Cell::new(false) };
}

/// Diz se há um diálogo modal na tela. Chamar no início de cada quadro da janela.
pub fn set_modal_open(open: bool) {
    MODAL_OPEN.set(open);
}

/// Monta o conteúdo de um diálogo modal. Enquanto ele está aberto, o leitor de tela só aciona
/// controles criados aqui, como já acontece com o mouse e o teclado.
pub fn in_modal<R>(build: impl FnOnce() -> R) -> R {
    let before = BUILDING_MODAL.replace(true);
    let out = build();
    BUILDING_MODAL.set(before);
    out
}

fn reachable_control() -> impl Fn() -> bool {
    let inside = BUILDING_MODAL.get();
    move || inside || !MODAL_OPEN.get()
}

/// Recomeça a contagem de textos repetidos. Chamar no início de cada quadro da janela.
pub fn begin_spoken_frame() {
    SPOKEN.with_borrow_mut(HashMap::clear);
}

/// Identificador do texto para o leitor de tela: o mesmo entre quadros e único dentro de um quadro,
/// porque a GPUI descarta o segundo nó com id repetido.
pub fn spoken_id(text: &str) -> gpui::ElementId {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    let hash = hasher.finish();
    let nth = SPOKEN.with_borrow_mut(|seen| {
        let count = seen.entry(hash).or_default();
        *count += 1;
        *count
    });
    (gpui::ElementId::Integer(hash), nth.to_string()).into()
}

/// Texto que o leitor de tela anuncia. Uma `SharedString` solta só aparece na tela.
pub fn spoken(text: impl Into<SharedString>) -> Text {
    let text = text.into();
    Text::new(spoken_id(&text), text)
}

/// Anel de foco tangerina (`p.primary()`) sem deslocar o layout. Fica por dentro porque a sombra
/// externa é preenchida: atrás de um fundo translúcido ela cobriria o texto do item selecionado.
pub fn focus_ring(p: &'static Palette) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: p.primary().into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.5),
        inset: true,
    }]
}

/// Anel de foco para botões primários (fundo `p.primary()`): separador + anel tangerina externo.
pub fn focus_ring_primary(p: &'static Palette) -> Vec<BoxShadow> {
    // A primeira sombra fica embaixo.
    vec![
        BoxShadow {
            color: p.primary().into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(2.5),
            inset: false,
        },
        BoxShadow {
            color: p.surface().into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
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

/// Folga entre o controle revelado e a borda da área rolável.
const REVEAL_MARGIN: f32 = 12.;

/// Último controle já revelado: cada mudança de foco rola no máximo uma vez, para não disputar
/// com a roda do mouse.
#[derive(Default)]
struct RevealedFocus(Option<WeakFocusHandle>);

impl Global for RevealedFocus {}

/// Esquece o controle revelado quando o foco saiu dele. Chamado no início de cada quadro.
pub fn sync_revealed_focus(window: &Window, cx: &mut App) {
    let focused = window.focused(cx).map(|f| f.downgrade());
    let revealed = cx.default_global::<RevealedFocus>();
    if revealed.0 != focused {
        revealed.0 = None;
    }
}

fn reveal_marker(focus: impl Fn(&App) -> FocusHandle + 'static) -> Canvas<()> {
    canvas(
        move |bounds, window, cx| {
            let focus = focus(cx);
            if !window.last_input_was_keyboard() || !focus.is_focused(window) {
                return;
            }
            let weak = Some(focus.downgrade());
            let revealed = cx.default_global::<RevealedFocus>();
            if revealed.0 != weak {
                revealed.0 = weak;
                window.request_autoscroll(bounds);
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

/// Marca a moldura de um campo de texto: ao receber foco pelo teclado, a área rolável o revela.
pub fn reveal_input<T: Focusable + 'static>(input: &Entity<T>) -> Canvas<()> {
    let input = input.clone();
    reveal_marker(move |cx| input.focus_handle(cx))
}

/// Quanto somar ao deslocamento vertical para `item` caber em `view`. Item maior que a área
/// alinha pelo topo.
fn reveal_delta(view: (f32, f32), item: (f32, f32)) -> f32 {
    let (top, bottom) = (view.0 + REVEAL_MARGIN, view.1 - REVEAL_MARGIN);
    if item.0 < top || item.1 - item.0 > bottom - top {
        top - item.0
    } else if item.1 > bottom {
        bottom - item.1
    } else {
        0.
    }
}

fn reveal(scroll: &ScrollHandle, item: Bounds<Pixels>, window: &Window) {
    let view = scroll.bounds();
    let delta = reveal_delta(
        (view.top().into(), view.bottom().into()),
        (item.top().into(), item.bottom().into()),
    );
    if delta != 0. {
        let offset = scroll.offset();
        scroll.set_offset(point(offset.x, offset.y + px(delta)));
        window.on_next_frame(|window, _| window.refresh());
    }
}

/// Área com rolagem vertical que acompanha o foco do teclado. `content` já traz a sua disposição.
pub fn reveal_scroll(
    area: Stateful<Div>,
    scroll: &ScrollHandle,
    content: impl IntoElement,
) -> Stateful<Div> {
    let scroll = scroll.clone();
    area.overflow_y_scroll()
        .track_scroll(&scroll)
        // Descarta pedidos de fora desta área antes de medir os de dentro.
        .child(
            canvas(
                |_, window, _| {
                    let _ = window.take_autoscroll();
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_0(),
        )
        .child(content)
        .child(
            canvas(
                move |_, window, _| {
                    if let Some(item) = window.take_autoscroll() {
                        reveal(&scroll, item, window);
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_0(),
        )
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

    /// Dispara quando o leitor de tela aciona o controle. Sem isto a GPUI simula um clique no centro
    /// dele, que cai em outro botão quando a rolagem o deixou coberto.
    fn on_invoke<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self;

    /// Dispara no clique do mouse, no acionamento pelo leitor de tela e ao pressionar `Enter` ou
    /// `Space` enquanto focado.
    fn on_activate<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self;

    /// Como `on_activate`, mas informa onde o mouse clicou (`None` quando veio do teclado).
    fn on_activate_at<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, Option<Point<Pixels>>, &mut Window, &mut Context<V>) + 'static,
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
            .role(Role::Button)
            .focus(move |s| s.border_color(p.primary()).shadow(focus_ring(p)))
            .child(reveal_marker(move |_| focus.clone()))
    }

    fn focusable_primary_ring(self, focus: FocusHandle, p: &'static Palette) -> Self {
        let focus = focus.tab_stop(true);
        self.track_focus(&focus)
            .role(Role::Button)
            .focus(move |s| s.shadow(focus_ring_primary(p)))
            .child(reveal_marker(move |_| focus.clone()))
    }

    fn on_invoke<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let listener = cx.listener(move |this, (): &(), window, cx| handler(this, window, cx));
        let reachable = reachable_control();
        self.on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            if reachable() {
                listener(&(), window, cx);
            }
        })
    }

    fn on_activate<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        self.on_activate_at(cx, move |this, _, window, cx| handler(this, window, cx))
    }

    fn on_activate_at<V: 'static>(
        self,
        cx: &Context<V>,
        handler: impl Fn(&mut V, Option<Point<Pixels>>, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let handler = Rc::new(handler);
        let on_click_fn = handler.clone();
        let on_invoke_fn = handler.clone();
        self.on_invoke(cx, move |this, window, cx| {
            on_invoke_fn(this, None, window, cx)
        })
        .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
            let anchor = matches!(ev, ClickEvent::Mouse(_)).then(|| ev.position());
            on_click_fn(this, anchor, window, cx)
        }))
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            if is_activate_key(event) {
                cx.stop_propagation();
                handler(this, None, window, cx);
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
        let on_invoke_fn = handler.clone();
        self.on_invoke(cx, move |this, window, cx| {
            on_invoke_fn(this, false, window, cx)
        })
        .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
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
            .child(spoken(s))
    }

    pub fn body_sm(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_SMALL))
            .line_height(px(18.))
            .text_color(self.p.text2())
            .child(labeled(s))
    }

    /// `label-md`: 12px / 500.
    pub fn label(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.p.text2())
            .child(labeled(s))
    }

    /// `label-sm`: 11px / 500 (piso tipográfico).
    pub fn micro(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_MICRO))
            .line_height(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.p.text2())
            .child(labeled(s))
    }

    pub fn title_md(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_BODY))
            .line_height(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.p.text())
            .child(spoken(s))
    }

    pub fn headline_md(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_HEADLINE_MD))
            .line_height(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.p.text())
            .child(spoken(s))
    }

    pub fn headline_lg(&self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(TEXT_HEADLINE_LG))
            .line_height(px(24.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.p.text())
            .child(spoken(s))
    }

    /// `mono-md`/`mono-sm`: caminhos, contadores e código.
    pub fn mono(&self, s: impl Into<SharedString>, size: f32) -> Div {
        div()
            .font_family(self.fonts.mono.clone())
            .text_size(px(size.max(TEXT_MICRO)))
            .line_height(px(size.max(TEXT_MICRO) + 6.))
            .text_color(self.p.text())
            .child(mono_text(s))
    }

    /// Keycap (`Ctrl+Enter`, `Esc`...).
    pub fn kbd(&self, s: impl Into<SharedString>) -> Div {
        div()
            .px(px(6.))
            .py(px(1.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(self.p.border_control())
            .bg(self.p.hover())
            .font_family(self.fonts.mono.clone())
            .text_size(px(TEXT_MICRO))
            .line_height(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.p.text2())
            .child(spoken(s))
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
                d.border_color(p.border()).text_color(p.text2()).hover(|s| {
                    s.bg(p.hover())
                        .border_color(p.border_control())
                        .text_color(p.text())
                })
            })
            .focusable_ring(focus, p)
            .aria_toggled(Toggled::from(active))
            .child(labeled(label))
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
            .hover(|s| s.bg(p.hover()).border_color(p.border_control()))
            .focusable_ring(focus, p)
            .role(Role::CheckBox)
            .aria_toggled(Toggled::from(checked))
            .child(self.checkbox_mark(checked))
            .child(self.mono(label, TEXT_MICRO).text_color(if checked {
                p.text()
            } else {
                p.muted()
            }))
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
                    .child(crate::icons::mark("✓"))
            })
            .when(!checked, |d| d.border_color(p.border_control()))
    }

    pub fn btn_primary(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        key: Option<&str>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        self.btn_primary_state(id, label, key, true, focus)
    }

    pub fn btn_primary_state(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        key: Option<&str>,
        enabled: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .py(px(6.))
            .rounded(px(RADIUS_SM))
            .border_1()
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .when(enabled, |d| {
                d.border_color(p.primary())
                    .bg(p.primary())
                    .cursor_pointer()
                    .text_color(p.on_primary())
                    .hover(|s| s.opacity(0.9))
                    .focusable_primary_ring(focus, p)
            })
            .when(!enabled, |d| {
                d.border_color(p.border())
                    .bg(p.card())
                    .text_color(p.muted())
                    .opacity(0.45)
            })
            .role(Role::Button)
            .child(labeled(label))
            .when_some(key.map(str::to_string), |d, key| {
                d.child(
                    div()
                        .px(px(5.))
                        .rounded(px(4.))
                        .bg(if enabled {
                            p.alpha(p.on_primary, 0x26)
                        } else {
                            p.hover()
                        })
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
        self.btn_secondary_state(id, label, true, focus)
    }

    pub fn btn_secondary_state(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        self.secondary_base(id, label, enabled, self.p.hover(), focus)
    }

    /// Botão secundário já armado (1º clique dado) numa ação que pede confirmação sem ser destrutiva.
    pub fn btn_warning(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        self.secondary_base(id, label, true, p.warning(), focus)
            .bg(p.warning())
            .border_color(p.warning())
            .text_color(p.on_semantic())
    }

    /// O realce do mouse entra aqui porque o GPUI só aceita um `.hover` por elemento.
    fn secondary_base(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
        hover_bg: Rgba,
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
            .border_color(p.border_control())
            .bg(p.card())
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .when(enabled, |d| {
                d.cursor_pointer()
                    .text_color(p.text())
                    .hover(move |s| s.bg(hover_bg))
                    .focusable_ring(focus, p)
            })
            .when(!enabled, |d| d.text_color(p.muted()).opacity(0.45))
            .role(Role::Button)
            .child(labeled(label))
    }

    pub fn btn_ghost(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        self.btn_ghost_state(id, label, true, focus)
    }

    pub fn btn_ghost_state(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        self.ghost_base(id, label, enabled, focus)
            .when(enabled, |d| {
                d.hover(move |s| s.bg(p.hover()).text_color(p.text()))
            })
    }

    fn ghost_base(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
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
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .font_weight(FontWeight::MEDIUM)
            .when(enabled, |d| {
                d.cursor_pointer()
                    .text_color(p.text2())
                    .focusable_ring(focus, p)
            })
            .when(!enabled, |d| d.text_color(p.muted()).opacity(0.45))
            .role(Role::Button)
            .child(labeled(label))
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
        self.btn_confirm_state(id, label, armed, true, focus)
    }

    pub fn btn_confirm_state(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        armed: bool,
        enabled: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        self.btn_confirm_labeled(
            id,
            label,
            self.l.t("ui.confirm_again"),
            armed,
            enabled,
            focus,
        )
    }

    /// Trava de 2 cliques com rótulo armado personalizado e suporte a estado desabilitado.
    pub fn btn_confirm_labeled(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        armed_label: impl Into<SharedString>,
        armed: bool,
        enabled: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        if !enabled {
            return self.btn_danger_state(id, label, false, focus);
        }
        if !armed {
            return self.btn_danger(id, label, focus);
        }
        self.ghost_base(id, armed_label, true, focus)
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
        self.btn_danger_state(id, label, true, focus)
    }

    pub fn btn_danger_state(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
        enabled: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        self.ghost_base(id, label, enabled, focus)
            .when(enabled, |d| {
                d.text_color(p.danger())
                    .hover(move |s| s.bg(p.danger_tint()).text_color(p.danger()))
            })
    }

    /// Botão compacto só com ícone: área mínima de clique `24×24`, suporte a desabilitado e tooltip.
    pub fn icon_btn(
        &self,
        id: impl Into<gpui::ElementId>,
        glyph: impl Into<SharedString>,
        tooltip: impl Into<SharedString>,
        enabled: bool,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let hover = (self.p.hover(), self.p.text());
        self.icon_btn_base(id, glyph, tooltip, enabled, hover, focus)
    }

    /// `icon_btn` de remover: fica vermelho sob o mouse.
    pub fn icon_btn_danger(
        &self,
        id: impl Into<gpui::ElementId>,
        glyph: impl Into<SharedString>,
        tooltip: impl Into<SharedString>,
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let hover = (self.p.danger_tint(), self.p.danger());
        self.icon_btn_base(id, glyph, tooltip, true, hover, focus)
    }

    fn icon_btn_base(
        &self,
        id: impl Into<gpui::ElementId>,
        glyph: impl Into<SharedString>,
        tooltip: impl Into<SharedString>,
        enabled: bool,
        (hover_bg, hover_fg): (Rgba, Rgba),
        focus: FocusHandle,
    ) -> Stateful<Div> {
        let p = self.p;
        let tip: SharedString = tooltip.into();
        div()
            .id(id)
            .min_w(px(24.))
            .min_h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(RADIUS_SM))
            .text_size(px(TEXT_SMALL))
            .line_height(px(16.))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .text_color(p.text2())
                    .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
                    .focusable_ring(focus, p)
            })
            .when(!enabled, |d| d.text_color(p.muted()).opacity(0.35))
            .role(Role::Button)
            .aria_label(tip.clone())
            .child(mark(glyph))
            .tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
    }

    /// Interruptor (`Switch`) de `36×20`. O rótulo não é desenhado: é o nome para o leitor de tela.
    pub fn toggle(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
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
                d.bg(p.hover())
                    .border_color(p.border_control())
                    .justify_start()
            })
            .focusable_primary_ring(focus, p)
            .role(Role::Switch)
            .aria_label(label)
            .aria_toggled(Toggled::from(on))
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
            .aria_toggled(Toggled::from(active))
    }

    /// Selo com ponto colorido (`● Melhorado em 1.3s`).
    pub fn status_badge(&self, color: Rgba, tint: Rgba, text: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(6.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(RADIUS_FULL))
            .bg(tint)
            .child(
                div()
                    .size(px(6.))
                    .flex_none()
                    .rounded(px(RADIUS_FULL))
                    .bg(color),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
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

    /// Casca compartilhada de modal centralizado: clama largura e altura máxima à viewport
    /// (`MODAL_MARGIN`), fixa cabeçalho e rodapé (`flex_none`) e faz o corpo rolar (`flex_1` +
    /// `min_h_0` + `overflow_y_scroll`).
    pub fn modal_shell(
        &self,
        body_id: impl Into<gpui::ElementId>,
        viewport: Size<Pixels>,
        preferred: (f32, f32),
        header: impl IntoElement,
        body: impl IntoElement,
        footer: impl IntoElement,
    ) -> Div {
        let (modal_w, modal_max_h) = promptlens_platform::geometry::clamp_modal_size(
            viewport.width.as_f32(),
            viewport.height.as_f32(),
            preferred.0,
            preferred.1,
            promptlens_platform::geometry::MODAL_MARGIN,
        );
        self.popover_surface()
            .w(px(modal_w))
            .max_h(px(modal_max_h))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex().flex_col().flex_none().child(header))
            .child(
                div()
                    .id(body_id)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .child(body),
            )
            .child(div().flex().flex_col().flex_none().child(footer))
    }

    /// Cabeçalho ou barra de seção responsiva: quebra linha quando a janela estreita, mantendo o
    /// bloco principal truncável (`min_w_0`) e as ações à direita com quebra própria.
    pub fn section_header(
        &self,
        leading: impl IntoElement,
        actions: impl IntoIterator<Item = AnyElement>,
    ) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(div().min_w_0().max_w_full().child(leading))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .children(actions),
            )
    }

    pub fn scroll_hint(&self) -> Div {
        self.micro(self.l.t("ui.scroll_more"))
            .text_color(self.p.muted())
    }

    pub fn field_label(&self, s: impl Into<SharedString>) -> Div {
        self.label(s).pb(px(4.))
    }

    /// Campo de texto com contorno de controle (envolve um `Input`/`Textarea` do gpui-component).
    pub fn field_frame(&self) -> Div {
        self.field_frame_state(false)
    }

    /// Campo de texto com destaque de erro (`p.danger()`) quando `invalid` é verdadeiro.
    pub fn field_frame_state(&self, invalid: bool) -> Div {
        div()
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(if invalid {
                self.p.danger()
            } else {
                self.p.border_control()
            })
            .bg(self.p.card())
            .px(px(8.))
            .py(px(4.))
    }

    /// Mensagem inline de validação abaixo do campo (`11px`, cor `danger`).
    pub fn field_error(&self, msg: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(TEXT_MICRO))
            .line_height(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.p.danger())
            .child(crate::icons::mark("⚠"))
            .child(msg.into())
    }
}

#[cfg(test)]
mod tests {
    use super::{begin_spoken_frame, next_tab_index, reveal_delta, spoken_id};
    use super::{in_modal, reachable_control, set_modal_open};

    #[test]
    fn spoken_ids_are_stable_between_frames_and_unique_inside_one() {
        let frame = || {
            begin_spoken_frame();
            ["Versão 1", "Salvar", "Versão 1"].map(spoken_id)
        };
        let first = frame();
        assert_ne!(first[0], first[2]);
        assert_ne!(first[0], first[1]);
        assert_eq!(first, frame());
    }

    #[test]
    fn reveal_delta_scrolls_only_what_is_missing() {
        assert_eq!(reveal_delta((0., 100.), (20., 60.)), 0.);
        assert_eq!(reveal_delta((0., 100.), (90., 130.)), -42.);
        assert_eq!(reveal_delta((0., 100.), (-30., 10.)), 42.);
        // Maior que a área: mostra o começo.
        assert_eq!(reveal_delta((0., 100.), (50., 300.)), -38.);
    }

    #[test]
    fn an_open_modal_blocks_only_the_controls_behind_it() {
        let behind = reachable_control();
        let inside = in_modal(reachable_control);
        set_modal_open(true);
        assert!(!behind());
        assert!(inside());
        set_modal_open(false);
        assert!(behind());
    }

    #[test]
    fn modal_tab_cycles_forward_and_backward_with_wraparound() {
        assert_eq!(next_tab_index(None, 0, false), None);
        assert_eq!(next_tab_index(None, 1, false), Some(0));
        assert_eq!(next_tab_index(None, 1, true), Some(0));
        assert_eq!(next_tab_index(Some(0), 1, false), Some(0));
        assert_eq!(next_tab_index(Some(0), 1, true), Some(0));
        assert_eq!(next_tab_index(None, 3, false), Some(0));
        assert_eq!(next_tab_index(None, 3, true), Some(2));
        assert_eq!(next_tab_index(Some(0), 3, false), Some(1));
        assert_eq!(next_tab_index(Some(2), 3, false), Some(0));
        assert_eq!(next_tab_index(Some(0), 3, true), Some(2));
        assert_eq!(next_tab_index(Some(2), 3, true), Some(1));
    }
}
