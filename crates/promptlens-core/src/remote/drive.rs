//! Leitura da API Google Drive v3.

use super::http::{
    Body, ErrorMapper, INVALID_JSON, RemoteHttp, RemoteResult, TokenSource, api_url, retry_after,
    text_of,
};
use super::models::SourceState;
use super::vault::DriveAccount;
use reqwest::Client;
use reqwest::header::HeaderMap;
use serde_json::Value;
use std::fmt;
use std::sync::Arc;

/// Teto de leitura de um arquivo.
pub(super) const MAX_TEXT_BYTES: usize = 256 * 1024;
const METADATA_MAX_BYTES: usize = 64 * 1024;
const GOOGLE_DOC: &str = "application/vnd.google-apps.document";
const GOOGLE_SHEET: &str = "application/vnd.google-apps.spreadsheet";
const GOOGLE_SLIDES: &str = "application/vnd.google-apps.presentation";
const METADATA_FIELDS: &str = "id,name,mimeType,version,headRevisionId,modifiedTime,md5Checksum,size,trashed,capabilities(canDownload)";

/// Metadados de um item remoto, na forma comum às origens.
#[derive(Clone, PartialEq, Eq)]
pub struct RemoteItem {
    pub name: String,
    pub mime_type: String,
    /// Identificador estável da revisão. Vazio quando a origem não informa.
    pub revision: String,
    pub size: Option<u64>,
    pub trashed: bool,
    pub can_download: bool,
    /// No GitHub, o nome atual do repositório.
    pub(super) container: Option<String>,
    /// Conteúdo já localizado, para a leitura não procurar de novo.
    pub(super) content_id: Option<String>,
}

impl fmt::Debug for RemoteItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteItem")
            .field("mime_type", &self.mime_type)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

/// Texto lido da origem.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct RemoteText {
    pub text: String,
    pub truncated: bool,
    /// Planilha exportada só da primeira aba.
    pub first_sheet_only: bool,
}

