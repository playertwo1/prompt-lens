//! Acesso síncrono ao disco, ao Credential Manager e ao motor de contexto.
//!
//! Tudo aqui é **bloqueante**: a interface só chama estas funções dentro de tarefas em segundo
//! plano (`background_executor` ou runtime do núcleo), nunca na thread de UI do GPUI.

use crate::prefs::Prefs;
use promptlens_core::attachments::RedactedAttachment;
use promptlens_core::cli_runner::{CliKind, DetectedCli, detect_installed_clis};
use promptlens_core::context::{ContextEngine, Level};
use promptlens_core::error::LlmError;
use promptlens_core::fallback::Telemetry;
use promptlens_core::presets::{
    EnvKeyFallback, KeySource, Profile, detect_present_env_vars, resolve_key,
};
use promptlens_core::providers::{HttpClient, build_client};
use promptlens_core::quick::QuickLibrary;
use promptlens_core::rules::{Rule, Structure};
use promptlens_core::storage::sync::SyncReport;
use promptlens_core::storage::{
    Project, ProjectFilters, Settings, Storage, backup_corrupt_file, canonical_project_key,
};
use promptlens_platform::autostart::is_autostart_enabled;
use promptlens_platform::secrets::WindowsSecretStore;
use promptlens_platform::traits::SecretStore;
use promptlens_platform::windows::RegistryRunKey;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REDACTED_TEMP_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

pub struct Backend {
    pub storage: Storage,
    pub secrets: WindowsSecretStore,
    pub engine: Arc<ContextEngine>,
    http_client: Mutex<Option<HttpClient>>,
}

/// Fotografia de tudo o que a UI mostra, lida do disco de uma vez.
#[derive(Clone)]
pub struct Snapshot {
    pub settings: Settings,
    pub prefs: Prefs,
    pub projects: Vec<Project>,
    pub project_filters: BTreeMap<String, ProjectFilters>,
    pub profiles: Vec<Profile>,
    pub rules: Vec<Rule>,
    pub structures: Vec<Structure>,
    pub quick: QuickLibrary,
    pub clis: Vec<DetectedCli>,
    pub telemetry: Telemetry,
    pub key_sources: HashMap<String, KeySource>,
    pub detected_env_vars: Vec<&'static str>,
    pub history_count: i64,
    pub warnings: Vec<String>,
}

/// Domínios sincronizados por arquivo (`rules`, `structures`, `quick`).
#[derive(Clone)]
pub struct SyncedDomains {
    pub rules: Vec<Rule>,
    pub structures: Vec<Structure>,
    pub quick: QuickLibrary,
    pub warnings: Vec<String>,
}

/// Garante que todo projeto carregado tenha `key` canônica preenchida (compatibilidade com JSON antigo).
pub fn backfill_project_keys(projects: &mut [Project]) {
    for p in projects {
        if p.key.is_empty() {
            p.key = canonical_project_key(std::path::Path::new(&p.path));
        }
    }
}

