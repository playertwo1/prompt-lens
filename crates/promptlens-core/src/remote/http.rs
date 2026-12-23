//! Leitura HTTP autenticada, comum às origens.

use super::models::SourceState;
use super::vault::SecretText;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, LOCATION, RETRY_AFTER};
use reqwest::{Client, Response, Url};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// Resultado tipado de uma operação na origem.
pub(super) type RemoteResult<T> = Result<T, SourceState>;
/// Futuro encaixotado, para usar em `dyn`.
pub(super) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

const MAX_SAME_ORIGIN_REDIRECTS: usize = 3;
const ERROR_BODY_MAX_BYTES: usize = 16 * 1024;

/// Por que não houve token agora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenError {
    Offline,
    Unavailable,
}

/// De onde sai o token de uma conta.
pub(super) trait TokenSource: Send + Sync {
    /// `rejected` é o token que a origem acabou de recusar. Nulo = só a pessoa pode reautorizar.
    fn token<'a>(
        &'a self,
        rejected: Option<&'a SecretText>,
    ) -> BoxFuture<'a, Result<Option<SecretText>, TokenError>>;
}

/// Resposta lida até o limite pedido.
pub(super) struct Body {
    pub headers: HeaderMap,
    pub bytes: Vec<u8>,
    pub truncated: bool,
}

impl Body {
    /// JSON inteiro. Um corpo cortado é [`SourceState::TooLarge`], nunca lido pela metade.
    pub fn json(&self) -> RemoteResult<Value> {
        if self.truncated {
            return Err(SourceState::TooLarge);
        }
        serde_json::from_slice(&self.bytes).map_err(|_| INVALID_JSON)
    }

    /// Texto UTF-8, sem um caractere partido no corte.
    pub fn text(&self) -> String {
        let end = if self.truncated {
            whole_chars(&self.bytes)
        } else {
            self.bytes.len()
        };
        String::from_utf8_lossy(&self.bytes[..end]).into_owned()
    }
}

pub(super) const INVALID_JSON: SourceState = SourceState::failed("invalid_json");

/// Fim do último caractere completo.
fn whole_chars(bytes: &[u8]) -> usize {
    for back in 1..=bytes.len().min(4) {
        let start = bytes.len() - back;
        let expected = match bytes[start] {
            0x80..=0xBF => continue,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => 1,
        };
        return if expected > back { start } else { bytes.len() };
    }
    bytes.len()
}

/// Cliente das origens: sem seguir redirecionamento sozinho e com prazos.
pub(super) fn build_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        // O GitHub recusa pedidos sem agente.
        .user_agent("PromptLens")
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .build()
}

/// Só a rede ausente (sem nome, sem rota, recusada) conta. Prazo, TLS e queda no meio não provam falta de rede.
pub(super) fn is_offline(error: &reqwest::Error) -> bool {
    use std::io::ErrorKind;
    if error.is_timeout() || !error.is_connect() {
        return false;
    }
    let mut cause = std::error::Error::source(error);
    while let Some(current) = cause {
        if current.to_string() == "dns error" {
            return true;
        }
        if let Some(io) = current.downcast_ref::<std::io::Error>()
            && matches!(
                io.kind(),
                ErrorKind::ConnectionRefused
                    | ErrorKind::HostUnreachable
                    | ErrorKind::NetworkUnreachable
                    | ErrorKind::NetworkDown
            )
        {
            return true;
        }
        cause = current.source();
    }
    false
}

fn network_state(error: &reqwest::Error) -> SourceState {
    if is_offline(error) {
        SourceState::OFFLINE
    } else {
        SourceState::failed(SourceState::NETWORK)
    }
}

/// Lê no máximo `limit` bytes e diz se havia mais.
pub(super) async fn read_bounded(
    response: &mut Response,
    limit: usize,
) -> Result<(Vec<u8>, bool), reqwest::Error> {
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let room = limit - out.len();
        if chunk.len() > room {
            out.extend_from_slice(&chunk[..room]);
            return Ok((out, true));
        }
        out.extend_from_slice(&chunk);
    }
    Ok((out, false))
}

/// Traduz uma recusa da origem: código, cabeçalhos e começo do corpo.
pub(super) type ErrorMapper = fn(u16, &HeaderMap, &[u8]) -> SourceState;

/// Só faz GET. Um 401 pede token novo uma única vez, e o token nunca segue para outra origem.
#[derive(Clone)]
pub(super) struct RemoteHttp {
    pub client: Client,
    pub token: Arc<dyn TokenSource>,
    pub accept: &'static str,
    pub map_error: ErrorMapper,
}

