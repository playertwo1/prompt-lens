//! GitHub: entrar, escolher repositório, branch e arquivos de uma revisão fixa e vincular.

use super::drive::{link_failure_key, vault_failed};
use super::{
    Accounts, Notice, counted, error_note, focus, focus_input, group, inline, linked,
    load_accounts, muted, reset_token, ring, short_sha, source_key, sources, stack, static_row,
    store_locked, sync, tag, ticket,
};
use crate::app::PromptLens;
use crate::i18n::L;
use crate::state::AppState;
use crate::views::area;
use crate::widgets::{KeyboardControl as _, Ui};
use gpui::{
    AnyElement, Context, Div, ParentElement, SharedString, Styled, Window, div, prelude::*, px,
};
use gpui_component::input::Input;
use promptlens_core::remote::{
    DevicePrompt, GitHubAccount, GitHubEntry, GitHubEntryKind, GitHubFailure, GitHubRepo,
    GitHubSelection, ProjectSources, SecretText,
};
use promptlens_platform::protect::open_web_page;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Step {
    /// As contas ainda não foram lidas.
    #[default]
    Init,
    SignIn,
    Repos,
    Files,
}

/// Uma pasta aberta, para voltar sem pedir de novo.
struct Level {
    /// Vazio na raiz.
    path: String,
    entries: Vec<GitHubEntry>,
    truncated: bool,
}

/// Como o login em andamento começou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    Code,
    Token,
}

pub(super) const GITHUB_PAT_NEW_URL: &str =
    "https://github.com/settings/personal-access-tokens/new";
pub(super) const GITHUB_OAUTH_NEW_URL: &str = "https://github.com/settings/applications/new";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientIdSource {
    Saved,
    Env,
    None,
}

fn client_id_source(saved: Option<&str>, env_fallback: Option<&str>) -> ClientIdSource {
    if saved.is_some_and(|v| !v.trim().is_empty()) {
        ClientIdSource::Saved
    } else if env_fallback.is_some_and(|v| !v.trim().is_empty()) {
        ClientIdSource::Env
    } else {
        ClientIdSource::None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClientIdFeedback {
    Saved,
    Invalid,
}

#[derive(Default)]
pub(super) struct State {
    step: Step,
    account: Option<GitHubAccount>,
    signing: Option<(u64, Entry)>,
    prompt: Option<DevicePrompt>,
    accounts_open: bool,
    guide_open: bool,
    client_id_open: bool,
    client_id_feedback: Option<ClientIdFeedback>,
    guide_failure: Option<(&'static str, String)>,
    /// Consulta em andamento.
    request: Option<u64>,
    linking: bool,
    failure: Option<&'static str>,
    failure_url: Option<String>,
    repos: Vec<GitHubRepo>,
    /// Páginas já carregadas.
    repo_page: u32,
    more_repos: bool,
    repo: Option<GitHubRepo>,
    branch: Option<String>,
    commit: Option<String>,
    branches: Vec<String>,
    branch_page: u32,
    more_branches: bool,
    branches_open: bool,
    levels: Vec<Level>,
    selected: BTreeSet<String>,
}

impl State {
    /// Esquece o que foi navegado, mantendo a conta e a etapa.
    fn clear_browse(&mut self) {
        *self = Self {
            step: self.step,
            account: self.account.take(),
            ..Self::default()
        };
    }
}

fn state(this: &mut PromptLens) -> &mut State {
    &mut this.areas.projects.github
}

/// Fecha o login em andamento, quando a tela que o pediu vai embora.
pub(super) fn abandon(this: &mut PromptLens, cx: &mut Context<PromptLens>) {
    if this.areas.projects.github.signing.is_some()
        && let Some(sources) = sources(this, cx)
    {
        sources.cancel_github();
    }
}

/// As contas foram lidas: decide a primeira etapa ou sai de uma conta que não existe mais.
pub(super) fn accounts_changed(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if !matches!(this.areas.projects.accounts, Accounts::Read { .. })
        || this.areas.projects.screen != super::Screen::GitHub
    {
        return;
    }
    let accounts = this.areas.projects.accounts.github();
    let github = &this.areas.projects.github;
    let gone = github
        .account
        .as_ref()
        .is_some_and(|current| !accounts.iter().any(|a| a.id == current.id));
    let last = accounts.last().cloned();
    if gone {
        let github = state(this);
        github.account = None;
        github.step = Step::Init;
        github.clear_browse();
    }
    if this.areas.projects.github.step != Step::Init {
        return;
    }
    match last {
        Some(account) => use_account(this, account, window, cx),
        None => show_sign_in(this, window, cx),
    }
}

/// Abre o login para reconectar a conta de uma fonte.
pub(super) fn reconnect(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let github = state(this);
    github.account = None;
    github.step = Step::SignIn;
    github.clear_browse();
    super::open(this, super::Screen::GitHub, window, cx);
}

fn show_sign_in(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let github = state(this);
    github.account = None;
    github.step = Step::SignIn;
    github.clear_browse();
    focus_step(this, window, cx);
    cx.notify();
}

fn use_account(
    this: &mut PromptLens,
    account: GitHubAccount,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let github = state(this);
    github.account = Some(account);
    github.step = Step::Repos;
    github.clear_browse();
    load_repos(this, window, cx);
    focus_step(this, window, cx);
}

/// Troca a conta usada e a guarda como a última no cofre.
fn switch_account(
    this: &mut PromptLens,
    account: GitHubAccount,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    sync(this, window, cx);
    let chosen = account.clone();
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            let sources = hub.sources()?.clone();
            promptlens_core::runtime::shared()
                .spawn_blocking(move || sources.select_github_account(&chosen).ok())
                .await
                .ok()
                .flatten()
        },
        |this, saved, window, cx| {
            if saved.is_some() {
                load_accounts(this, window, cx);
            }
        },
    );
    use_account(this, account, window, cx);
}

// --- Login ---

fn login(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if sync(this, window, cx).is_none() || state(this).signing.is_some() {
        return;
    }
    let ticket = ticket(this);
    let github = state(this);
    github.signing = Some((ticket, Entry::Code));
    github.prompt = None;
    github.failure = None;
    focus_step(this, window, cx);
    let (tx, rx) = async_channel::bounded::<DevicePrompt>(1);
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            let Some(sources) = hub.sources().cloned() else {
                return Err(GitHubFailure::Unexpected);
            };
            sources
                .sign_in_github(move |prompt| {
                    // Um código por login: o canal nunca enche.
                    let _ = tx.try_send(prompt);
                })
                .await
        },
        move |this, result, window, cx| signed_in(this, ticket, result, window, cx),
    );
    cx.spawn_in(window, async move |this, cx| {
        let Ok(prompt) = rx.recv().await else { return };
        let _ = this.update_in(cx, |this, window, cx| {
            sync(this, window, cx);
            if state(this).signing == Some((ticket, Entry::Code)) {
                state(this).prompt = Some(prompt);
                focus_step(this, window, cx);
                cx.notify();
            }
        });
    })
    .detach();
    cx.notify();
}

