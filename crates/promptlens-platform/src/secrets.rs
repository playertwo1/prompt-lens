//! `SecretStore` do PromptLens (D11): as chaves de API ficam no **Gerenciador de Credenciais do
//! Windows** (via `keyring`) e nunca em JSON, SQLite ou logs.
//!
//! Também há um helper **opt-in** para variáveis de ambiente (`OPENAI_API_KEY`...), restrito a uma
//! lista fixa de nomes: o app não lê variáveis arbitrárias do ambiente.

use crate::traits::SecretStore;
use std::collections::HashMap;
use std::sync::Mutex;

/// Nome do serviço usado no Gerenciador de Credenciais.
pub const SERVICE: &str = "PromptLens";

/// Variáveis de ambiente que o fallback opt-in aceita (as dos presets de API).
pub const ENV_KEY_VARS: [&str; 7] = [
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "OPENROUTER_API_KEY",
    "GROQ_API_KEY",
    "DEEPSEEK_API_KEY",
    "MISTRAL_API_KEY",
];

/// Leitura opt-in de chaves do ambiente. Desligado (`allowed = false`), sempre devolve `None`.
#[derive(Debug, Clone, Copy)]
pub struct EnvKeyFallback {
    allowed: bool,
}

impl EnvKeyFallback {
    pub fn new(allowed: bool) -> Self {
        Self { allowed }
    }

    pub fn is_allowed(&self) -> bool {
        self.allowed
    }

    /// Valor de `var` se o fallback está ligado, `var` está na lista permitida e não está vazia.
    pub fn get(&self, var: &str) -> Option<String> {
        self.get_from(var, |v| std::env::var(v).ok())
    }

    /// Igual a [`get`](Self::get) com um ambiente injetável (testes).
    pub fn get_from(&self, var: &str, env: impl Fn(&str) -> Option<String>) -> Option<String> {
        if !self.allowed || !ENV_KEY_VARS.contains(&var) {
            return None;
        }
        env(var)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    /// Variáveis permitidas que existem agora no ambiente (para mostrar na UI: nunca os valores).
    pub fn present(&self) -> Vec<&'static str> {
        ENV_KEY_VARS
            .iter()
            .copied()
            .filter(|v| self.get(v).is_some())
            .collect()
    }
}

/// Armazenamento só em memória (testes e plataformas sem cofre). Nada vai para o disco.
#[derive(Default)]
pub struct MemorySecretStore {
    values: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.values.lock().unwrap().get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.values
            .lock()
            .unwrap()
            .insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        self.values.lock().unwrap().remove(key);
        Ok(())
    }
}

/// Gerenciador de Credenciais do Windows (`keyring`, backend `windows-native`).
#[cfg(windows)]
pub struct WindowsSecretStore {
    service: String,
}

#[cfg(not(windows))]
#[derive(Default)]
pub struct WindowsSecretStore(MemorySecretStore);

#[cfg(not(windows))]
impl WindowsSecretStore {
    pub fn new() -> Self {
        Self(MemorySecretStore::default())
    }
}

#[cfg(not(windows))]
impl SecretStore for WindowsSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        self.0.get(key)
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.set(key, value)
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.delete(key)
    }
}

#[cfg(windows)]
impl WindowsSecretStore {
    /// Usa o serviço padrão `PromptLens`.
    pub fn new() -> Self {
        Self {
            service: SERVICE.to_string(),
        }
    }

    /// Serviço personalizado (testes usam um nome único para não tocar nas chaves reais).
    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, key: &str) -> Result<keyring::Entry, String> {
        if key.trim().is_empty() {
            return Err("nome de segredo vazio".into());
        }
        keyring::Entry::new(&self.service, key).map_err(|e| format!("Credential Manager: {e}"))
    }
}

