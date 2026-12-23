//! Acesso síncrono ao disco, ao Credential Manager e ao motor de contexto.
//!
//! Tudo aqui é **bloqueante**: a interface só chama estas funções dentro de tarefas em segundo
//! plano (`background_executor` ou runtime do núcleo), nunca na thread de UI do GPUI.

use crate::prefs::Prefs;
use promptlens_core::agent_hub::{AgentHub, HubConfig};
use promptlens_core::attachments::{AttachmentStore, RedactedAttachment};
use promptlens_core::cli_runner::{CliKind, DetectedCli, detect_installed_clis};
use promptlens_core::context::{ContextEngine, Level};
use promptlens_core::error::LlmError;
use promptlens_core::eval_structure::EvalCase;
use promptlens_core::fallback::Telemetry;
use promptlens_core::presets::{
    EnvKeyFallback, KeySource, Profile, detect_present_env_vars, resolve_key,
};
use promptlens_core::providers::{HttpClient, build_client};
use promptlens_core::quick::QuickLibrary;
use promptlens_core::rules::{Rule, Structure};
use promptlens_core::storage::sync::SyncReport;
use promptlens_core::storage::{
    Project, ProjectFilters, Settings, Storage, StorageError, SyncScope, backup_corrupt_file,
    canonical_project_key,
};
use promptlens_core::tools_mcp::McpConfigStore;
use promptlens_platform::autostart::is_autostart_enabled;
use promptlens_platform::secrets::WindowsSecretStore;
use promptlens_platform::traits::SecretStore;
use promptlens_platform::windows::RegistryRunKey;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant, SystemTime};

const REDACTED_TEMP_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const ATTACHMENTS_MAX_AGE: Duration = REDACTED_TEMP_MAX_AGE;

static LAST_REDACTED_PRUNE: Mutex<Option<Instant>> = Mutex::new(None);
static ATTACHMENTS_PRUNE_ONCE: Once = Once::new();

fn prune_attachments_with(once: &Once, storage: &Storage) -> Option<usize> {
    let mut removed = None;
    once.call_once(|| {
        removed = Some(AttachmentStore::new(storage).prune_older_than(ATTACHMENTS_MAX_AGE));
    });
    removed
}

fn prune_attachments_once(storage: &Storage) {
    let _ = prune_attachments_with(&ATTACHMENTS_PRUNE_ONCE, storage);
}

fn should_prune_redacted_at(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|prev| now.saturating_duration_since(prev) >= REDACTED_TEMP_MAX_AGE)
}

/// Limpa anexos temporários mascarados no máximo uma vez por processo / a cada 24 h.
pub fn prune_redacted_if_due() -> bool {
    let now = Instant::now();
    let due = {
        let mut slot = LAST_REDACTED_PRUNE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if should_prune_redacted_at(*slot, now) {
            *slot = Some(now);
            true
        } else {
            false
        }
    };
    if due {
        let _ = RedactedAttachment::prune_older_than(REDACTED_TEMP_MAX_AGE);
    }
    due
}

/// Metadados mínimos de um arquivo JSON para detectar alterações externas sem reler o disco inteiro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

impl FileStamp {
    pub fn read(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self {
            modified: meta.modified().ok(),
            len: meta.len(),
        })
    }
}

/// Carimbos de todos os arquivos JSON gerenciados pelo `Backend`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StorageFileStamps {
    pub settings: Option<FileStamp>,
    pub prefs: Option<FileStamp>,
    pub projects: Option<FileStamp>,
    pub project_filters: Option<FileStamp>,
    pub profiles: Option<FileStamp>,
    pub rules: Option<FileStamp>,
    pub structures: Option<FileStamp>,
    pub eval_cases: Option<FileStamp>,
    pub quick: Option<FileStamp>,
    pub telemetry: Option<FileStamp>,
    pub mcp_servers: Option<FileStamp>,
}

