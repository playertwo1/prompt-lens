//! Área **Projetos**: fontes do Google Drive e do GitHub vinculadas ao projeto.
//!
//! O estado da tela pertence a um projeto ([`sync`]): ao trocar de projeto ele é zerado, e uma resposta
//! que chegar depois encontra o número do pedido trocado e é descartada.

mod drive;
mod github;
mod source;

use super::area;
use crate::app::PromptLens;
use crate::i18n::L;
use crate::state::{AppState, Mode, Tab};
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, AppContext as _, Context, Div, Entity, FontWeight, ParentElement, SharedString,
    Stateful, Styled, Subscription, Window, div, prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};
use promptlens_core::remote::{
    DriveAccount, GitHubAccount, ProjectSources, SourceKind, SourceRef, SourceState, StoreLoadState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Screen {
    #[default]
    Start,
    Drive,
    GitHub,
    Local,
    Source,
}

/// Aviso da última ação, traduzido no desenho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Notice {
    Info(&'static str),
    Error(&'static str),
    Linked(usize),
}

/// Contas como estavam no cofre na última leitura.
#[derive(Default)]
enum Accounts {
    #[default]
    NotRead,
    Failed,
    Read {
        drive: Vec<DriveAccount>,
        github: Vec<GitHubAccount>,
    },
}

impl Accounts {
    fn drive(&self) -> &[DriveAccount] {
        match self {
            Self::Read { drive, .. } => drive,
            _ => &[],
        }
    }

    fn github(&self) -> &[GitHubAccount] {
        match self {
            Self::Read { github, .. } => github,
            _ => &[],
        }
    }
}

/// Campos e escolhas de tela.
pub struct View {
    screen: Screen,
    /// Projeto ao qual o estado da tela pertence.
    project: Option<String>,
    accounts: Accounts,
    notice: Option<Notice>,
    drive: drive::State,
    github: github::State,
    source: Option<source::Detail>,
    token: Entity<InputState>,
    token_sub: Subscription,
    client_id: Entity<InputState>,
    search: Entity<InputState>,
    last_ticket: u64,
}

impl View {
    pub fn new(window: &mut Window, cx: &mut Context<PromptLens>, l: L) -> Self {
        let (token, token_sub) = token_input(window, cx, l);
        let client_id = cx.new(|cx| {
            InputState::new(window, cx).placeholder(l.t("ui.projects_gh_client_id_label"))
        });
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(l.t("ui.projects_gh_search")));
        Self {
            screen: Screen::default(),
            project: None,
            accounts: Accounts::default(),
            notice: None,
            drive: drive::State::default(),
            github: github::State::default(),
            source: None,
            token,
            token_sub,
            client_id,
            search,
            last_ticket: 0,
        }
    }

    pub fn subscribe(
        &self,
        window: &mut Window,
        cx: &mut Context<PromptLens>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe_in(
                &self.client_id,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => github::save_client_id(this, window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe_in(&self.search, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ]
    }

    pub fn set_placeholders(&self, l: L, window: &mut Window, cx: &mut Context<PromptLens>) {
        self.token.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.projects_gh_token_label"), window, cx)
        });
        self.client_id.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.projects_gh_client_id_label"), window, cx)
        });
        self.search.update(cx, |i, cx| {
            i.set_placeholder(l.t("ui.projects_gh_search"), window, cx)
        });
    }
}

/// Campo mascarado do token. Enter usa o token.
fn token_input(
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    l: L,
) -> (Entity<InputState>, Subscription) {
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .masked(true)
            .placeholder(l.t("ui.projects_gh_token_label"))
    });
    let sub = cx.subscribe_in(
        &input,
        window,
        |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => github::use_token(this, window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        },
    );
    (input, sub)
}

/// Troca o campo do token por um novo: apagar o texto deixaria o token no desfazer.
fn reset_token(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let l = this.st.read(cx).l();
    let (input, sub) = token_input(window, cx, l);
    this.areas.projects.token = input;
    this.areas.projects.token_sub = sub;
}

