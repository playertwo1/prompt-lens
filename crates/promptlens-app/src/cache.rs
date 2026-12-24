//! Cache de processo para `Backend`, `Snapshot` e recursos que sobrevivem ao fechar na bandeja.
//!
//! Fechar a janela chama `window.remove_window()` (liberando superfícies D3D e mantendo a RAM em
//! idle abaixo de 40 MB), enquanto o `Arc<Backend>`, o `ContextEngine` aquecido e o último
//! `Snapshot` permanecem vivos em um `gpui::Global` até `DesktopEvent::Exit`.

use crate::backend::{Backend, Snapshot, StorageFileStamps};
use async_channel::{Receiver, Sender};
use gpui::{App, AsyncApp, Task};
use promptlens_core::storage::StorageError;
use std::collections::HashMap;
use std::sync::Arc;

/// Resultado da tentativa de obter `(B, S)` a partir do cache de processo.
pub enum LoadStep<B, S, E = String> {
    /// Cache já aquecido: pronto para hidratação síncrona na primeira frame.
    Warm(B, S),
    /// Primeiro carregamento (ou nova tentativa após falha): o chamador deve iniciar `open()`.
    Start(u64, Receiver<Result<(B, S), E>>),
    /// Já existe um `open()` em andamento: basta aguardar o resultado compartilhado.
    Wait(Receiver<Result<(B, S), E>>),
}

/// Máquina de estados pura para cachear `(B, S)` ao longo da vida do processo, deduplicar
/// inicializações concorrentes e permitir fallback/retry após erro de cold-start.
pub struct WarmCache<B, S, E = String> {
    warm: Option<(B, S)>,
    loading: bool,
    generation: u64,
    waiters: Vec<Sender<Result<(B, S), E>>>,
}

impl<B, S, E> Default for WarmCache<B, S, E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<B, S, E> WarmCache<B, S, E> {
    pub fn new() -> Self {
        Self {
            warm: None,
            loading: false,
            generation: 0,
            waiters: Vec::new(),
        }
    }

    /// Inicia um aquecimento em segundo plano se ainda não houver cache nem carga em andamento.
    pub fn begin_warmup(&mut self) -> Option<u64> {
        if self.warm.is_some() || self.loading {
            return None;
        }
        self.loading = true;
        Some(self.generation)
    }

    pub fn update_snapshot(&mut self, snapshot: S) {
        if let Some((_, cached)) = &mut self.warm {
            *cached = snapshot;
        }
    }

    pub fn mutate_snapshot(&mut self, f: impl FnOnce(&mut S)) {
        if let Some((_, cached)) = &mut self.warm {
            f(cached);
        }
    }

    pub fn warm_backend(&self) -> Option<&B> {
        self.warm.as_ref().map(|(b, _)| b)
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Limpa o cache e invalida qualquer carregamento ainda em andamento.
    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.warm = None;
        self.loading = false;
        self.waiters.clear();
    }
}

impl<B: Clone, S: Clone, E: Clone> WarmCache<B, S, E> {
    /// Devolve o par aquecido se existir, executando `consume_once` sobre a cópia retida em cache
    /// (ex.: limpar avisos de boot já entregues à primeira janela).
    pub fn take_warm(&mut self, consume_once: impl FnOnce(&mut S)) -> Option<(B, S)> {
        let (backend, snapshot) = self.warm.as_mut()?;
        let out = (backend.clone(), snapshot.clone());
        consume_once(snapshot);
        Some(out)
    }

    /// Solicita o backend: responde sincronamente em warm hit ou agenda/compartilha o `open()`.
    pub fn begin_load(&mut self, consume_once: impl FnOnce(&mut S)) -> LoadStep<B, S, E> {
        if let Some((backend, snapshot)) = self.take_warm(consume_once) {
            return LoadStep::Warm(backend, snapshot);
        }
        let (tx, rx) = async_channel::bounded(1);
        self.waiters.push(tx);
        if !self.loading {
            self.loading = true;
            LoadStep::Start(self.generation, rx)
        } else {
            LoadStep::Wait(rx)
        }
    }