impl Backend {
    pub fn open() -> Result<(Arc<Backend>, Snapshot), String> {
        let _ = RedactedAttachment::prune_older_than(REDACTED_TEMP_MAX_AGE);
        let storage = Storage::open(Storage::default_dir()).map_err(|e| e.to_string())?;
        let backend = Arc::new(Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
        });
        let snapshot = backend.snapshot();
        Ok((backend, snapshot))
    }

    /// Retorna o cliente HTTP compartilhado, construindo-o sob demanda na primeira chamada.
    pub fn http_client(&self) -> Result<HttpClient, LlmError> {
        let mut slot = self
            .http_client
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(client) = slot.as_ref() {
            return Ok(client.clone());
        }
        let client = build_client()?;
        *slot = Some(client.clone());
        Ok(client)
    }

    /// Sync automático com o arquivo configurado (se houver). Retorna `None` quando o sync não está
    /// configurado, ou `Some(Result)` para a UI reportar falhas e reagir a itens recebidos.
    pub fn auto_sync(&self) -> Option<Result<SyncReport, String>> {
        let path = self
            .storage
            .settings()
            .ok()?
            .sync_file_path
            .filter(|p| !p.trim().is_empty())?;
        Some(
            self.storage
                .sync_with_file(std::path::Path::new(&path))
                .map_err(|e| e.to_string()),
        )
    }

    fn load_store<T: Default>(
        &self,
        file: Option<&str>,
        label: &str,
        load: impl FnOnce() -> promptlens_core::storage::Result<T>,
        warnings: &mut Vec<String>,
    ) -> T {
        match load() {
            Ok(value) => value,
            Err(error) => {
                if let Some(name) = file {
                    backup_corrupt_file(&self.storage.dir().join(name));
                }
                warnings.push(format!("{label}: {error}"));
                T::default()
            }
        }
    }

    /// Relê apenas os domínios sincronizados (`rules`, `structures`, `quick`).
    pub fn synced_domains(&self) -> SyncedDomains {
        let mut warnings = Vec::new();
        let rules = self.load_store(
            Some("rules.json"),
            "rules",
            || self.storage.rules(),
            &mut warnings,
        );
        let structures = self.load_store(
            Some("structures.json"),
            "structures",
            || self.storage.structures(),
            &mut warnings,
        );
        let quick = self.load_store(
            Some("quick.json"),
            "quick",
            || self.storage.quick(),
            &mut warnings,
        );
        SyncedDomains {
            rules,
            structures,
            quick,
            warnings,
        }
    }

    /// Relê tudo. Um arquivo corrompido é copiado para `.corrupt.bak`, vira aviso e valor padrão:
    /// a UI nunca falha nem destrói os dados originais por isso.
    pub fn snapshot(&self) -> Snapshot {
        let mut warnings = Vec::new();
        let settings = self.load_store(
            Some("settings.json"),
            "settings",
            || self.storage.settings(),
            &mut warnings,
        );
        let profiles = self.load_store(
            Some("profiles.json"),
            "profiles",
            || self.storage.profiles(),
            &mut warnings,
        );
        let key_sources = self.key_sources(&profiles, settings.allow_env_keys);
        let mut prefs = Prefs::load(self.storage.dir());
        // O registro é a fonte da verdade do "Iniciar com o Windows" (o usuário pode ter mexido).
        if let Ok(exe) = std::env::current_exe()
            && let Ok(on) = is_autostart_enabled(&RegistryRunKey::default(), &exe)
        {
            prefs.start_with_windows = on;
        }
        let mut projects = self.load_store(
            Some("projects.json"),
            "projects",
            || self.storage.projects(),
            &mut warnings,
        );
        backfill_project_keys(&mut projects);
        let project_filters = self.load_store(
            Some("project_filters.json"),
            "project_filters",
            || self.storage.all_project_filters(),
            &mut warnings,
        );
        let rules = self.load_store(
            Some("rules.json"),
            "rules",
            || self.storage.rules(),
            &mut warnings,
        );
        let structures = self.load_store(
            Some("structures.json"),
            "structures",
            || self.storage.structures(),
            &mut warnings,
        );
        let quick = self.load_store(
            Some("quick.json"),
            "quick",
            || self.storage.quick(),
            &mut warnings,
        );
        let telemetry = self.load_store(
            Some("telemetry.json"),
            "telemetry",
            || self.storage.telemetry(),
            &mut warnings,
        );
        let history_count = self.load_store(
            None,
            "history",
            || self.storage.history().and_then(|h| h.count()),
            &mut warnings,
        );
        Snapshot {
            prefs,
            projects,
            project_filters,
            rules,
            structures,
            quick,
            clis: detect_installed_clis(),
            telemetry,
            history_count,
            settings,
            profiles,
            key_sources,
            detected_env_vars: detect_present_env_vars(),
            warnings,
        }
    }

    pub fn key_sources(&self, profiles: &[Profile], allow_env: bool) -> HashMap<String, KeySource> {
        let env = EnvKeyFallback::new(allow_env);
        profiles
            .iter()
            .map(|p| {
                let resolved = resolve_key(
                    p,
                    |k| self.secrets.get(k).ok().flatten(),
                    |v| env.get(v),
                    allow_env,
                );
                (p.id.clone(), resolved.source)
            })
            .collect()
    }
}

