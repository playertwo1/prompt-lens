//! Clientes HTTP (`src/llm.ts` + `src/models.ts` do fork): OpenAI-compatível e Anthropic.
//!
//! Regras fixas do fork:
//! - nenhum parâmetro de amostragem (`temperature`, `top_p`, `top_k`) é enviado;
//! - `https` obrigatório, salvo `localhost`/`127.0.0.1`/`::1`;
//! - chave nunca na URL; `max_completion_tokens` só para `api.openai.com`.

use crate::context::CancellationToken;
use crate::error::{ErrorCode, LlmError};
use crate::presets::Profile;
use crate::presets::{ProviderKind, effective_base_url, effective_model};
use crate::prompts::strip_think;
use crate::stream::{CompletionOutput, StreamEvent, StreamSender, ThinkFilter, Utf8Decoder};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::Duration;

pub const ANTHROPIC_VERSION: &str = "2023-06-01";

/// `localhost`, `127.0.0.1`, `::1` e `[::1]`. URL inválida = não local.
pub fn is_local_url(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .is_some_and(|h| matches!(h.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]"))
}

/// `endpointUrl(base, path)`: valida o esquema e as credenciais e anexa `path` (`/chat/completions`,
/// `/v1/messages`, `/models`).
pub fn endpoint_url(base: &str, path: &str) -> Result<String, LlmError> {
    let mut url = Url::parse(base.trim()).map_err(|e| {
        LlmError::new(ErrorCode::InvalidParams, "error.invalid_url").with_detail(e.to_string())
    })?;
    let secure = url.scheme() == "https" || (url.scheme() == "http" && is_local_url(base));
    if !secure {
        return Err(LlmError::new(ErrorCode::InvalidParams, "error.https_only"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(LlmError::new(ErrorCode::InvalidParams, "error.key_in_url"));
    }
    url.set_query(None);
    url.set_fragment(None);
    let trimmed = url.path().trim_end_matches('/').to_string();
    url.set_path(&format!("{trimmed}{path}"));
    Ok(url.to_string())
}

/// `tokenLimitField(baseUrl)`.
pub fn token_limit_field(base_url: &str) -> &'static str {
    match Url::parse(base_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
    {
        Some(host) if host == "api.openai.com" => "max_completion_tokens",
        _ => "max_tokens",
    }
}

/// Configuração de uma chamada de API.
#[derive(Debug, Clone)]
pub struct ApiConfig {
    pub provider: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
    pub max_tokens: u32,
}

impl ApiConfig {
    /// Resolve URL e modelo efetivos de um perfil (a chave vem do `SecretStore`).
    pub fn from_profile(profile: &Profile, api_key: Option<String>) -> Self {
        Self {
            provider: profile.provider,
            base_url: effective_base_url(profile),
            model: effective_model(profile),
            api_key: api_key.filter(|k| !k.is_empty()),
            max_tokens: profile.max_tokens,
        }
    }
}

/// Imagem embutida (base64) para provedores que aceitam dados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageData {
    pub media_type: String,
    pub base64: String,
}

/// Requisição pronta para enviar (separada da rede para ser testável).
#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

fn check_key(cfg: &ApiConfig) -> Result<(), LlmError> {
    let local_openai = cfg.provider == ProviderKind::OpenAi && is_local_url(&cfg.base_url);
    if cfg.api_key.is_none() && !local_openai {
        return Err(LlmError::new(ErrorCode::InvalidParams, "error.no_key"));
    }
    Ok(())
}

fn auth_headers(cfg: &ApiConfig) -> Result<Vec<(String, String)>, LlmError> {
    match cfg.provider {
        ProviderKind::Anthropic => Ok(vec![
            ("x-api-key".into(), cfg.api_key.clone().unwrap_or_default()),
            ("anthropic-version".into(), ANTHROPIC_VERSION.into()),
        ]),
        ProviderKind::OpenAi => Ok(cfg
            .api_key
            .as_deref()
            .filter(|k| !k.is_empty())
            .map(|key| vec![("authorization".into(), format!("Bearer {key}"))])
            .unwrap_or_default()),
        ProviderKind::Cli => Err(LlmError::new(
            ErrorCode::InvalidParams,
            "error.not_api_profile",
        )),
    }
}

/// Quem falou em uma mensagem anterior da conversa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
}

/// Mensagem anterior enviada como contexto de uma conversa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub text: String,
}

/// Coloca as mensagens anteriores antes da mensagem atual, na ordem.
fn insert_history(req: &mut HttpRequest, provider: ProviderKind, history: &[ChatMessage]) {
    let Some(messages) = req.body.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    // Na OpenAI a mensagem de sistema ocupa a primeira posição.
    let at = usize::from(provider == ProviderKind::OpenAi);
    messages.splice(
        at..at,
        history.iter().map(|m| {
            let role = match m.role {
                ChatRole::User => "user",
                ChatRole::Assistant => "assistant",
            };
            json!({"role": role, "content": m.text})
        }),
    );
}

/// Monta URL, cabeçalhos e corpo da chamada de completar (sem rede).
pub fn build_request(
    cfg: &ApiConfig,
    system: &str,
    user: &str,
    images: &[ImageData],
) -> Result<HttpRequest, LlmError> {
    check_key(cfg)?;
    let mut headers = vec![("content-type".to_string(), "application/json".to_string())];
    headers.extend(auth_headers(cfg)?);
    match cfg.provider {
        ProviderKind::Anthropic => {
            let url = endpoint_url(&cfg.base_url, "/v1/messages")?;
            let content = if images.is_empty() {
                json!(user)
            } else {
                let mut parts: Vec<Value> = images
                    .iter()
                    .map(|i| json!({"type": "image", "source": {"type": "base64", "media_type": i.media_type, "data": i.base64}}))
                    .collect();
                parts.push(json!({"type": "text", "text": user}));
                Value::Array(parts)
            };
            let body = json!({
                "model": cfg.model,
                "max_tokens": cfg.max_tokens,
                "system": system,
                "messages": [{"role": "user", "content": content}],
                "stream": true,
            });
            Ok(HttpRequest { url, headers, body })
        }
        ProviderKind::OpenAi => {
            let url = endpoint_url(&cfg.base_url, "/chat/completions")?;
            let content = if images.is_empty() {
                json!(user)
            } else {
                let mut parts = vec![json!({"type": "text", "text": user})];
                parts.extend(images.iter().map(|i| {
                    json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{}", i.media_type, i.base64)}})
                }));
                Value::Array(parts)
            };
            let mut body = json!({
                "model": cfg.model,
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": content},
                ],
                "stream": true,
            });
            body[token_limit_field(&cfg.base_url)] = json!(cfg.max_tokens);
            Ok(HttpRequest { url, headers, body })
        }
        ProviderKind::Cli => Err(LlmError::new(
            ErrorCode::InvalidParams,
            "error.not_api_profile",
        )),
    }
}

fn http_error_message(body: &str, status_text: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        let msg = v
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| v.get("error").and_then(Value::as_str))
            .or_else(|| v.get("message").and_then(Value::as_str));
        if let Some(m) = msg.filter(|m| !m.is_empty()) {
            return m.to_string();
        }
    }
    let cut: String = body.chars().take(300).collect();
    if cut.trim().is_empty() {
        status_text.to_string()
    } else {
        cut
    }
}

