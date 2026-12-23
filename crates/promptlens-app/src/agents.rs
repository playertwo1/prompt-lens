//! O que o Windows fornece ao serviço de agentes: cofre, cifra do usuário, aleatório e chaves.

use crate::backend::Backend;
use promptlens_core::agent_hub::{AgentHub, HubConfig, HubDeps};
use promptlens_core::fallback::DefaultCompleter;
use promptlens_core::presets::{EnvKeyFallback, resolve_key};
use promptlens_core::remote::{
    CipherError, RandomError, RandomSource, RemoteConfig, SecretText, SourceCipher, TokenVault,
    VaultError,
};
use promptlens_core::storage::{Settings, read_json_optional};
use promptlens_platform::protect;
use promptlens_platform::secrets::WindowsSecretStore;
use promptlens_platform::traits::SecretStore as _;
use std::sync::Arc;

/// Contas de fontes no Gerenciador de Credenciais, separadas das chaves de modelos.
struct SourceVault(WindowsSecretStore);

fn vault_key(key: &str) -> String {
    format!("source.{key}")
}

impl TokenVault for SourceVault {
    fn get(&self, key: &str) -> Result<Option<String>, VaultError> {
        self.0.get(&vault_key(key)).map_err(|_| VaultError)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), VaultError> {
        self.0.set(&vault_key(key), value).map_err(|_| VaultError)
    }

    fn delete(&self, key: &str) -> Result<(), VaultError> {
        self.0.delete(&vault_key(key)).map_err(|_| VaultError)
    }
}

struct UserCipher;

impl SourceCipher for UserCipher {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, CipherError> {
        protect::seal(plain).map_err(|_| CipherError)
    }

    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, CipherError> {
        protect::unseal(sealed).map_err(|_| CipherError)
    }
}

struct SystemRandom;

impl RandomSource for SystemRandom {
    fn fill(&self, out: &mut [u8]) -> Result<(), RandomError> {
        protect::fill_random(out).map_err(|_| RandomError)
    }
}

/// Identificadores dos aplicativos OAuth: fixados na compilação ou, em testes, no ambiente.
/// Ausentes, a tela explica que a conexão não está configurada.
fn remote_config() -> RemoteConfig {
    let pick = |name: &str, built: Option<&str>| {
        std::env::var(name)
            .ok()
            .or_else(|| built.map(str::to_owned))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    RemoteConfig {
        google_client_id: pick(
            "PROMPTLENS_GOOGLE_CLIENT_ID",
            option_env!("PROMPTLENS_GOOGLE_CLIENT_ID"),
        )
        .unwrap_or_default(),
        google_client_secret: pick(
            "PROMPTLENS_GOOGLE_CLIENT_SECRET",
            option_env!("PROMPTLENS_GOOGLE_CLIENT_SECRET"),
        )
        .map(|value| SecretText::new(&value)),
        github_client_id: pick(
            "PROMPTLENS_GITHUB_CLIENT_ID",
            option_env!("PROMPTLENS_GITHUB_CLIENT_ID"),
        )
        .unwrap_or_default(),
    }
}

/// Abre o serviço. Bloqueia. Nulo quando o cliente HTTP não pôde ser criado.
pub fn open(backend: &Backend, config: HubConfig) -> Option<Arc<AgentHub>> {
    let client = backend.http_client().ok()?;
    let dir = backend.storage.dir().to_path_buf();
    let settings = dir.join("settings.json");
    let secrets = WindowsSecretStore::new();
    let deps = HubDeps {
        dir,
        completer: Arc::new(DefaultCompleter::with_client(client)),
        keys: Arc::new(move |profile| {
            // Lida a cada pedido: retirar a permissão das variáveis vale já no próximo.
            let allow_env = read_json_optional::<Settings>(&settings)
                .ok()
                .flatten()
                .is_some_and(|s| s.allow_env_keys);
            let env = EnvKeyFallback::new(allow_env);
            resolve_key(
                profile,
                |key| secrets.get(key).ok().flatten(),
                |name| env.get(name),
                allow_env,
            )
            .key
        }),
        remote: remote_config(),
        vault: Arc::new(SourceVault(WindowsSecretStore::new())),
        cipher: Arc::new(UserCipher),
        random: Arc::new(SystemRandom),
    };
    Some(AgentHub::open(deps, config))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_user_cipher_and_random_reach_the_core() {
        let sealed = UserCipher.seal(b"trecho").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"trecho"));
        assert_eq!(UserCipher.open(&sealed).unwrap(), b"trecho");
        assert!(UserCipher.open(b"trecho").is_err());
        let (mut a, mut b) = ([0; 32], [0; 32]);
        SystemRandom.fill(&mut a).unwrap();
        SystemRandom.fill(&mut b).unwrap();
        assert_ne!(a, b);
    }
}
