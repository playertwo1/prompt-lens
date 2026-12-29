//! O que o Windows fornece ao serviço de agentes: cofre, cifra do usuário, aleatório e chaves.

use crate::backend::Backend;
use crate::prefs::Prefs;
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

/// Normaliza e valida um Client ID público do OAuth App do GitHub.
/// Rejeita strings vazias ou com espaços em branco internos.
pub fn normalize_github_client_id(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty() && !value.chars().any(char::is_whitespace))
        .map(str::to_owned)
}

/// Resolve o Client ID efetivo do OAuth App do GitHub (Device Flow):
/// o valor salvo nas preferências tem prioridade sobre o fallback de ambiente/build.
pub fn resolve_github_client_id(saved: Option<&str>, env_fallback: Option<&str>) -> Option<String> {
    normalize_github_client_id(saved).or_else(|| normalize_github_client_id(env_fallback))
}

/// Lê o fallback de ambiente ou compilação para o Client ID do GitHub.
/// Prefere `GITHUB_OAUTH_CLIENT_ID` e mantém compatibilidade com `PROMPTLENS_GITHUB_CLIENT_ID`.
pub fn github_env_client_id() -> Option<String> {
    let pick = |name: &str, built: Option<&str>| {
        let raw = std::env::var(name)
            .ok()
            .or_else(|| built.map(str::to_owned));
        normalize_github_client_id(raw.as_deref())
    };
    pick(
        "GITHUB_OAUTH_CLIENT_ID",
        option_env!("GITHUB_OAUTH_CLIENT_ID"),
    )
    .or_else(|| {
        pick(
            "PROMPTLENS_GITHUB_CLIENT_ID",
            option_env!("PROMPTLENS_GITHUB_CLIENT_ID"),
        )
    })
}

/// Identificadores dos aplicativos OAuth: salvos no app, fixados na compilação ou no ambiente.
/// Ausentes, a tela explica que a conexão não está configurada.
fn remote_config(dir: &std::path::Path) -> RemoteConfig {
    let pick = |name: &str, built: Option<&str>| {
        std::env::var(name)
            .ok()
            .or_else(|| built.map(str::to_owned))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let saved_github_id = read_json_optional::<Prefs>(&dir.join(Prefs::FILE))
        .ok()
        .flatten()
        .and_then(|prefs| prefs.github_oauth_client_id);
    let github_env = github_env_client_id();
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
        github_client_id: resolve_github_client_id(
            saved_github_id.as_deref(),
            github_env.as_deref(),
        )
        .unwrap_or_default(),
    }
}

/// Abre o serviço. Bloqueia. Nulo quando o cliente HTTP não pôde ser criado.
pub fn open(backend: &Backend, config: HubConfig) -> Option<Arc<AgentHub>> {
    let client = backend.http_client().ok()?;
    let dir = backend.storage.dir().to_path_buf();
    let settings = dir.join("settings.json");
    let remote = remote_config(&dir);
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
        remote,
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

    #[test]
    fn resolve_github_client_id_prefers_saved_then_env_and_handles_clear() {
        assert_eq!(
            resolve_github_client_id(Some("  Iv1.saved  "), Some("Iv1.env")).as_deref(),
            Some("Iv1.saved")
        );
        assert_eq!(
            resolve_github_client_id(Some("   "), Some("  Iv1.env  ")).as_deref(),
            Some("Iv1.env")
        );
        assert_eq!(
            resolve_github_client_id(None, Some("Iv1.env")).as_deref(),
            Some("Iv1.env")
        );
        assert_eq!(
            resolve_github_client_id(Some("bad id"), Some("Iv1.env")).as_deref(),
            Some("Iv1.env")
        );
        assert_eq!(resolve_github_client_id(Some("bad\tid"), None), None);
        assert_eq!(resolve_github_client_id(None, Some("bad id")), None);
        assert_eq!(resolve_github_client_id(None, Some("   ")), None);
        assert_eq!(resolve_github_client_id(None, None), None);
    }
}
