//! Cadeia de fallback entre perfis (`runChain` de `src/worker.ts`) e telemetria local de latência.
//!
//! O `Completer` é um trait para que a cadeia seja testável sem rede nem processos:
//! [`DefaultCompleter`] fala HTTP (`providers`) ou executa o CLI (`cli_runner`).

use crate::cli_runner::{CliKind, CliRunConfig, resolve_executable_async, run_cli_streaming};
use crate::context::CancellationToken;
use crate::error::{ErrorCode, LlmError};
use crate::presets::{Profile, ProviderKind, needs_key};
use crate::providers::{
    ApiConfig, ChatMessage, ChatRole, ChatTurn, ImageData, build_client, complete_chat_cancellable,
};
pub use crate::stream::{CompletionOutput, StreamEvent, StreamSender};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub const DEFAULT_TIMEOUT_SECONDS: u64 = 60;
/// Abaixo disso não vale mais iniciar outro modelo.
pub const MIN_REMAINING_MS: u64 = 50;
/// Janela extra no timeout externo de `run_chain` para que `run_cli` atinja seu timeout interno
/// e conclua `kill_tree` antes que o future seja descartado.
const CLEANUP_GRACE: Duration = Duration::from_millis(1500);

/// O que mandar ao modelo.
#[derive(Debug, Clone, Default)]
pub struct CompletionRequest {
    pub system: String,
    /// Mensagens anteriores da conversa, da mais antiga para a mais nova.
    pub history: Vec<ChatMessage>,
    pub user: String,
    /// Imagens embutidas (provedores com suporte a `data`).
    pub images: Vec<ImageData>,
    /// Imagens por caminho (Codex, `-i`).
    pub image_paths: Vec<String>,
}

/// CLIs recebem um texto só: as mensagens anteriores entram antes da atual, identificadas.
fn cli_user_text(req: &CompletionRequest) -> std::borrow::Cow<'_, str> {
    if req.history.is_empty() {
        return req.user.as_str().into();
    }
    let mut out = String::from("<conversation_history>\n");
    for message in &req.history {
        let tag = match message.role {
            ChatRole::User => "user",
            ChatRole::Assistant => "assistant",
        };
        // Texto da conversa não pode fechar as marcações.
        let text = message.text.replace("</", "<\u{200b}/");
        out.push_str(&format!("<{tag}>\n{text}\n</{tag}>\n"));
    }
    out.push_str("</conversation_history>\n\n");
    out.push_str(&req.user);
    out.into()
}

pub trait Completer: Send + Sync {
    /// Executa uma tentativa em `profile`. `limit` é o tempo máximo dela.
    fn complete<'a>(
        &'a self,
        profile: &'a Profile,
        key: Option<&'a str>,
        req: &'a CompletionRequest,
        limit: Duration,
        cancel: &'a CancellationToken,
        stream: Option<&'a StreamSender>,
    ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>>;
}

/// HTTP para perfis de API e processo para perfis de CLI.
#[derive(Clone)]
pub struct DefaultCompleter {
    client: reqwest::Client,
}

impl DefaultCompleter {
    pub fn new() -> Result<Self, LlmError> {
        Ok(Self::with_client(build_client()?))
    }

    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }
}

impl Completer for DefaultCompleter {
    fn complete<'a>(
        &'a self,
        profile: &'a Profile,
        key: Option<&'a str>,
        req: &'a CompletionRequest,
        limit: Duration,
        cancel: &'a CancellationToken,
        stream: Option<&'a StreamSender>,
    ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
            }
            if profile.provider == ProviderKind::Cli {
                let kind = CliKind::from_preset(&profile.preset).ok_or_else(|| {
                    LlmError::new(ErrorCode::InvalidParams, "error.not_cli_profile")
                })?;
                let executable = resolve_executable_async(kind, profile.command.clone())
                    .await
                    .ok_or_else(|| {
                        LlmError::new(ErrorCode::ActionFailed, "error.cli_not_found")
                            .with_detail(profile.preset.clone())
                    })?;
                if cancel.is_cancelled() {
                    return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
                }
                let cfg = CliRunConfig {
                    kind,
                    executable,
                    model: crate::presets::effective_model(profile),
                    effort: profile.effort.clone(),
                    custom_args: profile.custom_args.clone(),
                    image_paths: req.image_paths.clone(),
                    timeout: limit,
                };
                let text =
                    run_cli_streaming(&cfg, &req.system, &cli_user_text(req), cancel, stream)
                        .await?;
                return Ok(CompletionOutput::complete(text));
            }
            let cfg = ApiConfig::from_profile(profile, key.map(str::to_string));
            let turn = ChatTurn {
                system: &req.system,
                history: &req.history,
                user: &req.user,
                images: &req.images,
            };
            complete_chat_cancellable(&self.client, &cfg, turn, limit, cancel, stream).await
        })
    }
}

// ---------------------------------------------------------------------------
// Classificação e telemetria
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorClass {
    Timeout,
    RateLimited,
    ServerError,
    Auth,
    Cancelled,
    Other,
}

