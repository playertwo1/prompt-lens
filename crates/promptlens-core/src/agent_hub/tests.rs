use super::*;
use crate::agent_chat::{ChatError, NewConversation, TurnFailure, TurnState};
use crate::error::{ErrorCode, LlmError};
use crate::fallback::{CompletionOutput, CompletionRequest};
use crate::providers::ChatRole;
use crate::remote::testing::{CountingRandom, MemoryVault, XorCipher};
use crate::runtime::shared;
use crate::skills::catalog::GRILL_ME;
use crate::stream::{StreamEvent, StreamSender};
use crate::swarm::{SwarmSelectionMode, SwarmTemplateId};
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
fn a_skill_accepts_a_very_long_request_and_sends_it_within_the_safe_window() {
    let dir = tempfile::tempdir().unwrap();
    let asked = Arc::new(model(&["{}"]));
    let hub = open(dir.path(), &asked, config(false));
    let id = hub.edit(|chat| chat.create(new_chat(&hub)));
    let goal: String = (0..300)
        .map(|i| format!("## Parte {i}\n{}\n\n", "detalhe ".repeat(150)))
        .collect();
    assert!(goal.chars().count() > crate::agent_chat::MAX_USER_CHARS);
    shared()
        .block_on(hub.step_skill(&id, |state, catalog| {
            state.start(catalog, GRILL_ME, &goal, "")
        }))
        .unwrap();
    settle(&hub, &id);
    let sent = lock(&asked.seen)[0].1.user.clone();
    assert!(sent.chars().count() <= crate::skills::protocol::SAFE_CONTEXT_CHARS);
    assert!(sent.contains("## Parte 0\n") && sent.contains("## Parte 299\n"));
}

