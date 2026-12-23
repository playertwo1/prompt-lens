//! `DriveClientTest`, `SourceReaderTest` e o retorno loopback.

use super::super::blocking;
use super::super::cache::{CachedEntry, CipherError, SourceCache, SourceCipher};
use super::super::drive::DriveClient;
use super::super::http::{TokenError, TokenSource, build_client};
use super::super::loopback::{Answer, Loopback};
use super::super::reader::{AccessGate, RemoteReader, SourceReader};
use super::super::store::SourceStore;
use super::*;
use std::sync::atomic::{AtomicI64, Ordering};

/// Token por chamada: recebe se o anterior foi recusado.
struct Tokens(Box<dyn Fn(bool) -> Option<&'static str> + Send + Sync>);

impl TokenSource for Tokens {
    fn token<'a>(
        &'a self,
        rejected: Option<&'a SecretText>,
    ) -> BoxFuture<'a, Result<Option<SecretText>, TokenError>> {
        let token = (self.0)(rejected.is_some()).map(SecretText::new);
        Box::pin(std::future::ready(Ok(token)))
    }
}

fn drive(
    base: &str,
    token: impl Fn(bool) -> Option<&'static str> + Send + Sync + 'static,
) -> DriveClient {
    DriveClient::new(
        build_client().unwrap(),
        Arc::new(Tokens(Box::new(token))),
        &format!("{base}/drive/v3"),
    )
}

fn meta(revision: &str, extra: &str) -> Response {
    Response::ok(format!(
        r#"{{"id":"doc_1","name":"Especificação","mimeType":"{DOC}","headRevisionId":"{revision}","size":"4096"{extra}}}"#
    ))
}

#[tokio::test]
async fn metadata_and_exports_use_the_official_parameters() {
    let server = Server::scripted(vec![
        meta("rev-9", ""),
        Response::ok("Conteúdo do Doc"),
        Response::ok("col1,col2\n1,2"),
        Response::ok("Slide 1"),
        Response::ok(""),
    ]);
    let client = drive(&server.base(), |_| Some("tok-1"));
    let item = client.metadata("file_123").await.unwrap();
    assert_eq!((item.revision.as_str(), item.size), ("rev-9", Some(4096)));
    assert!(item.can_download && !item.trashed);
    let first = server.request(0);
    assert_eq!(first.header("authorization"), "Bearer tok-1");
    assert!(!first.header("user-agent").is_empty());
    assert!(
        first.query.contains("supportsAllDrives=true") && first.query.contains("headRevisionId")
    );

    let doc = client.text("idDoc1", DOC).await.unwrap();
    assert_eq!(doc.text, "Conteúdo do Doc");
    assert!(!doc.first_sheet_only);
    assert_eq!(server.request(1).path, "/drive/v3/files/idDoc1/export");
    assert_eq!(
        server.request(1).query,
        "mimeType=text%2Fplain&supportsAllDrives=true"
    );
    let sheet = client
        .text("idSheet1", "application/vnd.google-apps.spreadsheet")
        .await
        .unwrap();
    assert!(sheet.first_sheet_only);
    assert!(server.request(2).query.contains("mimeType=text%2Fcsv"));
    let slides = client
        .text("idSlide1", "application/vnd.google-apps.presentation")
        .await
        .unwrap();
    assert_eq!(slides.text, "Slide 1");
    // Vazio com sucesso nunca é erro.
    let empty = client.text("idMd1", "text/markdown").await.unwrap();
    assert_eq!((empty.text.as_str(), empty.truncated), ("", false));
    assert_eq!(server.request(4).query, "alt=media&supportsAllDrives=true");
}

#[tokio::test]
async fn unsupported_types_and_bad_ids_never_reach_the_network() {
    let server = Server::scripted(Vec::new());
    let client = drive(&server.base(), |_| Some("tok-1"));
    assert_eq!(
        client.text("id", "application/pdf").await.unwrap_err(),
        SourceState::Unsupported
    );
    assert!(client.metadata("../etc/passwd").await.is_err());
    assert!(client.text("bad/id?x=1", "text/plain").await.is_err());
    assert_eq!(server.count(), 0);
}

