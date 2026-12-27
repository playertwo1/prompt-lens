//! Hub, privacidade, retenção, fontes e arquivos.

use super::super::codec::encode_run;
use super::super::engine::{BLOCK_ACCOUNT, BLOCK_SOURCE, BLOCK_UNCONFIRMED};
use super::*;
use crate::remote::SourceAttachmentId;
use std::path::{Path, PathBuf};

const DAY: i64 = 24 * 60 * 60 * 1000;

struct Rig {
    hub: SwarmHub,
    agent: Arc<FakeAgent>,
    access: Arc<FakeAccess>,
    now: Arc<AtomicI64>,
    hang: Arc<AtomicBool>,
    dir: PathBuf,
}

impl Rig {
    fn new(dir: &Path, prefix: &'static str) -> Self {
        let hang = Arc::new(AtomicBool::new(false));
        let hanging = hang.clone();
        let agent = FakeAgent::new(move |_, _| {
            if hanging.load(Ordering::SeqCst) {
                Reply::Hang("meio ")
            } else {
                text("ok")
            }
        });
        let access: Arc<FakeAccess> = Arc::default();
        let now = Arc::new(AtomicI64::new(1000));
        let (clock, ids) = (now.clone(), AtomicUsize::new(0));
        let services = SwarmServices {
            clock: Arc::new(move || clock.load(Ordering::SeqCst)),
            ids: Arc::new(move || format!("{prefix}{}", ids.fetch_add(1, Ordering::SeqCst))),
            ..services(&agent, &access)
        };
        Self {
            hub: SwarmHub::new(services, Arc::new(SwarmFileStore::new(dir))),
            agent,
            access,
            now,
            hang,
            dir: dir.into(),
        }
    }

    async fn start(&self, draft: SwarmDraft) -> String {
        self.hub.set_draft(Some(draft));
        soon(self.hub.start()).await.unwrap()
    }

    /// Inicia, espera terminar e garante a gravação.
    async fn finish(&self, draft: SwarmDraft) -> String {
        let id = self.start(draft).await;
        let engine = self.hub.engine(&id).unwrap();
        done(&engine).await;
        engine.flush().await;
        id
    }

    async fn refused(&self, draft: Option<SwarmDraft>) -> SwarmStart {
        self.hub.set_draft(draft);
        soon(self.hub.start()).await.unwrap_err()
    }

    fn files(&self) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(&self.dir).unwrap();
        entries.map(|e| e.unwrap().path()).collect()
    }

    fn only_file(&self) -> String {
        let files: Vec<PathBuf> = self
            .files()
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        assert_eq!(files.len(), 1);
        std::fs::read_to_string(&files[0]).unwrap()
    }
}

fn simple(material: bool) -> SwarmDraft {
    let mut plan = plan(
        SwarmMode::Parallel,
        (1, 2, 1),
        vec![task("A", SwarmRole::Worker, &[])],
    );
    if material {
        plan.context.push(SwarmContext {
            id: SourceAttachmentId {
                source_id: "fonte".into(),
                stale_accepted: false,
                nonce: "n".into(),
            }
            .encode(),
            name: "doc".into(),
            text: "texto secreto".into(),
        });
    }
    SwarmDraft::new(plan)
}

#[tokio::test]
async fn start_refuses_each_case_and_two_clicks_start_once() {
    let dir = tempfile::tempdir().unwrap();
    let rig = Rig::new(dir.path(), "h");
    assert_eq!(rig.refused(None).await, SwarmStart::InvalidPlan);
    let mut blank = simple(false);
    blank.plan.goal = " ".into();
    assert_eq!(rig.refused(Some(blank)).await, SwarmStart::InvalidPlan);

    let mut two = simple(false);
    two.plan.tasks.push(task("B", SwarmRole::Worker, &[]));
    two.plan.tasks[1].account = account("conta-b");
    assert_eq!(
        rig.refused(Some(two.clone())).await,
        SwarmStart::NeedsConsent
    );
    // Aceitar uma conta não vale para a outra.
    two.consented.insert(account("conta-a"));
    assert_eq!(rig.refused(Some(two)).await, SwarmStart::NeedsConsent);
    let mut foreign = simple(false);
    foreign.origin_account = Some(account("conta-b"));
    assert_eq!(rig.refused(Some(foreign)).await, SwarmStart::NeedsConsent);

    rig.access.usable.store(false, Ordering::SeqCst);
    assert_eq!(
        rig.refused(Some(simple(false))).await,
        SwarmStart::AccountUnavailable
    );
    rig.access.usable.store(true, Ordering::SeqCst);
    *rig.access.check.lock().unwrap() = SourceCheck::Unconfirmed;
    assert_eq!(
        rig.refused(Some(simple(true))).await,
        SwarmStart::SourceBlocked
    );
    assert!(rig.agent.calls().is_empty());

    rig.hub.set_draft(Some(simple(false)));
    let (first, second) = soon(async { tokio::join!(rig.hub.start(), rig.hub.start()) }).await;
    assert_eq!(usize::from(first.is_ok()) + usize::from(second.is_ok()), 1);
    done(&rig.hub.engine(&first.or(second).unwrap()).unwrap()).await;
    assert_eq!(rig.agent.calls().len(), 1);
    assert!(rig.hub.draft().is_none());
}

