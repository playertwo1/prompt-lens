use super::*;
use crate::context::secrets::{redact_secrets, redact_secrets_detailed};
use crate::swarm::agent::{SwarmAgent, SwarmCall, SwarmCallError};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

/// Agente controlável para emitir pedaços sob demanda e finalizar com um texto completo.
struct StreamAgent {
    chunks: Mutex<Option<mpsc::UnboundedReceiver<String>>>,
    final_text: Mutex<Option<String>>,
}

impl StreamAgent {
    fn new(rx: mpsc::UnboundedReceiver<String>, final_text: String) -> Arc<Self> {
        Arc::new(Self {
            chunks: Mutex::new(Some(rx)),
            final_text: Mutex::new(Some(final_text)),
        })
    }
}

impl SwarmAgent for StreamAgent {
    fn call<'a>(
        &'a self,
        _call: &'a SwarmCall,
        cancel: &'a CancellationToken,
        partial: &'a (dyn Fn(&str) + Send + Sync),
    ) -> BoxFuture<'a, Result<String, SwarmCallError>> {
        Box::pin(async move {
            let mut rx = self.chunks.lock().unwrap().take().unwrap();
            while let Some(piece) = tokio::select! {
                () = cancel.cancelled() => return Err(SwarmCallError::OutcomeUnknown),
                piece = rx.recv() => piece,
            } {
                partial(&piece);
            }
            Ok(self.final_text.lock().unwrap().take().unwrap_or_default())
        })
    }
}

fn services_with_clock_and_redact(
    agent: Arc<dyn SwarmAgent>,
    clock: Arc<AtomicI64>,
    redact: crate::swarm::engine::Redact,
) -> SwarmServices {
    let seq = AtomicUsize::new(1);
    let access: Arc<FakeAccess> = Arc::default();
    SwarmServices {
        agent,
        access,
        redact,
        ids: Arc::new(move || format!("id-{}", seq.fetch_add(1, Ordering::SeqCst))),
        clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        runtime: Handle::current(),
        bell: watch::Sender::new(0),
        project: Arc::default(),
    }
}

#[tokio::test]
async fn secret_split_across_80_byte_boundary_is_masked_during_streaming_and_on_completion() {
    let (tx, rx) = mpsc::unbounded_channel();
    let secret1 = "sk-live1234567890abcdef1234567890";
    let secret2 = "sk-second9876543210fedcba98765432";
    let prefix = "a".repeat(70);
    let chunk1 = format!("{prefix} {first}", first = &secret1[..12]);
    let chunk2 = format!(
        "{rest} meio {s2} {pad}\n",
        rest = &secret1[12..],
        s2 = secret2,
        pad = "z".repeat(40)
    );
    let full = format!("{chunk1}{chunk2}");

    let agent = StreamAgent::new(rx, full.clone());
    let clock = Arc::new(AtomicI64::new(1_000));
    let redact: crate::swarm::engine::Redact = Arc::new(|t| Some(redact_secrets_detailed(t).text));
    let services = services_with_clock_and_redact(agent, Arc::clone(&clock), redact);
    let engine = SwarmEngine::start(
        services,
        memory(),
        plan(
            SwarmMode::Parallel,
            (1, 1, 1),
            vec![task("A", SwarmRole::Worker, &[])],
        ),
    )
    .unwrap();

    tx.send(chunk1).unwrap();
    let mut view = engine.subscribe();
    soon(async {
        loop {
            if !view.borrow().partial_text("A").is_empty() {
                break;
            }
            view.changed().await.unwrap();
        }
    })
    .await;

    // Avança o relógio além do intervalo de 100 ms e envia o restante do segredo.
    clock.fetch_add(150, Ordering::SeqCst);
    tx.send(chunk2).unwrap();
    soon(async {
        loop {
            let text = view.borrow().partial_text("A").to_string();
            if text.contains("meio") {
                assert!(!text.contains(secret1), "primeiro segredo vazou no parcial");
                assert!(!text.contains(secret2), "segundo segredo vazou no parcial");
                assert!(text.contains("[REDACTED_API_KEY_1]"));
                break;
            }
            view.changed().await.unwrap();
        }
    })
    .await;

    drop(tx);
    let run = done(&engine).await;
    assert_eq!(run.artifacts.len(), 1);
    let expected = redact_secrets_detailed(&full).text;
    assert_eq!(run.artifacts[0].content, expected);
    assert!(run.artifacts[0].content.contains("[REDACTED_API_KEY_1]"));
    assert!(run.artifacts[0].content.contains("[REDACTED_API_KEY_2]"));
}