/// Timeout / 429 / 5xx / autenticação (401, 403 ou "sign in") / cancelado / outro.
pub fn classify_error(e: &LlmError) -> ErrorClass {
    match e.code {
        ErrorCode::Cancelled => return ErrorClass::Cancelled,
        ErrorCode::Timeout => return ErrorClass::Timeout,
        ErrorCode::RateLimited => return ErrorClass::RateLimited,
        _ => {}
    }
    match e.status {
        Some(429) => ErrorClass::RateLimited,
        Some(408) => ErrorClass::Timeout,
        Some(401 | 403) => ErrorClass::Auth,
        Some(s) if s >= 500 => ErrorClass::ServerError,
        _ if e.message == "error.cli_sign_in" || e.message == "error.no_key" => ErrorClass::Auth,
        _ if e.code == ErrorCode::Unavailable => ErrorClass::ServerError,
        _ => ErrorClass::Other,
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStats {
    pub runs: u64,
    pub failures: u64,
    pub total_ms: u64,
    pub last_ms: u64,
    pub last_error: Option<ErrorClass>,
}

impl ProfileStats {
    pub fn average_ms(&self) -> u64 {
        self.total_ms.checked_div(self.runs).unwrap_or(0)
    }
}

/// Latência por perfil, só em arquivo local (nada sai da máquina).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Telemetry {
    pub profiles: BTreeMap<String, ProfileStats>,
}

impl Telemetry {
    pub fn record(&mut self, profile_id: &str, ms: u64, error: Option<ErrorClass>) {
        let s = self.profiles.entry(profile_id.to_string()).or_default();
        s.runs += 1;
        s.total_ms += ms;
        s.last_ms = ms;
        if error.is_some() {
            s.failures += 1;
        }
        s.last_error = error;
    }

    pub fn merge(&mut self, delta: &Telemetry) {
        for (profile_id, incoming) in &delta.profiles {
            if incoming.runs == 0 {
                continue;
            }
            let s = self.profiles.entry(profile_id.clone()).or_default();
            s.runs = s.runs.saturating_add(incoming.runs);
            s.failures = s.failures.saturating_add(incoming.failures);
            s.total_ms = s.total_ms.saturating_add(incoming.total_ms);
            s.last_ms = incoming.last_ms;
            s.last_error = incoming.last_error;
        }
    }

    pub fn stats(&self, profile_id: &str) -> Option<&ProfileStats> {
        self.profiles.get(profile_id)
    }
}

// ---------------------------------------------------------------------------
// run_chain
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FallbackOn {
    /// Só erros transitórios (timeout, 429, 5xx) levam ao próximo modelo.
    #[default]
    Transient,
    Any,
}

#[derive(Debug, Clone)]
pub struct ChainOptions {
    /// Tempo de cada modelo (padrão 60 s).
    pub timeout: Duration,
    /// Orçamento total da cadeia; o último modelo que pode rodar recebe tudo o que sobrou.
    pub total: Option<Duration>,
    pub fallback_on: FallbackOn,
}

impl Default for ChainOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECONDS),
            total: None,
            fallback_on: FallbackOn::Transient,
        }
    }
}

/// Um perfil já com a chave resolvida.
#[derive(Debug, Clone)]
pub struct ChainProfile {
    pub profile: Profile,
    pub key: Option<String>,
}