fn openai_text(v: &Value) -> String {
    match v.pointer("/choices/0/message/content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

fn anthropic_text(v: &Value) -> String {
    v.get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

/// Interpreta a resposta HTTP JSON (não-streaming): erros, recusa, corte por limite de tokens e
/// extração do texto. Respostas cortadas por `max_tokens`/`length` preservam o texto gerado com
/// `truncated = true`.
pub fn parse_response(
    provider: ProviderKind,
    status: u16,
    status_text: &str,
    body: &str,
) -> Result<CompletionOutput, LlmError> {
    parse_response_with_retry_after(provider, status, status_text, body, None)
}

/// Igual a [`parse_response`], anexando o `Retry-After` numérico (em segundos) quando disponível.
pub fn parse_response_with_retry_after(
    provider: ProviderKind,
    status: u16,
    status_text: &str,
    body: &str,
    retry_after_secs: Option<u64>,
) -> Result<CompletionOutput, LlmError> {
    if !(200..300).contains(&status) {
        let (code, key) = match status {
            401 | 403 => (ErrorCode::ActionFailed, "error.http_auth"),
            404 => (ErrorCode::ActionFailed, "error.http_not_found"),
            429 => (ErrorCode::RateLimited, "error.http_rate_limited"),
            500..=599 => (ErrorCode::ActionFailed, "error.http_server"),
            _ => (ErrorCode::ActionFailed, "error.http"),
        };
        let mut err = LlmError::new(code, key)
            .with_status(status)
            .with_detail(http_error_message(body, status_text));
        if let Some(secs) = retry_after_secs {
            err = err.with_retry_after_secs(secs);
        }
        return Err(err);
    }
    let v: Value = serde_json::from_str(body).map_err(|_| {
        LlmError::new(ErrorCode::Unavailable, "error.bad_response").with_status(status)
    })?;
    let anthropic = provider == ProviderKind::Anthropic;
    if anthropic && v.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
        return Err(LlmError::new(ErrorCode::ActionFailed, "error.refused"));
    }
    let cut_off = if anthropic {
        v.get("stop_reason").and_then(Value::as_str) == Some("max_tokens")
    } else {
        v.pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            == Some("length")
    };
    let text = strip_think(&if anthropic {
        anthropic_text(&v)
    } else {
        openai_text(&v)
    });
    if text.is_empty() {
        let key = if cut_off {
            "error.cut_off"
        } else {
            "error.empty_answer"
        };
        return Err(LlmError::new(ErrorCode::ActionFailed, key));
    }
    Ok(CompletionOutput {
        text,
        truncated: cut_off,
    })
}

fn openai_delta_text(v: &Value) -> String {
    match v.pointer("/choices/0/delta/content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

/// Limite máximo de bytes por linha SSE antes de abortar a leitura.
const MAX_SSE_LINE_BYTES: usize = 512 * 1024;

/// Limite máximo de bytes para respostas JSON completas.
const MAX_JSON_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Limite máximo de bytes acumulados no texto final de uma resposta em streaming.
const MAX_STREAM_TEXT_BYTES: usize = 4 * 1024 * 1024;

/// Orçamento máximo de bytes drenados após `[DONE]`/`message_stop` para reaproveitar keep-alive.
const SSE_DRAIN_MAX_BYTES: usize = 16 * 1024;

/// Orçamento máximo de tempo drenando o fim do corpo HTTP após `sse.done`.
const SSE_DRAIN_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy)]
struct StreamLimits {
    max_line_bytes: usize,
    max_json_bytes: usize,
    max_text_bytes: usize,
}

impl StreamLimits {
    const DEFAULT: Self = Self {
        max_line_bytes: MAX_SSE_LINE_BYTES,
        max_json_bytes: MAX_JSON_BODY_BYTES,
        max_text_bytes: MAX_STREAM_TEXT_BYTES,
    };
}

fn response_too_large(detail: impl Into<String>) -> LlmError {
    LlmError::new(ErrorCode::Unavailable, "error.bad_response").with_detail(detail)
}

struct SseState {
    text: String,
    truncated: bool,
    done: bool,
    saw_data: bool,
    think: ThinkFilter,
    max_text_bytes: usize,
}

impl Default for SseState {
    fn default() -> Self {
        Self::with_max_text_bytes(MAX_STREAM_TEXT_BYTES)
    }
}

impl SseState {
    fn with_max_text_bytes(max_text_bytes: usize) -> Self {
        Self {
            text: String::new(),
            truncated: false,
            done: false,
            saw_data: false,
            think: ThinkFilter::default(),
            max_text_bytes,
        }
    }

    fn emit_delta(&mut self, raw: &str, stream: Option<&StreamSender>) -> Result<(), LlmError> {
        if raw.is_empty() {
            return Ok(());
        }
        let visible = self.think.push(raw);
        if !visible.is_empty() {
            if self.text.len().saturating_add(visible.len()) > self.max_text_bytes {
                return Err(response_too_large(format!(
                    "streamed response exceeded {} bytes",
                    self.max_text_bytes
                )));
            }
            self.text.push_str(&visible);
            if let Some(tx) = stream {
                let _ = tx.send(StreamEvent::Delta(visible));
            }
        }
        Ok(())
    }

    fn process_line(
        &mut self,
        provider: ProviderKind,
        raw_line: &str,
        stream: Option<&StreamSender>,
    ) -> Result<(), LlmError> {
        let line = raw_line.trim_end_matches('\r');
        let Some(rest) = line.strip_prefix("data:") else {
            return Ok(());
        };
        let payload = rest.strip_prefix(' ').unwrap_or(rest).trim();
        if payload.is_empty() {
            return Ok(());
        }
        self.saw_data = true;
        if payload == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let v: Value = serde_json::from_str(payload)
            .map_err(|_| LlmError::new(ErrorCode::Unavailable, "error.bad_response"))?;
        match provider {
            ProviderKind::Anthropic => {
                let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "content_block_delta" => {
                        if v.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta")
                            && let Some(t) = v.pointer("/delta/text").and_then(Value::as_str)
                        {
                            self.emit_delta(t, stream)?;
                        }
                    }
                    "message_delta" => {
                        match v.pointer("/delta/stop_reason").and_then(Value::as_str) {
                            Some("refusal") => {
                                return Err(LlmError::new(
                                    ErrorCode::ActionFailed,
                                    "error.refused",
                                ));
                            }
                            Some("max_tokens") => {
                                self.truncated = true;
                            }
                            _ => {}
                        }
                    }
                    "message_stop" => {
                        self.done = true;
                    }
                    "error" => {
                        let msg = v
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .unwrap_or("stream error");
                        return Err(LlmError::new(ErrorCode::ActionFailed, "error.http")
                            .with_detail(msg.to_string()));
                    }
                    _ => {}
                }
            }
            ProviderKind::OpenAi => {
                if v.get("error").is_some() {
                    let msg = http_error_message(payload, "stream error");
                    return Err(
                        LlmError::new(ErrorCode::ActionFailed, "error.http").with_detail(msg)
                    );
                }
                let delta = openai_delta_text(&v);
                if !delta.is_empty() {
                    self.emit_delta(&delta, stream)?;
                }
                if v.pointer("/choices/0/finish_reason")
                    .and_then(Value::as_str)
                    == Some("length")
                {
                    self.truncated = true;
                }
            }
            ProviderKind::Cli => {}
        }
        Ok(())
    }

    fn finish(mut self, stream: Option<&StreamSender>) -> Result<CompletionOutput, LlmError> {
        let tail = self.think.finish();
        if !tail.is_empty() {
            if self.text.len().saturating_add(tail.len()) > self.max_text_bytes {
                return Err(response_too_large(format!(
                    "streamed response exceeded {} bytes",
                    self.max_text_bytes
                )));
            }
            self.text.push_str(&tail);
            if let Some(tx) = stream {
                let _ = tx.send(StreamEvent::Delta(tail));
            }
        }
        if self.truncated
            && let Some(tx) = stream
        {
            let _ = tx.send(StreamEvent::Truncated);
        }
        let text = self.text.trim().to_string();
        if text.is_empty() {
            let key = if !self.saw_data {
                "error.bad_response"
            } else if self.truncated {
                "error.cut_off"
            } else {
                "error.empty_answer"
            };
            let code = if !self.saw_data {
                ErrorCode::Unavailable
            } else {
                ErrorCode::ActionFailed
            };
            return Err(LlmError::new(code, key));
        }
        Ok(CompletionOutput {
            text,
            truncated: self.truncated,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyMode {
    Detect,
    Sse,
    Json,
}

fn parse_retry_after_secs(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|&secs| secs > 0)
}

fn is_connection_refused_error(err: &(dyn std::error::Error + 'static)) -> bool {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(e) = cur {
        if let Some(io_err) = e.downcast_ref::<std::io::Error>()
            && io_err.kind() == std::io::ErrorKind::ConnectionRefused
        {
            return true;
        }
        cur = e.source();
    }
    let lower = err.to_string().to_ascii_lowercase();
    lower.contains("connection refused")
        || lower.contains("os error 10061")
        || lower.contains("os error 111")
}

fn map_transport_error(e: reqwest::Error) -> LlmError {
    if e.is_timeout() {
        LlmError::new(ErrorCode::Timeout, "error.model_timeout")
    } else if is_connection_refused_error(&e) {
        LlmError::new(ErrorCode::Unavailable, "error.connection_refused")
            .with_detail(e.without_url().to_string())
    } else {
        LlmError::new(ErrorCode::Unavailable, "error.network")
            .with_detail(e.without_url().to_string())
    }
}

pub use reqwest::Client as HttpClient;

/// Cliente `reqwest` com `rustls` (sem proxy do sistema por padrão do build; sem redirecionamentos
/// para outros hosts, pois a chave iria junto no cabeçalho).
pub fn build_client() -> Result<reqwest::Client, LlmError> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("PromptLens")
        .build()
        .map_err(|e| {
            LlmError::new(ErrorCode::Unavailable, "error.network").with_detail(e.to_string())
        })
}

async fn send(
    client: &reqwest::Client,
    method: reqwest::Method,
    req: &HttpRequest,
    timeout: Duration,
    body: bool,
) -> Result<(u16, String, Option<u64>, String), LlmError> {
    let mut rb = client.request(method, &req.url).timeout(timeout);
    for (k, v) in &req.headers {
        rb = rb.header(k, v);
    }
    if body {
        rb = rb.body(req.body.to_string());
    }
    let resp = rb.send().await.map_err(map_transport_error)?;
    let status = resp.status();
    let reason = status.canonical_reason().unwrap_or("").to_string();
    let retry_after = parse_retry_after_secs(resp.headers());
    let text = resp.text().await.map_err(map_transport_error)?;
    Ok((status.as_u16(), reason, retry_after, text))
}

fn process_sse_text(
    text: &str,
    line_buf: &mut String,
    sse: &mut SseState,
    provider: ProviderKind,
    stream: Option<&StreamSender>,
    max_line_bytes: usize,
) -> Result<(), LlmError> {
    for piece in text.split_inclusive('\n') {
        if line_buf.len().saturating_add(piece.len()) > max_line_bytes {
            return Err(response_too_large(format!(
                "SSE line exceeded {max_line_bytes} bytes"
            )));
        }
        line_buf.push_str(piece);
        if line_buf.ends_with('\n') {
            line_buf.pop();
            sse.process_line(provider, line_buf, stream)?;
            line_buf.clear();
            if sse.done {
                break;
            }
        }
    }
    Ok(())
}

async fn drain_response_tail(
    resp: &mut reqwest::Response,
    cancel: &CancellationToken,
    request_deadline: tokio::time::Instant,
) {
    let drain_deadline = (tokio::time::Instant::now() + SSE_DRAIN_TIMEOUT).min(request_deadline);
    let mut drained: usize = 0;
    while drained < SSE_DRAIN_MAX_BYTES {
        let next = tokio::select! {
            biased;
            () = cancel.cancelled() => break,
            () = tokio::time::sleep_until(drain_deadline) => break,
            res = resp.chunk() => res,
        };
        match next {
            Ok(Some(bytes)) => {
                drained = drained.saturating_add(bytes.len());
            }
            Ok(None) | Err(_) => break,
        }
    }
}

async fn send_streaming(
    client: &reqwest::Client,
    provider: ProviderKind,
    req: &HttpRequest,
    timeout: Duration,
    cancel: &CancellationToken,
    stream: Option<&StreamSender>,
) -> Result<CompletionOutput, LlmError> {
    send_streaming_with_limits(
        client,
        provider,
        req,
        timeout,
        cancel,
        stream,
        StreamLimits::DEFAULT,
    )
    .await
}

async fn send_streaming_with_limits(
    client: &reqwest::Client,
    provider: ProviderKind,
    req: &HttpRequest,
    timeout: Duration,
    cancel: &CancellationToken,
    stream: Option<&StreamSender>,
    limits: StreamLimits,
) -> Result<CompletionOutput, LlmError> {
    let deadline = tokio::time::Instant::now() + timeout;
    let mut rb = client.post(&req.url).timeout(timeout);
    for (k, v) in &req.headers {
        rb = rb.header(k, v);
    }
    rb = rb.body(req.body.to_string());
    let mut resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled")),
        () = tokio::time::sleep_until(deadline) => return Err(LlmError::new(ErrorCode::Timeout, "error.model_timeout")),
        res = rb.send() => res.map_err(map_transport_error)?,
    };
    let status = resp.status();
    let status_u16 = status.as_u16();
    let reason = status.canonical_reason().unwrap_or("").to_string();
    let retry_after = parse_retry_after_secs(resp.headers());
    if !(200..300).contains(&status_u16) {
        let body = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled")),
            () = tokio::time::sleep_until(deadline) => return Err(LlmError::new(ErrorCode::Timeout, "error.model_timeout")),
            res = resp.text() => res.map_err(map_transport_error)?,
        };
        return parse_response_with_retry_after(provider, status_u16, &reason, &body, retry_after);
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut mode = if content_type.contains("text/event-stream") {
        BodyMode::Sse
    } else if content_type.contains("application/json") {
        BodyMode::Json
    } else {
        BodyMode::Detect
    };

    let mut decoder = Utf8Decoder::new();
    let mut line_buf = String::new();
    let mut json_buf = String::new();
    let mut sse = SseState::with_max_text_bytes(limits.max_text_bytes);

    loop {
        let chunk = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled")),
            () = tokio::time::sleep_until(deadline) => return Err(LlmError::new(ErrorCode::Timeout, "error.model_timeout")),
            res = resp.chunk() => res.map_err(map_transport_error)?,
        };
        let Some(bytes) = chunk else {
            break;
        };
        let text = decoder.push(&bytes);
        if text.is_empty() {
            continue;
        }
        if mode == BodyMode::Detect {
            let max_detect = limits.max_line_bytes.max(limits.max_json_bytes);
            if line_buf.len().saturating_add(text.len()) > max_detect {
                return Err(response_too_large(format!(
                    "response exceeded {max_detect} bytes"
                )));
            }
            line_buf.push_str(&text);
            let trimmed = line_buf.trim_start();
            if trimmed.is_empty() {
                if line_buf.len() > limits.max_line_bytes {
                    return Err(response_too_large(format!(
                        "SSE line exceeded {} bytes",
                        limits.max_line_bytes
                    )));
                }
                continue;
            }
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                if line_buf.len() > limits.max_json_bytes {
                    return Err(response_too_large(format!(
                        "JSON response exceeded {} bytes",
                        limits.max_json_bytes
                    )));
                }
                mode = BodyMode::Json;
                json_buf.push_str(&line_buf);
                line_buf.clear();
                continue;
            }
            mode = BodyMode::Sse;
            let buffered = std::mem::take(&mut line_buf);
            process_sse_text(
                &buffered,
                &mut line_buf,
                &mut sse,
                provider,
                stream,
                limits.max_line_bytes,
            )?;
        } else if mode == BodyMode::Json {
            if json_buf.len().saturating_add(text.len()) > limits.max_json_bytes {
                return Err(response_too_large(format!(
                    "JSON response exceeded {} bytes",
                    limits.max_json_bytes
                )));
            }
            json_buf.push_str(&text);
            continue;
        } else {
            process_sse_text(
                &text,
                &mut line_buf,
                &mut sse,
                provider,
                stream,
                limits.max_line_bytes,
            )?;
        }

        if sse.done {
            drain_response_tail(&mut resp, cancel, deadline).await;
            break;
        }
    }

    if cancel.is_cancelled() {
        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
    }

    let trailing = decoder.finish();
    if mode == BodyMode::Detect {
        let max_detect = limits.max_line_bytes.max(limits.max_json_bytes);
        if line_buf.len().saturating_add(trailing.len()) > max_detect {
            return Err(response_too_large(format!(
                "response exceeded {max_detect} bytes"
            )));
        }
        line_buf.push_str(&trailing);
        let trimmed = line_buf.trim_start();
        if trimmed.starts_with('{') || trimmed.starts_with('[') {
            if line_buf.len() > limits.max_json_bytes {
                return Err(response_too_large(format!(
                    "JSON response exceeded {} bytes",
                    limits.max_json_bytes
                )));
            }
            mode = BodyMode::Json;
            json_buf = std::mem::take(&mut line_buf);
        } else {
            mode = BodyMode::Sse;
        }
    } else if mode == BodyMode::Json {
        if json_buf.len().saturating_add(trailing.len()) > limits.max_json_bytes {
            return Err(response_too_large(format!(
                "JSON response exceeded {} bytes",
                limits.max_json_bytes
            )));
        }
        json_buf.push_str(&trailing);
    } else if !sse.done && !trailing.is_empty() {
        process_sse_text(
            &trailing,
            &mut line_buf,
            &mut sse,
            provider,
            stream,
            limits.max_line_bytes,
        )?;
    }

    if mode == BodyMode::Json {
        let out = parse_response(provider, status_u16, &reason, &json_buf)?;
        if let Some(tx) = stream {
            if !out.text.is_empty() {
                let _ = tx.send(StreamEvent::Delta(out.text.clone()));
            }
            if out.truncated {
                let _ = tx.send(StreamEvent::Truncated);
            }
        }
        return Ok(out);
    }

    if !sse.done && !line_buf.is_empty() {
        for line in line_buf.split('\n') {
            if line.len() > limits.max_line_bytes {
                return Err(response_too_large(format!(
                    "SSE line exceeded {} bytes",
                    limits.max_line_bytes
                )));
            }
            sse.process_line(provider, line, stream)?;
            if sse.done {
                break;
            }
        }
    }
    sse.finish(stream)
}

