//! Busca assíncrona de menções `@url` com proteção SSRF, extração de Markdown e cache TTL.
//!
//! O motor de contexto (`ContextEngine::gather`) permanece síncrono e nunca executa I/O de rede:
//! as buscas HTTP rodam em segundo plano via [`fetch_url_markdown`] e alimentam o cache em memória
//! [`UrlMentionCache`], lido instantaneamente durante o empacotamento de `<project_context>`.

use super::CancellationToken;
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION};
use reqwest::{Client, Response, Url};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

/// Prazo máximo de conexão e envio de requisição HTTP.
pub const URL_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Prazo máximo de leitura do corpo da resposta HTTP.
pub const URL_READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Número máximo de redirecionamentos HTTP seguidos (espelha `remote/http.rs`).
pub const MAX_URL_REDIRECTS: usize = 3;
/// Limite máximo de bytes lidos da resposta HTTP (512 KB).
pub const MAX_URL_RESPONSE_BYTES: usize = 512 * 1024;
/// Limite máximo de caracteres do Markdown final por menção URL antes do orçamento de tokens.
pub const MAX_URL_MARKDOWN_CHARS: usize = 12_000;
/// Limite bruto de caracteres armazenados em cache (permite redigir segredos antes de truncar).
const MAX_CACHED_MARKDOWN_CHARS: usize = 32_000;
/// Tempo de vida (TTL) de uma entrada no cache em memória de URLs (5 minutos).
pub const URL_CACHE_TTL: Duration = Duration::from_secs(300);
/// Número máximo de URLs mantidas simultaneamente no cache em memória.
pub const MAX_URL_CACHE_ENTRIES: usize = 32;

const URL_ACCEPT_HEADER: &str =
    "text/markdown, text/html;q=0.9, application/xhtml+xml;q=0.8, text/plain;q=0.7, */*;q=0.1";

/// Erro tipado ao validar ou buscar uma menção `@url`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlFetchError {
    /// URL malformada ou sem host válido.
    InvalidUrl,
    /// Esquema não suportado (apenas `http` e `https` são permitidos).
    UnsupportedScheme(String),
    /// Host ou IP bloqueado por proteção SSRF (loopback, rede privada, link-local).
    BlockedAddress,
    /// Número máximo de redirecionamentos excedido.
    TooManyRedirects,
    /// Redirecionamento com cabeçalho `Location` ausente ou inválido.
    InvalidRedirect,
    /// Tipo de conteúdo binário ou não textual.
    UnsupportedContentType(String),
    /// Resposta HTTP com status de erro (4xx/5xx).
    HttpStatus(u16),
    /// Prazo de conexão ou leitura expirado.
    Timeout,
    /// Operação cancelada pelo chamador.
    Cancelled,
    /// Falha de rede ou transporte.
    Network(String),
}

impl std::fmt::Display for UrlFetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl => write!(f, "invalid URL"),
            Self::UnsupportedScheme(s) => write!(f, "unsupported scheme: {s}"),
            Self::BlockedAddress => write!(f, "blocked private or local network address"),
            Self::TooManyRedirects => write!(f, "too many redirects"),
            Self::InvalidRedirect => write!(f, "invalid redirect location"),
            Self::UnsupportedContentType(ct) => write!(f, "unsupported content type: {ct}"),
            Self::HttpStatus(code) => write!(f, "HTTP {code}"),
            Self::Timeout => write!(f, "request timed out"),
            Self::Cancelled => write!(f, "cancelled"),
            Self::Network(msg) => write!(f, "network error: {msg}"),
        }
    }
}

impl std::error::Error for UrlFetchError {}

/// Conteúdo extraído de uma página web pronta para cache e empacotamento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedUrlContent {
    pub url: String,
    pub final_url: String,
    pub title: Option<String>,
    pub markdown: String,
    pub content_type: String,
    pub truncated: bool,
}

/// Entrada em cache em memória para uma menção `@url`.
#[derive(Debug, Clone)]
pub struct CachedUrlContent {
    pub url: String,
    pub title: Option<String>,
    pub markdown: String,
    pub fetched_at: Instant,
}

/// Cache em memória com TTL e limite de entradas para menções `@url`.
#[derive(Debug)]
pub struct UrlMentionCache {
    entries: HashMap<String, CachedUrlContent>,
    ttl: Duration,
    max_entries: usize,
}

impl Default for UrlMentionCache {
    fn default() -> Self {
        Self::new(URL_CACHE_TTL, MAX_URL_CACHE_ENTRIES)
    }
}

impl UrlMentionCache {
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            ttl,
            max_entries: max_entries.max(1),
        }
    }

    /// Retorna uma entrada fresca do cache, ou `None` se ausente ou expirada.
    pub fn get(&mut self, url: &str) -> Option<CachedUrlContent> {
        let now = Instant::now();
        self.entries
            .retain(|_, entry| now.saturating_duration_since(entry.fetched_at) < self.ttl);
        self.entries.get(url).cloned()
    }

    /// Insere ou atualiza uma entrada no cache, descartando expiradas e a mais antiga se cheio.
    pub fn insert(&mut self, url: String, mut entry: CachedUrlContent) {
        let now = Instant::now();
        self.entries
            .retain(|_, item| now.saturating_duration_since(item.fetched_at) < self.ttl);
        if self.entries.len() >= self.max_entries
            && !self.entries.contains_key(&url)
            && let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, item)| item.fetched_at)
                .map(|(k, _)| k.clone())
        {
            self.entries.remove(&oldest_key);
        }
        if entry.markdown.chars().count() > MAX_CACHED_MARKDOWN_CHARS {
            entry.markdown = entry
                .markdown
                .chars()
                .take(MAX_CACHED_MARKDOWN_CHARS)
                .collect();
        }
        self.entries.insert(url, entry);
    }

    /// Remove uma entrada específica do cache (ex.: ao solicitar retry manual).
    pub fn invalidate(&mut self, url: &str) -> bool {
        self.entries.remove(url).is_some()
    }

    /// Remove entradas cuja idade atingiu ou excedeu `max_age`.
    pub fn prune_older_than(&mut self, max_age: Duration) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|_, item| item.fetched_at.elapsed() < max_age);
        before - self.entries.len()
    }
}