#[test]
fn swarm_enhance_tries_the_next_enabled_account_and_then_fails() {
    let mut accounts = config(false);
    let mut off = Profile::from_preset("desligada", "openai");
    off.enabled = false;
    accounts.profiles.insert(0, off);
    accounts
        .profiles
        .push(Profile::from_preset("reserva", "openai"));
    let request = SwarmEnhanceRequest {
        request: "Organizar a migração de logs".into(),
        mode: SwarmSelectionMode::Manual(SwarmTemplateId::Boost),
        refinement: None,
        previous_result: None,
        context: Vec::new(),
        language: "pt-BR".into(),
    };
    let offline = || Err(LlmError::new(ErrorCode::Unavailable, "error.network"));
    let run = |replies: Vec<Result<String, LlmError>>, cancelled: bool| {
        let dir = tempfile::tempdir().unwrap();
        let asked = Arc::new(Model {
            replies: Mutex::new(replies),
            ..Model::default()
        });
        let hub = open(dir.path(), &asked, accounts.clone());
        let cancel = CancellationToken::new();
        if cancelled {
            cancel.cancel();
        }
        let result = shared().block_on(hub.enhance_with_swarm(&request, &cancel));
        let calls = lock(&asked.seen).len();
        (result, calls)
    };

    let (result, calls) = run(vec![offline(), Ok("# Plano de logs".into())], false);
    let prompt = result.unwrap().prompt_markdown;
    assert_eq!((prompt.as_str(), calls), ("/boost\n\n# Plano de logs", 2));

    let (result, calls) = run(vec![offline(), offline()], false);
    assert!(matches!(result, Err(SwarmEnhanceError::ProviderFailed(_))));
    assert_eq!(calls, 2);

    assert_eq!(
        run(Vec::new(), true),
        (Err(SwarmEnhanceError::Cancelled), 0)
    );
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

#[test]
fn s15_conversation_origins_match_captured_system_persist_and_reject_stale_preview() {
    use crate::rules::project_scope;
    use crate::skills::catalog::skill_digest;
    use crate::skills::origins::{OriginKind, OriginSource, reason};

    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(model(&["ok alpha", "ok beta", "ok refreshed"]));
    let hub = open(dir.path(), &seen, config(true));

    let guide = hub.catalog(|c| {
        let p = c
            .preview(
                "---\nname: Guia Local\n---\nSempre valide contratos antes de alterar.",
                Some("local"),
            )
            .unwrap();
        assert!(c.install(&p));
        p.skill
    });

    let win_alpha = r"C:\Users\pessoa\projetos\alpha";
    let win_beta = r"C:\Users\pessoa\projetos\beta";
    let rules_state = Arc::new(Mutex::new(vec![
        Rule {
            id: "r-alpha".into(),
            text: "Use Rust idiomático no Alpha".into(),
            scope: project_scope(win_alpha),
            enabled: true,
        },
        Rule {
            id: "r-beta".into(),
            text: "Exporte em CSV simples no Beta".into(),
            scope: project_scope(win_beta),
            enabled: true,
        },
        Rule {
            id: "r-global".into(),
            text: "Responda em português objetivo".into(),
            scope: String::new(),
            enabled: true,
        },
        Rule {
            id: "r-off".into(),
            text: "Regra desativada nunca entra".into(),
            scope: String::new(),
            enabled: false,
        },
        Rule {
            id: "r-legado".into(),
            text: "Regra antiga ligada pelo nome Beta".into(),
            scope: "Beta".into(),
            enabled: true,
        },
    ]));
    let rules_reader = Arc::clone(&rules_state);
    hub.set_rules_provider(Arc::new(move || lock(&rules_reader).clone()));

    let mut conv_alpha = new_chat(&hub);
    conv_alpha.project_key = Some(win_alpha.into());
    conv_alpha.project_name = Some(win_alpha.into());
    let id_alpha = hub.edit(|chat| chat.create(conv_alpha));
    hub.edit_skill(&id_alpha, |s, c| s.guide(c, &guide.id, false))
        .unwrap()
        .unwrap();

    let preview_alpha = hub.preview_origins(&id_alpha).unwrap();
    shared()
        .block_on(hub.send_with_origins(&id_alpha, "Revisar módulo", &preview_alpha))
        .unwrap();
    assert_eq!(settle(&hub, &id_alpha), TurnState::Completed);

    let captured_alpha = lock(&seen.seen)[0].1.system.clone();
    assert!(captured_alpha.contains("Sempre valide contratos antes de alterar."));
    assert!(captured_alpha.contains("Use Rust idiomático no Alpha"));
    assert!(captured_alpha.contains("Responda em português objetivo"));
    assert!(!captured_alpha.contains("Exporte em CSV simples no Beta"));
    assert!(!captured_alpha.contains("Regra desativada nunca entra"));

    let saved_alpha = hub.chat().get(&id_alpha).unwrap();
    assert_eq!(saved_alpha.origins, preview_alpha);
    let proj_origin = saved_alpha
        .origins
        .iter()
        .find(|o| o.kind == OriginKind::RegraProjeto)
        .unwrap();
    assert_eq!(proj_origin.id, "r-alpha");
    assert_eq!(proj_origin.project.as_deref(), Some("alpha"));
    assert_eq!(
        proj_origin.revision,
        skill_digest("Use Rust idiomático no Alpha")
    );
    assert!(
        proj_origin
            .discarded
            .iter()
            .any(|d| d.id == "r-beta" && d.reason == reason::OUTRO_PROJETO)
    );
    let global_origin = saved_alpha
        .origins
        .iter()
        .find(|o| o.kind == OriginKind::AlteracaoUsuario)
        .unwrap();
    assert_eq!(global_origin.source, OriginSource::Usuario);
    assert!(
        global_origin
            .discarded
            .iter()
            .any(|d| d.id == "r-off" && d.reason == reason::DESATIVADA)
    );

    // Segundo projeto com a mesma skill exibe origens e prompt distintos.
    let mut conv_beta = new_chat(&hub);
    conv_beta.project_key = Some(win_beta.into());
    conv_beta.project_name = Some("Beta".into());
    let id_beta = hub.edit(|chat| chat.create(conv_beta));
    hub.edit_skill(&id_beta, |s, c| s.guide(c, &guide.id, false))
        .unwrap()
        .unwrap();
    shared()
        .block_on(hub.send(&id_beta, "Revisar módulo"))
        .unwrap();
    assert_eq!(settle(&hub, &id_beta), TurnState::Completed);
    let saved_beta = hub.chat().get(&id_beta).unwrap();
    assert_ne!(saved_alpha.origins, saved_beta.origins);
    assert!(
        lock(&seen.seen)[1]
            .1
            .system
            .contains("Exporte em CSV simples no Beta")
    );
    assert!(
        !lock(&seen.seen)[1]
            .1
            .system
            .contains("Use Rust idiomático no Alpha")
    );
    // Regra antiga, com escopo pelo nome do projeto, vale só no Beta, igual ao editor.
    let legacy = "Regra antiga ligada pelo nome Beta";
    assert!(!captured_alpha.contains(legacy));
    assert!(lock(&seen.seen)[1].1.system.contains(legacy));

    // Regra muda depois da prévia -> OriginsChanged e zero novas chamadas.
    let before_change = hub.preview_origins(&id_alpha).unwrap();
    lock(&rules_state)[0].text = "Regra alterada depois da prévia".into();
    assert_eq!(
        shared().block_on(hub.send_with_origins(&id_alpha, "Segundo envio", &before_change)),
        Err(SendError::OriginsChanged)
    );
    assert_eq!(lock(&seen.seen).len(), 2);

    // Nova prévia + envio funciona e grava as origens atualizadas.
    let refreshed = hub.preview_origins(&id_alpha).unwrap();
    shared()
        .block_on(hub.send_with_origins(&id_alpha, "Segundo envio", &refreshed))
        .unwrap();
    assert_eq!(settle(&hub, &id_alpha), TurnState::Completed);
    assert_eq!(lock(&seen.seen).len(), 3);
    assert!(
        lock(&seen.seen)[2]
            .1
            .system
            .contains("Regra alterada depois da prévia")
    );

    // Persiste e sobrevive à reabertura sem vazar caminho Windows.
    assert!(hub.save_now());
    drop(hub);
    let reopened = open(dir.path(), &Arc::new(model(&[])), config(true));
    let loaded = reopened.chat().get(&id_alpha).unwrap();
    assert_eq!(loaded.origins, refreshed);
    let json = serde_json::to_string(&loaded.origins).unwrap();
    assert!(!json.to_ascii_lowercase().contains(r"c:\users"));
}

#[test]
fn s15_private_conversation_keeps_origins_in_memory_without_disk_writes() {
    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(model(&["ok privado"]));
    let hub = open(dir.path(), &seen, config(true));
    hub.set_rules_provider(Arc::new(|| {
        vec![Rule {
            id: "r-priv".into(),
            text: "Regra global privada".into(),
            scope: String::new(),
            enabled: true,
        }]
    }));

    let id = hub.edit(|chat| chat.create_private(new_chat(&hub)));
    shared().block_on(hub.send(&id, "Oi privado")).unwrap();
    assert_eq!(settle(&hub, &id), TurnState::Completed);
    assert_eq!(hub.chat().get(&id).unwrap().origins.len(), 1);
    assert!(hub.save_now());
    let db = dir.path().join(crate::storage::agent_history::FILE_NAME);
    if db.exists() {
        let bytes = std::fs::read(db).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"r-priv"));
    }
}