#[tokio::test]
async fn multiline_pem_private_key_is_held_and_masked_across_chunks_and_on_completion() {
    let (tx, rx) = mpsc::unbounded_channel();
    let intro = format!("{}\n", "linha segura ".repeat(80));
    let pem_header = "-----BEGIN RSA PRIVATE KEY-----\n";
    let pem_body_1 =
        "MIIEowIBAAKCAQEA0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ\n";
    let pem_body_2 =
        "SECONDLINEOFSECRETKEYDATA0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ\n";
    let pem_footer = "-----END RSA PRIVATE KEY-----\nfinalizacao segura.\n";
    let full = format!("{intro}{pem_header}{pem_body_1}{pem_body_2}{pem_footer}");

    let agent = StreamAgent::new(rx, full.clone());
    let clock = Arc::new(AtomicI64::new(1_000));
    let redact: crate::swarm::engine::Redact = Arc::new(|t| Some(redact_secrets_detailed(t).text));
    let services = services_with_clock_and_redact(agent, Arc::clone(&clock), redact);
    let engine = SwarmEngine::start(
        services,
        memory(),
        plan(
            SwarmMode::Parallel,
            (1, 1, 1),
            vec![task("A", SwarmRole::Worker, &[])],
        ),
    )
    .unwrap();

    let mut view = engine.subscribe();
    let pieces = [
        intro.as_str(),
        pem_header,
        pem_body_1,
        pem_body_2,
        pem_footer,
    ];
    for (idx, piece) in pieces.iter().enumerate() {
        if idx > 0 {
            clock.fetch_add(150, Ordering::SeqCst);
        }
        let prev_rev = view.borrow().revision;
        tx.send((*piece).to_string()).unwrap();
        if piece.len() >= 80 || idx == 0 {
            soon(async {
                loop {
                    let snap = view.borrow().clone();
                    if snap.revision > prev_rev {
                        let preview = snap.partial_text("A");
                        assert!(
                            !preview.contains("MIIEowIBAAKCAQEA"),
                            "primeira linha PEM vazou: {preview}"
                        );
                        assert!(
                            !preview.contains("SECONDLINEOFSECRETKEYDATA"),
                            "segunda linha PEM vazou: {preview}"
                        );
                        break;
                    }
                    view.changed().await.unwrap();
                }
            })
            .await;
        }
    }

    drop(tx);
    let run = done(&engine).await;
    assert_eq!(
        run.artifacts[0].content,
        redact_secrets_detailed(&full).text
    );
    assert!(!run.artifacts[0].content.contains("MIIEowIBAAKCAQEA"));
    assert!(
        !run.artifacts[0]
            .content
            .contains("SECONDLINEOFSECRETKEYDATA")
    );
    assert!(
        run.artifacts[0]
            .content
            .contains("[REDACTED_PRIVATE_KEY_1]")
    );
}

#[tokio::test]
async fn streaming_16kb_response_scans_linearly_not_quadratically() {
    async fn measure_scanned_bytes(payload_len: usize) -> usize {
        let (tx, rx) = mpsc::unbounded_channel();
        let line = "texto normal sem segredos para medir crescimento linear do streaming.\n";
        let mut full = String::with_capacity(payload_len + line.len());
        while full.len() < payload_len {
            full.push_str(line);
        }
        full.truncate(payload_len);

        let scanned = Arc::new(AtomicUsize::new(0));
        let scanned_clone = Arc::clone(&scanned);
        let redact: crate::swarm::engine::Redact = Arc::new(move |t| {
            scanned_clone.fetch_add(t.len(), Ordering::SeqCst);
            Some(redact_secrets(t))
        });

        let agent = StreamAgent::new(rx, full.clone());
        let clock = Arc::new(AtomicI64::new(1_000));
        let services = services_with_clock_and_redact(agent, Arc::clone(&clock), redact);
        let engine = SwarmEngine::start(
            services,
            memory(),
            plan(
                SwarmMode::Parallel,
                (1, 1, 1),
                vec![task("A", SwarmRole::Worker, &[])],
            ),
        )
        .unwrap();

        let mut view = engine.subscribe();
        // Envia em blocos de 80 bytes avançando o relógio 100 ms por bloco para forçar atualização a cada passo.
        for (idx, chunk) in full.as_bytes().chunks(80).enumerate() {
            clock.fetch_add(100, Ordering::SeqCst);
            let prev_rev = view.borrow().revision;
            tx.send(std::str::from_utf8(chunk).unwrap().to_string())
                .unwrap();
            if idx == 0 || chunk.len() >= 80 {
                soon(async {
                    loop {
                        if view.borrow().revision > prev_rev {
                            break;
                        }
                        view.changed().await.unwrap();
                    }
                })
                .await;
            }
        }
        drop(tx);
        done(&engine).await;
        scanned.load(Ordering::SeqCst)
    }

    let scanned_16k = measure_scanned_bytes(16 * 1024).await;
    let scanned_32k = measure_scanned_bytes(32 * 1024).await;

    // O(L^2) para 16 KB em passos de 80 B varreria ~1.67 MB (> 100x).
    // Com janela limitada, 16 KB deve ficar bem abaixo de 20x o tamanho da resposta.
    assert!(
        scanned_16k < 20 * 16 * 1024,
        "redação em streaming de 16 KB varreu {scanned_16k} bytes (esperado O(L))"
    );
    // Dobrar o tamanho da resposta deve aproximadamente dobrar o trabalho (< 2.5x), não quadruplicar (~4x).
    let ratio = scanned_32k as f64 / scanned_16k as f64;
    assert!(
        ratio < 2.5,
        "razão 32KB/16KB foi {ratio:.2} ({scanned_32k} / {scanned_16k}), indicando crescimento superlinear"
    );
}