/// Número de um pedido novo.
fn ticket(this: &mut PromptLens) -> u64 {
    this.areas.projects.last_ticket += 1;
    this.areas.projects.last_ticket
}

/// Zera a tela quando o projeto mudou e devolve o projeto atual.
fn sync(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) -> Option<String> {
    let project = this.st.read(cx).project_key();
    if this.areas.projects.project != project {
        drive::abandon(this, cx);
        github::abandon(this, cx);
        reset_token(this, window, cx);
        let view = &mut this.areas.projects;
        view.project.clone_from(&project);
        view.screen = Screen::Start;
        view.notice = None;
        view.drive = drive::State::default();
        view.github = github::State::default();
        view.source = None;
    }
    project
}

fn sources(this: &PromptLens, cx: &Context<PromptLens>) -> Option<ProjectSources> {
    this.agents(cx)?.sources().cloned()
}

/// Avisa as outras janelas de que os vínculos mudaram.
fn ring(this: &PromptLens, cx: &Context<PromptLens>) {
    if let Some(hub) = this.agents(cx) {
        hub.ring();
    }
}

/// Lê as contas no cofre, fora da thread da interface.
fn load_accounts(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    this.run_agent(
        window,
        cx,
        |hub| async move {
            let sources = hub.sources()?.clone();
            promptlens_core::runtime::shared()
                .spawn_blocking(move || {
                    Some((
                        sources.drive_accounts().ok()?,
                        sources.github_accounts().ok()?,
                    ))
                })
                .await
                .ok()
                .flatten()
        },
        |this, read, window, cx| {
            this.areas.projects.accounts = read.map_or(Accounts::Failed, |(drive, github)| {
                Accounts::Read { drive, github }
            });
            github::accounts_changed(this, window, cx);
        },
    );
}

/// Abre uma tela da área.
fn open(this: &mut PromptLens, screen: Screen, window: &mut Window, cx: &mut Context<PromptLens>) {
    sync(this, window, cx);
    reset_token(this, window, cx);
    let view = &mut this.areas.projects;
    view.screen = screen;
    view.notice = None;
    view.drive.failure = None;
    if screen != Screen::Source {
        view.source = None;
    }
    match screen {
        Screen::Drive => load_accounts(this, window, cx),
        Screen::GitHub => {
            let saved = this
                .st
                .read(cx)
                .prefs
                .github_oauth_client_id
                .clone()
                .unwrap_or_default();
            let input = this.areas.projects.client_id.clone();
            input.update(cx, |i, cx| i.set_value(saved, window, cx));
            github::accounts_changed(this, window, cx);
            load_accounts(this, window, cx);
        }
        Screen::Start | Screen::Local | Screen::Source => {}
    }
    focus_step(this, window, cx);
    cx.notify();
}

/// Fim de um vínculo novo: volta ao começo com o foco na primeira fonte vinculada.
fn linked(
    this: &mut PromptLens,
    links: &[SourceRef],
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    ring(this, cx);
    open(this, Screen::Start, window, cx);
    this.areas.projects.notice = Some(Notice::Linked(links.len()));
    if let Some(first) = links.first() {
        focus(this, &source_key(&first.id), window, cx);
    }
}

fn source_key(id: &str) -> String {
    format!("projects-src:{id}")
}

/// Move o foco só quando a área está visível.
fn focus(this: &mut PromptLens, key: &str, window: &mut Window, cx: &mut Context<PromptLens>) {
    if visible(this, cx) {
        this.focus.get(key, cx).focus(window, cx);
    }
}

fn focus_input(input: &Entity<InputState>, window: &mut Window, cx: &mut Context<PromptLens>) {
    input.update(cx, |i, cx| i.focus(window, cx));
}

fn visible(this: &PromptLens, cx: &Context<PromptLens>) -> bool {
    let s = this.st.read(cx);
    s.mode == Mode::Workbench && s.tab == Tab::Projects
}

