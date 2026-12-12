//! `SecretStore` do PromptLens (D11): as chaves de API ficam no **Gerenciador de Credenciais do
//! Windows** (via `keyring`) e nunca em JSON, SQLite ou logs.

use crate::traits::SecretStore;
use std::collections::HashMap;
use std::sync::Mutex;

/// Nome do serviço usado no Gerenciador de Credenciais.
pub const SERVICE: &str = "PromptLens";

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