#[test]
fn s16_section_customization_applies_per_project_rejects_stale_preview_with_zero_calls_and_persists()
 {
    use crate::skills::catalog::{PLAN, built_in, skill_digest};
    use crate::skills::origins::{OriginKind, OriginSource, reason};
    use crate::skills::sections::{
        FILE_NAME as SECTIONS_FILE, ORIGIN_ID, SectionRejection, SectionSaveOutcome,
    };

    let dir = tempfile::tempdir().unwrap();
    let seen = Arc::new(model(&["ok alpha", "ok beta", "ok sem projeto"]));
    let hub = open(dir.path(), &seen, config(true));

    let win_alpha = r"C:\Users\pessoa\projetos\alpha";
    let win_beta = r"C:\Users\pessoa\projetos\beta";
    let original_plan_text = built_in()
        .iter()
        .find(|s| s.id == PLAN)
        .expect("planejar")
        .instructions
        .clone();

    let mut conv_alpha = new_chat(&hub);
    conv_alpha.project_key = Some(win_alpha.into());
    conv_alpha.project_name = Some(win_alpha.into());
    let id_alpha = hub.edit(|chat| chat.create(conv_alpha));
    hub.edit_skill(&id_alpha, |s, c| s.guide(c, PLAN, false))
        .unwrap()
        .unwrap();

    let mut conv_beta = new_chat(&hub);
    conv_beta.project_key = Some(win_beta.into());
    conv_beta.project_name = Some("Beta".into());
    let id_beta = hub.edit(|chat| chat.create(conv_beta));
    hub.edit_skill(&id_beta, |s, c| s.guide(c, PLAN, false))
        .unwrap()
        .unwrap();

    // Conversa sem project_key (mesmo com project_name igual a "alpha") nunca cai para o nome.
    let mut conv_no_key = new_chat(&hub);
    conv_no_key.project_key = None;
    conv_no_key.project_name = Some("alpha".into());
    let id_no_key = hub.edit(|chat| chat.create(conv_no_key));
    hub.edit_skill(&id_no_key, |s, c| s.guide(c, PLAN, false))
        .unwrap()
        .unwrap();

    assert!(hub.can_customize_section(&id_alpha));
    assert!(!hub.can_customize_section(&id_no_key));
    assert!(hub.section_override_for(&id_no_key).is_none());
    assert_eq!(
        hub.save_section_override(&id_no_key, "Saída sem chave."),
        SectionSaveOutcome::Rejected(SectionRejection::MissingProject)
    );

    let first_custom = "Seções: Resumo executivo, Etapas numeradas e Critérios.";
    assert!(matches!(
        hub.save_section_override(&id_alpha, first_custom),
        SectionSaveOutcome::Saved(_)
    ));
    // Skill original permanece imutável.
    assert_eq!(
        built_in()
            .iter()
            .find(|s| s.id == PLAN)
            .expect("planejar")
            .instructions,
        original_plan_text
    );

    let preview_before_edit = hub.preview_origins(&id_alpha).unwrap();
    let custom_origin = preview_before_edit
        .iter()
        .find(|o| o.kind == OriginKind::AlteracaoUsuario)
        .expect("origem alteracao_usuario");
    assert_eq!(custom_origin.id, ORIGIN_ID);
    assert_eq!(custom_origin.source, OriginSource::Usuario);
    assert_eq!(custom_origin.revision, skill_digest(first_custom));
    assert_eq!(custom_origin.project.as_deref(), Some("alpha"));
    assert_eq!(custom_origin.reason, reason::ALTERACAO_USUARIO);
    let preview_json = serde_json::to_string(&preview_before_edit).unwrap();
    assert!(!preview_json.to_ascii_lowercase().contains(r"c:\users"));

    // Editar personalização depois da prévia -> SendError::OriginsChanged com ZERO chamadas!
    let updated_custom = "Seções: Objetivo curto, Entregas em tabela e Pendências.";
    assert!(matches!(
        hub.save_section_override(&id_alpha, updated_custom),
        SectionSaveOutcome::Saved(_)
    ));
    assert_eq!(
        shared().block_on(hub.send_with_origins(&id_alpha, "Gerar plano", &preview_before_edit)),
        Err(SendError::OriginsChanged)
    );
    assert_eq!(lock(&seen.seen).len(), 0);

    // Nova prévia + envio funciona e envia o texto personalizado atualizado.
    let refreshed = hub.preview_origins(&id_alpha).unwrap();
    shared()
        .block_on(hub.send_with_origins(&id_alpha, "Gerar plano", &refreshed))
        .unwrap();
    assert_eq!(settle(&hub, &id_alpha), TurnState::Completed);
    assert_eq!(lock(&seen.seen).len(), 1);
    let sent_alpha = lock(&seen.seen)[0].1.system.clone();
    assert!(sent_alpha.contains(updated_custom));
    assert!(!sent_alpha.contains("Fora do escopo"));
    assert_eq!(hub.chat().get(&id_alpha).unwrap().origins, refreshed);

    // Descartar personalização depois da prévia -> SendError::OriginsChanged com ZERO novas chamadas!
    let preview_before_discard = hub.preview_origins(&id_alpha).unwrap();
    assert_eq!(
        hub.restore_section_original(&id_alpha),
        SectionSaveOutcome::Removed
    );
    assert_eq!(
        shared().block_on(hub.send_with_origins(&id_alpha, "Outro plano", &preview_before_discard)),
        Err(SendError::OriginsChanged)
    );
    assert_eq!(lock(&seen.seen).len(), 1);

    // Regrava no Alpha; Beta e conversa sem chave mantêm a saída original.
    assert!(matches!(
        hub.save_section_override(&id_alpha, updated_custom),
        SectionSaveOutcome::Saved(_)
    ));
    shared()
        .block_on(hub.send(&id_beta, "Gerar plano beta"))
        .unwrap();
    assert_eq!(settle(&hub, &id_beta), TurnState::Completed);
    let sent_beta = lock(&seen.seen)[1].1.system.clone();
    assert!(sent_beta.contains("Fora do escopo e Pontos em aberto."));
    assert!(!sent_beta.contains(updated_custom));
    assert!(
        hub.chat()
            .get(&id_beta)
            .unwrap()
            .origins
            .iter()
            .all(|o| o.kind != OriginKind::AlteracaoUsuario)
    );

    shared()
        .block_on(hub.send(&id_no_key, "Gerar plano sem projeto"))
        .unwrap();
    assert_eq!(settle(&hub, &id_no_key), TurnState::Completed);
    assert!(
        lock(&seen.seen)[2]
            .1
            .system
            .contains("Fora do escopo e Pontos em aberto.")
    );

    // Arquivo separado skill-sections.json existe sem tocar em skills.json e sobrevive à reabertura.
    assert!(dir.path().join(SECTIONS_FILE).exists());
    assert!(!dir.path().join(SKILLS_FILE).exists());
    assert!(hub.save_now());
    drop(hub);

    let reopened = open(dir.path(), &Arc::new(model(&[])), config(true));
    assert_eq!(
        reopened
            .section_override_for(&id_alpha)
            .map(|s| s.replacement),
        Some(updated_custom.to_string())
    );
}