/// Completa um prompt em um provedor de API, abortando imediatamente a requisição HTTP
/// quando `cancel` é disparado e emitindo eventos incrementais em `stream`.
#[expect(
    clippy::too_many_arguments,
    reason = "Recebe cliente HTTP, configuração, prompt, anexos, timeout, cancelamento e canal de streaming."
)]
pub async fn complete_cancellable(
    client: &reqwest::Client,
    cfg: &ApiConfig,
    system: &str,
    user: &str,
    images: &[ImageData],
    timeout: Duration,
    cancel: &CancellationToken,
    stream: Option<&StreamSender>,
) -> Result<CompletionOutput, LlmError> {
    let turn = ChatTurn {
        system,
        history: &[],
        user,
        images,
    };
    complete_chat_cancellable(client, cfg, turn, timeout, cancel, stream).await
}

/// Conteúdo de uma chamada com as mensagens anteriores da conversa.
#[derive(Debug, Clone, Copy)]
pub struct ChatTurn<'a> {
    pub system: &'a str,
    pub history: &'a [ChatMessage],
    pub user: &'a str,
    pub images: &'a [ImageData],
}

/// Como [`complete_cancellable`], levando junto as mensagens anteriores.
pub async fn complete_chat_cancellable(
    client: &reqwest::Client,
    cfg: &ApiConfig,
    turn: ChatTurn<'_>,
    timeout: Duration,
    cancel: &CancellationToken,
    stream: Option<&StreamSender>,
) -> Result<CompletionOutput, LlmError> {
    if cancel.is_cancelled() {
        return Err(LlmError::new(ErrorCode::Cancelled, "error.cancelled"));
    }
    let mut req = build_request(cfg, turn.system, turn.user, turn.images)?;
    insert_history(&mut req, cfg.provider, turn.history);
    send_streaming(client, cfg.provider, &req, timeout, cancel, stream).await
}

