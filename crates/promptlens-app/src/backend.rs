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
    Project, ProjectFilters, Settings, Storage, StorageError, backup_corrupt_file,
    canonical_project_key,
};
use promptlens_platform::autostart::is_autostart_enabled;
use promptlens_platform::secrets::WindowsSecretStore;
use promptlens_platform::traits::SecretStore;
use promptlens_platform::windows::RegistryRunKey;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const REDACTED_TEMP_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
static REDACTED_TEMP_PRUNED: std::sync::Once = std::sync::Once::new();

fn prune_redacted_once_with(guard: &std::sync::Once, prune: impl FnOnce()) {
    guard.call_once(prune);
}

pub struct Backend {
    pub storage: Storage,
    pub secrets: WindowsSecretStore,
    pub engine: Arc<ContextEngine>,
    http_client: Mutex<Option<HttpClient>>,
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
    Quick,
    Telemetry,
    History,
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
    pub quick: QuickLibrary,
    pub clis: Vec<DetectedCli>,
    pub telemetry: Telemetry,
    pub key_sources: HashMap<String, KeySource>,
    pub detected_env_vars: Vec<&'static str>,
    pub history_count: i64,
    pub warnings: Vec<StorageLoadWarning>,
}

/// Domínios sincronizados por arquivo (`rules`, `structures`, `quick`).
#[derive(Clone)]
pub struct SyncedDomains {
    pub rules: Vec<Rule>,
    pub structures: Vec<Structure>,
    pub quick: QuickLibrary,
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
    pub fn open() -> Result<(Arc<Backend>, Snapshot), StorageError> {
        prune_redacted_once_with(&REDACTED_TEMP_PRUNED, || {
            let _ = RedactedAttachment::prune_older_than(REDACTED_TEMP_MAX_AGE);
        });
        let storage = Storage::open(Storage::default_dir())?;
        let backend = Arc::new(Backend {
            storage,
            secrets: WindowsSecretStore::new(),
            engine: Arc::new(ContextEngine::new()),
            http_client: Mutex::new(None),
        });
        let snapshot = backend.snapshot();
        Ok((backend, snapshot))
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

    /// Sync automático com o arquivo configurado (se houver). Retorna `None` quando o sync não está
    /// configurado, ou `Some(Result)` para a UI reportar falhas e reagir a itens recebidos.
    pub fn auto_sync(&self) -> Option<Result<SyncReport, StorageError>> {
        let path = self
            .storage
            .settings()
            .ok()?
            .sync_file_path
            .filter(|p| !p.trim().is_empty())?;
        Some(self.storage.sync_with_file(std::path::Path::new(&path)))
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

    /// Relê apenas os domínios sincronizados (`rules`, `structures`, `quick`).
    pub fn synced_domains(&self) -> SyncedDomains {
        let mut warnings = Vec::new();
        let rules = self.load_store(
            Some("rules.json"),
            StorageDomain::Rules,
            || self.storage.rules(),
            &mut warnings,
        );
        let structures = self.load_store(
            Some("structures.json"),
            StorageDomain::Structures,
            || self.storage.structures(),
            &mut warnings,
        );
        let quick = self.load_store(
            Some("quick.json"),
            StorageDomain::Quick,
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
        let project_filters = self.load_store(
            Some("project_filters.json"),
            StorageDomain::ProjectFilters,
            || self.storage.all_project_filters(),
            &mut warnings,
        );
        let rules = self.load_store(
            Some("rules.json"),
            StorageDomain::Rules,
            || self.storage.rules(),
            &mut warnings,
        );
        let structures = self.load_store(
            Some("structures.json"),
            StorageDomain::Structures,
            || self.storage.structures(),
            &mut warnings,
        );
        let quick = self.load_store(
            Some("quick.json"),
            StorageDomain::Quick,
            || self.storage.quick(),
            &mut warnings,
        );
        let telemetry = self.load_store(
            Some("telemetry.json"),
            StorageDomain::Telemetry,
            || self.storage.telemetry(),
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
    fn prune_redacted_once_runs_only_once() {
        let once = std::sync::Once::new();
        let mut calls = 0usize;
        for _ in 0..5 {
            prune_redacted_once_with(&once, || calls += 1);
        }
        assert_eq!(calls, 1);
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
}