/// Foco no campo principal da etapa aberta.
fn focus_step(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if !visible(this, cx) {
        return;
    }
    match this.areas.projects.screen {
        Screen::Start if this.areas.projects.project.is_some() => {
            focus(this, "projects-card-drive", window, cx);
        }
        Screen::Start => focus(this, "projects-new-folder", window, cx),
        Screen::Local => focus(this, "projects-local-add", window, cx),
        Screen::Drive => drive::focus_step(this, window, cx),
        Screen::GitHub => github::focus_step(this, window, cx),
        Screen::Source => source::focus_step(this, window, cx),
    }
}

/// Ação principal da tela (`Ctrl+Enter`).
pub fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let project = sync(this, window, cx);
    match this.areas.projects.screen {
        Screen::Start if project.is_none() => this.pick_folder(window, cx),
        Screen::Start => {}
        Screen::Local => this.pick_folder(window, cx),
        Screen::Drive => drive::confirm(this, window, cx),
        Screen::GitHub => github::confirm(this, window, cx),
        Screen::Source => source::confirm(this, window, cx),
    }
}

/// `Esc`: verdadeiro se voltou um passo dentro da área.
pub fn back(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) -> bool {
    sync(this, window, cx);
    let handled = match this.areas.projects.screen {
        Screen::Start => return false,
        Screen::Drive => drive::back(this, window, cx),
        Screen::GitHub => github::back(this, window, cx),
        Screen::Local | Screen::Source => false,
    };
    if !handled {
        open(this, Screen::Start, window, cx);
    }
    cx.notify();
    true
}

/// A área acabou de ser aberta.
pub fn entered(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    sync(this, window, cx);
    load_accounts(this, window, cx);
    focus_step(this, window, cx);
}

pub fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    width: f32,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let Some(hub) = s.agents() else {
        return area::frame("projects", ui, width, div(), area::unavailable(ui, s));
    };
    let Some(sources) = hub.sources() else {
        let main = div().child(error_note(ui, ui.l.t("ui.projects_unavailable")));
        return area::frame("projects", ui, width, div(), main);
    };
    let Some(project) = s.project_key() else {
        let (side, main) = no_project(this, ui, s, cx);
        return area::frame("projects", ui, width, side, main);
    };
    let view = &this.areas.projects;
    // Estado de outro projeto não é desenhado.
    let current = view.project.as_ref() == Some(&project);
    let screen = if current { view.screen } else { Screen::Start };
    let links = sources.sources_for(&project);
    let parts = match screen {
        Screen::Start => (
            None,
            ui.l.t("ui.projects_add"),
            start(this, ui, sources, &links, cx),
        ),
        Screen::Local => (None, ui.l.t("ui.projects_local"), local(this, ui, s, cx)),
        Screen::Drive => {
            let body = drive::render(this, ui, s, sources, cx);
            (None, ui.l.t("ui.projects_drive"), body)
        }
        Screen::GitHub => github::render(this, ui, s, sources, cx),
        Screen::Source => source::render(this, ui, sources, &links, cx),
    };
    let (side, title, body) = parts;
    let side = side.unwrap_or_else(|| side_column(this, ui, s, sources, &links, screen, cx));
    let notice = view.notice.filter(|_| current).map(|notice| match notice {
        Notice::Info(key) => area::notice(ui, ui.l.t(key)),
        Notice::Error(key) => error_note(ui, ui.l.t(key)),
        Notice::Linked(count) => area::notice(
            ui,
            counted(
                ui.l,
                count,
                "ui.projects_linked_one",
                "ui.projects_linked_many",
            ),
        ),
    });
    let main = div()
        .child(area::main_title(ui, title))
        .children(notice)
        .child(body);
    area::frame("projects", ui, width, side, main)
}

