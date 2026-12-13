//! Cancelamento cooperativo da coleta de contexto.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use tokio::sync::Notify;

type CancelSignal = Arc<(Mutex<bool>, Condvar)>;

#[derive(Debug, Default)]
struct CancelState {
    cancelled: AtomicBool,
    notify: Notify,
    waiters: Mutex<Vec<CancelSignal>>,
}

/// Token compartilhável; clonar não duplica o estado.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<CancelState>);

pub(crate) struct CancelGuard {
    state: Arc<CancelState>,
    signal: CancelSignal,
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        let mut waiters = self.state.waiters.lock().unwrap_or_else(|e| e.into_inner());
        waiters.retain(|w| !Arc::ptr_eq(w, &self.signal));
    }
}

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pede o cancelamento; todos os clones passam a ver `is_cancelled()` e acordam `cancelled()`.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        self.0.notify.notify_waiters();
        let waiters = self.0.waiters.lock().unwrap_or_else(|e| e.into_inner());
        for w in waiters.iter() {
            let mut done = w.0.lock().unwrap_or_else(|e| e.into_inner());
            *done = true;
            w.1.notify_all();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    /// Aguarda até o cancelamento ser pedido, sem polling e sem perder notificações.
    pub async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        loop {
            let notified = self.0.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.is_cancelled() {
                return;
            }
            notified.await;
            if self.is_cancelled() {
                return;
            }
        }
    }

    /// `Err(Cancelled)` se o cancelamento foi pedido (para uso com `?`).
    pub fn check(&self) -> Result<(), Cancelled> {
        if self.is_cancelled() {
            Err(Cancelled)
        } else {
            Ok(())
        }
    }

    /// Registra uma variável de condição para acordar imediatamente ao cancelar.
    pub(crate) fn subscribe(&self, signal: Arc<(Mutex<bool>, Condvar)>) -> CancelGuard {
        {
            let mut waiters = self.0.waiters.lock().unwrap_or_else(|e| e.into_inner());
            if self.is_cancelled() {
                let mut done = signal.0.lock().unwrap_or_else(|e| e.into_inner());
                *done = true;
                signal.1.notify_all();
            } else {
                waiters.push(Arc::clone(&signal));
            }
        }
        CancelGuard {
            state: Arc::clone(&self.0),
            signal,
        }
    }
}

/// Erro devolvido quando a coleta foi cancelada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("coleta de contexto cancelada")
    }
}

impl std::error::Error for Cancelled {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[tokio::test]
    async fn cancelled_resolves_immediately_when_already_cancelled() {
        let token = CancellationToken::new();
        token.cancel();
        let started = Instant::now();
        token.cancelled().await;
        assert!(started.elapsed() < Duration::from_millis(50));
    }

    #[tokio::test]
    async fn cancelled_wakes_promptly_when_cancelled_from_another_task() {
        let token = CancellationToken::new();
        let trigger = token.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            trigger.cancel();
        });
        let started = Instant::now();
        token.cancelled().await;
        assert!(started.elapsed() < Duration::from_millis(200));
        handle.await.unwrap();
    }

    #[test]
    fn subscribe_wakes_promptly_on_cancel() {
        let token = CancellationToken::new();
        let signal = Arc::new((Mutex::new(false), Condvar::new()));
        let _guard = token.subscribe(Arc::clone(&signal));
        let trigger = token.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            trigger.cancel();
        });
        let started = Instant::now();
        let mut done = signal.0.lock().unwrap();
        while !*done {
            let (g, _) = signal.1.wait_timeout(done, Duration::from_secs(5)).unwrap();
            done = g;
        }
        assert!(token.is_cancelled());
        assert!(started.elapsed() < Duration::from_millis(250));
        handle.join().unwrap();
    }
}
