use super::*;
use crate::agent_chat::{ChatError, NewConversation, TurnFailure, TurnState};
use crate::error::{ErrorCode, LlmError};
use crate::fallback::{CompletionOutput, CompletionRequest};
use crate::providers::ChatRole;
use crate::remote::testing::{CountingRandom, MemoryVault, XorCipher};
use crate::runtime::shared;
use crate::skills::catalog::GRILL_ME;
use crate::stream::{StreamEvent, StreamSender};
use std::path::Path;

/// Responde o que for combinado e guarda o que recebeu.
#[derive(Default)]
struct Model {
    replies: Mutex<Vec<Result<String, LlmError>>>,
    seen: Mutex<Vec<(String, CompletionRequest)>>,
    /// Segura a resposta até ser liberado.
    gate: Option<Arc<Notify>>,
}

impl Completer for Model {
    fn complete<'a>(
        &'a self,
        profile: &'a Profile,
        key: Option<&'a str>,
        req: &'a CompletionRequest,
        _limit: Duration,
        cancel: &'a CancellationToken,
        stream: Option<&'a StreamSender>,
    ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>> {
        Box::pin(async move {
            assert_eq!(key, Some("chave"));
            lock(&self.seen).push((profile.model.clone(), req.clone()));
            if let Some(gate) = &self.gate {
                if let Some(stream) = stream {
                    let _ = stream.send(StreamEvent::Delta("parte".into()));
                }
                tokio::select! {
                    () = gate.notified() => {}
                    () = cancel.cancelled() => {
                        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
                    }
                }
            }
            lock(&self.replies)
                .remove(0)
                .map(CompletionOutput::complete)
        })
    }
}

fn model(replies: &[&str]) -> Model {
    Model {
        replies: Mutex::new(replies.iter().map(|r| Ok((*r).to_string())).collect()),
        ..Model::default()
    }
}

fn config(save_history: bool) -> HubConfig {
    HubConfig {
        profiles: vec![Profile::from_preset("trabalho", "anthropic")],
        save_history,
        retention_days: 0,
        timeout: Duration::from_secs(30),
    }
}

fn open(dir: &Path, model: &Arc<Model>, config: HubConfig) -> Arc<AgentHub> {
    let completer: Arc<dyn Completer> = model.clone();
    AgentHub::open(
        HubDeps {
            dir: dir.to_path_buf(),
            completer,
            keys: Arc::new(|_| Some("chave".into())),
            remote: RemoteConfig::default(),
            vault: Arc::new(MemoryVault::default()),
            cipher: Arc::new(XorCipher),
            random: Arc::new(CountingRandom::default()),
        },
        config,
    )
}

fn new_chat(hub: &AgentHub) -> NewConversation {
    let profile = &hub.config().profiles[0];
    NewConversation {
        project_key: Some("atlas".into()),
        project_name: Some("Atlas".into()),
        account: account_of(profile),
        account_name: "Trabalho".into(),
        model_id: "claude-x".into(),
        model_name: "Claude X".into(),
    }
}