/// Coluna central: origens, "Adicionar fonte" e as fontes deste projeto.
fn side_column(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    sources: &ProjectSources,
    links: &[SourceRef],
    screen: Screen,
    cx: &Context<PromptLens>,
) -> Div {
    let item = |id: &'static str, glyph, label: &'static str, target: Screen| {
        area::side_item(
            ui,
            id,
            glyph,
            ui.l.t(label),
            screen == target,
            this.focus.get(id, cx),
        )
        .on_activate(cx, move |this, window, cx| open(this, target, window, cx))
    };
    let open_source = this
        .areas
        .projects
        .source
        .as_ref()
        .filter(|_| screen == Screen::Source)
        .map(source::Detail::id);
    let mask = if s.prefs.mask_secrets {
        ui.l.t("ui.area_mask_on")
    } else {
        ui.l.t("ui.area_mask_off")
    };
    div()
        .child(area::side_header(
            ui,
            ui.l.t("ui.projects_sources"),
            ui.l.f(
                "ui.projects_side_subtitle",
                &[("project", &s.project_name())],
            ),
        ))
        .child(item(
            "projects-drive",
            "▤",
            "ui.projects_drive",
            Screen::Drive,
        ))
        .child(item(
            "projects-github",
            "⑂",
            "ui.projects_github",
            Screen::GitHub,
        ))
        .child(item(
            "projects-local",
            "▣",
            "ui.projects_local",
            Screen::Local,
        ))
        .child(
            area::side_action(
                ui,
                "projects-add",
                ui.l.t("ui.projects_add"),
                this.focus.get("projects-add", cx),
            )
            .on_activate(cx, |this, window, cx| open(this, Screen::Start, window, cx)),
        )
        .child(group(ui, ui.l.t("ui.area_project_context")).pt(px(8.)))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .px(px(4.))
                .child(ui.label("⛨"))
                .child(ui.label(mask).text_color(ui.p.text()).min_w_0()),
        )
        .children(links.iter().map(|link| {
            let health = sources.health(&link.id);
            let key = source_key(&link.id);
            let glyph = match link.kind {
                _ if health.is_some_and(SourceState::ends_access) => "⚠",
                SourceKind::Drive => "▤",
                SourceKind::GitHub => "⑂",
            };
            let id = link.id.clone();
            area::row(
                ui,
                SharedString::from(key.clone()),
                glyph,
                link.name.clone(),
                source_line(ui.l, link, health),
                this.focus.get(key, cx),
            )
            .when(open_source == Some(link.id.as_str()), |d| {
                d.bg(ui.p.primary_tint())
            })
            .on_activate(cx, move |this, window, cx| {
                source::open_detail(this, id.clone(), window, cx);
            })
        }))
        .when(links.is_empty(), |d| {
            d.child(muted(ui, ui.l.t("ui.projects_none_linked")).px(px(4.)))
        })
}

fn start(
    this: &PromptLens,
    ui: &Ui,
    sources: &ProjectSources,
    links: &[SourceRef],
    cx: &Context<PromptLens>,
) -> Div {
    let card = |id: &'static str, title, text, go, target: Screen| {
        let button = ui
            .btn_secondary(id, ui.l.t(go), this.focus.get(id, cx))
            .on_activate(cx, move |this, window, cx| open(this, target, window, cx));
        area::panel(ui)
            .child(ui.title_md(ui.l.t(title)))
            .child(ui.body_sm(ui.l.t(text)))
            .child(inline(button))
    };
    stack()
        .children(store_warning(sources.load_state()).map(|key| error_note(ui, ui.l.t(key))))
        .when(links.is_empty(), |d| {
            d.child(muted(ui, ui.l.t("ui.projects_none_linked")))
        })
        .child(card(
            "projects-card-drive",
            "ui.projects_drive",
            "ui.projects_drive_body",
            "ui.projects_drive_go",
            Screen::Drive,
        ))
        .child(card(
            "projects-card-github",
            "ui.projects_github",
            "ui.projects_gh_body",
            "ui.projects_gh_go",
            Screen::GitHub,
        ))
        .child(card(
            "projects-card-local",
            "ui.projects_local",
            "ui.projects_local_body",
            "ui.projects_local_go",
            Screen::Local,
        ))
        .child(area::notice(ui, ui.l.t("ui.projects_note")))
        .child(muted(ui, ui.l.t("ui.projects_read_only")))
}

