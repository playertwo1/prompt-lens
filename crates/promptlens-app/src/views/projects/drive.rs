//! Google Drive: conectar pelo navegador, escolher documentos, vincular, reconectar e desconectar.

use super::{
    Accounts, Notice, Screen, counted, error_note, focus, group, health_key, inline, kind_key,
    linked, load_accounts, muted, ring, sources, stack, static_row, store_locked, sync, tag,
    ticket,
};
use crate::app::PromptLens;
use crate::i18n::L;
use crate::state::AppState;
use crate::views::area;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{Context, Div, ParentElement, SharedString, Styled, Window, div, prelude::*, px};
use promptlens_core::remote::{
    AccountRef, DisconnectOutcome, DriveAccount, DriveChoice, DriveConnection, DriveFailure,
    LinkFailure, ProjectSources, ReturnPage,
};
use promptlens_platform::protect::open_web_page;

#[derive(Default)]
pub(super) struct State {
    /// Pedido esperando o navegador.
    pub(super) waiting: Option<u64>,
    /// Documentos devolvidos pelo seletor, ainda não vinculados.
    connection: Option<DriveConnection>,
    linking: Option<u64>,
    pub(super) failure: Option<&'static str>,
}

/// Fecha a espera pelo navegador, quando a tela que a pediu vai embora.
pub(super) fn abandon(this: &mut PromptLens, cx: &mut Context<PromptLens>) {
    if this.areas.projects.drive.waiting.is_some()
        && let Some(sources) = sources(this, cx)
    {
        sources.cancel_drive();
    }
}

/// Abre o consentimento no navegador. Com `reconnect`, mantém a conta dos vínculos.
pub(super) fn connect(
    this: &mut PromptLens,
    reconnect: Option<AccountRef>,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if sync(this, window, cx).is_none() {
        return;
    }
    let page = return_page(this.st.read(cx).l());
    let ticket = ticket(this);
    let drive = &mut this.areas.projects.drive;
    drive.waiting = Some(ticket);
    drive.failure = None;
    drive.connection = None;
    this.areas.projects.notice = None;
    focus(this, "projects-drive-cancel", window, cx);
    let reconnecting = reconnect.is_some();
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            match hub.sources().cloned() {
                Some(sources) => sources.connect_drive(reconnect, page, open_web_page).await,
                None => Err(DriveFailure::Unavailable),
            }
        },
        move |this, result, window, cx| {
            sync(this, window, cx);
            if this.areas.projects.drive.waiting != Some(ticket) {
                return;
            }
            this.areas.projects.drive.waiting = None;
            match result {
                Ok(connection) => connected(this, connection, reconnecting, window, cx),
                Err(failure) => {
                    this.areas.projects.drive.failure = Some(failure_key(failure));
                    refocus_screen(this, window, cx);
                }
            }
            // A conta pode ter sido guardada mesmo sem documento escolhido.
            load_accounts(this, window, cx);
            ring(this, cx);
        },
    );
    cx.notify();
}

fn connected(
    this: &mut PromptLens,
    connection: DriveConnection,
    reconnecting: bool,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if reconnecting {
        this.areas.projects.notice = Some(Notice::Info("ui.projects_drive_reconnected"));
        if this.areas.projects.screen == Screen::Source {
            super::source::read(this, false, window, cx);
        } else {
            refocus_screen(this, window, cx);
        }
        return;
    }
    this.areas.projects.drive.connection = Some(connection);
    refocus_screen(this, window, cx);
}

/// Foco na etapa que a resposta abriu, se a pessoa ainda está nela.
fn refocus_screen(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    match this.areas.projects.screen {
        Screen::Drive => focus_step(this, window, cx),
        Screen::Source => super::source::focus_step(this, window, cx),
        _ => {}
    }
}

pub(super) fn cancel(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    abandon(this, cx);
    this.areas.projects.drive.waiting = None;
    refocus_screen(this, window, cx);
    cx.notify();
}

fn choice_key(file_id: &str) -> String {
    format!("projects-choice:{file_id}")
}

pub(super) fn focus_step(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let can_connect =
        sources(this, cx).is_some_and(|s| s.is_drive_configured() && !store_locked(s.load_state()));
    let drive = &this.areas.projects.drive;
    let key = if drive.waiting.is_some() {
        "projects-drive-cancel".to_string()
    } else if let Some(connection) = &drive.connection {
        connection
            .choices
            .iter()
            .find(|choice| choice.is_linkable())
            .map_or_else(
                || "projects-drive".to_string(),
                |choice| choice_key(&choice.file_id),
            )
    } else if can_connect {
        "projects-drive-connect".to_string()
    } else {
        "projects-drive".to_string()
    };
    focus(this, &key, window, cx);
}