/// Política de rede para busca de URLs (testes locais podem habilitar `allow_private_ips`).
#[derive(Debug, Clone, Copy)]
pub struct UrlFetchPolicy {
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub max_redirects: usize,
    pub max_bytes: usize,
    pub allow_private_ips: bool,
}

impl Default for UrlFetchPolicy {
    fn default() -> Self {
        Self {
            connect_timeout: URL_CONNECT_TIMEOUT,
            read_timeout: URL_READ_TIMEOUT,
            max_redirects: MAX_URL_REDIRECTS,
            max_bytes: MAX_URL_RESPONSE_BYTES,
            allow_private_ips: false,
        }
    }
}

/// Constrói um cliente `reqwest` seguro para menções URL (espelha `remote/http.rs`).
pub fn build_url_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("PromptLens")
        .connect_timeout(URL_CONNECT_TIMEOUT)
        .read_timeout(URL_READ_TIMEOUT)
        .build()
}

/// Valida uma URL bruta garantindo esquema `http`/`https` e host não vazio.
pub fn validate_url(raw: &str) -> Result<Url, UrlFetchError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return Err(UrlFetchError::InvalidUrl);
    }
    let url = Url::parse(trimmed).map_err(|_| {
        if let Some((scheme, _)) = trimmed.split_once(':')
            && !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
            && !scheme.eq_ignore_ascii_case("http")
            && !scheme.eq_ignore_ascii_case("https")
        {
            return UrlFetchError::UnsupportedScheme(scheme.to_ascii_lowercase());
        }
        UrlFetchError::InvalidUrl
    })?;
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(UrlFetchError::UnsupportedScheme(scheme.to_owned()));
    }
    let Some(host) = url.host_str() else {
        return Err(UrlFetchError::InvalidUrl);
    };
    if host.is_empty() {
        return Err(UrlFetchError::InvalidUrl);
    }
    Ok(url)
}

/// Valida e devolve a representação normalizada de uma menção `@url`.
pub fn normalize_url_mention(raw: &str) -> Result<String, UrlFetchError> {
    let url = validate_url(raw)?;
    Ok(url.into())
}

/// Formata uma URL para exibição compacta no chip do composer (`host/caminho…`).
pub fn format_url_chip_label(raw: &str) -> String {
    const MAX_LABEL_CHARS: usize = 38;
    let Ok(url) = Url::parse(raw.trim()) else {
        return truncate_chars(raw.trim(), MAX_LABEL_CHARS);
    };
    let host = url.host_str().unwrap_or("");
    let port_suffix = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    let path = url.path();
    let mut combined = String::new();
    combined.push_str(host);
    combined.push_str(&port_suffix);
    if !path.is_empty() && path != "/" {
        let trimmed_path = path.trim_end_matches('/');
        if !trimmed_path.is_empty() {
            combined.push_str(trimmed_path);
        }
    }
    if combined.is_empty() {
        return truncate_chars(raw.trim(), MAX_LABEL_CHARS);
    }
    truncate_chars(&combined, MAX_LABEL_CHARS)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars || max_chars <= 1 {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// `true` quando o IP é loopback, privado, link-local, não especificado, multicast ou CGNAT.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let is_cgnat = o[0] == 100 && (o[1] & 0b1100_0000) == 64;
    let is_this_network = o[0] == 0;
    let is_reserved_high = o[0] >= 240;
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || is_cgnat
        || is_this_network
        || is_reserved_high
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(v4);
    }
    let segs = ip.segments();
    // IPv4-compatible IPv6 (`::a.b.c.d`, exceto `::` e `::1` já cobertos abaixo).
    if segs[0..6] == [0; 6] && (segs[6] != 0 || segs[7] > 1) {
        let v4 = Ipv4Addr::new(
            (segs[6] >> 8) as u8,
            (segs[6] & 0xff) as u8,
            (segs[7] >> 8) as u8,
            (segs[7] & 0xff) as u8,
        );
        return is_blocked_ipv4(v4);
    }
    let is_unique_local = (segs[0] & 0xfe00) == 0xfc00;
    let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
    ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || is_unique_local || is_link_local
}

/// Verificação rápida de host bloqueado (sem DNS), adequada para validação imediata na UI.
pub fn is_blocked_host(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return true;
    };
    let unbracketed = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return is_blocked_ip(ip);
    }
    is_blocked_domain(host)
}

fn is_blocked_domain(domain: &str) -> bool {
    let lower = domain.trim_end_matches('.').to_ascii_lowercase();
    lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
}