impl RemoteHttp {
    /// GET autenticado com o `Accept` padrão da origem.
    pub async fn get(&self, url: Url, limit: usize) -> RemoteResult<Body> {
        self.get_as(url, self.accept, limit).await
    }

    /// GET autenticado com outro `Accept`.
    pub async fn get_as(&self, url: Url, accept: &'static str, limit: usize) -> RemoteResult<Body> {
        let mut rejected: Option<SecretText> = None;
        for _ in 0..2 {
            let token = match self.token.token(rejected.as_ref()).await {
                Ok(Some(token)) if token.is_sendable() => token,
                Ok(_) => break,
                // Depois de um 401 a origem respondeu, então não é falta de rede.
                Err(TokenError::Offline) if rejected.is_none() => return Err(SourceState::OFFLINE),
                Err(_) => return Err(SourceState::failed("token_unavailable")),
            };
            match self.execute(url.clone(), &token, accept, limit).await {
                Ok(Some(body)) => return Ok(body),
                Ok(None) => rejected = Some(token),
                Err(SourceState::Offline { .. }) if rejected.is_some() => {
                    return Err(SourceState::failed(SourceState::NETWORK));
                }
                Err(state) => return Err(state),
            }
        }
        Err(SourceState::ReauthRequired)
    }

    /// Nulo = 401.
    async fn execute(
        &self,
        mut url: Url,
        token: &SecretText,
        accept: &'static str,
        limit: usize,
    ) -> RemoteResult<Option<Body>> {
        let mut bearer = HeaderValue::from_str(&format!("Bearer {}", token.expose()))
            .map_err(|_| SourceState::failed("token_unavailable"))?;
        bearer.set_sensitive(true);
        for _ in 0..=MAX_SAME_ORIGIN_REDIRECTS {
            let mut response = self
                .client
                .get(url.clone())
                .header(ACCEPT, accept)
                .header(AUTHORIZATION, bearer.clone())
                .send()
                .await
                .map_err(|error| network_state(&error))?;
            let code = response.status().as_u16();
            if matches!(code, 301 | 302 | 303 | 307 | 308) {
                let target = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|location| location.to_str().ok())
                    .and_then(|location| url.join(location).ok());
                match target {
                    Some(target) if target.origin() == url.origin() => url = target,
                    Some(_) => return Err(http_failed(code, "cross_host_redirect_blocked")),
                    None => return Err(http_failed(code, "invalid_redirect")),
                }
                continue;
            }
            if code == 401 {
                return Ok(None);
            }
            if !response.status().is_success() {
                // Sem corpo legível, o código ainda diz o bastante.
                let body = read_bounded(&mut response, ERROR_BODY_MAX_BYTES)
                    .await
                    .map(|(bytes, _)| bytes)
                    .unwrap_or_default();
                return Err((self.map_error)(code, response.headers(), &body));
            }
            let (bytes, truncated) = read_bounded(&mut response, limit)
                .await
                .map_err(|_| SourceState::failed(SourceState::NETWORK))?;
            return Ok(Some(Body {
                headers: response.headers().clone(),
                bytes,
                truncated,
            }));
        }
        Err(SourceState::failed("too_many_redirects"))
    }
}

fn http_failed(code: u16, reason: &'static str) -> SourceState {
    SourceState::Failed {
        code: Some(code),
        reason: Some(reason),
    }
}

/// `Retry-After` em segundos.
pub(super) fn retry_after(headers: &HeaderMap) -> Option<u64> {
    header_number(headers, RETRY_AFTER.as_str())
}

/// Cabeçalho numérico.
pub(super) fn header_number(headers: &HeaderMap, name: &str) -> Option<u64> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}

/// Endereço da API com `segments` codificados, sem deixar `.` ou `..` mudar o caminho.
pub(super) fn api_url<'a>(
    base: &str,
    segments: impl IntoIterator<Item = &'a str>,
) -> RemoteResult<Url> {
    const INVALID: SourceState = SourceState::failed("invalid_url");
    let mut url = Url::parse(base).map_err(|_| INVALID)?;
    {
        let mut path = url.path_segments_mut().map_err(|()| INVALID)?;
        path.pop_if_empty();
        for segment in segments {
            if matches!(segment, "" | "." | "..") {
                return Err(INVALID);
            }
            path.push(segment);
        }
    }
    Ok(url)
}

/// Texto não vazio de um campo JSON.
pub(super) fn text_of(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)?
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(str::to_string)
}
