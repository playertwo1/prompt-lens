//! Base das áreas de agentes: duas colunas, peças comuns, atalhos e barra inferior.

use super::{chat, projects, skills, swarm};
use crate::app::PromptLens;
use crate::i18n::L;
use crate::state::{AppState, Tab};
use crate::theme::{RADIUS_LG, RADIUS_MD, RADIUS_SM, TEXT_BODY, TEXT_MICRO, TEXT_SMALL};
use crate::widgets::{KeyboardControl as _, Ui, reveal_scroll};
use gpui::{
    AnyElement, App, Context, Div, ElementId, FocusHandle, FontWeight, IntoElement, ParentElement,
    RenderOnce, ScrollHandle, SharedString, Stateful, Styled, Subscription, Toggled, Window, div,
    prelude::*, px,
};
use promptlens_core::agent_chat::NewConversation;
use promptlens_core::agent_hub::{AgentHub, HistoryHealth, account_of};
use promptlens_core::remote::SourceKind;
use std::future::Future;
use std::sync::Arc;

const SIDE_WIDTH: f32 = 280.;
const SIDE_WIDTH_NARROW: f32 = 224.;
const NARROW: f32 = 1100.;
/// Linhas de leitura não passam disto em janelas largas.
const MAIN_MAX_WIDTH: f32 = 820.;

/// Campos e escolhas de tela das quatro áreas. O que precisa sobreviver à janela vive no serviço.
pub struct Areas {
    pub chat: chat::View,
    pub skills: skills::View,
    pub swarm: swarm::View,
    pub projects: projects::View,
}

impl Areas {
    pub fn new(window: &mut Window, cx: &mut Context<PromptLens>, l: L) -> Self {
        Self {
            chat: chat::View::new(window, cx, l),
            skills: skills::View::new(window, cx, l),
            swarm: swarm::View::new(window, cx, l),
            projects: projects::View::new(window, cx, l),
        }
    }

    pub fn subscribe(
        &self,
        window: &mut Window,
        cx: &mut Context<PromptLens>,
    ) -> Vec<Subscription> {
        let mut subs = self.chat.subscribe(window, cx);
        subs.extend(self.skills.subscribe(window, cx));
        subs.extend(self.swarm.subscribe(window, cx));
        subs.extend(self.projects.subscribe(window, cx));
        subs
    }

    /// Reaplica os textos de apoio dos campos ao trocar o idioma.
    pub fn set_placeholders(&self, l: L, window: &mut Window, cx: &mut Context<PromptLens>) {
        self.chat.set_placeholders(l, window, cx);
        self.skills.set_placeholders(l, window, cx);
        self.swarm.set_placeholders(l, window, cx);
        self.projects.set_placeholders(l, window, cx);
    }
}

impl PromptLens {
    pub fn agents(&self, cx: &gpui::App) -> Option<Arc<AgentHub>> {
        self.st.read(cx).agents().cloned()
    }

    /// Roda uma ação do serviço no runtime do núcleo e volta à janela com o resultado.
    /// Fechar a janela não interrompe a ação.
    pub fn run_agent<T, F>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(Arc<AgentHub>) -> F,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        let Some(hub) = self.agents(cx) else { return };
        let task = promptlens_core::runtime::shared().spawn(work(hub));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(out) = task.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    done(this, out, window, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// `Ctrl+Enter`: a ação principal da área aberta.
    pub fn confirm_area(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            Tab::Agent => chat::confirm(self, window, cx),
            Tab::Skills => skills::confirm(self, window, cx),
            Tab::Swarm => swarm::confirm(self, window, cx),
            Tab::Projects => projects::confirm(self, window, cx),
            _ => {}
        }
    }