fn configured(this: &PromptLens, cx: &Context<PromptLens>) -> bool {
    sources(this, cx).is_some_and(|sources| sources.is_drive_configured())
}

pub(super) fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let drive = &this.areas.projects.drive;
    if drive.waiting.is_some() {
        return;
    }
    if drive.connection.is_some() {
        link(this, window, cx);
    } else if configured(this, cx) {
        connect(this, None, window, cx);
    }
}

/// `Esc`: desiste da espera ou da escolha.
pub(super) fn back(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) -> bool {
    if this.areas.projects.drive.waiting.is_some() {
        cancel(this, window, cx);
        return true;
    }
    if this.areas.projects.drive.connection.take().is_some() {
        focus_step(this, window, cx);
        return true;
    }
    false
}

fn link(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(project) = sync(this, window, cx) else {
        return;
    };
    let drive = &this.areas.projects.drive;
    if drive.linking.is_some() {
        return;
    }
    let Some(connection) = drive
        .connection
        .clone()
        .filter(|connection| selected_count(&connection.choices) > 0)
    else {
        return;
    };
    let ticket = ticket(this);
    this.areas.projects.drive.linking = Some(ticket);
    this.areas.projects.drive.failure = None;
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            match hub.sources() {
                Some(sources) => sources.link_drive(&project, &connection).await,
                None => Err(LinkFailure::SaveFailed),
            }
        },
        move |this, result, window, cx| {
            sync(this, window, cx);
            if this.areas.projects.drive.linking != Some(ticket) {
                ring(this, cx);
                return;
            }
            this.areas.projects.drive.linking = None;
            match result {
                Ok(links) => {
                    this.areas.projects.drive.connection = None;
                    linked(this, &links, window, cx);
                }
                Err(failure) => {
                    this.areas.projects.drive.failure = Some(link_failure_key(failure));
                }
            }
        },
    );
    cx.notify();
}

fn disconnect(
    this: &mut PromptLens,
    account: DriveAccount,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if !this.confirm_click(&disconnect_key(&account.id), cx) {
        return;
    }
    sync(this, window, cx);
    this.areas.projects.drive.waiting = None;
    let reference = account.reference();
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            match hub.sources() {
                Some(sources) => sources.disconnect_drive(&account).await,
                None => DisconnectOutcome::NotSaved,
            }
        },
        move |this, outcome, window, cx| {
            sync(this, window, cx);
            let drive = &mut this.areas.projects.drive;
            if drive
                .connection
                .as_ref()
                .is_some_and(|c| c.account.reference() == reference)
            {
                drive.connection = None;
            }
            this.areas.projects.notice = match outcome {
                DisconnectOutcome::Done => None,
                DisconnectOutcome::Unconfirmed => {
                    Some(Notice::Error("ui.projects_drive_unconfirmed"))
                }
                DisconnectOutcome::NotSaved => {
                    Some(Notice::Error("ui.projects_disconnect_not_saved"))
                }
            };
            ring(this, cx);
            load_accounts(this, window, cx);
            refocus_screen(this, window, cx);
        },
    );
    cx.notify();
}

fn disconnect_key(account: &str) -> String {
    format!("projects-drive-off:{account}")
}

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    sources: &ProjectSources,
    cx: &Context<PromptLens>,
) -> Div {
    let drive = &this.areas.projects.drive;
    let failure = drive.failure.map(|key| error_note(ui, ui.l.t(key)));
    if drive.waiting.is_some() {
        return stack().child(waiting(this, ui, cx));
    }
    if let Some(connection) = &drive.connection {
        return picker(this, ui, s, connection, drive.linking.is_some(), cx).children(failure);
    }
    let accounts = this.areas.projects.accounts.drive();
    let configured = sources.is_drive_configured();
    let body = stack().child(ui.body_sm(ui.l.t("ui.projects_drive_body")));
    let body = if configured {
        let label = if accounts.is_empty() {
            "ui.projects_drive_connect"
        } else {
            "ui.projects_drive_choose"
        };
        let enabled = !store_locked(sources.load_state());
        body.child(area::notice(ui, ui.l.t("ui.projects_drive_only")))
            .children(failure)
            .child(
                area::cta(
                    ui,
                    "projects-drive-connect",
                    ui.l.t(label),
                    enabled,
                    this.focus.get("projects-drive-connect", cx),
                )
                .when(enabled, |b| {
                    b.on_activate(cx, |this, window, cx| connect(this, None, window, cx))
                }),
            )
    } else {
        body.child(area::notice(ui, ui.l.t("ui.projects_drive_off")))
            .children(failure)
    };
    body.children(account_list(this, ui, configured, cx))
}