#[tokio::test]
async fn partial_updates_are_rate_limited_by_elapsed_time_and_skip_swarm_run_clones() {
    let (tx, rx) = mpsc::unbounded_channel();
    let chunk = "x".repeat(100);
    let full = chunk.repeat(6);

    let agent = StreamAgent::new(rx, full);
    let clock = Arc::new(AtomicI64::new(10_000));
    let redact: crate::swarm::engine::Redact = Arc::new(|t| Some(t.to_string()));
    let services = services_with_clock_and_redact(agent, Arc::clone(&clock), redact);
    let engine = SwarmEngine::start(
        services,
        memory(),
        plan(
            SwarmMode::Parallel,
            (1, 1, 1),
            vec![task("A", SwarmRole::Worker, &[])],
        ),
    )
    .unwrap();

    let mut view = engine.subscribe();
    // Primeiro pedaço aparece imediatamente.
    tx.send(chunk.clone()).unwrap();
    soon(async {
        loop {
            if view.borrow().partial_text("A").len() == 100 {
                break;
            }
            view.changed().await.unwrap();
        }
    })
    .await;

    let snap_first = view.borrow().clone();

    // Rajada de 4 pedaços de 100 bytes dentro da mesma janela de 100 ms não deve disparar novas revisões.
    for _ in 0..4 {
        clock.fetch_add(10, Ordering::SeqCst);
        tx.send(chunk.clone()).unwrap();
    }
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(
        view.borrow().revision,
        snap_first.revision,
        "rajada dentro de 100 ms não deveria inundar o assinante"
    );

    // Após >= 100 ms, o próximo pedaço publica uma atualização parcial sem clonar `SwarmRun`.
    clock.fetch_add(100, Ordering::SeqCst);
    tx.send(chunk.clone()).unwrap();
    soon(async {
        loop {
            if view.borrow().revision > snap_first.revision {
                break;
            }
            view.changed().await.unwrap();
        }
    })
    .await;

    let snap_second = view.borrow().clone();
    assert!(snap_second.revision > snap_first.revision);
    assert_eq!(snap_second.partial_text("A").len(), 600);
    assert!(
        Arc::ptr_eq(&snap_first.run, &snap_second.run),
        "show_partial não pode clonar SwarmRun (SwarmPlan, artifacts, reviews, objections)"
    );

    drop(tx);
    done(&engine).await;
}

#[tokio::test]
async fn pausing_during_streaming_persists_only_settled_words_to_disk() {
    let (tx, rx) = mpsc::unbounded_channel();
    let agent = StreamAgent::new(rx, String::new());
    let clock = Arc::new(AtomicI64::new(1_000));
    let redact: crate::swarm::engine::Redact = Arc::new(|t| Some(t.to_string()));
    let services = services_with_clock_and_redact(agent, Arc::clone(&clock), redact);

    let saved = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    let saved_clone = Arc::clone(&saved);
    let persist: Persist = Arc::new(move |run| {
        saved_clone
            .lock()
            .unwrap()
            .push(serde_json::to_value(run).unwrap());
        true
    });

    let engine = SwarmEngine::start(
        services,
        persist,
        plan(
            SwarmMode::Parallel,
            (1, 1, 1),
            vec![task("A", SwarmRole::Worker, &[])],
        ),
    )
    .unwrap();

    let mut view = engine.subscribe();
    tx.send("palavra segura e sk-incompleto".to_string())
        .unwrap();
    soon(async {
        loop {
            if view.borrow().partial_text("A") == "palavra segura e sk-incompleto" {
                break;
            }
            view.changed().await.unwrap();
        }
    })
    .await;

    assert!(engine.pause());
    assert!(engine.flush().await);

    let last = saved.lock().unwrap().last().unwrap().clone();
    let persisted_partial = last["tasks"][0]["partialText"].as_str().unwrap();
    assert_eq!(persisted_partial, "palavra segura e ");
    assert!(!persisted_partial.contains("sk-incompleto"));
}
