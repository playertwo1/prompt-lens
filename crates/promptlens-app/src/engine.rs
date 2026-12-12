//! Coleta de contexto + "Melhorar" + teste de conexão, prontos para rodar fora da thread de UI.

use crate::backend::{Backend, profiles_from_clis};
use promptlens_core::attachments::{ImageSupport, SavedAttachment, image_support};
use promptlens_core::cli_runner::{CliKind, DetectedCli, probe_cli_auth, resolve_executable_async};
use promptlens_core::context::{AttachedImage, CancellationToken, ContextBlock};
use promptlens_core::error::{ErrorCode, LlmError};
use promptlens_core::fallback::{
    ChainOptions, ChainProfile, DefaultCompleter, FallbackOn, Telemetry,
};
use promptlens_core::pipeline::{Attachments, EnhanceError, EnhanceOutput, run_enhance};
use promptlens_core::presets::{
    EnvKeyFallback, Profile, ProviderKind, candidates, effective_model, env_profiles, resolve_key,
};
use promptlens_core::prompts::{EnhanceParams, Style, build_enhance_input};
use promptlens_core::providers::{ApiConfig, ModelInfo, build_client, fetch_models};
use promptlens_core::rules::Structure;
use promptlens_platform::traits::SecretStore;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Tudo o que a chamada precisa, já copiado do estado (a tarefa não toca na UI).
pub struct RunJob {
    pub backend: Arc<Backend>,
    pub prompt: String,
    pub context: ContextBlock,
    pub style: Style,
    pub structure: Option<Structure>,
    pub agent: Option<String>,
    pub output_language: String,
    pub custom_instructions: String,
    pub rules: Vec<String>,
    pub attachments: Vec<SavedAttachment>,
    pub mask_secrets: bool,
    pub profiles: Vec<Profile>,
    pub clis: Vec<DetectedCli>,
    pub preferred: Option<String>,
    pub fallback: bool,
    pub fallback_on: FallbackOn,
    pub timeout_s: u64,
    pub allow_env: bool,
}

pub struct RunOutcome {
    pub result: Result<EnhanceOutput, EnhanceError>,
    /// `id do perfil -> rótulo` para montar o log de fallback.
    pub labels: HashMap<String, String>,
    pub prompt_secrets: usize,
    pub sent_prompt: String,
}

fn cancelled_outcome(
    labels: HashMap<String, String>,
    prompt_secrets: usize,
    sent_prompt: String,
) -> RunOutcome {
    RunOutcome {
        result: Err(EnhanceError {
            error: LlmError::new(ErrorCode::Cancelled, "error.cancelled"),
            attempts: Vec::new(),
        }),
        labels,
        prompt_secrets,
        sent_prompt,
    }
}