pub fn level_from_str(s: &str) -> Level {
    match s {
        "off" => Level::Off,
        "basic" => Level::Basic,
        "deep" => Level::Deep,
        "max" => Level::Max,
        _ => Level::Standard,
    }
}

pub const LEVELS: [Level; 5] = [
    Level::Off,
    Level::Basic,
    Level::Standard,
    Level::Deep,
    Level::Max,
];

/// Perfis sintéticos (em memória) para as CLIs detectadas, usados quando nada foi salvo ainda.
pub fn profiles_from_clis(clis: &[DetectedCli]) -> Vec<Profile> {
    let order = [CliKind::ClaudeCode, CliKind::Codex, CliKind::AgyCli];
    order
        .iter()
        .filter(|k| clis.iter().any(|c| c.kind == **k))
        .map(|k| Profile::from_preset(&format!("auto-{}", k.preset_id()), k.preset_id()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_round_trip() {
        for level in LEVELS {
            assert_eq!(level_from_str(level.as_str()), level);
        }
        assert_eq!(level_from_str("???"), Level::Standard);
    }

    #[test]
    fn synthetic_profiles_follow_the_cli_order() {
        let clis = vec![
            DetectedCli {
                kind: CliKind::AgyCli,
                binary: "agy".into(),
                path: "a".into(),
            },
            DetectedCli {
                kind: CliKind::ClaudeCode,
                binary: "claude".into(),
                path: "c".into(),
            },
        ];
        let ids: Vec<_> = profiles_from_clis(&clis)
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, ["auto-claude-code", "auto-agy-cli"]);
    }

    #[test]
    fn backfill_project_keys_populates_only_empty_keys() {
        let mut list = vec![
            Project {
                key: String::new(),
                name: "a".into(),
                path: "C:/Work/App/".into(),
                pinned: false,
                last_used_ms: 1,
            },
            Project {
                key: "existing-key".into(),
                name: "b".into(),
                path: "C:/Other".into(),
                pinned: false,
                last_used_ms: 2,
            },
        ];
        backfill_project_keys(&mut list);
        assert!(!list[0].key.is_empty());
        assert_eq!(list[1].key, "existing-key");
    }

    #[test]
    fn snapshot_backs_up_corrupt_json_and_records_warnings() {
        let dir =
            std::env::temp_dir().join(format!("promptlens-backend-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        std::fs::write(storage.dir().join("rules.json"), "{not valid json").unwrap();
        std::fs::write(storage.dir().join("quick.json"), "[broken").unwrap();
        let backend = Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
        };
        let snap = backend.snapshot();
        assert!(
            snap.warnings.iter().any(|w| w.starts_with("rules:")),
            "{:?}",
            snap.warnings
        );
        assert!(
            snap.warnings.iter().any(|w| w.starts_with("quick:")),
            "{:?}",
            snap.warnings
        );
        let backups: Vec<_> = std::fs::read_dir(backend.storage.dir())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".corrupt.bak"))
            .collect();
        assert_eq!(backups.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_client_is_initialized_lazily_and_reused_across_calls() {
        let dir =
            std::env::temp_dir().join(format!("promptlens-backend-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        let backend = Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
        };

        assert!(backend.http_client.lock().unwrap().is_none());

        let first = backend.http_client().unwrap();
        assert!(backend.http_client.lock().unwrap().is_some());
        let _completer = promptlens_core::fallback::DefaultCompleter::with_client(first);

        let second = backend.http_client().unwrap();
        let _second_completer = promptlens_core::fallback::DefaultCompleter::with_client(second);
        assert!(backend.http_client.lock().unwrap().is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_client_recovers_from_poisoned_mutex() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-backend-http-poison-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        let backend = Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
        };

        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = backend.http_client.lock().unwrap();
            panic!("poison http_client mutex");
        }));
        assert!(backend.http_client.lock().is_err());

        let client = backend.http_client().unwrap();
        let _completer = promptlens_core::fallback::DefaultCompleter::with_client(client);
        assert!(
            backend
                .http_client
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_some()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
