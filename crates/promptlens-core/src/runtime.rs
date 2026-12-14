//! Runtime `tokio` compartilhado para quem não tem um (a UI `gpui` usa o próprio executor).

use std::sync::OnceLock;
use tokio::runtime::Runtime;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// Runtime multi-thread criado sob demanda (2 workers bastam: o trabalho é só I/O).
pub fn shared() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("promptlens-io")
            .enable_all()
            .build()
            .expect("não foi possível criar o runtime tokio do PromptLens")
    })
}

/// Executa `fut` até concluir ou até `cancel` ser acionado, derrubando `fut` ao cancelar.
pub async fn race_cancel<T, F>(cancel: &crate::context::CancellationToken, fut: F) -> Option<T>
where
    F: std::future::Future<Output = T>,
{
    tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        value = fut => Some(value),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_runtime_runs_futures() {
        let v = super::shared().block_on(async { 40 + 2 });
        assert_eq!(v, 42);
    }
}