/// Valida o endereço de destino (host literal + resolução DNS) contra SSRF.
async fn validate_target_address(url: &Url, allow_private_ips: bool) -> Result<(), UrlFetchError> {
    if allow_private_ips {
        return Ok(());
    }
    if is_blocked_host(url) {
        return Err(UrlFetchError::BlockedAddress);
    }
    let Some(host) = url.host_str() else {
        return Err(UrlFetchError::InvalidUrl);
    };
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs = tokio::time::timeout(URL_CONNECT_TIMEOUT, tokio::net::lookup_host((host, port)))
        .await
        .map_err(|_| UrlFetchError::Timeout)?
        .map_err(|e| UrlFetchError::Network(e.to_string()))?;
    let mut resolved_any = false;
    for addr in addrs {
        resolved_any = true;
        if is_blocked_ip(addr.ip()) {
            return Err(UrlFetchError::BlockedAddress);
        }
    }
    if !resolved_any {
        return Err(UrlFetchError::BlockedAddress);
    }
    Ok(())
}

/// Busca uma página HTTP/HTTPS de forma assíncrona com proteção SSRF, limite de redirecionamentos,
/// rejeição de binários e conversão para Markdown limpo.
pub async fn fetch_url_markdown(
    client: &Client,
    raw_url: &str,
    cancel: &CancellationToken,
) -> Result<FetchedUrlContent, UrlFetchError> {
    fetch_url_markdown_with_policy(client, raw_url, cancel, UrlFetchPolicy::default()).await
}

/// Variante configurável usada principalmente por testes automatizados com servidor local.
pub async fn fetch_url_markdown_with_policy(
    client: &Client,
    raw_url: &str,
    cancel: &CancellationToken,
    policy: UrlFetchPolicy,
) -> Result<FetchedUrlContent, UrlFetchError> {
    let initial = validate_url(raw_url)?;
    let initial_str = initial.to_string();
    let mut current = initial;

    for hop in 0..=policy.max_redirects {
        if cancel.is_cancelled() {
            return Err(UrlFetchError::Cancelled);
        }
        let target_check = crate::runtime::race_cancel(
            cancel,
            validate_target_address(&current, policy.allow_private_ips),
        )
        .await
        .ok_or(UrlFetchError::Cancelled)?;
        target_check?;

        let send_fut = tokio::time::timeout(
            policy.connect_timeout,
            client
                .get(current.clone())
                .header(ACCEPT, URL_ACCEPT_HEADER)
                .send(),
        );
        let response_res = crate::runtime::race_cancel(cancel, send_fut)
            .await
            .ok_or(UrlFetchError::Cancelled)?;
        let mut response = match response_res {
            Ok(Ok(resp)) => resp,
            Ok(Err(err)) => {
                if err.is_timeout() {
                    return Err(UrlFetchError::Timeout);
                }
                return Err(UrlFetchError::Network(err.without_url().to_string()));
            }
            Err(_) => return Err(UrlFetchError::Timeout),
        };

        let status = response.status();
        let code = status.as_u16();
        if matches!(code, 301 | 302 | 303 | 307 | 308) {
            if hop >= policy.max_redirects {
                return Err(UrlFetchError::TooManyRedirects);
            }
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or(UrlFetchError::InvalidRedirect)?;
            let next = current
                .join(location)
                .map_err(|_| UrlFetchError::InvalidRedirect)?;
            let next = validate_url(next.as_str())?;
            current = next;
            continue;
        }

        if !status.is_success() {
            return Err(UrlFetchError::HttpStatus(code));
        }

        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim()
            .to_owned();
        let mime = parse_mime(&content_type);
        if !is_allowed_text_mime(&mime) {
            return Err(UrlFetchError::UnsupportedContentType(if mime.is_empty() {
                content_type
            } else {
                mime
            }));
        }

        let read_fut = tokio::time::timeout(
            policy.read_timeout,
            read_bounded(&mut response, policy.max_bytes),
        );
        let (bytes, body_truncated) = match crate::runtime::race_cancel(cancel, read_fut)
            .await
            .ok_or(UrlFetchError::Cancelled)?
        {
            Ok(Ok(pair)) => pair,
            Ok(Err(err)) => {
                if err.is_timeout() {
                    return Err(UrlFetchError::Timeout);
                }
                return Err(UrlFetchError::Network(err.without_url().to_string()));
            }
            Err(_) => return Err(UrlFetchError::Timeout),
        };

        if bytes.contains(&0) {
            return Err(UrlFetchError::UnsupportedContentType(
                "application/octet-stream".to_owned(),
            ));
        }

        let end = if body_truncated {
            whole_chars(&bytes)
        } else {
            bytes.len()
        };
        let raw_text = String::from_utf8_lossy(&bytes[..end]).into_owned();

        let (title, markdown) = if is_html_mime(&mime, &raw_text) {
            let title = extract_html_title(&raw_text);
            let md = extract_markdown_from_html(&raw_text, Some(&current));
            (title, md)
        } else {
            (None, normalize_plain_text(&raw_text))
        };

        let (markdown, md_truncated) = if markdown.chars().count() > MAX_CACHED_MARKDOWN_CHARS {
            let mut cut: String = markdown.chars().take(MAX_CACHED_MARKDOWN_CHARS).collect();
            cut.push_str("\n…(truncated)");
            (cut, true)
        } else {
            (markdown, false)
        };

        return Ok(FetchedUrlContent {
            url: initial_str,
            final_url: current.into(),
            title,
            markdown,
            content_type: mime,
            truncated: body_truncated || md_truncated,
        });
    }

    Err(UrlFetchError::TooManyRedirects)
}

