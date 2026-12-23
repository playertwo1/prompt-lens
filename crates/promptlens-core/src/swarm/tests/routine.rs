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
    let cases: [(&str, ErrorCheck); 5] = [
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

    let isolated =
        full.with_isolated_routine_step(Some("esclarecer-planejar-revisar/planejar".into()));
    assert_eq!(estimate_calls(&isolated), 1);
    assert_eq!(isolated.tasks.len(), 1);
    assert_eq!(isolated.tasks[0].id, "esclarecer-planejar-revisar/planejar");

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
