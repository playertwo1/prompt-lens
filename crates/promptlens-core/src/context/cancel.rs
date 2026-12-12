//! Cancelamento cooperativo da coleta de contexto.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Token compartilhável; clonar não duplica o estado.
#[derive(Clone, Debug, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pede o cancelamento; todos os clones passam a ver `is_cancelled()`.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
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
