//! Os quatro modos, cota, falhas, pausa, retomada e resultado desconhecido.

use super::super::codec::{decode_run, encode_run};
use super::*;
use SwarmMode::*;
use SwarmOutcome::{Complete, NeedsInput, Partial};
use SwarmRole::*;
use SwarmTaskStatus as S;

fn offline() -> Reply {
    Reply::Fail(SwarmCallError::Offline)
}

fn flag(value: bool) -> (Arc<AtomicBool>, impl Fn() -> bool + Send + Sync + 'static) {
    let shared = Arc::new(AtomicBool::new(value));
    let read = shared.clone();
    (shared, move || read.load(Ordering::SeqCst))
}

/// Guarda o JSON de cada gravação, como o disco faria.
fn recorder() -> (Arc<Mutex<Vec<serde_json::Value>>>, Persist) {
    let saved: Arc<Mutex<Vec<serde_json::Value>>> = Arc::default();
    let log = saved.clone();
    let persist: Persist = Arc::new(move |run| {
        log.lock().unwrap().push(encode_run(run).unwrap());
        true
    });
    (saved, persist)
}

/// O que sobra no disco quando o app morre agora.
fn after_crash(saved: &Mutex<Vec<serde_json::Value>>) -> SwarmRun {
    decode_run(saved.lock().unwrap().last().unwrap())
        .ok()
        .unwrap()
}

