//! `GitHubSourcesTest` e a parte de login do `GitHubFlowTest`.

use super::super::blocking;
use super::super::github::GitHubClient;
use super::super::http::{TokenError, TokenSource, build_client};
use super::*;

struct Fixed;

impl TokenSource for Fixed {
    fn token<'a>(
        &'a self,
        _: Option<&'a SecretText>,
    ) -> BoxFuture<'a, Result<Option<SecretText>, TokenError>> {
        Box::pin(std::future::ready(Ok(Some(SecretText::new(
            "SEGREDO-equipe",
        )))))
    }
}

async fn enter(sources: &ProjectSources, token: &str) -> GitHubAccount {
    sources
        .use_github_token(SecretText::new(token))
        .await
        .unwrap()
}

async fn choose(
    sources: &ProjectSources,
    account: &GitHubAccount,
    paths: &[&str],
) -> GitHubSelection {
    let account = account.reference();
    let repo = sources
        .github_repositories(&account, 1)
        .await
        .unwrap()
        .items
        .remove(0);
    let commit = sources
        .github_head(&account, repo.id, &repo.default_branch)
        .await
        .unwrap();
    GitHubSelection {
        account,
        branch: repo.default_branch.clone(),
        repo,
        commit,
        paths: paths.iter().map(|path| (*path).to_string()).collect(),
    }
}

async fn link(sources: &ProjectSources, project: &str, paths: &[&str]) -> Vec<SourceRef> {
    let account = enter(sources, "SEGREDO-equipe").await;
    let selection = choose(sources, &account, paths).await;
    let linked = sources.link_github(project, &selection).await.unwrap();
    assert!(linked.other_revision.is_empty());
    linked.linked
}

fn change_readme(lab: &Lab) {
    let mut hub = lock(&lab.hub);
    hub.heads.insert("main".into(), C2.into());
    hub.trees.insert(C2.into(), tree(&[("README.md", B4)]));
    hub.blobs.insert(B4.into(), "# Atlas\n\nMudou.".into());
}