// ---------------------------------------------------------------------------
// Catálogo de modelos
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// Lê `{ "data": [{ "id": ... }] }` (OpenAI, OpenRouter, Groq, Ollama...) ou o formato da
/// Anthropic (`display_name`). Ids do Gemini vêm como `models/gemini-...`. Ordenado e sem repetidos.
pub fn parse_models(body: &str) -> Result<Vec<ModelInfo>, LlmError> {
    let v: Value = serde_json::from_str(body).map_err(|_| bad_catalog("invalid JSON"))?;
    let list = v
        .get("data")
        .or_else(|| v.get("models"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut out = read_models(list);
    sort_models(&mut out);
    Ok(out)
}

fn read_models(list: &[Value]) -> Vec<ModelInfo> {
    list.iter()
        .filter_map(|m| {
            let raw = m
                .get("id")
                .or_else(|| m.get("name"))
                .and_then(Value::as_str)?;
            let id = raw.strip_prefix("models/").unwrap_or(raw).to_string();
            if id.is_empty() {
                return None;
            }
            let name = m
                .get("display_name")
                .and_then(Value::as_str)
                .unwrap_or(&id)
                .to_string();
            Some(ModelInfo { id, name })
        })
        .collect()
}

fn sort_models(models: &mut Vec<ModelInfo>) {
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
}

fn bad_catalog(detail: &str) -> LlmError {
    LlmError::new(ErrorCode::Unavailable, "error.bad_response").with_detail(detail.to_string())
}

/// Máximo de páginas lidas do catálogo da Anthropic; passar disso é erro, não lista parcial.
pub const MAX_CATALOG_PAGES: usize = 20;
const ANTHROPIC_PAGE_SIZE: &str = "1000";

/// Uma página de `GET /v1/models` da Anthropic. Devolve o cursor da próxima, quando há.
fn parse_anthropic_page(body: &str) -> Result<(Vec<ModelInfo>, Option<String>), LlmError> {
    let v: Value = serde_json::from_str(body).map_err(|_| bad_catalog("invalid JSON"))?;
    let list = v
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| bad_catalog("catalog page without data"))?;
    let next = match v.get("has_more").and_then(Value::as_bool) {
        Some(true) => Some(
            v.get("last_id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| bad_catalog("catalog cursor missing"))?
                .to_string(),
        ),
        _ => None,
    };
    Ok((read_models(list), next))
}

fn anthropic_page_url(url: &str, after_id: Option<&str>) -> Result<String, LlmError> {
    let mut url = Url::parse(url)
        .map_err(|_| LlmError::new(ErrorCode::InvalidParams, "error.invalid_url"))?;
    {
        let mut query = url.query_pairs_mut();
        query.append_pair("limit", ANTHROPIC_PAGE_SIZE);
        if let Some(id) = after_id {
            query.append_pair("after_id", id);
        }
    }
    Ok(url.to_string())
}

/// Catálogo da chave usada: `/models`, ou todas as páginas de `/v1/models` na Anthropic. Qualquer
/// página que falhe, cursor repetido ou excesso de páginas devolve erro, nunca uma lista parcial.
pub async fn fetch_models(
    client: &reqwest::Client,
    cfg: &ApiConfig,
    timeout: Duration,
) -> Result<Vec<ModelInfo>, LlmError> {
    check_key(cfg)?;
    let headers = auth_headers(cfg)?;
    let paged = cfg.provider == ProviderKind::Anthropic;
    let url = match cfg.provider {
        ProviderKind::Anthropic => endpoint_url(&cfg.base_url, "/v1/models")?,
        ProviderKind::OpenAi => endpoint_url(&cfg.base_url, "/models")?,
        ProviderKind::Cli => {
            return Err(LlmError::new(
                ErrorCode::InvalidParams,
                "error.not_api_profile",
            ));
        }
    };
    let mut found = Vec::new();
    let mut cursors = HashSet::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_CATALOG_PAGES {
        let req = HttpRequest {
            url: if paged {
                anthropic_page_url(&url, after.as_deref())?
            } else {
                url.clone()
            },
            headers: headers.clone(),
            body: Value::Null,
        };
        let (status, reason, retry_after, body) =
            send(client, reqwest::Method::GET, &req, timeout, false).await?;
        if !(200..300).contains(&status) {
            return Err(parse_response_with_retry_after(
                cfg.provider,
                status,
                &reason,
                &body,
                retry_after,
            )
            .unwrap_err());
        }
        if !paged {
            return parse_models(&body);
        }
        let (models, next) = parse_anthropic_page(&body)?;
        found.extend(models);
        let Some(next) = next else {
            sort_models(&mut found);
            return Ok(found);
        };
        if !cursors.insert(next.clone()) {
            return Err(bad_catalog("catalog cursor repeated"));
        }
        after = Some(next);
    }
    Err(bad_catalog("catalog exceeded the page limit"))
}

#[cfg(test)]
pub(crate) mod testing {
    //! Servidor HTTP mínimo em `std::net` para testes (sem dependências extras).
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    #[derive(Clone)]
    pub struct Canned {
        pub status: u16,
        pub content_type: String,
        pub chunks: Vec<Vec<u8>>,
        /// Espera antes de responder (simula um modelo lento).
        pub delay: Duration,
        /// Espera entre chunks (simula streaming lento).
        pub chunk_delay: Duration,
        pub retry_after: Option<String>,
    }

    impl Canned {
        pub fn ok(body: &str) -> Self {
            Self {
                status: 200,
                content_type: "application/json".to_string(),
                chunks: vec![body.as_bytes().to_vec()],
                delay: Duration::ZERO,
                chunk_delay: Duration::ZERO,
                retry_after: None,
            }
        }
        pub fn status(status: u16, body: &str) -> Self {
            Self {
                status,
                content_type: "application/json".to_string(),
                chunks: vec![body.as_bytes().to_vec()],
                delay: Duration::ZERO,
                chunk_delay: Duration::ZERO,
                retry_after: None,
            }
        }
        pub fn with_retry_after(mut self, value: &str) -> Self {
            self.retry_after = Some(value.to_string());
            self
        }
        pub fn slow(delay: Duration) -> Self {
            Self {
                status: 200,
                content_type: "application/json".to_string(),
                chunks: vec![b"{}".to_vec()],
                delay,
                chunk_delay: Duration::ZERO,
                retry_after: None,
            }
        }
        pub fn sse(chunks: Vec<&str>) -> Self {
            Self {
                status: 200,
                content_type: "text/event-stream".to_string(),
                chunks: chunks.into_iter().map(|s| s.as_bytes().to_vec()).collect(),
                delay: Duration::ZERO,
                chunk_delay: Duration::ZERO,
                retry_after: None,
            }
        }
        pub fn sse_bytes(chunks: Vec<Vec<u8>>, chunk_delay: Duration) -> Self {
            Self {
                status: 200,
                content_type: "text/event-stream".to_string(),
                chunks,
                delay: Duration::ZERO,
                chunk_delay,
                retry_after: None,
            }
        }
        pub fn plain(body: &str) -> Self {
            Self {
                status: 200,
                content_type: "text/plain".to_string(),
                chunks: vec![body.as_bytes().to_vec()],
                delay: Duration::ZERO,
                chunk_delay: Duration::ZERO,
                retry_after: None,
            }
        }
    }

    pub struct MockServer {
        pub base: String,
        pub requests: Arc<Mutex<Vec<String>>>,
    }

    fn handle(mut stream: TcpStream, canned: &Canned, log: &Mutex<Vec<String>>) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut data = Vec::new();
        let mut buf = [0u8; 4096];
        let header_end = loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break None,
                Ok(n) => {
                    data.extend_from_slice(&buf[..n]);
                    if let Some(p) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        break Some(p + 4);
                    }
                }
            }
        };
        if let Some(end) = header_end {
            let head = String::from_utf8_lossy(&data[..end]).to_string();
            let len = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            while data.len() < end + len {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => data.extend_from_slice(&buf[..n]),
                }
            }
            log.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&data).to_string());
        }
        thread::sleep(canned.delay);
        let reason = if canned.status == 200 { "OK" } else { "Error" };
        let total_len: usize = canned.chunks.iter().map(Vec::len).sum();
        let retry_header = canned
            .retry_after
            .as_deref()
            .map(|v| format!("retry-after: {v}\r\n"))
            .unwrap_or_default();
        let head = format!(
            "HTTP/1.1 {} {}\r\ncontent-type: {}\r\n{}content-length: {}\r\nconnection: close\r\n\r\n",
            canned.status, reason, canned.content_type, retry_header, total_len
        );
        if stream.write_all(head.as_bytes()).is_err() {
            return;
        }
        let _ = stream.flush();
        for (idx, chunk) in canned.chunks.iter().enumerate() {
            if idx > 0 && !canned.chunk_delay.is_zero() {
                thread::sleep(canned.chunk_delay);
            }
            if stream.write_all(chunk).is_err() {
                return;
            }
            let _ = stream.flush();
        }
    }

    /// Sobe um servidor em `127.0.0.1:<porta livre>`; cada conexão recebe a próxima resposta da
    /// lista (a última se repete). `base` é `http://127.0.0.1:<porta>`.
    pub fn serve(responses: Vec<Canned>) -> MockServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = requests.clone();
        thread::spawn(move || {
            for (i, stream) in listener.incoming().enumerate() {
                let Ok(stream) = stream else { break };
                let canned = responses[i.min(responses.len() - 1)].clone();
                let log = log.clone();
                thread::spawn(move || handle(stream, &canned, &log));
            }
        });
        MockServer { base, requests }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    fn cfg(provider: ProviderKind, base: &str) -> ApiConfig {
        ApiConfig {
            provider,
            base_url: base.into(),
            model: "m1".into(),
            api_key: Some("k-123".into()),
            max_tokens: 8000,
        }
    }

    #[test]
    fn token_limit_field_fixture_cases() {
        assert_eq!(
            token_limit_field("https://api.openai.com/v1"),
            "max_completion_tokens"
        );
        assert_eq!(
            token_limit_field("https://openrouter.ai/api/v1"),
            "max_tokens"
        );
        assert_eq!(token_limit_field("http://localhost:11434/v1"), "max_tokens");
        assert_eq!(token_limit_field("not a url"), "max_tokens");
    }

    #[test]
    fn endpoint_url_fixture_cases() {
        assert_eq!(
            endpoint_url("https://api.openai.com/v1/", "/chat/completions").unwrap(),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            endpoint_url("http://localhost:11434/v1", "/chat/completions").unwrap(),
            "http://localhost:11434/v1/chat/completions"
        );
        let http = endpoint_url("http://example.com/v1", "/chat/completions").unwrap_err();
        assert_eq!(
            (http.code, http.message.as_str()),
            (ErrorCode::InvalidParams, "error.https_only")
        );
        let creds =
            endpoint_url("https://user:pass@api.openai.com/v1", "/chat/completions").unwrap_err();
        assert_eq!(
            (creds.code, creds.message.as_str()),
            (ErrorCode::InvalidParams, "error.key_in_url")
        );
        assert_eq!(
            endpoint_url("https://api.openai.com/v1?x=1#h", "/models").unwrap(),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            endpoint_url("https://api.anthropic.com", "/v1/messages").unwrap(),
            "https://api.anthropic.com/v1/messages"
        );
        assert_eq!(
            endpoint_url("not a url", "/x").unwrap_err().code,
            ErrorCode::InvalidParams
        );
    }

    #[test]
    fn local_url_detection() {
        for u in [
            "http://localhost:1234/v1",
            "http://127.0.0.1:8080",
            "http://[::1]:11434/v1",
        ] {
            assert!(is_local_url(u), "{u}");
        }
        for u in [
            "https://api.openai.com",
            "http://192.168.0.2:1234",
            "garbage",
        ] {
            assert!(!is_local_url(u), "{u}");
        }
    }

    #[test]
    fn openai_request_has_no_sampling_params_and_uses_the_right_limit_field() {
        let r = build_request(
            &cfg(ProviderKind::OpenAi, "https://api.openai.com/v1"),
            "SYS",
            "USR",
            &[],
        )
        .unwrap();
        assert_eq!(r.url, "https://api.openai.com/v1/chat/completions");
        assert!(
            r.headers
                .contains(&("authorization".into(), "Bearer k-123".into()))
        );
        assert_eq!(r.body["max_completion_tokens"], 8000);
        assert_eq!(r.body["stream"], true);
        assert!(r.body.get("max_tokens").is_none());
        assert_eq!(
            r.body["messages"][0],
            json!({"role": "system", "content": "SYS"})
        );
        assert_eq!(
            r.body["messages"][1],
            json!({"role": "user", "content": "USR"})
        );
        for forbidden in ["temperature", "top_p", "top_k"] {
            assert!(r.body.get(forbidden).is_none(), "{forbidden}");
        }

        let r = build_request(
            &cfg(ProviderKind::OpenAi, "https://openrouter.ai/api/v1"),
            "S",
            "U",
            &[],
        )
        .unwrap();
        assert_eq!(r.body["max_tokens"], 8000);
        assert!(r.body.get("max_completion_tokens").is_none());
    }

    #[test]
    fn openai_images_follow_text_then_image_url() {
        let img = ImageData {
            media_type: "image/png".into(),
            base64: "QUJD".into(),
        };
        let r = build_request(
            &cfg(ProviderKind::OpenAi, "https://openrouter.ai/api/v1"),
            "S",
            "U",
            &[img],
        )
        .unwrap();
        let content = &r.body["messages"][1]["content"];
        assert_eq!(content[0], json!({"type": "text", "text": "U"}));
        assert_eq!(
            content[1],
            json!({"type": "image_url", "image_url": {"url": "data:image/png;base64,QUJD"}})
        );
    }

    #[test]
    fn anthropic_request_shape() {
        let img = ImageData {
            media_type: "image/jpeg".into(),
            base64: "QUJD".into(),
        };
        let r = build_request(
            &cfg(ProviderKind::Anthropic, "https://api.anthropic.com"),
            "SYS",
            "USR",
            &[img],
        )
        .unwrap();
        assert_eq!(r.url, "https://api.anthropic.com/v1/messages");
        assert!(r.headers.contains(&("x-api-key".into(), "k-123".into())));
        assert!(
            r.headers
                .contains(&("anthropic-version".into(), "2023-06-01".into()))
        );
        assert_eq!(r.body["system"], "SYS");
        assert_eq!(r.body["max_tokens"], 8000);
        assert_eq!(r.body["stream"], true);
        let content = &r.body["messages"][0]["content"];
        assert_eq!(content[0]["type"], "image");
        assert_eq!(
            content[0]["source"],
            json!({"type": "base64", "media_type": "image/jpeg", "data": "QUJD"})
        );
        assert_eq!(content[1], json!({"type": "text", "text": "USR"}));
        assert!(r.body.get("temperature").is_none());
        let plain = build_request(
            &cfg(ProviderKind::Anthropic, "https://api.anthropic.com"),
            "S",
            "U",
            &[],
        )
        .unwrap();
        assert_eq!(plain.body["messages"][0]["content"], "U");
    }

    #[test]
    fn history_goes_before_the_current_message_in_order() {
        let history = [
            ChatMessage {
                role: ChatRole::User,
                text: "primeira".into(),
            },
            ChatMessage {
                role: ChatRole::Assistant,
                text: "resposta".into(),
            },
        ];
        for (provider, expected) in [
            (
                ProviderKind::Anthropic,
                vec!["primeira", "resposta", "atual"],
            ),
            (
                ProviderKind::OpenAi,
                vec!["S", "primeira", "resposta", "atual"],
            ),
        ] {
            let cfg = ApiConfig {
                provider,
                base_url: "https://example.com/v1".into(),
                model: "m".into(),
                api_key: Some("k".into()),
                max_tokens: 10,
            };
            let mut req = build_request(&cfg, "S", "atual", &[]).unwrap();
            insert_history(&mut req, provider, &history);
            let texts: Vec<_> = req.body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["content"].as_str().unwrap())
                .collect();
            assert_eq!(texts, expected);
        }
    }

    #[test]
    fn missing_key_is_invalid_params_except_for_local_openai() {
        let mut c = cfg(ProviderKind::OpenAi, "https://api.openai.com/v1");
        c.api_key = None;
        assert_eq!(
            build_request(&c, "S", "U", &[]).unwrap_err().message,
            "error.no_key"
        );
        c.base_url = "http://localhost:11434/v1".into();
        let r = build_request(&c, "S", "U", &[]).unwrap();
        assert!(!r.headers.iter().any(|(k, _)| k == "authorization"));
        let mut a = cfg(ProviderKind::Anthropic, "http://localhost:9");
        a.api_key = None;
        assert_eq!(
            build_request(&a, "S", "U", &[]).unwrap_err().code,
            ErrorCode::InvalidParams
        );
    }

    #[test]
    fn parse_response_extracts_text_and_strips_think() {
        let openai = r#"{"choices":[{"message":{"content":"<think>x</think> Do it. "},"finish_reason":"stop"}]}"#;
        assert_eq!(
            parse_response(ProviderKind::OpenAi, 200, "OK", openai).unwrap(),
            CompletionOutput::complete("Do it.")
        );
        let parts = r#"{"choices":[{"message":{"content":[{"type":"text","text":"A"},{"type":"text","text":"B"}]}}]}"#;
        assert_eq!(
            parse_response(ProviderKind::OpenAi, 200, "OK", parts).unwrap(),
            CompletionOutput::complete("AB")
        );
        let anthropic = r#"{"content":[{"type":"text","text":"Hello "},{"type":"tool_use"},{"type":"text","text":"world"}],"stop_reason":"end_turn"}"#;
        assert_eq!(
            parse_response(ProviderKind::Anthropic, 200, "OK", anthropic).unwrap(),
            CompletionOutput::complete("Hello world")
        );
    }

    #[test]
    fn parse_response_error_classification() {
        let e = parse_response(
            ProviderKind::OpenAi,
            429,
            "Too Many",
            r#"{"error":{"message":"slow down"}}"#,
        )
        .unwrap_err();
        assert_eq!(
            (e.code, e.status, e.detail.as_deref()),
            (ErrorCode::RateLimited, Some(429), Some("slow down"))
        );
        assert!(e.is_transient());
        let e = parse_response(ProviderKind::OpenAi, 500, "ISE", "boom").unwrap_err();
        assert_eq!(
            (e.code, e.status, e.detail.as_deref()),
            (ErrorCode::ActionFailed, Some(500), Some("boom"))
        );
        assert!(e.is_transient());
        let e = parse_response(
            ProviderKind::OpenAi,
            401,
            "Unauthorized",
            r#"{"error":"bad key"}"#,
        )
        .unwrap_err();
        assert_eq!(e.detail.as_deref(), Some("bad key"));
        assert!(!e.is_transient());
        let e = parse_response(ProviderKind::OpenAi, 503, "Unavailable", "").unwrap_err();
        assert_eq!(e.detail.as_deref(), Some("Unavailable"));
        let e = parse_response(
            ProviderKind::OpenAi,
            200,
            "OK",
            "<html>captive portal</html>",
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::Unavailable);
        assert!(e.is_transient());
    }

    #[test]
    fn parse_response_maps_status_specific_i18n_keys() {
        let auth =
            parse_response(ProviderKind::OpenAi, 401, "Unauthorized", "bad key").unwrap_err();
        assert_eq!(auth.message, "error.http_auth");
        assert_eq!(auth.status, Some(401));
        assert!(!auth.is_transient());

        let forbidden =
            parse_response(ProviderKind::OpenAi, 403, "Forbidden", "denied").unwrap_err();
        assert_eq!(forbidden.message, "error.http_auth");
        assert_eq!(forbidden.status, Some(403));

        let not_found =
            parse_response(ProviderKind::OpenAi, 404, "Not Found", "unknown model").unwrap_err();
        assert_eq!(not_found.message, "error.http_not_found");
        assert_eq!(not_found.status, Some(404));

        let rate = parse_response_with_retry_after(
            ProviderKind::OpenAi,
            429,
            "Too Many Requests",
            r#"{"error":{"message":"slow down"}}"#,
            Some(15),
        )
        .unwrap_err();
        assert_eq!(rate.message, "error.http_rate_limited");
        assert_eq!(rate.code, ErrorCode::RateLimited);
        assert_eq!(rate.retry_after_secs, Some(15));
        assert!(rate.is_transient());

        let server =
            parse_response(ProviderKind::OpenAi, 503, "Service Unavailable", "").unwrap_err();
        assert_eq!(server.message, "error.http_server");
        assert_eq!(server.status, Some(503));
        assert!(server.is_transient());
    }

    #[tokio::test]
    async fn send_parses_numeric_retry_after_and_ignores_non_numeric() {
        let client = build_client().unwrap();
        let server = testing::serve(vec![
            testing::Canned::status(429, r#"{"error":{"message":"quota"}}"#).with_retry_after("15"),
            testing::Canned::status(429, r#"{"error":{"message":"quota"}}"#)
                .with_retry_after("Wed, 21 Oct 2026 07:28:00 GMT"),
        ]);
        let cfg = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: server.base.clone(),
            model: "gpt-4.1-mini".into(),
            api_key: None,
            max_tokens: 64,
        };
        let err_num = complete_cancellable(
            &client,
            &cfg,
            "sys",
            "hi",
            &[],
            Duration::from_secs(5),
            &CancellationToken::new(),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err_num.message, "error.http_rate_limited");
        assert_eq!(err_num.status, Some(429));
        assert_eq!(err_num.retry_after_secs, Some(15));

        let err_date = complete_cancellable(
            &client,
            &cfg,
            "sys",
            "hi",
            &[],
            Duration::from_secs(5),
            &CancellationToken::new(),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err_date.message, "error.http_rate_limited");
        assert_eq!(err_date.status, Some(429));
        assert_eq!(err_date.retry_after_secs, None);
    }

    #[test]
    fn connection_refused_detection_recognizes_io_error() {
        let io_err = std::io::Error::new(std::io::ErrorKind::ConnectionRefused, "refused");
        assert!(is_connection_refused_error(&io_err));
        let other_err = std::io::Error::new(std::io::ErrorKind::BrokenPipe, "pipe");
        assert!(!is_connection_refused_error(&other_err));
    }

    #[test]
    fn refusal_cut_off_and_empty_answers() {
        let refusal = r#"{"content":[],"stop_reason":"refusal"}"#;
        assert_eq!(
            parse_response(ProviderKind::Anthropic, 200, "OK", refusal)
                .unwrap_err()
                .message,
            "error.refused"
        );
        let cut = r#"{"content":[{"type":"text","text":"half"}],"stop_reason":"max_tokens"}"#;
        assert_eq!(
            parse_response(ProviderKind::Anthropic, 200, "OK", cut).unwrap(),
            CompletionOutput::truncated("half")
        );
        let cut_empty = r#"{"content":[],"stop_reason":"max_tokens"}"#;
        assert_eq!(
            parse_response(ProviderKind::Anthropic, 200, "OK", cut_empty)
                .unwrap_err()
                .message,
            "error.cut_off"
        );
        let cut = r#"{"choices":[{"message":{"content":"half"},"finish_reason":"length"}]}"#;
        assert_eq!(
            parse_response(ProviderKind::OpenAi, 200, "OK", cut).unwrap(),
            CompletionOutput::truncated("half")
        );
        let empty =
            r#"{"choices":[{"message":{"content":"<think>only</think>"},"finish_reason":"stop"}]}"#;
        assert_eq!(
            parse_response(ProviderKind::OpenAi, 200, "OK", empty)
                .unwrap_err()
                .message,
            "error.empty_answer"
        );
        assert!(
            !parse_response(ProviderKind::OpenAi, 200, "OK", empty)
                .unwrap_err()
                .is_transient()
        );
    }

    #[test]
    fn models_parsing_handles_all_shapes() {
        let openai = r#"{"data":[{"id":"gpt-b"},{"id":"gpt-a"},{"id":"gpt-a"}]}"#;
        let ids: Vec<_> = parse_models(openai)
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, ["gpt-a", "gpt-b"]);
        let gemini = r#"{"data":[{"id":"models/gemini-2.5-flash"}]}"#;
        assert_eq!(parse_models(gemini).unwrap()[0].id, "gemini-2.5-flash");
        let anthropic = r#"{"data":[{"id":"claude-haiku-4-5","display_name":"Claude Haiku 4.5"}]}"#;
        assert_eq!(parse_models(anthropic).unwrap()[0].name, "Claude Haiku 4.5");
        assert!(parse_models("nope").is_err());
        assert!(parse_models("{}").unwrap().is_empty());
    }

    #[tokio::test]
    async fn complete_talks_to_a_mock_openai_server() {
        let server = serve(vec![Canned::ok(
            r#"{"choices":[{"message":{"content":"Improved."},"finish_reason":"stop"}]}"#,
        )]);
        let c = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", server.base),
            model: "local-model".into(),
            api_key: None,
            max_tokens: 1024,
        };
        let client = build_client().unwrap();
        let out = complete_cancellable(
            &client,
            &c,
            "SYS",
            "USR",
            &[],
            Duration::from_secs(5),
            &CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(out, CompletionOutput::complete("Improved."));
        let seen = server.requests.lock().unwrap().join("\n");
        assert!(seen.starts_with("POST /v1/chat/completions"), "{seen}");
        assert!(seen.contains(r#""max_tokens":1024"#));
        assert!(seen.contains(r#""stream":true"#));
        assert!(!seen.to_lowercase().contains("temperature"));
    }

    #[tokio::test]
    async fn complete_maps_http_errors_and_timeouts() {
        let server = serve(vec![Canned::status(
            429,
            r#"{"error":{"message":"quota"}}"#,
        )]);
        let c = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", server.base),
            model: "m".into(),
            api_key: None,
            max_tokens: 100,
        };
        let client = build_client().unwrap();
        let e = complete_cancellable(
            &client,
            &c,
            "S",
            "U",
            &[],
            Duration::from_secs(5),
            &CancellationToken::new(),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::RateLimited);

        let slow = serve(vec![Canned::slow(Duration::from_secs(3))]);
        let c = ApiConfig {
            base_url: format!("{}/v1", slow.base),
            ..c
        };
        let e = complete_cancellable(
            &client,
            &c,
            "S",
            "U",
            &[],
            Duration::from_millis(200),
            &CancellationToken::new(),
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(
            (e.code, e.message.as_str()),
            (ErrorCode::Timeout, "error.model_timeout")
        );
    }

    #[tokio::test]
    async fn fetch_models_from_a_mock_server() {
        let server = serve(vec![Canned::ok(
            r#"{"data":[{"id":"qwen2.5-coder"},{"id":"llama3"}]}"#,
        )]);
        let c = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", server.base),
            model: String::new(),
            api_key: None,
            max_tokens: 100,
        };
        let models = fetch_models(&build_client().unwrap(), &c, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(
            models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["llama3", "qwen2.5-coder"]
        );
        assert!(server.requests.lock().unwrap()[0].starts_with("GET /v1/models"));
    }

    #[tokio::test]
    async fn fetch_models_sends_anthropic_auth_headers_without_content_type() {
        let server = serve(vec![Canned::ok(
            r#"{"data":[{"id":"claude-sonnet-4-5","display_name":"Claude Sonnet 4.5"}]}"#,
        )]);
        let c = ApiConfig {
            provider: ProviderKind::Anthropic,
            base_url: server.base.clone(),
            model: String::new(),
            api_key: Some("k-123".into()),
            max_tokens: 100,
        };
        let models = fetch_models(&build_client().unwrap(), &c, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "claude-sonnet-4-5");
        let raw_req = server.requests.lock().unwrap()[0].to_ascii_lowercase();
        assert!(
            raw_req.starts_with("get /v1/models?limit=1000 "),
            "{raw_req}"
        );
        assert!(raw_req.contains("x-api-key: k-123\r\n"));
        assert!(raw_req.contains(&format!("anthropic-version: {ANTHROPIC_VERSION}\r\n")));
        assert!(!raw_req.contains("content-type:"));
    }

    fn anthropic_cfg(base: &str) -> ApiConfig {
        ApiConfig {
            provider: ProviderKind::Anthropic,
            base_url: base.to_string(),
            model: String::new(),
            api_key: Some("k-123".into()),
            max_tokens: 100,
        }
    }

    async fn catalog_of(responses: Vec<Canned>) -> (Result<Vec<ModelInfo>, LlmError>, Vec<String>) {
        let server = serve(responses);
        let found = fetch_models(
            &build_client().unwrap(),
            &anthropic_cfg(&server.base),
            Duration::from_secs(5),
        )
        .await;
        let seen = server.requests.lock().unwrap().clone();
        (found, seen)
    }

    fn page(ids: &[&str], has_more: bool, last_id: &str) -> Canned {
        let data: Vec<_> = ids.iter().map(|id| json!({"id": id})).collect();
        Canned::ok(&json!({"data": data, "has_more": has_more, "last_id": last_id}).to_string())
    }

    #[tokio::test]
    async fn anthropic_catalog_follows_every_page_without_repeating_ids() {
        let (found, seen) = catalog_of(vec![
            page(&["m-b", "m-a"], true, "m-a"),
            page(&["m-a", "m-c"], false, "m-c"),
        ])
        .await;
        let ids: Vec<_> = found.unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["m-a", "m-b", "m-c"]);
        assert_eq!(seen.len(), 2);
        assert!(
            seen[0].starts_with("GET /v1/models?limit=1000 "),
            "{}",
            seen[0]
        );
        assert!(
            seen[1].starts_with("GET /v1/models?limit=1000&after_id=m-a "),
            "{}",
            seen[1]
        );
    }

    #[tokio::test]
    async fn anthropic_catalog_rejects_a_repeated_or_missing_cursor() {
        let (found, seen) = catalog_of(vec![page(&["m-a"], true, "m-a")]).await;
        assert_eq!(found.unwrap_err().message, "error.bad_response");
        assert_eq!(seen.len(), 2);
        let (found, seen) = catalog_of(vec![page(&["m-a"], true, "")]).await;
        assert_eq!(found.unwrap_err().message, "error.bad_response");
        assert_eq!(seen.len(), 1);
    }

    #[tokio::test]
    async fn anthropic_catalog_failure_midway_is_not_a_partial_list() {
        let (found, _) = catalog_of(vec![
            page(&["m-a"], true, "m-a"),
            Canned::status(500, r#"{"error":{"message":"down"}}"#),
        ])
        .await;
        assert_eq!(found.unwrap_err().status, Some(500));
        let (found, _) = catalog_of(vec![page(&["m-a"], true, "m-a"), Canned::ok("{}")]).await;
        assert_eq!(found.unwrap_err().message, "error.bad_response");
    }

    #[tokio::test]
    async fn anthropic_catalog_stops_at_the_page_limit() {
        let pages = (0..=MAX_CATALOG_PAGES)
            .map(|i| page(&["m-a"], true, &format!("c-{i}")))
            .collect();
        let (found, seen) = catalog_of(pages).await;
        assert_eq!(found.unwrap_err().message, "error.bad_response");
        assert_eq!(seen.len(), MAX_CATALOG_PAGES);
    }

    #[tokio::test]
    async fn fetch_models_skips_authorization_header_for_empty_openai_key() {
        let server = serve(vec![Canned::ok(r#"{"data":[{"id":"llama3"}]}"#)]);
        let c = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", server.base),
            model: String::new(),
            api_key: Some(String::new()),
            max_tokens: 100,
        };
        let models = fetch_models(&build_client().unwrap(), &c, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(models.len(), 1);
        let raw_req = server.requests.lock().unwrap()[0].to_ascii_lowercase();
        assert!(raw_req.starts_with("get /v1/models "));
        assert!(!raw_req.contains("authorization:"));
        assert!(!raw_req.contains("content-type:"));
    }

    #[tokio::test]
    async fn fetch_models_rejects_cli_provider_and_preserves_missing_key_precedence() {
        let client = build_client().unwrap();
        let cli_with_key = ApiConfig {
            provider: ProviderKind::Cli,
            base_url: "https://example.com".into(),
            model: String::new(),
            api_key: Some("k-123".into()),
            max_tokens: 100,
        };
        let err = fetch_models(&client, &cli_with_key, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(
            (err.code, err.message.as_str()),
            (ErrorCode::InvalidParams, "error.not_api_profile")
        );

        let cli_without_key = ApiConfig {
            api_key: None,
            ..cli_with_key
        };
        let err = fetch_models(&client, &cli_without_key, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(
            (err.code, err.message.as_str()),
            (ErrorCode::InvalidParams, "error.no_key")
        );
    }

    #[tokio::test]
    async fn complete_cancellable_aborts_slow_http_request_promptly() {
        let slow = serve(vec![Canned::slow(Duration::from_secs(10))]);
        let c = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", slow.base),
            model: "m".into(),
            api_key: None,
            max_tokens: 100,
        };
        let client = build_client().unwrap();
        let token = CancellationToken::new();
        let trigger = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            trigger.cancel();
        });
        let started = std::time::Instant::now();
        let err = complete_cancellable(
            &client,
            &c,
            "S",
            "U",
            &[],
            Duration::from_secs(60),
            &token,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Cancelled);
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "took {:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn openai_sse_streams_deltas_filters_think_and_preserves_truncation() {
        let sse = Canned::sse(vec![
            "data: {\"choices\":[{\"delta\":{\"content\":\"<thi\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"nk>segredo</think>\\n\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Olá \"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"mundo\"},\"finish_reason\":\"length\"}]}\n\n",
            "data: [DONE]\n\n",
        ]);
        let server = serve(vec![sse]);
        let c = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", server.base),
            model: "m".into(),
            api_key: None,
            max_tokens: 100,
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let out = complete_cancellable(
            &build_client().unwrap(),
            &c,
            "S",
            "U",
            &[],
            Duration::from_secs(5),
            &CancellationToken::new(),
            Some(&tx),
        )
        .await
        .unwrap();
        assert_eq!(out, CompletionOutput::truncated("Olá mundo"));
        drop(tx);
        let mut events = Vec::new();
        while let Some(ev) = rx.recv().await {
            events.push(ev);
        }
        assert_eq!(
            events,
            vec![
                StreamEvent::Delta("Olá ".into()),
                StreamEvent::Delta("mundo".into()),
                StreamEvent::Truncated,
            ]
        );
    }

    #[tokio::test]
    async fn anthropic_sse_streams_deltas_and_handles_max_tokens() {
        let sse = Canned::sse(vec![
            "event: message_start\ndata: {\"type\":\"message_start\"}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Parte 1 \"}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Parte 2\"}}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        ]);
        let server = serve(vec![sse]);
        let c = ApiConfig {
            provider: ProviderKind::Anthropic,
            base_url: server.base.clone(),
            model: "claude-sonnet".into(),
            api_key: Some("k".into()),
            max_tokens: 100,
        };
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let out = complete_cancellable(
            &build_client().unwrap(),
            &c,
            "S",
            "U",
            &[],
            Duration::from_secs(5),
            &CancellationToken::new(),
            Some(&tx),
        )
        .await
        .unwrap();
        assert_eq!(out, CompletionOutput::truncated("Parte 1 Parte 2"));
        drop(tx);
        let mut events = Vec::new();
        while let Some(ev) = rx.recv().await {
            events.push(ev);
        }
        assert_eq!(
            events,
            vec![
                StreamEvent::Delta("Parte 1 ".into()),
                StreamEvent::Delta("Parte 2".into()),
                StreamEvent::Truncated,
            ]
        );
    }

    #[tokio::test]
    async fn sse_handles_utf8_split_across_tcp_chunks_and_plain_json_fallback() {
        let full =
            "data: {\"choices\":[{\"delta\":{\"content\":\"ação — 🚀\"}}]}\n\ndata: [DONE]\n\n";
        let bytes = full.as_bytes();
        // Divide em pedaços de 3 bytes para cortar no meio de sequências UTF-8 e linhas SSE.
        let pieces: Vec<Vec<u8>> = bytes.chunks(3).map(<[u8]>::to_vec).collect();
        let server = serve(vec![
            Canned::sse_bytes(pieces, Duration::ZERO),
            Canned::plain(
                r#"{"choices":[{"message":{"content":"Sem stream"},"finish_reason":"stop"}]}"#,
            ),
        ]);
        let c = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", server.base),
            model: "m".into(),
            api_key: None,
            max_tokens: 100,
        };
        let client = build_client().unwrap();
        let out = complete_cancellable(
            &client,
            &c,
            "S",
            "U",
            &[],
            Duration::from_secs(5),
            &CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(out, CompletionOutput::complete("ação — 🚀"));

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let fallback = complete_cancellable(
            &client,
            &c,
            "S",
            "U",
            &[],
            Duration::from_secs(5),
            &CancellationToken::new(),
            Some(&tx),
        )
        .await
        .unwrap();
        assert_eq!(fallback, CompletionOutput::complete("Sem stream"));
        drop(tx);
        assert_eq!(
            rx.recv().await,
            Some(StreamEvent::Delta("Sem stream".into()))
        );
    }

    #[test]
    fn api_presets_exclude_clis() {
        assert_ne!(
            crate::presets::preset_or_custom("openai").provider,
            ProviderKind::Cli
        );
        assert_eq!(
            crate::presets::preset_or_custom("codex").provider,
            ProviderKind::Cli
        );
    }

    #[tokio::test]
    async fn streaming_enforces_sse_line_json_and_text_byte_caps() {
        let client = build_client().unwrap();
        let limits = StreamLimits {
            max_line_bytes: 128,
            max_json_bytes: 256,
            max_text_bytes: 64,
        };

        // 1. Oversized SSE line fails cleanly at the line cap.
        let huge_line = format!("data: {}\n\n", "a".repeat(200));
        let line_server = serve(vec![Canned::sse(vec![&huge_line])]);
        let line_cfg = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", line_server.base),
            model: "m".into(),
            api_key: None,
            max_tokens: 100,
        };
        let line_req = build_request(&line_cfg, "S", "U", &[]).unwrap();
        let err = send_streaming_with_limits(
            &client,
            ProviderKind::OpenAi,
            &line_req,
            Duration::from_secs(5),
            &CancellationToken::new(),
            None,
            limits,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Unavailable);
        assert_eq!(err.message, "error.bad_response");
        assert!(err.detail.as_deref().unwrap_or("").contains("SSE line"));

        // 2. Oversized JSON payload fails cleanly at the JSON cap.
        let huge_json = format!(
            r#"{{"choices":[{{"message":{{"content":"{}"}},"finish_reason":"stop"}}]}}"#,
            "b".repeat(300)
        );
        let json_server = serve(vec![Canned::ok(&huge_json)]);
        let json_cfg = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", json_server.base),
            model: "m".into(),
            api_key: None,
            max_tokens: 100,
        };
        let json_req = build_request(&json_cfg, "S", "U", &[]).unwrap();
        let err = send_streaming_with_limits(
            &client,
            ProviderKind::OpenAi,
            &json_req,
            Duration::from_secs(5),
            &CancellationToken::new(),
            None,
            limits,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Unavailable);
        assert_eq!(err.message, "error.bad_response");
        assert!(err.detail.as_deref().unwrap_or("").contains("JSON"));

        // 3. Oversized accumulated streamed text fails cleanly at the text cap.
        let chunk_payload = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{}\"}}}}]}}\n\n",
            "c".repeat(40)
        );
        let text_server = serve(vec![Canned::sse(vec![
            &chunk_payload,
            &chunk_payload,
            "data: [DONE]\n\n",
        ])]);
        let text_cfg = ApiConfig {
            provider: ProviderKind::OpenAi,
            base_url: format!("{}/v1", text_server.base),
            model: "m".into(),
            api_key: None,
            max_tokens: 100,
        };
        let text_req = build_request(&text_cfg, "S", "U", &[]).unwrap();
        let err = send_streaming_with_limits(
            &client,
            ProviderKind::OpenAi,
            &text_req,
            Duration::from_secs(5),
            &CancellationToken::new(),
            None,
            limits,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Unavailable);
        assert_eq!(err.message, "error.bad_response");
        assert!(
            err.detail
                .as_deref()
                .unwrap_or("")
                .contains("streamed response")
        );
    }

    #[tokio::test]
    async fn http11_keep_alive_reuses_connection_after_sse_done_and_message_stop() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn run_keep_alive_check(
            provider: ProviderKind,
            sse_chunks: Vec<&'static str>,
            expected: &str,
        ) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let accepts = Arc::new(AtomicUsize::new(0));
            let accepts_srv = Arc::clone(&accepts);

            let server = tokio::spawn(async move {
                // Serve 2 consecutive HTTP/1.1 requests; if keep-alive works, both arrive on the
                // single accepted TCP connection.
                let mut served = 0usize;
                while served < 2 {
                    let (mut sock, _) = listener.accept().await.unwrap();
                    accepts_srv.fetch_add(1, Ordering::SeqCst);
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 4096];
                    while served < 2 {
                        // Read HTTP request headers + Content-Length body.
                        let header_end = loop {
                            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                break pos + 4;
                            }
                            let n = sock.read(&mut tmp).await.unwrap();
                            if n == 0 {
                                break 0;
                            }
                            buf.extend_from_slice(&tmp[..n]);
                        };
                        if header_end == 0 {
                            break;
                        }
                        let headers = String::from_utf8_lossy(&buf[..header_end]);
                        let content_len: usize = headers
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        let total_len = header_end + content_len;
                        while buf.len() < total_len {
                            let n = sock.read(&mut tmp).await.unwrap();
                            if n == 0 {
                                break;
                            }
                            buf.extend_from_slice(&tmp[..n]);
                        }
                        buf.drain(..total_len.min(buf.len()));

                        // Send HTTP/1.1 chunked SSE response with keep-alive, writing each chunk
                        // separately so `[DONE]` / `message_stop` arrives before the final `0\r\n\r\n`.
                        sock.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: keep-alive\r\n\r\n",
                        )
                        .await
                        .unwrap();
                        for piece in &sse_chunks {
                            let frame = format!("{:x}\r\n{}\r\n", piece.len(), piece);
                            sock.write_all(frame.as_bytes()).await.unwrap();
                            sock.flush().await.unwrap();
                        }
                        // Send a tiny trailing newline chunk + terminating zero chunk after done.
                        sock.write_all(b"1\r\n\n\r\n0\r\n\r\n").await.unwrap();
                        sock.flush().await.unwrap();
                        served += 1;
                    }
                }
            });

            let client = build_client().unwrap();
            let base_url = match provider {
                ProviderKind::OpenAi => format!("http://{addr}/v1"),
                ProviderKind::Anthropic => format!("http://{addr}"),
                ProviderKind::Cli => unreachable!(),
            };
            let cfg = ApiConfig {
                provider,
                base_url,
                model: "m".into(),
                api_key: Some("k".into()),
                max_tokens: 100,
            };

            for _ in 0..2 {
                let out = complete_cancellable(
                    &client,
                    &cfg,
                    "S",
                    "U",
                    &[],
                    Duration::from_secs(5),
                    &CancellationToken::new(),
                    None,
                )
                .await
                .unwrap();
                assert_eq!(out, CompletionOutput::complete(expected));
            }
            drop(client);
            server.await.unwrap();
            assert_eq!(
                accepts.load(Ordering::SeqCst),
                1,
                "expected HTTP/1.1 keep-alive to reuse 1 TCP connection for {provider:?}"
            );
        }

        run_keep_alive_check(
            ProviderKind::OpenAi,
            vec![
                "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n",
                "data: [DONE]\n\n",
            ],
            "Hello",
        )
        .await;

        run_keep_alive_check(
            ProviderKind::Anthropic,
            vec![
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\n",
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
            ],
            "Hi",
        )
        .await;
    }
}