    /// Conclui um `open()` iniciado em `generation`: grava no cache em caso de sucesso e entrega
    /// o resultado a todos os aguardantes; em erro, mantém o cache vazio para permitir retry.
    pub fn finish_open(
        &mut self,
        generation: u64,
        result: Result<(B, S), E>,
        consume_once: impl FnOnce(&mut S),
    ) {
        if self.generation != generation {
            return;
        }
        self.loading = false;
        let waiters = std::mem::take(&mut self.waiters);
        match result {
            Ok((backend, snapshot)) => {
                if waiters.is_empty() {
                    self.warm = Some((backend, snapshot));
                } else {
                    let mut cached_snapshot = snapshot.clone();
                    consume_once(&mut cached_snapshot);
                    self.warm = Some((backend.clone(), cached_snapshot));
                    for (idx, waiter) in waiters.into_iter().enumerate() {
                        let delivered = if idx == 0 {
                            (backend.clone(), snapshot.clone())
                        } else {
                            let Some((b, s)) = self.warm.as_ref() else {
                                continue;
                            };
                            (b.clone(), s.clone())
                        };
                        let _ = waiter.try_send(Ok(delivered));
                    }
                }
            }
            Err(error) => {
                self.warm = None;
                for waiter in waiters {
                    let _ = waiter.try_send(Err(error.clone()));
                }
            }
        }
    }
}

/// Resultado entregue pelo canal de abertura assíncrona do backend.
pub type BackendOpenResult = Result<(Arc<Backend>, Snapshot), Arc<StorageError>>;

/// Resultado de `request_backend`: imediato (warm restore) ou assíncrono (cold start / em curso).
pub enum BackendLoad {
    Warm(Arc<Backend>, Box<Snapshot>),
    Pending(Receiver<BackendOpenResult>),
}

#[derive(Default)]
struct WarmBackendGlobal {
    cache: WarmCache<Arc<Backend>, Snapshot, Arc<StorageError>>,
    file_stamps: StorageFileStamps,
}
impl gpui::Global for WarmBackendGlobal {}

#[derive(Default)]
struct PendingHistoryFlushGlobal {
    next_id: u64,
    waiters: HashMap<u64, Receiver<()>>,
}
impl gpui::Global for PendingHistoryFlushGlobal {}

fn clear_snapshot_warnings(snapshot: &mut Snapshot) {
    snapshot.warnings.clear();
}

fn spawn_backend_open(cx: &mut App, generation: u64, trim_if_idle: bool) {
    cx.spawn(async move |cx| {
        let opened = cx
            .background_executor()
            .spawn(async move { Backend::open().map_err(Arc::new) })
            .await;
        let (opened, file_stamps) = match opened {
            Ok((backend, snapshot, stamps)) => (Ok((backend, snapshot)), Some(stamps)),
            Err(err) => (Err(err), None),
        };
        cx.update(|cx| {
            if cx.has_global::<WarmBackendGlobal>() {
                let global = cx.global_mut::<WarmBackendGlobal>();
                if global.cache.generation() == generation
                    && let Some(stamps) = file_stamps
                {
                    global.file_stamps = stamps;
                }
                global
                    .cache
                    .finish_open(generation, opened, clear_snapshot_warnings);
            }
        });
        if trim_if_idle {
            crate::app::trim_when_idle(cx).await;
        }
    })
    .detach();
}

/// Aquece `Backend::open()` em segundo plano (usado no arranque em `--tray` / desktop).
pub fn warmup_backend(cx: &mut App) {
    if !cx.has_global::<WarmBackendGlobal>() {
        cx.set_global(WarmBackendGlobal::default());
    }
    if let Some(generation) = cx.global_mut::<WarmBackendGlobal>().cache.begin_warmup() {
        spawn_backend_open(cx, generation, true);
    }
}

/// Obtém o backend aquecido sincronamente ou retorna um canal para o `Backend::open()` em curso.
pub fn request_backend(cx: &mut App) -> BackendLoad {
    if !cx.has_global::<WarmBackendGlobal>() {
        cx.set_global(WarmBackendGlobal::default());
    }
    match cx
        .global_mut::<WarmBackendGlobal>()
        .cache
        .begin_load(clear_snapshot_warnings)
    {
        LoadStep::Warm(backend, snapshot) => BackendLoad::Warm(backend, Box::new(snapshot)),
        LoadStep::Start(generation, rx) => {
            spawn_backend_open(cx, generation, false);
            BackendLoad::Pending(rx)
        }
        LoadStep::Wait(rx) => BackendLoad::Pending(rx),
    }
}

/// Devolve o `Arc<Backend>` aquecido, se já estiver em cache.
pub fn warm_backend(cx: &App) -> Option<Arc<Backend>> {
    cx.try_global::<WarmBackendGlobal>()
        .and_then(|g| g.cache.warm_backend().cloned())
}

/// Devolve os carimbos de arquivo JSON conhecidos pelo cache de processo.
pub fn cached_file_stamps(cx: &App) -> Option<StorageFileStamps> {
    cx.try_global::<WarmBackendGlobal>()
        .map(|g| g.file_stamps.clone())
}