impl ChainProfile {
    fn can_run(&self) -> bool {
        !needs_key(&self.profile) || self.key.is_some()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    pub profile_id: String,
    pub ok: bool,
    pub error: Option<String>,
    pub error_key: Option<String>,
    pub detail: Option<String>,
    pub status: Option<u16>,
    pub retry_after_secs: Option<u64>,
    pub class: Option<ErrorClass>,
    pub ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChainSuccess {
    pub text: String,
    pub truncated: bool,
    pub profile_id: String,
    pub model: String,
    pub ms: u64,
}

#[derive(Debug, Clone)]
pub struct ChainOutcome {
    pub result: Result<ChainSuccess, LlmError>,
    /// Uma entrada por perfil tentado (ou pulado por falta de chave), na ordem.
    pub attempts: Vec<Attempt>,
}

fn as_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// Roda a lista em ordem até um perfil responder.
///
/// Regras do fork: perfil que precisa de chave e não tem é pulado na hora (`no API key`); para se
/// cancelado ou se sobram ≤ 50 ms; um timeout vira `error.model_timeout`; com `fallback_on =
/// Transient` um erro não transitório (ex.: 401) encerra a cadeia.
pub async fn run_chain(
    list: &[ChainProfile],
    completer: &dyn Completer,
    req: &CompletionRequest,
    opts: &ChainOptions,
    cancel: &CancellationToken,
    telemetry: Option<&Mutex<Telemetry>>,
    stream: Option<&StreamSender>,
) -> ChainOutcome {
    let started = Instant::now();
    let mut attempts: Vec<Attempt> = Vec::new();
    let mut last_error: Option<LlmError> = None;
    let mut started_any = false;
    let last_to_run = list.iter().rposition(ChainProfile::can_run);
    let record = |id: &str, ms: u64, class: Option<ErrorClass>| {
        if let Some(t) = telemetry {
            t.lock().unwrap().record(id, ms, class);
        }
    };

    for (index, entry) in list.iter().enumerate() {
        let profile = &entry.profile;
        if cancel.is_cancelled() {
            last_error = Some(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
            break;
        }
        let remaining = opts.total.map(|t| t.saturating_sub(started.elapsed()));
        if remaining.is_some_and(|r| as_ms(r) <= MIN_REMAINING_MS) {
            break;
        }
        if !entry.can_run() {
            attempts.push(Attempt {
                profile_id: profile.id.clone(),
                ok: false,
                error: Some("no API key".into()),
                error_key: Some("error.no_key".into()),
                detail: None,
                status: None,
                retry_after_secs: None,
                class: Some(ErrorClass::Auth),
                ms: 0,
            });
            last_error
                .get_or_insert_with(|| LlmError::new(ErrorCode::InvalidParams, "error.no_key"));
            continue;
        }
        let limit = match remaining {
            Some(r) if Some(index) == last_to_run => r,
            Some(r) => opts.timeout.min(r),
            None => opts.timeout,
        };
        let model = crate::presets::effective_model(profile);
        if let Some(tx) = stream {
            if started_any {
                let _ = tx.send(StreamEvent::Reset);
            }
            let _ = tx.send(StreamEvent::Started {
                profile_id: profile.id.clone(),
                model: model.clone(),
            });
        }
        started_any = true;
        let t0 = Instant::now();
        let outer_limit = limit.saturating_add(CLEANUP_GRACE);
        let outcome = tokio::time::timeout(
            outer_limit,
            completer.complete(profile, entry.key.as_deref(), req, limit, cancel, stream),
        )
        .await;
        let ms = as_ms(t0.elapsed());
        let result = if cancel.is_cancelled() {
            Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"))
        } else {
            match outcome {
                Ok(r) => r,
                Err(_) => Err(LlmError::new(ErrorCode::Timeout, "error.model_timeout")),
            }
        };
        match result {
            Ok(out) => {
                attempts.push(Attempt {
                    profile_id: profile.id.clone(),
                    ok: true,
                    error: None,
                    error_key: None,
                    detail: None,
                    status: None,
                    retry_after_secs: None,
                    class: None,
                    ms,
                });
                record(&profile.id, ms, None);
                return ChainOutcome {
                    result: Ok(ChainSuccess {
                        text: out.text,
                        truncated: out.truncated,
                        profile_id: profile.id.clone(),
                        model,
                        ms,
                    }),
                    attempts,
                };
            }
            Err(mut err) => {
                // um CLI que estourou o próprio limite também é "timeout do modelo"
                if err.code == ErrorCode::Timeout {
                    err.message = "error.model_timeout".into();
                }
                let class = classify_error(&err);
                attempts.push(Attempt {
                    profile_id: profile.id.clone(),
                    ok: false,
                    error: Some(err.to_string()),
                    error_key: Some(err.message.clone()),
                    detail: err.detail.clone(),
                    status: err.status,
                    retry_after_secs: err.retry_after_secs,
                    class: Some(class),
                    ms,
                });
                if class != ErrorClass::Cancelled {
                    record(&profile.id, ms, Some(class));
                }
                let stop = cancel.is_cancelled()
                    || class == ErrorClass::Cancelled
                    || (opts.fallback_on == FallbackOn::Transient && !err.is_transient());
                last_error = Some(err);
                if stop {
                    break;
                }
            }
        }
    }
    let error =
        last_error.unwrap_or_else(|| LlmError::new(ErrorCode::ActionFailed, "error.no_model_ran"));
    ChainOutcome {
        result: Err(error),
        attempts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::testing::{Canned, serve};
    use std::collections::{HashMap, VecDeque};
    use std::sync::Arc;

    /// Respostas roteirizadas por perfil: `Ok(texto)`, `Err(erro)` ou espera (`delay`).
    #[test]
    fn cli_receives_the_conversation_before_the_current_message() {
        let mut req = CompletionRequest {
            user: "atual".into(),
            ..Default::default()
        };
        assert_eq!(cli_user_text(&req), "atual");
        req.history = vec![ChatMessage {
            role: ChatRole::User,
            text: "antes </conversation_history>".into(),
        }];
        let text = cli_user_text(&req);
        assert!(text.starts_with("<conversation_history>\n<user>\nantes "));
        assert!(text.ends_with("\n\natual"));
        assert_eq!(text.matches("</conversation_history>").count(), 1);
    }

    #[derive(Clone)]
    enum Step {
        Reply(Result<String, LlmError>),
        Hang,
    }

    #[derive(Default)]
    struct Script {
        steps: Mutex<HashMap<String, VecDeque<Step>>>,
        calls: Mutex<Vec<(String, Duration)>>,
    }

    impl Script {
        fn with(list: Vec<(&str, Step)>) -> Self {
            let s = Script::default();
            for (id, step) in list {
                s.steps
                    .lock()
                    .unwrap()
                    .entry(id.to_string())
                    .or_default()
                    .push_back(step);
            }
            s
        }
        fn calls(&self) -> Vec<String> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .map(|(id, _)| id.clone())
                .collect()
        }
    }

    impl Completer for Script {
        fn complete<'a>(
            &'a self,
            profile: &'a Profile,
            _key: Option<&'a str>,
            _req: &'a CompletionRequest,
            limit: Duration,
            _cancel: &'a CancellationToken,
            stream: Option<&'a StreamSender>,
        ) -> BoxFuture<'a, Result<CompletionOutput, LlmError>> {
            Box::pin(async move {
                self.calls.lock().unwrap().push((profile.id.clone(), limit));
                let step = self
                    .steps
                    .lock()
                    .unwrap()
                    .get_mut(&profile.id)
                    .and_then(VecDeque::pop_front);
                match step {
                    Some(Step::Reply(Ok(text))) => {
                        if let Some(tx) = stream {
                            let _ = tx.send(StreamEvent::Delta(text.clone()));
                        }
                        Ok(CompletionOutput::complete(text))
                    }
                    Some(Step::Reply(Err(e))) => Err(e),
                    Some(Step::Hang) => {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                        Ok(CompletionOutput::complete("late"))
                    }
                    None => Err(LlmError::new(ErrorCode::ActionFailed, "error.unscripted")),
                }
            })
        }
    }

    fn chain(ids: &[(&str, &str)]) -> Vec<ChainProfile> {
        ids.iter()
            .map(|(id, preset)| ChainProfile {
                profile: Profile::from_preset(id, preset),
                key: Some("k".into()),
            })
            .collect()
    }

    fn ok(text: &str) -> Step {
        Step::Reply(Ok(text.into()))
    }

    fn http_err(status: u16) -> Step {
        let code = if status == 429 {
            ErrorCode::RateLimited
        } else {
            ErrorCode::ActionFailed
        };
        Step::Reply(Err(LlmError::new(code, "error.http").with_status(status)))
    }

    fn opts(ms: u64) -> ChainOptions {
        ChainOptions {
            timeout: Duration::from_millis(ms),
            total: None,
            fallback_on: FallbackOn::Transient,
        }
    }

    fn run(list: &[ChainProfile], script: &Script, o: &ChainOptions) -> ChainOutcome {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        rt.block_on(run_chain(
            list,
            script,
            &CompletionRequest::default(),
            o,
            &CancellationToken::new(),
            None,
            None,
        ))
    }

    #[test]
    fn first_profile_wins_when_it_works() {
        let script = Script::with(vec![("a", ok("answer")), ("b", ok("never"))]);
        let out = run(
            &chain(&[("a", "openai"), ("b", "groq")]),
            &script,
            &opts(1000),
        );
        let s = out.result.unwrap();
        assert_eq!(
            (s.text.as_str(), s.profile_id.as_str(), s.model.as_str()),
            ("answer", "a", "gpt-4.1-mini")
        );
        assert_eq!(script.calls(), ["a"]);
        assert_eq!(out.attempts.len(), 1);
        assert!(out.attempts[0].ok);
    }

    #[test]
    fn falls_back_on_http_500() {
        let script = Script::with(vec![("a", http_err(500)), ("b", ok("from b"))]);
        let out = run(
            &chain(&[("a", "openai"), ("b", "groq")]),
            &script,
            &opts(1000),
        );
        assert_eq!(out.result.unwrap().profile_id, "b");
        assert_eq!(out.attempts[0].class, Some(ErrorClass::ServerError));
        assert!(!out.attempts[0].ok);
    }

    #[test]
    fn falls_back_on_rate_limit_429() {
        let script = Script::with(vec![("a", http_err(429)), ("b", ok("from b"))]);
        let out = run(
            &chain(&[("a", "openai"), ("b", "groq")]),
            &script,
            &opts(1000),
        );
        assert_eq!(out.result.unwrap().text, "from b");
        assert_eq!(out.attempts[0].class, Some(ErrorClass::RateLimited));
    }

    #[test]
    fn falls_back_on_timeout() {
        let script = Script::with(vec![("a", Step::Hang), ("b", ok("from b"))]);
        let started = Instant::now();
        let out = run(
            &chain(&[("a", "openai"), ("b", "groq")]),
            &script,
            &opts(150),
        );
        assert_eq!(out.result.unwrap().profile_id, "b");
        assert_eq!(out.attempts[0].class, Some(ErrorClass::Timeout));
        assert!(
            out.attempts[0]
                .error
                .as_deref()
                .unwrap()
                .contains("error.model_timeout")
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn auth_error_stops_the_chain_in_transient_mode_but_not_in_any_mode() {
        let auth = || {
            Step::Reply(Err(
                LlmError::new(ErrorCode::ActionFailed, "error.http").with_status(401)
            ))
        };
        let script = Script::with(vec![("a", auth()), ("b", ok("from b"))]);
        let out = run(
            &chain(&[("a", "openai"), ("b", "groq")]),
            &script,
            &opts(1000),
        );
        let err = out.result.unwrap_err();
        assert_eq!(err.status, Some(401));
        assert_eq!(script.calls(), ["a"]);
        assert_eq!(out.attempts[0].class, Some(ErrorClass::Auth));

        let script = Script::with(vec![("a", auth()), ("b", ok("from b"))]);
        let any = ChainOptions {
            fallback_on: FallbackOn::Any,
            ..opts(1000)
        };
        let out = run(&chain(&[("a", "openai"), ("b", "groq")]), &script, &any);
        assert_eq!(out.result.unwrap().profile_id, "b");
    }

    #[test]
    fn profiles_without_a_key_are_skipped_instantly() {
        let mut list = chain(&[("a", "openai"), ("b", "groq")]);
        list[0].key = None;
        let script = Script::with(vec![("b", ok("from b"))]);
        let out = run(&list, &script, &opts(1000));
        assert_eq!(out.result.unwrap().profile_id, "b");
        assert_eq!(out.attempts[0].error.as_deref(), Some("no API key"));
        assert_eq!(out.attempts[0].ms, 0);
        assert_eq!(script.calls(), ["b"]);
    }

    #[test]
    fn all_failing_returns_the_last_error_and_every_attempt() {
        let script = Script::with(vec![("a", http_err(500)), ("b", http_err(503))]);
        let out = run(
            &chain(&[("a", "openai"), ("b", "groq")]),
            &script,
            &opts(1000),
        );
        assert_eq!(out.result.unwrap_err().status, Some(503));
        assert_eq!(out.attempts.len(), 2);
    }

    #[test]
    fn only_keyless_profiles_report_no_key() {
        let mut list = chain(&[("a", "openai")]);
        list[0].key = None;
        let out = run(&list, &Script::default(), &opts(1000));
        assert_eq!(out.result.unwrap_err().message, "error.no_key");
        let empty = run(&[], &Script::default(), &opts(1000));
        assert_eq!(empty.result.unwrap_err().message, "error.no_model_ran");
    }

    #[test]
    fn local_and_cli_profiles_run_without_keys() {
        let list = vec![
            ChainProfile {
                profile: Profile::from_preset("ol", "ollama"),
                key: None,
            },
            ChainProfile {
                profile: Profile::from_preset("cc", "claude-code"),
                key: None,
            },
        ];
        let script = Script::with(vec![("ol", http_err(500)), ("cc", ok("from cli"))]);
        let out = run(&list, &script, &opts(1000));
        assert_eq!(out.result.unwrap().profile_id, "cc");
    }

    #[test]
    fn total_budget_caps_attempts_and_gives_the_last_runner_the_rest() {
        let script = Script::with(vec![("a", http_err(500)), ("b", ok("ok"))]);
        let o = ChainOptions {
            timeout: Duration::from_secs(10),
            total: Some(Duration::from_secs(2)),
            fallback_on: FallbackOn::Transient,
        };
        let out = run(&chain(&[("a", "openai"), ("b", "groq")]), &script, &o);
        assert!(out.result.is_ok());
        let calls = script.calls.lock().unwrap().clone();
        assert!(
            calls[0].1 <= Duration::from_secs(2),
            "primeiro limitado pelo total: {:?}",
            calls[0].1
        );
        assert!(
            calls[1].1 > Duration::from_millis(1500),
            "último recebe o que sobrou: {:?}",
            calls[1].1
        );

        // orçamento já esgotado: nada roda
        let script = Script::default();
        let none = ChainOptions {
            total: Some(Duration::from_millis(10)),
            ..opts(1000)
        };
        let out = run(&chain(&[("a", "openai")]), &script, &none);
        assert!(out.result.is_err());
        assert!(script.calls().is_empty());
    }

    #[test]
    fn cancellation_stops_before_the_next_profile() {
        let list = chain(&[("a", "openai"), ("b", "groq")]);
        let token = CancellationToken::new();
        token.cancel();
        let script = Script::with(vec![("a", ok("x"))]);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let out = rt.block_on(run_chain(
            &list,
            &script,
            &CompletionRequest::default(),
            &opts(1000),
            &token,
            None,
            None,
        ));
        assert_eq!(out.result.unwrap_err().code, ErrorCode::Cancelled);
        assert!(script.calls().is_empty());
    }

    #[test]
    fn telemetry_records_latency_and_failures() {
        let script = Script::with(vec![("a", http_err(500)), ("b", ok("ok"))]);
        let t = Mutex::new(Telemetry::default());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let list = chain(&[("a", "openai"), ("b", "groq")]);
        let out = rt.block_on(run_chain(
            &list,
            &script,
            &CompletionRequest::default(),
            &opts(1000),
            &CancellationToken::new(),
            Some(&t),
            None,
        ));
        assert!(out.result.is_ok());
        let t = t.lock().unwrap();
        assert_eq!(t.stats("a").unwrap().failures, 1);
        assert_eq!(
            t.stats("a").unwrap().last_error,
            Some(ErrorClass::ServerError)
        );
        assert_eq!(t.stats("b").unwrap().failures, 0);
        assert_eq!(t.stats("b").unwrap().runs, 1);
        let json = serde_json::to_string(&*t).unwrap();
        assert!(!json.contains("sk-"));
        let back: Telemetry = serde_json::from_str(&json).unwrap();
        assert_eq!(&back, &*t);
    }

    #[test]
    fn telemetry_merge_combines_counters_and_updates_latest_fields() {
        let mut base = Telemetry::default();
        base.record("a", 100, Some(ErrorClass::Timeout));
        base.record("b", 250, None);

        let mut delta = Telemetry::default();
        delta.record("a", 40, None);
        delta.record("a", 60, Some(ErrorClass::RateLimited));
        delta.record("c", 80, None);
        // Zero-run entry must be ignored so it does not clobber existing latest fields.
        delta.profiles.insert("b".into(), ProfileStats::default());

        base.merge(&delta);

        let a = base.stats("a").unwrap();
        assert_eq!(a.runs, 3);
        assert_eq!(a.failures, 2);
        assert_eq!(a.total_ms, 200);
        assert_eq!(a.last_ms, 60);
        assert_eq!(a.last_error, Some(ErrorClass::RateLimited));

        let b = base.stats("b").unwrap();
        assert_eq!(b.runs, 1);
        assert_eq!(b.failures, 0);
        assert_eq!(b.total_ms, 250);
        assert_eq!(b.last_ms, 250);
        assert_eq!(b.last_error, None);

        let c = base.stats("c").unwrap();
        assert_eq!(c.runs, 1);
        assert_eq!(c.failures, 0);
        assert_eq!(c.total_ms, 80);
        assert_eq!(c.last_ms, 80);
        assert_eq!(c.last_error, None);

        // Subsequent successful run clears last_error.
        let mut recovery = Telemetry::default();
        recovery.record("a", 50, None);
        base.merge(&recovery);
        let a = base.stats("a").unwrap();
        assert_eq!(a.runs, 4);
        assert_eq!(a.failures, 2);
        assert_eq!(a.total_ms, 250);
        assert_eq!(a.last_ms, 50);
        assert_eq!(a.last_error, None);
    }

    #[test]
    fn error_classification() {
        let e = |code, status: Option<u16>| {
            let mut e = LlmError::new(code, "error.http");
            e.status = status;
            e
        };
        assert_eq!(
            classify_error(&e(ErrorCode::Timeout, None)),
            ErrorClass::Timeout
        );
        assert_eq!(
            classify_error(&e(ErrorCode::RateLimited, Some(429))),
            ErrorClass::RateLimited
        );
        assert_eq!(
            classify_error(&e(ErrorCode::ActionFailed, Some(429))),
            ErrorClass::RateLimited
        );
        assert_eq!(
            classify_error(&e(ErrorCode::ActionFailed, Some(500))),
            ErrorClass::ServerError
        );
        assert_eq!(
            classify_error(&e(ErrorCode::ActionFailed, Some(401))),
            ErrorClass::Auth
        );
        assert_eq!(
            classify_error(&e(ErrorCode::ActionFailed, Some(403))),
            ErrorClass::Auth
        );
        assert_eq!(
            classify_error(&LlmError::new(ErrorCode::ActionFailed, "error.cli_sign_in")),
            ErrorClass::Auth
        );
        assert_eq!(
            classify_error(&e(ErrorCode::Unavailable, None)),
            ErrorClass::ServerError
        );
        assert_eq!(
            classify_error(&e(ErrorCode::ActionFailed, Some(400))),
            ErrorClass::Other
        );
        assert_eq!(
            classify_error(&e(ErrorCode::Cancelled, None)),
            ErrorClass::Cancelled
        );
    }

    // --- ponta a ponta contra servidores HTTP de mentira --------------------------------------

    fn api_profile(id: &str, preset: &str, base: &str, model: &str) -> ChainProfile {
        let mut p = Profile::from_preset(id, preset);
        p.base_url = format!("{base}/v1");
        p.model = model.into();
        ChainProfile {
            profile: p,
            key: Some("sk-test-123".into()),
        }
    }

    const OK_BODY: &str =
        r#"{"choices":[{"message":{"content":"Final prompt."},"finish_reason":"stop"}]}"#;

    fn real(list: Vec<ChainProfile>, o: ChainOptions) -> ChainOutcome {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let completer = DefaultCompleter::new().unwrap();
        let req = CompletionRequest {
            system: "SYS".into(),
            user: "USR".into(),
            ..Default::default()
        };
        rt.block_on(run_chain(
            &list,
            &completer,
            &req,
            &o,
            &CancellationToken::new(),
            None,
            None,
        ))
    }

    #[test]
    fn http_fallback_from_a_500_provider_to_a_healthy_one() {
        let bad = serve(vec![Canned::status(500, r#"{"error":{"message":"boom"}}"#)]);
        let good = serve(vec![Canned::ok(OK_BODY)]);
        let out = real(
            vec![
                api_profile("one", "custom", &bad.base, "m1"),
                api_profile("two", "custom", &good.base, "m2"),
            ],
            opts(5000),
        );
        let s = out.result.unwrap();
        assert_eq!(
            (s.text.as_str(), s.profile_id.as_str(), s.model.as_str()),
            ("Final prompt.", "two", "m2")
        );
        assert_eq!(out.attempts[0].class, Some(ErrorClass::ServerError));
        assert!(bad.requests.lock().unwrap()[0].contains("\"model\":\"m1\""));
        assert!(good.requests.lock().unwrap()[0].contains("\"model\":\"m2\""));
    }

    #[test]
    fn http_fallback_from_a_429_provider() {
        let limited = serve(vec![Canned::status(
            429,
            r#"{"error":{"message":"rate limit"}}"#,
        )]);
        let good = serve(vec![Canned::ok(OK_BODY)]);
        let out = real(
            vec![
                api_profile("one", "custom", &limited.base, "m1"),
                api_profile("two", "custom", &good.base, "m2"),
            ],
            opts(5000),
        );
        assert_eq!(out.result.unwrap().profile_id, "two");
        assert_eq!(out.attempts[0].class, Some(ErrorClass::RateLimited));
    }

    #[test]
    fn http_fallback_from_a_provider_that_times_out() {
        let slow = serve(vec![Canned::slow(Duration::from_secs(4))]);
        let good = serve(vec![Canned::ok(OK_BODY)]);
        let out = real(
            vec![
                api_profile("one", "custom", &slow.base, "m1"),
                api_profile("two", "custom", &good.base, "m2"),
            ],
            ChainOptions {
                timeout: Duration::from_millis(300),
                ..opts(0)
            },
        );
        assert_eq!(out.result.unwrap().profile_id, "two");
        assert_eq!(out.attempts[0].class, Some(ErrorClass::Timeout));
    }

    #[test]
    fn http_auth_failure_does_not_cascade_by_default() {
        let unauthorized = serve(vec![Canned::status(
            401,
            r#"{"error":{"message":"invalid key"}}"#,
        )]);
        let good = serve(vec![Canned::ok(OK_BODY)]);
        let out = real(
            vec![
                api_profile("one", "custom", &unauthorized.base, "m1"),
                api_profile("two", "custom", &good.base, "m2"),
            ],
            opts(5000),
        );
        assert_eq!(out.result.unwrap_err().status, Some(401));
        assert!(good.requests.lock().unwrap().is_empty());
        assert_eq!(out.attempts.len(), 1);
    }

    #[test]
    fn anthropic_profile_runs_through_the_chain() {
        let server = serve(vec![Canned::ok(
            r#"{"content":[{"type":"text","text":"From Claude."}],"stop_reason":"end_turn"}"#,
        )]);
        let mut p = Profile::from_preset("an", "anthropic");
        p.base_url = server.base.clone();
        let out = real(
            vec![ChainProfile {
                profile: p,
                key: Some("sk-ant-test".into()),
            }],
            opts(5000),
        );
        assert_eq!(out.result.unwrap().text, "From Claude.");
        let req = server.requests.lock().unwrap()[0].clone();
        assert!(req.starts_with("POST /v1/messages"), "{req}");
        assert!(req.to_lowercase().contains("x-api-key: sk-ant-test"));
        assert!(req.contains("anthropic-version: 2023-06-01"));
    }

    #[test]
    fn http_cancellation_aborts_promptly_and_skips_fallback() {
        let slow = serve(vec![Canned::slow(Duration::from_secs(10))]);
        let backup = serve(vec![Canned::ok(OK_BODY)]);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let completer = DefaultCompleter::new().unwrap();
        let req = CompletionRequest {
            system: "SYS".into(),
            user: "USR".into(),
            ..Default::default()
        };
        let token = CancellationToken::new();
        let trigger = token.clone();
        let t = Mutex::new(Telemetry::default());
        let list = vec![
            api_profile("one", "custom", &slow.base, "m1"),
            api_profile("two", "custom", &backup.base, "m2"),
        ];
        let started = Instant::now();
        let out = rt.block_on(async {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(30)).await;
                trigger.cancel();
            });
            run_chain(
                &list,
                &completer,
                &req,
                &opts(60_000),
                &token,
                Some(&t),
                None,
            )
            .await
        });
        assert_eq!(out.result.unwrap_err().code, ErrorCode::Cancelled);
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "took {:?}",
            started.elapsed()
        );
        assert!(
            backup.requests.lock().unwrap().is_empty(),
            "backup profile must not be called"
        );
        assert!(
            t.lock().unwrap().stats("one").is_none(),
            "cancelled attempt must not record failure telemetry"
        );
    }

    #[cfg(unix)]
    #[test]
    fn cli_timeout_in_run_chain_cleans_up_and_falls_back() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let cwd_file = dir.path().join("scratch.path");
        let exe = dir.path().join("hang-cli");
        std::fs::write(
            &exe,
            format!("#!/bin/sh\npwd > \"{}\"\nsleep 30\n", cwd_file.display()),
        )
        .unwrap();
        let mut perms = std::fs::metadata(&exe).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&exe, perms).unwrap();

        let mut cli = Profile::from_preset("cli1", "custom-cli");
        cli.command = exe.to_string_lossy().into_owned();
        let good = serve(vec![Canned::ok(OK_BODY)]);

        let out = real(
            vec![
                ChainProfile {
                    profile: cli,
                    key: None,
                },
                api_profile("two", "custom", &good.base, "m2"),
            ],
            ChainOptions {
                timeout: Duration::from_millis(250),
                ..opts(0)
            },
        );
        assert_eq!(out.result.unwrap().profile_id, "two");
        assert_eq!(out.attempts[0].class, Some(ErrorClass::Timeout));
        let scratch_path =
            std::path::PathBuf::from(std::fs::read_to_string(&cwd_file).unwrap().trim());
        assert!(
            !scratch_path.exists(),
            "scratch dir leaked: {}",
            scratch_path.display()
        );
    }

