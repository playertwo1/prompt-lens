//! Cancelamento cooperativo da coleta de contexto.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;
use tokio::sync::Notify;

#[derive(Debug, Default)]
struct CancelInner {
    cancelled: AtomicBool,
    notify: Notify,
    sync_lock: Mutex<()>,
    sync_cvar: Condvar,
}

/// Token compartilhável; clonar não duplica o estado.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<CancelInner>);

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pede o cancelamento; todos os clones passam a ver `is_cancelled()` e acordam `cancelled()`.
    pub fn cancel(&self) {
        {
            let _guard = self.0.sync_lock.lock().unwrap_or_else(|e| e.into_inner());
            self.0.cancelled.store(true, Ordering::SeqCst);
            self.0.sync_cvar.notify_all();
        }
        self.0.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    /// Acorda threads síncronas aguardando em `wait_until_or_cancelled`.
    pub(crate) fn notify_sync(&self) {
        let _guard = self.0.sync_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.0.sync_cvar.notify_all();
    }

    /// Aguarda até `pred()` ser verdadeiro, o token ser cancelado, ou `deadline` expirar.
    /// Devolve `Err(Cancelled)` se cancelado, `Ok(true)` se `pred()` ficou verdadeiro,
    /// ou `Ok(false)` se atingiu o deadline.
    pub(crate) fn wait_until_or_cancelled(
        &self,
        deadline: Instant,
        mut pred: impl FnMut() -> bool,
    ) -> Result<bool, Cancelled> {
        let mut guard = self.0.sync_lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.is_cancelled() {
                return Err(Cancelled);
            }
            if pred() {
                return Ok(true);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(false);
            }
            let remaining = deadline - now;
            let (new_guard, _) = self
                .0
                .sync_cvar
                .wait_timeout(guard, remaining)
                .unwrap_or_else(|e| e.into_inner());
            guard = new_guard;
        }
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
    fn sync_wait_wakes_promptly_on_cancel_and_notify() {
        let token = CancellationToken::new();
        let trigger = token.clone();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            trigger.cancel();
        });
        let started = Instant::now();
        let res = token.wait_until_or_cancelled(Instant::now() + Duration::from_secs(5), || false);
        assert_eq!(res, Err(Cancelled));
        assert!(started.elapsed() < Duration::from_millis(250));
        handle.join().unwrap();

        let token2 = CancellationToken::new();
        let done = Arc::new(AtomicBool::new(false));
        let done_bg = Arc::clone(&done);
        let notify_bg = token2.clone();
        let handle2 = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            done_bg.store(true, Ordering::Release);
            notify_bg.notify_sync();
        });
        let started2 = Instant::now();
        let res2 = token2.wait_until_or_cancelled(Instant::now() + Duration::from_secs(5), || {
            done.load(Ordering::Acquire)
        });
        assert_eq!(res2, Ok(true));
        assert!(started2.elapsed() < Duration::from_millis(250));
        handle2.join().unwrap();
    }
}