/// Usa o token digitado. O campo é limpo antes de qualquer chamada.
pub(super) fn use_token(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if sync(this, window, cx).is_none() || state(this).signing.is_some() {
        return;
    }
    let token = SecretText::new(&this.areas.projects.token.read(cx).value());
    if token == SecretText::new("") {
        return;
    }
    reset_token(this, window, cx);
    let ticket = ticket(this);
    let github = state(this);
    github.signing = Some((ticket, Entry::Token));
    github.prompt = None;
    github.failure = None;
    focus_step(this, window, cx);
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            match hub.sources() {
                Some(sources) => sources.use_github_token(token).await,
                None => Err(GitHubFailure::Unexpected),
            }
        },
        move |this, result, window, cx| signed_in(this, ticket, result, window, cx),
    );
    cx.notify();
}

fn signed_in(
    this: &mut PromptLens,
    ticket: u64,
    result: Result<GitHubAccount, GitHubFailure>,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    sync(this, window, cx);
    if state(this).signing.map(|(id, _)| id) != Some(ticket) {
        return;
    }
    state(this).signing = None;
    state(this).prompt = None;
    match result {
        Ok(account) => {
            use_account(this, account, window, cx);
            load_accounts(this, window, cx);
            ring(this, cx);
        }
        Err(failure) => {
            state(this).failure = failure_key(failure);
            focus_step(this, window, cx);
        }
    }
}

fn cancel_login(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    abandon(this, cx);
    state(this).signing = None;
    state(this).prompt = None;
    focus_step(this, window, cx);
    cx.notify();
}

pub(super) fn save_client_id(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let raw = this.areas.projects.client_id.read(cx).value();
    let trimmed = raw.trim();
    let value = crate::agents::normalize_github_client_id(Some(trimmed));
    if !trimmed.is_empty() && value.is_none() {
        let github = state(this);
        github.client_id_open = true;
        github.client_id_feedback = Some(ClientIdFeedback::Invalid);
        cx.notify();
        return;
    }
    let shown = value.clone().unwrap_or_default();
    let saved_non_empty = value.is_some();
    this.st
        .update(cx, |s, cx| s.set_github_oauth_client_id(value, cx));
    let input = this.areas.projects.client_id.clone();
    input.update(cx, |i, cx| i.set_value(shown, window, cx));
    let github = state(this);
    github.client_id_open = true;
    github.client_id_feedback = saved_non_empty.then_some(ClientIdFeedback::Saved);
    if github.failure == Some("ui.projects_gh_off") {
        github.failure = None;
        github.failure_url = None;
    }
    cx.notify();
}

fn clear_client_id(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    this.st
        .update(cx, |s, cx| s.set_github_oauth_client_id(None, cx));
    let input = this.areas.projects.client_id.clone();
    input.update(cx, |i, cx| i.set_value(String::new(), window, cx));
    state(this).client_id_feedback = None;
    cx.notify();
}

fn open_url(
    this: &mut PromptLens,
    url: String,
    failure_key: &'static str,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let fallback_url = url.clone();
    if failure_key == "ui.projects_gh_guide_open_failed" {
        state(this).guide_failure = None;
    }
    this.run_agent(
        window,
        cx,
        move |_| async move {
            promptlens_core::runtime::shared()
                .spawn_blocking(move || open_web_page(&url))
                .await
                .unwrap_or(false)
        },
        move |this, opened, _, cx| {
            if !opened {
                if failure_key == "ui.projects_gh_guide_open_failed" {
                    state(this).guide_failure = Some((failure_key, fallback_url));
                } else {
                    state(this).failure = Some(failure_key);
                    state(this).failure_url = Some(fallback_url);
                }
                cx.notify();
            }
        },
    );
}

fn open_code_page(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(url) = state(this)
        .prompt
        .as_ref()
        .map(|prompt| prompt.verification_uri.clone())
    else {
        return;
    };
    open_url(this, url, "ui.projects_gh_open_failed", window, cx);
}

fn disconnect(
    this: &mut PromptLens,
    account: GitHubAccount,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if !this.confirm_click(&disconnect_key(&account.id), cx) {
        return;
    }
    sync(this, window, cx);
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            match hub.sources() {
                Some(sources) => sources.disconnect_github(&account).await,
                None => false,
            }
        },
        |this, saved, window, cx| {
            sync(this, window, cx);
            if !saved {
                this.areas.projects.notice =
                    Some(Notice::Error("ui.projects_disconnect_not_saved"));
            }
            ring(this, cx);
            load_accounts(this, window, cx);
        },
    );
}

fn disconnect_key(account: &str) -> String {
    format!("projects-gh-off:{account}")
}

// --- Consultas ---

/// Guarda a falha. Um token recusado encerrou a conta: volta ao login.
fn fail(
    this: &mut PromptLens,
    failure: GitHubFailure,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    if failure == GitHubFailure::Rejected {
        show_sign_in(this, window, cx);
        load_accounts(this, window, cx);
    }
    state(this).failure = failure_key(failure);
}

/// Roda uma consulta da conta atual. Só a resposta do último pedido é aplicada.
fn query<T, F>(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
    work: impl FnOnce(ProjectSources, GitHubAccount) -> F,
    done: impl FnOnce(&mut PromptLens, T, &mut Window, &mut Context<PromptLens>) + 'static,
) where
    T: Send + 'static,
    F: Future<Output = Result<T, GitHubFailure>> + Send + 'static,
{
    sync(this, window, cx);
    let Some(account) = state(this).account.clone() else {
        return;
    };
    let Some(sources) = sources(this, cx) else {
        return;
    };
    let ticket = ticket(this);
    state(this).request = Some(ticket);
    state(this).failure = None;
    let work = work(sources, account);
    this.run_agent(
        window,
        cx,
        move |_| work,
        move |this, result, window, cx| {
            sync(this, window, cx);
            if state(this).request != Some(ticket) {
                return;
            }
            state(this).request = None;
            match result {
                Ok(value) => done(this, value, window, cx),
                Err(failure) => fail(this, failure, window, cx),
            }
        },
    );
    cx.notify();
}

fn load_repos(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let page = state(this).repo_page + 1;
    query(
        this,
        window,
        cx,
        move |sources, account| async move {
            sources
                .github_repositories(&account.reference(), page)
                .await
        },
        move |this, found, _, _| {
            let github = state(this);
            if page == 1 {
                github.repos.clear();
            }
            github.repos.extend(found.items);
            github.repo_page = page;
            github.more_repos = found.has_more;
        },
    );
}