#[tokio::test]
async fn truncation_never_splits_a_character() {
    let server = Server::scripted(
        ["olá mundo", "a€b", "abc", "abcd"]
            .map(Response::ok)
            .to_vec(),
    );
    let client = drive(&server.base(), |_| Some("tok")).with_max_bytes(3);
    for (expected, truncated) in [("ol", true), ("a", true), ("abc", false), ("abc", true)] {
        let text = client.text("f", "text/plain").await.unwrap();
        assert_eq!((text.text.as_str(), text.truncated), (expected, truncated));
    }
}

#[tokio::test]
async fn one_401_renews_once_and_the_second_asks_the_person() {
    let server = Server::scripted(vec![
        Response::status(401, ""),
        Response::ok("ok"),
        Response::status(401, ""),
        Response::status(401, ""),
    ]);
    let client = drive(&server.base(), |rejected| {
        Some(if rejected { "tok-novo" } else { "tok-antigo" })
    });
    assert_eq!(client.text("f", "text/plain").await.unwrap().text, "ok");
    assert_eq!(server.request(0).bearer(), "tok-antigo");
    assert_eq!(server.request(1).bearer(), "tok-novo");
    assert_eq!(
        client.text("f", "text/plain").await.unwrap_err(),
        SourceState::ReauthRequired
    );
    assert_eq!(server.count(), 4);
}

#[tokio::test]
async fn refusals_are_told_apart_without_retrying() {
    let reason = |reason: &str| {
        Response::status(
            403,
            format!(r#"{{"error":{{"errors":[{{"reason":"{reason}"}}]}}}}"#),
        )
    };
    let server = Server::scripted(vec![
        reason("userRateLimitExceeded"),
        reason("insufficientFilePermissions"),
        reason("exportSizeLimitExceeded"),
        Response::status(404, ""),
        Response::status(429, "").header("Retry-After", "45"),
    ]);
    let client = drive(&server.base(), |_| Some("tok"));
    for expected in [
        SourceState::RateLimited {
            retry_after_secs: None,
        },
        SourceState::NoAccess,
        SourceState::TooLarge,
        SourceState::Removed,
        SourceState::RateLimited {
            retry_after_secs: Some(45),
        },
    ] {
        assert_eq!(client.text("f", DOC).await.unwrap_err(), expected);
    }
    assert_eq!(server.count(), 5);
}

#[tokio::test]
async fn redirects_never_carry_the_token_to_another_origin() {
    let other = Server::scripted(vec![Response::ok("roubado")]);
    let server = Server::scripted(vec![
        Response::status(302, "").header("Location", &format!("{}/steal", other.base())),
        Response::status(302, "").header("Location", "/mesmo"),
        Response::ok("aqui"),
    ]);
    let client = drive(&server.base(), |_| Some("tok-secreto"));
    let blocked = client.text("f", "text/plain").await.unwrap_err();
    assert!(!format!("{blocked:?}").contains("tok-secreto"));
    assert_eq!(other.count(), 0);
    assert_eq!(client.text("f", "text/plain").await.unwrap().text, "aqui");
}

#[tokio::test]
async fn only_a_missing_network_is_offline() {
    let server = Server::scripted(vec![
        Response::hang_up(),
        Response::ok("x".repeat(50_000)).cut(),
    ]);
    let client = drive(&server.base(), |_| Some("tok"));
    let broken = SourceState::failed(SourceState::NETWORK);
    assert_eq!(client.metadata("f").await.unwrap_err(), broken);
    assert_eq!(client.text("f", "text/plain").await.unwrap_err(), broken);
    server.stop();
    assert_eq!(
        client.metadata("f").await.unwrap_err(),
        SourceState::OFFLINE
    );
    let nowhere = drive("http://nao-existe.invalid", |_| Some("tok"));
    assert_eq!(
        nowhere.metadata("f").await.unwrap_err(),
        SourceState::OFFLINE
    );
}

/// Leitor sobre um cliente do Drive, com um vínculo já gravado.
struct Desk {
    dir: tempfile::TempDir,
    reader: SourceReader,
    source: SourceRef,
    clock: Arc<AtomicI64>,
}

fn desk(client: DriveClient, cipher: Arc<dyn SourceCipher>) -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let source = SourceRef {
        id: "f1".into(),
        project_key: "atlas".into(),
        kind: SourceKind::Drive,
        account: AccountRef::new("google-drive", "conta-a"),
        item_id: "doc_1".into(),
        name: "Especificação".into(),
        path: None,
        revision: "rev-1".into(),
        mime_type: DOC.into(),
        linked_at: 1000,
        read_at: None,
        container: None,
        branch: None,
    };
    let store = SourceStore::open(dir.path().join("sources.json"));
    store.link(std::slice::from_ref(&source)).unwrap();
    let clock = Arc::new(AtomicI64::new(10_000));
    let now = clock.clone();
    let reader = SourceReader {
        remote: Arc::new(move |_| Some(RemoteReader::Drive(client.clone()))),
        cache: Arc::new(SourceCache::new(dir.path().join("cache"), cipher)),
        store: Arc::new(store),
        gate: Arc::<AccessGate>::default(),
        now_ms: Arc::new(move || now.load(Ordering::SeqCst)),
    };
    Desk {
        dir,
        reader,
        source,
        clock,
    }
}