fn parse_mime(header: &str) -> String {
    header
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn is_allowed_text_mime(mime: &str) -> bool {
    if mime.is_empty() {
        return true;
    }
    matches!(
        mime,
        "text/html"
            | "application/xhtml+xml"
            | "text/plain"
            | "text/markdown"
            | "text/x-markdown"
            | "application/json"
            | "application/xml"
            | "text/xml"
    ) || (mime.starts_with("text/") && mime != "text/event-stream")
        || mime.ends_with("+json")
        || mime.ends_with("+xml")
}

fn is_html_mime(mime: &str, body: &str) -> bool {
    if matches!(mime, "text/html" | "application/xhtml+xml") {
        return true;
    }
    if mime.is_empty() {
        let head = body.trim_start();
        let lower = head
            .chars()
            .take(64)
            .collect::<String>()
            .to_ascii_lowercase();
        return lower.starts_with("<!doctype html") || lower.starts_with("<html");
    }
    false
}

/// Lê no máximo `limit` bytes e indica se havia mais dados.
async fn read_bounded(
    response: &mut Response,
    limit: usize,
) -> Result<(Vec<u8>, bool), reqwest::Error> {
    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let room = limit.saturating_sub(out.len());
        if chunk.len() > room {
            out.extend_from_slice(&chunk[..room]);
            return Ok((out, true));
        }
        out.extend_from_slice(&chunk);
    }
    Ok((out, false))
}

/// Fim do último caractere UTF-8 completo (espelha `remote/http.rs`).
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

/// Normaliza quebras de linha e espaços em branco de conteúdo já textual/Markdown.
fn normalize_plain_text(raw: &str) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    collapse_blank_lines(normalized.trim())
}

// ---------------------------------------------------------------------------
// Extração de conteúdo legível e conversão HTML -> Markdown
// ---------------------------------------------------------------------------

/// Extrai o `<title>` de um documento HTML, se existir.
pub fn extract_html_title(html: &str) -> Option<String> {
    let inner = find_tag_inner(html, "title")?;
    let decoded = decode_html_entities(inner);
    let collapsed = collapse_inline_whitespace(&decoded);
    let trimmed = collapsed.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Extrai o conteúdo principal de uma página HTML e converte para Markdown limpo.
pub fn extract_markdown_from_html(html: &str, base_url: Option<&Url>) -> String {
    let title = extract_html_title(html);
    let cleaned_comments = strip_html_comments(html);
    let container = find_tag_inner(&cleaned_comments, "article")
        .or_else(|| find_tag_inner(&cleaned_comments, "main"))
        .or_else(|| find_tag_inner(&cleaned_comments, "body"))
        .unwrap_or(&cleaned_comments);

    let mut md = convert_html_fragment(container, base_url, true);
    if md.trim().is_empty() {
        // Fallback: caso a página coloque o conteúdo principal dentro de <header>/<aside>/etc.
        md = convert_html_fragment(container, base_url, false);
    }

    let md = collapse_blank_lines(md.trim());
    if let Some(t) = title
        && !md.is_empty()
        && !md.starts_with("# ")
        && !md.lines().any(|l| l.trim_start().starts_with("# "))
    {
        format!("# {t}\n\n{md}")
    } else {
        md
    }
}

fn strip_html_comments(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            rest = &after[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Encontra o conteúdo interno do primeiro par `<tag ...>...</tag>` (case-insensitive).
fn find_tag_inner<'a>(html: &'a str, target: &str) -> Option<&'a str> {
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let mut content_start = None;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let Some(tag_end) = find_tag_end(html, i) else {
            break;
        };
        let raw_tag = &html[i + 1..tag_end];
        let trimmed = raw_tag.trim();
        let is_closing = trimmed.starts_with('/');
        let is_self_closing = trimmed.ends_with('/');
        let name_part = trimmed.trim_start_matches('/').trim_end_matches('/');
        let name = name_part
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or("");

        if name.eq_ignore_ascii_case(target) {
            if is_closing {
                if depth == 1
                    && let Some(start) = content_start
                {
                    return Some(&html[start..i]);
                }
                depth = depth.saturating_sub(1);
            } else if !is_self_closing {
                if depth == 0 {
                    content_start = Some(tag_end + 1);
                }
                depth += 1;
            }
        }
        i = tag_end + 1;
    }

    content_start.map(|start| &html[start..])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Unordered,
    Ordered(usize),
}

struct LinkState {
    href: Option<String>,
    buf: String,
}