fn select_repo(
    this: &mut PromptLens,
    repo: GitHubRepo,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let branch = repo.default_branch.clone();
    let id = repo.id;
    let github = state(this);
    github.repo = Some(repo);
    github.branch = Some(branch.clone());
    github.commit = None;
    github.branches.clear();
    github.branch_page = 0;
    github.levels.clear();
    github.selected.clear();
    query(
        this,
        window,
        cx,
        move |sources, account| async move {
            sources.github_head(&account.reference(), id, &branch).await
        },
        |this, commit, window, cx| {
            state(this).commit = Some(commit);
            focus(this, "projects-gh-choose", window, cx);
        },
    );
}

/// Raiz da revisão escolhida e a primeira página de branches.
fn choose_files(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let github = state(this);
    let (Some(id), Some(commit)) = (github.repo.as_ref().map(|r| r.id), github.commit.clone())
    else {
        return;
    };
    github.step = Step::Files;
    github.levels.clear();
    github.branches_open = false;
    query(
        this,
        window,
        cx,
        move |sources, account| async move {
            let account = account.reference();
            let branches = sources.github_branches(&account, id, 1).await?;
            let root = sources.github_folder(&account, id, &commit, "").await?;
            Ok((branches, root))
        },
        |this, (branches, root), window, cx| {
            let github = state(this);
            github.branches = branches.items;
            github.branch_page = 1;
            github.more_branches = branches.has_more;
            github.levels = vec![Level {
                path: String::new(),
                entries: root.entries,
                truncated: root.truncated,
            }];
            focus_step(this, window, cx);
        },
    );
}

/// Outra branch: outra revisão, então a seleção recomeça.
fn select_branch(
    this: &mut PromptLens,
    name: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let github = state(this);
    github.branches_open = false;
    let Some(id) = github.repo.as_ref().map(|r| r.id) else {
        return;
    };
    if github.branch.as_ref() == Some(&name) && !github.levels.is_empty() {
        focus_step(this, window, cx);
        return;
    }
    github.branch = Some(name.clone());
    github.commit = None;
    github.levels.clear();
    github.selected.clear();
    query(
        this,
        window,
        cx,
        move |sources, account| async move {
            let account = account.reference();
            let commit = sources.github_head(&account, id, &name).await?;
            let root = sources.github_folder(&account, id, &commit, "").await?;
            Ok((commit, root))
        },
        |this, (commit, root), window, cx| {
            let github = state(this);
            github.commit = Some(commit);
            github.levels = vec![Level {
                path: String::new(),
                entries: root.entries,
                truncated: root.truncated,
            }];
            focus_step(this, window, cx);
        },
    );
}

fn load_branches(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let github = state(this);
    let Some(id) = github.repo.as_ref().map(|r| r.id) else {
        return;
    };
    let page = github.branch_page + 1;
    query(
        this,
        window,
        cx,
        move |sources, account| async move {
            sources
                .github_branches(&account.reference(), id, page)
                .await
        },
        move |this, found, _, _| {
            let github = state(this);
            github.branches.extend(found.items);
            github.branch_page = page;
            github.more_branches = found.has_more;
        },
    );
}

fn open_folder(
    this: &mut PromptLens,
    path: String,
    sha: String,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) {
    let Some(id) = state(this).repo.as_ref().map(|r| r.id) else {
        return;
    };
    let target = path.clone();
    query(
        this,
        window,
        cx,
        move |sources, account| async move {
            sources
                .github_folder(&account.reference(), id, &sha, &target)
                .await
        },
        move |this, folder, window, cx| {
            state(this).levels.push(Level {
                path,
                entries: folder.entries,
                truncated: folder.truncated,
            });
            focus_step(this, window, cx);
        },
    );
}

fn folder_up(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let github = state(this);
    github.request = None;
    github.failure = None;
    if github.levels.len() > 1 {
        github.levels.pop();
    }
    focus_step(this, window, cx);
    cx.notify();
}

fn show_repos(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let github = state(this);
    github.step = Step::Repos;
    github.request = None;
    github.failure = None;
    github.levels.clear();
    github.branches_open = false;
    focus_step(this, window, cx);
    cx.notify();
}

fn link(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let Some(project) = sync(this, window, cx) else {
        return;
    };
    let github = state(this);
    if github.linking || github.selected.is_empty() {
        return;
    }
    let (Some(account), Some(repo), Some(branch), Some(commit)) = (
        github.account.as_ref(),
        github.repo.clone(),
        github.branch.clone(),
        github.commit.clone(),
    ) else {
        return;
    };
    let selection = GitHubSelection {
        account: account.reference(),
        repo,
        branch,
        commit,
        paths: github.selected.iter().cloned().collect(),
    };
    github.linking = true;
    github.failure = None;
    this.run_agent(
        window,
        cx,
        move |hub| async move {
            let sources = hub.sources()?;
            Some(sources.link_github(&project, &selection).await)
        },
        |this, result, window, cx| {
            sync(this, window, cx);
            // Trocar de projeto zera o estado: a resposta não tem mais onde entrar.
            if !std::mem::take(&mut state(this).linking) {
                ring(this, cx);
                return;
            }
            match result {
                Some(Ok(done)) if done.other_revision.is_empty() => {
                    let github = state(this);
                    github.selected.clear();
                    github.step = Step::Repos;
                    github.levels.clear();
                    linked(this, &done.linked, window, cx);
                }
                Some(Ok(done)) => {
                    let github = state(this);
                    github.selected = done.other_revision.into_iter().collect();
                    github.failure = Some("ui.projects_gh_other_revision");
                    if !done.linked.is_empty() {
                        this.areas.projects.notice = Some(Notice::Linked(done.linked.len()));
                        focus(this, &source_key(&done.linked[0].id), window, cx);
                    }
                    ring(this, cx);
                }
                Some(Err(failure)) => state(this).failure = Some(link_failure_key(failure)),
                None => state(this).failure = Some("ui.projects_fail_save"),
            }
        },
    );
    cx.notify();
}

// --- Teclado ---

pub(super) fn focus_step(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    if !super::visible(this, cx) || this.areas.projects.screen != super::Screen::GitHub {
        return;
    }
    let configured = sources(this, cx).is_some_and(|s| s.is_github_login_configured());
    let github = &this.areas.projects.github;
    let key = match github.step {
        Step::Init => "projects-github".to_string(),
        Step::SignIn if github.prompt.is_some() => "projects-gh-open".to_string(),
        Step::SignIn if github.signing.is_some() => "projects-gh-cancel".to_string(),
        Step::SignIn if configured => "projects-gh-login".to_string(),
        Step::SignIn => {
            let token = this.areas.projects.token.clone();
            return focus_input(&token, window, cx);
        }
        Step::Repos => {
            let search = this.areas.projects.search.clone();
            return focus_input(&search, window, cx);
        }
        Step::Files => github
            .levels
            .last()
            .and_then(|level| level.entries.iter().find(|e| is_open(e.kind)))
            .map_or_else(
                || "projects-gh-revision".to_string(),
                |e| entry_key(&e.path),
            ),
    };
    focus(this, &key, window, cx);
}

