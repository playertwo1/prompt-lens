//! Uma fonte vinculada: origem, revisão, texto lido, atualização no GitHub e desvincular.

use super::drive::waiting;
use super::{
    Notice, Screen, counted, error_note, focus, group, inline, muted, open, reset_token, ring,
    short_sha, sources, stack, sync, tag, ticket,
};
use crate::app::PromptLens;
use crate::state::ago;
use crate::views::area;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{Context, Div, ParentElement, SharedString, Styled, Window, div, prelude::*, px};
use promptlens_core::remote::{
    ProjectSources, SourceKind, SourceOrigin, SourceReadResult, SourceRef, SourceState,
    SourceUpdate, excerpts_of,
};
use promptlens_core::skills::export::{DiffKind, DiffLine, line_diff};

/// Trechos desenhados por vez.
const PREVIEW_STEP: usize = 30;
/// Linhas mudadas desenhadas na comparação.
const MAX_CHANGES: usize = 120;

#[derive(Default)]
enum Check {
    #[default]
    Idle,
    Checking(u64),
    Done {
        /// O vínculo comparado: a aprovação vale para ele.
        source: Box<SourceRef>,
        update: SourceUpdate,
        changes: Vec<DiffLine>,
    },
}

pub(super) struct Detail {
    id: String,
    /// Último pedido desta fonte.
    ticket: u64,
    loading: bool,
    result: Option<SourceReadResult>,
    excerpts: Vec<String>,
    shown: usize,
    origin: Option<SourceOrigin>,
    check: Check,
    failure: Option<&'static str>,
}

impl Detail {
    fn new(id: String) -> Self {
        Self {
            id,
            ticket: 0,
            loading: false,
            result: None,
            excerpts: Vec::new(),
            shown: PREVIEW_STEP,
            origin: None,
            check: Check::default(),
            failure: None,
        }
    }

    pub(super) fn id(&self) -> &str {
        &self.id
    }
}

fn detail(this: &mut PromptLens) -> Option<&mut Detail> {
    this.areas.projects.source.as_mut()
}

/// Abre a fonte e lê o texto na origem.
pub(super) fn open_detail(
    this: &mut PromptLens,
    id: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    sync(this, window, cx);
    reset_token(this, window, cx);
    let view = &mut this.areas.projects;
    view.screen = Screen::Source;
    view.notice = None;
    view.drive.failure = None;
    view.source = Some(Detail::new(id));
    read(this, false, window, cx);
}

/// O vínculo aberto, como está gravado no projeto atual.
fn current(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) -> Option<(ProjectSources, SourceRef)> {
    let project = sync(this, window, cx)?;
    let id = detail(this)?.id.clone();
    let sources = sources(this, cx)?;
    let source = sources
        .sources_for(&project)
        .into_iter()
        .find(|s| s.id == id)?;
    Some((sources, source))
}

/// Lê a fonte. A cópia guardada só entra com `allow_stale`, escolhido pela pessoa.
pub(super) fn read(
    this: &mut PromptLens,
    allow_stale: bool,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some((sources, source)) = current(this, window, cx) else {
        cx.notify();
        return;
    };
    let ticket = ticket(this);
    let Some(open) = detail(this) else { return };
    open.ticket = ticket;
    open.loading = true;
    open.result = None;
    open.excerpts.clear();
    open.check = Check::Idle;
    open.failure = None;
    focus(this, &unlink_key(&source.id), window, cx);
    this.run_agent(
        window,
        cx,
        move |_| async move {
            let result = sources.read(&source, allow_stale).await;
            let excerpts = excerpts_of(result.content.as_deref().unwrap_or_default());
            let read = result.source.clone();
            let origin = promptlens_core::runtime::shared()
                .spawn_blocking(move || sources.origin(&read))
                .await
                .ok();
            (result, excerpts, origin)
        },
        move |this, (result, excerpts, origin), window, cx| {
            sync(this, window, cx);
            ring(this, cx);
            let Some(open) = detail(this).filter(|d| d.ticket == ticket) else {
                return;
            };
            open.loading = false;
            open.origin = origin;
            if result.discarded {
                open.failure = Some("ui.projects_read_changed");
            } else {
                open.result = Some(result);
                open.excerpts = excerpts;
                open.shown = PREVIEW_STEP;
            }
            focus_step(this, window, cx);
        },
    );
    cx.notify();
}

