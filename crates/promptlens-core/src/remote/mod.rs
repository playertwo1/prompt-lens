//! Fontes remotas de projeto, só leitura: Google Drive e GitHub.
//!
//! [`ProjectSources`] é a porta de entrada: conecta contas, vincula itens a um projeto, lê com revisão
//! verificável e confirma o acesso antes de cada envio. Segredos ficam no [`TokenVault`] (o cofre do sistema,
//! adaptado pela interface) e as cópias locais passam pelo [`SourceCipher`].

mod cache;
mod device;
mod drive;
mod excerpts;
mod github;
mod http;
mod loopback;
mod models;
mod oauth;
mod reader;
pub(crate) mod sha256;
mod sources;
mod store;
mod vault;

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

pub use cache::{CipherError, SourceCipher};
pub use device::DevicePrompt;
pub use drive::RemoteItem;
pub use excerpts::{SourceAttachmentId, excerpts_of, join_excerpts};
pub use github::{GitHubEntry, GitHubEntryKind, GitHubFolder, GitHubPage, GitHubRepo};
pub use loopback::ReturnPage;
pub(crate) use models::versioned;
pub use models::{AccountRef, Decoded, SOURCE_SCHEMA_VERSION, SourceKind, SourceRef, SourceState};
pub use oauth::{RandomError, RandomSource};
pub use reader::SourceReadResult;
pub use sources::{
    DisconnectOutcome, DriveChoice, DriveConnection, DriveFailure, GitHubFailure, GitHubLinked,
    GitHubSelection, LinkFailure, ProjectSources, RemoteConfig, RemoteDeps, RemoteInitError,
    SourceCheck, SourceOrigin, SourceUpdate,
};
pub use store::StoreLoadState;
pub use vault::{DriveAccount, GitHubAccount, SecretText, TokenVault, VaultError};

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Trava um `Mutex` mesmo depois de um pânico alheio: os dados daqui continuam coerentes.
fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Roda disco e cofre fora das threads assíncronas.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(work).await {
        Ok(value) => value,
        Err(error) => match error.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            // O runtime está encerrando: ninguém mais espera a resposta.
            Err(_) => std::future::pending().await,
        },
    }
}