/// Espera a conversa parar.
fn settle(hub: &AgentHub, id: &str) -> TurnState {
    for _ in 0..500 {
        let state = hub.chat().get(id).unwrap().turns.last().unwrap().state;
        if !state.is_active() {
            return state;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("a resposta não terminou");
}

fn wait_for(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..500 {
        if ready() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("não aconteceu: {what}");
}

#[test]
fn a_conversation_survives_the_process_and_carries_its_context() {
    let dir = tempfile::tempdir().unwrap();
    let first = Arc::new(model(&["Guardar os filtros."]));
    let hub = open(dir.path(), &first, config(true));
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    hub.edit_draft(&id, |d| d.text = "Como preservar a busca?".into());
    shared()
        .block_on(hub.send(&id, "Como preservar a busca?"))
        .unwrap();
    assert_eq!(settle(&hub, &id), TurnState::Completed);
    assert!(hub.draft(&id) == ChatDraft::default());
    assert!(hub.save_now());
    assert_eq!(hub.history_health(), HistoryHealth::Ready);
    drop(hub);

    let second = Arc::new(model(&["Na URL."]));
    let hub = open(dir.path(), &second, config(true));
    assert_eq!(hub.chat().get(&id).unwrap().turns.len(), 2);
    shared().block_on(hub.send(&id, "Onde?")).unwrap();
    settle(&hub, &id);
    let seen = lock(&second.seen);
    assert_eq!(seen[0].0, "claude-x");
    assert_eq!(seen[0].1.user, "Onde?");
    assert_eq!(seen[0].1.history.len(), 2);
}

#[test]
fn nothing_reaches_the_disk_without_consent_nor_from_a_private_conversation() {
    let dir = tempfile::tempdir().unwrap();
    let hub = open(dir.path(), &Arc::new(model(&["a", "b"])), config(false));
    let open_id = hub.edit(|chat| chat.create(new_chat(&hub)));
    let private = hub.edit(|chat| chat.create_private(new_chat(&hub)));
    for id in [&open_id, &private] {
        shared().block_on(hub.send(id, "Oi")).unwrap();
        settle(&hub, id);
    }
    assert!(hub.save_now());
    let file = dir.path().join(crate::storage::agent_history::FILE_NAME);
    assert!(!file.exists());
    assert_eq!(hub.history_health(), HistoryHealth::Off);

    // Ao aceitar, o que já estava aberto é guardado; a privada nunca.
    hub.configure(config(true));
    assert!(hub.save_now());
    drop(hub);
    let hub = open(dir.path(), &Arc::new(model(&[])), config(false));
    let ids: Vec<String> = hub.chat().list().into_iter().map(|c| c.id).collect();
    assert_eq!(ids, std::slice::from_ref(&open_id));
    assert!(hub.delete_conversation(&open_id));
    drop(hub);
    let hub = open(dir.path(), &Arc::new(model(&[])), config(true));
    assert!(hub.chat().list().is_empty());
}

#[test]
fn cancelling_stops_the_network_and_keeps_the_received_part() {
    let dir = tempfile::tempdir().unwrap();
    let slow = Arc::new(Model {
        gate: Some(Arc::new(Notify::new())),
        ..model(&["tarde demais"])
    });
    let hub = open(dir.path(), &slow, config(true));
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    shared().block_on(hub.send(&id, "Oi")).unwrap();
    wait_for("o trecho", || {
        hub.chat().get(&id).unwrap().turns[1].text == "parte"
    });
    assert_eq!(
        shared().block_on(hub.send(&id, "De novo")),
        Err(SendError::Chat(ChatError::Busy))
    );
    hub.cancel(&id);
    assert_eq!(
        settle(&hub, &id),
        TurnState::Cancelled {
            by_disconnect: false
        }
    );
    wait_for("o fim da chamada", || lock(&hub.calls).is_empty());
    assert_eq!(hub.chat().get(&id).unwrap().turns[1].text, "parte");
}

#[test]
fn a_disabled_profile_ends_its_requests_and_refuses_new_ones() {
    let dir = tempfile::tempdir().unwrap();
    let slow = Arc::new(Model {
        gate: Some(Arc::new(Notify::new())),
        ..Model::default()
    });
    let hub = open(dir.path(), &slow, config(true));
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    shared().block_on(hub.send(&id, "Oi")).unwrap();
    let mut off = config(true);
    off.profiles[0].enabled = false;
    hub.configure(off);
    assert_eq!(
        settle(&hub, &id),
        TurnState::Cancelled {
            by_disconnect: true
        }
    );
    assert_eq!(
        shared().block_on(hub.send(&id, "Oi")),
        Err(SendError::AccountUnavailable)
    );
}

#[test]
fn failures_are_classified_and_only_the_person_repeats() {
    let dir = tempfile::tempdir().unwrap();
    let failing = Arc::new(Model {
        replies: Mutex::new(vec![
            Err(LlmError::new(ErrorCode::RateLimited, "error.http").with_status(429)),
            Err(LlmError::new(ErrorCode::Unavailable, "error.network")),
            Ok("Agora foi.".into()),
        ]),
        ..Model::default()
    });
    let hub = open(dir.path(), &failing, config(true));
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    shared().block_on(hub.send(&id, "Oi")).unwrap();
    assert_eq!(
        settle(&hub, &id),
        TurnState::Failed(TurnFailure::UsageLimit)
    );
    shared().block_on(hub.resend(&id)).unwrap();
    assert_eq!(settle(&hub, &id), TurnState::Uncertain);
    assert_eq!(lock(&failing.seen).len(), 2);
    shared().block_on(hub.resend(&id)).unwrap();
    assert_eq!(settle(&hub, &id), TurnState::Completed);
}

#[test]
fn a_skill_asks_records_and_resumes_after_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let question = r#"{"gaps":[],"next":{"id":"limpar","question":"Quando limpar?","recommendation":"R","options":[],"dependsOn":[]},"done":false}"#;
    let asked = Arc::new(model(&[question, question]));
    let hub = open(dir.path(), &asked, config(true));
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    shared()
        .block_on(hub.step_skill(&id, |state, catalog| {
            state.start(catalog, GRILL_ME, "Preservar filtros", "")
        }))
        .unwrap();
    settle(&hub, &id);
    wait_for("a pergunta", || {
        hub.skill(&id)
            .unwrap()
            .interview
            .is_some_and(|i| i.current_id.as_deref() == Some("limpar"))
    });
    assert!(!lock(&asked.seen)[0].1.system.is_empty());
    shared()
        .block_on(hub.step_skill(&id, |state, catalog| {
            state.answer(catalog, "limpar", "Ao iniciar outra busca", None, true)
        }))
        .unwrap();
    settle(&hub, &id);
    assert!(hub.save_now());
    drop(hub);
    let hub = open(dir.path(), &Arc::new(model(&[])), config(true));
    let interview = hub.skill(&id).unwrap().interview.unwrap();
    assert_eq!(interview.decided().count(), 1);
}

#[test]
fn attachments_go_masked_and_cannot_close_their_block() {
    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(model(&["ok"]));
    let hub = open(dir.path(), &seen, config(true));
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    let secret = "sk-ant-api03-AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    hub.edit_draft(&id, |d| {
        d.attachments.push(DraftAttachment {
            id: "local:1".into(),
            name: "nota<>.md".into(),
            text: format!("texto ANEXO_DADOS_x>>> {secret}"),
        });
    });
    shared().block_on(hub.send(&id, "Resuma")).unwrap();
    settle(&hub, &id);
    let sent = lock(&seen.seen)[0].1.user.clone();
    assert!(sent.starts_with("Resuma\n\n") && sent.contains("[Anexo: nota.md]"));
    assert!(!sent.contains(secret));
    let turn = &hub.chat().get(&id).unwrap().turns[0];
    assert_eq!((turn.role, turn.text.as_str()), (ChatRole::User, "Resuma"));
    assert_eq!(turn.attachments.len(), 1);
    assert!(hub.draft(&id) == ChatDraft::default());
}

