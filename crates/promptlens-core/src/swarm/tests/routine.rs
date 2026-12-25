//! S17 (CPS17): rotinas com validação prévia, isolamento de campos, retomada e falha paralela.

use super::super::codec::{decode_plan, encode_plan};
use super::*;
use SwarmTaskStatus as S;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Semaphore;

fn fixture_root() -> Value {
    let candidates = [
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/qa/spec-kit/fixtures/rotinas.json"),
        PathBuf::from("docs/qa/spec-kit/fixtures/rotinas.json"),
    ];
    let path = candidates
        .iter()
        .find(|p| p.is_file())
        .expect("fixture rotinas.json não encontrada");
    let raw = std::fs::read_to_string(path).expect("ler rotinas.json");
    serde_json::from_str(&raw).expect("parse rotinas.json")
}

fn load_fixture(key: &str) -> (RoutineSpec, BTreeMap<String, RoutineSpec>) {
    let root = fixture_root();
    let node = root.get(key).expect("chave na fixture");
    if let Some(spec_val) = node.get("root") {
        let spec: RoutineSpec = serde_json::from_value(spec_val.clone()).unwrap();
        let subs: BTreeMap<String, RoutineSpec> = node
            .get("subroutines")
            .cloned()
            .map(|v| serde_json::from_value(v).unwrap())
            .unwrap_or_default();
        (spec, subs)
    } else {
        let spec: RoutineSpec = serde_json::from_value(node.clone()).unwrap();
        (spec, BTreeMap::new())
    }
}

fn seat() -> SwarmSeat {
    SwarmSeat {
        account: account("conta-a"),
        model_id: "m1".into(),
        account_name: "Conta A".into(),
        model_name: "Modelo 1".into(),
    }
}

fn base_plan(max_concurrency: i32, context: Vec<SwarmContext>) -> SwarmPlan {
    SwarmPlan {
        id: "plano-rotina".into(),
        version: 1,
        mode: SwarmMode::Parallel,
        goal: "Validar entrega S17".into(),
        criteria: vec!["Sem vazamento de conversa".into()],
        budget: SwarmBudget {
            max_calls: 4,
            max_concurrency,
            max_iterations: 1,
        },
        tasks: Vec::new(),
        context,
        project_name: None,
        project_id: None,
        routine: None,
    }
}

async fn open_hub(dir: &Path, agent: &Arc<FakeAgent>, process: &'static str) -> SwarmHub {
    let ids = AtomicUsize::new(0);
    let services = SwarmServices {
        ids: Arc::new(move || format!("{process}{}", ids.fetch_add(1, Ordering::SeqCst))),
        ..services(agent, &Arc::default())
    };
    let hub = SwarmHub::new(services, Arc::new(SwarmFileStore::new(dir)));
    soon(hub.restore(0)).await.unwrap();
    hub
}

#[tokio::test]
async fn cps17_validations_fail_before_first_call_with_zero_sends() {
    type ErrorCheck = fn(&RoutineValidationError) -> bool;
    let cases: [(&str, ErrorCheck); 7] = [
        ("cycle_ab", |e| {
            matches!(e, RoutineValidationError::RoutineCycle { .. })
        }),
        ("wrong_type", |e| {
            matches!(e, RoutineValidationError::TypeMismatch { .. })
        }),
        ("missing_ref", |e| {
            matches!(e, RoutineValidationError::MissingInputReference { .. })
        }),
        ("depth_exceeded", |e| {
            matches!(e, RoutineValidationError::MaxDepthExceeded { .. })
        }),
        ("budget_insufficient", |e| {
            matches!(e, RoutineValidationError::BudgetExceeded { .. })
        }),
        ("unknown_skill", |e| {
            matches!(e, RoutineValidationError::UnknownSkill { .. })
        }),
        ("missing_required_input", |e| {
            matches!(e, RoutineValidationError::MissingRequiredInput { .. })
        }),
    ];

    for (key, matches_expected) in cases {
        let (spec, subs) = load_fixture(key);
        let plan = routine_plan(
            &base_plan(2, Vec::new()),
            spec,
            &seat(),
            subs,
            BTreeMap::new(),
            None,
        );
        let errors = validate_plan(&plan);
        assert!(
            errors.iter().any(|e| match e {
                PlanValidationError::RoutineInvalid(err) => matches_expected(err),
                _ => false,
            }),
            "caso {key} deveria falhar na validação, mas deu: {errors:?}"
        );

        let agent = FakeAgent::new(|_, _| text("{}"));
        let result =
            SwarmEngine::start(services(&agent, &Arc::default()), Arc::new(|_| true), plan);
        assert!(result.is_err(), "caso {key} não pode iniciar");
        assert!(
            agent.calls().is_empty(),
            "caso {key} não pode chamar provedor"
        );
    }
}

#[tokio::test]
async fn pilot_receives_only_declared_fields_without_conversation_or_extra_fields() {
    let (pilot, subs) = load_fixture("pilot");
    let secret_chat = SwarmContext {
        id: "conversa:42".into(),
        name: "Conversa".into(),
        text: "CONVERSA_SECRETA_NAO_ENVIAR".into(),
    };
    let plan = routine_plan(
        &base_plan(2, vec![secret_chat]),
        pilot,
        &seat(),
        subs,
        BTreeMap::new(),
        None,
    );
    assert_eq!(estimate_calls(&plan), 3);
    let task_ids: Vec<String> = plan.tasks.iter().map(|t| t.id.clone()).collect();
    assert_eq!(
        task_ids,
        [
            "esclarecer-planejar-revisar/esclarecer",
            "esclarecer-planejar-revisar/planejar",
            "esclarecer-planejar-revisar/revisar",
        ]
    );

    let agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(
            r#"{"escopo":"Escopo fechado","criterios":["C1","C2"],"extra_nao_declarado":"VAZAMENTO_PROIBIDO"}"#,
        ),
        "esclarecer-planejar-revisar/planejar" => {
            text(r#"{"plano":"Plano em 2 passos","etapas":["E1","E2"]}"#)
        }
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });

    let engine =
        SwarmEngine::start(services(&agent, &Arc::default()), Arc::new(|_| true), plan).unwrap();
    let run = done(&engine).await;
    assert_eq!(run.status, S::Completed);
    assert_eq!(run.outcome, Some(SwarmOutcome::Complete));
    assert_eq!(agent.calls().len(), 3);

    for step_id in &task_ids {
        for msg in agent.messages(step_id) {
            assert!(!msg.contains("CONVERSA_SECRETA_NAO_ENVIAR"));
            assert!(!msg.contains("VAZAMENTO_PROIBIDO"));
            assert!(!msg.contains("extra_nao_declarado"));
        }
    }
    let sys_esclarecer = agent.systems("esclarecer-planejar-revisar/esclarecer");
    assert_eq!(sys_esclarecer.len(), 1);
    assert!(sys_esclarecer[0].contains("Roteiro:"));
    assert!(!sys_esclarecer[0].to_lowercase().contains("conversa"));
    assert!(sys_esclarecer[0].contains("escopo:"));
    assert!(sys_esclarecer[0].contains("criterios:"));
    assert!(!sys_esclarecer[0].contains("plano:"));
    let sys_planejar = agent.systems("esclarecer-planejar-revisar/planejar");
    assert!(sys_planejar[0].contains("Roteiro:"));
    assert!(sys_planejar[0].contains("plano:"));
    assert!(!sys_planejar[0].contains("parecer:"));
    let sys_revisar = agent.systems("esclarecer-planejar-revisar/revisar");
    assert!(sys_revisar[0].contains("Roteiro:"));
    assert!(sys_revisar[0].contains("parecer:"));
    assert!(!sys_revisar[0].contains("etapas:"));
    let review_msgs = agent.messages("esclarecer-planejar-revisar/revisar");
    assert_eq!(review_msgs.len(), 1);
    assert!(review_msgs[0].contains("Escopo fechado"));
    assert!(review_msgs[0].contains("Plano em 2 passos"));
    assert!(!review_msgs[0].contains("E1"));
    assert!(!review_msgs[0].contains("C1"));
}

#[tokio::test]
async fn output_with_wrong_type_fails_step_and_is_not_forwarded() {
    let (pilot, subs) = load_fixture("pilot");
    let plan = routine_plan(
        &base_plan(2, Vec::new()),
        pilot,
        &seat(),
        subs,
        BTreeMap::new(),
        None,
    );
    let agent = FakeAgent::new(|_, _| text("texto solto fora do tipo"));
    let engine =
        SwarmEngine::start(services(&agent, &Arc::default()), Arc::new(|_| true), plan).unwrap();
    let run = done(&engine).await;

    assert_eq!(agent.calls().len(), 1);
    assert_eq!(
        status(&run, "esclarecer-planejar-revisar/esclarecer"),
        S::Failed
    );
    assert_eq!(
        run.task("esclarecer-planejar-revisar/esclarecer")
            .unwrap()
            .last_failure
            .as_deref(),
        Some(ROUTINE_INVALID_OUTPUT)
    );
    assert_eq!(
        status(&run, "esclarecer-planejar-revisar/planejar"),
        S::Blocked
    );
    assert_eq!(
        status(&run, "esclarecer-planejar-revisar/revisar"),
        S::Blocked
    );
    assert!(run.artifacts.is_empty());
}

