//! Acesso síncrono ao disco, ao Credential Manager e ao motor de contexto.
//!
//! Tudo aqui é **bloqueante**: a interface só chama estas funções dentro de tarefas em segundo
//! plano (`background_executor` ou runtime do núcleo), nunca na thread de UI do GPUI.

use crate::prefs::Prefs;
use promptlens_core::cli_runner::{CliKind, DetectedCli, detect_installed_clis};
use promptlens_core::context::{ContextEngine, Level};
use promptlens_core::fallback::Telemetry;
use promptlens_core::presets::{KeySource, Profile, resolve_key};
use promptlens_core::quick::QuickLibrary;
use promptlens_core::rules::{Rule, Structure};
use promptlens_core::storage::{Project, Settings, Storage};
use promptlens_platform::autostart::is_autostart_enabled;
use promptlens_platform::secrets::EnvKeyFallback;
use promptlens_platform::secrets::WindowsSecretStore;
use promptlens_platform::traits::SecretStore;
use promptlens_platform::windows::RegistryRunKey;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Backend {
    pub storage: Storage,
    pub secrets: WindowsSecretStore,
    pub engine: Arc<ContextEngine>,
}

/// Fotografia de tudo o que a UI mostra, lida do disco de uma vez.
#[derive(Clone)]
pub struct Snapshot {
    #[expect(
        dead_code,
        reason = "pasta de dados exposta no snapshot, ainda sem leitor"
    )]
    pub dir: PathBuf,
    pub settings: Settings,
    pub prefs: Prefs,
    pub projects: Vec<Project>,
    pub profiles: Vec<Profile>,
    pub rules: Vec<Rule>,
    pub structures: Vec<Structure>,
    pub quick: QuickLibrary,
    pub clis: Vec<DetectedCli>,
    pub telemetry: Telemetry,
    pub key_sources: HashMap<String, KeySource>,
    pub history_count: i64,
    pub warnings: Vec<String>,
}

impl Backend {
    pub fn open() -> Result<(Arc<Backend>, Snapshot), String> {
        let storage = Storage::open(Storage::default_dir()).map_err(|e| e.to_string())?;
        let backend = Arc::new(Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
        });
        let snapshot = backend.snapshot();
        Ok((backend, snapshot))
    }

    /// Sync silencioso com o arquivo configurado (se houver). Erros viram `None`: o aviso fica por
    /// conta do botão "Sincronizar agora".
    pub fn auto_sync(&self) -> Option<promptlens_core::storage::sync::SyncReport> {
        let path = self
            .storage
            .settings()
            .ok()?
            .sync_file_path
            .filter(|p| !p.trim().is_empty())?;
        self.storage
            .sync_with_file(std::path::Path::new(&path))
            .ok()
    }

    /// Relê tudo. Um arquivo corrompido vira aviso e valor padrão: a UI nunca falha por isso.
    pub fn snapshot(&self) -> Snapshot {
        let mut warnings = Vec::new();
        let mut keep = |what: &str, r: Result<(), String>| {
            if let Err(e) = r {
                warnings.push(format!("{what}: {e}"));
            }
        };
        let settings = self.storage.settings().unwrap_or_else(|e| {
            keep("settings", Err(e.to_string()));
            Settings::default()
        });
        let profiles = self.storage.profiles().unwrap_or_else(|e| {
            keep("profiles", Err(e.to_string()));
            Vec::new()
        });
        let key_sources = self.key_sources(&profiles, settings.allow_env_keys);
        let mut prefs = Prefs::load(self.storage.dir());
        // O registro é a fonte da verdade do "Iniciar com o Windows" (o usuário pode ter mexido).
        if let Ok(exe) = std::env::current_exe()
            && let Ok(on) = is_autostart_enabled(&RegistryRunKey::default(), &exe)
        {
            prefs.start_with_windows = on;
        }
        Snapshot {
            dir: self.storage.dir().to_path_buf(),
            prefs,
            projects: self.storage.projects().unwrap_or_default(),
            rules: self.storage.rules().unwrap_or_default(),
            structures: self.storage.structures().unwrap_or_default(),
            quick: self.storage.quick().unwrap_or_default(),
            clis: detect_installed_clis(),
            telemetry: self.storage.telemetry().unwrap_or_default(),
            history_count: self.storage.history().and_then(|h| h.count()).unwrap_or(0),
            settings,
            profiles,
            key_sources,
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
}