impl fmt::Debug for RemoteText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteText")
            .field("truncated", &self.truncated)
            .field("bytes", &self.text.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub(super) struct DriveClient {
    http: RemoteHttp,
    base: String,
    max_bytes: usize,
}

impl DriveClient {
    pub fn new(client: Client, token: Arc<dyn TokenSource>, base: &str) -> Self {
        Self {
            http: RemoteHttp {
                client,
                token,
                accept: "*/*",
                map_error: map_error as ErrorMapper,
            },
            base: base.to_string(),
            max_bytes: MAX_TEXT_BYTES,
        }
    }

    #[cfg(test)]
    pub fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// Conta que concedeu o token. `about.get` aceita `drive.file`.
    pub async fn user(&self) -> RemoteResult<DriveAccount> {
        let mut url = api_url(&self.base, ["about"])?;
        url.query_pairs_mut()
            .append_pair("fields", "user(permissionId,displayName,emailAddress)");
        let body = self.http.get(url, METADATA_MAX_BYTES).await?.json()?;
        let user = body.get("user").ok_or(INVALID_JSON)?;
        let id = text_of(user, "permissionId").ok_or(INVALID_JSON)?;
        let email = text_of(user, "emailAddress").ok_or(INVALID_JSON)?;
        let name = text_of(user, "displayName").unwrap_or_else(|| email.clone());
        Ok(DriveAccount { id, name, email })
    }

    pub async fn metadata(&self, file_id: &str) -> RemoteResult<RemoteItem> {
        check_file_id(file_id)?;
        let mut url = api_url(&self.base, ["files", file_id])?;
        url.query_pairs_mut()
            .append_pair("supportsAllDrives", "true")
            .append_pair("fields", METADATA_FIELDS);
        let body = self.http.get(url, METADATA_MAX_BYTES).await?.json()?;
        if !body.is_object() {
            return Err(INVALID_JSON);
        }
        let revision = ["headRevisionId", "md5Checksum", "version", "modifiedTime"]
            .iter()
            .find_map(|key| text_of(&body, key))
            .unwrap_or_default();
        Ok(RemoteItem {
            name: text_of(&body, "name").unwrap_or_default(),
            mime_type: text_of(&body, "mimeType").unwrap_or_default(),
            revision,
            size: body
                .get("size")
                .and_then(|size| size.as_u64().or_else(|| size.as_str()?.parse().ok())),
            trashed: flag(&body, "trashed").unwrap_or(false),
            can_download: body
                .get("capabilities")
                .and_then(|capabilities| flag(capabilities, "canDownload"))
                .unwrap_or(true),
            container: None,
            content_id: None,
        })
    }

    /// Documentos Google são exportados como texto; textos comuns são baixados. O resto não é lido.
    pub async fn text(&self, file_id: &str, mime_type: &str) -> RemoteResult<RemoteText> {
        check_file_id(file_id)?;
        let mime = normalized(mime_type);
        let export = match mime.as_str() {
            GOOGLE_DOC | GOOGLE_SLIDES => Some("text/plain"),
            GOOGLE_SHEET => Some("text/csv"),
            _ if is_plain_text(&mime) => None,
            _ => return Err(SourceState::Unsupported),
        };
        let mut url = match export {
            Some(_) => api_url(&self.base, ["files", file_id, "export"])?,
            None => api_url(&self.base, ["files", file_id])?,
        };
        let format = export.map_or(("alt", "media"), |format| ("mimeType", format));
        url.query_pairs_mut()
            .append_pair(format.0, format.1)
            .append_pair("supportsAllDrives", "true");
        let body: Body = self.http.get(url, self.max_bytes).await?;
        Ok(RemoteText {
            text: body.text(),
            truncated: body.truncated,
            first_sheet_only: mime == GOOGLE_SHEET,
        })
    }
}

fn check_file_id(file_id: &str) -> RemoteResult<()> {
    if is_valid_file_id(file_id) {
        Ok(())
    } else {
        Err(SourceState::failed("invalid_file_id"))
    }
}

/// Formato seguro de um id do Drive.
pub(super) fn is_valid_file_id(file_id: &str) -> bool {
    (1..=256).contains(&file_id.len())
        && file_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn normalized(mime_type: &str) -> String {
    mime_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// Tipos que o app consegue ler como texto.
pub(super) fn is_readable(mime_type: &str) -> bool {
    let mime = normalized(mime_type);
    matches!(mime.as_str(), GOOGLE_DOC | GOOGLE_SHEET | GOOGLE_SLIDES) || is_plain_text(&mime)
}

fn is_plain_text(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.ends_with("+json")
        || mime.ends_with("+xml")
        || matches!(
            mime,
            "application/json"
                | "application/xml"
                | "application/javascript"
                | "application/ecmascript"
                | "application/typescript"
                | "application/yaml"
                | "application/x-yaml"
                | "application/toml"
                | "application/sql"
                | "application/x-sh"
        )
}

fn flag(value: &Value, key: &str) -> Option<bool> {
    value.get(key)?.as_bool()
}

fn map_error(code: u16, headers: &HeaderMap, body: &[u8]) -> SourceState {
    let limited = SourceState::RateLimited {
        retry_after_secs: retry_after(headers),
    };
    match code {
        403 => {
            let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
            let reasons: Vec<&str> = body
                .pointer("/error/errors")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|error| error.get("reason")?.as_str())
                .collect();
            let is = |names: &[&str]| reasons.iter().any(|reason| names.contains(reason));
            if is(&[
                "rateLimitExceeded",
                "userRateLimitExceeded",
                "quotaExceeded",
                "sharingRateLimitExceeded",
            ]) {
                limited
            } else if is(&["exportSizeLimitExceeded"]) {
                SourceState::TooLarge
            } else {
                SourceState::NoAccess
            }
        }
        404 => SourceState::Removed,
        413 => SourceState::TooLarge,
        429 => limited,
        _ => SourceState::Failed {
            code: Some(code),
            reason: None,
        },
    }
}