fn copy(content: &str) -> CachedEntry {
    CachedEntry {
        revision: "rev-1".into(),
        content: content.into(),
        cached_at: 5_555,
        truncated: false,
        first_sheet_only: false,
    }
}

#[tokio::test]
async fn copy_is_reused_only_while_the_revision_matches() {
    let server = Server::scripted(vec![
        meta("rev-1", ""),
        Response::ok("Versão 1"),
        meta("rev-1", ""),
        meta("rev-2", ""),
        Response::ok("Versão 2"),
    ]);
    let desk = desk(drive(&server.base(), |_| Some("tok")), Arc::new(XorCipher));
    let first = desk.reader.read(&desk.source, false).await;
    assert_eq!(first.content.as_deref(), Some("Versão 1"));
    assert!(!first.from_cache && !first.revision_changed);
    desk.clock.store(20_000, Ordering::SeqCst);
    let second = desk.reader.read(&first.source, false).await;
    assert_eq!(second.content.as_deref(), Some("Versão 1"));
    assert!(second.from_cache && server.count() == 3);
    assert_eq!(second.source.read_at, Some(20_000));
    let third = desk.reader.read(&second.source, false).await;
    assert_eq!(third.content.as_deref(), Some("Versão 2"));
    assert!(third.revision_changed && !third.from_cache);
    assert_eq!(desk.reader.store.list_for("atlas")[0].revision, "rev-2");
}

#[tokio::test]
async fn offline_tells_the_copy_age_and_waits_for_the_choice() {
    let server = Server::scripted(Vec::new());
    let desk = desk(drive(&server.base(), |_| Some("tok")), Arc::new(XorCipher));
    desk.reader.cache.put(&desk.source, &copy("Cópia")).unwrap();
    server.stop();
    let state = SourceState::Offline {
        copy_from: Some(5_555),
    };
    let asked = desk.reader.read(&desk.source, false).await;
    assert_eq!(
        (asked.state, asked.content, asked.stale),
        (state, None, false)
    );
    let chosen = desk.reader.read(&desk.source, true).await;
    assert_eq!(chosen.state, state);
    assert_eq!(chosen.content.as_deref(), Some("Cópia"));
    assert!(chosen.stale && chosen.from_cache);
    // Outra revisão não aparece no lugar desta.
    let newer = SourceRef {
        revision: "rev-2".into(),
        ..desk.source.clone()
    };
    let missing = desk.reader.read(&newer, true).await;
    assert_eq!(
        (missing.state, missing.content),
        (SourceState::OFFLINE, None)
    );
}

#[tokio::test]
async fn revoked_source_delivers_nothing_and_asks_nothing() {
    let server = Server::scripted(Vec::new());
    let desk = desk(drive(&server.base(), |_| Some("tok")), Arc::new(XorCipher));
    desk.reader.cache.put(&desk.source, &copy("x")).unwrap();
    desk.reader.cache.mark_revoked(&desk.source);
    let result = desk.reader.read(&desk.source, true).await;
    assert_eq!((result.state, result.content), (SourceState::Revoked, None));
    assert_eq!(server.count(), 0);
}

