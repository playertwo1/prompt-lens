//! OAuth do Google para aplicativo instalado: navegador do sistema, PKCE S256, `state` e retorno loopback.
//!
//! Parâmetros conferidos em <https://developers.google.com/identity/protocols/oauth2/native-app> e, para a
//! escolha de arquivos, em <https://developers.google.com/workspace/drive/picker/guides/overview-desktop>.

use super::http::{is_offline, read_bounded, text_of};
use super::sha256;
use super::vault::SecretText;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::{Client, Url};
use serde_json::Value;
use std::fmt;

/// Único escopo pedido: só os arquivos que a pessoa escolher.
pub(super) const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const TOKEN_BODY_MAX_BYTES: usize = 64 * 1024;

/// O sistema não entregou bytes aleatórios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RandomError;

impl fmt::Display for RandomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("remote.random_unavailable")
    }
}

impl std::error::Error for RandomError {}

/// Gerador criptográfico do sistema (no Windows, `BCryptGenRandom`).
pub trait RandomSource: Send + Sync {
    fn fill(&self, out: &mut [u8]) -> Result<(), RandomError>;
}

/// 32 bytes aleatórios em base64url: 43 caracteres, o mínimo do RFC 7636.
pub(super) fn random_token(random: &dyn RandomSource) -> Result<String, RandomError> {
    let mut bytes = [0; 32];
    random.fill(&mut bytes)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// Desafio S256 do RFC 7636.
pub(super) fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(sha256::digest(verifier.as_bytes()))
}

/// Segredos de um pedido de autorização. Vivem só enquanto ele está aberto.
pub(super) struct Pkce {
    pub state: String,
    pub verifier: SecretText,
}

impl Pkce {
    pub fn new(random: &dyn RandomSource) -> Result<Self, RandomError> {
        Ok(Self {
            state: random_token(random)?,
            verifier: SecretText::new(&random_token(random)?),
        })
    }
}

/// Tokens entregues pelo Google.
#[derive(Debug, Clone)]
pub(super) struct Grant {
    pub access: SecretText,
    pub refresh: Option<SecretText>,
    pub expires_in_secs: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OAuthError {
    /// O Google recusou a credencial: só a pessoa pode autorizar de novo.
    Rejected,
    /// O client id não vale para este aplicativo.
    NotConfigured,
    Offline,
    Unavailable,
}

/// Endereços oficiais. Só os testes trocam.
#[derive(Debug, Clone)]
pub(super) struct GoogleEndpoints {
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub drive: String,
}

impl Default for GoogleEndpoints {
    fn default() -> Self {
        Self {
            authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            drive: "https://www.googleapis.com/drive/v3".into(),
        }
    }
}

#[derive(Clone)]
pub(super) struct GoogleOAuth {
    pub client: Client,
    pub client_id: String,
    /// O Google trata o segredo de aplicativo instalado como opcional e não confidencial.
    pub client_secret: Option<SecretText>,
    pub endpoints: GoogleEndpoints,
}

impl GoogleOAuth {
    /// Página de consentimento com o seletor oficial. `file_ids` restringe aos já vinculados na reconexão.
    pub fn authorize_url(
        &self,
        redirect_uri: &str,
        pkce: &Pkce,
        email: Option<&str>,
        file_ids: &[String],
    ) -> Result<String, OAuthError> {
        let mut url = Url::parse(&self.endpoints.authorize).map_err(|_| OAuthError::Unavailable)?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("client_id", &self.client_id)
                .append_pair("scope", SCOPE)
                .append_pair("redirect_uri", redirect_uri)
                .append_pair("response_type", "code")
                .append_pair("access_type", "offline")
                .append_pair("prompt", "consent")
                .append_pair("trigger_onepick", "true")
                .append_pair("allow_multiple", "true")
                .append_pair("state", &pkce.state)
                .append_pair("code_challenge", &code_challenge(pkce.verifier.expose()))
                .append_pair("code_challenge_method", "S256");
            if let Some(email) = email {
                query.append_pair("login_hint", email);
            }
            if !file_ids.is_empty() {
                query.append_pair("file_ids", &file_ids.join(","));
            }
        }
        Ok(url.into())
    }

