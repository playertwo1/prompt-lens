//! `ProjectSourcesTest`: a jornada do Drive com HTTP, cofre lógico e arquivos de verdade.

use super::super::blocking;
use super::super::oauth::code_challenge;
use super::*;

async fn connect(lab: &Lab, sources: &ProjectSources, picked: &str) -> DriveConnection {
    let opened = Arc::default();
    let connection = sources
        .connect_drive(None, page(), consent(picked, &opened))
        .await
        .unwrap();
    assert_eq!(lock(&opened).len(), 1);
    assert!(lab.dir.path().exists());
    connection
}

async fn link(lab: &Lab, sources: &ProjectSources, project: &str) -> SourceRef {
    let connection = connect(lab, sources, "docA").await;
    assert!(
        sources.sources_for(project).is_empty(),
        "conectar não vincula"
    );
    assert!(connection.choices.iter().all(|choice| choice.selected));
    let linked = sources.link_drive(project, &connection).await.unwrap();
    assert_eq!(linked, sources.sources_for(project));
    linked.into_iter().next().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn consent_uses_pkce_state_and_the_official_picker() {
    let lab = Lab::new();
    let sources = lab.open();
    let opened = Arc::default();
    sources
        .connect_drive(None, page(), consent("docA", &opened))
        .await
        .unwrap();
    let url = lock(&opened)[0].clone();
    for (name, value) in [
        ("client_id", "cliente.apps.googleusercontent.com"),
        ("scope", "https://www.googleapis.com/auth/drive.file"),
        ("response_type", "code"),
        ("access_type", "offline"),
        ("prompt", "consent"),
        ("trigger_onepick", "true"),
        ("allow_multiple", "true"),
        ("code_challenge_method", "S256"),
    ] {
        assert_eq!(field(&url, name).as_deref(), Some(value), "{name}");
    }
    assert_eq!(field(&url, "login_hint"), None);
    let exchange = lock(&lab.server.requests)
        .iter()
        .find(|request| request.path == "/token")
        .cloned()
        .unwrap();
    let sent = format!("http://x/?{}", exchange.body);
    let verifier = field(&sent, "code_verifier").unwrap();
    assert_eq!(
        field(&url, "code_challenge"),
        Some(code_challenge(&verifier))
    );
    assert_ne!(field(&url, "state"), Some(verifier.clone()));
    assert!(!url.contains(&verifier));
    assert_eq!(field(&sent, "redirect_uri"), field(&url, "redirect_uri"));
    assert_eq!(field(&sent, "client_secret"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn link_survives_restart_and_shows_the_new_revision() {
    let lab = Lab::new();
    let source = link(&lab, &lab.open(), "atlas").await;
    let reopened = lab.open();
    assert_eq!(reopened.sources_for("atlas"), std::slice::from_ref(&source));
    let first = reopened.read(&source, false).await;
    assert_eq!(first.source.revision, "12");
    assert!(!first.revision_changed);
    assert_eq!(
        excerpts_of(first.content.as_deref().unwrap()),
        ["Primeiro parágrafo.", "Segundo parágrafo."]
    );
    let origin = reopened.origin(&first.source);
    assert_eq!(origin.account.as_deref(), Some("Trabalho"));
    assert_eq!(
        (origin.path.as_str(), origin.revision.as_str()),
        ("Doc docA", "12")
    );

    lock(&lab.google)
        .docs
        .insert("docA".into(), doc(13, "Texto editado na origem."));
    let second = reopened.read(&source, false).await;
    assert!(second.revision_changed);
    assert_eq!(second.content.as_deref(), Some("Texto editado na origem."));
    assert_eq!(reopened.sources_for("atlas")[0].revision, "13");
}

#[tokio::test(flavor = "multi_thread")]
async fn other_project_never_sees_the_link() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    assert!(sources.sources_for("boreal").is_empty());
    let forged = SourceRef {
        project_key: "boreal".into(),
        ..source.clone()
    };
    assert_eq!(sources.read(&forged, true).await.content, None);
    assert!(sources.forget_project("atlas").await);
    assert!(sources.sources_for("atlas").is_empty());
    assert_eq!(lab.blocked(), BTreeSet::from([source.id]));
}

#[tokio::test(flavor = "multi_thread")]
async fn tokens_never_reach_files_debug_or_errors() {
    let lab = Lab::new();
    let sources = lab.open();
    let connection = connect(&lab, &sources, "docA").await;
    let source = sources.link_drive("atlas", &connection).await.unwrap()[0].clone();
    let read = sources.read(&source, false).await;
    let account = sources
        .use_github_token(SecretText::new("SEGREDO-equipe"))
        .await
        .unwrap();
    let mut prompt = None;
    sources
        .sign_in_github(|shown| prompt = Some(shown))
        .await
        .unwrap();
    lock(&lab.google).revoke();
    let refused = sources.read(&source, false).await;
    let update = sources.find_update(&source).await;
    let debug = format!(
        "{connection:?} {source:?} {read:?} {account:?} {prompt:?} {refused:?} {update:?} {:?} {:?} {:?}",
        lab.config,
        sources.drive_accounts(),
        SecretText::new("SEGREDO-x"),
    );
    for private in ["SEGREDO", "example.com", "Primeiro parágrafo"] {
        assert!(!debug.contains(private), "{private} em Debug");
        for file in files(lab.dir.path()) {
            let bytes = std::fs::read(&file).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(private));
        }
    }
    // No cofre, cada token fica na entrada do id da conta, e o de acesso do Google não entra.
    let vault = lock(&lab.vault.values).clone();
    let secret = |key: &str| vault.get(key).map(String::as_str);
    assert_eq!(
        secret("remote.google-drive.token.conta-1"),
        Some("SEGREDO-renovacao")
    );
    assert_eq!(secret("remote.github.token.7"), Some("SEGREDO-equipe"));
    assert!(!vault.values().any(|value| value.contains("SEGREDO-acesso")));
}

#[tokio::test(flavor = "multi_thread")]
async fn secrets_inside_the_document_are_masked() {
    let lab = Lab::new();
    let key = format!("ghp_{}", "a1B2c3D4e5".repeat(4));
    lock(&lab.google)
        .docs
        .insert("docA".into(), doc(1, &format!("chave: {key}\n\nfim")));
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    let read = sources.read(&source, false).await;
    assert!(read.masked > 0);
    assert!(!read.content.unwrap().contains(&key));
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_revocation_blocks_the_send_and_erases_the_copy() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    assert!(sources.read(&source, false).await.content.is_some());
    assert_eq!(
        sources.check(&attachment(&source, false)).await,
        SourceCheck::Ok
    );

    lock(&lab.google).revoke();
    assert_eq!(
        sources.check(&attachment(&source, false)).await,
        SourceCheck::Blocked
    );
    assert_eq!(
        sources.health(&source.id),
        Some(SourceState::ReauthRequired)
    );
    assert_eq!(lab.blocked(), BTreeSet::from([source.id.clone()]));
    assert_eq!(lab.copies(), 0);
    lab.server.stop();
    assert_eq!(lab.open().read(&source, true).await.content, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn offline_asks_before_the_copy_and_never_confirms_fresh_excerpts() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    sources.read(&source, false).await;
    lab.server.stop();
    let asked = sources.read(&source, false).await;
    assert!(matches!(
        asked.state,
        SourceState::Offline { copy_from: Some(_) }
    ));
    assert_eq!(asked.content, None);
    assert!(sources.read(&source, true).await.content.is_some());
    assert_eq!(
        sources.check(&attachment(&source, false)).await,
        SourceCheck::Unconfirmed
    );
    assert_eq!(
        sources.check(&attachment(&source, true)).await,
        SourceCheck::Ok
    );
    assert!(lab.blocked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_missing_network_frees_an_accepted_copy() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    sources.read(&source, false).await;
    // A origem recusou o token e a renovação falhou: a rede existe.
    lock(&lab.google).valid.clear();
    lock(&lab.google).renewal = Some((503, "backend"));
    assert_eq!(
        sources.check(&attachment(&source, true)).await,
        SourceCheck::Unconfirmed
    );
    // A conexão cai no meio.
    lock(&lab.google).cut = true;
    assert_eq!(
        sources.check(&attachment(&source, true)).await,
        SourceCheck::Unconfirmed
    );
    assert!(lab.blocked().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn disconnect_revokes_erases_and_reconnect_keeps_the_link() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    sources.read(&source, false).await;
    let account = sources.drive_accounts().unwrap().remove(0);
    assert_eq!(
        sources.disconnect_drive(&account).await,
        DisconnectOutcome::Done
    );
    let revoked = lock(&lab.server.requests).last().cloned().unwrap();
    assert_eq!(
        (
            revoked.method.as_str(),
            revoked.path.as_str(),
            revoked.query.as_str()
        ),
        ("POST", "/revoke", "")
    );
    assert_eq!(revoked.body, "token=SEGREDO-renovacao");
    assert!(lock(&lab.vault.values).is_empty());
    assert_eq!(lab.copies(), 0);
    assert_eq!(
        sources.check(&attachment(&source, false)).await,
        SourceCheck::Blocked
    );

    let opened = Arc::default();
    let again = sources
        .connect_drive(Some(source.account.clone()), page(), consent("", &opened))
        .await
        .unwrap();
    assert!(again.choices.is_empty());
    assert_eq!(
        field(&lock(&opened)[0], "file_ids").as_deref(),
        Some("docA")
    );
    assert_eq!(sources.health(&source.id), None);
    assert!(sources.read(&source, false).await.content.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vault_that_refuses_is_reported_and_nothing_else_is_read() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    sources.read(&source, false).await;
    let account = sources.drive_accounts().unwrap().remove(0);
    lab.vault
        .broken
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        sources.disconnect_drive(&account).await,
        DisconnectOutcome::NotSaved
    );
    lab.vault
        .broken
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        sources.read(&source, true).await.state,
        SourceState::Revoked
    );
    assert_eq!(lab.copies(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_access_blocks_the_same_document_in_every_project() {
    let lab = Lab::new();
    let sources = lab.open();
    let atlas = link(&lab, &sources, "atlas").await;
    let boreal = link(&lab, &sources, "boreal").await;
    assert_ne!(atlas.id, boreal.id);
    sources.read(&atlas, false).await;
    sources.read(&boreal, false).await;
    lock(&lab.google).docs.clear();
    assert_eq!(
        sources.read(&atlas, false).await.state,
        SourceState::Removed
    );
    assert_eq!(lab.blocked(), BTreeSet::from([atlas.id, boreal.id]));
    assert_eq!(lab.copies(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_consent_ignores_the_late_answer() {
    let lab = Lab::new();
    let sources = lab.open();
    let (shown, wait) = channel();
    let running = {
        let sources = sources.clone();
        tokio::spawn(async move {
            sources
                .connect_drive(None, page(), move |url| shown.send(url.to_string()).is_ok())
                .await
        })
    };
    let url = blocking(move || wait.recv_timeout(Duration::from_secs(10)).unwrap()).await;
    sources.cancel_drive();
    assert_eq!(running.await.unwrap(), Err(DriveFailure::Cancelled));
    let (redirect, state) = (
        field(&url, "redirect_uri").unwrap(),
        field(&url, "state").unwrap(),
    );
    let late = blocking(move || visit(&redirect, &format!("/?state={state}&code=x"))).await;
    assert_eq!(late, None);
    assert!(sources.drive_accounts().unwrap().is_empty());
    assert_eq!(lab.server.count(), 0, "nenhuma troca de código");
}

#[tokio::test(flavor = "multi_thread")]
async fn consent_expires_and_a_wrong_state_is_not_an_answer() {
    let mut lab = Lab::new();
    lab.consent_timeout = Duration::from_millis(1500);
    let sources = lab.open();
    let result = sources
        .connect_drive(None, page(), |url| {
            let redirect = field(url, "redirect_uri").unwrap();
            std::thread::spawn(move || visit(&redirect, "/?state=errado&code=x"));
            true
        })
        .await;
    assert_eq!(result, Err(DriveFailure::TimedOut));
    assert_eq!(lab.server.count(), 0);
    let refused = sources.connect_drive(None, page(), |_| false).await;
    assert_eq!(refused, Err(DriveFailure::BrowserFailed));
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnect_with_another_account_is_refused() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    lock(&lab.google).user = "conta-2".into();
    let opened = Arc::default();
    let result = sources
        .connect_drive(Some(source.account), page(), consent("docA", &opened))
        .await;
    assert_eq!(result, Err(DriveFailure::WrongAccount));
    assert_eq!(
        field(&lock(&opened)[0], "login_hint").as_deref(),
        Some("teste@example.com")
    );
    let accounts = sources.drive_accounts().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].id, "conta-1");
}

#[tokio::test(flavor = "multi_thread")]
async fn unlink_drops_drafts_and_blocks_a_later_send() {
    let lab = Lab::new();
    let sources = lab.open();
    let source = link(&lab, &sources, "atlas").await;
    sources.read(&source, false).await;
    assert!(sources.unlink(&source).await);
    assert_eq!(lab.blocked(), BTreeSet::from([source.id.clone()]));
    assert_eq!(lab.copies(), 0);
    assert_eq!(
        sources.check(&attachment(&source, true)).await,
        SourceCheck::Blocked
    );
    assert_eq!(
        sources.check(&["fonte:torto".into()]).await,
        SourceCheck::Blocked
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn unreadable_types_are_shown_but_cannot_be_linked() {
    let lab = Lab::new();
    lock(&lab.google).docs.insert(
        "foto".into(),
        Doc {
            mime: "image/png".into(),
            ..doc(1, "")
        },
    );
    let sources = lab.open();
    let mut connection = connect(&lab, &sources, "foto,sumiu").await;
    let states: Vec<SourceState> = connection
        .choices
        .iter()
        .map(|choice| choice.state)
        .collect();
    assert_eq!(states, [SourceState::Unsupported, SourceState::Removed]);
    connection.toggle("foto");
    assert!(connection.choices.iter().all(|choice| !choice.selected));
    assert_eq!(
        sources.link_drive("atlas", &connection).await,
        Ok(Vec::new())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_registration_denial_and_empty_choice_are_typed() {
    let mut lab = Lab::new();
    let sources = lab.open();
    let denied = sources
        .connect_drive(None, page(), |url| {
            let (redirect, state) = (
                field(url, "redirect_uri").unwrap(),
                field(url, "state").unwrap(),
            );
            std::thread::spawn(move || {
                visit(&redirect, &format!("/?state={state}&error=access_denied"))
            });
            true
        })
        .await;
    assert_eq!(denied, Err(DriveFailure::Cancelled));
    let nothing = sources
        .connect_drive(None, page(), consent("", &Arc::default()))
        .await;
    assert_eq!(nothing, Err(DriveFailure::NothingPicked));
    lock(&lab.google).scope = "openid";
    let narrow = sources
        .connect_drive(None, page(), consent("docA", &Arc::default()))
        .await;
    assert_eq!(narrow, Err(DriveFailure::Unavailable));

    lab.config = RemoteConfig::default();
    let sources = lab.open();
    assert!(!sources.is_drive_configured() && !sources.is_github_login_configured());
    let missing = sources
        .connect_drive(None, page(), |_| panic!("não pode abrir o navegador"))
        .await;
    assert_eq!(missing, Err(DriveFailure::NotConfigured));
    assert_eq!(
        sources.sign_in_github(|_| {}).await,
        Err(GitHubFailure::NotConfigured)
    );

    // Configurar em tempo de execução habilita o fluxo de dispositivo; limpar desabilita de novo.
    sources.set_github_client_id(Some("  Iv1.runtime  "));
    assert!(sources.is_github_login_configured());
    sources.set_github_client_id(Some("   "));
    assert!(!sources.is_github_login_configured());
    sources.set_github_client_id(Some("Iv1.runtime"));
    assert!(sources.is_github_login_configured());
    sources.set_github_client_id(None);
    assert!(!sources.is_github_login_configured());
    assert_eq!(
        sources.sign_in_github(|_| {}).await,
        Err(GitHubFailure::NotConfigured)
    );
}