    /// `Esc` volta um passo dentro da área. Falso: a janela segue com o comportamento de sempre.
    pub fn area_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let s = self.st.read(cx);
        let (mode, tab) = (s.mode, s.tab);
        if mode != crate::state::Mode::Workbench || !self.focus_scope(cx).allows_window_shortcuts()
        {
            return false;
        }
        match tab {
            Tab::Agent => chat::back(self, window, cx),
            Tab::Skills => skills::back(self, window, cx),
            Tab::Swarm => swarm::back(self, window, cx),
            Tab::Projects => projects::back(self, window, cx),
            Tab::Tools => {
                self.set_tab(Tab::Agent, window, cx);
                true
            }
            Tab::Models if self.models_account.is_some() => {
                self.select_models_account(None, window, cx);
                true
            }
            _ => false,
        }
    }

    /// A área acabou de ser aberta.
    pub fn area_entered(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        match tab {
            Tab::Agent => chat::entered(self, window, cx),
            Tab::Skills => skills::entered(self, window, cx),
            Tab::Swarm => swarm::entered(self, window, cx),
            Tab::Projects => projects::entered(self, window, cx),
            _ => {}
        }
    }

    /// Mostra uma conversa na área Agentes.
    pub fn open_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(hub) = self.agents(cx) {
            hub.edit(|chat| chat.select(id));
            self.open_workbench_at(Tab::Agent, window, cx);
        }
    }

    /// Cria uma conversa no projeto e no modelo atuais, sem enviar nada. Sem modelo ligado, abre Modelos.
    pub fn new_chat(
        &mut self,
        private: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let hub = self.agents(cx)?;
        let s = self.st.read(cx);
        let Some(profile) = s.agent_profile() else {
            self.open_provider_setup(window, cx);
            return None;
        };
        let new = NewConversation {
            project_key: s.project_key(),
            project_name: s.project.as_ref().map(|p| p.name.clone()),
            account: account_of(profile),
            account_name: profile.label.clone(),
            model_id: profile.model.clone(),
            model_name: profile.model.clone(),
        };
        Some(hub.edit(|chat| {
            if private {
                chat.create_private(new)
            } else {
                chat.create(new)
            }
        }))
    }
}

/// Duas colunas com rolagem própria. `width` é a largura da janela.
pub fn frame(id: &'static str, ui: &Ui, width: f32, side: Div, main: Div) -> AnyElement {
    let side_width = if width < NARROW {
        SIDE_WIDTH_NARROW
    } else {
        SIDE_WIDTH
    };
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .child(FocusScroll {
            id: (id, 0usize).into(),
            area: div()
                .w(px(side_width))
                .flex_none()
                .h_full()
                .border_r_1()
                .border_color(ui.p.border()),
            content: side.flex().flex_col().gap(px(8.)).p(px(18.)),
        })
        .child(FocusScroll {
            id: (id, 1usize).into(),
            area: div().flex_1().min_w_0().h_full(),
            content: main
                .flex()
                .flex_col()
                .gap(px(14.))
                .max_w(px(MAIN_MAX_WIDTH))
                .px(px(28.))
                .py(px(18.)),
        })
        .into_any_element()
}

/// Coluna rolável que guarda a própria posição e acompanha o foco do teclado.
#[derive(IntoElement)]
pub struct FocusScroll {
    pub id: ElementId,
    pub area: Div,
    pub content: Div,
}

impl RenderOnce for FocusScroll {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll = window
            .use_keyed_state(self.id.clone(), cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        reveal_scroll(self.area.id(self.id), &scroll, self.content)
    }
}

/// Título e apoio da coluna central.
pub fn side_header(
    ui: &Ui,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .pb(px(6.))
        .child(ui.headline_md(title))
        .child(ui.body_sm(subtitle))
}

/// Item selecionável da coluna central.
pub fn side_item(
    ui: &Ui,
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    focus: FocusHandle,
) -> Stateful<Div> {
    let p = ui.p;
    let color = if active { p.primary() } else { p.text() };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(if active {
            p.alpha(p.primary, 0x55)
        } else {
            p.border()
        })
        .when(active, |d| d.bg(p.primary_tint()))
        .cursor_pointer()
        .when(!active, |d| d.hover(|d| d.bg(p.hover())))
        .focusable_ring(focus, p)
        .aria_toggled(Toggled::from(active))
        .child(icon(glyph).text_color(if active { p.primary() } else { p.text2() }))
        .child(
            ui.label(label)
                .text_color(color)
                .flex_1()
                .min_w_0()
                .truncate(),
        )
        .child(ui.label("›").text_color(color).flex_none())
}