/// Espera pelo navegador, com cancelamento.
pub(super) fn waiting(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Div {
    area::panel(ui)
        .child(ui.body_sm(ui.l.t("ui.projects_drive_waiting")))
        .child(inline(
            ui.btn_secondary(
                "projects-drive-cancel",
                ui.l.t("ui.projects_cancel"),
                this.focus.get("projects-drive-cancel", cx),
            )
            .on_activate(cx, cancel),
        ))
}

fn account_list(
    this: &PromptLens,
    ui: &Ui,
    configured: bool,
    cx: &Context<PromptLens>,
) -> Option<Div> {
    let accounts = match &this.areas.projects.accounts {
        Accounts::NotRead => {
            return Some(muted(ui, ui.l.t("ui.projects_loading_accounts")));
        }
        Accounts::Failed => return Some(vault_failed(this, ui, cx)),
        Accounts::Read { drive, .. } if drive.is_empty() => return None,
        Accounts::Read { drive, .. } => drive,
    };
    let rows = accounts.iter().map(|account| {
        let key = disconnect_key(&account.id);
        let armed = this.armed.as_deref() == Some(key.as_str());
        let off = {
            let account = account.clone();
            ui.btn_confirm(
                SharedString::from(key.clone()),
                ui.l.t("ui.projects_disconnect"),
                armed,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                disconnect(this, account.clone(), window, cx);
            })
        };
        let again = configured.then(|| {
            let key = format!("projects-drive-again:{}", account.id);
            let reference = account.reference();
            ui.btn_secondary(
                SharedString::from(key.clone()),
                ui.l.t("ui.projects_reconnect"),
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                connect(this, Some(reference.clone()), window, cx);
            })
        });
        area::panel(ui)
            .child(ui.title_md(account.name.clone()).truncate())
            .child(ui.body_sm(account.email.clone()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(again)
                    .child(off),
            )
            .when(armed, |d| {
                d.child(ui.body_sm(ui.l.t("ui.projects_drive_disconnect_body")))
            })
    });
    Some(
        stack()
            .gap(px(8.))
            .child(group(ui, ui.l.t("ui.projects_drive_accounts")))
            .children(rows),
    )
}

/// O cofre não respondeu: explica e deixa tentar de novo.
pub(super) fn vault_failed(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Div {
    stack()
        .gap(px(8.))
        .child(error_note(ui, ui.l.t("ui.projects_vault_failed")))
        .child(inline(
            ui.btn_secondary(
                "projects-vault-retry",
                ui.l.t("ui.projects_retry"),
                this.focus.get("projects-vault-retry", cx),
            )
            .on_activate(cx, load_accounts),
        ))
}

/// Documentos devolvidos pelo seletor oficial: nada é vinculado antes do botão.
fn picker(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    connection: &DriveConnection,
    linking: bool,
    cx: &Context<PromptLens>,
) -> Div {
    let rows = connection.choices.iter().map(|choice| {
        let title = choice_name(ui.l, choice);
        let detail = choice_detail(ui.l, choice);
        if !choice.is_linkable() {
            return static_row(ui, "⚠", title, detail).into_any_element();
        }
        let key = choice_key(&choice.file_id);
        let file_id = choice.file_id.clone();
        let glyph = if choice.selected { "✓" } else { "▤" };
        area::row(
            ui,
            SharedString::from(key.clone()),
            glyph,
            title,
            detail,
            this.focus.get(key, cx),
        )
        .when(choice.selected, |d| d.bg(ui.p.primary_tint()))
        .on_activate(cx, move |this, _, cx| {
            if let Some(connection) = &mut this.areas.projects.drive.connection {
                connection.toggle(&file_id);
                cx.notify();
            }
        })
        .into_any_element()
    });
    let count = selected_count(&connection.choices);
    let label = if count == 0 {
        ui.l.t("ui.projects_link_none").to_string()
    } else {
        counted(ui.l, count, "ui.projects_link_one", "ui.projects_link_many")
    };
    let enabled = count > 0 && !linking;
    stack()
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_between()
                .gap(px(8.))
                .child(tag(ui, "▣", s.project_name()))
                .child(tag(ui, "◉", connection.account.name.clone())),
        )
        .child(ui.headline_lg(ui.l.t("ui.projects_drive_choose")))
        .child(group(ui, ui.l.t("ui.projects_pick_group")))
        .child(stack().gap(px(4.)).children(rows))
        .child(group(ui, ui.l.t("ui.projects_access_group")))
        .child(
            area::panel(ui)
                .child(ui.title_md(ui.l.t("ui.projects_access_title")))
                .child(ui.body_sm(ui.l.t("ui.projects_access_body"))),
        )
        .child(
            area::cta(
                ui,
                "projects-drive-link",
                format!("✓ {label}"),
                enabled,
                this.focus.get("projects-drive-link", cx),
            )
            .when(enabled, |b| b.on_activate(cx, link)),
        )
}