#[tokio::test]
async fn answer_from_a_previous_epoch_is_discarded() {
    let gate: Arc<Mutex<Option<Arc<AccessGate>>>> = Arc::default();
    let during = gate.clone();
    let server = Server::start(move |_| {
        // A conta sai enquanto a origem responde.
        if let Some(gate) = lock(&during).as_ref() {
            gate.advance(&AccountRef::new("google-drive", "conta-a"));
        }
        meta("rev-1", "")
    });
    let desk = desk(drive(&server.base(), |_| Some("tok")), Arc::new(XorCipher));
    *lock(&gate) = Some(desk.reader.gate.clone());
    let result = desk.reader.read(&desk.source, false).await;
    assert!(result.discarded && result.content.is_none());
    assert_eq!(server.count(), 1);
    assert_eq!(desk.reader.cache.get(&desk.source), None);
}

#[tokio::test]
async fn trashed_and_blocked_downloads_have_their_own_state() {
    let server = Server::scripted(vec![
        meta("rev-1", r#","trashed":true"#),
        meta("rev-1", r#","capabilities":{"canDownload":false}"#),
    ]);
    let desk = desk(drive(&server.base(), |_| Some("tok")), Arc::new(XorCipher));
    for expected in [SourceState::Removed, SourceState::NoAccess] {
        let result = desk.reader.read(&desk.source, false).await;
        assert_eq!((result.state, result.content), (expected, None));
    }
}

#[tokio::test]
async fn a_full_disk_does_not_lose_a_successful_read() {
    struct Broken;
    impl SourceCipher for Broken {
        fn seal(&self, _: &[u8]) -> Result<Vec<u8>, CipherError> {
            Err(CipherError)
        }
        fn open(&self, _: &[u8]) -> Result<Vec<u8>, CipherError> {
            Err(CipherError)
        }
    }
    let server = Server::scripted(vec![meta("rev-1", ""), Response::ok("texto")]);
    let desk = desk(drive(&server.base(), |_| Some("tok")), Arc::new(Broken));
    let result = desk.reader.read(&desk.source, false).await;
    assert_eq!(result.content.as_deref(), Some("texto"));
    assert!(files(&desk.dir.path().join("cache")).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn loopback_takes_one_answer_with_the_right_state() {
    let loopback = Loopback::bind().await.unwrap();
    let redirect = loopback.redirect_uri();
    assert!(redirect.starts_with("http://127.0.0.1:"));
    let waiting = tokio::spawn(async move { loopback.answer("certo", &page()).await });
    let answers = blocking(move || {
        // Conexão ociosa, como a que o navegador abre por antecipação.
        let _idle = TcpStream::connect(redirect.trim_start_matches("http://")).unwrap();
        [
            "/favicon.ico",
            "/?state=errado&code=intruso",
            "/?code=sem-state",
            "/?state=certo&state=errado&code=dobrado",
            "/?state=certo",
            "/?state=certo&code=c%2F1&picked_file_ids=a1,b-2,a1,../x",
            "/?state=certo&code=segunda",
        ]
        .map(|target| visit(&redirect, target))
    })
    .await;
    let status = |index: usize| {
        answers[index]
            .as_deref()
            .and_then(|answer| answer.split(' ').nth(1))
    };
    assert_eq!(status(0), Some("404"));
    assert!((1..5).all(|index| status(index) == Some("400")));
    assert_eq!(status(5), Some("200"));
    assert!(answers[5].as_deref().unwrap().ends_with("pode voltar"));
    assert_eq!(answers[6], None, "a porta fechou");
    let answer = waiting.await.unwrap();
    assert_eq!(
        answer,
        Answer::Code {
            code: SecretText::new("c/1"),
            picked: vec!["a1".into(), "b-2".into()],
        }
    );
    assert!(!format!("{answer:?}").contains("c/1"));
}