fn convert_html_fragment(html: &str, base_url: Option<&Url>, strip_chrome: bool) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let bytes = html.as_bytes();

    let mut skip_tag: Option<String> = None;
    let mut skip_depth: usize = 0;
    let mut in_pre = false;
    let mut in_code_block = false;
    let mut in_inline_code = false;
    let mut blockquote_depth: usize = 0;
    let mut list_stack: Vec<ListKind> = Vec::new();
    let mut active_link: Option<LinkState> = None;
    let mut in_table_cell = false;
    let mut row_cells: usize = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let Some(tag_end) = find_tag_end(html, i) else {
                // `<` solto sem `>`: trata como texto literal.
                let decoded = decode_html_entities(&html[i..]);
                push_text(&mut out, &mut active_link, &decoded, in_pre);
                break;
            };
            let raw_tag = html[i + 1..tag_end].trim();
            i = tag_end + 1;

            if raw_tag.is_empty() || raw_tag.starts_with('!') || raw_tag.starts_with('?') {
                continue;
            }

            let is_closing = raw_tag.starts_with('/');
            let is_self_closing = raw_tag.ends_with('/');
            let inner = raw_tag.trim_start_matches('/').trim_end_matches('/').trim();
            let (tag_name, attrs) = split_tag_name_attrs(inner);
            let tag = tag_name.to_ascii_lowercase();

            if let Some(ref skipping) = skip_tag {
                if &tag == skipping {
                    if is_closing {
                        skip_depth = skip_depth.saturating_sub(1);
                        if skip_depth == 0 {
                            skip_tag = None;
                        }
                    } else if !is_self_closing {
                        skip_depth += 1;
                    }
                }
                continue;
            }

            let should_skip = is_always_skipped_tag(&tag) || (strip_chrome && is_chrome_tag(&tag));
            if should_skip && !is_closing && !is_self_closing {
                skip_tag = Some(tag);
                skip_depth = 1;
                continue;
            }

            match tag.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush_active_link(&mut out, &mut active_link);
                    if !is_closing {
                        let level = tag.as_bytes()[1].saturating_sub(b'0') as usize;
                        ensure_blank_line(&mut out);
                        for _ in 0..level {
                            out.push('#');
                        }
                        out.push(' ');
                    } else {
                        ensure_blank_line(&mut out);
                    }
                }
                "p" | "div" | "section" | "article" | "main" => {
                    flush_active_link(&mut out, &mut active_link);
                    if tag == "p" {
                        ensure_blank_line(&mut out);
                    } else if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                }
                "br" => {
                    if let Some(link) = active_link.as_mut() {
                        link.buf.push('\n');
                    } else {
                        out.push('\n');
                    }
                }
                "hr" => {
                    flush_active_link(&mut out, &mut active_link);
                    ensure_blank_line(&mut out);
                    out.push_str("---\n\n");
                }
                "pre" => {
                    flush_active_link(&mut out, &mut active_link);
                    if !is_closing {
                        ensure_blank_line(&mut out);
                        let lang = extract_code_lang(attrs).unwrap_or_default();
                        out.push_str("```");
                        out.push_str(&lang);
                        out.push('\n');
                        in_pre = true;
                        in_code_block = true;
                    } else if in_pre {
                        if !out.ends_with('\n') {
                            out.push('\n');
                        }
                        out.push_str("```\n\n");
                        in_pre = false;
                        in_code_block = false;
                    }
                }
                "code" => {
                    if in_pre {
                        // Se `<pre>` não tinha linguagem, tenta extrair da classe do `<code>` interno.
                        if !is_closing
                            && in_code_block
                            && out.ends_with("```\n")
                            && let Some(lang) = extract_code_lang(attrs)
                        {
                            out.truncate(out.len() - 1);
                            out.push_str(&lang);
                            out.push('\n');
                        }
                    } else if !is_closing {
                        in_inline_code = true;
                        push_raw(&mut out, &mut active_link, "`");
                    } else if in_inline_code {
                        in_inline_code = false;
                        push_raw(&mut out, &mut active_link, "`");
                    }
                }
                "ul" => {
                    flush_active_link(&mut out, &mut active_link);
                    if !is_closing {
                        if list_stack.is_empty() {
                            ensure_blank_line(&mut out);
                        } else if !out.ends_with('\n') {
                            out.push('\n');
                        }
                        list_stack.push(ListKind::Unordered);
                    } else {
                        list_stack.pop();
                        if list_stack.is_empty() {
                            ensure_blank_line(&mut out);
                        }
                    }
                }
                "ol" => {
                    flush_active_link(&mut out, &mut active_link);
                    if !is_closing {
                        if list_stack.is_empty() {
                            ensure_blank_line(&mut out);
                        } else if !out.ends_with('\n') {
                            out.push('\n');
                        }
                        list_stack.push(ListKind::Ordered(1));
                    } else {
                        list_stack.pop();
                        if list_stack.is_empty() {
                            ensure_blank_line(&mut out);
                        }
                    }
                }
                "li" => {
                    flush_active_link(&mut out, &mut active_link);
                    if !is_closing {
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        let indent = list_stack.len().saturating_sub(1) * 2;
                        for _ in 0..indent {
                            out.push(' ');
                        }
                        match list_stack.last_mut() {
                            Some(ListKind::Ordered(n)) => {
                                out.push_str(&format!("{n}. "));
                                *n += 1;
                            }
                            _ => out.push_str("- "),
                        }
                    } else if !out.ends_with('\n') {
                        out.push('\n');
                    }
                }
                "blockquote" => {
                    flush_active_link(&mut out, &mut active_link);
                    if !is_closing {
                        blockquote_depth += 1;
                        ensure_blank_line(&mut out);
                        out.push_str("> ");
                    } else {
                        blockquote_depth = blockquote_depth.saturating_sub(1);
                        ensure_blank_line(&mut out);
                    }
                }
                "strong" | "b" => {
                    if !in_pre && !in_inline_code {
                        push_raw(&mut out, &mut active_link, "**");
                    }
                }
                "em" | "i" => {
                    if !in_pre && !in_inline_code {
                        push_raw(&mut out, &mut active_link, "*");
                    }
                }
                "a" => {
                    if !is_closing && !in_pre {
                        flush_active_link(&mut out, &mut active_link);
                        let href = extract_attr(attrs, "href")
                            .and_then(|raw| resolve_link_href(&raw, base_url));
                        active_link = Some(LinkState {
                            href,
                            buf: String::new(),
                        });
                    } else if is_closing {
                        flush_active_link(&mut out, &mut active_link);
                    }
                }
                "tr" => {
                    flush_active_link(&mut out, &mut active_link);
                    if !is_closing {
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        row_cells = 0;
                    } else if row_cells > 0 {
                        out.push_str(" |\n");
                        row_cells = 0;
                    }
                }
                "th" | "td" => {
                    if !is_closing {
                        in_table_cell = true;
                        out.push_str("| ");
                        row_cells += 1;
                    } else if in_table_cell {
                        in_table_cell = false;
                        out.push(' ');
                    }
                }
                _ => {}
            }
            continue;
        }

        let next_tag = html[i..].find('<').map_or(html.len(), |off| i + off);
        let segment = &html[i..next_tag];
        i = next_tag;

        if skip_tag.is_some() {
            continue;
        }

        let decoded = decode_html_entities(segment);
        if in_pre {
            push_raw(&mut out, &mut active_link, &decoded);
        } else {
            let collapsed = collapse_inline_whitespace(&decoded);
            if blockquote_depth > 0 && collapsed.contains('\n') {
                let prefixed = collapsed.replace('\n', "\n> ");
                push_text(&mut out, &mut active_link, &prefixed, false);
            } else {
                push_text(&mut out, &mut active_link, &collapsed, false);
            }
        }
    }

    flush_active_link(&mut out, &mut active_link);
    if in_pre {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("```\n");
    }
    out
}