impl StorageFileStamps {
    pub fn capture(dir: &Path) -> Self {
        Self {
            settings: FileStamp::read(&dir.join("settings.json")),
            prefs: FileStamp::read(&dir.join(Prefs::FILE)),
            projects: FileStamp::read(&dir.join("projects.json")),
            project_filters: FileStamp::read(&dir.join("project_filters.json")),
            profiles: FileStamp::read(&dir.join("profiles.json")),
            rules: FileStamp::read(&dir.join("rules.json")),
            structures: FileStamp::read(&dir.join("structures.json")),
            eval_cases: FileStamp::read(&dir.join("eval_cases.json")),
            quick: FileStamp::read(&dir.join("quick.json")),
            telemetry: FileStamp::read(&dir.join("telemetry.json")),
            mcp_servers: FileStamp::read(&dir.join(McpConfigStore::FILE)),
        }
    }
}

pub struct Backend {
    pub storage: Storage,
    pub secrets: WindowsSecretStore,
    pub engine: Arc<ContextEngine>,
    http_client: Mutex<Option<HttpClient>>,
    agents: Mutex<Option<Arc<AgentHub>>>,
}

/// Domínio de armazenamento local cuja leitura falhou e caiu nos valores padrão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageDomain {
    Settings,
    Profiles,
    Projects,
    ProjectFilters,
    Rules,
    Structures,
    EvalCases,
    Quick,
    Telemetry,
    History,
    McpServers,
}

/// Categoria técnica do aviso ao carregar um domínio local (a causa bruta é registrada em `stderr`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageWarningKind {
    Io,
    Json,
    Sql,
    Other,
}

impl StorageWarningKind {
    pub fn from_error(error: &StorageError) -> Self {
        match error {
            StorageError::Io(_) => Self::Io,
            StorageError::Json(_) => Self::Json,
            StorageError::Sql(_) => Self::Sql,
            StorageError::InsideRepository(_)
            | StorageError::SecretDetected(_)
            | StorageError::InvalidProfile(_)
            | StorageError::NotFound
            | StorageError::UnsupportedSyncVersion(_) => Self::Other,
        }
    }
}

/// Aviso estruturado de falha ao carregar um arquivo local (formatado em `i18n`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StorageLoadWarning {
    pub domain: StorageDomain,
    pub kind: StorageWarningKind,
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
    pub eval_cases: Vec<EvalCase>,
    pub quick: QuickLibrary,
    pub clis: Vec<DetectedCli>,
    pub telemetry: Telemetry,
    pub mcp_config: McpConfigStore,
    pub key_sources: HashMap<String, KeySource>,
    pub detected_env_vars: Vec<&'static str>,
    pub history_count: i64,
    pub warnings: Vec<StorageLoadWarning>,
}

/// Alterações externas detectadas em segundo plano após uma reabertura quente.
#[derive(Default)]
pub struct RevalidationDelta {
    pub settings: Option<Settings>,
    pub prefs: Option<Prefs>,
    pub autostart: Option<bool>,
    pub projects: Option<Vec<Project>>,
    pub project_filters: Option<BTreeMap<String, ProjectFilters>>,
    pub profiles: Option<Vec<Profile>>,
    pub key_sources: Option<HashMap<String, KeySource>>,
    pub detected_env_vars: Option<Vec<&'static str>>,
    pub rules: Option<Vec<Rule>>,
    pub structures: Option<Vec<Structure>>,
    pub eval_cases: Option<Vec<EvalCase>>,
    pub quick: Option<QuickLibrary>,
    pub telemetry: Option<Telemetry>,
    pub mcp_config: Option<McpConfigStore>,
    pub clis: Vec<DetectedCli>,
    pub file_stamps: StorageFileStamps,
    pub warnings: Vec<StorageLoadWarning>,
}

/// Domínios sincronizados por arquivo (`rules`, `structures`, `quick`, `project_filters`).
/// Apenas os domínios efetivamente recarregados vêm preenchidos (`Some`).
#[derive(Clone, Default)]
pub struct SyncedDomains {
    pub rules: Option<Vec<Rule>>,
    pub structures: Option<Vec<Structure>>,
    pub quick: Option<QuickLibrary>,
    pub project_filters: Option<BTreeMap<String, ProjectFilters>>,
    pub warnings: Vec<StorageLoadWarning>,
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
    #[cfg(test)]
    pub(crate) fn for_test(storage: Storage) -> Arc<Self> {
        Arc::new(Self {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
            agents: Mutex::new(None),
        })
    }