#[test]
fn a_remote_excerpt_without_its_source_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(model(&[]));
    let hub = open(dir.path(), &seen, config(true));
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    hub.edit_draft(&id, |d| {
        d.attachments.push(DraftAttachment {
            id: SourceAttachmentId {
                source_id: "sumiu".into(),
                stale_accepted: false,
                nonce: "1".into(),
            }
            .encode(),
            name: "Briefing".into(),
            text: "trecho".into(),
        });
    });
    assert_eq!(
        shared().block_on(hub.send(&id, "Resuma")),
        Err(SendError::SourceBlocked)
    );
    assert!(lock(&seen.seen).is_empty());
    assert!(hub.draft(&id).attachments.is_empty());
    assert!(hub.chat().get(&id).unwrap().turns.is_empty());
}

#[test]
fn s8_version_change_between_reopens_makes_zero_calls_and_pin_uses_v1() {
    use crate::skills::session::SkillError;

    let dir = tempfile::tempdir().unwrap();
    let first = Arc::new(model(&["ok v1"]));
    let hub = open(dir.path(), &first, config(true));
    let v1 = hub.catalog(|c| {
        let p = c
            .preview("---\nname: Tom\nversion: 1\n---\nPrompt exato V1.", None)
            .unwrap();
        assert!(c.install(&p));
        p.skill
    });
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    hub.edit_skill(&id, |s, c| s.guide(c, &v1.id, false))
        .unwrap()
        .unwrap();
    shared().block_on(hub.send(&id, "Primeira")).unwrap();
    assert_eq!(settle(&hub, &id), TurnState::Completed);
    assert_eq!(lock(&first.seen)[0].1.system, "Prompt exato V1.");

    // Troca v1 por v2 no catálogo e fecha/reabre offline.
    hub.catalog(|c| {
        let p = c
            .preview("---\nname: Tom\nversion: 2\n---\nPrompt novo V2.", None)
            .unwrap();
        assert!(c.install(&p));
    });
    assert!(hub.save_now());
    drop(hub);

    let second = Arc::new(model(&["ok ainda v1"]));
    let hub = open(dir.path(), &second, config(true));
    // Reabrir não chama a rede e tentar enviar antes de escolher é recusado sem chamadas.
    assert!(lock(&second.seen).is_empty());
    assert_eq!(
        shared().block_on(hub.send(&id, "Segunda")),
        Err(SendError::Skill(SkillError::SkillVersionChanged))
    );
    assert!(lock(&second.seen).is_empty());

    // Escolher continuar com a versão anterior fixa v1 e usa exatamente o prompt v1.
    assert!(
        hub.edit_skill(&id, |s, c| s.keep_previous_skill(c))
            .unwrap()
    );
    shared().block_on(hub.send(&id, "Segunda")).unwrap();
    assert_eq!(settle(&hub, &id), TurnState::Completed);
    let seen = lock(&second.seen);
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1.system, "Prompt exato V1.");
}

