//! Cancelamento cooperativo da coleta de contexto.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

#[derive(Debug, Default)]
struct CancelInner {
    cancelled: AtomicBool,
    notify: Notify,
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
        self.0.cancelled.store(true, Ordering::SeqCst);
        self.0.notify.notify_waiters();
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
}