#[tokio::test(flavor = "multi_thread")]
async fn device_flow_shows_the_code_and_links_a_fixed_revision() {
    let lab = Lab::new();
    let sources = lab.open();
    let mut prompt = None;
    let account = sources
        .sign_in_github(|shown| prompt = Some(shown))
        .await
        .unwrap();
    let prompt = prompt.unwrap();
    assert_eq!(prompt.user_code, "ABCD-1234");
    assert_eq!(prompt.verification_uri, "https://github.com/login/device");
    assert_eq!(
        (account.id.as_str(), account.login.as_str()),
        ("7", "equipe-atlas")
    );
    assert!(account.can_write());

    let reference = account.reference();
    let first = sources.github_repositories(&reference, 1).await.unwrap();
    let second = sources.github_repositories(&reference, 2).await.unwrap();
    assert!(first.has_more && !second.has_more);
    assert_eq!(second.items[0].full_name, "atlas/api");
    let branches = sources.github_branches(&reference, 42, 1).await.unwrap();
    assert_eq!(branches.items, ["main"]);
    let root = sources.github_folder(&reference, 42, C1, "").await.unwrap();
    let kinds: Vec<_> = root
        .entries
        .iter()
        .map(|entry| (entry.path.as_str(), entry.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("src", GitHubEntryKind::Folder),
            (".env", GitHubEntryKind::Protected),
            ("README.md", GitHubEntryKind::File),
        ]
    );
    let inner = sources
        .github_folder(&reference, 42, T1, "src")
        .await
        .unwrap();
    assert!(
        inner
            .entries
            .iter()
            .any(|entry| entry.path == "src/Main.kt")
    );

    let selection = choose(&sources, &account, &["README.md", "src/Main.kt"]).await;
    let linked = sources
        .link_github("atlas", &selection)
        .await
        .unwrap()
        .linked;
    assert!(linked.iter().all(|source| source.revision == C1
        && source.item_id == "42"
        && source.container.as_deref() == Some("atlas/mobile")
        && source.branch.as_deref() == Some("main")));
    // Dois arquivos do mesmo repositório não dividem a cópia.
    for (source, text) in linked
        .iter()
        .zip(["# Atlas\n\nLeia primeiro.", "fun main() {}"])
    {
        assert_eq!(
            sources.read(source, false).await.content.as_deref(),
            Some(text)
        );
    }
    let origin = sources.origin(&linked[0]);
    assert_eq!(origin.account.as_deref(), Some("equipe-atlas"));
    assert_eq!(
        (origin.path.as_str(), origin.revision.as_str()),
        ("README.md", C1)
    );
    assert!(
        lab.paths()
            .iter()
            .filter(|request| !request.contains("/login/"))
            .all(|request| request.starts_with("GET ")),
        "só leitura"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn device_flow_respects_pending_slow_down_and_server_interval() {
    let lab = Lab::new();
    lock(&lab.hub).polls = [
        r#"{"error":"authorization_pending"}"#,
        r#"{"error":"slow_down"}"#,
        r#"{"error":"slow_down","interval":20}"#,
        r#"{"access_token":"SEGREDO-equipe"}"#,
    ]
    .map(Response::ok)
    .to_vec();
    let account = lab.open().sign_in_github(|_| {}).await.unwrap();
    assert_eq!(account.login, "equipe-atlas");
    assert_eq!(*lock(&lab.waits), [5, 5, 10, 20]);
}

#[tokio::test(flavor = "multi_thread")]
async fn device_flow_stops_on_expiry_denial_and_local_deadline() {
    for (answer, expected) in [
        ("expired_token", GitHubFailure::Expired),
        ("access_denied", GitHubFailure::Denied),
        ("device_flow_disabled", GitHubFailure::NotConfigured),
    ] {
        let lab = Lab::new();
        lock(&lab.hub).polls = vec![Response::ok(format!(r#"{{"error":"{answer}"}}"#))];
        let sources = lab.open();
        assert_eq!(sources.sign_in_github(|_| {}).await, Err(expected));
        assert!(lock(&lab.vault.values).is_empty());
    }
    // O código vale 900 s e a pessoa nunca confirma.
    let lab = Lab::new();
    lock(&lab.hub).polls = vec![Response::ok(r#"{"error":"authorization_pending"}"#); 200];
    let result = lab.open().sign_in_github(|_| {}).await;
    assert_eq!(result, Err(GitHubFailure::Expired));
    assert_eq!(lock(&lab.waits).iter().sum::<u64>(), 900);
    assert_eq!(lab.server.count(), 180, "código e 179 consultas");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_the_device_flow_ignores_the_late_token() {
    let lab = Lab::new();
    let (reached, arrived) = channel();
    let (release, gate) = channel();
    lock(&lab.hub).hold = Some((reached, Arc::new(Mutex::new(gate))));
    let sources = lab.open();
    let running = {
        let sources = sources.clone();
        tokio::spawn(async move { sources.sign_in_github(|_| {}).await })
    };
    blocking(move || arrived.recv_timeout(Duration::from_secs(10)).unwrap()).await;
    sources.cancel_github();
    assert_eq!(running.await.unwrap(), Err(GitHubFailure::Cancelled));
    release.send(()).unwrap();
    assert!(sources.github_accounts().unwrap().is_empty());
    assert!(lock(&lab.vault.values).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_pasted_token_never_enters_the_vault() {
    let lab = Lab::new();
    let sources = lab.open();
    for token in ["", "com\nquebra", "desconhecido"] {
        let result = sources.use_github_token(SecretText::new(token)).await;
        assert_eq!(result, Err(GitHubFailure::Rejected));
    }
    assert_eq!(lab.server.count(), 1, "só o token com forma válida saiu");
    assert!(lock(&lab.vault.values).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn reopening_keeps_the_revision_until_the_update_is_approved() {
    let lab = Lab::new();
    let before = link(&lab.open(), "atlas", &["README.md"]).await.remove(0);
    change_readme(&lab);
    lock(&lab.hub).full_name = "atlas/app".into();
    let sources = lab.open();
    let read = sources.read(&before, false).await;
    assert_eq!(read.content.as_deref(), Some("# Atlas\n\nLeia primeiro."));
    assert_eq!(read.source.revision, C1);
    assert_eq!(read.source.container.as_deref(), Some("atlas/app"));

    let update = sources.find_update(&before).await;
    assert_eq!(
        update,
        SourceUpdate::Available {
            commit: C2.into(),
            text: "# Atlas\n\nMudou.".into(),
            truncated: false,
        }
    );
    assert_eq!(sources.sources_for("atlas")[0].revision, C1);
    assert!(sources.approve_update(&before, C2).await);
    // Uma comparação antiga não desfaz a aprovação.
    assert!(!sources.approve_update(&before, C1).await);
    let after = sources.sources_for("atlas").remove(0);
    assert_eq!(after.revision, C2);
    // Sem rede, a cópia da revisão antiga não aparece no lugar da aprovada.
    assert_eq!(lab.copies(), 1);
    let read = sources.read(&after, false).await;
    assert_eq!(read.content.as_deref(), Some("# Atlas\n\nMudou."));
    assert_eq!(sources.find_update(&after).await, SourceUpdate::Current);

    {
        let mut hub = lock(&lab.hub);
        hub.heads.insert("main".into(), C3.into());
        hub.trees.insert(C3.into(), tree(&[("OUTRO.md", B1)]));
    }
    assert_eq!(
        sources.find_update(&after).await,
        SourceUpdate::FileGone { commit: C3.into() }
    );
    lock(&lab.hub).heads.clear();
    assert_eq!(sources.find_update(&after).await, SourceUpdate::BranchGone);
    // A branch sumiu, mas a revisão fixada continua legível.
    assert_eq!(sources.read(&after, false).await.state, SourceState::Ok);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_revision_only_enters_through_the_comparison() {
    let lab = Lab::new();
    let sources = lab.open();
    let before = link(&sources, "atlas", &["README.md"]).await.remove(0);
    sources.read(&before, false).await;
    change_readme(&lab);
    let account = sources.github_accounts().unwrap().remove(0);
    let selection = choose(&sources, &account, &["README.md"]).await;
    assert_eq!(selection.commit, C2);
    let again = sources.link_github("atlas", &selection).await.unwrap();
    assert_eq!(again.other_revision, ["README.md"]);
    assert!(again.linked.is_empty());
    assert_eq!(sources.sources_for("atlas")[0].revision, C1);

    assert!(sources.approve_update(&before, C2).await);
    let approved = sources.sources_for("atlas").remove(0);
    lab.server.stop();
    let offline = sources.read(&approved, true).await;
    assert_eq!(
        (offline.state, offline.content),
        (SourceState::OFFLINE, None)
    );
    assert_eq!(
        sources.check(&attachment(&approved, true)).await,
        SourceCheck::Unconfirmed
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn protected_binary_and_linked_entries_are_not_read() {
    let lab = Lab::new();
    lock(&lab.hub).trees.insert(
        C1.into(),
        format!(
            r#"{{"tree":[
            {{"path":".env","mode":"100644","type":"blob","sha":"{B2}"}},
            {{"path":"atalho.txt","mode":"120000","type":"blob","sha":"{B1}"}},
            {{"path":"modulo","mode":"160000","type":"commit","sha":"{C2}"}},
            {{"path":"src","mode":"040000","type":"tree","sha":"{T1}"}}],"truncated":true}}"#
        ),
    );
    let client = GitHubClient::new(build_client().unwrap(), Arc::new(Fixed), &lab.server.base());
    let folder = client.folder(42, C1, "").await.unwrap();
    assert!(folder.truncated);
    let kind = |path: &str| {
        folder
            .entries
            .iter()
            .find(|entry| entry.path == path)
            .unwrap()
            .kind
    };
    assert_eq!(kind("atalho.txt"), GitHubEntryKind::Other);
    assert_eq!(kind("modulo"), GitHubEntryKind::Other);
    for (path, expected) in [
        (".env", SourceState::Unsupported),
        ("atalho.txt", SourceState::Unsupported),
        ("src/logo.txt", SourceState::Unsupported),
        ("../segredo", SourceState::Unsupported),
        // Lista cortada: não dá para afirmar que o arquivo não existe.
        ("nao-listado.md", SourceState::TooLarge),
        ("src/nao-existe.kt", SourceState::Removed),
    ] {
        assert_eq!(
            client.file(42, path, C1).await.unwrap_err(),
            expected,
            "{path}"
        );
    }
    lock(&lab.hub)
        .trees
        .insert(C1.into(), tree(&[("README.md", B1)]));
    let short = client
        .with_max_bytes(8)
        .file(42, "README.md", C1)
        .await
        .unwrap();
    assert_eq!((short.text.trim(), short.truncated), ("# Atlas", true));

    let sources = lab.open();
    let account = enter(&sources, "SEGREDO-equipe").await;
    for path in [
        ".env",
        "certs/server.pem",
        "a/../b.md",
        "app/logo.png",
        "node_modules/x.js",
    ] {
        let selection = choose(&sources, &account, &[path]).await;
        assert_eq!(
            sources.link_github("atlas", &selection).await,
            Err(LinkFailure::Invalid),
            "{path}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_the_account_during_a_download_discards_the_answer() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&sources, "atlas", &["README.md"]).await.remove(0);
    let (reached, arrived) = channel();
    let (release, gate) = channel();
    lock(&lab.hub).hold = Some((reached, Arc::new(Mutex::new(gate))));
    let reading = {
        let (sources, source) = (sources.clone(), source.clone());
        tokio::spawn(async move { sources.read(&source, false).await })
    };
    blocking(move || arrived.recv_timeout(Duration::from_secs(10)).unwrap()).await;
    let account = sources.github_accounts().unwrap().remove(0);
    let before = lab.server.count();
    assert!(sources.disconnect_github(&account).await);
    assert_eq!(lab.server.count(), before, "desconectar é local");
    release.send(()).unwrap();
    let late = reading.await.unwrap();
    assert!(late.discarded && late.content.is_none());
    assert!(lock(&lab.vault.values).is_empty());
    assert_eq!(lab.blocked(), BTreeSet::from([source.id.clone()]));
    assert_eq!(lab.copies(), 0);
    assert_eq!(
        sources.check(&attachment(&source, false)).await,
        SourceCheck::Blocked
    );
    assert_eq!(sources.sources_for("atlas").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn accounts_live_by_id_even_when_a_login_is_recycled() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&sources, "atlas", &["README.md"]).await.remove(0);
    // A conta 8 ficou com o login antigo da 7.
    lock(&lab.hub)
        .users
        .insert("SEGREDO-outra".into(), (8, "equipe-atlas".into()));
    enter(&sources, "SEGREDO-outra").await;
    let accounts = sources.github_accounts().unwrap();
    let ids = |accounts: &[GitHubAccount]| -> Vec<String> {
        accounts.iter().map(|account| account.id.clone()).collect()
    };
    assert_eq!(ids(&accounts), ["7", "8"]);
    assert_eq!(sources.read(&source, false).await.state, SourceState::Ok);
    sources.select_github_account(&accounts[0]).unwrap();
    assert_eq!(ids(&sources.github_accounts().unwrap()), ["8", "7"]);
    let vault = lock(&lab.vault.values).clone();
    assert_eq!(vault["remote.github.token.7"], "SEGREDO-equipe");
    assert_eq!(vault["remote.github.token.8"], "SEGREDO-outra");
}

#[tokio::test(flavor = "multi_thread")]
async fn failures_are_told_apart_and_never_retried() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&sources, "atlas", &["README.md"]).await.remove(0);
    let message =
        |status, text: &str| Response::status(status, format!(r#"{{"message":"{text}"}}"#));
    let limited = |retry_after_secs| SourceState::RateLimited { retry_after_secs };
    for (response, expected) in [
        (
            Response::status(429, "").header("Retry-After", "30"),
            limited(Some(30)),
        ),
        (
            message(403, "You have exceeded a secondary rate limit"),
            limited(None),
        ),
        (
            Response::status(403, "")
                .header("X-RateLimit-Remaining", "0")
                .header("X-RateLimit-Reset", "1"),
            limited(Some(1)),
        ),
        (
            Response::status(500, ""),
            SourceState::Failed {
                code: Some(500),
                reason: None,
            },
        ),
    ] {
        lock(&lab.hub).failure = Some(response);
        let before = lab.server.count();
        assert_eq!(sources.read(&source, false).await.state, expected);
        assert_eq!(lab.server.count(), before + 1);
        assert_eq!(
            sources.check(&attachment(&source, false)).await,
            SourceCheck::Unconfirmed
        );
    }
    assert!(lab.blocked().is_empty());
    lock(&lab.hub).failure = Some(Response::status(409, ""));
    assert_eq!(
        sources.github_head(&source.account, 42, "main").await,
        Err(GitHubFailure::Empty)
    );
    lock(&lab.hub).failure = Some(message(
        403,
        "Resource protected by organization SAML enforcement",
    ));
    assert_eq!(
        sources.read(&source, false).await.state,
        SourceState::NoAccess
    );
    assert_eq!(lab.blocked(), BTreeSet::from([source.id]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_token_ends_every_file_of_the_account() {
    let lab = Lab::new();
    let sources = lab.open();
    let linked = link(&sources, "atlas", &["README.md", "src/Main.kt"]).await;
    for source in &linked {
        sources.read(source, false).await;
    }
    assert_eq!(lab.copies(), 2);
    lock(&lab.hub).users.clear();
    // Vale também quando a recusa aparece só ao navegar.
    assert_eq!(
        sources.github_repositories(&linked[0].account, 1).await,
        Err(GitHubFailure::Rejected)
    );
    let ids: BTreeSet<String> = linked.iter().map(|source| source.id.clone()).collect();
    assert_eq!(lab.blocked(), ids);
    assert_eq!(lab.copies(), 0);
    lab.server.stop();
    assert_eq!(
        sources.check(&attachment(&linked[1], true)).await,
        SourceCheck::Blocked
    );
    assert_eq!(
        sources.health(&linked[1].id),
        Some(SourceState::ReauthRequired)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_out_of_reach_in_its_revision_blocks_the_send() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&sources, "atlas", &["README.md"]).await.remove(0);
    sources.read(&source, false).await;
    lock(&lab.hub).trees.remove(C1);
    assert_eq!(
        sources.check(&attachment(&source, false)).await,
        SourceCheck::Blocked
    );
    assert_eq!(
        sources.read(&source, false).await.state,
        SourceState::Removed
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn unlink_is_local_and_a_gone_account_cannot_link() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&sources, "atlas", &["README.md"]).await.remove(0);
    let account = sources.github_accounts().unwrap().remove(0);
    let selection = choose(&sources, &account, &["README.md"]).await;
    let before = lab.server.count();
    assert!(sources.unlink(&source).await);
    assert!(sources.sources_for("atlas").is_empty());
    assert!(sources.disconnect_github(&account).await);
    assert_eq!(
        sources.link_github("atlas", &selection).await,
        Err(LinkFailure::AccountGone)
    );
    assert_eq!(lab.server.count(), before);
}

fn sha(digit: char) -> String {
    std::iter::repeat_n(digit, 40).collect()
}

fn tree_with(entries: &[(&str, &str, bool)], truncated: bool) -> String {
    let items: Vec<String> = entries
        .iter()
        .map(|(name, sha, is_tree)| {
            let (mode, kind) = if *is_tree {
                ("040000", "tree")
            } else {
                ("100644", "blob")
            };
            format!(
                r#"{{"path":"{name}","mode":"{mode}","type":"{kind}","sha":"{sha}","size":10}}"#
            )
        })
        .collect();
    format!(
        r#"{{"truncated":{truncated},"tree":[{}]}}"#,
        items.join(",")
    )
}

/// Configura uma árvore com profundidade D = 5 e K = 5 arquivos na folha.
fn populate_deep_tree(lab: &Lab) -> Vec<&'static str> {
    let d1 = sha('1');
    let d2 = sha('2');
    let d3 = sha('3');
    let d4 = sha('4');
    let mut hub = lock(&lab.hub);
    hub.trees
        .insert(C1.into(), tree_with(&[("a", &d1, true)], false));
    hub.trees.insert(d1, tree_with(&[("b", &d2, true)], false));
    hub.trees.insert(d2, tree_with(&[("c", &d3, true)], false));
    hub.trees.insert(d3, tree_with(&[("d", &d4, true)], false));
    hub.trees.insert(
        d4,
        tree_with(
            &[
                ("f1.rs", B1, false),
                ("f2.rs", B2, false),
                ("f3.rs", B1, false),
                ("f4.rs", B2, false),
                ("f5.rs", B1, false),
            ],
            false,
        ),
    );
    vec![
        "a/b/c/d/f1.rs",
        "a/b/c/d/f2.rs",
        "a/b/c/d/f3.rs",
        "a/b/c/d/f4.rs",
        "a/b/c/d/f5.rs",
    ]
}

fn attachments(sources: &[SourceRef]) -> Vec<String> {
    sources
        .iter()
        .enumerate()
        .map(|(i, source)| {
            SourceAttachmentId {
                source_id: source.id.clone(),
                stale_accepted: false,
                nonce: format!("n{i}"),
            }
            .encode()
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_check_coalesces_deep_files_into_two_requests() {
    let lab = Lab::new();
    let paths = populate_deep_tree(&lab);
    let sources = lab.open();
    let linked = link(&sources, "atlas", &paths).await;
    assert_eq!(linked.len(), 5);

    let before = lab.server.count();
    let ids = attachments(&linked);
    assert_eq!(sources.check(&ids).await, SourceCheck::Ok);
    let after = lab.server.count();
    // K = 5 arquivos na profundidade D = 5: 1 pedido de repositório + 1 árvore recursiva.
    assert_eq!(after - before, 2, "requests: {:?}", &lab.paths()[before..]);
    {
        let requests = lock(&lab.server.requests);
        let batch_requests = &requests[before..after];
        assert_eq!(batch_requests[0].path, "/repositories/42");
        assert_eq!(
            batch_requests[1].path,
            format!("/repositories/42/git/trees/{C1}")
        );
        assert_eq!(batch_requests[1].query, "recursive=1");
    }

    // O cache é descartado ao final de `check`: a próxima chamada verifica de novo na origem.
    assert_eq!(sources.check(&ids).await, SourceCheck::Ok);
    assert_eq!(lab.server.count() - after, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn truncated_recursive_tree_falls_back_to_segment_walk() {
    let lab = Lab::new();
    let paths = populate_deep_tree(&lab);
    let nm_sha = sha('9');
    {
        let mut hub = lock(&lab.hub);
        // A árvore recursiva volta cortada e sem os arquivos-alvo; os níveis individuais estão completos.
        hub.recursive_trees
            .insert(C1.into(), tree_with(&[("README.md", B1, false)], true));
        // Também testa pasta protegida (node_modules) na árvore recursiva não cortada depois.
        hub.trees
            .insert(nm_sha.clone(), tree_with(&[("x.js", B1, false)], false));
    }
    let sources = lab.open();
    let linked = link(&sources, "atlas", &paths).await;
    let before = lab.server.count();
    assert_eq!(sources.check(&attachments(&linked)).await, SourceCheck::Ok);
    let after = lab.server.count();
    // 1 repo + 1 recursiva cortada + 5 níveis coalescidos (C1, d1, d2, d3, d4) = 7 pedidos.
    assert_eq!(after - before, 7, "requests: {:?}", &lab.paths()[before..]);

    // Pasta-pai protegida na árvore recursiva deve devolver Removed como na caminhada por segmentos.
    {
        let mut hub = lock(&lab.hub);
        hub.recursive_trees.clear();
        hub.trees.insert(
            C1.into(),
            tree_with(&[("node_modules", &nm_sha, true)], false),
        );
    }
    let client = GitHubClient::new(build_client().unwrap(), Arc::new(Fixed), &lab.server.base());
    assert_eq!(
        client.file(42, "node_modules/x.js", C1).await.unwrap_err(),
        SourceState::Removed
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn oversized_recursive_tree_falls_back_to_segment_walk() {
    let lab = Lab::new();
    let paths = populate_deep_tree(&lab);
    {
        let mut hub = lock(&lab.hub);
        // Corpo maior que TREE_MAX_BYTES (8 MiB) dispara SourceState::TooLarge na árvore recursiva.
        let padding = " ".repeat(8 * 1024 * 1024 + 64);
        hub.recursive_trees.insert(
            C1.into(),
            format!(r#"{{"truncated":false,"tree":[{padding}]}}"#),
        );
    }
    let sources = lab.open();
    let linked = link(&sources, "atlas", &paths).await;
    let before = lab.server.count();
    assert_eq!(sources.check(&attachments(&linked)).await, SourceCheck::Ok);
    let after = lab.server.count();
    // 1 repo + 1 recursiva TooLarge + 5 níveis coalescidos = 7 pedidos.
    assert_eq!(after - before, 7, "requests: {:?}", &lab.paths()[before..]);
}

#[tokio::test(flavor = "multi_thread")]
async fn different_accounts_do_not_share_batch_cache_entries() {
    let lab = Lab::new();
    lock(&lab.hub).allowed_users.insert(8);
    let sources = lab.open();

    let account_a = enter(&sources, "SEGREDO-equipe").await;
    let selection_a = choose(&sources, &account_a, &["src/Main.kt"]).await;
    let linked_a = sources
        .link_github("atlas", &selection_a)
        .await
        .unwrap()
        .linked
        .remove(0);

    let account_b = enter(&sources, "SEGREDO-outra").await;
    let selection_b = choose(&sources, &account_b, &["src/Main.kt"]).await;
    let linked_b = sources
        .link_github("atlas", &selection_b)
        .await
        .unwrap()
        .linked
        .remove(0);

    let both = attachments(&[linked_a.clone(), linked_b.clone()]);

    // Com ambas as contas autorizadas, cada conta faz seus 2 pedidos (sem dividir cache).
    let before = lab.server.count();
    assert_eq!(sources.check(&both).await, SourceCheck::Ok);
    let after = lab.server.count();
    assert_eq!(after - before, 4, "requests: {:?}", &lab.paths()[before..]);

    // Se a conta 8 perde acesso ao repositório 42, não pode herdar o cache da conta 7.
    lock(&lab.hub).allowed_users.remove(&8);
    let before_revoked = lab.server.count();
    assert_eq!(sources.check(&both).await, SourceCheck::Blocked);
    let after_revoked = lab.server.count();
    // Conta 7 faz 2 pedidos (repo + tree); conta 8 falha no pedido de repo (404) = 3 pedidos.
    assert_eq!(
        after_revoked - before_revoked,
        3,
        "requests: {:?}",
        &lab.paths()[before_revoked..]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_check_latency_scales_with_two_round_trips() {
    let lab = Lab::new();
    let paths = populate_deep_tree(&lab);
    let sources = lab.open();
    let linked = link(&sources, "atlas", &paths).await;
    let ids = attachments(&linked);

    let per_request = Duration::from_millis(40);
    lock(&lab.hub).delay = Some(per_request);

    let before = lab.server.count();
    let started = std::time::Instant::now();
    assert_eq!(sources.check(&ids).await, SourceCheck::Ok);
    let elapsed = started.elapsed();
    let requests = lab.server.count() - before;

    assert_eq!(requests, 2);
    // 2 round-trips (~80 ms), bem abaixo dos D + 1 = 6 round-trips sequenciais (~240 ms).
    assert!(
        elapsed >= per_request * 2,
        "esperava ao menos 2 round-trips, levou {elapsed:?}"
    );
    assert!(
        elapsed < per_request * 5,
        "esperava 2 round-trips (~{:?}), mas levou {elapsed:?}",
        per_request * 2
    );
}