fn check_update(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some((sources, source)) = current(this, window, cx) else {
        return;
    };
    let ticket = ticket(this);
    let Some(open) = detail(this).filter(|d| !d.loading) else {
        return;
    };
    let Some(content) = open.result.as_ref().and_then(|r| r.content.clone()) else {
        return;
    };
    open.ticket = ticket;
    open.check = Check::Checking(ticket);
    open.failure = None;
    this.run_agent(
        window,
        cx,
        move |_| async move {
            let update = sources.find_update(&source).await;
            let (update, changes) = promptlens_core::runtime::shared()
                .spawn_blocking(move || {
                    let changes = changes_of(&content, &update);
                    (update, changes)
                })
                .await
                .unwrap_or((
                    SourceUpdate::Failed(SourceState::Failed {
                        code: None,
                        reason: None,
                    }),
                    Vec::new(),
                ));
            (source, update, changes)
        },
        move |this, (source, update, changes), window, cx| {
            sync(this, window, cx);
            ring(this, cx);
            let Some(open) =
                detail(this).filter(|d| matches!(d.check, Check::Checking(id) if id == ticket))
            else {
                return;
            };
            open.check = Check::Done {
                source: Box::new(source),
                update,
                changes,
            };
            focus_step(this, window, cx);
        },
    );
    cx.notify();
}

fn apply_update(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if current(this, window, cx).is_none() {
        return;
    }
    let Some(sources) = sources(this, cx) else {
        return;
    };
    let ticket = ticket(this);
    let Some(open) = detail(this) else { return };
    let Check::Done {
        source,
        update: SourceUpdate::Available { commit, .. },
        ..
    } = std::mem::take(&mut open.check)
    else {
        return;
    };
    open.ticket = ticket;
    open.loading = true;
    this.run_agent(
        window,
        cx,
        move |_| async move { sources.approve_update(&source, &commit).await },
        move |this, approved, window, cx| {
            sync(this, window, cx);
            ring(this, cx);
            let Some(open) = detail(this).filter(|d| d.ticket == ticket) else {
                return;
            };
            open.loading = false;
            if approved {
                read(this, false, window, cx);
            } else {
                open.failure = Some("ui.projects_update_apply_failed");
                focus_step(this, window, cx);
            }
        },
    );
    cx.notify();
}

fn unlink_key(id: &str) -> String {
    format!("projects-unlink:{id}")
}

fn unlink(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some((sources, source)) = current(this, window, cx) else {
        return;
    };
    if !this.confirm_click(&unlink_key(&source.id), cx) {
        return;
    }
    let id = source.id.clone();
    this.run_agent(
        window,
        cx,
        move |_| async move { sources.unlink(&source).await },
        move |this, removed, window, cx| {
            sync(this, window, cx);
            ring(this, cx);
            if detail(this).is_none_or(|d| d.id != id) {
                return;
            }
            if removed {
                open(this, Screen::Start, window, cx);
                this.areas.projects.notice = Some(Notice::Info("ui.projects_unlinked"));
            } else if let Some(open) = detail(this) {
                open.failure = Some("ui.projects_fail_save");
            }
        },
    );
}

/// Conecta de novo a conta desta fonte.
fn reconnect(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some((_, source)) = current(this, window, cx) else {
        return;
    };
    match source.kind {
        SourceKind::Drive => super::drive::connect(this, Some(source.account), window, cx),
        SourceKind::GitHub => super::github::reconnect(this, window, cx),
    }
}