#[test]
fn s16_conflict_uses_pure_base_keeps_stored_override_and_allows_redo_or_discard() {
    use crate::skills::catalog::PLAN;
    use crate::skills::origins::{OriginKind, OriginSource, reason};
    use crate::skills::sections::{
        ALLOWED_ANCHOR, FILE_NAME as SECTIONS_FILE, ORIGIN_ID, SectionApplyResult,
        SectionConflictReason, SectionSaveOutcome,
    };

    let dir = tempfile::tempdir().unwrap();
    let win_alpha = r"C:\Users\pessoa\projetos\alpha";
    let stale_json = serde_json::json!({
        "schema": 1,
        "sections": [{
            "base": PLAN,
            "digest": "0000000000000000",
            "anchor": ALLOWED_ANCHOR,
            "original": "Texto antigo que não bate mais com a v2.",
            "replacement": "Saída antiga em conflito.",
            "project": win_alpha,
        }]
    });
    std::fs::write(
        dir.path().join(SECTIONS_FILE),
        serde_json::to_string(&stale_json).unwrap(),
    )
    .unwrap();

    let seen = Arc::new(model(&["ok base pura"]));
    let hub = open(dir.path(), &seen, config(true));
    let mut conv = new_chat(&hub);
    conv.project_key = Some(win_alpha.into());
    conv.project_name = Some("Alpha".into());
    let id = hub.edit(|chat| chat.create(conv));
    hub.edit_skill(&id, |s, c| s.guide(c, PLAN, false))
        .unwrap()
        .unwrap();

    assert!(matches!(
        hub.section_status_for(&id),
        Some(SectionApplyResult::Conflict {
            reason: SectionConflictReason::SectionModified,
            ..
        })
    ));
    assert!(hub.section_override_for(&id).is_some());

    shared().block_on(hub.send(&id, "Planejar")).unwrap();
    assert_eq!(settle(&hub, &id), TurnState::Completed);
    assert_eq!(lock(&seen.seen).len(), 1);
    let sent = lock(&seen.seen)[0].1.system.clone();
    assert!(sent.contains("Fora do escopo e Pontos em aberto."));
    assert!(!sent.contains("Saída antiga em conflito."));

    let saved = hub.chat().get(&id).unwrap();
    assert!(
        saved
            .origins
            .iter()
            .all(|o| o.kind != OriginKind::AlteracaoUsuario)
    );
    let skill_origin = saved
        .origins
        .iter()
        .find(|o| o.kind == OriginKind::Skill)
        .unwrap();
    assert!(skill_origin.discarded.iter().any(|d| {
        d.id == ORIGIN_ID && d.source == OriginSource::Usuario && d.reason == reason::SECAO_CONFLITO
    }));
    // Personalização em conflito segue guardada, porém inativa.
    assert!(hub.section_override_for(&id).is_some());

    // Refazer grava contra a v2 atual e reativa.
    assert!(matches!(
        hub.save_section_override(&id, "Saída refeita para a v2."),
        SectionSaveOutcome::Saved(_)
    ));
    assert!(matches!(
        hub.section_status_for(&id),
        Some(SectionApplyResult::Applied { .. })
    ));

    // Descartar remove e volta a Unchanged.
    assert_eq!(
        hub.restore_section_original(&id),
        SectionSaveOutcome::Removed
    );
    assert!(hub.section_override_for(&id).is_none());
    assert!(matches!(
        hub.section_status_for(&id),
        Some(SectionApplyResult::Unchanged { .. })
    ));
}