#[tokio::test]
async fn private_run_never_reaches_the_disk_nor_expires() {
    let dir = tempfile::tempdir().unwrap();
    let rig = Rig::new(dir.path(), "h");
    let mut draft = simple(false);
    draft.is_private = true;
    let id = rig.finish(draft).await;
    assert!(rig.hub.is_private(&id));
    rig.now.fetch_add(40 * DAY, Ordering::SeqCst);
    assert_eq!(rig.hub.expired_count(30), 0);
    rig.hub.delete(&id).await.unwrap();
    assert!(rig.files().is_empty());
}

#[tokio::test]
async fn deleting_while_running_does_not_bring_the_file_back() {
    let dir = tempfile::tempdir().unwrap();
    let rig = Rig::new(dir.path(), "h");
    rig.hang.store(true, Ordering::SeqCst);
    let id = rig.start(simple(false)).await;
    rig.agent.wait_calls(1).await;
    assert_eq!(rig.files().len(), 1);
    let engine = rig.hub.engine(&id).unwrap();
    rig.hub.delete(&id).await.unwrap();
    // Uma gravação atrasada não recria o arquivo.
    assert!(!engine.flush().await);
    assert!(rig.files().is_empty());
    assert!(rig.hub.run(&id).is_none());
}

#[tokio::test]
async fn reopening_sends_nothing_and_retention_spares_what_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let rig = Rig::new(dir.path(), "h");
    let finished = rig.finish(simple(false)).await;
    rig.hang.store(true, Ordering::SeqCst);
    let running = rig.start(simple(false)).await;
    rig.agent.wait_calls(2).await;

    // Outra instância lê o mesmo disco, como depois de uma queda.
    let second = Rig::new(dir.path(), "s");
    second.hub.restore(0).await.unwrap();
    assert!(second.hub.loaded());
    let stopped = second.hub.run(&running).unwrap();
    assert_eq!(stopped.status, SwarmTaskStatus::Interrupted);
    assert_eq!(status(&stopped, "A"), SwarmTaskStatus::Uncertain);
    assert_eq!(
        second.hub.run(&finished).unwrap().status,
        SwarmTaskStatus::Completed
    );
    // Retomar não reenvia o que pode ter sido cobrado; só o pedido explícito.
    let engine = second.hub.engine(&running).unwrap();
    assert!(engine.resume());
    assert_eq!(done(&engine).await.status, SwarmTaskStatus::Uncertain);
    assert!(second.agent.calls().is_empty());
    assert!(engine.retry("A"));
    assert_eq!(done(&engine).await.outcome, Some(SwarmOutcome::Complete));
    assert_eq!(second.agent.calls(), ["A"]);

    rig.now.fetch_add(40 * DAY, Ordering::SeqCst);
    rig.hub.apply_retention(30).await.unwrap();
    let left: Vec<String> = rig.hub.runs().iter().map(|r| r.id.clone()).collect();
    assert_eq!(left, [running]);
}

#[tokio::test]
async fn restore_applies_retention_before_showing() {
    let dir = tempfile::tempdir().unwrap();
    Rig::new(dir.path(), "h").finish(simple(false)).await;
    let second = Rig::new(dir.path(), "s");
    second.now.fetch_add(40 * DAY, Ordering::SeqCst);
    second.hub.restore(30).await.unwrap();
    assert!(second.hub.runs().is_empty());
    assert!(second.files().is_empty());
}

#[tokio::test]
async fn blocked_account_or_source_stops_before_the_network_and_refunds() {
    let dir = tempfile::tempdir().unwrap();
    for (reason, usable, check) in [
        (BLOCK_ACCOUNT, false, SourceCheck::Ok),
        (BLOCK_SOURCE, true, SourceCheck::Blocked),
        (BLOCK_UNCONFIRMED, true, SourceCheck::Unconfirmed),
    ] {
        // O acesso cai depois de o plano ser aceito: por isso direto no motor.
        let rig = Rig::new(dir.path(), "h");
        rig.access.usable.store(usable, Ordering::SeqCst);
        *rig.access.check.lock().unwrap() = check;
        let services = services(&rig.agent, &rig.access);
        let engine = SwarmEngine::start(services, memory(), simple(true).plan).unwrap();
        let run = done(&engine).await;
        let failure = run.task("A").unwrap().last_failure.as_deref();
        assert_eq!(failure, Some(reason));
        assert_eq!(run.calls_spent, 0);
        assert!(rig.agent.calls().is_empty());
    }
}

#[tokio::test]
async fn dropping_a_source_cleans_plan_runs_and_file() {
    let dir = tempfile::tempdir().unwrap();
    let rig = Rig::new(dir.path(), "h");
    let id = rig.finish(simple(true)).await;
    assert!(rig.only_file().contains("texto secreto"));
    rig.hub.set_draft(Some(simple(true)));
    rig.hub.drop_sources(&sources(&["fonte"]));
    rig.hub.engine(&id).unwrap().flush().await;
    assert_eq!(rig.hub.run(&id).unwrap().plan.context[0].text, "");
    assert!(rig.hub.draft().unwrap().plan.context.is_empty());
    assert!(!rig.only_file().contains("texto secreto"));
}