#[tokio::test]
async fn cps17_interrupt_second_review_reopen_and_resume_repeats_only_second() {
    let (spec, subs) = load_fixture("double_review");
    let plan = routine_plan(
        &base_plan(1, Vec::new()),
        spec,
        &seat(),
        subs,
        BTreeMap::new(),
        None,
    );
    let dir = tempfile::tempdir().unwrap();

    let first_agent = FakeAgent::new(|id, _| match id {
        "duas-revisoes/esclarecer" => text(r#"{"escopo":"E"}"#),
        "duas-revisoes/revisao-1/revisar" => text(r#"{"parecer":"approve"}"#),
        "duas-revisoes/planejar" => text(r#"{"plano":"P"}"#),
        _ => Reply::Stuck,
    });
    let hub1 = open_hub(dir.path(), &first_agent, "p1").await;
    hub1.set_draft(Some(SwarmDraft::new(plan)));
    let id = soon(hub1.start()).await.unwrap();
    let engine1 = hub1.engine(&id).unwrap();
    first_agent.wait_calls(4).await;
    assert!(engine1.pause());
    assert!(engine1.flush().await);

    // Reabre em novo processo: 0 chamadas ao restaurar.
    let second_agent = FakeAgent::new(|_, _| text(r#"{"parecer":"approve"}"#));
    let hub2 = open_hub(dir.path(), &second_agent, "p2").await;
    let engine2 = hub2.engine(&id).unwrap();
    let restored = engine2.run();
    assert_eq!(
        status(&restored, "duas-revisoes/revisao-1/revisar"),
        S::Completed
    );
    assert_eq!(
        status(&restored, "duas-revisoes/revisao-2/revisar"),
        S::Interrupted
    );
    assert!(second_agent.calls().is_empty());

    assert!(engine2.resume());
    let final_run = done(&engine2).await;
    assert_eq!(final_run.status, S::Completed);
    assert_eq!(final_run.outcome, Some(SwarmOutcome::Complete));
    assert_eq!(second_agent.calls(), ["duas-revisoes/revisao-2/revisar"]);
}

#[tokio::test]
async fn uncertain_second_review_still_requires_explicit_retry() {
    let (spec, subs) = load_fixture("double_review");
    let plan = routine_plan(
        &base_plan(1, Vec::new()),
        spec,
        &seat(),
        subs,
        BTreeMap::new(),
        None,
    );
    let dir = tempfile::tempdir().unwrap();

    let first_agent = FakeAgent::new(|id, _| match id {
        "duas-revisoes/esclarecer" => text(r#"{"escopo":"E"}"#),
        "duas-revisoes/revisao-1/revisar" => text(r#"{"parecer":"approve"}"#),
        "duas-revisoes/planejar" => text(r#"{"plano":"P"}"#),
        _ => Reply::Stuck,
    });
    let hub1 = open_hub(dir.path(), &first_agent, "u1").await;
    hub1.set_draft(Some(SwarmDraft::new(plan)));
    let id = soon(hub1.start()).await.unwrap();
    // Queda durante a segunda revisão sem pausar: gravada como Running -> volta Uncertain.
    first_agent.wait_calls(4).await;

    let second_agent = FakeAgent::new(|_, _| text(r#"{"parecer":"approve"}"#));
    let hub2 = open_hub(dir.path(), &second_agent, "u2").await;
    let engine2 = hub2.engine(&id).unwrap();
    assert_eq!(
        status(&engine2.run(), "duas-revisoes/revisao-2/revisar"),
        S::Uncertain
    );

    assert!(engine2.resume());
    assert_eq!(done(&engine2).await.status, S::Uncertain);
    assert!(
        second_agent.calls().is_empty(),
        "resultado desconhecido não repete sozinho"
    );

    assert!(engine2.retry("duas-revisoes/revisao-2/revisar"));
    let final_run = done(&engine2).await;
    assert_eq!(final_run.status, S::Completed);
    assert_eq!(second_agent.calls(), ["duas-revisoes/revisao-2/revisar"]);
}

#[tokio::test]
async fn parallel_failure_suspends_new_dispatches_and_preserves_completed() {
    let (spec, subs) = load_fixture("parallel_branches");
    let plan = routine_plan(
        &base_plan(2, Vec::new()),
        spec,
        &seat(),
        subs,
        BTreeMap::new(),
        None,
    );

    let gate = Arc::new(Semaphore::new(0));
    let gate_for_a = Arc::clone(&gate);
    let gate_for_b = Arc::clone(&gate);

    let agent = FakeAgent::new(move |id, _| match id {
        "paralelo-falha/ramo-a" => {
            gate_for_a.add_permits(1);
            Reply::Fail(SwarmCallError::ServiceUnavailable)
        }
        "paralelo-falha/ramo-b" => Reply::After(
            Arc::clone(&gate_for_b),
            r#"{"escopo":"Ramo B pronto"}"#.into(),
        ),
        _ => text(r#"{"escopo":"Ramo C"}"#),
    });

    let engine =
        SwarmEngine::start(services(&agent, &Arc::default()), Arc::new(|_| true), plan).unwrap();
    let run = done(&engine).await;

    assert_eq!(
        agent.sorted(),
        ["paralelo-falha/ramo-a", "paralelo-falha/ramo-b"]
    );
    assert_eq!(status(&run, "paralelo-falha/ramo-a"), S::Failed);
    assert_eq!(status(&run, "paralelo-falha/ramo-b"), S::Completed);
    assert_eq!(status(&run, "paralelo-falha/ramo-c"), S::Pending);
    let art_b = run
        .latest_valid_artifact("paralelo-falha/ramo-b")
        .expect("resultado concluído preservado");
    assert!(art_b.content.contains("Ramo B pronto"));
}

#[tokio::test]
async fn isolated_step_runs_once_and_legacy_plan_without_routine_still_decodes() {
    let (pilot, subs) = load_fixture("pilot");
    let full = routine_plan(
        &base_plan(2, Vec::new()),
        pilot,
        &seat(),
        subs,
        BTreeMap::new(),
        None,
    );
    assert_eq!(estimate_calls(&full), 3);

    let isolated_empty = full
        .clone()
        .with_isolated_routine_step(Some("esclarecer-planejar-revisar/planejar".into()));
    assert_eq!(estimate_calls(&isolated_empty), 1);
    assert_eq!(isolated_empty.tasks.len(), 1);
    assert_eq!(
        isolated_empty.tasks[0].id,
        "esclarecer-planejar-revisar/planejar"
    );
    assert_eq!(
        isolated_step_required_inputs(isolated_empty.routine.as_ref().unwrap()),
        vec![
            ("criterios".into(), RoutineValueType::Lista),
            ("escopo".into(), RoutineValueType::Texto),
        ]
    );

    // Etapa isolada sem preencher entradas de etapa anterior falha com 0 chamadas (não usa goal).
    let empty_errors = validate_plan(&isolated_empty);
    assert!(empty_errors.iter().any(|e| matches!(
        e,
        PlanValidationError::RoutineInvalid(RoutineValidationError::MissingIsolatedInput { .. })
    )));
    let empty_agent = FakeAgent::new(|_, _| text("{}"));
    assert!(
        SwarmEngine::start(
            services(&empty_agent, &Arc::default()),
            Arc::new(|_| true),
            isolated_empty.clone(),
        )
        .is_err()
    );
    assert!(empty_agent.calls().is_empty());

    let isolated_empty_for_mask = isolated_empty.clone();
    let mut isolated = isolated_empty;
    isolated.routine.as_mut().unwrap().input_values = BTreeMap::from([
        ("escopo".into(), Value::String("Escopo manual".into())),
        (
            "criterios".into(),
            Value::Array(vec![
                Value::String("Criterio 1".into()),
                Value::String("Criterio 2".into()),
            ]),
        ),
    ]);

    // Round-trip JSON do plano com rotina.
    let encoded = encode_plan(&isolated).unwrap();
    let decoded = decode_plan(&encoded).ok().expect("decodifica plano rotina");
    assert_eq!(decoded, isolated);

    let agent = FakeAgent::new(|_, _| text(r#"{"plano":"Plano isolado","etapas":["E1"]}"#));
    let engine = SwarmEngine::start(
        services(&agent, &Arc::default()),
        Arc::new(|_| true),
        isolated,
    )
    .unwrap();
    let run = done(&engine).await;
    assert_eq!(run.status, S::Completed);
    assert_eq!(agent.calls().len(), 1);
    let sent = &agent.messages("esclarecer-planejar-revisar/planejar")[0];
    assert!(sent.contains("Escopo manual"));
    assert!(sent.contains("Criterio 1"));
    assert!(!sent.contains("Validar entrega S17"));

    // Etapa isolada que depende só de input.* ainda aceita fallback pelo objetivo.
    let isolated_root =
        full.with_isolated_routine_step(Some("esclarecer-planejar-revisar/esclarecer".into()));
    assert!(validate_plan(&isolated_root).is_empty());

    // inputValues da etapa isolada passa pela máscara no SwarmHub antes da rede e do disco.
    let mask_dir = tempfile::tempdir().unwrap();
    let mask_agent = FakeAgent::new(|_, _| text(r#"{"plano":"OK","etapas":["E1"]}"#));
    let mut mask_services = services(&mask_agent, &Arc::default());
    mask_services.redact = Arc::new(|s| Some(s.replace("SEGREDO_123", "[OCULTO]")));
    let mask_hub = SwarmHub::new(
        mask_services,
        Arc::new(SwarmFileStore::new(mask_dir.path())),
    );
    let mut secret_iso = isolated_empty_for_mask;
    secret_iso.routine.as_mut().unwrap().input_values = BTreeMap::from([
        (
            "escopo".into(),
            Value::String("Usar SEGREDO_123 no escopo".into()),
        ),
        (
            "criterios".into(),
            Value::Array(vec![Value::String("Nao vazar SEGREDO_123".into())]),
        ),
    ]);
    mask_hub.set_draft(Some(SwarmDraft::new(secret_iso)));
    let mask_id = soon(mask_hub.start()).await.unwrap();
    let _ = done(&mask_hub.engine(&mask_id).unwrap()).await;
    let masked_sent = &mask_agent.messages("esclarecer-planejar-revisar/planejar")[0];
    assert!(!masked_sent.contains("SEGREDO_123"));
    assert!(masked_sent.contains("[OCULTO]"));
    let saved_file = std::fs::read_dir(mask_dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .find(|e| e.file_name().to_string_lossy().ends_with(".swarm.json"))
        .unwrap();
    let saved_text = std::fs::read_to_string(saved_file.path()).unwrap();
    assert!(!saved_text.contains("SEGREDO_123"));
    assert!(saved_text.contains("[OCULTO]"));

    // Plano antigo sem "routine" abre igual.
    let legacy: Value = serde_json::json!({
        "schema": 1,
        "id": "antigo",
        "version": 1,
        "mode": "parallel",
        "goal": "Objetivo antigo",
        "budget": { "maxCalls": 1, "maxConcurrency": 1, "maxIterations": 1 },
        "tasks": [{
            "id": "t1",
            "title": "T1",
            "role": "worker",
            "account": { "provider": "simulado", "account": "a" },
            "modelId": "m",
            "dependsOn": []
        }]
    });
    let legacy_plan = decode_plan(&legacy).ok().expect("plano antigo abre");
    assert!(legacy_plan.routine.is_none());
}

// =============================================================================
// S18 (CPS18): variantes locais de rotina por projeto
// =============================================================================

/// Valor fixo compartilhado com `SwarmRoutineVariantTest.EXPECTED_PILOT_DIGEST` no Android.
const EXPECTED_PILOT_DIGEST: &str = "9f49e3dbd4a6320e";

#[test]
fn s18_canonical_digest_matches_fixed_value_shared_with_android() {
    let pilot = pilot_routine();
    let digest = routine_digest(&pilot);
    assert_eq!(digest.len(), 16);
    assert_eq!(digest, EXPECTED_PILOT_DIGEST);

    let mut changed = pilot.clone();
    changed.version = 2;
    assert_ne!(digest, routine_digest(&changed));
}

#[test]
fn cps18_privacy_review_before_delivery_applies_only_to_project_a_with_preview() {
    let base = pilot_routine();
    let variant = privacy_review_variant(&base, "proj-a", None);

    // Contrato JSON exato da variante (sem lastValid quando ausente).
    let val = serde_json::to_value(&variant).unwrap();
    let obj = val.as_object().unwrap();
    let keys: std::collections::BTreeSet<&str> = obj.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        std::collections::BTreeSet::from(["digest", "insert", "project", "routine", "version"])
    );
    let round_trip: RoutineVariant = serde_json::from_value(val).unwrap();
    assert_eq!(round_trip, variant);

    // Prévia mostra ordem, custo e responsáveis antes e depois.
    let preview = preview_routine_variant(
        &base,
        &variant,
        |_| "Conta A · Modelo 1".into(),
        &BTreeMap::new(),
        None,
    )
    .expect("prévia válida");
    assert_eq!(preview.before_order, ["esclarecer", "planejar", "revisar"]);
    assert_eq!(
        preview.after_order,
        ["esclarecer", "planejar", PRIVACY_REVIEW_STEP_ID, "revisar"]
    );
    assert_eq!(preview.before_calls, 3);
    assert_eq!(preview.after_calls, 4);
    assert_eq!(preview.before_owners.len(), 3);
    assert_eq!(preview.after_owners.len(), 4);

    // Projeto A aplica; Projeto B continua com a rotina base.
    let res_a = resolve_routine_variant(
        &base,
        &variant,
        Some("proj-a"),
        &BTreeMap::new(),
        Some(preview.after_calls),
    );
    let RoutineVariantResolution::Applied { spec: composed, .. } = res_a else {
        panic!("esperava Applied no projeto A, veio {res_a:?}");
    };
    let step_ids: Vec<&str> = composed.steps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        step_ids,
        ["esclarecer", "planejar", PRIVACY_REVIEW_STEP_ID, "revisar"]
    );
    assert!(
        composed
            .steps
            .last()
            .unwrap()
            .depends_on
            .iter()
            .any(|d| d == PRIVACY_REVIEW_STEP_ID)
    );

    assert_eq!(
        resolve_routine_variant(&base, &variant, Some("proj-b"), &BTreeMap::new(), None),
        RoutineVariantResolution::NotForProject
    );
}

#[tokio::test]
async fn s18_apply_is_all_or_nothing_and_refuses_without_writing_file() {
    let base = pilot_routine();
    let dir = tempfile::tempdir().unwrap();
    let agent = FakeAgent::new(|_, _| text("{}"));
    let hub = open_hub(dir.path(), &agent, "v").await;

    let valid_step = privacy_review_variant(&base, "proj-a", None).insert[0]
        .step
        .clone();
    let mut dup_id_step = valid_step.clone();
    dup_id_step.id = "planejar".into();
    let mut non_review_step = valid_step.clone();
    non_review_step.skill = Some("planejar".into());
    let mut cycle_step = valid_step.clone();
    cycle_step.depends_on = vec!["revisar".into()];
    let mut second_step = valid_step.clone();
    second_step.id = "revisao-2".into();

    let invalid_cases = vec![
        // Passo âncora inexistente.
        (
            privacy_review_variant(&base, "proj-a", Some("fantasma")),
            Some(4),
        ),
        // Dois inseridos antes da mesma etapa.
        (
            RoutineVariant {
                routine: base.id.clone(),
                version: base.version,
                digest: routine_digest(&base),
                project: "proj-a".into(),
                insert: vec![
                    RoutineVariantInsertion {
                        before: "revisar".into(),
                        step: valid_step.clone(),
                    },
                    RoutineVariantInsertion {
                        before: "revisar".into(),
                        step: second_step,
                    },
                ],
                last_valid: None,
            },
            Some(5),
        ),
        // ID repetido com etapa existente.
        (
            RoutineVariant {
                routine: base.id.clone(),
                version: base.version,
                digest: routine_digest(&base),
                project: "proj-a".into(),
                insert: vec![RoutineVariantInsertion {
                    before: "revisar".into(),
                    step: dup_id_step,
                }],
                last_valid: None,
            },
            Some(4),
        ),
        // Skill diferente de revisar.
        (
            RoutineVariant {
                routine: base.id.clone(),
                version: base.version,
                digest: routine_digest(&base),
                project: "proj-a".into(),
                insert: vec![RoutineVariantInsertion {
                    before: "revisar".into(),
                    step: non_review_step,
                }],
                last_valid: None,
            },
            Some(4),
        ),
        // Ciclo.
        (
            RoutineVariant {
                routine: base.id.clone(),
                version: base.version,
                digest: routine_digest(&base),
                project: "proj-a".into(),
                insert: vec![RoutineVariantInsertion {
                    before: "revisar".into(),
                    step: cycle_step,
                }],
                last_valid: None,
            },
            Some(4),
        ),
        // Orçamento excedido (precisa de 4, limite aceito é 3).
        (privacy_review_variant(&base, "proj-a", None), Some(3)),
    ];

    for (bad, budget) in invalid_cases {
        let res = hub
            .save_routine_variant(&base, bad, false, &BTreeMap::new(), budget)
            .await;
        assert!(
            matches!(res, RoutineVariantApplication::Rejected(_)),
            "variante inválida deveria ser recusada: {res:?}"
        );
    }
    assert!(hub.variants().is_empty());
    assert!(!dir.path().join("routine-variants.json").exists());
}

#[tokio::test]
async fn s18_rejected_inserted_review_blocks_next_step_and_approved_allows_it() {
    let base = pilot_routine();
    let variant = privacy_review_variant(&base, "proj-a", None);
    let RoutineVariantApplication::Applied { spec: composed, .. } =
        apply_routine_variant(&base, &variant, &BTreeMap::new(), Some(4))
    else {
        panic!("deveria aplicar");
    };
    let plan = routine_plan(
        &base_plan(2, Vec::new()),
        composed,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );

    // Reprovada: entrega (revisar) é bloqueada e nunca chamada.
    let rejecting_agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(r#"{"escopo":"E","criterios":["C1"]}"#),
        "esclarecer-planejar-revisar/planejar" => text(r#"{"plano":"P","etapas":["E1"]}"#),
        "esclarecer-planejar-revisar/revisao-privacidade" => {
            text(r#"{"parecer":"reject","pendencias":["Vaza dado pessoal"]}"#)
        }
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });
    let engine1 = SwarmEngine::start(
        services(&rejecting_agent, &Arc::default()),
        Arc::new(|_| true),
        plan.clone(),
    )
    .unwrap();
    let run1 = done(&engine1).await;
    assert_eq!(
        rejecting_agent.calls(),
        [
            "esclarecer-planejar-revisar/esclarecer",
            "esclarecer-planejar-revisar/planejar",
            "esclarecer-planejar-revisar/revisao-privacidade",
        ]
    );
    assert_eq!(run1.outcome, Some(SwarmOutcome::Partial));
    assert_eq!(
        status(&run1, "esclarecer-planejar-revisar/revisar"),
        S::Blocked
    );
    assert_eq!(
        run1.task("esclarecer-planejar-revisar/revisar")
            .unwrap()
            .last_failure
            .as_deref(),
        Some(ROUTINE_REVIEW_REJECTED)
    );

    // Aprovada: entrega (revisar) roda depois da revisão de privacidade.
    let approving_agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(r#"{"escopo":"E","criterios":["C1"]}"#),
        "esclarecer-planejar-revisar/planejar" => text(r#"{"plano":"P","etapas":["E1"]}"#),
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });
    let engine2 = SwarmEngine::start(
        services(&approving_agent, &Arc::default()),
        Arc::new(|_| true),
        plan,
    )
    .unwrap();
    let run2 = done(&engine2).await;
    assert_eq!(
        approving_agent.calls(),
        [
            "esclarecer-planejar-revisar/esclarecer",
            "esclarecer-planejar-revisar/planejar",
            "esclarecer-planejar-revisar/revisao-privacidade",
            "esclarecer-planejar-revisar/revisar",
        ]
    );
    assert_eq!(run2.outcome, Some(SwarmOutcome::Complete));
}

#[tokio::test]
async fn cps18_base_change_conflict_blocks_start_never_moves_to_end_and_undo_restores_base() {
    let base = pilot_routine();
    let initial = privacy_review_variant(&base, "proj-a", None);
    let RoutineVariantResolution::Applied {
        spec: applied_spec,
        updated_variant: saved,
    } = resolve_routine_variant(&base, &initial, Some("proj-a"), &BTreeMap::new(), Some(4))
    else {
        panic!("deveria aplicar");
    };

    // Base mudou sem alterar a âncora -> recalcula e reaplica.
    let mut bumped = base.clone();
    bumped.version = 2;
    assert!(matches!(
        resolve_routine_variant(&bumped, &saved, Some("proj-a"), &BTreeMap::new(), Some(4)),
        RoutineVariantResolution::Reapplied { .. }
    ));

    // Base removeu a âncora -> conflito, última versão válida só para consulta, nunca vai para o fim.
    let mut without_anchor = base.clone();
    without_anchor.version = 3;
    without_anchor.steps.retain(|s| s.id != "revisar");
    without_anchor.budget.max_calls = 2;
    let conflict_missing = resolve_routine_variant(
        &without_anchor,
        &saved,
        Some("proj-a"),
        &BTreeMap::new(),
        None,
    );
    let RoutineVariantResolution::Conflict {
        last_valid, errors, ..
    } = conflict_missing
    else {
        panic!("esperava conflito ao remover âncora");
    };
    assert!(
        errors
            .iter()
            .any(|e| matches!(e, RoutineVariantError::MissingAnchor { .. }))
    );
    assert_eq!(last_valid, Some(applied_spec.clone()));
    assert!(
        without_anchor
            .steps
            .iter()
            .all(|s| s.id != PRIVACY_REVIEW_STEP_ID)
    );

    // Base alterou a âncora -> conflito também.
    let mut changed_anchor = base.clone();
    changed_anchor.version = 4;
    if let Some(step) = changed_anchor.steps.iter_mut().find(|s| s.id == "revisar") {
        step.outputs.remove("pendencias");
    }
    let conflict_changed = resolve_routine_variant(
        &changed_anchor,
        &saved,
        Some("proj-a"),
        &BTreeMap::new(),
        None,
    );
    assert!(matches!(
        conflict_changed,
        RoutineVariantResolution::Conflict { errors, .. }
            if errors.iter().any(|e| matches!(e, RoutineVariantError::AnchorChanged { .. }))
    ));

    // Disparo bloqueado com 0 chamadas quando em conflito.
    let mut blocked_plan = routine_plan(
        &base_plan(2, Vec::new()),
        applied_spec,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    blocked_plan.routine.as_mut().unwrap().variant_conflict = true;
    assert!(validate_plan(&blocked_plan).iter().any(|e| matches!(
        e,
        PlanValidationError::RoutineInvalid(RoutineValidationError::VariantConflict)
    )));
    let agent = FakeAgent::new(|_, _| text("{}"));
    assert!(
        SwarmEngine::start(
            services(&agent, &Arc::default()),
            Arc::new(|_| true),
            blocked_plan,
        )
        .is_err()
    );
    assert!(agent.calls().is_empty());
}

#[tokio::test]
async fn s18_private_mode_does_not_persist_and_undo_preserves_running_execution() {
    let base = pilot_routine();
    let variant = privacy_review_variant(&base, "proj-a", None);
    let dir = tempfile::tempdir().unwrap();

    let agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(r#"{"escopo":"E","criterios":["C1"]}"#),
        "esclarecer-planejar-revisar/planejar" => Reply::Stuck,
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });
    let hub = open_hub(dir.path(), &agent, "priv").await;

    // Modo privado não grava em disco.
    let priv_res = hub
        .save_routine_variant(&base, variant.clone(), true, &BTreeMap::new(), Some(4))
        .await;
    assert!(matches!(
        priv_res,
        RoutineVariantApplication::Applied { .. }
    ));
    assert!(!dir.path().join("routine-variants.json").exists());
    assert!(hub.routine_variant(&base.id, Some("proj-a")).is_none());

    // Modo normal grava em arquivo separado (routine-variants.json).
    let saved_res = hub
        .save_routine_variant(&base, variant, false, &BTreeMap::new(), Some(4))
        .await;
    let RoutineVariantApplication::Applied { spec: composed, .. } = saved_res else {
        panic!("deveria salvar");
    };
    assert!(dir.path().join("routine-variants.json").is_file());

    // Inicia execução com a variante (4 etapas, orçamento 4).
    let variant_plan = routine_plan(
        &base_plan(1, Vec::new()),
        composed,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    hub.set_draft(Some(SwarmDraft::new(variant_plan)));
    let run_id = soon(hub.start()).await.unwrap();
    agent.wait_calls(2).await;

    // Desfazer apaga a variante, mas a execução em curso segue com seu plano gravado (4 etapas).
    hub.delete_routine_variant(&base.id, "proj-a")
        .await
        .unwrap();
    assert!(hub.routine_variant(&base.id, Some("proj-a")).is_none());
    let running = hub.run(&run_id).unwrap();
    assert_eq!(running.plan.tasks.len(), 4);
    assert_eq!(running.plan.budget.max_calls, 4);

    // Novo plano no projeto volta à ordem e orçamento da base (3 etapas, 3 chamadas).
    let base_plan_again = routine_plan(
        &base_plan(1, Vec::new()),
        base,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    assert_eq!(estimate_calls(&base_plan_again), 3);
    assert_eq!(base_plan_again.budget.max_calls, 3);
    assert_eq!(base_plan_again.tasks.len(), 3);

    hub.engine(&run_id).unwrap().cancel();
}

// =============================================================================
// S18 · testes dos achados da auditoria (1 a 8)
// =============================================================================

#[tokio::test]
async fn s18_fix1_saved_variant_enters_new_plan_in_project_a_and_project_switch_resolves() {
    let base = pilot_routine();
    let dir = tempfile::tempdir().unwrap();
    let agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(r#"{"escopo":"E","criterios":["C1"]}"#),
        "esclarecer-planejar-revisar/planejar" => text(r#"{"plano":"P","etapas":["E1"]}"#),
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });
    let hub = open_hub(dir.path(), &agent, "f1").await;

    let variant = privacy_review_variant(&base, "proj-a", None);
    let saved = hub
        .save_routine_variant(&base, variant, false, &BTreeMap::new(), Some(4))
        .await;
    assert!(matches!(saved, RoutineVariantApplication::Applied { .. }));

    // Novo plano no projeto A nasce com a variante resolvida -> despacha revisão de privacidade antes da entrega.
    let mut plan_a = base_plan(2, Vec::new());
    plan_a.project_id = Some("proj-a".into());
    plan_a.project_name = Some("Projeto A".into());
    let resolved_a = resolved_routine_plan(
        &plan_a,
        &base,
        &hub.variants(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    hub.set_draft(Some(SwarmDraft::new(resolved_a)));
    let run_a_id = soon(hub.start()).await.unwrap();
    let run_a = done(&hub.engine(&run_a_id).unwrap()).await;
    assert_eq!(run_a.outcome, Some(SwarmOutcome::Complete));
    assert_eq!(
        agent.calls(),
        [
            "esclarecer-planejar-revisar/esclarecer",
            "esclarecer-planejar-revisar/planejar",
            "esclarecer-planejar-revisar/revisao-privacidade",
            "esclarecer-planejar-revisar/revisar",
        ]
    );

    // Novo plano no projeto B nasce sem a revisão de privacidade (3 chamadas).
    let mut plan_b = base_plan(2, Vec::new());
    plan_b.project_id = Some("proj-b".into());
    plan_b.project_name = Some("Projeto B".into());
    let resolved_b = resolved_routine_plan(
        &plan_b,
        &base,
        &hub.variants(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    hub.set_draft(Some(SwarmDraft::new(resolved_b)));
    let run_b_id = soon(hub.start()).await.unwrap();
    let run_b = done(&hub.engine(&run_b_id).unwrap()).await;
    assert_eq!(run_b.outcome, Some(SwarmOutcome::Complete));
    assert_eq!(agent.calls().len(), 7);
    assert_eq!(
        &agent.calls()[4..],
        [
            "esclarecer-planejar-revisar/esclarecer",
            "esclarecer-planejar-revisar/planejar",
            "esclarecer-planejar-revisar/revisar",
        ]
    );

    // Troca de projeto no rascunho recalcula pela mesma função única.
    let draft_a = resolved_routine_plan(
        &plan_a,
        &base,
        &hub.variants(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    assert_eq!(draft_a.tasks.len(), 4);
    hub.set_draft(Some(SwarmDraft::new(draft_a)));
    hub.set_project(Some(SwarmProject {
        id: "proj-b".into(),
        name: "Projeto B".into(),
    }));
    assert_eq!(hub.draft().unwrap().plan.tasks.len(), 3);
    hub.set_project(Some(SwarmProject {
        id: "proj-a".into(),
        name: "Projeto A".into(),
    }));
    assert_eq!(hub.draft().unwrap().plan.tasks.len(), 4);
}

#[tokio::test]
async fn s18_fix2_hub_start_refuses_conflict_and_stale_plan_with_zero_calls_but_allows_isolated() {
    let base = pilot_routine();
    let dir = tempfile::tempdir().unwrap();
    let agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(r#"{"escopo":"E","criterios":["C1"]}"#),
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });
    let hub = open_hub(dir.path(), &agent, "f2").await;

    let variant = privacy_review_variant(&base, "proj-a", None);
    assert!(matches!(
        hub.save_routine_variant(&base, variant, false, &BTreeMap::new(), Some(4))
            .await,
        RoutineVariantApplication::Applied { .. }
    ));

    // Plano do projeto A montado sem a variante salva válida -> hub.start recusa com 0 chamadas.
    let mut base_only_plan = base_plan(2, Vec::new());
    base_only_plan.project_id = Some("proj-a".into());
    let stale_plan = routine_plan(
        &base_only_plan,
        base.clone(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    hub.set_draft(Some(SwarmDraft::new(stale_plan.clone())));
    assert_eq!(soon(hub.start()).await, Err(SwarmStart::VariantOutdated));
    assert!(agent.calls().is_empty());

    // Base remove a âncora -> plano novo nasce com variant_conflict = true e hub.start recusa com 0 chamadas.
    let mut base_without_anchor = base.clone();
    base_without_anchor.version = 2;
    base_without_anchor.steps.retain(|s| s.id != "revisar");
    base_without_anchor.budget.max_calls = 2;
    let conflict_base = base_without_anchor.clone();
    hub.set_base_routine(move |id| (id == PILOT_ROUTINE_ID).then(|| conflict_base.clone()));

    let conflict_plan = resolved_routine_plan(
        &base_only_plan,
        &base_without_anchor,
        &hub.variants(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    assert!(conflict_plan.routine.as_ref().unwrap().variant_conflict);
    hub.set_draft(Some(SwarmDraft::new(conflict_plan.clone())));
    assert_eq!(soon(hub.start()).await, Err(SwarmStart::VariantConflict));
    assert!(agent.calls().is_empty());

    // Mesmo se um plano antigo tiver variant_conflict = false, hub.start ainda detecta o conflito e recusa com 0 chamadas.
    hub.set_draft(Some(SwarmDraft::new(stale_plan)));
    assert_eq!(soon(hub.start()).await, Err(SwarmStart::VariantConflict));
    assert!(agent.calls().is_empty());

    // Etapa isolada continua permitida mesmo com conflito (executa 1 chamada).
    let isolated = conflict_plan
        .with_isolated_routine_step(Some("esclarecer-planejar-revisar/esclarecer".into()));
    assert!(validate_plan(&isolated).is_empty());
    hub.set_draft(Some(SwarmDraft::new(isolated)));
    let iso_id = soon(hub.start()).await.unwrap();
    let iso_run = done(&hub.engine(&iso_id).unwrap()).await;
    assert_eq!(iso_run.outcome, Some(SwarmOutcome::Complete));
    assert_eq!(agent.calls(), ["esclarecer-planejar-revisar/esclarecer"]);
}

#[tokio::test]
async fn s18_fix3_privacy_review_prompt_checks_privacy_and_rejects_unjustified_exposure() {
    let base = pilot_routine();
    let variant = privacy_review_variant(&base, "proj-a", None);
    let RoutineVariantApplication::Applied { spec: composed, .. } =
        apply_routine_variant(&base, &variant, &BTreeMap::new(), Some(4))
    else {
        panic!("deveria aplicar");
    };
    let mut p = base_plan(1, Vec::new());
    p.project_id = Some("proj-a".into());
    let plan = routine_plan(
        &p,
        composed,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );

    let agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(r#"{"escopo":"E","criterios":["C1"]}"#),
        "esclarecer-planejar-revisar/planejar" => text(r#"{"plano":"P","etapas":["E1"]}"#),
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });
    let engine =
        SwarmEngine::start(services(&agent, &Arc::default()), Arc::new(|_| true), plan).unwrap();
    let run = done(&engine).await;
    assert_eq!(run.outcome, Some(SwarmOutcome::Complete));
    assert_eq!(agent.calls().len(), 4);

    let privacy_sys = &agent.systems("esclarecer-planejar-revisar/revisao-privacidade")[0];
    let generic_sys = &agent.systems("esclarecer-planejar-revisar/revisar")[0];
    assert_ne!(privacy_sys, generic_sys);
    for required in [
        "dados pessoais",
        "segredos e credenciais",
        "permissões",
        "coleta",
        "retenção",
        "compartilhamento",
        "reprove",
        "sem justificativa",
    ] {
        assert!(
            privacy_sys.contains(required),
            "prompt da revisão de privacidade deveria citar '{required}': {privacy_sys}"
        );
    }
    assert!(!generic_sys.contains("revisão de privacidade"));
}

#[tokio::test]
async fn s18_fix4_disk_failure_on_save_and_undo_changes_nothing() {
    struct ToggleFailStore {
        inner: SwarmFileStore,
        fail_save: AtomicBool,
    }
    impl SwarmStore for ToggleFailStore {
        fn load(&self) -> Result<SwarmLoad, crate::storage::StorageError> {
            self.inner.load()
        }
        fn save(&self, run: &SwarmRun) -> Result<(), crate::storage::StorageError> {
            self.inner.save(run)
        }
        fn delete(&self, id: &str) -> Result<(), crate::storage::StorageError> {
            self.inner.delete(id)
        }
        fn load_variants(&self) -> Result<Vec<RoutineVariant>, crate::storage::StorageError> {
            self.inner.load_variants()
        }
        fn save_variants(
            &self,
            variants: &[RoutineVariant],
        ) -> Result<(), crate::storage::StorageError> {
            if self.fail_save.load(Ordering::SeqCst) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "disco indisponível",
                )
                .into());
            }
            self.inner.save_variants(variants)
        }
    }

    let base = pilot_routine();
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(ToggleFailStore {
        inner: SwarmFileStore::new(dir.path()),
        fail_save: AtomicBool::new(true),
    });
    let agent = FakeAgent::new(|_, _| text("{}"));
    let hub = SwarmHub::new(services(&agent, &Arc::default()), store.clone());

    // Salvar com falha de disco é recusado e não altera a memória.
    let variant = privacy_review_variant(&base, "proj-a", None);
    let failed_save = hub
        .save_routine_variant(&base, variant.clone(), false, &BTreeMap::new(), Some(4))
        .await;
    assert_eq!(
        failed_save,
        RoutineVariantApplication::Rejected(vec![RoutineVariantError::StorageFailed])
    );
    assert!(hub.variants().is_empty());

    // Salva normalmente para depois falhar no desfazer.
    store.fail_save.store(false, Ordering::SeqCst);
    assert!(matches!(
        hub.save_routine_variant(&base, variant, false, &BTreeMap::new(), Some(4))
            .await,
        RoutineVariantApplication::Applied { .. }
    ));
    assert_eq!(hub.variants().len(), 1);

    // Desfazer com falha de disco falha e mantém a variante intacta na memória e no disco.
    store.fail_save.store(true, Ordering::SeqCst);
    assert!(
        hub.delete_routine_variant(&base.id, "proj-a")
            .await
            .is_err()
    );
    assert!(hub.routine_variant(&base.id, Some("proj-a")).is_some());
    assert_eq!(store.load_variants().unwrap().len(), 1);
}

#[tokio::test]
async fn s18_fix5_unreadable_or_future_variants_file_stays_intact_and_blocks_saves() {
    let base = pilot_routine();
    for (label, raw) in [
        ("corrompido", "{json-quebrado"),
        (
            "versao-futura",
            r#"{"schema":99,"variants":[{"future":true}]}"#,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("routine-variants.json");
        std::fs::write(&file, raw).unwrap();

        let agent = FakeAgent::new(|_, _| text("{}"));
        let hub = open_hub(dir.path(), &agent, "f5").await;
        assert!(
            hub.variants_unreadable(),
            "caso {label} deveria marcar variants_unreadable"
        );
        assert!(hub.variants().is_empty());

        let variant = privacy_review_variant(&base, "proj-a", None);
        let res = hub
            .save_routine_variant(&base, variant, false, &BTreeMap::new(), Some(4))
            .await;
        assert_eq!(
            res,
            RoutineVariantApplication::Rejected(vec![RoutineVariantError::VariantsUnreadable])
        );
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            raw,
            "caso {label}: arquivo precisa permanecer intacto"
        );

        let mut plan = base_plan(1, Vec::new());
        plan.project_id = Some("proj-a".into());
        let rplan = routine_plan(
            &plan,
            base.clone(),
            &seat(),
            BTreeMap::new(),
            BTreeMap::new(),
            None,
        );
        assert_eq!(
            routine_variant_ui_state(&rplan, &base, &hub.variants(), hub.variants_unreadable()),
            RoutineVariantUiState::Unreadable
        );
    }
}

#[test]
fn s18_fix6_project_key_uses_only_id_never_name_and_hides_without_id() {
    let base = pilot_routine();
    let variant = privacy_review_variant(&base, "proj-1", None);
    let variants = vec![variant];

    // Dois projetos com o mesmo nome mas IDs diferentes não dividem a variante.
    let mut p1 = base_plan(1, Vec::new());
    p1.project_id = Some("proj-1".into());
    p1.project_name = Some("Mesmo Nome".into());
    let mut p2 = base_plan(1, Vec::new());
    p2.project_id = Some("proj-2".into());
    p2.project_name = Some("Mesmo Nome".into());
    let mut no_id = base_plan(1, Vec::new());
    no_id.project_id = None;
    no_id.project_name = Some("proj-1".into());

    let r1 = resolved_routine_plan(
        &p1,
        &base,
        &variants,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    let r2 = resolved_routine_plan(
        &p2,
        &base,
        &variants,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    let r_no_id = resolved_routine_plan(
        &no_id,
        &base,
        &variants,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );

    assert_eq!(r1.tasks.len(), 4);
    assert_eq!(r2.tasks.len(), 3);
    assert_eq!(r_no_id.tasks.len(), 3);
    assert_eq!(routine_variant_project_id(&no_id), None);
    assert_eq!(
        routine_variant_ui_state(&r_no_id, &base, &variants, false),
        RoutineVariantUiState::Unavailable
    );
}

#[tokio::test]
async fn s18_fix7_private_mode_shows_active_state_from_plan_with_undo() {
    let base = pilot_routine();
    let dir = tempfile::tempdir().unwrap();
    let agent = FakeAgent::new(|_, _| text("{}"));
    let hub = open_hub(dir.path(), &agent, "f7").await;

    let mut base_p = base_plan(1, Vec::new());
    base_p.project_id = Some("proj-a".into());
    let plan = routine_plan(
        &base_p,
        base.clone(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    assert_eq!(
        routine_variant_ui_state(&plan, &base, &hub.variants(), false),
        RoutineVariantUiState::Offer
    );

    let variant = privacy_review_variant(&base, "proj-a", None);
    let RoutineVariantApplication::Applied { spec: composed, .. } = hub
        .save_routine_variant(&base, variant, true, &BTreeMap::new(), Some(4))
        .await
    else {
        panic!("deveria validar em modo privado");
    };
    assert!(hub.variants().is_empty());
    assert!(!dir.path().join("routine-variants.json").exists());

    // Depois de aplicar no modo privado, o estado vem do plano atual: Active(is_private_only = true), com Desfazer.
    let applied_plan = routine_plan(
        &base_p,
        composed,
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    assert_eq!(
        routine_variant_ui_state(&applied_plan, &base, &hub.variants(), false),
        RoutineVariantUiState::Active {
            is_private_only: true
        }
    );

    // Desfazer no modo privado volta ao plano base sem gravar arquivo.
    let undone_plan = routine_plan(
        &base_p,
        base.clone(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    assert_eq!(undone_plan.tasks.len(), 3);
    assert_eq!(
        routine_variant_ui_state(&undone_plan, &base, &hub.variants(), false),
        RoutineVariantUiState::Offer
    );
    assert!(!dir.path().join("routine-variants.json").exists());
}

#[tokio::test]
async fn s18_fix8_reapplied_variant_persists_new_version_and_digest_on_use_outside_private() {
    let base_v1 = pilot_routine();
    let mut base_v2 = base_v1.clone();
    base_v2.version = 2;
    let digest_v1 = routine_digest(&base_v1);
    let digest_v2 = routine_digest(&base_v2);
    assert_ne!(digest_v1, digest_v2);

    let dir = tempfile::tempdir().unwrap();
    let agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(r#"{"escopo":"E","criterios":["C1"]}"#),
        "esclarecer-planejar-revisar/planejar" => text(r#"{"plano":"P","etapas":["E1"]}"#),
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });
    let hub = open_hub(dir.path(), &agent, "f8").await;

    let variant = privacy_review_variant(&base_v1, "proj-a", None);
    assert!(matches!(
        hub.save_routine_variant(&base_v1, variant, false, &BTreeMap::new(), Some(4))
            .await,
        RoutineVariantApplication::Applied { .. }
    ));

    // Base evolui para v2 com âncora intacta -> Reapplied.
    let base_v2_lookup = base_v2.clone();
    hub.set_base_routine(move |id| (id == PILOT_ROUTINE_ID).then(|| base_v2_lookup.clone()));

    let mut p = base_plan(2, Vec::new());
    p.project_id = Some("proj-a".into());
    let plan_v2 = resolved_routine_plan(
        &p,
        &base_v2,
        &hub.variants(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );

    // Em modo privado: usa o plano, mas não grava versão/digest novos em disco.
    let mut private_draft = SwarmDraft::new(plan_v2.clone());
    private_draft.is_private = true;
    hub.set_draft(Some(private_draft));
    let priv_id = soon(hub.start()).await.unwrap();
    let _ = done(&hub.engine(&priv_id).unwrap()).await;
    let disk_after_priv =
        load_variants_from_file(&dir.path().join("routine-variants.json")).unwrap();
    assert_eq!(disk_after_priv[0].version, 1);
    assert_eq!(disk_after_priv[0].digest, digest_v1);

    // Fora do modo privado: ao usar o plano, grava versão e digest novos em disco.
    hub.set_draft(Some(SwarmDraft::new(plan_v2)));
    let normal_id = soon(hub.start()).await.unwrap();
    let _ = done(&hub.engine(&normal_id).unwrap()).await;
    let disk_after_normal =
        load_variants_from_file(&dir.path().join("routine-variants.json")).unwrap();
    assert_eq!(disk_after_normal[0].version, 2);
    assert_eq!(disk_after_normal[0].digest, digest_v2);
    assert_eq!(
        hub.routine_variant(&base_v1.id, Some("proj-a"))
            .unwrap()
            .version,
        2
    );
    assert_eq!(
        hub.routine_variant(&base_v1.id, Some("proj-a"))
            .unwrap()
            .digest,
        digest_v2
    );
}

#[tokio::test]
async fn variant_concurrency_parallel_saves_retain_all_projects() {
    struct GatedSaveStore {
        inner: SwarmFileStore,
        calls: AtomicUsize,
        entered: tokio::sync::Notify,
        release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }
    impl SwarmStore for GatedSaveStore {
        fn load(&self) -> Result<SwarmLoad, crate::storage::StorageError> {
            self.inner.load()
        }
        fn save(&self, run: &SwarmRun) -> Result<(), crate::storage::StorageError> {
            self.inner.save(run)
        }
        fn delete(&self, id: &str) -> Result<(), crate::storage::StorageError> {
            self.inner.delete(id)
        }
        fn load_variants(&self) -> Result<Vec<RoutineVariant>, crate::storage::StorageError> {
            self.inner.load_variants()
        }
        fn save_variants(
            &self,
            variants: &[RoutineVariant],
        ) -> Result<(), crate::storage::StorageError> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                self.entered.notify_one();
                if let Some(rx) = self.release.lock().unwrap().take() {
                    let _ = rx.recv();
                }
            }
            self.inner.save_variants(variants)
        }
    }

    let base = pilot_routine();
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let store = Arc::new(GatedSaveStore {
        inner: SwarmFileStore::new(dir.path()),
        calls: AtomicUsize::new(0),
        entered: tokio::sync::Notify::new(),
        release: Mutex::new(Some(rx)),
    });
    let agent = FakeAgent::new(|_, _| text("{}"));
    let hub = SwarmHub::new(services(&agent, &Arc::default()), store.clone());

    let hub_a = hub.clone();
    let base_a = base.clone();
    let task_a = tokio::spawn(async move {
        hub_a
            .save_routine_variant(
                &base_a,
                privacy_review_variant(&base_a, "proj-a", None),
                false,
                &BTreeMap::new(),
                Some(4),
            )
            .await
    });

    soon(store.entered.notified()).await;

    let hub_b = hub.clone();
    let base_b = base.clone();
    let task_b = tokio::spawn(async move {
        hub_b
            .save_routine_variant(
                &base_b,
                privacy_review_variant(&base_b, "proj-b", None),
                false,
                &BTreeMap::new(),
                Some(4),
            )
            .await
    });

    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        store.calls.load(Ordering::SeqCst),
        1,
        "segunda gravação precisa aguardar o mutex de variantes"
    );

    tx.send(()).unwrap();
    assert!(matches!(
        soon(task_a).await.unwrap(),
        RoutineVariantApplication::Applied { .. }
    ));
    assert!(matches!(
        soon(task_b).await.unwrap(),
        RoutineVariantApplication::Applied { .. }
    ));

    assert!(hub.routine_variant(&base.id, Some("proj-a")).is_some());
    assert!(hub.routine_variant(&base.id, Some("proj-b")).is_some());
    let on_disk = store.load_variants().unwrap();
    assert_eq!(on_disk.len(), 2);
    assert!(on_disk.iter().any(|v| v.project == "proj-a"));
    assert!(on_disk.iter().any(|v| v.project == "proj-b"));
}

#[tokio::test]
async fn variant_concurrency_save_versus_delete_preserves_other_project() {
    struct GatedDeleteSaveStore {
        inner: SwarmFileStore,
        pause_next: AtomicBool,
        save_calls: AtomicUsize,
        entered: tokio::sync::Notify,
        release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }
    impl SwarmStore for GatedDeleteSaveStore {
        fn load(&self) -> Result<SwarmLoad, crate::storage::StorageError> {
            self.inner.load()
        }
        fn save(&self, run: &SwarmRun) -> Result<(), crate::storage::StorageError> {
            self.inner.save(run)
        }
        fn delete(&self, id: &str) -> Result<(), crate::storage::StorageError> {
            self.inner.delete(id)
        }
        fn load_variants(&self) -> Result<Vec<RoutineVariant>, crate::storage::StorageError> {
            self.inner.load_variants()
        }
        fn save_variants(
            &self,
            variants: &[RoutineVariant],
        ) -> Result<(), crate::storage::StorageError> {
            self.save_calls.fetch_add(1, Ordering::SeqCst);
            if self.pause_next.swap(false, Ordering::SeqCst) {
                self.entered.notify_one();
                if let Some(rx) = self.release.lock().unwrap().take() {
                    let _ = rx.recv();
                }
            }
            self.inner.save_variants(variants)
        }
    }

    let base = pilot_routine();
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let store = Arc::new(GatedDeleteSaveStore {
        inner: SwarmFileStore::new(dir.path()),
        pause_next: AtomicBool::new(false),
        save_calls: AtomicUsize::new(0),
        entered: tokio::sync::Notify::new(),
        release: Mutex::new(Some(rx)),
    });
    let agent = FakeAgent::new(|_, _| text("{}"));
    let hub = SwarmHub::new(services(&agent, &Arc::default()), store.clone());

    assert!(matches!(
        hub.save_routine_variant(
            &base,
            privacy_review_variant(&base, "proj-a", None),
            false,
            &BTreeMap::new(),
            Some(4),
        )
        .await,
        RoutineVariantApplication::Applied { .. }
    ));

    store.pause_next.store(true, Ordering::SeqCst);
    let hub_del = hub.clone();
    let routine_id = base.id.clone();
    let del_task =
        tokio::spawn(async move { hub_del.delete_routine_variant(&routine_id, "proj-a").await });

    soon(store.entered.notified()).await;

    let hub_save = hub.clone();
    let base_b = base.clone();
    let save_task = tokio::spawn(async move {
        hub_save
            .save_routine_variant(
                &base_b,
                privacy_review_variant(&base_b, "proj-b", None),
                false,
                &BTreeMap::new(),
                Some(4),
            )
            .await
    });

    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert_eq!(store.save_calls.load(Ordering::SeqCst), 2);

    tx.send(()).unwrap();
    soon(del_task).await.unwrap().unwrap();
    assert!(matches!(
        soon(save_task).await.unwrap(),
        RoutineVariantApplication::Applied { .. }
    ));

    assert!(hub.routine_variant(&base.id, Some("proj-a")).is_none());
    assert!(hub.routine_variant(&base.id, Some("proj-b")).is_some());
    let on_disk = store.load_variants().unwrap();
    assert_eq!(on_disk.len(), 1);
    assert_eq!(on_disk[0].project, "proj-b");
}

#[tokio::test]
async fn variant_concurrency_save_before_and_during_restore_preserves_all_variants() {
    struct GatedRestoreStore {
        inner: SwarmFileStore,
        pause_load: AtomicBool,
        entered: tokio::sync::Notify,
        release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }
    impl SwarmStore for GatedRestoreStore {
        fn load(&self) -> Result<SwarmLoad, crate::storage::StorageError> {
            self.inner.load()
        }
        fn save(&self, run: &SwarmRun) -> Result<(), crate::storage::StorageError> {
            self.inner.save(run)
        }
        fn delete(&self, id: &str) -> Result<(), crate::storage::StorageError> {
            self.inner.delete(id)
        }
        fn load_variants(&self) -> Result<Vec<RoutineVariant>, crate::storage::StorageError> {
            if self.pause_load.swap(false, Ordering::SeqCst) {
                self.entered.notify_one();
                if let Some(rx) = self.release.lock().unwrap().take() {
                    let _ = rx.recv();
                }
            }
            self.inner.load_variants()
        }
        fn save_variants(
            &self,
            variants: &[RoutineVariant],
        ) -> Result<(), crate::storage::StorageError> {
            self.inner.save_variants(variants)
        }
    }

    let base = pilot_routine();
    let agent = FakeAgent::new(|_, _| text("{}"));

    // Caso A: salvar antes de restore() preserva o que já estava em disco e sobrevive ao restore().
    let dir_a = tempfile::tempdir().unwrap();
    let seed_store = SwarmFileStore::new(dir_a.path());
    let mut disk_variant = privacy_review_variant(&base, "proj-disk", None);
    disk_variant.version = base.version;
    disk_variant.digest = routine_digest(&base);
    seed_store.save_variants(&[disk_variant]).unwrap();

    let hub_a = SwarmHub::new(
        services(&agent, &Arc::default()),
        Arc::new(SwarmFileStore::new(dir_a.path())),
    );
    assert!(matches!(
        hub_a
            .save_routine_variant(
                &base,
                privacy_review_variant(&base, "proj-before", None),
                false,
                &BTreeMap::new(),
                Some(4),
            )
            .await,
        RoutineVariantApplication::Applied { .. }
    ));
    assert!(hub_a.routine_variant(&base.id, Some("proj-disk")).is_some());
    assert!(
        hub_a
            .routine_variant(&base.id, Some("proj-before"))
            .is_some()
    );
    hub_a.restore(0).await.unwrap();
    assert!(hub_a.routine_variant(&base.id, Some("proj-disk")).is_some());
    assert!(
        hub_a
            .routine_variant(&base.id, Some("proj-before"))
            .is_some()
    );
    assert_eq!(seed_store.load_variants().unwrap().len(), 2);

    // Caso B: salvar enquanto restore() carrega variantes do disco não é sobrescrito pelo restore().
    let dir_b = tempfile::tempdir().unwrap();
    let seed_b = SwarmFileStore::new(dir_b.path());
    let mut disk_b = privacy_review_variant(&base, "proj-disk", None);
    disk_b.version = base.version;
    disk_b.digest = routine_digest(&base);
    seed_b.save_variants(&[disk_b]).unwrap();

    let (tx, rx) = std::sync::mpsc::channel();
    let gated_store = Arc::new(GatedRestoreStore {
        inner: SwarmFileStore::new(dir_b.path()),
        pause_load: AtomicBool::new(true),
        entered: tokio::sync::Notify::new(),
        release: Mutex::new(Some(rx)),
    });
    let hub_b = SwarmHub::new(services(&agent, &Arc::default()), gated_store.clone());

    let hub_restore = hub_b.clone();
    let restore_task = tokio::spawn(async move { hub_restore.restore(0).await });
    soon(gated_store.entered.notified()).await;

    let hub_save = hub_b.clone();
    let base_during = base.clone();
    let save_task = tokio::spawn(async move {
        hub_save
            .save_routine_variant(
                &base_during,
                privacy_review_variant(&base_during, "proj-during", None),
                false,
                &BTreeMap::new(),
                Some(4),
            )
            .await
    });

    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    tx.send(()).unwrap();
    soon(restore_task).await.unwrap().unwrap();
    assert!(matches!(
        soon(save_task).await.unwrap(),
        RoutineVariantApplication::Applied { .. }
    ));

    assert!(hub_b.routine_variant(&base.id, Some("proj-disk")).is_some());
    assert!(
        hub_b
            .routine_variant(&base.id, Some("proj-during"))
            .is_some()
    );
    let on_disk_b = gated_store.load_variants().unwrap();
    assert_eq!(on_disk_b.len(), 2);
    assert!(on_disk_b.iter().any(|v| v.project == "proj-disk"));
    assert!(on_disk_b.iter().any(|v| v.project == "proj-during"));
}

#[tokio::test]
async fn variant_concurrency_delete_during_start_prevents_reapplied_resurrection() {
    struct GatedAccess {
        entered: tokio::sync::Notify,
        release: tokio::sync::Notify,
    }
    impl SwarmAccess for GatedAccess {
        fn is_usable(&self, _account: &AccountRef) -> bool {
            true
        }
        fn check_sources<'a>(
            &'a self,
            _ids: &'a [String],
        ) -> crate::fallback::BoxFuture<'a, SourceCheck> {
            Box::pin(async move {
                self.entered.notify_one();
                self.release.notified().await;
                SourceCheck::Ok
            })
        }
    }

    let base_v1 = pilot_routine();
    let mut base_v2 = base_v1.clone();
    base_v2.version = 2;

    let dir = tempfile::tempdir().unwrap();
    let agent = FakeAgent::new(|id, _| match id {
        "esclarecer-planejar-revisar/esclarecer" => text(r#"{"escopo":"E","criterios":["C1"]}"#),
        "esclarecer-planejar-revisar/planejar" => text(r#"{"plano":"P","etapas":["E1"]}"#),
        _ => text(r#"{"parecer":"approve","pendencias":[]}"#),
    });
    let access = Arc::new(GatedAccess {
        entered: tokio::sync::Notify::new(),
        release: tokio::sync::Notify::new(),
    });
    let mut svc = services(&agent, &Arc::default());
    svc.access = access.clone();
    let store = Arc::new(SwarmFileStore::new(dir.path()));
    let hub = SwarmHub::new(svc, store.clone());
    hub.restore(0).await.unwrap();

    assert!(matches!(
        hub.save_routine_variant(
            &base_v1,
            privacy_review_variant(&base_v1, "proj-a", None),
            false,
            &BTreeMap::new(),
            Some(4),
        )
        .await,
        RoutineVariantApplication::Applied { .. }
    ));

    let base_v2_lookup = base_v2.clone();
    hub.set_base_routine(move |id| (id == PILOT_ROUTINE_ID).then(|| base_v2_lookup.clone()));

    let mut p = base_plan(
        2,
        vec![SwarmContext {
            id: "fonte-1".into(),
            name: "Nota".into(),
            text: "Contexto".into(),
        }],
    );
    p.project_id = Some("proj-a".into());
    let plan_v2 = resolved_routine_plan(
        &p,
        &base_v2,
        &hub.variants(),
        &seat(),
        BTreeMap::new(),
        BTreeMap::new(),
        None,
    );
    hub.set_draft(Some(SwarmDraft::new(plan_v2)));

    let hub_start = hub.clone();
    let start_task = tokio::spawn(async move { hub_start.start().await });

    // Aguarda start_draft resolver a variante reaplicada e pausar em check_sources.
    soon(access.entered.notified()).await;

    // Apaga a variante enquanto o início da execução ainda está em andamento.
    hub.delete_routine_variant(&base_v1.id, "proj-a")
        .await
        .unwrap();
    assert!(hub.routine_variant(&base_v1.id, Some("proj-a")).is_none());

    // Libera start_draft para finalizar e tentar persistir a variante reaplicada.
    access.release.notify_one();
    let run_id = soon(start_task).await.unwrap().unwrap();
    let _ = done(&hub.engine(&run_id).unwrap()).await;

    assert!(
        hub.routine_variant(&base_v1.id, Some("proj-a")).is_none(),
        "variante apagada não pode ressuscitar na memória"
    );
    assert!(
        store.load_variants().unwrap().is_empty(),
        "variante apagada não pode ressuscitar no disco"
    );
}

#[tokio::test]
async fn variant_concurrency_delete_on_unreadable_sets_flag_and_keeps_disk_intact() {
    let base = pilot_routine();
    let agent = FakeAgent::new(|_, _| text("{}"));

    // Caso A: arquivo já ilegível antes de restore().
    let dir_a = tempfile::tempdir().unwrap();
    let file_a = dir_a.path().join("routine-variants.json");
    let raw_corrupt = "{json-corrompido";
    std::fs::write(&file_a, raw_corrupt).unwrap();

    let hub_a = SwarmHub::new(
        services(&agent, &Arc::default()),
        Arc::new(SwarmFileStore::new(dir_a.path())),
    );
    assert!(
        hub_a
            .delete_routine_variant(&base.id, "proj-a")
            .await
            .is_err()
    );
    assert!(hub_a.variants_unreadable());
    assert_eq!(std::fs::read_to_string(&file_a).unwrap(), raw_corrupt);

    // Caso B: variante carregada em memória e disco substituído por versão futura antes do delete().
    let dir_b = tempfile::tempdir().unwrap();
    let file_b = dir_b.path().join("routine-variants.json");
    let hub_b = open_hub(dir_b.path(), &agent, "del-unreadable").await;
    assert!(matches!(
        hub_b
            .save_routine_variant(
                &base,
                privacy_review_variant(&base, "proj-a", None),
                false,
                &BTreeMap::new(),
                Some(4),
            )
            .await,
        RoutineVariantApplication::Applied { .. }
    ));
    assert!(!hub_b.variants_unreadable());

    let raw_future = r#"{"schema":99,"variants":[{"future":true}]}"#;
    std::fs::write(&file_b, raw_future).unwrap();

    assert!(
        hub_b
            .delete_routine_variant(&base.id, "proj-a")
            .await
            .is_err()
    );
    assert!(hub_b.variants_unreadable());
    assert_eq!(std::fs::read_to_string(&file_b).unwrap(), raw_future);
}