/// Atualiza o `Snapshot` retido no cache de processo (chamado após mutações e ao fechar a janela).
pub fn sync_cached_snapshot(cx: &mut App, snapshot: Snapshot) {
    if cx.has_global::<WarmBackendGlobal>() {
        cx.global_mut::<WarmBackendGlobal>()
            .cache
            .update_snapshot(snapshot);
    }
}

/// Aplica uma mutação pontual ao `Snapshot` retido no cache (útil quando uma tarefa em segundo
/// plano conclui depois que a janela já foi fechada).
pub fn mutate_cached_snapshot(cx: &mut App, f: impl FnOnce(&mut Snapshot)) {
    if cx.has_global::<WarmBackendGlobal>() {
        cx.global_mut::<WarmBackendGlobal>()
            .cache
            .mutate_snapshot(f);
    }
}

/// Substitui os carimbos de arquivo JSON retidos no cache de processo.
pub fn sync_cached_stamps(cx: &mut App, stamps: StorageFileStamps) {
    if cx.has_global::<WarmBackendGlobal>() {
        cx.global_mut::<WarmBackendGlobal>().file_stamps = stamps;
    }
}

/// Aplica uma mutação pontual aos carimbos de arquivo JSON retidos no cache de processo.
pub fn mutate_cached_stamps(cx: &mut App, f: impl FnOnce(&mut StorageFileStamps)) {
    if cx.has_global::<WarmBackendGlobal>() {
        f(&mut cx.global_mut::<WarmBackendGlobal>().file_stamps);
    }
}

/// Registra um flush assíncrono de limpeza de histórico no escopo do processo para que ele
/// sobreviva ao fechamento da janela e seja aguardado antes do encerramento (`DesktopEvent::Exit`).
pub fn track_history_clear_flush(cx: &mut App, task: Task<()>) {
    if !cx.has_global::<PendingHistoryFlushGlobal>() {
        cx.set_global(PendingHistoryFlushGlobal::default());
    }
    let (tx, rx) = async_channel::bounded::<()>(1);
    let id = {
        let global = cx.global_mut::<PendingHistoryFlushGlobal>();
        global.next_id = global.next_id.wrapping_add(1);
        let id = global.next_id;
        global.waiters.insert(id, rx);
        id
    };
    cx.spawn(async move |cx| {
        task.await;
        let _ = tx.try_send(());
        cx.update(|cx| {
            if cx.has_global::<PendingHistoryFlushGlobal>() {
                cx.global_mut::<PendingHistoryFlushGlobal>()
                    .waiters
                    .remove(&id);
            }
        });
    })
    .detach();
}

/// Aguarda todos os flushes assíncronos de limpeza de histórico ainda em curso antes de encerrar.
pub async fn await_history_clear_flushes(cx: &mut AsyncApp) {
    loop {
        let waiters: Vec<Receiver<()>> = cx.update(|cx| {
            if cx.has_global::<PendingHistoryFlushGlobal>() {
                cx.global_mut::<PendingHistoryFlushGlobal>()
                    .waiters
                    .drain()
                    .map(|(_, rx)| rx)
                    .collect()
            } else {
                Vec::new()
            }
        });
        if waiters.is_empty() {
            break;
        }
        for rx in waiters {
            let _ = rx.recv().await;
        }
    }
}

/// Limpa o cache de processo na saída definitiva (`DesktopEvent::Exit`).
pub fn clear_process_cache(cx: &mut App) {
    if cx.has_global::<WarmBackendGlobal>() {
        cx.global_mut::<WarmBackendGlobal>().cache.clear();
        cx.remove_global::<WarmBackendGlobal>();
    }
    if cx.has_global::<PendingHistoryFlushGlobal>() {
        cx.remove_global::<PendingHistoryFlushGlobal>();
    }
}

/// Retorna o cliente MCP já inicializado no backend aquecido em cache, se houver.
pub fn warm_mcp_client(cx: &App) -> Option<Arc<promptlens_core::tools_mcp::McpClient>> {
    if !cx.has_global::<WarmBackendGlobal>() {
        return None;
    }
    cx.global::<WarmBackendGlobal>()
        .cache
        .warm_backend()
        .and_then(|backend| backend.mcp_client_if_initialized())
}