fn retry(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    read(this, false, window, cx);
}

pub(super) fn focus_step(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let waiting = this.areas.projects.drive.waiting.is_some();
    let Some(open) = &this.areas.projects.source else {
        return;
    };
    let key = if waiting {
        "projects-drive-cancel".to_string()
    } else {
        match &open.result {
            Some(result) if result.content.is_none() => match unreadable(result.state).1 {
                Recovery::UseCopy(_) | Recovery::Retry => "projects-retry".to_string(),
                Recovery::Reconnect => "projects-reconnect".to_string(),
                Recovery::Nothing => unlink_key(&open.id),
            },
            _ if open.failure.is_some() => "projects-retry".to_string(),
            _ if matches!(
                open.check,
                Check::Done {
                    update: SourceUpdate::Available { .. },
                    ..
                }
            ) =>
            {
                "projects-apply".to_string()
            }
            _ => unlink_key(&open.id),
        }
    };
    focus(this, &key, window, cx);
}

pub(super) fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if this.areas.projects.drive.waiting.is_some() {
        return;
    }
    let Some(open) = &this.areas.projects.source else {
        return;
    };
    if open.loading {
        return;
    }
    if open.result.as_ref().is_none_or(|r| r.content.is_none()) {
        return retry(this, window, cx);
    }
    match open.check {
        Check::Idle => {
            if open.result.as_ref().is_some_and(can_check) {
                check_update(this, window, cx);
            }
        }
        Check::Done {
            update: SourceUpdate::Available { .. },
            ..
        } => apply_update(this, window, cx),
        Check::Checking(_) | Check::Done { .. } => {}
    }
}

/// Atualização só se procura no GitHub, com o texto lido agora.
fn can_check(result: &SourceReadResult) -> bool {
    result.source.kind == SourceKind::GitHub && !result.stale && result.content.is_some()
}

pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    sources: &ProjectSources,
    links: &[SourceRef],
    cx: &Context<PromptLens>,
) -> (Option<Div>, SharedString, Div) {
    let found = this.areas.projects.source.as_ref().and_then(|open| {
        let link = links.iter().find(|link| link.id == open.id)?;
        Some((open, link))
    });
    let Some((open, link)) = found else {
        let body = stack().child(area::notice(ui, ui.l.t("ui.projects_missing")));
        return (None, ui.l.t("ui.projects_sources"), body);
    };
    let kind = match link.kind {
        SourceKind::Drive => ("▤", "ui.projects_drive"),
        SourceKind::GitHub => ("⑂", "ui.projects_github"),
    };
    let chips = div()
        .flex()
        .flex_wrap()
        .justify_between()
        .gap(px(8.))
        .child(tag(ui, kind.0, ui.l.t(kind.1)))
        .child(tag(
            ui,
            "#",
            ui.l.f(
                "ui.projects_revision",
                &[("sha", &short_sha(&link.revision))],
            ),
        ));
    let mut body = stack().child(chips).child(origin_panel(ui, open, link));
    let drive = &this.areas.projects.drive;
    if drive.waiting.is_some() {
        body = body.child(waiting(this, ui, cx));
    }
    body = body.children(drive.failure.map(|key| error_note(ui, ui.l.t(key))));
    if open.loading {
        body = body.child(muted(ui, ui.l.t("ui.projects_reading")));
    }
    if let Some(key) = open.failure {
        body = body
            .child(error_note(ui, ui.l.t(key)))
            .child(inline(retry_button(this, ui, cx)));
    }
    if let Some(result) = &open.result {
        body = if result.content.is_none() {
            body.children(unreadable_view(this, ui, result.state, cx))
        } else {
            body.children(read_notes(ui, result))
                .when(can_check(result) && !open.loading, |d| {
                    d.child(update_section(this, ui, sources, open, cx))
                })
                .child(preview(this, ui, open, cx))
        };
    }
    let key = unlink_key(&link.id);
    let armed = this.armed.as_deref() == Some(key.as_str());
    let body = body
        .child(inline(
            ui.btn_confirm(
                SharedString::from(key.clone()),
                ui.l.t("ui.projects_unlink"),
                armed,
                this.focus.get(key, cx),
            )
            .on_activate(cx, unlink),
        ))
        .when(armed, |d| {
            d.child(ui.body_sm(ui.l.t("ui.projects_unlink_body")))
        });
    (None, link.name.clone().into(), body)
}

