//! Cancelamento cooperativo da coleta de contexto.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

type CancelSignal = Arc<(Mutex<bool>, Condvar)>;

#[derive(Debug, Default)]
struct CancelState {
    cancelled: AtomicBool,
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

    /// Pede o cancelamento; todos os clones passam a ver `is_cancelled()`.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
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