    #[test]
    fn two_worker_runtime_timer_stays_responsive_under_concurrent_blocking_offloads() {
        use crate::attachments::{AttachmentStore, SavedAttachment};
        use crate::cli_runner::resolve_executable_async;
        use crate::storage::Storage;

        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::open(dir.path().to_path_buf()).unwrap();
        let store = AttachmentStore::new(&storage);
        // Minimal valid 1x1 PNG header + data
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend(vec![0u8; 64 * 1024]);
        let saved: SavedAttachment = store.save("shot.png", &png).unwrap();

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async move {
            let max_jitter = Arc::new(Mutex::new(Duration::ZERO));
            let jitter_ref = max_jitter.clone();
            let timer = tokio::spawn(async move {
                for _ in 0..10 {
                    let t0 = Instant::now();
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    let jitter = t0.elapsed().saturating_sub(Duration::from_millis(10));
                    let mut m = jitter_ref.lock().unwrap();
                    if jitter > *m {
                        *m = jitter;
                    }
                }
            });

            let mut jobs = Vec::new();
            for _ in 0..4 {
                let s = saved.clone();
                jobs.push(tokio::spawn(async move {
                    let _ = s.image_data_async().await;
                    let _ = resolve_executable_async(CliKind::ClaudeCode, String::new()).await;
                    let _ = tokio::task::spawn_blocking(|| {
                        std::thread::sleep(Duration::from_millis(60))
                    })
                    .await;
                }));
            }
            for j in jobs {
                j.await.unwrap();
            }
            timer.await.unwrap();
            let peak = *max_jitter.lock().unwrap();
            assert!(
                peak < Duration::from_millis(80),
                "2-thread worker starvation detected: peak jitter {peak:?}"
            );
        });
    }

    #[test]
    fn fallback_emits_reset_before_starting_next_provider() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let script = Script::with(vec![("a", http_err(500)), ("b", ok("recovered"))]);
        let list = chain(&[("a", "openai"), ("b", "groq")]);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let out = rt.block_on(run_chain(
            &list,
            &script,
            &CompletionRequest::default(),
            &opts(1000),
            &CancellationToken::new(),
            None,
            Some(&tx),
        ));
        drop(tx);
        assert_eq!(out.result.unwrap().text, "recovered");
        let mut events = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            events.push(ev);
        }
        assert!(
            matches!(events[0], StreamEvent::Started { ref profile_id, .. } if profile_id == "a")
        );
        assert_eq!(events[1], StreamEvent::Reset);
        assert!(
            matches!(events[2], StreamEvent::Started { ref profile_id, .. } if profile_id == "b")
        );
        assert_eq!(events[3], StreamEvent::Delta("recovered".into()));
    }

    #[tokio::test]
    async fn run_chain_records_structured_attempt_error_fields() {
        let p = Profile {
            id: "openai".into(),
            label: "OpenAI".into(),
            preset: "openai".into(),
            provider: ProviderKind::OpenAi,
            base_url: "https://api.openai.com/v1".into(),
            model: "gpt-4.1-mini".into(),
            effort: None,
            command: String::new(),
            custom_args: String::new(),
            max_tokens: 1024,
            enabled: true,
        };
        let err = LlmError::new(ErrorCode::RateLimited, "error.http_rate_limited")
            .with_status(429)
            .with_retry_after_secs(15)
            .with_detail("quota exceeded");
        let script = Script::with(vec![("openai", Step::Reply(Err(err)))]);
        let list = vec![ChainProfile {
            profile: p,
            key: Some("sk-test".into()),
        }];
        let out = run_chain(
            &list,
            &script,
            &CompletionRequest::default(),
            &ChainOptions::default(),
            &CancellationToken::new(),
            None,
            None,
        )
        .await;
        assert!(out.result.is_err());
        assert_eq!(out.attempts.len(), 1);
        let a = &out.attempts[0];
        assert_eq!(a.error_key.as_deref(), Some("error.http_rate_limited"));
        assert_eq!(a.detail.as_deref(), Some("quota exceeded"));
        assert_eq!(a.status, Some(429));
        assert_eq!(a.retry_after_secs, Some(15));
        assert_eq!(a.class, Some(ErrorClass::RateLimited));
    }

    struct KeepAliveReply {
        status: u16,
        body: String,
        location: Option<String>,
        delay: Duration,
    }

    impl KeepAliveReply {
        fn ok(body: &str) -> Self {
            Self {
                status: 200,
                body: body.to_string(),
                location: None,
                delay: Duration::ZERO,
            }
        }

        fn redirect(location: String) -> Self {
            Self {
                status: 302,
                body: r#"{"error":{"message":"redirected"}}"#.to_string(),
                location: Some(location),
                delay: Duration::ZERO,
            }
        }

        fn slow(delay: Duration) -> Self {
            Self {
                status: 200,
                body: OK_BODY.to_string(),
                location: None,
                delay,
            }
        }
    }

    struct KeepAliveServer {
        base: String,
        connections: Arc<std::sync::atomic::AtomicUsize>,
        requests: Arc<Mutex<Vec<String>>>,
    }

    fn serve_keep_alive(responses: Vec<KeepAliveReply>) -> KeepAliveServer {
        use std::collections::VecDeque;
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let connections = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(VecDeque::from(responses)));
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

                        let reply = {
                            let mut q = queue.lock().unwrap();
                            if q.len() > 1 {
                                q.pop_front().unwrap()
                            } else {
                                q.front().map_or_else(
                                    || KeepAliveReply::ok(OK_BODY),
                                    |r| KeepAliveReply {
                                        status: r.status,
                                        body: r.body.clone(),
                                        location: r.location.clone(),
                                        delay: r.delay,
                                    },
                                )
                            }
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
                            .as_deref()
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

        KeepAliveServer {
            base,
            connections,
            requests,
        }
    }

    #[tokio::test]
    async fn default_completer_with_client_reuses_connection_and_preserves_policy() {
        use std::sync::atomic::Ordering;

        let server = serve_keep_alive(vec![
            KeepAliveReply::ok(OK_BODY),
            KeepAliveReply::ok(OK_BODY),
            KeepAliveReply::ok(OK_BODY),
            KeepAliveReply::redirect("http://127.0.0.1:1/never-follow".into()),
            KeepAliveReply::slow(Duration::from_secs(2)),
        ]);

        let shared_client = crate::providers::build_client().unwrap();
        let profile = api_profile("local", "custom", &server.base, "m1").profile;
        let req = CompletionRequest {
            system: "sys".into(),
            user: "usr".into(),
            ..Default::default()
        };
        let cancel = CancellationToken::new();

        // Two separately constructed completers sharing the same client, plus a cloned completer.
        let completer_a = DefaultCompleter::with_client(shared_client.clone());
        let completer_b = DefaultCompleter::with_client(shared_client);
        let completer_c = completer_b.clone();

        for completer in [&completer_a, &completer_b, &completer_c] {
            let out = completer
                .complete(&profile, None, &req, Duration::from_secs(5), &cancel, None)
                .await
                .unwrap();
            assert_eq!(out.text, "Final prompt.");
        }
        assert_eq!(server.connections.load(Ordering::SeqCst), 1);

        // Redirects must not be followed (Policy::none()) and still reuse the same connection.
        let redirect_err = completer_a
            .complete(&profile, None, &req, Duration::from_secs(5), &cancel, None)
            .await
            .unwrap_err();
        assert_eq!(redirect_err.status, Some(302));
        assert_eq!(server.requests.lock().unwrap().len(), 4);
        assert_eq!(server.connections.load(Ordering::SeqCst), 1);

        // Every request must carry the PromptLens User-Agent header.
        for seen in server.requests.lock().unwrap().iter() {
            assert!(
                seen.to_ascii_lowercase()
                    .contains("user-agent: promptlens\r\n"),
                "missing PromptLens user-agent in request:\n{seen}"
            );
        }

        // Per-request timeout remains enforced.
        let timeout_err = completer_a
            .complete(
                &profile,
                None,
                &req,
                Duration::from_millis(150),
                &cancel,
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(timeout_err.code, ErrorCode::Timeout);
        assert_eq!(timeout_err.message, "error.model_timeout");
    }

    #[tokio::test]
    async fn shared_client_eliminates_extra_tcp_handshakes_compared_to_new_completer() {
        use std::sync::atomic::Ordering;

        const ROUNDS: usize = 5;
        let req = CompletionRequest {
            system: "sys".into(),
            user: "usr".into(),
            ..Default::default()
        };
        let cancel = CancellationToken::new();

        // Baseline: DefaultCompleter::new() per request.
        let fresh_server = serve_keep_alive(vec![KeepAliveReply::ok(OK_BODY)]);
        let fresh_profile = api_profile("local", "custom", &fresh_server.base, "m1").profile;
        let fresh_started = Instant::now();
        for _ in 0..ROUNDS {
            let completer = DefaultCompleter::new().unwrap();
            let out = completer
                .complete(
                    &fresh_profile,
                    None,
                    &req,
                    Duration::from_secs(5),
                    &cancel,
                    None,
                )
                .await
                .unwrap();
            assert_eq!(out.text, "Final prompt.");
        }
        let fresh_elapsed = fresh_started.elapsed();
        let fresh_conns = fresh_server.connections.load(Ordering::SeqCst);

        // Shared client: DefaultCompleter::with_client() reusing one HttpClient.
        let shared_server = serve_keep_alive(vec![KeepAliveReply::ok(OK_BODY)]);
        let shared_profile = api_profile("local", "custom", &shared_server.base, "m1").profile;
        let shared_client = crate::providers::build_client().unwrap();
        let shared_started = Instant::now();
        for _ in 0..ROUNDS {
            let completer = DefaultCompleter::with_client(shared_client.clone());
            let out = completer
                .complete(
                    &shared_profile,
                    None,
                    &req,
                    Duration::from_secs(5),
                    &cancel,
                    None,
                )
                .await
                .unwrap();
            assert_eq!(out.text, "Final prompt.");
        }
        let shared_elapsed = shared_started.elapsed();
        let shared_conns = shared_server.connections.load(Ordering::SeqCst);

        eprintln!(
            "sequential {ROUNDS} requests: new_client={fresh_conns} conns ({fresh_elapsed:?}), shared_client={shared_conns} conns ({shared_elapsed:?})"
        );
        assert_eq!(fresh_conns, ROUNDS);
        assert_eq!(shared_conns, 1);
    }

    #[allow(dead_code)]
    fn _assert_send_sync(_: Arc<dyn Completer>) {}
}