fn origin_panel(ui: &Ui, open: &Detail, link: &SourceRef) -> Div {
    let account = open.origin.as_ref().map(|origin| {
        origin.account.as_ref().map_or_else(
            || ui.l.t("ui.projects_account_gone").to_string(),
            |account| ui.l.f("ui.projects_account", &[("account", account)]),
        )
    });
    let repo = link.container.as_ref().map(|repo| {
        let line = ui.l.f("ui.projects_repo", &[("repo", repo)]);
        match &link.branch {
            Some(branch) => format!(
                "{line} · {}",
                ui.l.f("ui.projects_gh_branch", &[("branch", branch)])
            ),
            None => line,
        }
    });
    let path = link
        .path
        .as_ref()
        .map(|path| ui.l.f("ui.projects_path", &[("path", path)]));
    let read_at = link.read_at.map_or_else(
        || ui.l.t("ui.projects_never_read").to_string(),
        |at| {
            ui.l.f("ui.projects_read_at", &[("when", &ago(ui.l.lang(), at))])
        },
    );
    area::panel(ui)
        .children(account.map(|line| ui.body_sm(line)))
        .children(repo.map(|line| ui.body_sm(line)))
        .children(path.map(|line| ui.body_sm(line)))
        .child(ui.body_sm(read_at))
}

