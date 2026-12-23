//! S9: interromper antes do envio, depois do efeito e depois do recibo sem repetir a chamada.
//!
//! "Antes do envio" com gravação que falha está em `engine::without_saving_nothing_is_sent`.

use super::super::codec::{decode_run, encode_run};
use super::*;
use SwarmRole::Worker;
use SwarmTaskStatus as S;
use std::path::Path;

fn project(id: &str, name: &str) -> Option<SwarmProject> {
    Some(SwarmProject {
        id: id.into(),
        name: name.into(),
    })
}

fn draft() -> SwarmDraft {
    let tasks = vec![task("A", Worker, &[]), task("B", Worker, &["A"])];
    let mut plan = plan(SwarmMode::Parallel, (4, 1, 1), tasks);
    plan.project_id = Some("p1".into());
    plan.project_name = Some("Atlas".into());
    SwarmDraft::new(plan)
}

/// Um processo novo sobre a mesma pasta, aberto no projeto do plano.
async fn open(dir: &Path, agent: &Arc<FakeAgent>, process: &'static str) -> SwarmHub {
    let ids = AtomicUsize::new(0);
    let services = SwarmServices {
        ids: Arc::new(move || format!("{process}{}", ids.fetch_add(1, Ordering::SeqCst))),
        ..services(agent, &Arc::default())
    };
    let hub = SwarmHub::new(services, Arc::new(SwarmFileStore::new(dir)));
    soon(hub.restore(0)).await.unwrap();
    hub.set_project(project("p1", "Atlas"));
    hub
}

/// Inicia e devolve a execução no ponto pedido, já gravada.
async fn start(hub: &SwarmHub, ready: impl Fn(&SwarmRun) -> bool) -> (String, SwarmEngine) {
    hub.set_draft(Some(draft()));
    let id = soon(hub.start()).await.unwrap();
    let engine = hub.engine(&id).unwrap();
    until(&engine, ready).await;
    assert!(engine.flush().await);
    (id, engine)
}

#[tokio::test]
async fn an_effect_without_receipt_is_written_once_and_waits_for_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let first = FakeAgent::new(|_, _| Reply::Stuck);
    let hub = open(dir.path(), &first, "um").await;
    hub.set_draft(Some(draft()));
    let id = soon(hub.start()).await.unwrap();
    // O efeito aconteceu (o provedor recebeu) e o app morre antes da resposta.
    first.wait_calls(1).await;

    let second = FakeAgent::new(|_, _| text("ok"));
    let hub = open(dir.path(), &second, "dois").await;
    soon(hub.restore(0)).await.unwrap();
    let engine = hub.engine(&id).unwrap();
    let run = engine.run();
    assert_eq!(status(&run, "A"), S::Uncertain);
    assert_eq!(
        (run.plan.project_id.as_deref(), run.plan.version),
        (Some("p1"), 1)
    );
    assert!(!run.task("A").unwrap().attempts[0].request_id.is_empty());

    hub.set_project(project("p2", "Outro"));
    assert!(!engine.resume());
    assert!(!engine.retry("A"));
    hub.set_project(None);
    assert!(!engine.resume());

    hub.set_project(project("p1", "Atlas"));
    assert!(engine.resume());
    assert_eq!(done(&engine).await.status, S::Uncertain);
    assert!(second.calls().is_empty(), "nada repete sozinho");

    assert!(engine.retry("A"));
    assert!(!engine.retry("A"), "o segundo executor é recusado");
    assert!(!engine.resume());
    done(&engine).await;
    assert_eq!(second.calls(), ["A", "B"]);
    assert_eq!(first.calls(), ["A"]);
}

#[tokio::test]
async fn after_the_receipt_reopening_twice_repeats_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let first = FakeAgent::new(|_, _| text("ok"));
    let hub = open(dir.path(), &first, "um").await;
    let (id, _) = start(&hub, |run| run.status != S::Running).await;
    assert_eq!(first.calls(), ["A", "B"]);

    let second = FakeAgent::new(|_, _| text("nunca"));
    for process in ["dois", "tres"] {
        let hub = open(dir.path(), &second, process).await;
        let engine = hub.engine(&id).unwrap();
        assert!(!engine.resume());
        assert!(!engine.retry("A"));
        let receipt = &engine.run().task("A").unwrap().attempts[0].clone();
        assert_eq!(receipt.status, S::Completed);
        assert!(receipt.finished_at.is_some() && receipt.request_id.starts_with("um"));
    }
    assert!(second.calls().is_empty());
}

#[test]
fn a_stored_run_without_project_id_is_bound_by_name() {
    let mut plan = draft().plan;
    plan.project_id = None;
    assert!(plan.belongs_to(project("x", "Atlas").as_ref()));
    assert!(!plan.belongs_to(project("x", "Outro").as_ref()));
    assert!(!plan.belongs_to(None));
    plan.project_name = None;
    assert!(plan.belongs_to(None));

    let run = SwarmRun {
        id: "r".into(),
        plan,
        status: S::Completed,
        outcome: None,
        paused: false,
        calls_spent: 0,
        iterations_used: 0,
        tasks: Vec::new(),
        artifacts: Vec::new(),
        reviews: Vec::new(),
        objections: Vec::new(),
        final_summary: None,
        pending_question: None,
        minority_arguments: Vec::new(),
        owner_answers: Vec::new(),
        created_at: 1,
        updated_at: 1,
    };
    let stored = encode_run(&run).unwrap();
    assert!(!stored.to_string().contains("projectId"));
    let opened = decode_run(&stored).ok().unwrap();
    assert_eq!(opened.plan.project_id, None);
}

#[tokio::test]
async fn the_step_is_on_disk_before_it_is_sent() {
    let agent = FakeAgent::new(|_, _| text("ok"));
    let saved: Arc<Mutex<Vec<(usize, serde_json::Value)>>> = Arc::default();
    let (log, sent) = (saved.clone(), agent.clone());
    let persist: Persist = Arc::new(move |run| {
        let entry = (sent.calls().len(), encode_run(run).unwrap());
        log.lock().unwrap().push(entry);
        true
    });
    let services = services(&agent, &Arc::default());
    let engine = SwarmEngine::start(services, persist, draft().plan).unwrap();
    done(&engine).await;

    let (sent_by_then, first) = saved.lock().unwrap()[0].clone();
    assert_eq!(sent_by_then, 0);
    // Lido depois de uma queda neste ponto: não dá para saber se saiu.
    let run = decode_run(&first).ok().unwrap();
    assert_eq!(status(&run, "A"), S::Uncertain);
    assert_eq!(run.plan.project_id.as_deref(), Some("p1"));
    assert_eq!(run.plan.tasks[1].depends_on, ["A"]);
}