#[tokio::test]
async fn a_source_lost_before_loading_leaves_the_stored_file() {
    let dir = tempfile::tempdir().unwrap();
    let id = Rig::new(dir.path(), "h").finish(simple(true)).await;
    let second = Rig::new(dir.path(), "s");
    second.hub.drop_sources(&sources(&["fonte"]));
    second.hub.restore(0).await.unwrap();
    second.hub.engine(&id).unwrap().flush().await;
    assert_eq!(second.hub.run(&id).unwrap().plan.context[0].text, "");
    assert!(!second.only_file().contains("texto secreto"));
    assert!(second.agent.calls().is_empty());
}

#[tokio::test]
async fn store_keeps_what_it_cannot_read_and_stays_in_its_folder() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("enxame");
    let store = SwarmFileStore::new(&dir);
    assert_eq!(store.load().unwrap().runs.len(), 0);
    let rig = Rig::new(&dir, "h");
    let id = rig.finish(simple(false)).await;
    let saved = (*rig.hub.run(&id).unwrap()).clone();
    let real = rig.files().remove(0);

    let broken = dir.join("quebrado.swarm.json");
    let future = dir.join("futuro.swarm.json");
    std::fs::write(&broken, "{nao").unwrap();
    std::fs::write(&future, r#"{"schema":99}"#).unwrap();
    // Gravação interrompida: sobra o temporário e o arquivo anterior continua valendo.
    let leftover = PathBuf::from(format!("{}.9.9.tmp", real.display()));
    std::fs::write(&leftover, r#"{"schema":1"#).unwrap();
    let load = store.load().unwrap();
    assert!(load.runs == std::slice::from_ref(&saved));
    assert_eq!(load.unreadable, 2);

    store.delete(&id).unwrap();
    assert!(broken.exists() && future.exists());
    assert!(!real.exists());
    assert!(!leftover.exists(), "o temporário guarda o conteúdo apagado");

    let outside = SwarmRun {
        id: "../../fora".into(),
        ..saved
    };
    store.save(&outside).unwrap();
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    assert!(store.load().unwrap().runs == [outside]);
}

#[tokio::test]
async fn secrets_are_masked_before_the_network_and_the_disk() {
    let agent =
        FakeAgent::new(|_, _| text("achei sk-ant-api03-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789"));
    let base = services(&agent, &Arc::default());
    let real = SwarmServices::new(agent.clone(), Arc::<FakeAccess>::default());
    let services = SwarmServices {
        redact: real.redact,
        ..base
    };
    let mut plan = simple(true).plan;
    plan.context[0].text = "chave sk-ant-api03-ZyXwVuTsRqPoNmLkJiHgFeDcBa9876543210".into();
    let engine = SwarmEngine::start(services, memory(), plan).unwrap();
    let run = done(&engine).await;
    assert!(!agent.messages("A")[0].contains("ZyXwVuTs"));
    assert!(
        !encode_run(&run).unwrap()["artifacts"]
            .to_string()
            .contains("AbCdEfGh")
    );
}

#[tokio::test]
async fn dropped_sources_since_tracks_monotonic_cursors_and_reauthorization() {
    let dir = tempfile::tempdir().unwrap();
    let rig = Rig::new(dir.path(), "h");

    assert_eq!(rig.hub.drop_seq(), 0);
    assert_eq!(rig.hub.dropped_sources_since(0), (0, HashSet::new()));

    // Chamada vazia não avança o cursor.
    rig.hub.drop_sources(&HashSet::new());
    assert_eq!(rig.hub.drop_seq(), 0);

    // Primeira revogação de fonte-a.
    rig.hub.drop_sources(&sources(&["fonte-a"]));
    assert_eq!(rig.hub.drop_seq(), 1);
    assert_eq!(rig.hub.dropped_sources_since(0), (1, sources(&["fonte-a"])));
    assert_eq!(rig.hub.dropped_sources_since(1), (1, HashSet::new()));

    // Após reautorização e reimportação (cursor = 1), revogar fonte-b não derruba fonte-a.
    let reimport_cursor = rig.hub.drop_seq();
    rig.hub.drop_sources(&sources(&["fonte-b"]));
    assert_eq!(rig.hub.drop_seq(), 2);
    assert_eq!(
        rig.hub.dropped_sources_since(reimport_cursor),
        (2, sources(&["fonte-b"]))
    );
    assert_eq!(
        rig.hub.dropped_sources_since(0),
        (2, sources(&["fonte-a", "fonte-b"]))
    );

    // Se fonte-a for revogada novamente, aparece após o cursor 2.
    rig.hub.drop_sources(&sources(&["fonte-a"]));
    assert_eq!(rig.hub.drop_seq(), 3);
    assert_eq!(rig.hub.dropped_sources_since(2), (3, sources(&["fonte-a"])));
    assert_eq!(rig.hub.dropped_sources_since(3), (3, HashSet::new()));
}