/// Ação secundária da coluna central (`+ Nova conversa`).
pub fn side_action(
    ui: &Ui,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    focus: FocusHandle,
) -> Stateful<Div> {
    let p = ui.p;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.surface())
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(focus, p)
        .child(icon("+").text_color(p.text2()))
        .child(ui.label(label).text_color(p.text()))
}

fn icon(glyph: &'static str) -> Div {
    div()
        .w(px(16.))
        .flex_none()
        .text_size(px(TEXT_SMALL))
        .line_height(px(16.))
        .child(crate::icons::mark(glyph))
}

/// "CONTEXTO DO PROJETO": mascaramento e fontes vinculadas ao projeto atual.
pub fn project_context(ui: &Ui, s: &AppState) -> Div {
    let p = ui.p;
    let row = |glyph, text: SharedString| {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(6.))
            .child(icon(glyph).text_color(p.text2()))
            .child(ui.label(text).text_color(p.text()).min_w_0().truncate())
    };
    let mask = if s.prefs.mask_secrets {
        ui.l.t("ui.area_mask_on")
    } else {
        ui.l.t("ui.area_mask_off")
    };
    let sources = s
        .project_key()
        .and_then(|key| Some(s.agents()?.sources()?.sources_for(&key)))
        .unwrap_or_default();
    div()
        .flex()
        .flex_col()
        .pt(px(14.))
        .child(
            div().px(px(12.)).pb(px(6.)).child(
                ui.micro(ui.l.t("ui.area_project_context"))
                    .text_color(p.muted()),
            ),
        )
        .child(row("⛨", mask))
        .children(sources.into_iter().map(|source| {
            let glyph = match source.kind {
                SourceKind::Drive => "▤",
                SourceKind::GitHub => "⑂",
            };
            row(glyph, source.name.into())
        }))
}

/// Título da coluna principal, com a divisória.
pub fn main_title(ui: &Ui, title: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(ui.headline_md(title))
        .child(ui.divider())
}

/// Etiqueta clicável com símbolo (`▣ Atlas`).
pub fn chip(
    ui: &Ui,
    id: impl Into<ElementId>,
    glyph: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    focus: FocusHandle,
) -> Stateful<Div> {
    let p = ui.p;
    let color = if active { p.primary() } else { p.text() };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(if active { p.primary() } else { p.border() })
        .bg(if active { p.primary_tint() } else { p.card() })
        .cursor_pointer()
        .when(!active, |d| {
            d.hover(|d| d.bg(p.hover()).border_color(p.border_control()))
        })
        .focusable_ring(focus, p)
        .aria_toggled(Toggled::from(active))
        .child(icon(glyph).text_color(color))
        .child(ui.label(label).text_color(color).min_w_0().truncate())
}

/// Linha com símbolo, título e apoio.
pub fn row(
    ui: &Ui,
    id: impl Into<ElementId>,
    glyph: &'static str,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    focus: FocusHandle,
) -> Stateful<Div> {
    let p = ui.p;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(4.))
        .py(px(10.))
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(p.surface())
        .cursor_pointer()
        .hover(|d| d.bg(p.hover()))
        .focusable_ring(focus, p)
        .child(
            div()
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(RADIUS_SM))
                .bg(p.card())
                .text_size(px(TEXT_BODY))
                .text_color(p.text())
                .child(crate::icons::mark(glyph)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(ui.title_md(title).truncate())
                .child(ui.body_sm(subtitle)),
        )
        .child(ui.label("›").flex_none())
}

/// Bloco de campo com rótulo acima e controle abaixo (respiro menor entre rótulo e campo).
pub fn field_block(ui: &Ui, label: impl Into<SharedString>, control: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(ui.label(label).text_color(ui.p.text()))
        .child(control)
}