// --- Decisões ---

fn choice_name(l: L, choice: &DriveChoice) -> String {
    choice
        .item
        .as_ref()
        .map(|item| item.name.trim())
        .filter(|name| !name.is_empty())
        .map_or_else(|| l.t("ui.projects_kind_other").to_string(), str::to_string)
}

/// O motivo de não poder vincular, ou o tipo do documento.
fn choice_detail(l: L, choice: &DriveChoice) -> SharedString {
    let problem = health_key(Some(choice.state));
    let mime = choice
        .item
        .as_ref()
        .map(|item| item.mime_type.as_str())
        .unwrap_or_default();
    l.t(problem.unwrap_or_else(|| kind_key(mime)))
}

fn selected_count(choices: &[DriveChoice]) -> usize {
    choices
        .iter()
        .filter(|choice| choice.selected && choice.is_linkable())
        .count()
}

/// Página que o navegador mostra na volta do consentimento.
fn return_page(l: L) -> ReturnPage {
    let page = |key: &'static str| {
        format!(
            "<!doctype html><meta charset=\"utf-8\"><title>PromptLens</title>\
             <body style=\"font-family:sans-serif;padding:32px\"><p>{}</p>",
            l.t(key)
        )
    };
    ReturnPage {
        accepted: page("ui.projects_return_ok"),
        refused: page("ui.projects_return_refused"),
    }
}

fn failure_key(failure: DriveFailure) -> &'static str {
    match failure {
        DriveFailure::NotConfigured => "ui.projects_drive_fail_refused",
        DriveFailure::Cancelled => "ui.projects_drive_fail_cancelled",
        DriveFailure::TimedOut => "ui.projects_drive_fail_timeout",
        DriveFailure::BrowserFailed => "ui.projects_drive_fail_browser",
        DriveFailure::Unavailable => "ui.projects_drive_fail_unavailable",
        DriveFailure::Offline => "ui.projects_drive_fail_offline",
        DriveFailure::NothingPicked => "ui.projects_drive_fail_nothing",
        DriveFailure::WrongAccount => "ui.projects_drive_fail_account",
        DriveFailure::SaveFailed => "ui.projects_fail_save",
        DriveFailure::Unexpected => "ui.projects_drive_fail_unexpected",
    }
}

pub(super) fn link_failure_key(failure: LinkFailure) -> &'static str {
    match failure {
        LinkFailure::AccountGone => "ui.projects_link_gone",
        LinkFailure::Invalid => "ui.projects_link_invalid",
        LinkFailure::SaveFailed => "ui.projects_fail_save",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use promptlens_core::remote::SourceState;

    fn choice(state: SourceState, selected: bool) -> DriveChoice {
        DriveChoice {
            file_id: "f".into(),
            item: None,
            state,
            selected,
        }
    }

    #[test]
    fn return_page_is_translated() {
        let page = return_page(L(Lang::En));
        assert!(page.accepted.contains("Account connected."));
        assert!(page.refused.contains("was not completed"));
        assert!(
            return_page(L(Lang::PtBr))
                .accepted
                .contains("Conta conectada.")
        );
    }

    #[test]
    fn unreadable_choice_is_named_explained_and_not_counted() {
        let l = L(Lang::PtBr);
        let blocked = choice(SourceState::Unsupported, true);
        assert_eq!(choice_name(l, &blocked), "Arquivo");
        assert_eq!(choice_detail(l, &blocked), "Não suportado");
        assert_eq!(selected_count(&[blocked]), 0);
    }
}