fn local(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> Div {
    let path = s
        .project_path()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    stack()
        .child(
            area::panel(ui)
                .child(ui.title_md(s.project_name()).truncate())
                .child(ui.body_sm(path))
                .child(ui.body_sm(ui.l.t("ui.projects_local_body"))),
        )
        .child(inline(
            ui.btn_secondary(
                "projects-local-add",
                ui.l.t("ui.projects_add_folder"),
                this.focus.get("projects-local-add", cx),
            )
            .on_activate(cx, |this, window, cx| this.pick_folder(window, cx)),
        ))
}

fn no_project(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> (Div, Div) {
    let side = div().child(area::side_header(
        ui,
        ui.l.t("ui.projects_sources"),
        ui.l.t("ui.projects_no_project_title"),
    ));
    let add = area::cta(
        ui,
        "projects-new-folder",
        ui.l.t("ui.projects_add_folder"),
        true,
        this.focus.get("projects-new-folder", cx),
    )
    .on_activate(cx, |this, window, cx| this.pick_folder(window, cx));
    let recents = s.projects.iter().take(8).map(|project| {
        let key = format!("projects-pick:{}", project.key);
        let chosen = project.clone();
        area::row(
            ui,
            SharedString::from(key.clone()),
            "▣",
            project.name.clone(),
            project.path.clone(),
            this.focus.get(key, cx),
        )
        .on_activate(cx, move |this, window, cx| {
            let text = this.composer_text(cx);
            let chosen = chosen.clone();
            this.st
                .update(cx, |s, cx| s.select_project(Some(chosen), text, cx));
            open(this, Screen::Start, window, cx);
        })
    });
    let main = div()
        .child(area::main_title(ui, ui.l.t("ui.projects_no_project_title")))
        .child(area::notice(ui, ui.l.t("ui.projects_no_project_body")))
        .child(add)
        .when(!s.projects.is_empty(), |d| {
            d.child(group(ui, ui.l.t("ui.projects_recents")))
                .child(stack().gap(px(4.)).children(recents))
        });
    (side, main)
}

// --- Peças ---

fn stack() -> Div {
    div().flex().flex_col().gap(px(14.))
}

/// Botões em linha, sem esticar na largura da coluna.
fn inline(child: Stateful<Div>) -> Div {
    div().flex().flex_wrap().gap(px(8.)).child(child)
}

fn group(ui: &Ui, text: impl Into<SharedString>) -> Div {
    ui.micro(text).text_color(ui.p.muted())
}

fn muted(ui: &Ui, text: impl Into<SharedString>) -> Div {
    ui.body_sm(text).text_color(ui.p.muted())
}

/// Aviso de problema: símbolo além da cor.
fn error_note(ui: &Ui, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    area::notice(ui, format!("⚠ {text}")).border_color(ui.p.danger())
}

/// Linha sem ação: aparece, mas não recebe foco.
fn static_row(
    ui: &Ui,
    glyph: &'static str,
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(5.))
        .py(px(10.))
        .child(
            div()
                .w(px(32.))
                .flex_none()
                .flex()
                .justify_center()
                .child(ui.label(glyph)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(ui.title_md(title).text_color(ui.p.muted()).truncate())
                .child(ui.body_sm(subtitle)),
        )
}

/// Etiqueta só de leitura.
fn tag(ui: &Ui, glyph: &'static str, label: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .px(px(10.))
        .py(px(5.))
        .rounded(px(crate::theme::RADIUS_MD))
        .border_1()
        .border_color(ui.p.border())
        .bg(ui.p.card())
        .child(ui.label(glyph))
        .child(
            ui.label(label)
                .text_color(ui.p.text())
                .font_weight(FontWeight::MEDIUM)
                .truncate(),
        )
}

// --- Decisões ---

fn counted(l: L, count: usize, one: &'static str, many: &'static str) -> String {
    if count == 1 {
        l.t(one).to_string()
    } else {
        l.f(many, &[("count", &count.to_string())])
    }
}

fn short_sha(revision: &str) -> String {
    revision.chars().take(7).collect()
}

fn kind_key(mime: &str) -> &'static str {
    match mime {
        "application/vnd.google-apps.document" => "ui.projects_kind_doc",
        "application/vnd.google-apps.spreadsheet" | "text/csv" => "ui.projects_kind_sheet",
        "application/vnd.google-apps.presentation" => "ui.projects_kind_slides",
        "application/json" => "ui.projects_kind_text",
        _ if mime.starts_with("text/") => "ui.projects_kind_text",
        _ => "ui.projects_kind_other",
    }
}

/// Problema conhecido de uma fonte. Nulo: nada a avisar.
fn health_key(health: Option<SourceState>) -> Option<&'static str> {
    Some(match health? {
        SourceState::Ok => return None,
        SourceState::Offline { .. } => "ui.projects_state_offline",
        SourceState::Revoked
        | SourceState::Removed
        | SourceState::NoAccess
        | SourceState::ReauthRequired => "ui.projects_state_lost",
        SourceState::TooLarge => "ui.projects_state_large",
        SourceState::Unsupported => "ui.projects_state_unsupported",
        SourceState::RateLimited { .. } | SourceState::Failed { .. } => "ui.projects_state_failed",
    })
}