fn retry_button(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> gpui::Stateful<Div> {
    ui.btn_secondary(
        "projects-retry",
        ui.l.t("ui.projects_retry"),
        this.focus.get("projects-retry", cx),
    )
    .on_activate(cx, retry)
}

/// Sem texto: o motivo e a saída.
fn unreadable_view(
    this: &PromptLens,
    ui: &Ui,
    state: SourceState,
    cx: &Context<PromptLens>,
) -> Vec<Div> {
    let (key, recovery) = unreadable(state);
    let message = match recovery {
        Recovery::UseCopy(at) => ui.l.f(key, &[("when", &ago(ui.l.lang(), at))]),
        _ => ui.l.t(key).to_string(),
    };
    let actions = match recovery {
        Recovery::Retry => Some(inline(retry_button(this, ui, cx))),
        Recovery::UseCopy(_) => Some(
            inline(retry_button(this, ui, cx)).child(
                ui.btn_secondary(
                    "projects-use-copy",
                    ui.l.t("ui.projects_use_copy"),
                    this.focus.get("projects-use-copy", cx),
                )
                .on_activate(cx, |this, window, cx| read(this, true, window, cx)),
            ),
        ),
        Recovery::Reconnect => Some(inline(
            ui.btn_secondary(
                "projects-reconnect",
                ui.l.t("ui.projects_reconnect"),
                this.focus.get("projects-reconnect", cx),
            )
            .on_activate(cx, reconnect),
        )),
        Recovery::Nothing => None,
    };
    std::iter::once(error_note(ui, message))
        .chain(actions)
        .collect()
}

fn read_notes(ui: &Ui, result: &SourceReadResult) -> Vec<Div> {
    let mut notes = Vec::new();
    if result.stale {
        let at = match result.state {
            SourceState::Offline { copy_from } => copy_from,
            _ => result.source.read_at,
        };
        let when = at.map(|at| ago(ui.l.lang(), at)).unwrap_or_default();
        notes.push(area::notice(
            ui,
            ui.l.f("ui.projects_stale", &[("when", &when)]),
        ));
    }
    if result.revision_changed {
        notes.push(area::notice(ui, ui.l.t("ui.projects_changed")));
    }
    if result.truncated {
        notes.push(area::notice(ui, ui.l.t("ui.projects_truncated")));
    }
    if result.first_sheet_only {
        notes.push(area::notice(ui, ui.l.t("ui.projects_first_tab")));
    }
    if result.masked > 0 {
        let text = counted(
            ui.l,
            result.masked,
            "ui.projects_masked_one",
            "ui.projects_masked_many",
        );
        notes.push(area::notice(ui, format!("⛨ {text}")));
    }
    notes
}

fn update_section(
    this: &PromptLens,
    ui: &Ui,
    sources: &ProjectSources,
    open: &Detail,
    cx: &Context<PromptLens>,
) -> Div {
    let check_button = || {
        inline(
            ui.btn_secondary(
                "projects-check",
                ui.l.t("ui.projects_update_check"),
                this.focus.get("projects-check", cx),
            )
            .on_activate(cx, check_update),
        )
    };
    let (update, changes) = match &open.check {
        Check::Idle => return stack().child(check_button()),
        Check::Checking(_) => {
            return stack().child(muted(ui, ui.l.t("ui.projects_update_checking")));
        }
        Check::Done {
            update, changes, ..
        } => (update, changes),
    };
    let SourceUpdate::Available {
        commit, truncated, ..
    } = update
    else {
        let text = update_message(update).map(|(key, sha)| ui.l.f(key, &[("sha", &sha)]));
        return stack()
            .children(text.map(|text| area::notice(ui, text)))
            .child(check_button());
    };
    let sha = short_sha(commit);
    let summary = if changes.is_empty() {
        area::notice(ui, ui.l.f("ui.projects_update_same", &[("sha", &sha)]))
    } else {
        let hidden = changes.len().saturating_sub(MAX_CHANGES);
        area::panel(ui)
            .gap(px(2.))
            .child(group(
                ui,
                ui.l.f("ui.projects_update_changes", &[("sha", &sha)]),
            ))
            .children(changes.iter().take(MAX_CHANGES).map(|line| {
                let (sign, color) = match line.kind {
                    DiffKind::Added => ("+", ui.p.success()),
                    DiffKind::Removed => ("-", ui.p.danger()),
                    DiffKind::Same => (" ", ui.p.text2()),
                };
                ui.mono(format!("{sign} {}", line.text), 11.)
                    .text_color(color)
                    .min_w_0()
            }))
            .when(hidden > 0, |d| {
                d.child(muted(
                    ui,
                    ui.l.f("ui.projects_update_more", &[("count", &hidden.to_string())]),
                ))
            })
    };
    let enabled = !super::store_locked(sources.load_state());
    stack()
        .child(summary)
        .when(*truncated, |d| {
            d.child(area::notice(ui, ui.l.t("ui.projects_update_cut")))
        })
        .child(
            area::cta(
                ui,
                "projects-apply",
                ui.l.f("ui.projects_update_apply", &[("sha", &sha)]),
                enabled,
                this.focus.get("projects-apply", cx),
            )
            .when(enabled, |b| b.on_activate(cx, apply_update)),
        )
}

/// O texto lido, já mascarado, em trechos.
fn preview(this: &PromptLens, ui: &Ui, open: &Detail, cx: &Context<PromptLens>) -> Div {
    if open.excerpts.is_empty() {
        return stack().child(muted(ui, ui.l.t("ui.projects_empty_text")));
    }
    let more = (open.excerpts.len() > open.shown).then(|| {
        inline(
            ui.btn_secondary(
                "projects-show-more",
                ui.l.t("ui.projects_show_more"),
                this.focus.get("projects-show-more", cx),
            )
            .on_activate(cx, |this, _, cx| {
                if let Some(open) = detail(this) {
                    open.shown += PREVIEW_STEP;
                    cx.notify();
                }
            }),
        )
    });
    stack()
        .gap(px(8.))
        .child(group(ui, ui.l.t("ui.projects_preview")))
        .children(
            open.excerpts
                .iter()
                .take(open.shown)
                .map(|excerpt| area::panel(ui).child(ui.text(excerpt.clone()).w_full().min_w_0())),
        )
        .children(more)
}

// --- Decisões ---

/// Como sair de uma leitura sem texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recovery {
    /// Há cópia desta data: tentar de novo ou usá-la.
    UseCopy(i64),
    Reconnect,
    Retry,
    /// Só desvincular resolve.
    Nothing,
}