pub(super) fn confirm(this: &mut PromptLens, window: &mut Window, cx: &mut Context<PromptLens>) {
    let github = &this.areas.projects.github;
    match github.step {
        Step::Init => {}
        Step::SignIn if github.prompt.is_some() => open_code_page(this, window, cx),
        Step::SignIn if !this.areas.projects.token.read(cx).value().trim().is_empty() => {
            use_token(this, window, cx);
        }
        Step::SignIn => {
            if sources(this, cx).is_some_and(|s| s.is_github_login_configured()) {
                login(this, window, cx);
            }
        }
        Step::Repos => choose_files(this, window, cx),
        Step::Files => link(this, window, cx),
    }
}

/// `Esc`: volta uma etapa do GitHub.
pub(super) fn back(
    this: &mut PromptLens,
    window: &mut Window,
    cx: &mut Context<PromptLens>,
) -> bool {
    let has_accounts = this.areas.projects.accounts.github().last().cloned();
    let github = state(this);
    match github.step {
        Step::Init => false,
        Step::SignIn if github.signing.is_some() => {
            cancel_login(this, window, cx);
            true
        }
        Step::SignIn => match has_accounts {
            Some(account) => {
                reset_token(this, window, cx);
                use_account(this, account, window, cx);
                true
            }
            None => false,
        },
        Step::Repos if github.accounts_open => {
            github.accounts_open = false;
            focus_step(this, window, cx);
            true
        }
        Step::Repos => false,
        Step::Files if github.branches_open => {
            github.branches_open = false;
            focus_step(this, window, cx);
            true
        }
        Step::Files if github.levels.len() > 1 => {
            folder_up(this, window, cx);
            true
        }
        Step::Files => {
            show_repos(this, window, cx);
            true
        }
    }
}

// --- Desenho ---

/// Coluna central própria (só na escolha de arquivos), título e corpo.
pub(super) fn render(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    sources: &ProjectSources,
    cx: &Context<PromptLens>,
) -> (Option<Div>, SharedString, Div) {
    let github = &this.areas.projects.github;
    match github.step {
        Step::Init => {
            let body = match this.areas.projects.accounts {
                Accounts::Failed => vault_failed(this, ui, cx),
                _ => stack().child(muted(ui, ui.l.t("ui.projects_loading_accounts"))),
            };
            (None, ui.l.t("ui.projects_github"), body)
        }
        Step::SignIn => (
            None,
            ui.l.t("ui.projects_gh_title"),
            sign_in(this, ui, sources, cx),
        ),
        Step::Repos => (
            None,
            ui.l.t("ui.projects_gh_repos_title"),
            repositories(this, ui, cx),
        ),
        Step::Files => (
            Some(files_side(this, ui, s, cx)),
            ui.l.t("ui.projects_gh_files_title"),
            files(this, ui, s, sources, cx),
        ),
    }
}

fn failure_note(this: &PromptLens, ui: &Ui) -> Option<Div> {
    let github = &this.areas.projects.github;
    let key = github.failure?;
    let url = github
        .failure_url
        .as_deref()
        .or_else(|| github.prompt.as_ref().map(|p| p.verification_uri.as_str()))
        .unwrap_or("");
    Some(error_note(ui, ui.l.f(key, &[("url", url)])))
}

fn sign_in(this: &PromptLens, ui: &Ui, sources: &ProjectSources, cx: &Context<PromptLens>) -> Div {
    let github = &this.areas.projects.github;
    if let Some(prompt) = &github.prompt {
        return device_code(this, ui, prompt, cx).children(failure_note(this, ui));
    }
    let cancel = |this: &PromptLens| {
        inline(
            ui.btn_secondary(
                "projects-gh-cancel",
                ui.l.t("ui.projects_cancel"),
                this.focus.get("projects-gh-cancel", cx),
            )
            .on_activate(cx, cancel_login),
        )
    };
    if let Some((_, entry)) = github.signing {
        let key = match entry {
            Entry::Code => "ui.projects_gh_code_request",
            Entry::Token => "ui.projects_gh_checking",
        };
        return stack().child(ui.body_sm(ui.l.t(key))).child(cancel(this));
    }
    let configured = sources.is_github_login_configured();
    let body = stack()
        .child(ui.body_sm(ui.l.t("ui.projects_gh_sign_in_body")))
        .children(failure_note(this, ui));
    let body = if configured {
        body.child(
            area::cta(
                ui,
                "projects-gh-login",
                ui.l.t("ui.projects_gh_login"),
                true,
                this.focus.get("projects-gh-login", cx),
            )
            .on_activate(cx, login),
        )
    } else {
        body.child(area::notice(ui, ui.l.t("ui.projects_gh_off")))
    };
    let filled = !this.areas.projects.token.read(cx).value().trim().is_empty();
    let body = body
        .child(group(ui, ui.l.t("ui.projects_gh_token_group")))
        .child(
            area::panel(ui)
                .gap(px(10.))
                .child(ui.body_sm(ui.l.t("ui.projects_gh_token_body")))
                .child(
                    ui.field_frame().child(
                        Input::new(&this.areas.projects.token)
                            .appearance(false)
                            .bordered(false),
                    ),
                )
                .child(inline(
                    ui.btn_secondary_state(
                        "projects-gh-token-use",
                        ui.l.t("ui.projects_gh_token_use"),
                        filled,
                        this.focus.get("projects-gh-token-use", cx),
                    )
                    .when(filled, |b| b.on_activate(cx, use_token)),
                )),
        );
    let guide_toggle = inline(
        ui.btn_secondary(
            "projects-gh-guide-toggle",
            format!(
                "{} {}",
                if github.guide_open { "▾" } else { "▸" },
                ui.l.t("ui.projects_gh_guide_toggle")
            ),
            this.focus.get("projects-gh-guide-toggle", cx),
        )
        .on_activate(cx, |this, _, cx| {
            state(this).guide_open = !state(this).guide_open;
            cx.notify();
        }),
    );
    let show_client_id = !configured || github.client_id_open;
    let client_id_toggle = configured.then(|| {
        inline(
            ui.btn_secondary(
                "projects-gh-client-id-toggle",
                format!(
                    "{} {}",
                    if github.client_id_open { "▾" } else { "▸" },
                    ui.l.t("ui.projects_gh_client_id_toggle")
                ),
                this.focus.get("projects-gh-client-id-toggle", cx),
            )
            .on_activate(cx, |this, _, cx| {
                state(this).client_id_open = !state(this).client_id_open;
                cx.notify();
            }),
        )
    });
    body.child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .child(guide_toggle)
            .children(client_id_toggle),
    )
    .when(github.guide_open, |d| d.child(access_guide(this, ui, cx)))
    .when(show_client_id, |d| d.child(client_id_panel(this, ui, cx)))
}