/// Linha curta de metadado/resumo com rótulo compacto acima do texto.
pub fn summary_line(ui: &Ui, label: impl Into<SharedString>, body: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            ui.micro(label)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ui.p.text2()),
        )
        .child(ui.body_sm(body).text_color(ui.p.text()))
}

/// Moldura padrão de campo de texto nas áreas de agentes.
pub fn field_frame(ui: &Ui, py: f32, child: impl IntoElement) -> Div {
    div()
        .rounded(px(RADIUS_SM))
        .border_1()
        .border_color(ui.p.border())
        .bg(ui.p.surface())
        .px(px(8.))
        .py(px(py))
        .child(child)
}

/// Cartão de conteúdo.
pub fn panel(ui: &Ui) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(14.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(ui.p.border())
        .bg(ui.p.card())
}

/// Aviso com fundo e contorno na cor do acento.
pub fn notice(ui: &Ui, text: impl Into<SharedString>) -> Div {
    let p = ui.p;
    div()
        .px(px(12.))
        .py(px(10.))
        .border_1()
        .border_color(p.alpha(p.primary, 0x55))
        .rounded(px(RADIUS_SM))
        .bg(p.primary_tint())
        .child(ui.body_sm(text).text_color(p.text()))
}

/// Largura máxima da ação principal: em janela larga o botão não vira uma faixa.
const CTA_MAX_W: f32 = 320.;

/// Ação principal, na largura da coluna até [`CTA_MAX_W`].
pub fn cta(
    ui: &Ui,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
    focus: FocusHandle,
) -> Stateful<Div> {
    ui.btn_primary_state(id, label, None, enabled, focus)
        .w_full()
        .max_w(px(CTA_MAX_W))
        .justify_center()
        .py(px(9.))
        .font_weight(FontWeight::SEMIBOLD)
}

/// Barra inferior do Workbench: onde o trabalho está guardado e os atalhos da tela.
pub fn status_bar(ui: &Ui, s: &AppState) -> Div {
    let p = ui.p;
    let (glyph, color, state) = match s.agents().map(|hub| hub.history_health()) {
        None if s.agents_failed() => ("⚠", p.danger(), "ui.area_status_failed"),
        None => ("…", p.muted(), "ui.area_status_opening"),
        Some(HistoryHealth::Ready) => ("✓", p.success(), "ui.area_status_saved"),
        Some(HistoryHealth::Off) => ("○", p.muted(), "ui.area_status_off"),
        Some(HistoryHealth::Quarantined) => ("⚠", p.warning(), "ui.area_status_quarantined"),
        Some(HistoryHealth::NewerVersion) => ("⚠", p.warning(), "ui.area_status_newer"),
        Some(HistoryHealth::WriteFailed) => ("⚠", p.danger(), "ui.area_status_write_failed"),
    };
    let hint = |key: &'static str, label: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(ui.kbd(key))
            .child(ui.micro(ui.l.t(label)))
    };
    div()
        .h(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(14.))
        .border_t_1()
        .border_color(p.border())
        .bg(p.sidebar())
        .child(
            div()
                .text_size(px(TEXT_MICRO))
                .text_color(color)
                .child(crate::icons::mark(glyph)),
        )
        .child(
            ui.micro(format!("{} · {}", s.project_name(), ui.l.t(state)))
                .flex_1()
                .min_w_0()
                .truncate(),
        )
        .child(hint("Ctrl+/", "ui.nav_skills"))
        .when(s.tab.is_agent_area(), |d| {
            d.child(hint("Ctrl+Enter", "ui.area_confirm"))
        })
}

/// Corpo das áreas enquanto o serviço não está pronto.
pub fn unavailable(ui: &Ui, s: &AppState) -> Div {
    let key = if s.agents_failed() {
        "ui.area_failed_body"
    } else {
        "ui.area_opening_body"
    };
    div().child(notice(ui, ui.l.t(key)))
}
