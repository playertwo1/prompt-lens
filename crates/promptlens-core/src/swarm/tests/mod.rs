//! Casos portados de `SwarmEngineTest`, `SwarmMotorTest` e `SwarmFixturesAndCodecTest`, mais os do Windows.

mod codec;
mod crew;
mod engine;
mod hub;
mod resume;
mod routine;
mod streaming;

use super::engine::{Persist, SourceCheck};
use super::*;
use crate::context::CancellationToken;
use crate::fallback::BoxFuture;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{Semaphore, watch};

pub(super) const APPROVE: &str = r#"{"verdict":"approve"}"#;
pub(super) const REJECT: &str = r#"{"verdict":"reject","objections":["falta X"]}"#;

/// O que o dublê faz com uma chamada.
pub(super) enum Reply {
    Text(String),
    Fail(SwarmCallError),
    /// Mostra um trecho e espera o cancelamento.
    Hang(&'static str),
    /// Não responde nem ao cancelamento.
    Stuck,
    /// Responde quando o portão abrir.
    After(Arc<Semaphore>, String),
    Panic,
}

pub(super) fn text(value: impl Into<String>) -> Reply {
    Reply::Text(value.into())
}

type Script = Box<dyn Fn(&str, usize) -> Reply + Send + Sync>;

/// Dublê de [`SwarmAgent`]: responde pelo título da tarefa e pelo número da chamada dela, a partir de 1.
pub(super) struct FakeAgent {
    script: Script,
    seen: Mutex<Vec<(String, SwarmCall)>>,
    started: watch::Sender<usize>,
    pub active: AtomicUsize,
    pub peak: AtomicUsize,
}

struct Active<'a>(&'a AtomicUsize);

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl FakeAgent {
    pub fn new(script: impl Fn(&str, usize) -> Reply + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            script: Box::new(script),
            seen: Mutex::default(),
            started: watch::Sender::new(0),
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        })
    }

    /// Títulos chamados, na ordem.
    pub fn calls(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        seen.iter().map(|(id, _)| id.clone()).collect()
    }

    pub fn sorted(&self) -> Vec<String> {
        let mut calls = self.calls();
        calls.sort();
        calls
    }

    pub fn count(&self, id: &str) -> usize {
        self.calls().iter().filter(|c| *c == id).count()
    }

    /// Mensagens enviadas a uma tarefa.
    pub fn messages(&self, id: &str) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        let own = seen.iter().filter(|(task, _)| task == id);
        own.map(|(_, call)| call.message.clone()).collect()
    }

    /// Prompts de sistema enviados a uma tarefa.
    pub fn systems(&self, id: &str) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        let own = seen.iter().filter(|(task, _)| task == id);
        own.map(|(_, call)| call.system.clone()).collect()
    }

    pub async fn wait_calls(&self, n: usize) {
        let mut started = self.started.subscribe();
        soon(started.wait_for(|count| *count >= n)).await.unwrap();
    }
}

impl SwarmAgent for FakeAgent {
    fn call<'a>(
        &'a self,
        call: &'a SwarmCall,
        cancel: &'a CancellationToken,
        partial: &'a (dyn Fn(&str) + Send + Sync),
    ) -> BoxFuture<'a, Result<String, SwarmCallError>> {
        Box::pin(async move {
            let id = call.system.split_once("Tarefa: ").unwrap().1;
            let id = id.lines().next().unwrap().to_string();
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            let _active = Active(&self.active);
            self.peak.fetch_max(active, Ordering::SeqCst);
            self.seen.lock().unwrap().push((id.clone(), call.clone()));
            let reply = (self.script)(&id, self.count(&id));
            self.started.send_modify(|n| *n += 1);
            match reply {
                Reply::Text(text) => Ok(text),
                Reply::Fail(error) => Err(error),
                Reply::Hang(piece) => {
                    partial(piece);
                    cancel.cancelled().await;
                    // Resposta tardia: precisa ser ignorada.
                    Ok("tardia".into())
                }
                Reply::Stuck => std::future::pending().await,
                Reply::After(gate, text) => {
                    gate.acquire().await.unwrap().forget();
                    Ok(text)
                }
                Reply::Panic => panic!("queda simulada do agente"),
            }
        })
    }
}

/// Dublê de [`SwarmAccess`].
pub(super) struct FakeAccess {
    pub usable: AtomicBool,
    pub check: Mutex<SourceCheck>,
    /// Segura a conferência para sempre.
    pub hold: AtomicBool,
    pub checking: watch::Sender<usize>,
}