fn access_guide(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Div {
    let guide_error = this
        .areas
        .projects
        .github
        .guide_failure
        .as_ref()
        .map(|(key, url)| ui.l.f(key, &[("url", url.as_str())]));
    area::panel(ui)
        .gap(px(12.))
        .when_some(guide_error, |d, msg| {
            d.child(ui.body_sm(msg).text_color(ui.p.danger()))
        })
        .child(
            stack()
                .gap(px(6.))
                .child(ui.title_md(ui.l.t("ui.projects_gh_guide_pat_title")))
                .child(ui.body_sm(ui.l.t("ui.projects_gh_guide_pat_body")))
                .child(inline(
                    ui.btn_secondary(
                        "projects-gh-guide-pat-open",
                        ui.l.t("ui.projects_gh_guide_pat_open"),
                        this.focus.get("projects-gh-guide-pat-open", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        open_url(
                            this,
                            GITHUB_PAT_NEW_URL.to_string(),
                            "ui.projects_gh_guide_open_failed",
                            window,
                            cx,
                        );
                    }),
                )),
        )
        .child(
            stack()
                .gap(px(6.))
                .child(ui.title_md(ui.l.t("ui.projects_gh_guide_oauth_title")))
                .child(ui.body_sm(ui.l.t("ui.projects_gh_guide_oauth_body")))
                .child(inline(
                    ui.btn_secondary(
                        "projects-gh-guide-oauth-open",
                        ui.l.t("ui.projects_gh_guide_oauth_open"),
                        this.focus.get("projects-gh-guide-oauth-open", cx),
                    )
                    .on_activate(cx, |this, window, cx| {
                        open_url(
                            this,
                            GITHUB_OAUTH_NEW_URL.to_string(),
                            "ui.projects_gh_guide_open_failed",
                            window,
                            cx,
                        );
                    }),
                )),
        )
}

fn client_id_panel(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Div {
    let saved = this.st.read(cx).prefs.github_oauth_client_id.clone();
    let has_saved = saved.as_deref().is_some_and(|v| !v.trim().is_empty());
    let env_fallback = crate::agents::github_env_client_id();
    let source_key = match client_id_source(saved.as_deref(), env_fallback.as_deref()) {
        ClientIdSource::Saved => "ui.projects_gh_client_id_source_saved",
        ClientIdSource::Env => "ui.projects_gh_client_id_source_env",
        ClientIdSource::None => "ui.projects_gh_client_id_source_none",
    };
    let input_filled = !this
        .areas
        .projects
        .client_id
        .read(cx)
        .value()
        .trim()
        .is_empty();
    let feedback = this.areas.projects.github.client_id_feedback;
    area::panel(ui)
        .gap(px(10.))
        .child(ui.title_md(ui.l.t("ui.projects_gh_client_id_toggle")))
        .child(muted(ui, ui.l.t(source_key)))
        .when_some(feedback, |d, fb| {
            let (key, color) = match fb {
                ClientIdFeedback::Saved => ("ui.projects_gh_client_id_saved", ui.p.success()),
                ClientIdFeedback::Invalid => ("ui.projects_gh_client_id_invalid", ui.p.danger()),
            };
            d.child(ui.body_sm(ui.l.t(key)).text_color(color))
        })
        .child(
            ui.field_frame().child(
                Input::new(&this.areas.projects.client_id)
                    .appearance(false)
                    .bordered(false),
            ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    ui.btn_secondary_state(
                        "projects-gh-client-id-save",
                        ui.l.t("ui.projects_gh_client_id_save"),
                        input_filled,
                        this.focus.get("projects-gh-client-id-save", cx),
                    )
                    .when(input_filled, |b| b.on_activate(cx, save_client_id)),
                )
                .when(has_saved, |d| {
                    d.child(
                        ui.btn_secondary(
                            "projects-gh-client-id-clear",
                            ui.l.t("ui.projects_gh_client_id_clear"),
                            this.focus.get("projects-gh-client-id-clear", cx),
                        )
                        .on_activate(cx, clear_client_id),
                    )
                }),
        )
}

fn device_code(this: &PromptLens, ui: &Ui, prompt: &DevicePrompt, cx: &Context<PromptLens>) -> Div {
    let code = prompt.user_code.clone();
    let minutes = (prompt.expires_in_secs / 60).max(1).to_string();
    stack()
        .child(group(ui, ui.l.t("ui.projects_gh_code_title")))
        .child(
            area::panel(ui)
                .child(
                    ui.mono(prompt.user_code.clone(), 24.)
                        .text_color(ui.p.primary()),
                )
                .child(ui.body_sm(prompt.verification_uri.clone()))
                .child(muted(
                    ui,
                    ui.l.f("ui.projects_gh_code_valid", &[("minutes", &minutes)]),
                ))
                .child(inline(
                    ui.btn_secondary(
                        "projects-gh-copy",
                        ui.l.t("ui.projects_gh_code_copy"),
                        this.focus.get("projects-gh-copy", cx),
                    )
                    .on_activate(cx, move |this, _, cx| this.copy_text(code.clone(), cx)),
                )),
        )
        .child(
            area::cta(
                ui,
                "projects-gh-open",
                ui.l.t("ui.projects_gh_code_open"),
                true,
                this.focus.get("projects-gh-open", cx),
            )
            .on_activate(cx, open_code_page),
        )
        .child(ui.body_sm(ui.l.t("ui.projects_gh_code_wait")))
        .child(inline(
            ui.btn_secondary(
                "projects-gh-cancel",
                ui.l.t("ui.projects_cancel"),
                this.focus.get("projects-gh-cancel", cx),
            )
            .on_activate(cx, cancel_login),
        ))
}

fn repositories(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Div {
    let github = &this.areas.projects.github;
    let Some(account) = &github.account else {
        return stack();
    };
    let loading = github.request.is_some();
    let toggle = ui
        .btn_secondary(
            "projects-gh-accounts",
            ui.l.t("ui.projects_gh_change_account"),
            this.focus.get("projects-gh-accounts", cx),
        )
        .on_activate(cx, |this, _, cx| {
            state(this).accounts_open = !state(this).accounts_open;
            cx.notify();
        });
    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(tag(ui, "◉", account.login.clone()))
        .child(toggle);
    let query = this.areas.projects.search.read(cx).value();
    let visible = filter_repos(&github.repos, &query);
    let rows = visible.iter().map(|repo| {
        let chosen = github.repo.as_ref().is_some_and(|r| r.id == repo.id);
        let key = format!("projects-gh-repo:{}", repo.id);
        let repo = (*repo).clone();
        area::row(
            ui,
            SharedString::from(key.clone()),
            if chosen { "✓" } else { "⑂" },
            repo.full_name.clone(),
            repo_detail(ui.l, &repo),
            this.focus.get(key, cx),
        )
        .when(chosen, |d| d.bg(ui.p.primary_tint()))
        .on_activate(cx, move |this, window, cx| {
            select_repo(this, repo.clone(), window, cx);
        })
    });
    let empty = (visible.is_empty() && !loading && github.failure.is_none()).then(|| {
        muted(
            ui,
            ui.l.t(if github.repos.is_empty() {
                "ui.projects_gh_repos_empty"
            } else {
                "ui.projects_gh_repos_no_match"
            }),
        )
    });
    let more = (github.more_repos && !loading).then(|| {
        inline(
            ui.btn_secondary(
                "projects-gh-more",
                ui.l.t("ui.projects_more"),
                this.focus.get("projects-gh-more", cx),
            )
            .on_activate(cx, load_repos),
        )
    });
    let retry = (github.repos.is_empty() && github.failure.is_some() && !loading).then(|| {
        inline(
            ui.btn_secondary(
                "projects-gh-retry",
                ui.l.t("ui.projects_retry"),
                this.focus.get("projects-gh-retry", cx),
            )
            .on_activate(cx, load_repos),
        )
    });
    stack()
        .child(header)
        .when(github.accounts_open, |d| {
            d.child(account_menu(this, ui, account, cx))
        })
        .when(account.can_write(), |d| {
            d.child(muted(ui, ui.l.t("ui.projects_gh_scope_write")))
        })
        .child(group(ui, ui.l.t("ui.projects_gh_repos_group")))
        .child(
            ui.field_frame().child(
                Input::new(&this.areas.projects.search)
                    .appearance(false)
                    .bordered(false),
            ),
        )
        .child(stack().gap(px(4.)).children(rows))
        .children(empty)
        .children(more)
        .when(loading, |d| {
            d.child(muted(ui, ui.l.t("ui.projects_gh_loading")))
        })
        .children(failure_note(this, ui))
        .children(retry)
        .children(selected_repo(this, ui, cx))
}

fn selected_repo(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Option<Div> {
    let github = &this.areas.projects.github;
    let repo = github.repo.as_ref()?;
    let ready = github.commit.is_some() && github.request.is_none();
    let revision = github.commit.as_ref().map(|commit| {
        ui.body_sm(ui.l.f(
            "ui.projects_gh_branch_revision",
            &[
                ("branch", github.branch.as_deref().unwrap_or_default()),
                ("sha", &short_sha(commit)),
            ],
        ))
    });
    Some(
        stack()
            .child(group(ui, ui.l.t("ui.projects_gh_selected")))
            .child(
                area::panel(ui)
                    .child(ui.title_md(repo.full_name.clone()).truncate())
                    .children(revision)
                    .child(muted(
                        ui,
                        format!("⛨ {}", ui.l.t("ui.projects_gh_read_only")),
                    )),
            )
            .child(
                area::cta(
                    ui,
                    "projects-gh-choose",
                    ui.l.t("ui.projects_gh_choose_files"),
                    ready,
                    this.focus.get("projects-gh-choose", cx),
                )
                .when(ready, |b| b.on_activate(cx, choose_files)),
            ),
    )
}

/// Outras contas, entrar com mais uma e desconectar.
fn account_menu(
    this: &PromptLens,
    ui: &Ui,
    current: &GitHubAccount,
    cx: &Context<PromptLens>,
) -> Div {
    let accounts = this.areas.projects.accounts.github().iter().map(|account| {
        let key = disconnect_key(&account.id);
        let armed = this.armed.as_deref() == Some(key.as_str());
        let switch = (account.id != current.id).then(|| {
            let key = format!("projects-gh-use:{}", account.id);
            let account = account.clone();
            ui.btn_secondary(
                SharedString::from(key.clone()),
                ui.l.f("ui.projects_gh_use_account", &[("account", &account.login)]),
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                switch_account(this, account.clone(), window, cx);
            })
        });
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
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(ui.title_md(account.login.clone()).truncate())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .children(switch)
                    .child(off),
            )
            .when(armed, |d| {
                d.child(ui.body_sm(ui.l.t("ui.projects_gh_disconnect_body")))
            })
    });
    area::panel(ui)
        .gap(px(12.))
        .children(accounts)
        .child(inline(
            ui.btn_secondary(
                "projects-gh-other",
                ui.l.t("ui.projects_gh_other_account"),
                this.focus.get("projects-gh-other", cx),
            )
            .on_activate(cx, show_sign_in),
        ))
}

fn entry_key(path: &str) -> String {
    format!("projects-gh-entry:{path}")
}

/// Pastas e arquivos legíveis aceitam ação.
fn is_open(kind: GitHubEntryKind) -> bool {
    matches!(kind, GitHubEntryKind::Folder | GitHubEntryKind::File)
}

fn files_side(this: &PromptLens, ui: &Ui, s: &AppState, cx: &Context<PromptLens>) -> Div {
    let github = &this.areas.projects.github;
    let subtitle = format!(
        "{} / {}",
        github.repo.as_ref().map_or("", |r| r.full_name.as_str()),
        github.branch.as_deref().unwrap_or_default()
    );
    let level = github.levels.last();
    let folders = level
        .into_iter()
        .flat_map(|level| &level.entries)
        .filter(|entry| entry.kind == GitHubEntryKind::Folder)
        .map(|entry| {
            let key = format!("projects-gh-side:{}", entry.path);
            let (path, sha) = (entry.path.clone(), entry.sha.clone());
            area::side_item(
                ui,
                SharedString::from(key.clone()),
                "▣",
                spaced_path(&entry.path),
                false,
                this.focus.get(key, cx),
            )
            .on_activate(cx, move |this, window, cx| {
                open_folder(this, path.clone(), sha.clone(), window, cx);
            })
        });
    let up = parent_name(&github.levels).map(|parent| {
        let name = if parent.is_empty() {
            ui.l.t("ui.projects_gh_root").to_string()
        } else {
            parent
        };
        area::side_action(
            ui,
            "projects-gh-up",
            ui.l.f("ui.projects_gh_up", &[("name", &name)]),
            this.focus.get("projects-gh-up", cx),
        )
        .on_activate(cx, folder_up)
    });
    div()
        .child(area::side_header(
            ui,
            ui.l.t("ui.projects_gh_repository"),
            subtitle,
        ))
        .children(up)
        .children(folders)
        .child(
            area::side_action(
                ui,
                "projects-gh-revision",
                ui.l.t("ui.projects_gh_change_revision"),
                this.focus.get("projects-gh-revision", cx),
            )
            .on_activate(cx, |this, _, cx| {
                state(this).branches_open = !state(this).branches_open;
                cx.notify();
            }),
        )
        .child(area::project_context(ui, s))
}

fn files(
    this: &PromptLens,
    ui: &Ui,
    s: &AppState,
    sources: &ProjectSources,
    cx: &Context<PromptLens>,
) -> Div {
    let github = &this.areas.projects.github;
    let loading = github.request.is_some();
    let branch = github.branch.clone().unwrap_or_default();
    let branch_chip = area::chip(
        ui,
        "projects-gh-branch",
        "⑂",
        ui.l.f("ui.projects_gh_branch", &[("branch", &branch)]),
        true,
        this.focus.get("projects-gh-branch", cx),
    )
    .on_activate(cx, |this, _, cx| {
        state(this).branches_open = !state(this).branches_open;
        cx.notify();
    });
    let chips = div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .child(branch_chip)
        .children(
            github
                .commit
                .as_ref()
                .map(|commit| tag(ui, "#", short_sha(commit))),
        );
    let level = github.levels.last();
    let count = github.selected.len();
    let heading = level
        .map(|level| level.path.as_str())
        .filter(|path| !path.is_empty())
        .map_or_else(|| ui.l.t("ui.projects_gh_files").to_string(), spaced_path);
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(group(ui, heading).min_w_0().truncate())
        .when(count > 0, |d| {
            d.child(
                ui.micro(counted(
                    ui.l,
                    count,
                    "ui.projects_gh_selected_one",
                    "ui.projects_gh_selected_many",
                ))
                .text_color(ui.p.primary())
                .flex_none(),
            )
        });
    let root = ui.l.t("ui.projects_gh_root");
    let rows = level
        .into_iter()
        .flat_map(|level| &level.entries)
        .map(|entry| entry_row(this, ui, entry, &root, cx));
    let empty = level
        .is_some_and(|level| level.entries.is_empty())
        .then(|| muted(ui, ui.l.t("ui.projects_gh_folder_empty")));
    let enabled = count > 0
        && !loading
        && !github.linking
        && github.commit.is_some()
        && !store_locked(sources.load_state());
    let retry = (github.levels.is_empty() && !loading).then(|| {
        inline(
            ui.btn_secondary(
                "projects-gh-files-retry",
                ui.l.t("ui.projects_retry"),
                this.focus.get("projects-gh-files-retry", cx),
            )
            .on_activate(cx, |this, window, cx| match state(this).branch.clone() {
                Some(branch) => select_branch(this, branch, window, cx),
                None => show_repos(this, window, cx),
            }),
        )
    });
    stack()
        .child(
            ui.headline_lg(
                github
                    .repo
                    .as_ref()
                    .map(|r| r.full_name.clone())
                    .unwrap_or_default(),
            )
            .truncate(),
        )
        .child(chips)
        .when(github.branches_open, |d| d.child(branch_menu(this, ui, cx)))
        .child(header)
        .child(stack().gap(px(4.)).children(rows))
        .children(empty)
        .when(level.is_some_and(|level| level.truncated), |d| {
            d.child(area::notice(ui, ui.l.t("ui.projects_gh_truncated")))
        })
        .when(loading, |d| {
            d.child(muted(ui, ui.l.t("ui.projects_gh_loading")))
        })
        .children(failure_note(this, ui))
        .children(retry)
        .child(area::notice(ui, ui.l.t("ui.projects_gh_pinned")))
        .child(
            area::cta(
                ui,
                "projects-gh-link",
                format!(
                    "✓ {}",
                    ui.l.f("ui.projects_gh_link", &[("project", &s.project_name())])
                ),
                enabled,
                this.focus.get("projects-gh-link", cx),
            )
            .when(enabled, |b| b.on_activate(cx, link)),
        )
}

fn entry_row(
    this: &PromptLens,
    ui: &Ui,
    entry: &GitHubEntry,
    root: &str,
    cx: &Context<PromptLens>,
) -> AnyElement {
    let name = entry.name().to_string();
    let detail = entry_detail(ui.l, entry, root);
    if !is_open(entry.kind) {
        return static_row(ui, "⛨", name, detail).into_any_element();
    }
    let key = entry_key(&entry.path);
    let selected = this.areas.projects.github.selected.contains(&entry.path);
    let folder = entry.kind == GitHubEntryKind::Folder;
    let glyph = if folder {
        "▣"
    } else if selected {
        "✓"
    } else {
        "▤"
    };
    let (path, sha) = (entry.path.clone(), entry.sha.clone());
    area::row(
        ui,
        SharedString::from(key.clone()),
        glyph,
        name,
        detail,
        this.focus.get(key, cx),
    )
    .when(selected, |d| d.bg(ui.p.primary_tint()))
    .on_activate(cx, move |this, window, cx| {
        if folder {
            open_folder(this, path.clone(), sha.clone(), window, cx);
        } else {
            let selected = &mut state(this).selected;
            if !selected.remove(&path) {
                selected.insert(path.clone());
            }
            cx.notify();
        }
    })
    .into_any_element()
}

fn branch_menu(this: &PromptLens, ui: &Ui, cx: &Context<PromptLens>) -> Div {
    let github = &this.areas.projects.github;
    let chips = github.branches.iter().map(|name| {
        let current = github.branch.as_ref() == Some(name);
        let key = format!("projects-gh-branch:{name}");
        let chosen = name.clone();
        area::chip(
            ui,
            SharedString::from(key.clone()),
            if current { "✓" } else { "⑂" },
            name.clone(),
            current,
            this.focus.get(key, cx),
        )
        .on_activate(cx, move |this, window, cx| {
            select_branch(this, chosen.clone(), window, cx);
        })
    });
    let more = (github.more_branches && github.request.is_none()).then(|| {
        ui.btn_secondary(
            "projects-gh-branch-more",
            ui.l.t("ui.projects_more"),
            this.focus.get("projects-gh-branch-more", cx),
        )
        .on_activate(cx, load_branches)
    });
    area::panel(ui).child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(chips)
            .children(more),
    )
}

// --- Decisões ---

fn filter_repos<'a>(repos: &'a [GitHubRepo], query: &str) -> Vec<&'a GitHubRepo> {
    let query = query.trim().to_lowercase();
    repos
        .iter()
        .filter(|repo| repo.full_name.to_lowercase().contains(&query))
        .collect()
}