#[cfg(test)]
pub fn seed_warm_cache_for_test(cx: &mut App, backend: Arc<Backend>, snapshot: Snapshot) {
    if !cx.has_global::<WarmBackendGlobal>() {
        cx.set_global(WarmBackendGlobal::default());
    }
    let global = cx.global_mut::<WarmBackendGlobal>();
    global.cache.clear();
    if let Some(generation) = global.cache.begin_warmup() {
        global
            .cache
            .finish_open(generation, Ok((backend, snapshot)), clear_snapshot_warnings);
    }
}

#[cfg(test)]
pub fn cached_history_count_for_test(cx: &mut App) -> Option<i64> {
    if !cx.has_global::<WarmBackendGlobal>() {
        return None;
    }
    cx.global_mut::<WarmBackendGlobal>()
        .cache
        .take_warm(|_| {})
        .map(|(_, snap)| snap.history_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct FakeSnapshot {
        value: String,
        history_count: i64,
        warnings: Vec<String>,
    }

    struct FakeBackend {
        id: usize,
    }

    #[test]
    fn warm_cache_hydrates_without_rerunning_open_and_preserves_backend_arc() {
        let opens = AtomicUsize::new(0);
        let mut cache = WarmCache::<Arc<FakeBackend>, FakeSnapshot>::new();

        // 1ª abertura: cold start chama open() uma única vez.
        let (gen1, rx) = match cache.begin_load(|s| s.warnings.clear()) {
            LoadStep::Start(g, rx) => (g, rx),
            _ => panic!("expected cold start"),
        };
        let created = Arc::new(FakeBackend {
            id: opens.fetch_add(1, Ordering::SeqCst) + 1,
        });
        cache.finish_open(
            gen1,
            Ok((
                created.clone(),
                FakeSnapshot {
                    value: "v1".into(),
                    history_count: 3,
                    warnings: vec!["rules: corrupt".into()],
                },
            )),
            |s| s.warnings.clear(),
        );
        let (first_backend, first_snap) = rx.try_recv().unwrap().unwrap();
        assert!(Arc::ptr_eq(&first_backend, &created));
        assert_eq!(first_backend.id, 1);
        assert_eq!(first_snap.warnings, vec!["rules: corrupt"]);
        assert_eq!(opens.load(Ordering::SeqCst), 1);

        // Regressão: fechar a janela (dropar o clone local) e reabrir várias vezes nunca
        // dropa o Backend nem chama open() novamente.
        drop(first_backend);
        for _ in 0..5 {
            match cache.begin_load(|s| s.warnings.clear()) {
                LoadStep::Warm(backend, snap) => {
                    assert!(
                        Arc::ptr_eq(&backend, &created),
                        "tray restore must reuse the exact Arc<Backend>"
                    );
                    assert_eq!(snap.value, "v1");
                    assert_eq!(snap.history_count, 3);
                    assert!(
                        snap.warnings.is_empty(),
                        "startup warnings must not repeat on warm restore"
                    );
                }
                LoadStep::Start(_, _) | LoadStep::Wait(_) => {
                    panic!("tray restore must not rerun Backend::open")
                }
            }
        }
        assert_eq!(opens.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn tray_warmup_delivers_warnings_once_on_first_window_open() {
        let mut cache = WarmCache::<Arc<FakeBackend>, FakeSnapshot>::new();
        let generation = cache.begin_warmup().expect("warmup should start");
        assert!(
            cache.begin_warmup().is_none(),
            "duplicate warmup must be ignored"
        );

        let backend = Arc::new(FakeBackend { id: 1 });
        cache.finish_open(
            generation,
            Ok((
                backend.clone(),
                FakeSnapshot {
                    value: "warm".into(),
                    history_count: 1,
                    warnings: vec!["quick: invalid".into()],
                },
            )),
            |s| s.warnings.clear(),
        );

        // 1ª janela recebe os avisos acumulados durante o warmup em bandeja.
        let LoadStep::Warm(b1, s1) = cache.begin_load(|s| s.warnings.clear()) else {
            panic!("expected warm hit after tray warmup");
        };
        assert!(Arc::ptr_eq(&b1, &backend));
        assert_eq!(s1.warnings, vec!["quick: invalid"]);

        // 2ª janela já não repete o aviso.
        let LoadStep::Warm(b2, s2) = cache.begin_load(|s| s.warnings.clear()) else {
            panic!("expected warm hit on second restore");
        };
        assert!(Arc::ptr_eq(&b2, &backend));
        assert!(s2.warnings.is_empty());
    }

    #[test]
    fn concurrent_load_during_warmup_deduplicates_open() {
        let mut cache = WarmCache::<Arc<FakeBackend>, FakeSnapshot>::new();
        let generation = cache.begin_warmup().expect("warmup starts");

        let rx = match cache.begin_load(|s| s.warnings.clear()) {
            LoadStep::Wait(rx) => rx,
            _ => panic!("window open while warmup in flight must wait, not restart open"),
        };

        let backend = Arc::new(FakeBackend { id: 7 });
        cache.finish_open(
            generation,
            Ok((
                backend.clone(),
                FakeSnapshot {
                    value: "shared".into(),
                    history_count: 2,
                    warnings: Vec::new(),
                },
            )),
            |s| s.warnings.clear(),
        );

        let (delivered, snap) = rx.try_recv().unwrap().unwrap();
        assert!(Arc::ptr_eq(&delivered, &backend));
        assert_eq!(snap.value, "shared");
    }

    #[test]
    fn snapshot_sync_reflects_mutations_across_restore() {
        let mut cache = WarmCache::<Arc<FakeBackend>, FakeSnapshot>::new();
        let generation = cache.begin_warmup().unwrap();
        let backend = Arc::new(FakeBackend { id: 1 });
        cache.finish_open(
            generation,
            Ok((
                backend.clone(),
                FakeSnapshot {
                    value: "initial".into(),
                    history_count: 0,
                    warnings: Vec::new(),
                },
            )),
            |s| s.warnings.clear(),
        );

        cache.update_snapshot(FakeSnapshot {
            value: "mutated".into(),
            history_count: 5,
            warnings: Vec::new(),
        });
        cache.mutate_snapshot(|s| s.history_count += 1);

        let LoadStep::Warm(restored_backend, restored_snap) =
            cache.begin_load(|s| s.warnings.clear())
        else {
            panic!("expected warm restore");
        };
        assert!(Arc::ptr_eq(&restored_backend, &backend));
        assert_eq!(restored_snap.value, "mutated");
        assert_eq!(restored_snap.history_count, 6);
    }

    #[test]
    fn cold_start_error_fallback_allows_retry_on_next_open() {
        let mut cache = WarmCache::<Arc<FakeBackend>, FakeSnapshot>::new();
        let LoadStep::Start(gen1, rx1) = cache.begin_load(|s| s.warnings.clear()) else {
            panic!("expected cold start");
        };
        cache.finish_open(gen1, Err("permission denied".into()), |s| {
            s.warnings.clear()
        });
        assert_eq!(
            rx1.try_recv().unwrap().err().as_deref(),
            Some("permission denied")
        );

        // Próxima abertura deve tentar novamente (não ficar travada nem devolver erro em cache).
        let LoadStep::Start(gen2, rx2) = cache.begin_load(|s| s.warnings.clear()) else {
            panic!("expected retry after cold-start failure");
        };
        let backend = Arc::new(FakeBackend { id: 2 });
        cache.finish_open(
            gen2,
            Ok((
                backend.clone(),
                FakeSnapshot {
                    value: "recovered".into(),
                    history_count: 0,
                    warnings: Vec::new(),
                },
            )),
            |s| s.warnings.clear(),
        );
        let (delivered, snap) = rx2.try_recv().unwrap().unwrap();
        assert!(Arc::ptr_eq(&delivered, &backend));
        assert_eq!(snap.value, "recovered");
    }

    #[test]
    fn clear_drops_backend_and_ignores_stale_inflight_completion() {
        let mut cache = WarmCache::<Arc<FakeBackend>, FakeSnapshot>::new();
        let gen1 = cache.begin_warmup().unwrap();
        let backend = Arc::new(FakeBackend { id: 1 });
        let weak = Arc::downgrade(&backend);
        cache.finish_open(
            gen1,
            Ok((
                backend,
                FakeSnapshot {
                    value: "live".into(),
                    history_count: 0,
                    warnings: Vec::new(),
                },
            )),
            |s| s.warnings.clear(),
        );
        assert!(weak.upgrade().is_some());

        cache.clear();
        assert!(
            weak.upgrade().is_none(),
            "clear must drop the cached Arc<Backend>"
        );

        // Um finish_open antigo (geração anterior) após clear não pode repovoar o cache.
        let stale = Arc::new(FakeBackend { id: 99 });
        cache.finish_open(
            gen1,
            Ok((
                stale,
                FakeSnapshot {
                    value: "stale".into(),
                    history_count: 0,
                    warnings: Vec::new(),
                },
            )),
            |s| s.warnings.clear(),
        );
        assert!(matches!(
            cache.begin_load(|s| s.warnings.clear()),
            LoadStep::Start(_, _)
        ));
    }
}