fn is_always_skipped_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script" | "style" | "noscript" | "svg" | "iframe" | "canvas" | "template" | "head"
    )
}

fn is_chrome_tag(tag: &str) -> bool {
    matches!(
        tag,
        "nav" | "header" | "footer" | "aside" | "form" | "button"
    )
}

fn find_tag_end(html: &str, start: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut quote: Option<u8> = None;
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

fn split_tag_name_attrs(inner: &str) -> (&str, &str) {
    match inner.find(|c: char| c.is_ascii_whitespace()) {
        Some(idx) => (&inner[..idx], inner[idx..].trim()),
        None => (inner, ""),
    }
}

fn extract_attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        let key_end = rest
            .find(|c: char| c == '=' || c.is_ascii_whitespace())
            .unwrap_or(rest.len());
        let key = &rest[..key_end];
        rest = rest[key_end..].trim_start();
        if !rest.starts_with('=') {
            continue;
        }
        rest = rest[1..].trim_start();
        let (val, next) = if let Some(after_q) = rest.strip_prefix('"') {
            match after_q.find('"') {
                Some(end) => (&after_q[..end], &after_q[end + 1..]),
                None => (after_q, ""),
            }
        } else if let Some(after_q) = rest.strip_prefix('\'') {
            match after_q.find('\'') {
                Some(end) => (&after_q[..end], &after_q[end + 1..]),
                None => (after_q, ""),
            }
        } else {
            let end = rest
                .find(|c: char| c.is_ascii_whitespace())
                .unwrap_or(rest.len());
            (&rest[..end], &rest[end..])
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(decode_html_entities(val));
        }
        rest = next;
    }
    None
}

fn extract_code_lang(attrs: &str) -> Option<String> {
    let class = extract_attr(attrs, "class")?;
    for token in class.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        let candidate = lower
            .strip_prefix("language-")
            .or_else(|| lower.strip_prefix("lang-"));
        if let Some(lang) = candidate
            && !lang.is_empty()
            && lang
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'+' | b'#'))
        {
            return Some(lang.to_owned());
        }
    }
    None
}

fn resolve_link_href(raw: &str, base_url: Option<&Url>) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    if let Ok(parsed) = Url::parse(trimmed) {
        return matches!(parsed.scheme(), "http" | "https").then(|| parsed.into());
    }
    let resolved = base_url?.join(trimmed).ok()?;
    matches!(resolved.scheme(), "http" | "https").then(|| resolved.into())
}

fn ensure_blank_line(out: &mut String) {
    if out.is_empty() {
        return;
    }
    let trimmed_len = out.trim_end_matches(' ').len();
    out.truncate(trimmed_len);
    if out.ends_with("\n\n") {
        return;
    }
    if out.ends_with('\n') {
        out.push('\n');
    } else {
        out.push_str("\n\n");
    }
}

fn push_raw(out: &mut String, active_link: &mut Option<LinkState>, text: &str) {
    if let Some(link) = active_link.as_mut() {
        link.buf.push_str(text);
    } else {
        out.push_str(text);
    }
}

fn push_text(out: &mut String, active_link: &mut Option<LinkState>, text: &str, in_pre: bool) {
    if text.is_empty() {
        return;
    }
    let target = match active_link.as_mut() {
        Some(link) => &mut link.buf,
        None => out,
    };
    if in_pre {
        target.push_str(text);
        return;
    }
    let mut slice = text;
    if slice.starts_with(' ')
        && (target.is_empty()
            || target.ends_with('\n')
            || target.ends_with(' ')
            || target.ends_with('('))
    {
        slice = slice.trim_start_matches(' ');
    }
    target.push_str(slice);
}

fn flush_active_link(out: &mut String, active_link: &mut Option<LinkState>) {
    let Some(link) = active_link.take() else {
        return;
    };
    let text = link.buf.trim();
    if text.is_empty() {
        return;
    }
    match link.href {
        Some(href) if href != text => {
            out.push('[');
            out.push_str(text);
            out.push_str("](");
            out.push_str(&href);
            out.push(')');
        }
        _ => out.push_str(text),
    }
}

fn collapse_inline_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out
}

fn collapse_blank_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank_run = 0usize;
    for line in text.lines() {
        let trimmed_end = line.trim_end();
        if trimmed_end.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !out.is_empty() {
                out.push('\n');
            }
        } else {
            blank_run = 0;
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(trimmed_end);
        }
    }
    out
}

fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';')
            && semi <= 10
            && let Some(decoded) = decode_entity(&after[..semi])
        {
            out.push_str(&decoded);
            rest = &after[semi + 1..];
            continue;
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn decode_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_owned()),
        "lt" => Some("<".to_owned()),
        "gt" => Some(">".to_owned()),
        "quot" => Some("\"".to_owned()),
        "apos" => Some("'".to_owned()),
        "nbsp" => Some(" ".to_owned()),
        "mdash" => Some("—".to_owned()),
        "ndash" => Some("–".to_owned()),
        "hellip" => Some("…".to_owned()),
        "copy" => Some("©".to_owned()),
        _ => {
            let num = entity.strip_prefix('#')?;
            let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                num.parse::<u32>().ok()?
            };
            char::from_u32(code).map(|c| c.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn spawn_http_server(
        responses: Vec<String>,
    ) -> (String, Arc<AtomicUsize>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback test server");
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);
        let handle = std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                hits_bg.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), hits, handle)
    }

    #[test]
    fn validate_url_allows_http_https_and_rejects_other_schemes() {
        assert_eq!(
            normalize_url_mention("https://docs.example.com/api").unwrap(),
            "https://docs.example.com/api"
        );
        assert_eq!(
            normalize_url_mention("http://example.com/guide").unwrap(),
            "http://example.com/guide"
        );

        assert!(matches!(
            validate_url("file:///etc/passwd"),
            Err(UrlFetchError::UnsupportedScheme(ref s)) if s == "file"
        ));
        assert!(matches!(
            validate_url("data:text/html,<h1>hi</h1>"),
            Err(UrlFetchError::UnsupportedScheme(ref s)) if s == "data"
        ));
        assert!(matches!(
            validate_url("javascript:alert(1)"),
            Err(UrlFetchError::UnsupportedScheme(ref s)) if s == "javascript"
        ));
        assert!(matches!(
            validate_url("ftp://example.com/file.txt"),
            Err(UrlFetchError::UnsupportedScheme(ref s)) if s == "ftp"
        ));
        assert!(matches!(
            validate_url("not a url"),
            Err(UrlFetchError::InvalidUrl)
        ));
    }

    #[test]
    fn ssrf_blocks_loopback_private_link_local_and_ipv6_mapped_ips() {
        for blocked in [
            "127.0.0.1",
            "127.0.0.42",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.5",
            "::ffff:169.254.169.254",
        ] {
            let ip: IpAddr = blocked.parse().unwrap();
            assert!(is_blocked_ip(ip), "expected {blocked} to be blocked");
        }

        for allowed in [
            "93.184.216.34",
            "1.1.1.1",
            "8.8.8.8",
            "2606:2800:220:1:248:1893:25c8:1946",
        ] {
            let ip: IpAddr = allowed.parse().unwrap();
            assert!(!is_blocked_ip(ip), "expected {allowed} to be allowed");
        }

        for host_url in [
            "http://localhost/admin",
            "http://sub.localhost/test",
            "http://printer.local/",
            "http://metadata.internal/latest",
            "http://127.0.0.1:8080/",
            "http://[::1]:8080/",
            "http://169.254.169.254/latest/meta-data",
        ] {
            let url = validate_url(host_url).unwrap();
            assert!(is_blocked_host(&url), "expected {host_url} to be blocked");
        }
    }

    #[test]
    fn fetch_blocks_ssrf_initial_url_and_redirect_target() {
        let client = build_url_client().unwrap();
        let cancel = CancellationToken::new();

        // Direct loopback blocked under default SSRF policy.
        let err = crate::runtime::shared()
            .block_on(fetch_url_markdown(
                &client,
                "http://127.0.0.1:9/secret",
                &cancel,
            ))
            .unwrap_err();
        assert_eq!(err, UrlFetchError::BlockedAddress);

        // Redirect from allowed server to non-http scheme is rejected.
        let (base, _hits, handle) = spawn_http_server(vec![
            "HTTP/1.1 302 Found\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\n\r\n"
                .to_owned(),
        ]);
        let test_policy = UrlFetchPolicy {
            allow_private_ips: true,
            ..Default::default()
        };
        let err = crate::runtime::shared()
            .block_on(fetch_url_markdown_with_policy(
                &client,
                &format!("{base}/start"),
                &cancel,
                test_policy,
            ))
            .unwrap_err();
        assert!(matches!(err, UrlFetchError::UnsupportedScheme(ref s) if s == "file"));
        let _ = handle.join();
    }

    #[test]
    fn fetch_enforces_redirect_limit_of_three() {
        let client = build_url_client().unwrap();
        let cancel = CancellationToken::new();
        let policy = UrlFetchPolicy {
            allow_private_ips: true,
            ..Default::default()
        };

        // 3 redirects -> 4th response is 200 OK -> succeeds.
        let (base_ok, hits_ok, handle_ok) = spawn_http_server(vec![
            "HTTP/1.1 302 Found\r\nLocation: /r1\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 302 Found\r\nLocation: /r2\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 302 Found\r\nLocation: /r3\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 7\r\n\r\nreached"
                .to_owned(),
        ]);
        let fetched = crate::runtime::shared()
            .block_on(fetch_url_markdown_with_policy(
                &client,
                &format!("{base_ok}/start"),
                &cancel,
                policy,
            ))
            .expect("3 redirects should succeed");
        assert_eq!(fetched.markdown, "reached");
        assert_eq!(hits_ok.load(Ordering::SeqCst), 4);
        let _ = handle_ok.join();

        // 4 redirects -> fails with TooManyRedirects.
        let (base_fail, hits_fail, handle_fail) = spawn_http_server(vec![
            "HTTP/1.1 302 Found\r\nLocation: /r1\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 302 Found\r\nLocation: /r2\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 302 Found\r\nLocation: /r3\r\nContent-Length: 0\r\n\r\n".to_owned(),
            "HTTP/1.1 302 Found\r\nLocation: /r4\r\nContent-Length: 0\r\n\r\n".to_owned(),
        ]);
        let err = crate::runtime::shared()
            .block_on(fetch_url_markdown_with_policy(
                &client,
                &format!("{base_fail}/start"),
                &cancel,
                policy,
            ))
            .unwrap_err();
        assert_eq!(err, UrlFetchError::TooManyRedirects);
        assert_eq!(hits_fail.load(Ordering::SeqCst), 4);
        let _ = handle_fail.join();
    }

    #[test]
    fn fetch_rejects_binary_content_types_and_bounds_body_size() {
        let client = build_url_client().unwrap();
        let cancel = CancellationToken::new();
        let policy = UrlFetchPolicy {
            allow_private_ips: true,
            max_bytes: 64,
            ..Default::default()
        };

        let (base_bin, _hits, handle_bin) = spawn_http_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: 4\r\n\r\n%PDF"
                .to_owned(),
        ]);
        let err = crate::runtime::shared()
            .block_on(fetch_url_markdown_with_policy(
                &client,
                &format!("{base_bin}/doc.pdf"),
                &cancel,
                policy,
            ))
            .unwrap_err();
        assert!(
            matches!(err, UrlFetchError::UnsupportedContentType(ref ct) if ct == "application/pdf")
        );
        let _ = handle_bin.join();

        let big_body = "a".repeat(200);
        let (base_big, _hits2, handle_big) = spawn_http_server(vec![format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{big_body}",
            big_body.len()
        )]);
        let fetched = crate::runtime::shared()
            .block_on(fetch_url_markdown_with_policy(
                &client,
                &format!("{base_big}/big.txt"),
                &cancel,
                policy,
            ))
            .expect("bounded read should succeed");
        assert!(fetched.truncated);
        assert_eq!(fetched.markdown.len(), 64);
        let _ = handle_big.join();
    }

    #[test]
    fn extract_markdown_converts_article_headings_lists_code_and_strips_noise() {
        let html = r#"
<!doctype html>
<html>
  <head>
    <title>PromptLens API Guide</title>
    <style>body { color: red; }</style>
    <script>console.log("ignore me");</script>
  </head>
  <body>
    <nav><a href="/home">Home</a></nav>
    <article>
      <h1>Authentication</h1>
      <p>Use <code>Bearer</code> tokens with <a href="/docs/keys">API keys</a>.</p>
      <h2>Steps</h2>
      <ol>
        <li>Create a key</li>
        <li>Send the header</li>
      </ol>
      <ul>
        <li>Fast &amp; safe</li>
        <li>Zero copy</li>
      </ul>
      <pre><code class="language-rust">fn main() {
    println!("&lt;ok&gt;");
}</code></pre>
      <!-- hidden comment -->
    </article>
    <footer>Copyright 2026</footer>
  </body>
</html>
"#;
        let base = Url::parse("https://docs.example.com/api/auth").unwrap();
        let md = extract_markdown_from_html(html, Some(&base));

        assert!(md.contains("# Authentication"), "got:\n{md}");
        assert!(
            md.contains("Use `Bearer` tokens with [API keys](https://docs.example.com/docs/keys)."),
            "got:\n{md}"
        );
        assert!(md.contains("## Steps"), "got:\n{md}");
        assert!(md.contains("1. Create a key"), "got:\n{md}");
        assert!(md.contains("2. Send the header"), "got:\n{md}");
        assert!(md.contains("- Fast & safe"), "got:\n{md}");
        assert!(
            md.contains("```rust\nfn main() {\n    println!(\"<ok>\");\n}\n```"),
            "got:\n{md}"
        );
        assert!(!md.contains("console.log"), "script leaked:\n{md}");
        assert!(!md.contains("color: red"), "style leaked:\n{md}");
        assert!(!md.contains("Copyright 2026"), "footer leaked:\n{md}");
        assert!(!md.contains("hidden comment"), "comment leaked:\n{md}");
    }

    #[test]
    fn format_url_chip_label_shows_host_and_shortened_path() {
        assert_eq!(
            format_url_chip_label("https://docs.example.com/api/v2"),
            "docs.example.com/api/v2"
        );
        assert_eq!(format_url_chip_label("https://example.com/"), "example.com");
        let long = format_url_chip_label(
            "https://docs.example.com/very/long/documentation/path/for/reference/endpoints",
        );
        assert!(long.starts_with("docs.example.com/"));
        assert!(long.ends_with('…'));
        assert!(long.chars().count() <= 38);
    }

    #[test]
    fn url_cache_reuses_fresh_entry_and_expires_old_entry() {
        let mut cache = UrlMentionCache::new(Duration::from_secs(60), 2);
        cache.insert(
            "https://example.com/a".to_owned(),
            CachedUrlContent {
                url: "https://example.com/a".to_owned(),
                title: Some("A".to_owned()),
                markdown: "# A".to_owned(),
                fetched_at: Instant::now(),
            },
        );
        assert!(cache.get("https://example.com/a").is_some());

        // Expired entry is not returned.
        let mut short_cache = UrlMentionCache::new(Duration::from_millis(10), 2);
        short_cache.insert(
            "https://example.com/old".to_owned(),
            CachedUrlContent {
                url: "https://example.com/old".to_owned(),
                title: None,
                markdown: "old".to_owned(),
                fetched_at: Instant::now() - Duration::from_secs(1),
            },
        );
        assert!(short_cache.get("https://example.com/old").is_none());
    }
}