impl Default for FakeAccess {
    fn default() -> Self {
        Self {
            usable: AtomicBool::new(true),
            check: Mutex::new(SourceCheck::Ok),
            hold: AtomicBool::new(false),
            checking: watch::Sender::new(0),
        }
    }
}

impl SwarmAccess for FakeAccess {
    fn is_usable(&self, _account: &AccountRef) -> bool {
        self.usable.load(Ordering::SeqCst)
    }

    fn check_sources<'a>(&'a self, _ids: &'a [String]) -> BoxFuture<'a, SourceCheck> {
        Box::pin(async move {
            self.checking.send_modify(|n| *n += 1);
            if self.hold.load(Ordering::SeqCst) {
                std::future::pending::<()>().await;
            }
            *self.check.lock().unwrap()
        })
    }
}

pub(super) fn services(agent: &Arc<FakeAgent>, access: &Arc<FakeAccess>) -> SwarmServices {
    let (ids, clock) = (AtomicUsize::new(0), AtomicI64::new(1000));
    SwarmServices {
        ids: Arc::new(move || format!("n{}", ids.fetch_add(1, Ordering::SeqCst))),
        clock: Arc::new(move || clock.fetch_add(10, Ordering::SeqCst)),
        redact: Arc::new(|text| Some(text.to_string())),
        runtime: tokio::runtime::Handle::current(),
        ..SwarmServices::new(agent.clone(), access.clone())
    }
}

/// Limite só para um teste quebrado não ficar preso; nenhum caso depende dele.
pub(super) async fn soon<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(30), future)
        .await
        .expect("a condição esperada não aconteceu")
}

pub(super) async fn until(engine: &SwarmEngine, ready: impl Fn(&SwarmRun) -> bool) {
    let mut view = engine.subscribe();
    soon(async {
        loop {
            if ready(&engine.run()) {
                return;
            }
            view.changed().await.unwrap();
        }
    })
    .await;
}

/// Espera a execução parar de andar e devolve o estado dela.
pub(super) async fn done(engine: &SwarmEngine) -> Arc<SwarmRun> {
    until(engine, |run| run.status != SwarmTaskStatus::Running).await;
    engine.run()
}

pub(super) fn memory() -> Persist {
    Arc::new(|_| true)
}

pub(super) fn start(agent: &Arc<FakeAgent>, plan: SwarmPlan) -> SwarmEngine {
    let services = services(agent, &Arc::default());
    SwarmEngine::start(services, memory(), plan).unwrap()
}

pub(super) fn account(id: &str) -> AccountRef {
    AccountRef {
        provider: "simulado".into(),
        account: id.into(),
        organization: None,
    }
}

pub(super) fn task(id: &str, role: SwarmRole, depends_on: &[&str]) -> SwarmTaskSpec {
    SwarmTaskSpec {
        id: id.into(),
        title: id.into(),
        role,
        instructions: String::new(),
        account: account("conta-a"),
        model_id: "modelo-x".into(),
        depends_on: depends_on.iter().map(|d| (*d).into()).collect(),
        effort: None,
        model_name: String::new(),
        account_name: String::new(),
    }
}

/// Plano com limites `(chamadas, concorrência, rodadas)`.
pub(super) fn plan(
    mode: SwarmMode,
    (max_calls, max_concurrency, max_iterations): (i32, i32, i32),
    tasks: Vec<SwarmTaskSpec>,
) -> SwarmPlan {
    SwarmPlan {
        id: "p".into(),
        version: 1,
        mode,
        goal: "Objetivo".into(),
        criteria: Vec::new(),
        budget: SwarmBudget {
            max_calls,
            max_concurrency,
            max_iterations,
        },
        tasks,
        context: Vec::new(),
        project_name: None,
        project_id: None,
        routine: None,
    }
}

/// Equipe padrão do modo; o título de cada tarefa é o próprio id: t0, t1…
pub(super) fn crew(mode: SwarmMode) -> SwarmPlan {
    let seat = SwarmSeat {
        account: account("conta-a"),
        model_id: "m".into(),
        account_name: String::new(),
        model_name: String::new(),
    };
    let mut seq = 0..;
    let base = plan(mode, (1, 1, 1), Vec::new());
    let id = || format!("t{}", seq.next().unwrap());
    let mut plan = crew_plan(&base, mode, &seat, id, |_, _| String::new());
    for task in &mut plan.tasks {
        task.title.clone_from(&task.id);
    }
    plan
}

pub(super) fn status(run: &SwarmRun, id: &str) -> SwarmTaskStatus {
    run.task(id).unwrap().status
}

pub(super) fn sources(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| (*id).to_string()).collect()
}