    pub fn open() -> Result<(Arc<Backend>, Snapshot, StorageFileStamps), StorageError> {
        prune_redacted_if_due();
        let storage = Storage::open(Storage::default_dir())?;
        prune_attachments_once(&storage);
        let backend = Arc::new(Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
            agents: Mutex::new(None),
        });
        let file_stamps = StorageFileStamps::capture(backend.storage.dir());
        let snapshot = backend.snapshot();
        Ok((backend, snapshot, file_stamps))
    }

    #[cfg(test)]
    pub fn new_for_test(storage: Storage) -> Arc<Self> {
        Arc::new(Self {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
            agents: Mutex::new(None),
        })
    }

    /// Revalida em segundo plano o registro de autostart, as CLIs instaladas e apenas os JSONs
    /// cujo carimbo mudou desde o último snapshot. Mantém o backup `.corrupt.bak` e os avisos.
    pub fn revalidate(
        &self,
        prev_stamps: &StorageFileStamps,
        current_settings: &Settings,
        current_profiles: &[Profile],
    ) -> RevalidationDelta {
        prune_redacted_if_due();
        let file_stamps = StorageFileStamps::capture(self.storage.dir());
        let mut delta = RevalidationDelta {
            clis: detect_installed_clis(),
            file_stamps: file_stamps.clone(),
            ..Default::default()
        };
        if let Ok(exe) = std::env::current_exe()
            && let Ok(on) = is_autostart_enabled(&RegistryRunKey::default(), &exe)
        {
            delta.autostart = Some(on);
        }
        if file_stamps.settings != prev_stamps.settings {
            delta.settings = Some(self.load_store(
                Some("settings.json"),
                StorageDomain::Settings,
                || self.storage.settings(),
                &mut delta.warnings,
            ));
        }
        if file_stamps.prefs != prev_stamps.prefs {
            let mut prefs = Prefs::load(self.storage.dir());
            if let Some(on) = delta.autostart {
                prefs.start_with_windows = on;
            }
            delta.prefs = Some(prefs);
        }
        if file_stamps.projects != prev_stamps.projects {
            let mut projects = self.load_store(
                Some("projects.json"),
                StorageDomain::Projects,
                || self.storage.projects(),
                &mut delta.warnings,
            );
            backfill_project_keys(&mut projects);
            delta.projects = Some(projects);
        }
        if file_stamps.project_filters != prev_stamps.project_filters {
            delta.project_filters = Some(self.load_store(
                Some("project_filters.json"),
                StorageDomain::ProjectFilters,
                || self.storage.all_project_filters(),
                &mut delta.warnings,
            ));
        }
        if file_stamps.profiles != prev_stamps.profiles {
            delta.profiles = Some(self.load_store(
                Some("profiles.json"),
                StorageDomain::Profiles,
                || self.storage.profiles(),
                &mut delta.warnings,
            ));
        }
        if file_stamps.rules != prev_stamps.rules {
            delta.rules = Some(self.load_store(
                Some("rules.json"),
                StorageDomain::Rules,
                || self.storage.rules(),
                &mut delta.warnings,
            ));
        }
        if file_stamps.structures != prev_stamps.structures {
            delta.structures = Some(self.load_store(
                Some("structures.json"),
                StorageDomain::Structures,
                || self.storage.structures(),
                &mut delta.warnings,
            ));
        }
        if file_stamps.eval_cases != prev_stamps.eval_cases {
            delta.eval_cases = Some(self.load_store(
                Some("eval_cases.json"),
                StorageDomain::EvalCases,
                || self.storage.eval_cases(),
                &mut delta.warnings,
            ));
        }
        if file_stamps.quick != prev_stamps.quick {
            delta.quick = Some(self.load_store(
                Some("quick.json"),
                StorageDomain::Quick,
                || self.storage.quick(),
                &mut delta.warnings,
            ));
        }
        if file_stamps.telemetry != prev_stamps.telemetry {
            delta.telemetry = Some(self.load_store(
                Some("telemetry.json"),
                StorageDomain::Telemetry,
                || self.storage.telemetry(),
                &mut delta.warnings,
            ));
        }
        if file_stamps.mcp_servers != prev_stamps.mcp_servers {
            delta.mcp_config = Some(self.load_store(
                Some(McpConfigStore::FILE),
                StorageDomain::McpServers,
                || McpConfigStore::load(self.storage.dir()),
                &mut delta.warnings,
            ));
        }
        if delta.profiles.is_some() || delta.settings.is_some() {
            let eff_settings = delta.settings.as_ref().unwrap_or(current_settings);
            let eff_profiles = delta.profiles.as_deref().unwrap_or(current_profiles);
            delta.key_sources = Some(self.key_sources(eff_profiles, eff_settings.allow_env_keys));
            delta.detected_env_vars = Some(detect_present_env_vars());
        }
        delta
    }

    /// Retorna o cliente HTTP compartilhado deste `Backend`, inicializado sob demanda.
    pub fn http_client(&self) -> Result<HttpClient, LlmError> {
        let mut guard = self.http_client.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(client) = guard.as_ref() {
            return Ok(client.clone());
        }
        let client = build_client()?;
        *guard = Some(client.clone());
        Ok(client)
    }

    /// Serviço de agentes do processo, aberto no primeiro uso com `config`. Bloqueia.
    pub fn agents(&self, config: HubConfig) -> Option<Arc<AgentHub>> {
        let mut guard = self.agents.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = crate::agents::open(self, config);
        }
        guard.clone()
    }

    /// Grava já as conversas pendentes, antes de encerrar o processo. Bloqueia.
    pub fn save_agents(&self) {
        let hub = self
            .agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(hub) = hub {
            hub.save_now();
        }
    }

    /// Sync automático com o arquivo configurado (se houver). Retorna `None` quando o sync não está
    /// configurado ou nenhum domínio está ativo em `scope`, ou `Some(Result)` para a UI reportar
    /// falhas e reagir a itens recebidos.
    pub fn auto_sync(&self, scope: SyncScope) -> Option<Result<SyncReport, StorageError>> {
        if !scope.any() {
            return None;
        }
        let path = self
            .storage
            .settings()
            .ok()?
            .sync_file_path
            .filter(|p| !p.trim().is_empty())?;
        Some(
            self.storage
                .sync_with_file_with_scope(std::path::Path::new(&path), scope),
        )
    }

    fn load_store<T: Default>(
        &self,
        file: Option<&str>,
        domain: StorageDomain,
        load: impl FnOnce() -> promptlens_core::storage::Result<T>,
        warnings: &mut Vec<StorageLoadWarning>,
    ) -> T {
        match load() {
            Ok(value) => value,
            Err(error) => {
                eprintln!("PromptLens: failed to load {domain:?}: {error}");
                if let Some(name) = file {
                    backup_corrupt_file(&self.storage.dir().join(name));
                }
                warnings.push(StorageLoadWarning {
                    domain,
                    kind: StorageWarningKind::from_error(&error),
                });
                T::default()
            }
        }
    }

    /// Relê todos os domínios sincronizados (`rules`, `structures`, `quick`, `project_filters`).
    pub fn synced_domains(&self) -> SyncedDomains {
        self.synced_domains_for_scope(SyncScope::default())
    }

    /// Relê apenas os domínios sincronizados ativos em `scope` (`rules`, `structures`, `quick`, `project_filters`).
    pub fn synced_domains_for_scope(&self, scope: SyncScope) -> SyncedDomains {
        self.synced_domains_for_reload(scope, scope.any())
    }

    /// Relê os domínios sincronizados ativos em `scope` e, independentemente, `project_filters`
    /// quando `include_project_filters` é `true`.
    pub fn synced_domains_for_reload(
        &self,
        scope: SyncScope,
        include_project_filters: bool,
    ) -> SyncedDomains {
        let mut warnings = Vec::new();
        let project_filters = include_project_filters.then(|| {
            self.load_store(
                Some("project_filters.json"),
                StorageDomain::ProjectFilters,
                || self.storage.all_project_filters(),
                &mut warnings,
            )
        });
        let rules = scope.rules.then(|| {
            self.load_store(
                Some("rules.json"),
                StorageDomain::Rules,
                || self.storage.rules(),
                &mut warnings,
            )
        });
        let structures = scope.structures.then(|| {
            self.load_store(
                Some("structures.json"),
                StorageDomain::Structures,
                || self.storage.structures(),
                &mut warnings,
            )
        });
        let quick = scope.quick_prompts.then(|| {
            self.load_store(
                Some("quick.json"),
                StorageDomain::Quick,
                || self.storage.quick(),
                &mut warnings,
            )
        });
        SyncedDomains {
            rules,
            structures,
            quick,
            project_filters,
            warnings,
        }
    }

    /// Relê tudo. Um arquivo corrompido é copiado para `.corrupt.bak`, vira aviso e valor padrão:
    /// a UI nunca falha nem destrói os dados originais por isso.
    pub fn snapshot(&self) -> Snapshot {
        let mut warnings = Vec::new();
        let settings = self.load_store(
            Some("settings.json"),
            StorageDomain::Settings,
            || self.storage.settings(),
            &mut warnings,
        );
        let profiles = self.load_store(
            Some("profiles.json"),
            StorageDomain::Profiles,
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
            StorageDomain::Projects,
            || self.storage.projects(),
            &mut warnings,
        );
        backfill_project_keys(&mut projects);
        let synced = self.synced_domains();
        warnings.extend(synced.warnings);
        let eval_cases = self.load_store(
            Some("eval_cases.json"),
            StorageDomain::EvalCases,
            || self.storage.eval_cases(),
            &mut warnings,
        );
        let telemetry = self.load_store(
            Some("telemetry.json"),
            StorageDomain::Telemetry,
            || self.storage.telemetry(),
            &mut warnings,
        );
        let mcp_config = self.load_store(
            Some(McpConfigStore::FILE),
            StorageDomain::McpServers,
            || McpConfigStore::load(self.storage.dir()),
            &mut warnings,
        );
        let history_count = self.load_store(
            None,
            StorageDomain::History,
            || self.storage.history().and_then(|h| h.count()),
            &mut warnings,
        );
        Snapshot {
            prefs,
            projects,
            project_filters: synced.project_filters.unwrap_or_default(),
            rules: synced.rules.unwrap_or_default(),
            structures: synced.structures.unwrap_or_default(),
            eval_cases,
            quick: synced.quick.unwrap_or_default(),
            clis: detect_installed_clis(),
            telemetry,
            mcp_config,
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
            agents: Mutex::new(None),
        };
        let snap = backend.snapshot();
        assert!(
            snap.warnings.iter().any(|w| {
                w.domain == StorageDomain::Rules && w.kind == StorageWarningKind::Json
            }),
            "{:?}",
            snap.warnings
        );
        assert!(
            snap.warnings.iter().any(|w| {
                w.domain == StorageDomain::Quick && w.kind == StorageWarningKind::Json
            }),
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
    fn snapshot_records_synced_domain_warnings_between_project_filters_and_telemetry() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-backend-warning-order-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        for name in [
            "project_filters.json",
            "rules.json",
            "structures.json",
            "quick.json",
            "telemetry.json",
        ] {
            std::fs::write(storage.dir().join(name), "{broken").unwrap();
        }
        let backend = Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
            agents: Mutex::new(None),
        };
        let snap = backend.snapshot();
        let domains: Vec<_> = snap.warnings.iter().map(|w| w.domain).collect();
        assert_eq!(
            domains,
            [
                StorageDomain::ProjectFilters,
                StorageDomain::Rules,
                StorageDomain::Structures,
                StorageDomain::Quick,
                StorageDomain::Telemetry,
            ],
            "{:?}",
            snap.warnings
        );
        assert!(
            snap.warnings
                .iter()
                .all(|w| w.kind == StorageWarningKind::Json),
            "{:?}",
            snap.warnings
        );
        let backups: Vec<_> = std::fs::read_dir(backend.storage.dir())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".corrupt.bak"))
            .collect();
        assert_eq!(backups.len(), 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn redacted_prune_runs_once_then_waits_24_hours() {
        let now = Instant::now();
        assert!(should_prune_redacted_at(None, now));
        assert!(!should_prune_redacted_at(Some(now), now));
        assert!(!should_prune_redacted_at(
            Some(now),
            now + Duration::from_secs(23 * 60 * 60)
        ));
        assert!(should_prune_redacted_at(
            Some(now),
            now + REDACTED_TEMP_MAX_AGE
        ));
    }

    #[test]
    fn attachments_prune_runs_once_per_guard_and_keeps_recent_files() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-backend-attach-prune-{}-{}",
            std::process::id(),
            promptlens_core::storage::new_id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        let store = AttachmentStore::new(&storage);

        let expired = store.save("old.txt", b"expired attachment").unwrap();
        let fresh = store.save("fresh.txt", b"recent attachment").unwrap();
        let old_mtime = SystemTime::now() - (ATTACHMENTS_MAX_AGE + Duration::from_secs(60));
        std::fs::File::options()
            .write(true)
            .open(&expired.path)
            .unwrap()
            .set_modified(old_mtime)
            .unwrap();

        let once = Once::new();
        assert_eq!(prune_attachments_with(&once, &storage), Some(1));
        assert!(!expired.path.exists(), "expired attachment must be pruned");
        assert!(fresh.path.exists(), "recent attachment must be preserved");

        // Second call with the same Once guard is a no-op even if another expired file appears.
        let second_expired = store.save("old2.txt", b"second expired").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&second_expired.path)
            .unwrap()
            .set_modified(old_mtime)
            .unwrap();
        assert_eq!(prune_attachments_with(&once, &storage), None);
        assert!(second_expired.path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn revalidate_reloads_only_modified_json_and_backs_up_corrupt_files() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-backend-revalidate-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        let backend = Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
            agents: Mutex::new(None),
        };
        let initial_settings = Settings::default();
        backend.storage.save_settings(&initial_settings).unwrap();
        let stamps = StorageFileStamps::capture(backend.storage.dir());

        // No external changes -> JSON fields in delta remain None.
        let clean = backend.revalidate(&stamps, &initial_settings, &[]);
        assert!(clean.settings.is_none());
        assert!(clean.rules.is_none());
        assert!(clean.quick.is_none());
        assert!(clean.warnings.is_empty());

        // Externally edit rules.json and corrupt quick.json.
        backend
            .storage
            .save_rules(vec![Rule {
                id: "r-ext".into(),
                text: "Always add regression tests".into(),
                scope: String::new(),
                enabled: true,
            }])
            .unwrap();
        std::fs::write(backend.storage.dir().join("quick.json"), "{broken").unwrap();

        let delta = backend.revalidate(&stamps, &initial_settings, &[]);
        assert!(delta.settings.is_none());
        assert_eq!(delta.rules.as_ref().map(Vec::len), Some(1));
        assert_eq!(delta.rules.as_ref().unwrap()[0].id, "r-ext");
        assert!(delta.quick.is_some());
        assert!(
            delta
                .warnings
                .iter()
                .any(|w| w.domain == StorageDomain::Quick && w.kind == StorageWarningKind::Json),
            "{:?}",
            delta.warnings
        );
        let backups: Vec<_> = std::fs::read_dir(backend.storage.dir())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".corrupt.bak"))
            .collect();
        assert_eq!(backups.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_client_reuses_keep_alive_connection_and_preserves_policy() {
        use promptlens_core::context::CancellationToken;
        use promptlens_core::error::ErrorCode;
        use promptlens_core::fallback::{Completer, CompletionRequest, DefaultCompleter};
        use promptlens_core::presets::ProviderKind;
        use promptlens_core::providers::{ApiConfig, fetch_models};
        use std::collections::VecDeque;
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct Reply {
            status: u16,
            body: &'static str,
            location: Option<&'static str>,
            delay: Duration,
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let connections = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let queue = Arc::new(Mutex::new(VecDeque::from([
            Reply {
                status: 200,
                body: r#"{"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]}"#,
                location: None,
                delay: Duration::ZERO,
            },
            Reply {
                status: 200,
                body: r#"{"data":[{"id":"local-model"}]}"#,
                location: None,
                delay: Duration::ZERO,
            },
            Reply {
                status: 302,
                body: r#"{"error":{"message":"redirect"}}"#,
                location: Some("http://127.0.0.1:1/never-follow"),
                delay: Duration::ZERO,
            },
            Reply {
                status: 200,
                body: r#"{"data":[]}"#,
                location: None,
                delay: Duration::from_secs(2),
            },
        ])));

        let conn_count = Arc::clone(&connections);
        let req_log = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                conn_count.fetch_add(1, Ordering::SeqCst);
                let queue = Arc::clone(&queue);
                let req_log = Arc::clone(&req_log);
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut acc = Vec::new();
                    let mut buf = [0u8; 4096];
                    loop {
                        let header_end = loop {
                            if let Some(p) = acc.windows(4).position(|w| w == b"\r\n\r\n") {
                                break Some(p + 4);
                            }
                            match stream.read(&mut buf) {
                                Ok(0) | Err(_) => break None,
                                Ok(n) => acc.extend_from_slice(&buf[..n]),
                            }
                        };
                        let Some(end) = header_end else { break };
                        let head = String::from_utf8_lossy(&acc[..end]).to_string();
                        let content_len = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        while acc.len() < end + content_len {
                            match stream.read(&mut buf) {
                                Ok(0) | Err(_) => return,
                                Ok(n) => acc.extend_from_slice(&buf[..n]),
                            }
                        }
                        let raw_req: Vec<u8> = acc.drain(..end + content_len).collect();
                        req_log
                            .lock()
                            .unwrap()
                            .push(String::from_utf8_lossy(&raw_req).to_string());

                        let Some(reply) = queue.lock().unwrap().pop_front() else {
                            break;
                        };
                        if !reply.delay.is_zero() {
                            std::thread::sleep(reply.delay);
                        }
                        let reason = match reply.status {
                            200 => "OK",
                            302 => "Found",
                            _ => "Error",
                        };
                        let location = reply
                            .location
                            .map(|v| format!("location: {v}\r\n"))
                            .unwrap_or_default();
                        let raw = format!(
                            "HTTP/1.1 {} {}\r\ncontent-type: application/json\r\n{}content-length: {}\r\nconnection: keep-alive\r\n\r\n{}",
                            reply.status,
                            reason,
                            location,
                            reply.body.len(),
                            reply.body
                        );
                        if stream.write_all(raw.as_bytes()).is_err() || stream.flush().is_err() {
                            break;
                        }
                    }
                });
            }
        });

        let dir = std::env::temp_dir().join(format!(
            "promptlens-backend-http-client-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        let backend = Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
            agents: Mutex::new(None),
        };
        assert!(backend.http_client.lock().unwrap().is_none());

        let mut profile = Profile::from_preset("local", "custom");
        profile.provider = ProviderKind::OpenAi;
        profile.base_url = base;
        profile.model = "local-model".into();

        promptlens_core::runtime::shared().block_on(async {
            let completer = DefaultCompleter::with_client(backend.http_client().unwrap());
            let req = CompletionRequest {
                system: "sys".into(),
                user: "usr".into(),
                ..Default::default()
            };
            let cancel = CancellationToken::new();
            let out = completer
                .complete(&profile, None, &req, Duration::from_secs(5), &cancel, None)
                .await
                .unwrap();
            assert_eq!(out.text, "ok");

            let cfg = ApiConfig::from_profile(&profile, None);
            let client = backend.http_client().unwrap();
            let models = fetch_models(&client, &cfg, Duration::from_secs(5))
                .await
                .unwrap();
            assert_eq!(models.len(), 1);
            assert_eq!(models[0].id, "local-model");
            assert_eq!(connections.load(Ordering::SeqCst), 1);

            let redirect_err = fetch_models(&client, &cfg, Duration::from_secs(5))
                .await
                .unwrap_err();
            assert_eq!(redirect_err.status, Some(302));
            assert_eq!(requests.lock().unwrap().len(), 3);
            assert_eq!(connections.load(Ordering::SeqCst), 1);

            for seen in requests.lock().unwrap().iter() {
                assert!(
                    seen.to_ascii_lowercase()
                        .contains("user-agent: promptlens\r\n"),
                    "missing PromptLens user-agent in request:\n{seen}"
                );
            }

            let timeout_err = fetch_models(&client, &cfg, Duration::from_millis(150))
                .await
                .unwrap_err();
            assert_eq!(timeout_err.code, ErrorCode::Timeout);
            assert_eq!(timeout_err.message, "error.model_timeout");
        });

        assert!(backend.http_client.lock().unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_sync_and_synced_domains_respect_sync_scope() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-backend-sync-scope-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        let sync_path = dir.join("shared-sync.json");
        let scope = SyncScope {
            rules: true,
            structures: false,
            quick_prompts: false,
        };
        storage
            .save_settings(&Settings {
                sync_file_path: Some(sync_path.to_string_lossy().into_owned()),
                sync_scope: scope,
                ..Settings::default()
            })
            .unwrap();
        storage
            .save_rules(vec![Rule {
                id: "r1".into(),
                text: "keep diffs clean".into(),
                scope: String::new(),
                enabled: true,
            }])
            .unwrap();
        let backend = Backend::for_test(storage);

        let none_report = backend.auto_sync(SyncScope {
            rules: false,
            structures: false,
            quick_prompts: false,
        });
        assert!(none_report.is_none());

        let report = backend.auto_sync(scope).unwrap().unwrap();
        assert_eq!(report.rules.pushed, 1);
        assert_eq!(report.structures.pushed, 0);
        assert_eq!(report.quick_prompts.pushed, 0);

        let reloaded = backend.synced_domains_for_scope(scope);
        assert!(reloaded.rules.is_some());
        assert!(reloaded.structures.is_none());
        assert!(reloaded.quick.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn synced_domains_for_reload_loads_project_filters_independently() {
        let dir = std::env::temp_dir().join(format!(
            "promptlens-backend-reload-filters-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();
        storage
            .save_rules(vec![Rule {
                id: "r1".into(),
                text: "keep diffs clean".into(),
                scope: String::new(),
                enabled: true,
            }])
            .unwrap();
        storage
            .save_project_filters_by_key(
                "c:/repo/app",
                ProjectFilters {
                    always_include: vec!["AGENTS.md".into()],
                    exclude_patterns: vec!["dist/**".into()],
                    use_default_excludes: true,
                },
            )
            .unwrap();
        let backend = Backend::for_test(storage);

        let empty_scope = SyncScope {
            rules: false,
            structures: false,
            quick_prompts: false,
        };
        let filters_only = backend.synced_domains_for_reload(empty_scope, true);
        assert!(filters_only.rules.is_none());
        assert!(filters_only.structures.is_none());
        assert!(filters_only.quick.is_none());
        let loaded_filters = filters_only
            .project_filters
            .expect("project_filters loaded");
        assert_eq!(
            loaded_filters
                .get("c:/repo/app")
                .map(|f| f.always_include.as_slice()),
            Some(["AGENTS.md".to_string()].as_slice())
        );

        let rules_only = backend.synced_domains_for_reload(
            SyncScope {
                rules: true,
                structures: false,
                quick_prompts: false,
            },
            false,
        );
        assert!(rules_only.rules.is_some());
        assert!(rules_only.structures.is_none());
        assert!(rules_only.quick.is_none());
        assert!(rules_only.project_filters.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_loads_persisted_mcp_config_and_backs_up_corrupt_file() {
        use promptlens_core::tools_mcp::{McpServerConfig, McpTransport};

        let dir = std::env::temp_dir().join(format!(
            "promptlens-backend-mcp-config-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let storage = Storage::open(&dir).unwrap();

        let mut store = McpConfigStore::default();
        store.global_servers.push(McpServerConfig::new(
            "global:docs",
            "docs",
            McpTransport::HttpsRemote,
            "https://docs.example.com/mcp",
        ));
        store.set_workspace_server_disabled("proj-a", "project:proj-a:repo-fs", true);
        store.save(storage.dir()).unwrap();

        let backend = Backend::for_test(storage);
        let snap = backend.snapshot();
        assert!(snap.warnings.is_empty());
        assert_eq!(snap.mcp_config, store);

        // Corrupt mcp-servers.json -> creates .corrupt.bak, falls back to empty, emits warning.
        std::fs::write(
            backend.storage.dir().join(McpConfigStore::FILE),
            "{bad json",
        )
        .unwrap();
        let corrupt_snap = backend.snapshot();
        assert_eq!(corrupt_snap.mcp_config, McpConfigStore::default());
        assert!(corrupt_snap.warnings.contains(&StorageLoadWarning {
            domain: StorageDomain::McpServers,
            kind: StorageWarningKind::Json,
        }));
        let has_backup = std::fs::read_dir(backend.storage.dir())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| {
                e.file_name().to_str().is_some_and(|n| {
                    n.starts_with("mcp-servers.json.") && n.ends_with(".corrupt.bak")
                })
            });
        assert!(has_backup);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