#[test]
fn s16_private_mode_never_writes_to_disk_and_corrupt_or_newer_file_stays_intact() {
    use crate::skills::catalog::PLAN;
    use crate::skills::origins::OriginKind;
    use crate::skills::sections::{
        FILE_NAME as SECTIONS_FILE, SectionSaveOutcome, SkillSectionStoreStatus,
    };

    // Modo privado: nada em disco, coerente na sessão A, não vaza para sessão B.
    let dir = tempfile::tempdir().unwrap();
    let hub = open(dir.path(), &Arc::new(model(&[])), config(true));
    let win_priv = r"C:\Users\pessoa\projetos\privado";
    let mut conv = new_chat(&hub);
    conv.project_key = Some(win_priv.into());
    conv.project_name = Some("Privado".into());

    let priv_a = hub.edit(|chat| chat.create_private(conv.clone()));
    let priv_b = hub.edit(|chat| chat.create_private(conv));
    hub.edit_skill(&priv_a, |s, c| s.guide(c, PLAN, false))
        .unwrap()
        .unwrap();
    hub.edit_skill(&priv_b, |s, c| s.guide(c, PLAN, false))
        .unwrap()
        .unwrap();

    let saved = hub.save_section_override(
        &priv_a,
        "Saída privada com sk-proj-1234567890abcdef1234567890abcdef",
    );
    let SectionSaveOutcome::Saved(entry) = saved else {
        panic!("esperava Saved na sessão privada");
    };
    assert!(!entry.replacement.contains("sk-proj-"));
    assert!(!dir.path().join(SECTIONS_FILE).exists());

    let resolved_a = hub.resolve_prompt(&priv_a, "m").unwrap();
    assert!(
        resolved_a
            .system
            .as_deref()
            .unwrap()
            .contains("Saída privada")
    );
    assert!(
        resolved_a
            .origins
            .iter()
            .any(|o| o.kind == OriginKind::AlteracaoUsuario)
    );

    let resolved_b = hub.resolve_prompt(&priv_b, "m").unwrap();
    assert!(
        !resolved_b
            .system
            .as_deref()
            .unwrap()
            .contains("Saída privada")
    );
    assert!(
        resolved_b
            .origins
            .iter()
            .all(|o| o.kind != OriginKind::AlteracaoUsuario)
    );

    assert_eq!(
        hub.restore_section_original(&priv_a),
        SectionSaveOutcome::Removed
    );
    assert!(!dir.path().join(SECTIONS_FILE).exists());

    // Arquivo corrompido permanece intacto e recusa escrita.
    let corrupt_dir = tempfile::tempdir().unwrap();
    let corrupt_path = corrupt_dir.path().join(SECTIONS_FILE);
    let corrupt_bytes = b"{invalido";
    std::fs::write(&corrupt_path, corrupt_bytes).unwrap();
    let corrupt_hub = open(corrupt_dir.path(), &Arc::new(model(&[])), config(true));
    assert_eq!(
        corrupt_hub.sections_status(),
        SkillSectionStoreStatus::ReadFailed
    );
    let mut conv_c = new_chat(&corrupt_hub);
    conv_c.project_key = Some(win_priv.into());
    let id_c = corrupt_hub.edit(|chat| chat.create(conv_c));
    corrupt_hub
        .edit_skill(&id_c, |s, c| s.guide(c, PLAN, false))
        .unwrap()
        .unwrap();
    assert_eq!(
        corrupt_hub.save_section_override(&id_c, "Tentativa sobre corrompido"),
        SectionSaveOutcome::ReadFailed
    );
    assert_eq!(std::fs::read(&corrupt_path).unwrap(), corrupt_bytes);

    // Arquivo de versão mais nova permanece intacto e recusa escrita.
    let newer_dir = tempfile::tempdir().unwrap();
    let newer_path = newer_dir.path().join(SECTIONS_FILE);
    let newer_bytes = br#"{"schema":9,"sections":[]}"#;
    std::fs::write(&newer_path, newer_bytes).unwrap();
    let newer_hub = open(newer_dir.path(), &Arc::new(model(&[])), config(true));
    assert_eq!(
        newer_hub.sections_status(),
        SkillSectionStoreStatus::NewerVersion
    );
    let mut conv_n = new_chat(&newer_hub);
    conv_n.project_key = Some(win_priv.into());
    let id_n = newer_hub.edit(|chat| chat.create(conv_n));
    newer_hub
        .edit_skill(&id_n, |s, c| s.guide(c, PLAN, false))
        .unwrap()
        .unwrap();
    assert_eq!(
        newer_hub.save_section_override(&id_n, "Tentativa sobre futuro"),
        SectionSaveOutcome::NewerVersion
    );
    assert_eq!(std::fs::read(&newer_path).unwrap(), newer_bytes);
}