    /// Troca o código por tokens e confere o escopo concedido.
    pub async fn exchange(
        &self,
        code: &SecretText,
        verifier: &SecretText,
        redirect_uri: &str,
    ) -> Result<Grant, OAuthError> {
        self.grant(&[
            ("grant_type", "authorization_code"),
            ("code", code.expose()),
            ("code_verifier", verifier.expose()),
            ("redirect_uri", redirect_uri),
        ])
        .await
    }

    /// Token de acesso novo, sem tela.
    pub async fn refresh(&self, refresh: &SecretText) -> Result<Grant, OAuthError> {
        self.grant(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.expose()),
        ])
        .await
    }

    async fn grant(&self, fields: &[(&str, &str)]) -> Result<Grant, OAuthError> {
        let mut form = vec![("client_id", self.client_id.as_str())];
        if let Some(secret) = &self.client_secret {
            form.push(("client_secret", secret.expose()));
        }
        form.extend_from_slice(fields);
        let (code, body) = post(&self.client, &self.endpoints.token, &form).await?;
        if !(200..300).contains(&code) {
            return Err(match text_of(&body, "error").as_deref() {
                Some("invalid_grant") => OAuthError::Rejected,
                Some("invalid_client" | "unauthorized_client" | "deleted_client") => {
                    OAuthError::NotConfigured
                }
                _ => OAuthError::Unavailable,
            });
        }
        // Sem o campo, o escopo é o pedido (RFC 6749, 5.1).
        let allowed = text_of(&body, "scope")
            .is_none_or(|scopes| scopes.split_whitespace().any(|scope| scope == SCOPE));
        if !allowed {
            return Err(OAuthError::Rejected);
        }
        let access = text_of(&body, "access_token")
            .map(|token| SecretText::new(&token))
            .filter(SecretText::is_sendable)
            .ok_or(OAuthError::Unavailable)?;
        Ok(Grant {
            access,
            refresh: text_of(&body, "refresh_token").map(|token| SecretText::new(&token)),
            expires_in_secs: body
                .get("expires_in")
                .and_then(Value::as_i64)
                .unwrap_or(3600)
                .clamp(0, 86_400),
        })
    }
}

/// Revoga no Google. Verdadeiro quando ele confirmou ou já não reconhecia o token.
pub(super) async fn revoke(client: &Client, endpoint: &str, token: &SecretText) -> bool {
    // No corpo, e não no endereço, para o token não ficar em registro de proxy.
    match post(client, endpoint, &[("token", token.expose())]).await {
        Ok((200..=299, _)) => true,
        Ok((400, body)) => text_of(&body, "error").as_deref() == Some("invalid_token"),
        _ => false,
    }
}

async fn post(
    client: &Client,
    url: &str,
    form: &[(&str, &str)],
) -> Result<(u16, Value), OAuthError> {
    let mut response = client.post(url).form(form).send().await.map_err(|error| {
        if is_offline(&error) {
            OAuthError::Offline
        } else {
            OAuthError::Unavailable
        }
    })?;
    let code = response.status().as_u16();
    let (bytes, _) = read_bounded(&mut response, TOKEN_BODY_MAX_BYTES)
        .await
        .map_err(|_| OAuthError::Unavailable)?;
    Ok((code, serde_json::from_slice(&bytes).unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apêndice B do RFC 7636.
    #[test]
    fn pkce_matches_the_rfc_vector() {
        assert_eq!(
            code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    struct Broken;
    impl RandomSource for Broken {
        fn fill(&self, _: &mut [u8]) -> Result<(), RandomError> {
            Err(RandomError)
        }
    }

    #[test]
    fn without_randomness_there_is_no_request() {
        assert!(Pkce::new(&Broken).is_err());
    }
}