fn unreadable(state: SourceState) -> (&'static str, Recovery) {
    match state {
        SourceState::Offline {
            copy_from: Some(at),
        } => ("ui.projects_offline_copy", Recovery::UseCopy(at)),
        SourceState::Offline { copy_from: None } => ("ui.projects_offline_none", Recovery::Retry),
        SourceState::Revoked | SourceState::ReauthRequired => {
            ("ui.projects_blocked_reauth", Recovery::Reconnect)
        }
        SourceState::Removed => ("ui.projects_blocked_removed", Recovery::Reconnect),
        SourceState::NoAccess => ("ui.projects_blocked_access", Recovery::Reconnect),
        SourceState::Unsupported => ("ui.projects_unsupported", Recovery::Nothing),
        SourceState::TooLarge => ("ui.projects_too_large", Recovery::Nothing),
        SourceState::RateLimited { .. } => ("ui.projects_rate_limited", Recovery::Retry),
        SourceState::Ok | SourceState::Failed { .. } => {
            ("ui.projects_read_failed", Recovery::Retry)
        }
    }
}

/// Aviso de uma comparação sem revisão nova, com o SHA citado quando houver.
fn update_message(update: &SourceUpdate) -> Option<(&'static str, String)> {
    Some(match update {
        SourceUpdate::Current => ("ui.projects_update_none", String::new()),
        SourceUpdate::BranchGone => ("ui.projects_update_branch_gone", String::new()),
        SourceUpdate::FileGone { commit } => ("ui.projects_update_file_gone", short_sha(commit)),
        SourceUpdate::Failed(state) => (unreadable(*state).0, String::new()),
        SourceUpdate::Available { .. } => return None,
    })
}

/// Só as linhas que mudaram entre o texto lido e o da revisão nova, ambos mascarados pelo serviço.
fn changes_of(content: &str, update: &SourceUpdate) -> Vec<DiffLine> {
    let SourceUpdate::Available { text, .. } = update else {
        return Vec::new();
    };
    let mut lines = line_diff(content, text);
    lines.retain(|line| line.kind != DiffKind::Same);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_unreadable_state_has_a_way_out() {
        let offline = |copy_from| unreadable(SourceState::Offline { copy_from }).1;
        assert_eq!(offline(Some(5)), Recovery::UseCopy(5));
        assert_eq!(offline(None), Recovery::Retry);
        for lost in [
            SourceState::Revoked,
            SourceState::Removed,
            SourceState::NoAccess,
            SourceState::ReauthRequired,
        ] {
            assert_eq!(unreadable(lost).1, Recovery::Reconnect);
        }
        assert_eq!(unreadable(SourceState::TooLarge).1, Recovery::Nothing);
        assert_eq!(unreadable(SourceState::Unsupported).1, Recovery::Nothing);
    }

    #[test]
    fn comparison_keeps_only_changed_lines() {
        let update = SourceUpdate::Available {
            commit: "abcdef0123".into(),
            text: "a\nc".into(),
            truncated: false,
        };
        let changes = changes_of("a\nb", &update);
        assert_eq!(changes.len(), 2);
        assert!(update_message(&update).is_none());
        assert!(changes_of("a", &SourceUpdate::Current).is_empty());
        assert_eq!(
            update_message(&SourceUpdate::FileGone {
                commit: "abcdef0123".into()
            }),
            Some(("ui.projects_update_file_gone", "abcdef0".to_string()))
        );
    }
}