#[test]
fn streaming_chunks_notify_ui_without_flushing_sqlite_every_debounce() {
    use crate::storage::agent_history::{AgentHistoryStore, FILE_NAME};

    struct ChunkedModel {
        chunks: Vec<&'static str>,
        final_reply: &'static str,
        gate: Arc<Notify>,
    }

    impl Completer for ChunkedModel {
        fn complete<'a>(
            &'a self,
            _profile: &'a Profile,
            _key: Option<&'a str>,
            _req: &'a CompletionRequest,
            _limit: Duration,
            cancel: &'a CancellationToken,
            stream: Option<&'a StreamSender>,
        ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>> {
            Box::pin(async move {
                for chunk in &self.chunks {
                    if let Some(stream) = stream {
                        let _ = stream.send(StreamEvent::Delta((*chunk).into()));
                    }
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
                tokio::select! {
                    () = self.gate.notified() => {}
                    () = cancel.cancelled() => {
                        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
                    }
                }
                Ok(CompletionOutput::complete(self.final_reply.to_string()))
            })
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(Notify::new());
    let completer: Arc<dyn Completer> = Arc::new(ChunkedModel {
        chunks: vec!["um ", "dois ", "tres ", "quatro ", "cinco ", "seis "],
        final_reply: "um dois tres quatro cinco seis fim",
        gate: Arc::clone(&gate),
    });
    let hub = AgentHub::open(
        HubDeps {
            dir: dir.path().to_path_buf(),
            completer,
            keys: Arc::new(|_| Some("chave".into())),
            remote: RemoteConfig::default(),
            vault: Arc::new(MemoryVault::default()),
            cipher: Arc::new(XorCipher),
            random: Arc::new(CountingRandom::default()),
        },
        config(true),
    );
    let id = hub.chat().create(new_chat(&hub));
    let ui = hub.subscribe();
    let ui_before = *ui.borrow();

    shared().block_on(hub.send(&id, "Oi")).unwrap();
    wait_for("todos os trechos em memória", || {
        hub.chat().get(&id).unwrap().turns[1].text == "um dois tres quatro cinco seis "
    });
    // UI recebeu notificações imediatas para cada trecho.
    assert!(*ui.borrow() >= ui_before + 6);

    // Mesmo após passar o DEBOUNCE de 750 ms, o streaming não grava o trecho parcial no SQLite.
    std::thread::sleep(Duration::from_millis(200));
    let disk = AgentHistoryStore::open(&dir.path().join(FILE_NAME)).unwrap();
    let saved_mid_stream = disk.load(&id).unwrap();
    assert!(
        saved_mid_stream.turns[1].text.is_empty(),
        "esperava que o trecho parcial não fosse gravado a cada 750 ms, mas veio {:?}",
        saved_mid_stream.turns[1].text
    );

    // Ao concluir, o turno completo é persistido imediatamente pelo `run`.
    gate.notify_one();
    assert_eq!(settle(&hub, &id), TurnState::Completed);
    let started = std::time::Instant::now();
    wait_for("persistência imediata na conclusão", || {
        disk.load(&id)
            .is_ok_and(|c| c.turns[1].state == TurnState::Completed)
    });
    assert!(
        started.elapsed() < Duration::from_millis(600),
        "conclusão deveria persistir imediatamente sem aguardar o debounce"
    );
    assert_eq!(
        disk.load(&id).unwrap().turns[1].text,
        "um dois tres quatro cinco seis fim"
    );
    assert!(!hub.has_unsaved_history());
}

#[test]
fn concurrent_edit_skill_calls_preserve_both_mutations_and_stay_in_sync() {
    let dir = tempfile::tempdir().unwrap();
    let m = Arc::new(model(&[]));
    let hub = open(dir.path(), &m, config(false));
    let id = hub.chat().create(new_chat(&hub));

    let started = Arc::new(std::sync::Barrier::new(2));
    let hub_a = Arc::clone(&hub);
    let hub_b = Arc::clone(&hub);
    let id_a = id.clone();
    let id_b = id.clone();
    let b_a = Arc::clone(&started);
    let b_b = Arc::clone(&started);

    let t1 = std::thread::spawn(move || {
        hub_a
            .edit_skill(&id_a, |state, _catalog| {
                b_a.wait();
                state.skill_pinned = true;
            })
            .unwrap();
    });
    let t2 = std::thread::spawn(move || {
        b_b.wait();
        hub_b
            .edit_skill(&id_b, |state, _catalog| {
                state.skill_once = true;
            })
            .unwrap();
    });

    t1.join().unwrap();
    t2.join().unwrap();

    let cached = hub.skill(&id).unwrap();
    assert!(cached.skill_pinned);
    assert!(cached.skill_once);

    let stored_val = hub.chat().get(&id).unwrap().skill_state.unwrap();
    let stored: SkillState = serde_json::from_value(stored_val).unwrap();
    assert_eq!(cached, stored);
}

#[test]
fn delete_and_close_racing_with_edit_skill_leave_no_orphaned_cache() {
    let dir = tempfile::tempdir().unwrap();
    let m = Arc::new(model(&[]));
    let hub = open(dir.path(), &m, config(false));
    let id_del = hub.chat().create(new_chat(&hub));

    let barrier = Arc::new(std::sync::Barrier::new(2));
    let h1 = Arc::clone(&hub);
    let h2 = Arc::clone(&hub);
    let i1 = id_del.clone();
    let i2 = id_del.clone();
    let b1 = Arc::clone(&barrier);
    let b2 = Arc::clone(&barrier);

    let t_edit = std::thread::spawn(move || {
        let _ = h1.edit_skill(&i1, |state, _| {
            b1.wait();
            state.skill_pinned = true;
        });
    });
    let t_del = std::thread::spawn(move || {
        b2.wait();
        h2.delete_conversation(&i2);
    });
    t_edit.join().unwrap();
    t_del.join().unwrap();
    assert!(!lock(&hub.skills).contains_key(&id_del));

    let id_close = hub.chat().create(new_chat(&hub));
    let barrier2 = Arc::new(std::sync::Barrier::new(2));
    let h3 = Arc::clone(&hub);
    let h4 = Arc::clone(&hub);
    let i3 = id_close.clone();
    let i4 = id_close.clone();
    let b3 = Arc::clone(&barrier2);
    let b4 = Arc::clone(&barrier2);

    let t_edit2 = std::thread::spawn(move || {
        let _ = h3.edit_skill(&i3, |state, _| {
            b3.wait();
            state.skill_pinned = true;
        });
    });
    let t_close = std::thread::spawn(move || {
        b4.wait();
        h4.close_conversation(&i4);
    });
    t_edit2.join().unwrap();
    t_close.join().unwrap();
    assert!(!lock(&hub.skills).contains_key(&id_close));
}

#[test]
fn edit_skill_on_missing_conversation_returns_missing_without_caching_or_touching() {
    let dir = tempfile::tempdir().unwrap();
    let m = Arc::new(model(&[]));
    let hub = open(dir.path(), &m, config(false));
    let rev_before = *hub.subscribe().borrow();
    let res = hub.edit_skill("does-not-exist", |state, _| {
        state.skill_pinned = true;
    });
    assert_eq!(res, Err(super::SkillEditError::Missing));
    assert!(!lock(&hub.skills).contains_key("does-not-exist"));
    assert_eq!(*hub.subscribe().borrow(), rev_before);
}