fn repo_detail(l: L, repo: &GitHubRepo) -> String {
    let visibility = l.t(if repo.is_private {
        "ui.projects_gh_private"
    } else {
        "ui.projects_gh_public"
    });
    [
        Some(visibility.as_ref()),
        repo.language.as_deref(),
        Some(repo.default_branch.as_str()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

fn spaced_path(path: &str) -> String {
    path.replace('/', " / ")
}

/// Caminho da pasta acima; nulo na raiz.
fn parent_name(levels: &[Level]) -> Option<String> {
    let parent = levels.len().checked_sub(2)?;
    Some(spaced_path(&levels.get(parent)?.path))
}

fn size_text(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{} KB", bytes.div_ceil(1024)),
        _ => format!("{} MB", bytes.div_ceil(1_048_576)),
    }
}

fn entry_detail(l: L, entry: &GitHubEntry, root: &str) -> String {
    match entry.kind {
        GitHubEntryKind::Folder => l.t("ui.projects_gh_folder").to_string(),
        GitHubEntryKind::Protected => l.t("ui.projects_gh_protected").to_string(),
        GitHubEntryKind::Other => l.t("ui.projects_gh_other").to_string(),
        GitHubEntryKind::File => {
            let folder = entry
                .path
                .rsplit_once('/')
                .map_or_else(|| root.to_string(), |(folder, _)| spaced_path(folder));
            format!("{folder} · {}", size_text(entry.size))
        }
    }
}

/// Mensagem da falha; cancelar não é problema.
fn failure_key(failure: GitHubFailure) -> Option<&'static str> {
    Some(match failure {
        GitHubFailure::Cancelled => return None,
        GitHubFailure::NotConfigured => "ui.projects_gh_off",
        GitHubFailure::Expired => "ui.projects_gh_fail_expired",
        GitHubFailure::Denied => "ui.projects_gh_fail_denied",
        GitHubFailure::Rejected => "ui.projects_gh_fail_rejected",
        GitHubFailure::Offline => "ui.projects_gh_fail_offline",
        GitHubFailure::RateLimited => "ui.projects_gh_fail_rate",
        GitHubFailure::NoAccess => "ui.projects_gh_fail_access",
        GitHubFailure::NotFound => "ui.projects_gh_fail_not_found",
        GitHubFailure::Empty => "ui.projects_gh_fail_empty",
        GitHubFailure::SaveFailed => "ui.projects_fail_save",
        GitHubFailure::Unexpected => "ui.projects_gh_fail_unexpected",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    fn repo(name: &str) -> GitHubRepo {
        GitHubRepo {
            id: 1,
            full_name: name.into(),
            default_branch: "main".into(),
            is_private: true,
            language: None,
            can_read: true,
        }
    }

    fn entry(path: &str, kind: GitHubEntryKind, size: u64) -> GitHubEntry {
        GitHubEntry {
            path: path.into(),
            sha: "s".into(),
            kind,
            size,
        }
    }

    #[test]
    fn search_ignores_case_and_spaces() {
        let repos = [repo("Atlas/Mobile"), repo("atlas/web")];
        assert_eq!(filter_repos(&repos, " mob ").len(), 1);
        assert_eq!(filter_repos(&repos, "").len(), 2);
        assert_eq!(repo_detail(L(Lang::PtBr), &repos[0]), "Privado · main");
    }

    #[test]
    fn entry_detail_shows_folder_size_or_reason() {
        let l = L(Lang::PtBr);
        let file = entry("app/state/a.kt", GitHubEntryKind::File, 3000);
        assert_eq!(entry_detail(l, &file, "Raiz"), "app / state · 3 KB");
        let top = entry("README.md", GitHubEntryKind::File, 10);
        assert_eq!(entry_detail(l, &top, "Raiz"), "Raiz · 10 B");
        let secret = entry(".env", GitHubEntryKind::Protected, 10);
        assert!(entry_detail(l, &secret, "Raiz").starts_with("Bloqueado"));
        assert!(!is_open(secret.kind));
        assert_eq!(size_text(3 * 1_048_576), "3 MB");
    }

    #[test]
    fn cancel_is_not_a_failure_and_parent_exists_below_root() {
        assert_eq!(failure_key(GitHubFailure::Cancelled), None);
        assert!(failure_key(GitHubFailure::Offline).is_some());
        let level = |path: &str| Level {
            path: path.into(),
            entries: Vec::new(),
            truncated: false,
        };
        assert_eq!(parent_name(&[level("")]), None);
        assert_eq!(parent_name(&[level(""), level("app")]), Some(String::new()));
    }

    #[test]
    fn guide_urls_are_valid_https_github_settings_links() {
        assert_eq!(
            GITHUB_PAT_NEW_URL,
            "https://github.com/settings/personal-access-tokens/new"
        );
        assert_eq!(
            GITHUB_OAUTH_NEW_URL,
            "https://github.com/settings/applications/new"
        );
        for url in [GITHUB_PAT_NEW_URL, GITHUB_OAUTH_NEW_URL] {
            assert!(url.starts_with("https://"), "{url}");
            assert!(
                url.bytes().all(|b| b.is_ascii_graphic() && b != b'"'),
                "{url}"
            );
        }
    }

    #[test]
    fn guide_and_client_id_i18n_keys_exist_in_pt_and_en() {
        let keys = [
            "ui.projects_gh_guide_toggle",
            "ui.projects_gh_guide_pat_title",
            "ui.projects_gh_guide_pat_body",
            "ui.projects_gh_guide_pat_open",
            "ui.projects_gh_guide_oauth_title",
            "ui.projects_gh_guide_oauth_body",
            "ui.projects_gh_guide_oauth_open",
            "ui.projects_gh_guide_open_failed",
            "ui.projects_gh_client_id_toggle",
            "ui.projects_gh_client_id_label",
            "ui.projects_gh_client_id_save",
            "ui.projects_gh_client_id_clear",
            "ui.projects_gh_client_id_source_saved",
            "ui.projects_gh_client_id_source_env",
            "ui.projects_gh_client_id_source_none",
        ];
        for key in keys {
            let pt = L(Lang::PtBr).t(key);
            let en = L(Lang::En).t(key);
            assert_ne!(pt, key, "missing pt-BR translation for {key}");
            assert_ne!(en, key, "missing en translation for {key}");
            assert!(!pt.trim().is_empty(), "empty pt-BR translation for {key}");
            assert!(!en.trim().is_empty(), "empty en translation for {key}");
        }
    }

    #[test]
    fn client_id_source_reports_saved_env_or_none() {
        assert_eq!(
            client_id_source(Some("Iv1.saved"), Some("Iv1.env")),
            ClientIdSource::Saved
        );
        assert_eq!(
            client_id_source(Some("   "), Some("Iv1.env")),
            ClientIdSource::Env
        );
        assert_eq!(client_id_source(None, Some("   ")), ClientIdSource::None);
        assert_eq!(client_id_source(None, None), ClientIdSource::None);
    }
}