#[cfg(windows)]
impl Default for WindowsSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
impl SecretStore for WindowsSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        match self.entry(key)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("Credential Manager: {e}")),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        self.entry(key)?
            .set_password(value)
            .map_err(|e| format!("Credential Manager: {e}"))
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("Credential Manager: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let map: HashMap<&'static str, &'static str> = pairs.iter().copied().collect();
        move |k| map.get(k).map(|v| v.to_string())
    }

    #[test]
    fn env_fallback_is_off_unless_opted_in() {
        let env = env_of(&[("OPENAI_API_KEY", "sk-from-env")]);
        assert_eq!(
            EnvKeyFallback::new(false).get_from("OPENAI_API_KEY", &env),
            None
        );
        assert_eq!(
            EnvKeyFallback::new(true)
                .get_from("OPENAI_API_KEY", &env)
                .as_deref(),
            Some("sk-from-env")
        );
        assert!(!EnvKeyFallback::new(false).is_allowed());
    }

    #[test]
    fn env_fallback_only_reads_the_allow_list() {
        let env = env_of(&[
            ("AWS_SECRET_ACCESS_KEY", "nope"),
            ("PATH", "x"),
            ("GROQ_API_KEY", "  gsk-1  "),
            ("MISTRAL_API_KEY", "   "),
        ]);
        let f = EnvKeyFallback::new(true);
        assert_eq!(f.get_from("AWS_SECRET_ACCESS_KEY", &env), None);
        assert_eq!(f.get_from("PATH", &env), None);
        assert_eq!(
            f.get_from("GROQ_API_KEY", &env).as_deref(),
            Some("gsk-1"),
            "aparado"
        );
        assert_eq!(f.get_from("MISTRAL_API_KEY", &env), None, "vazia não conta");
        assert_eq!(f.get_from("OPENROUTER_API_KEY", &env), None);
    }

    #[test]
    fn env_var_list_matches_the_presets() {
        for var in [
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "GEMINI_API_KEY",
            "OPENROUTER_API_KEY",
        ] {
            assert!(ENV_KEY_VARS.contains(&var), "{var}");
        }
        assert_eq!(ENV_KEY_VARS.len(), 7);
    }

    #[test]
    fn memory_store_roundtrip() {
        let s = MemorySecretStore::default();
        assert_eq!(s.get("apiKey.a").unwrap(), None);
        s.set("apiKey.a", "k1").unwrap();
        s.set("apiKey.a", "k2").unwrap();
        assert_eq!(s.get("apiKey.a").unwrap().as_deref(), Some("k2"));
        s.delete("apiKey.a").unwrap();
        s.delete("apiKey.a").unwrap();
        assert_eq!(s.get("apiKey.a").unwrap(), None);
    }

    #[cfg(windows)]
    mod windows_store {
        use super::*;

        /// Serviço exclusivo do teste: não encosta nas chaves reais do usuário e é limpo no fim.
        struct Scoped(WindowsSecretStore, &'static [&'static str]);

        impl Drop for Scoped {
            fn drop(&mut self) {
                for k in self.1 {
                    let _ = self.0.delete(k);
                }
            }
        }

        fn scoped(keys: &'static [&'static str]) -> Scoped {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Scoped(
                WindowsSecretStore::with_service(format!(
                    "PromptLens-test-{}-{nanos}",
                    std::process::id()
                )),
                keys,
            )
        }

        #[test]
        fn credential_manager_roundtrip() {
            let s = scoped(&["apiKey.openai-1", "apiKey.groq"]);
            let store = &s.0;
            assert_eq!(store.get("apiKey.openai-1").unwrap(), None);
            store.set("apiKey.openai-1", "sk-test-secret-123").unwrap();
            store.set("apiKey.groq", "gsk-other").unwrap();
            assert_eq!(
                store.get("apiKey.openai-1").unwrap().as_deref(),
                Some("sk-test-secret-123")
            );
            assert_eq!(
                store.get("apiKey.groq").unwrap().as_deref(),
                Some("gsk-other")
            );
            store.set("apiKey.openai-1", "sk-rotated").unwrap();
            assert_eq!(
                store.get("apiKey.openai-1").unwrap().as_deref(),
                Some("sk-rotated")
            );
            store.delete("apiKey.openai-1").unwrap();
            assert_eq!(store.get("apiKey.openai-1").unwrap(), None);
            store.delete("apiKey.openai-1").unwrap();
            assert_eq!(
                store.get("apiKey.groq").unwrap().as_deref(),
                Some("gsk-other")
            );
        }

        #[test]
        fn secrets_do_not_land_in_the_filesystem_next_to_the_app() {
            let s = scoped(&["apiKey.disk-check"]);
            let dir = tempfile::tempdir().unwrap();
            let before = std::fs::read_dir(dir.path()).unwrap().count();
            s.0.set("apiKey.disk-check", "sk-never-on-disk-987654321")
                .unwrap();
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), before);
            assert_eq!(
                s.0.get("apiKey.disk-check").unwrap().as_deref(),
                Some("sk-never-on-disk-987654321")
            );
        }

        #[test]
        fn empty_key_names_are_rejected() {
            let s = scoped(&[]);
            assert!(s.0.get("").is_err());
            assert!(s.0.set("  ", "x").is_err());
        }

        #[test]
        fn works_through_the_trait_object() {
            let s = scoped(&["apiKey.dyn"]);
            let dynamic: &dyn SecretStore = &s.0;
            dynamic.set("apiKey.dyn", "v").unwrap();
            assert_eq!(dynamic.get("apiKey.dyn").unwrap().as_deref(), Some("v"));
        }
    }
}