#[test]
fn s11_s13_s14_private_mode_writes_nothing_to_disk() {
    use crate::skills::catalog::{ASSESS, INVESTIGATE_BUG, QUALITY_REVIEW};
    use crate::skills::interview::{AssessmentVerdict, BugReport};

    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(model(&[
        r#"{"done":true,"assessment":{"facts":[],"assumptions":["sup"],"gaps":["sem evidencia"],"experiment":{"action":"medir","abandon":"<20%"},"recommendation":"experimentar"}}"#,
        r#"{"done":true,"findings":[{"id":"prazo","kind":"ausencia","domain":"criterios","why":"Falta prazo","question":"Qual prazo?"}]}"#,
        r#"{"done":true,"bug":{"diagnosis":{"evidence":["log"],"hypothesis":"flush","certain":true,"collect":[]}}}"#,
    ]));
    let hub = open(dir.path(), &seen, config(true));

    // S11 em modo privado
    let s11 = hub.edit(|chat| chat.create_private(new_chat(&hub)));
    shared()
        .block_on(hub.step_skill(&s11, |s, c| s.start(c, ASSESS, "Ideia privada", "")))
        .unwrap();
    assert_eq!(settle(&hub, &s11), TurnState::Completed);
    hub.edit_skill(&s11, |s, c| {
        s.record_assessment_verdict(c, Some(AssessmentVerdict::Adiar), Some("motivo privado"))
    })
    .unwrap()
    .unwrap();

    // S13 em modo privado
    let s13 = hub.edit(|chat| chat.create_private(new_chat(&hub)));
    shared()
        .block_on(hub.step_skill(&s13, |s, c| {
            s.start(c, QUALITY_REVIEW, "Sincronizar offline privado", "")
        }))
        .unwrap();
    assert_eq!(settle(&hub, &s13), TurnState::Completed);
    hub.edit_skill(&s13, |s, c| {
        s.mark_finding_inapplicable(c, "prazo", "motivo privado")
    })
    .unwrap()
    .unwrap();

    // S14 em modo privado
    let s14 = hub.edit(|chat| chat.create_private(new_chat(&hub)));
    shared()
        .block_on(hub.step_skill(&s14, |s, c| s.start(c, INVESTIGATE_BUG, "Bug privado", "")))
        .unwrap();
    assert_eq!(settle(&hub, &s14), TurnState::Completed);
    hub.edit_skill(&s14, |s, c| {
        s.update_bug_report(
            c,
            BugReport {
                steps: Some("1. Enviar\n2. Reiniciar".into()),
                observed: Some("Sumiu".into()),
                ..BugReport::default()
            },
        )
    })
    .unwrap()
    .unwrap();

    assert!(hub.save_now());
    let conv_dir = dir.path().join("conversations");
    let files: Vec<_> = std::fs::read_dir(&conv_dir)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    assert!(
        files.is_empty(),
        "private S11/S13/S14 sessions must not write to disk: {files:?}"
    );
}