/// Segunda linha de uma fonte: o problema ou de onde ela veio.
fn source_line(l: L, link: &SourceRef, health: Option<SourceState>) -> String {
    if let Some(key) = health_key(health) {
        return l.t(key).to_string();
    }
    match link.kind {
        SourceKind::Drive => l.t(kind_key(&link.mime_type)).to_string(),
        SourceKind::GitHub => format!(
            "{} · {}",
            link.container.as_deref().unwrap_or_default(),
            short_sha(&link.revision)
        ),
    }
}

fn store_warning(state: &StoreLoadState) -> Option<&'static str> {
    match state {
        StoreLoadState::Ready => None,
        StoreLoadState::RecoveredFromCorrupt(_) => Some("ui.projects_recovered"),
        StoreLoadState::FutureSchema(_) | StoreLoadState::Unreadable => {
            Some("ui.projects_store_locked")
        }
    }
}

/// O arquivo de vínculos não pode ser gravado por esta versão.
fn store_locked(state: &StoreLoadState) -> bool {
    matches!(
        state,
        StoreLoadState::FutureSchema(_) | StoreLoadState::Unreadable
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use promptlens_core::remote::AccountRef;

    fn link(kind: SourceKind) -> SourceRef {
        SourceRef {
            id: "f1".into(),
            project_key: "p".into(),
            kind,
            account: AccountRef::new("github", "1"),
            item_id: "9".into(),
            name: "a.rs".into(),
            path: None,
            revision: "84fa2cd0000".into(),
            mime_type: "application/vnd.google-apps.document".into(),
            linked_at: 0,
            read_at: None,
            container: Some("atlas/mobile".into()),
            branch: None,
        }
    }

    #[test]
    fn source_line_shows_problem_before_origin() {
        let l = L(Lang::PtBr);
        assert_eq!(
            source_line(l, &link(SourceKind::GitHub), Some(SourceState::Ok)),
            "atlas/mobile · 84fa2cd"
        );
        assert_eq!(source_line(l, &link(SourceKind::Drive), None), "Documento");
        assert_eq!(
            source_line(l, &link(SourceKind::Drive), Some(SourceState::NoAccess)),
            "Acesso perdido"
        );
        assert_eq!(
            source_line(
                l,
                &link(SourceKind::GitHub),
                Some(SourceState::Offline { copy_from: None })
            ),
            "Sem conexão"
        );
    }

    #[test]
    fn counted_uses_singular_only_for_one() {
        let l = L(Lang::En);
        let count = |n| counted(l, n, "ui.projects_linked_one", "ui.projects_linked_many");
        assert_eq!(count(1), "1 source linked.");
        assert_eq!(count(2), "2 sources linked.");
    }

    #[test]
    fn locked_store_warns_and_blocks() {
        assert_eq!(store_warning(&StoreLoadState::Ready), None);
        assert!(!store_locked(&StoreLoadState::Ready));
        assert!(store_locked(&StoreLoadState::FutureSchema(9)));
        assert!(store_warning(&StoreLoadState::Unreadable).is_some());
    }
}