/// Monta o pedido, resolve a cadeia (chaves no Credential Manager) e chama os modelos.
pub async fn run_job(job: RunJob, cancel: CancellationToken) -> RunOutcome {
    let env = EnvKeyFallback::new(job.allow_env);
    let (sent_prompt, prompt_secrets) = if job.mask_secrets {
        promptlens_core::context::secrets::redact_secrets_counted(&job.prompt)
    } else {
        (job.prompt.clone(), 0)
    };

    let mut profiles = job.profiles.clone();
    if profiles.is_empty() {
        profiles = profiles_from_clis(&job.clis);
    }
    if profiles.is_empty() {
        profiles = env_profiles(0, job.allow_env, |v| env.get(v));
    }
    let labels: HashMap<String, String> = profiles
        .iter()
        .map(|p| (p.id.clone(), p.label.clone()))
        .collect();
    if cancel.is_cancelled() {
        return cancelled_outcome(labels, prompt_secrets, sent_prompt);
    }

    let selected = candidates(&profiles, job.preferred.as_deref(), job.fallback);
    let backend_for_keys = job.backend.clone();
    let allow_env = job.allow_env;
    let chain: Vec<ChainProfile> = promptlens_core::runtime::shared()
        .spawn_blocking(move || {
            let env = EnvKeyFallback::new(allow_env);
            selected
                .into_iter()
                .map(|profile| {
                    let key = resolve_key(
                        &profile,
                        |k| backend_for_keys.secrets.get(k).ok().flatten(),
                        |v| env.get(v),
                        allow_env,
                    )
                    .key;
                    ChainProfile { profile, key }
                })
                .collect()
        })
        .await
        .unwrap_or_default();

    if cancel.is_cancelled() {
        return cancelled_outcome(labels, prompt_secrets, sent_prompt);
    }

    // Imagens: por dados (APIs) e/ou por caminho (Codex), conforme a cadeia aceita.
    let wants_data = chain
        .iter()
        .any(|c| image_support(&c.profile) == ImageSupport::Data);
    let wants_files = chain
        .iter()
        .any(|c| image_support(&c.profile) == ImageSupport::File);
    let mut attached = Attachments::default();
    let mut images = Vec::new();
    let mut other_files = Vec::new();
    for a in &job.attachments {
        if cancel.is_cancelled() {
            return cancelled_outcome(labels, prompt_secrets, sent_prompt);
        }
        if a.is_image() {
            images.push(AttachedImage {
                path: a.path.to_string_lossy().into_owned(),
                name: a.name.clone(),
                bytes: a.bytes,
            });
            if wants_data && let Ok(data) = a.image_data_async().await {
                attached.images.push(data);
            }
            if wants_files {
                attached
                    .image_paths
                    .push(a.path.to_string_lossy().into_owned());
            }
        } else {
            other_files.push(a.path.to_string_lossy().into_owned());
        }
    }

    if cancel.is_cancelled() {
        return cancelled_outcome(labels, prompt_secrets, sent_prompt);
    }

    let mut params = EnhanceParams::new(&sent_prompt, &job.context);
    params.style = job.style;
    params.structure = job.structure.clone();
    params.agent = job.agent.as_deref();
    params.output_language = &job.output_language;
    params.custom_instructions = &job.custom_instructions;
    params.rules = job.rules.clone();
    params.images = &images;
    params.other_files = &other_files;
    let input = build_enhance_input(&params);

    let result = match DefaultCompleter::new() {
        Ok(completer) => {
            let backend_read = job.backend.clone();
            let initial_telemetry = promptlens_core::runtime::shared()
                .spawn_blocking(move || backend_read.storage.telemetry().unwrap_or_default())
                .await
                .unwrap_or_default();
            let telemetry = Mutex::new(initial_telemetry);
            let opts = ChainOptions {
                timeout: Duration::from_secs(job.timeout_s.max(5)),
                total: None,
                fallback_on: job.fallback_on,
            };
            let result = run_enhance(
                &input,
                &chain,
                &completer,
                &attached,
                &opts,
                &cancel,
                Some(&telemetry),
            )
            .await;
            let snapshot: Telemetry = telemetry.into_inner().unwrap_or_else(|e| e.into_inner());
            let backend_save = job.backend.clone();
            let _ = promptlens_core::runtime::shared()
                .spawn_blocking(move || {
                    let _ = backend_save.storage.save_telemetry(&snapshot);
                })
                .await;
            result
        }
        Err(error) => Err(EnhanceError {
            error,
            attempts: Vec::new(),
        }),
    };
    RunOutcome {
        result,
        labels,
        prompt_secrets,
        sent_prompt,
    }
}

/// `Testar conexão`: CLIs executam uma sonda real de autenticação (timeout de 10 s); APIs listam
/// os modelos do provedor.
pub async fn test_connection(
    backend: Arc<Backend>,
    profile: Profile,
    key_override: Option<String>,
    allow_env: bool,
) -> Result<(u64, Vec<ModelInfo>), LlmError> {
    let started = Instant::now();
    if profile.provider == ProviderKind::Cli {
        let kind = CliKind::from_preset(&profile.preset)
            .ok_or_else(|| LlmError::new(ErrorCode::InvalidParams, "error.not_cli_profile"))?;
        let executable = resolve_executable_async(kind, profile.command.clone())
            .await
            .ok_or_else(|| LlmError::new(ErrorCode::ActionFailed, "error.cli_not_found"))?;
        let cancel = CancellationToken::new();
        probe_cli_auth(
            kind,
            executable,
            effective_model(&profile),
            profile.custom_args.clone(),
            &cancel,
        )
        .await?;
        return Ok((started.elapsed().as_millis() as u64, Vec::new()));
    }
    let key = match key_override.filter(|k| !k.trim().is_empty()) {
        Some(k) => Some(k),
        None => {
            let profile_for_key = profile.clone();
            promptlens_core::runtime::shared()
                .spawn_blocking(move || {
                    let env = EnvKeyFallback::new(allow_env);
                    resolve_key(
                        &profile_for_key,
                        |k| backend.secrets.get(k).ok().flatten(),
                        |v| env.get(v),
                        allow_env,
                    )
                    .key
                })
                .await
                .map_err(|e| {
                    LlmError::new(ErrorCode::ActionFailed, "error.network")
                        .with_detail(e.to_string())
                })?
        }
    };
    let cfg = ApiConfig::from_profile(&profile, key);
    let client = build_client()?;
    let models = fetch_models(&client, &cfg, Duration::from_secs(15)).await?;
    Ok((started.elapsed().as_millis() as u64, models))
}
