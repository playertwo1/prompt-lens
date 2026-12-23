//! Fluxo de dispositivo do GitHub: a pessoa digita um código no navegador e o app espera a confirmação.

use super::http::{BoxFuture, api_url, read_bounded, retry_after, text_of};
use super::sources::GitHubFailure;
use super::vault::SecretText;
use reqwest::Client;
use reqwest::header::ACCEPT;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SLOW_DOWN_INCREMENT_SECS: u64 = 5;
const MAX_OFFLINE_INTERVAL_SECS: u64 = 60;
const MAX_INTERVAL_SECS: u64 = 300;
const BODY_MAX_BYTES: usize = 64 * 1024;
/// O OAuth clássico só lê repositórios privados com `repo`. Uma GitHub App ignora o campo.
const SCOPE: &str = "repo";

/// O que a pessoa precisa para autorizar no navegador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevicePrompt {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in_secs: u64,
}

/// Relógio e espera. Só os testes trocam.
#[derive(Clone)]
pub(super) struct Pace {
    pub elapsed: Arc<dyn Fn() -> Duration + Send + Sync>,
    pub sleep: Arc<dyn Fn(Duration) -> BoxFuture<'static, ()> + Send + Sync>,
}

impl Default for Pace {
    fn default() -> Self {
        let start = Instant::now();
        Self {
            elapsed: Arc::new(move || start.elapsed()),
            sleep: Arc::new(|wait| Box::pin(tokio::time::sleep(wait))),
        }
    }
}

pub(super) struct DeviceLogin {
    pub client: Client,
    pub base: String,
    pub client_id: String,
    pub pace: Pace,
}

impl DeviceLogin {
    /// Pede o código, mostra por `on_prompt` e espera até autorizar, recusar ou expirar. Soltar o futuro cancela.
    pub async fn run(
        &self,
        on_prompt: impl FnOnce(DevicePrompt),
    ) -> Result<SecretText, GitHubFailure> {
        let start = self
            .post(
                &["login", "device", "code"],
                json!({"client_id": self.client_id, "scope": SCOPE}),
            )
            .await?;
        let field = |key| text_of(&start, key).ok_or(GitHubFailure::NotConfigured);
        let device_code = SecretText::new(&field("device_code")?);
        let prompt = DevicePrompt {
            user_code: field("user_code")?,
            verification_uri: field("verification_uri")?,
            expires_in_secs: number(&start, "expires_in").unwrap_or(900).clamp(1, 3600),
        };
        if !prompt.verification_uri.starts_with("https://") {
            return Err(GitHubFailure::Unexpected);
        }
        let mut interval = number(&start, "interval")
            .unwrap_or(5)
            .clamp(1, MAX_INTERVAL_SECS);
        let deadline = (self.pace.elapsed)() + Duration::from_secs(prompt.expires_in_secs);
        on_prompt(prompt);
        loop {
            (self.pace.sleep)(Duration::from_secs(interval)).await;
            if (self.pace.elapsed)() >= deadline {
                return Err(GitHubFailure::Expired);
            }
            let answer = self
                .post(
                    &["login", "oauth", "access_token"],
                    json!({
                        "client_id": self.client_id,
                        "device_code": device_code.expose(),
                        "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
                    }),
                )
                .await;
            let answer = match answer {
                Ok(answer) => answer,
                Err(GitHubFailure::Offline) => {
                    // Sem rede enquanto a pessoa está no navegador: espera mais, até o código expirar.
                    interval = (interval * 2).min(interval.max(MAX_OFFLINE_INTERVAL_SECS));
                    continue;
                }
                Err(failure) => return Err(failure),
            };
            if let Some(token) = text_of(&answer, "access_token") {
                return Ok(SecretText::new(&token));
            }
            match text_of(&answer, "error").as_deref() {
                Some("authorization_pending") => {}
                Some("slow_down") => {
                    interval = (interval + SLOW_DOWN_INCREMENT_SECS)
                        .max(number(&answer, "interval").unwrap_or(0))
                        .min(MAX_INTERVAL_SECS);
                }
                Some("expired_token") => return Err(GitHubFailure::Expired),
                Some("access_denied") => return Err(GitHubFailure::Denied),
                Some("incorrect_client_credentials" | "device_flow_disabled") => {
                    return Err(GitHubFailure::NotConfigured);
                }
                _ => return Err(GitHubFailure::Rejected),
            }
        }
    }

    async fn post(&self, path: &[&str], body: Value) -> Result<Value, GitHubFailure> {
        let url =
            api_url(&self.base, path.iter().copied()).map_err(|_| GitHubFailure::Unexpected)?;
        let mut response = self
            .client
            .post(url)
            .header(ACCEPT, "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|_| GitHubFailure::Offline)?;
        let code = response.status().as_u16();
        let limited = code == 429 || (code == 403 && retry_after(response.headers()).is_some());
        let (bytes, _) = read_bounded(&mut response, BODY_MAX_BYTES)
            .await
            .map_err(|_| GitHubFailure::Offline)?;
        match code {
            _ if limited => Err(GitHubFailure::RateLimited),
            200..=299 => serde_json::from_slice(&bytes).map_err(|_| GitHubFailure::Unexpected),
            // Client id desconhecido ou fluxo de dispositivo desligado no registro.
            400 | 401 | 404 => Err(GitHubFailure::NotConfigured),
            _ => Err(GitHubFailure::Unexpected),
        }
    }
}

fn number(value: &Value, key: &str) -> Option<u64> {
    value.get(key)?.as_u64()
}