fn restore(agent: &Arc<FakeAgent>, run: SwarmRun) -> SwarmEngine {
    let mut services = services(agent, &Arc::default());
    let ids = AtomicUsize::new(0);
    services.ids = Arc::new(move || format!("m{}", ids.fetch_add(1, Ordering::SeqCst)));
    SwarmEngine::restore(services, memory(), run)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_really_runs_two_at_once_and_queues_the_third() {
    let gate = Arc::new(Semaphore::new(0));
    let held = gate.clone();
    let agent = FakeAgent::new(move |id, _| Reply::After(held.clone(), format!("Saída {id}")));
    let tasks = ["A", "B", "C"].map(|id| task(id, Worker, &[])).to_vec();
    let engine = start(&agent, plan(Parallel, (5, 2, 1), tasks));
    agent.wait_calls(2).await;
    assert_eq!(agent.active.load(Ordering::SeqCst), 2);
    assert_eq!(agent.calls().len(), 2);
    assert_eq!(status(&engine.run(), "C"), S::Pending);

    gate.add_permits(1);
    agent.wait_calls(3).await;
    gate.add_permits(1);
    gate.add_permits(1);
    let run = done(&engine).await;
    assert_eq!((run.outcome, run.calls_spent), (Some(Complete), 3));
    assert_eq!(agent.peak.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn completion_order_does_not_change_integration_order_and_verifier_flags_a_gap() {
    let gate = Arc::new(Semaphore::new(0));
    let late = gate.clone();
    let agent = FakeAgent::new(move |id, _| match id {
        "A" => Reply::After(late.clone(), "CONTEUDO_A".into()),
        "B" => text("CONTEUDO_B"),
        "C" => text("INTEGRADO_AB"),
        _ => text(r#"{"verdict":"reject","objections":["Falta risco operacional"]}"#),
    });
    let tasks = vec![
        task("A", Worker, &[]),
        task("B", Worker, &[]),
        task("C", Integrator, &["A", "B"]),
        task("V", Verifier, &["C"]),
    ];
    let engine = start(&agent, plan(Parallel, (6, 2, 1), tasks));
    until(&engine, |run| status(run, "B") == S::Completed).await;
    gate.add_permits(1);
    let run = done(&engine).await;

    let prompt = &agent.messages("C")[0];
    assert!(prompt.find("CONTEUDO_A").unwrap() < prompt.find("CONTEUDO_B").unwrap());
    assert!(prompt.contains("<<<DADO_INICIO"));
    assert_eq!(run.outcome, Some(Partial));
    assert!(
        run.open_objections()
            .any(|o| o.message == "Falta risco operacional")
    );
}

#[tokio::test]
async fn boost_rejects_the_first_candidate_and_approves_the_fix() {
    let agent = FakeAgent::new(|id, n| match (id, n) {
        ("CAND", 1) => text("Solução v1"),
        ("CAND", _) => text("Solução v2 corrigida"),
        ("DESAF", 1) => text(r#"{"verdict":"reject","objections":["Falha com lista vazia"]}"#),
        _ => text(APPROVE),
    });
    let tasks = vec![
        task("CAND", Candidate, &[]),
        task("DESAF", Challenger, &[]),
        task("VERIF", Verifier, &[]),
    ];
    let run = done(&start(&agent, plan(Boost, (6, 1, 3), tasks))).await;
    assert_eq!(agent.calls(), ["CAND", "DESAF", "CAND", "DESAF", "VERIF"]);
    assert!(agent.messages("CAND")[1].contains("Falha com lista vazia"));
    assert_eq!(run.outcome, Some(Complete));
    assert_eq!(run.final_summary.as_deref(), Some("Solução v2 corrigida"));
    // O parecer da v1 caiu quando a v2 foi produzida.
    assert!(
        run.reviews
            .iter()
            .all(|r| r.invalidated == (r.target_artifact_version == 1))
    );
}

#[tokio::test]
async fn boost_without_progress_ends_partial_with_open_objections() {
    let agent = FakeAgent::new(|id, _| {
        text(if id == "CAND" {
            "Resposta idêntica"
        } else {
            REJECT
        })
    });
    let tasks = vec![task("CAND", Candidate, &[]), task("DESAF", Challenger, &[])];
    let run = done(&start(&agent, plan(Boost, (8, 1, 3), tasks))).await;
    assert_eq!(run.outcome, Some(Partial));
    assert_eq!(agent.count("DESAF"), 1);
    assert!(run.open_objections().any(|o| o.message == "falta X"));
}

#[tokio::test]
async fn teamwork_refuses_a_stale_review_and_only_advances_after_acceptance() {
    let agent = FakeAgent::new(|id, n| match (id, n) {
        // Parecer sobre a versão 0 nunca libera a versão 1.
        ("REV", 1) => text(r#"{"verdict":"approve","artifactVersion":0}"#),
        ("REV", 2) => text(r#"{"verdict":"approve","artifactVersion":2}"#),
        ("REV", _) => text(r#"{"verdict":"approve","artifactVersion":1}"#),
        _ => text(format!("Entrega {id} v{n}")),
    });
    let tasks = vec![
        task("M1", Executor, &[]),
        task("M2", Executor, &["M1"]),
        task("REV", Reviewer, &[]),
    ];
    let run = done(&start(&agent, plan(Teamwork, (10, 1, 3), tasks))).await;
    assert_eq!(agent.calls(), ["M1", "REV", "M1", "REV", "M2", "REV"]);
    assert_eq!(run.outcome, Some(Complete));
    assert!(run.reviews[0].invalidated);
}

#[tokio::test]
async fn debate_tie_asks_the_person_and_keeps_the_minority() {
    let agent = FakeAgent::new(|id, _| {
        text(match id {
            "ARB" => {
                r#"{"verdict":"tie","question":"Qual o volume?","minority":["JSON reduz migrações"],"summary":"Empate técnico."}"#
            }
            _ => "Hipótese",
        })
    });
    let tasks = vec![
        task("H1", Debater, &[]),
        task("H2", Debater, &[]),
        task("ARB", Arbiter, &[]),
    ];
    let run = done(&start(&agent, plan(Debate, (8, 2, 1), tasks))).await;
    assert_eq!(run.outcome, Some(NeedsInput));
    assert_eq!(run.pending_question.as_deref(), Some("Qual o volume?"));
    assert_eq!(run.minority_arguments, ["JSON reduz migrações"]);
    assert_eq!(run.final_summary.as_deref(), Some("Empate técnico."));
}

#[tokio::test]
async fn only_debate_asks_the_person() {
    let agent = FakeAgent::new(|id, n| {
        if id == "t0" {
            text(format!("texto {n}"))
        } else {
            text(r#"{"verdict":"needs_input","question":"Qual prazo?"}"#)
        }
    });
    let run = done(&start(&agent, crew(Boost))).await;
    assert_eq!(run.outcome, Some(Partial));
    assert_eq!(run.pending_question, None);
    assert!(run.open_objections().any(|o| o.message == "Qual prazo?"));
}

#[tokio::test]
async fn a_failed_branch_blocks_its_dependents_and_retry_spares_the_rest() {
    let (fail, failing) = flag(true);
    let agent = FakeAgent::new(move |id, _| {
        if id == "B" && failing() {
            offline()
        } else {
            text(format!("OK {id}"))
        }
    });
    let tasks = vec![
        task("A", Worker, &[]),
        task("B", Worker, &[]),
        task("C", Integrator, &["A", "B"]),
    ];
    let engine = start(&agent, plan(Parallel, (6, 2, 1), tasks));
    let run = done(&engine).await;
    assert_eq!(
        ["A", "B", "C"].map(|id| status(&run, id)),
        [S::Completed, S::Failed, S::Blocked]
    );
    assert_eq!(run.outcome, Some(Partial));
    assert_eq!(
        run.task("B").unwrap().last_failure.as_deref(),
        Some("offline")
    );
    assert!(!engine.retry("A"));

    fail.store(false, Ordering::SeqCst);
    assert!(engine.retry("B"));
    assert_eq!(done(&engine).await.outcome, Some(Complete));
    assert_eq!(["A", "B", "C"].map(|id| agent.count(id)), [1, 2, 1]);
}

#[tokio::test]
async fn cancelling_ends_the_calls_in_progress_and_ignores_the_late_answer() {
    let agent = FakeAgent::new(|_, _| Reply::Hang("Parcial"));
    let tasks = vec![task("A", Worker, &[]), task("B", Worker, &[])];
    let engine = start(&agent, plan(Parallel, (4, 2, 1), tasks));
    until(&engine, |run| {
        run.tasks.iter().all(|t| t.partial_text == "Parcial")
    })
    .await;
    assert_eq!(agent.active.load(Ordering::SeqCst), 2);
    assert!(engine.cancel());
    // As duas chamadas recebem o cancelamento e terminam.
    soon(async {
        while agent.active.load(Ordering::SeqCst) > 0 {
            tokio::task::yield_now().await;
        }
    })
    .await;
    engine.flush().await;
    let run = engine.run();
    assert_eq!(
        (run.status, status(&run, "A")),
        (S::Cancelled, S::Cancelled)
    );
    assert!(run.artifacts.is_empty());
    assert_eq!(agent.calls().len(), 2);
}

#[tokio::test]
async fn a_call_that_ignores_cancellation_is_dropped() {
    let agent = FakeAgent::new(|_, _| Reply::Stuck);
    let engine = start(
        &agent,
        plan(Parallel, (1, 1, 1), vec![task("A", Worker, &[])]),
    );
    agent.wait_calls(1).await;
    engine.cancel();
    // Vencida a tolerância de encerramento, a chamada é derrubada.
    soon(async {
        while agent.active.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
}

#[tokio::test]
async fn after_a_crash_the_call_is_uncertain_and_repeats_only_on_request() {
    let (saved, persist) = recorder();
    let agent = FakeAgent::new(|id, _| {
        if id == "A" {
            text("Feito A")
        } else {
            Reply::Hang("")
        }
    });
    let tasks = vec![task("A", Worker, &[]), task("B", Worker, &[])];
    let services = services(&agent, &Arc::default());
    let engine = SwarmEngine::start(services, persist, plan(Parallel, (4, 2, 1), tasks)).unwrap();
    agent.wait_calls(2).await;
    until(&engine, |run| status(run, "A") == S::Completed).await;
    engine.flush().await;
    let crashed = after_crash(&saved);
    assert_eq!(crashed.status, S::Interrupted);
    assert_eq!(status(&crashed, "B"), S::Uncertain);

    let agent = FakeAgent::new(|_, _| text("Feito B"));
    let engine = restore(&agent, crashed);
    assert!(engine.resume());
    assert_eq!(done(&engine).await.status, S::Uncertain);
    assert!(agent.calls().is_empty());
    assert!(engine.retry("B"));
    assert_eq!(done(&engine).await.outcome, Some(Complete));
    assert_eq!(agent.calls(), ["B"]);
}

#[tokio::test]
async fn the_call_limit_stops_new_calls() {
    let agent = FakeAgent::new(|_, _| text("OK"));
    let tasks = vec![task("A", Worker, &[]), task("B", Worker, &[])];
    let run = done(&start(&agent, plan(Parallel, (1, 1, 1), tasks))).await;
    assert_eq!(agent.calls(), ["A"]);
    assert_eq!((run.calls_spent, run.outcome), (1, Some(Partial)));
    assert_eq!(status(&run, "B"), S::Pending);
}

#[tokio::test]
async fn without_saving_nothing_is_sent() {
    let agent = FakeAgent::new(|_, _| text("nunca"));
    let one = plan(Parallel, (2, 1, 1), vec![task("A", Worker, &[])]);
    let services = services(&agent, &Arc::default());
    let engine = SwarmEngine::start(services, Arc::new(|_| false), one).unwrap();
    let run = done(&engine).await;
    assert!(agent.calls().is_empty());
    assert_eq!((run.calls_spent, status(&run, "A")), (0, S::Failed));
    let failure = run.task("A").unwrap().last_failure.as_deref();
    assert_eq!(failure, Some("storage_unavailable"));
}

#[tokio::test]
async fn unknown_outcome_and_a_crashed_agent_are_uncertain_and_never_repeat_alone() {
    let agent = FakeAgent::new(|id, _| match id {
        "A" => Reply::Fail(SwarmCallError::OutcomeUnknown),
        _ => Reply::Panic,
    });
    let tasks = vec![task("A", Worker, &[]), task("B", Worker, &[])];
    let engine = start(&agent, plan(Parallel, (4, 2, 1), tasks));
    let run = done(&engine).await;
    assert_eq!((run.status, run.outcome), (S::Uncertain, Some(Partial)));
    assert_eq!(["A", "B"].map(|id| status(&run, id)), [S::Uncertain; 2]);
    assert!(!engine.resume());
    assert_eq!(agent.sorted(), ["A", "B"]);
}

#[tokio::test]
async fn boost_killed_while_verifying_resumes_without_redoing_the_rest() {
    let (saved, persist) = recorder();
    let agent = FakeAgent::new(|id, n| match id {
        "CAND" => text(format!("versão {n}")),
        "DES" => text(if n == 1 { REJECT } else { APPROVE }),
        _ => Reply::Hang(""),
    });
    let tasks = vec![
        task("CAND", Candidate, &[]),
        task("DES", Challenger, &[]),
        task("VER", Verifier, &[]),
    ];
    let services = services(&agent, &Arc::default());
    let _engine = SwarmEngine::start(services, persist, plan(Boost, (9, 2, 3), tasks)).unwrap();
    agent.wait_calls(5).await;
    assert_eq!(agent.calls(), ["CAND", "DES", "CAND", "DES", "VER"]);

    let agent = FakeAgent::new(|_, _| text(APPROVE));
    let engine = restore(&agent, after_crash(&saved));
    assert!(engine.retry("VER"));
    let run = done(&engine).await;
    assert_eq!(agent.calls(), ["VER"]);
    assert_eq!(run.outcome, Some(Complete));
    assert_eq!(run.final_summary.as_deref(), Some("versão 2"));
    assert_eq!(run.reviews.len(), 3);
    // A chamada perdida na queda também conta no teto.
    assert_eq!(run.calls_spent, 6);
}

#[tokio::test]
async fn teamwork_killed_while_reviewing_does_not_redo_the_executor() {
    let (saved, persist) = recorder();
    let agent = FakeAgent::new(|id, _| {
        if id == "EXE" {
            text("artefato")
        } else {
            Reply::Hang("")
        }
    });
    let tasks = vec![task("EXE", Executor, &[]), task("REV", Reviewer, &[])];
    let services = services(&agent, &Arc::default());
    let _engine = SwarmEngine::start(services, persist, plan(Teamwork, (9, 2, 3), tasks)).unwrap();
    agent.wait_calls(2).await;
    let agent = FakeAgent::new(|_, _| text(APPROVE));
    let engine = restore(&agent, after_crash(&saved));
    assert!(engine.retry("REV"));
    assert_eq!(done(&engine).await.outcome, Some(Complete));
    assert_eq!(agent.calls(), ["REV"]);
}

#[tokio::test]
async fn answering_asks_only_the_arbiter_again_and_fits_the_default_limit() {
    let agent = FakeAgent::new(|id, n| match (id, n) {
        ("t2", 1) => text(r#"{"verdict":"tie","question":"Prazo ou custo?"}"#),
        ("t2", _) => text(APPROVE),
        _ => text(format!("tese {id}")),
    });
    let debate = crew(Debate);
    let estimate = estimate_calls(&debate);
    let engine = start(&agent, debate);
    let run = done(&engine).await;
    assert_eq!(run.pending_question.as_deref(), Some("Prazo ou custo?"));
    assert_eq!(run.calls_spent, estimate);
    assert!(!engine.answer("  "));
    assert!(engine.answer("Prazo"));
    let run = done(&engine).await;
    assert_eq!(agent.count("t2"), 2);
    assert!(agent.messages("t2")[1].ends_with("- Prazo\n"));
    assert_eq!(run.calls_spent, estimate + 1);
    assert_eq!(run.plan.budget.max_calls, estimate + 1);
    assert_eq!(run.outcome, Some(Complete));
    assert_eq!(run.owner_answers, ["Prazo"]);
    assert!(!engine.answer("de novo"));
}

#[tokio::test]
async fn a_second_retry_while_running_does_not_open_another_script() {
    let agent = FakeAgent::new(|_, _| Reply::Panic);
    let tasks = vec![task("CAND", Candidate, &[]), task("DES", Challenger, &[])];
    let engine = start(&agent, plan(Boost, (9, 2, 3), tasks));
    assert_eq!(done(&engine).await.status, S::Uncertain);
    assert!(engine.retry("CAND"));
    assert!(!engine.retry("CAND"));
    done(&engine).await;
    assert_eq!(agent.calls().len(), 2);
}

#[tokio::test]
async fn pausing_and_resuming_never_exceeds_the_limit() {
    let agent = FakeAgent::new(|_, _| Reply::Hang(""));
    let engine = start(
        &agent,
        plan(Parallel, (2, 2, 3), vec![task("A", Worker, &[])]),
    );
    for calls in 1..=2 {
        agent.wait_calls(calls).await;
        assert!(engine.pause());
        assert!(engine.run().paused);
        assert!(engine.resume());
    }
    assert_eq!(done(&engine).await.outcome, Some(Partial));
    assert_eq!(agent.calls().len(), 2);
}

#[tokio::test]
async fn debate_with_a_failed_hypothesis_stops_before_the_critiques() {
    let (fail, failing) = flag(true);
    let agent = FakeAgent::new(move |id, _| match id {
        "t0" if failing() => offline(),
        "t2" => text(APPROVE),
        _ => text(format!("tese {id}")),
    });
    let engine = start(&agent, crew(Debate));
    let run = done(&engine).await;
    assert_eq!(agent.sorted(), ["t0", "t1"]);
    assert_eq!(
        (status(&run, "t0"), status(&run, "t2")),
        (S::Failed, S::Blocked)
    );
    assert_eq!(run.outcome, Some(Partial));
    fail.store(false, Ordering::SeqCst);
    assert!(engine.retry("t0"));
    assert_eq!(done(&engine).await.outcome, Some(Complete));
    assert_eq!(agent.sorted(), ["t0", "t0", "t0", "t1", "t1", "t2"]);
}

#[tokio::test]
async fn debate_of_three_repeats_only_the_requested_hypothesis() {
    let (fail, failing) = flag(true);
    let agent = FakeAgent::new(move |id, _| match id {
        "a" | "b" if failing() => offline(),
        "arb" => text(APPROVE),
        _ => text(format!("tese {id}")),
    });
    let mut debate = plan(
        Debate,
        (1, 2, 2),
        vec![
            task("a", Debater, &[]),
            task("b", Debater, &[]),
            task("c", Debater, &[]),
            task("arb", Arbiter, &["a", "b", "c"]),
        ],
    );
    debate.budget.max_calls = estimate_calls(&debate);
    let engine = start(&agent, debate);
    done(&engine).await;
    fail.store(false, Ordering::SeqCst);
    let before = agent.calls().len();

    assert!(engine.retry("a"));
    let run = done(&engine).await;
    // B também falhou e não foi pedido: não volta sozinho e segura o árbitro.
    assert_eq!(agent.calls()[before..], ["a"]);
    assert_eq!(
        (status(&run, "b"), status(&run, "arb")),
        (S::Failed, S::Blocked)
    );
    assert!(engine.retry("b"));
    assert_eq!(done(&engine).await.outcome, Some(Complete));
    let mut calls = agent.calls()[before..].to_vec();
    calls.sort();
    assert_eq!(calls, ["a", "a", "arb", "b", "b", "c"]);
}

#[tokio::test]
async fn a_review_of_another_version_does_not_complete_parallel_nor_debate() {
    for mode in [Parallel, Debate] {
        let plan = crew(mode);
        let judge = plan.tasks.last().unwrap().id.clone();
        let agent = FakeAgent::new(move |id, _| {
            if id == judge {
                text(r#"{"verdict":"approve","artifactVersion":2}"#)
            } else {
                text(format!("texto {id}"))
            }
        });
        let run = done(&start(&agent, plan)).await;
        assert_eq!(run.reviews.len(), 1);
        assert!(run.reviews[0].invalidated);
        assert_eq!(run.outcome, Some(Partial), "{mode:?}");
    }
}

#[tokio::test]
async fn a_discarded_review_still_allows_another_round() {
    for mode in [Teamwork, Boost] {
        let plan = crew(mode);
        let producers: Vec<String> = plan.producers().map(|t| t.id.clone()).collect();
        let (stale, is_stale) = flag(true);
        let agent = FakeAgent::new(move |id, n| {
            if producers.iter().any(|p| p == id) {
                text(format!("texto {id} {n}"))
            } else if is_stale() {
                text(r#"{"verdict":"approve","artifactVersion":99}"#)
            } else {
                text(APPROVE)
            }
        });
        let engine = start(&agent, plan);
        let run = done(&engine).await;
        assert_eq!(run.outcome, Some(Partial));
        assert_eq!(run.open_objections().count(), 0);
        let discarded = |t: &SwarmTaskSpec| run.discarded_review(&t.id).is_some();
        assert!(run.plan.tasks.iter().any(discarded));
        stale.store(false, Ordering::SeqCst);
        assert!(engine.add_round());
        let run = done(&engine).await;
        assert_eq!(run.outcome, Some(Complete), "{mode:?}");
        assert!(!can_add_round(&run));
    }
}

#[tokio::test]
async fn a_partial_parallel_joins_deliveries_in_plan_order() {
    let gate = Arc::new(Semaphore::new(0));
    let late = gate.clone();
    let agent = FakeAgent::new(move |id, _| match id {
        "a" => Reply::After(late.clone(), "texto a".into()),
        "b" => offline(),
        _ => text(format!("texto {id}")),
    });
    let tasks = vec![
        task("a", Worker, &[]),
        task("b", Worker, &[]),
        task("c", Worker, &[]),
        task("int", Integrator, &["a", "b", "c"]),
    ];
    let engine = start(&agent, plan(Parallel, (5, 3, 1), tasks));
    until(&engine, |run| status(run, "c") == S::Completed).await;
    gate.add_permits(1);
    let run = done(&engine).await;
    assert_eq!(run.final_summary.as_deref(), Some("texto a\n\ntexto c"));
}

#[tokio::test]
async fn retrying_after_a_pause_also_resumes_what_was_stopped() {
    let (hang, hanging) = flag(true);
    let agent = FakeAgent::new(move |id, _| match id {
        _ if !hanging() => text(format!("texto {id}")),
        "a" => offline(),
        _ => Reply::Hang(""),
    });
    let tasks = vec![task("a", Worker, &[]), task("b", Worker, &[])];
    let engine = start(&agent, plan(Parallel, (4, 2, 2), tasks));
    agent.wait_calls(2).await;
    until(&engine, |run| status(run, "a") == S::Failed).await;
    assert!(engine.pause());
    hang.store(false, Ordering::SeqCst);
    assert!(engine.retry("a"));
    assert_eq!(done(&engine).await.outcome, Some(Complete));
    assert_eq!(agent.sorted(), ["a", "a", "b", "b"]);
}

#[tokio::test]
async fn hypotheses_are_blind_until_the_critique() {
    let agent = FakeAgent::new(|id, _| {
        text(if id == "t2" {
            APPROVE.into()
        } else {
            format!("TESE_{id}")
        })
    });
    done(&start(&agent, crew(Debate))).await;
    let messages = agent.messages("t0");
    assert!(!messages[0].contains("TESE_"));
    assert!(messages[0].contains("a sua é a número 1."));
    assert!(messages[1].contains("TESE_t1") && !messages[1].contains("TESE_t0"));
}

#[tokio::test]
async fn retrying_a_failed_branch_completes_even_at_the_exact_limit() {
    let (fail, failing) = flag(true);
    let agent = FakeAgent::new(move |id, _| match id {
        "t1" if failing() => offline(),
        "t3" => text(APPROVE),
        _ => text(format!("ok {id}")),
    });
    let engine = start(&agent, crew(Parallel));
    assert_eq!(status(&*done(&engine).await, "t2"), S::Blocked);
    fail.store(false, Ordering::SeqCst);
    assert!(engine.retry("t1"));
    let run = done(&engine).await;
    assert_eq!(agent.calls()[2..], ["t1", "t2", "t3"]);
    assert_eq!(run.outcome, Some(Complete));
    assert_eq!(run.plan.budget.max_calls, 5);
}

#[tokio::test]
async fn resuming_respects_the_limit_and_retry_finishes_what_is_missing() {
    let (stuck, is_stuck) = flag(true);
    let agent = FakeAgent::new(move |id, _| match id {
        "t1" if is_stuck() => Reply::Hang(""),
        "t3" => text(APPROVE),
        _ => text(format!("ok {id}")),
    });
    let engine = start(&agent, crew(Parallel));
    agent.wait_calls(2).await;
    until(&engine, |run| status(run, "t0") == S::Completed).await;
    engine.pause();
    stuck.store(false, Ordering::SeqCst);
    assert!(engine.resume());
    let run = done(&engine).await;
    // A chamada cortada pela pausa já foi enviada e conta: retomar não passa do limite aceito.
    assert_eq!(agent.calls()[2..], ["t1", "t2"]);
    assert_eq!((run.calls_spent, run.outcome), (4, Some(Partial)));
    assert!(engine.retry("t3"));
    let run = done(&engine).await;
    assert_eq!((run.calls_spent, run.outcome), (5, Some(Complete)));
}

fn with_material(mut plan: SwarmPlan) -> SwarmPlan {
    plan.context.push(SwarmContext {
        id: "anexo".into(),
        name: "doc".into(),
        text: "material".into(),
    });
    plan
}

#[tokio::test]
async fn stopping_before_the_network_refunds_the_quota() {
    for stop in [SwarmEngine::pause, SwarmEngine::cancel] {
        let agent = FakeAgent::new(|_, _| text("ok"));
        let access: Arc<FakeAccess> = Arc::default();
        access.hold.store(true, Ordering::SeqCst);
        let services = services(&agent, &access);
        let engine = SwarmEngine::start(services, memory(), with_material(crew(Parallel))).unwrap();
        let mut checking = access.checking.subscribe();
        soon(checking.wait_for(|n| *n == 2)).await.unwrap();
        assert_eq!(engine.run().calls_spent, 2);
        assert!(stop(&engine));
        engine.flush().await;
        assert_eq!(engine.run().calls_spent, 0);
        assert!(agent.calls().is_empty());
    }
}

#[tokio::test]
async fn material_removed_during_the_check_is_not_sent() {
    let agent = FakeAgent::new(|_, _| text("ok"));
    let access: Arc<FakeAccess> = Arc::default();
    let mut services = services(&agent, &access);
    let slot: Arc<Mutex<Option<SwarmEngine>>> = Arc::default();
    struct Revoking(Arc<Mutex<Option<SwarmEngine>>>);
    impl SwarmAccess for Revoking {
        fn is_usable(&self, _account: &AccountRef) -> bool {
            true
        }
        fn check_sources<'a>(&'a self, _ids: &'a [String]) -> BoxFuture<'a, SourceCheck> {
            Box::pin(async move {
                let engine = self.0.lock().unwrap().clone().unwrap();
                engine.drop_context(|_| true);
                SourceCheck::Ok
            })
        }
    }
    services.access = Arc::new(Revoking(slot.clone()));
    let one = plan(Parallel, (1, 1, 1), vec![task("A", Worker, &[])]);
    let engine = SwarmEngine::start(services, memory(), with_material(one)).unwrap();
    *slot.lock().unwrap() = Some(engine.clone());
    let run = done(&engine).await;
    let failure = run.task("A").unwrap().last_failure.as_deref();
    assert_eq!(failure, Some("source_blocked"));
    assert!(agent.calls().is_empty());
}

#[tokio::test]
async fn without_masking_nothing_is_sent_and_the_quota_returns() {
    let agent = FakeAgent::new(|_, _| text("ok"));
    let mut services = services(&agent, &Arc::default());
    services.redact = Arc::new(|_| None);
    let engine = SwarmEngine::start(services, memory(), crew(Parallel)).unwrap();
    let run = done(&engine).await;
    assert!(agent.calls().is_empty());
    assert_eq!(run.calls_spent, 0);
    let failure = run.task("t0").unwrap().last_failure.as_deref();
    assert_eq!(failure, Some("mask_failed"));
}

#[tokio::test]
async fn an_extra_round_after_no_progress_makes_new_calls() {
    let (fixed, is_fixed) = flag(false);
    let agent = FakeAgent::new(move |id, _| {
        text(match (id, is_fixed()) {
            ("t0", true) => "corrigido",
            ("t0", false) => "igual",
            (_, true) => APPROVE,
            (_, false) => REJECT,
        })
    });
    let engine = start(&agent, crew(Boost));
    let run = done(&engine).await;
    assert_eq!(run.outcome, Some(Partial));
    assert!(can_add_round(&run));
    fixed.store(true, Ordering::SeqCst);
    let before = agent.calls().len();
    assert!(engine.add_round());
    assert_eq!(done(&engine).await.outcome, Some(Complete));
    assert_eq!(agent.calls()[before..], ["t0", "t1", "t2"]);
    assert!(!engine.add_round());
}

#[tokio::test]
async fn cancelling_a_finished_run_keeps_the_result() {
    let agent = FakeAgent::new(|_, _| text("ok"));
    let engine = start(
        &agent,
        plan(Parallel, (1, 1, 1), vec![task("A", Worker, &[])]),
    );
    done(&engine).await;
    let revision = engine.snapshot().revision;
    assert!(!engine.cancel());
    let after = engine.snapshot();
    assert_eq!(after.revision, revision);
    assert_eq!(
        (after.run.status, after.run.outcome),
        (S::Completed, Some(Complete))
    );
}
