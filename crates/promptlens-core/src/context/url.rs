//! Busca assíncrona de páginas web para menções `@https://...` / `@http://...`.
//!
//! Projetado para rodar fora da thread de UI e fora de `ContextEngine::gather`:
//! - Permite apenas esquemas `http` e `https`.
//! - Bloqueia endereços loopback, link-local e privados (SSRF) na URL inicial e
//!   em cada redirecionamento (limite de 3 hops).
//! - Lê o corpo com limite de bytes e prazos explícitos, rejeitando tipos binários.
//! - Extrai conteúdo legível de HTML para Markdown limpo, redige segredos antes
//!   de truncar e devolve um [`Item`] pronto para o orçamento de contexto.

use super::Item;
use super::secrets::redact_secrets_with_entries;
use crate::tokens::{TokenEncoding, count_tokens};
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION};
use reqwest::{Client, Response, Url};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

/// Máximo de redirecionamentos seguidos por busca de URL.
pub const MAX_URL_REDIRECTS: usize = 3;
/// Máximo de bytes lidos de uma resposta HTTP (512 KiB).
pub const MAX_URL_RESPONSE_BYTES: usize = 512 * 1024;
/// Máximo de caracteres de Markdown preservados por menção de URL.
pub const MAX_URL_MARKDOWN_CHARS: usize = 12_000;
/// Tempo de vida padrão no cache em memória de menções de URL.
pub const URL_MENTION_TTL: Duration = Duration::from_secs(300);

/// Erro estruturado ao validar ou buscar uma menção de URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlMentionError {
    InvalidUrl,
    UnsupportedScheme(String),
    BlockedHost,
    TooManyRedirects,
    HttpStatus(u16),
    UnsupportedContentType(String),
    EmptyContent,
    Network(String),
}

impl std::fmt::Display for UrlMentionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl => write!(f, "invalid URL"),
            Self::UnsupportedScheme(scheme) => write!(f, "unsupported scheme: {scheme}"),
            Self::BlockedHost => write!(f, "blocked private or local host"),
            Self::TooManyRedirects => write!(f, "too many redirects"),
            Self::HttpStatus(code) => write!(f, "HTTP {code}"),
            Self::UnsupportedContentType(ct) => write!(f, "unsupported content type: {ct}"),
            Self::EmptyContent => write!(f, "empty page content"),
            Self::Network(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for UrlMentionError {}

/// Valida e normaliza uma URL de menção (`http` ou `https`), bloqueando hosts
/// locais/privados imediatamente.
pub fn validate_mention_url(raw: &str) -> Result<Url, UrlMentionError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(UrlMentionError::InvalidUrl);
    }
    let parsed = Url::parse(trimmed).map_err(|_| UrlMentionError::InvalidUrl)?;
    validate_parsed_url(&parsed, false)?;
    Ok(parsed)
}

fn validate_parsed_url(url: &Url, allow_private_ips: bool) -> Result<(), UrlMentionError> {
    match url.scheme() {
        "http" | "https" => {}
        other => return Err(UrlMentionError::UnsupportedScheme(other.to_owned())),
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(UrlMentionError::InvalidUrl);
    }
    let Some(host_str) = url.host_str() else {
        return Err(UrlMentionError::InvalidUrl);
    };
    if allow_private_ips {
        return Ok(());
    }
    let trimmed_host = host_str.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = trimmed_host.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(UrlMentionError::BlockedHost);
        }
    } else if is_blocked_domain(trimmed_host) {
        return Err(UrlMentionError::BlockedHost);
    }
    Ok(())
}

/// Retorna `true` se o domínio representa um alvo local/interno bloqueado contra SSRF.
pub fn is_blocked_domain(domain: &str) -> bool {
    let lower = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    lower.is_empty()
        || lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower == "metadata.google.internal"
}

/// Retorna `true` se o IP é loopback, link-local, privado, não especificado ou reservado.
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        // 0.0.0.0/8 ("this network")
        || o[0] == 0
        // 100.64.0.0/10 (Carrier-Grade NAT / shared address space)
        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        // 192.0.0.0/24 (IETF protocol assignments)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        // 198.18.0.0/15 (benchmarking)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        // 240.0.0.0/4 (reserved for future use)
        || o[0] >= 240
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_blocked_ipv4(mapped);
    }
    let seg0 = ip.segments()[0];
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // fc00::/7 (Unique Local Addresses)
        || (seg0 & 0xfe00) == 0xfc00
        // fe80::/10 (Link-Local)
        || (seg0 & 0xffc0) == 0xfe80
        // fec0::/10 (Deprecated Site-Local)
        || (seg0 & 0xffc0) == 0xfec0
}

/// Formata um rótulo compacto (`host/caminho...`) para exibição em chips do compositor.
pub fn format_url_chip_label(raw: &str) -> String {
    let Ok(url) = Url::parse(raw.trim()) else {
        let trimmed = raw.trim();
        return truncate_label(trimmed, 42);
    };
    let host = url.host_str().unwrap_or(raw.trim());
    let path = url.path().trim_end_matches('/');
    if path.is_empty() || path == "/" {
        truncate_label(host, 42)
    } else {
        truncate_label(&format!("{host}{path}"), 42)
    }
}

fn truncate_label(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_owned()
    } else {
        let prefix: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

/// Valida e normaliza uma URL de menção (`http` ou `https`), devolvendo sua forma canônica.
pub fn validate_mention_url_str(raw: &str) -> Result<String, UrlMentionError> {
    validate_mention_url(raw).map(|u| u.to_string())
}

/// Cliente compartilhado e reutilizável para buscar menções `@url` fora da thread de UI.
#[derive(Clone)]
pub struct UrlMentionFetcher {
    client: Client,
}

impl UrlMentionFetcher {
    pub fn new() -> Result<Self, UrlMentionError> {
        build_url_mention_client()
            .map(|client| Self { client })
            .map_err(|err| UrlMentionError::Network(err.to_string()))
    }

    pub async fn fetch(
        &self,
        raw_url: &str,
        mask_secrets: bool,
        token_encoding: TokenEncoding,
    ) -> Result<Item, UrlMentionError> {
        fetch_url_mention_item(&self.client, raw_url, mask_secrets, token_encoding).await
    }

    /// Executa a busca assíncrona em um runtime Tokio dedicado (seguro em thread pools não-Tokio).
    pub fn fetch_blocking(
        &self,
        raw_url: &str,
        mask_secrets: bool,
        token_encoding: TokenEncoding,
    ) -> Result<Item, UrlMentionError> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| UrlMentionError::Network(err.to_string()))?;
        rt.block_on(self.fetch(raw_url, mask_secrets, token_encoding))
    }
}

/// Constrói o cliente HTTP para menções de URL (sem redirecionamento automático e com prazos).
pub fn build_url_mention_client() -> Result<Client, reqwest::Error> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("PromptLens/1.0")
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(20))
        .build()
}

/// Busca a URL de forma assíncrona, extrai Markdown limpo, redige segredos e devolve um [`Item`].
pub async fn fetch_url_mention_item(
    client: &Client,
    raw_url: &str,
    mask_secrets: bool,
    token_encoding: TokenEncoding,
) -> Result<Item, UrlMentionError> {
    fetch_url_mention_item_with_policy(client, raw_url, mask_secrets, token_encoding, false).await
}

async fn fetch_url_mention_item_with_policy(
    client: &Client,
    raw_url: &str,
    mask_secrets: bool,
    token_encoding: TokenEncoding,
    allow_private_ips: bool,
) -> Result<Item, UrlMentionError> {
    let initial = Url::parse(raw_url.trim()).map_err(|_| UrlMentionError::InvalidUrl)?;
    validate_parsed_url(&initial, allow_private_ips)?;

    let mut current = initial.clone();
    let mut redirects = 0usize;

    let mut response = loop {
        if !allow_private_ips {
            verify_dns_not_private(&current).await?;
        }
        let resp = client
            .get(current.clone())
            .header(
                ACCEPT,
                "text/html,application/xhtml+xml,text/markdown,text/plain;q=0.9,*/*;q=0.1",
            )
            .send()
            .await
            .map_err(|err| UrlMentionError::Network(err.to_string()))?;

        let status = resp.status();
        if status.is_redirection() {
            if redirects >= MAX_URL_REDIRECTS {
                return Err(UrlMentionError::TooManyRedirects);
            }
            let Some(location) = resp
                .headers()
                .get(LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|v| !v.is_empty())
            else {
                return Err(UrlMentionError::HttpStatus(status.as_u16()));
            };
            let next = current
                .join(location)
                .map_err(|_| UrlMentionError::InvalidUrl)?;
            validate_parsed_url(&next, allow_private_ips)?;
            current = next;
            redirects += 1;
            continue;
        }

        if !status.is_success() {
            return Err(UrlMentionError::HttpStatus(status.as_u16()));
        }
        break resp;
    };

    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let kind = classify_content_type(&content_type)?;

    let (bytes, body_truncated) = read_bounded(&mut response, MAX_URL_RESPONSE_BYTES)
        .await
        .map_err(|err| UrlMentionError::Network(err.to_string()))?;
    if bytes.is_empty() {
        return Err(UrlMentionError::EmptyContent);
    }
    // Rejeita conteúdo binário disfarçado sem Content-Type.
    if bytes.iter().take(4096).any(|&b| b == 0) {
        return Err(UrlMentionError::UnsupportedContentType("binary".to_owned()));
    }

    let end = if body_truncated {
        whole_utf8_prefix(&bytes)
    } else {
        bytes.len()
    };
    let raw_text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let extracted = match kind {
        ResponseKind::Html => html_to_markdown(&raw_text),
        ResponseKind::Plain => normalize_blank_lines(&raw_text),
    };
    if extracted.trim().is_empty() {
        return Err(UrlMentionError::EmptyContent);
    }

    // Redige sempre ANTES de truncar para nunca expor metade de um segredo.
    let (redacted_text, masked_count, masked_entries) = if mask_secrets {
        let report = redact_secrets_with_entries(&extracted);
        (report.text, report.count, report.entries)
    } else {
        (extracted, 0, Vec::new())
    };

    let (final_text, was_truncated) = truncate_chars(&redacted_text, MAX_URL_MARKDOWN_CHARS);
    let canonical = initial.as_str();
    let mut item = Item::new(
        &format!("mention:url:{canonical}"),
        "mention",
        &format!("@{}", format_url_chip_label(canonical)),
        final_text,
    )
    .with_note(if was_truncated || body_truncated {
        "url mention (truncated)"
    } else {
        "url mention"
    })
    .with_redactions(masked_count, masked_entries);
    item.tokens = count_tokens(&item.content, token_encoding);
    Ok(item)
}

async fn verify_dns_not_private(url: &Url) -> Result<(), UrlMentionError> {
    let Some(host) = url.host_str().map(str::to_owned) else {
        return Err(UrlMentionError::InvalidUrl);
    };
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs = tokio::task::spawn_blocking(move || {
        use std::net::ToSocketAddrs;
        (host.as_str(), port)
            .to_socket_addrs()
            .map(|iter| iter.collect::<Vec<_>>())
    })
    .await
    .map_err(|err| UrlMentionError::Network(err.to_string()))?
    .map_err(|err| UrlMentionError::Network(err.to_string()))?;
    if addrs.is_empty() {
        return Err(UrlMentionError::Network(
            "host lookup returned no addresses".into(),
        ));
    }
    for addr in addrs {
        if is_blocked_ip(addr.ip()) {
            return Err(UrlMentionError::BlockedHost);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResponseKind {
    Html,
    Plain,
}

fn classify_content_type(raw: &str) -> Result<ResponseKind, UrlMentionError> {
    let mime = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if mime.is_empty() || mime == "text/html" || mime == "application/xhtml+xml" {
        Ok(ResponseKind::Html)
    } else if mime.starts_with("text/")
        || mime == "application/json"
        || mime == "application/xml"
        || mime == "application/ld+json"
        || mime == "application/javascript"
        || mime.ends_with("+json")
        || mime.ends_with("+xml")
    {
        Ok(ResponseKind::Plain)
    } else {
        Err(UrlMentionError::UnsupportedContentType(mime))
    }
}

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

fn whole_utf8_prefix(bytes: &[u8]) -> usize {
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

fn truncate_chars(text: &str, max_chars: usize) -> (String, bool) {
    if text.chars().count() <= max_chars {
        return (text.to_owned(), false);
    }
    let prefix: String = text.chars().take(max_chars).collect();
    (format!("{}\n\n[truncated]", prefix.trim_end()), true)
}

/// Converte uma página HTML em Markdown limpo, priorizando `<main>` / `<article>`.
pub fn html_to_markdown(html: &str) -> String {
    let title = extract_tag_inner(html, "title").map(|t| decode_html_entities(&strip_tags(t)));
    let root = extract_tag_inner(html, "main")
        .or_else(|| extract_tag_inner(html, "article"))
        .or_else(|| extract_tag_inner(html, "body"))
        .unwrap_or(html);

    let mut out = String::new();
    if let Some(title) = title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        let root_has_h1 = contains_tag_ascii_ci(root, "h1");
        if !root_has_h1 {
            out.push_str("# ");
            out.push_str(title);
            out.push_str("\n\n");
        }
    }

    render_html_fragment(root, &mut out);
    normalize_blank_lines(&out)
}

fn contains_tag_ascii_ci(html: &str, tag: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    let needle = format!("<{tag}");
    let mut pos = 0;
    while let Some(found) = lower[pos..].find(&needle) {
        let idx = pos + found + needle.len();
        let next = lower.as_bytes().get(idx).copied();
        if matches!(next, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r' | b'/')) {
            return true;
        }
        pos = idx;
    }
    false
}

fn extract_tag_inner<'a>(html: &'a str, tag: &str) -> Option<&'a str> {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}");
    let close = format!("</{tag}");
    let mut search = 0;
    while let Some(rel) = lower[search..].find(&open) {
        let start = search + rel;
        let after = start + open.len();
        let next = lower.as_bytes().get(after).copied();
        if !matches!(next, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r')) {
            search = after;
            continue;
        }
        let open_end = lower[after..].find('>')? + after + 1;
        let close_start = lower[open_end..].find(&close)? + open_end;
        return Some(&html[open_end..close_start]);
    }
    None
}

fn render_html_fragment(html: &str, out: &mut String) {
    let bytes = html.as_bytes();
    let mut i = 0usize;
    let mut skip_depth: Option<(&'static str, usize)> = None;
    let mut in_pre = false;
    let mut in_code = false;
    let mut in_blockquote = false;
    let mut active_link: Option<(String, String)> = None;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            // Comentário HTML
            if html[i..].starts_with("<!--") {
                if let Some(end) = html[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                }
                break;
            }
            let Some(close_rel) = html[i + 1..].find('>') else {
                break;
            };
            let raw_tag = &html[i + 1..i + 1 + close_rel];
            i += close_rel + 2;

            let trimmed = raw_tag.trim();
            if trimmed.is_empty() || trimmed.starts_with('!') || trimmed.starts_with('?') {
                continue;
            }
            let is_closing = trimmed.starts_with('/');
            let self_closing = trimmed.ends_with('/');
            let tag_body = trimmed.trim_start_matches('/').trim_end_matches('/').trim();
            let tag_name = tag_body
                .split(|c: char| c.is_ascii_whitespace())
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            if let Some((skip_tag, depth)) = skip_depth {
                if tag_name == skip_tag {
                    if is_closing {
                        if depth <= 1 {
                            skip_depth = None;
                        } else {
                            skip_depth = Some((skip_tag, depth - 1));
                        }
                    } else if !self_closing {
                        skip_depth = Some((skip_tag, depth + 1));
                    }
                }
                continue;
            }

            if !is_closing
                && !self_closing
                && let Some(skipped) = skipped_container_tag(&tag_name)
            {
                skip_depth = Some((skipped, 1));
                continue;
            }

            match tag_name.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = tag_name.as_bytes()[1].saturating_sub(b'0') as usize;
                    if is_closing {
                        push_block_break(out);
                    } else {
                        push_block_break(out);
                        for _ in 0..level {
                            out.push('#');
                        }
                        out.push(' ');
                    }
                }
                "p" | "div" | "section" | "article" | "main" | "header" | "tr" | "table" | "ul"
                | "ol" => {
                    push_block_break(out);
                }
                "br" => {
                    if let Some((_, ref mut text)) = active_link {
                        text.push(' ');
                    } else {
                        out.push('\n');
                    }
                }
                "hr" => {
                    push_block_break(out);
                    out.push_str("---\n\n");
                }
                "li" => {
                    if is_closing {
                        if !out.ends_with('\n') {
                            out.push('\n');
                        }
                    } else {
                        if !out.is_empty() && !out.ends_with('\n') {
                            out.push('\n');
                        }
                        out.push_str("- ");
                    }
                }
                "blockquote" => {
                    if is_closing {
                        in_blockquote = false;
                        push_block_break(out);
                    } else {
                        in_blockquote = true;
                        push_block_break(out);
                        out.push_str("> ");
                    }
                }
                "pre" => {
                    if is_closing {
                        if in_pre {
                            if !out.ends_with('\n') {
                                out.push('\n');
                            }
                            out.push_str("```\n\n");
                            in_pre = false;
                        }
                    } else {
                        push_block_break(out);
                        out.push_str("```\n");
                        in_pre = true;
                    }
                }
                "code" => {
                    if !in_pre {
                        if is_closing {
                            if in_code {
                                push_inline(out, &mut active_link, "`");
                                in_code = false;
                            }
                        } else if !in_code {
                            push_inline(out, &mut active_link, "`");
                            in_code = true;
                        }
                    }
                }
                "strong" | "b" => {
                    if !in_pre {
                        push_inline(out, &mut active_link, "**");
                    }
                }
                "em" | "i" => {
                    if !in_pre {
                        push_inline(out, &mut active_link, "*");
                    }
                }
                "a" => {
                    if is_closing {
                        if let Some((href, label)) = active_link.take() {
                            let label = label.trim();
                            if !label.is_empty() {
                                if !href.is_empty() && label != href {
                                    out.push('[');
                                    out.push_str(label);
                                    out.push_str("](");
                                    out.push_str(&href);
                                    out.push(')');
                                } else {
                                    out.push_str(label);
                                }
                            }
                        }
                    } else if !in_pre {
                        let href = extract_attr(tag_body, "href")
                            .filter(|h| h.starts_with("http://") || h.starts_with("https://"))
                            .unwrap_or_default();
                        active_link = Some((href, String::new()));
                    }
                }
                "td" | "th" if is_closing => {
                    out.push_str(" | ");
                }
                _ => {}
            }
            continue;
        }

        let next_lt = html[i..].find('<').map_or(bytes.len(), |rel| i + rel);
        let text = &html[i..next_lt];
        i = next_lt;

        if skip_depth.is_some() {
            continue;
        }

        let decoded = decode_html_entities(text);
        if in_pre {
            out.push_str(&decoded);
        } else {
            let collapsed = collapse_inline_whitespace(&decoded);
            if collapsed.is_empty() {
                continue;
            }
            if let Some((_, ref mut link_text)) = active_link {
                append_spaced(link_text, &collapsed);
            } else {
                if in_blockquote && out.ends_with('\n') {
                    out.push_str("> ");
                }
                append_spaced(out, &collapsed);
            }
        }
    }

    if in_pre {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("```\n");
    }
}

fn skipped_container_tag(tag: &str) -> Option<&'static str> {
    match tag {
        "script" => Some("script"),
        "style" => Some("style"),
        "noscript" => Some("noscript"),
        "svg" => Some("svg"),
        "nav" => Some("nav"),
        "footer" => Some("footer"),
        "aside" => Some("aside"),
        "template" => Some("template"),
        "head" => Some("head"),
        _ => None,
    }
}

fn push_block_break(out: &mut String) {
    if out.is_empty() {
        return;
    }
    if out.ends_with("\n\n") {
        return;
    }
    if out.ends_with('\n') {
        out.push('\n');
    } else {
        out.push_str("\n\n");
    }
}

fn push_inline(out: &mut String, active_link: &mut Option<(String, String)>, token: &str) {
    if let Some((_, link_text)) = active_link.as_mut() {
        link_text.push_str(token);
    } else {
        out.push_str(token);
    }
}

fn append_spaced(dst: &mut String, piece: &str) {
    if piece == " " {
        if !dst.is_empty() && !dst.ends_with([' ', '\n', '(', '[', '`']) {
            dst.push(' ');
        }
        return;
    }
    if piece.starts_with(' ') && (dst.is_empty() || dst.ends_with([' ', '\n'])) {
        dst.push_str(piece.trim_start_matches(' '));
    } else {
        dst.push_str(piece);
    }
}

fn collapse_inline_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_ws = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn extract_attr(tag_body: &str, attr_name: &str) -> Option<String> {
    let lower = tag_body.to_ascii_lowercase();
    let needle = format!("{attr_name}=");
    let pos = lower.find(&needle)?;
    let rest = tag_body[pos + needle.len()..].trim_start();
    let (value, _) = if let Some(after_q) = rest.strip_prefix('"') {
        let end = after_q.find('"')?;
        (&after_q[..end], end)
    } else if let Some(after_q) = rest.strip_prefix('\'') {
        let end = after_q.find('\'')?;
        (&after_q[..end], end)
    } else {
        let end = rest
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(rest.len());
        (&rest[..end], end)
    };
    Some(decode_html_entities(value.trim()))
}

fn strip_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(semi) = input[i + 1..].find(';')
            && semi > 0
            && semi <= 10
            && let Some(decoded) = decode_entity(&input[i + 1..i + 1 + semi])
        {
            out.push_str(&decoded);
            i += semi + 2;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".into()),
        "lt" => Some("<".into()),
        "gt" => Some(">".into()),
        "quot" => Some("\"".into()),
        "apos" | "#39" => Some("'".into()),
        "nbsp" => Some(" ".into()),
        "mdash" => Some("—".into()),
        "ndash" => Some("–".into()),
        _ if entity.starts_with("#x") || entity.starts_with("#X") => {
            u32::from_str_radix(&entity[2..], 16)
                .ok()
                .and_then(char::from_u32)
                .map(|c| c.to_string())
        }
        _ if entity.starts_with('#') => entity[1..]
            .parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map(|c| c.to_string()),
        _ => None,
    }
}

fn normalize_blank_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut empty_run = 0usize;
    for line in text.lines() {
        let trimmed_end = line.trim_end();
        if trimmed_end.is_empty() {
            if !out.is_empty() && empty_run < 1 {
                out.push('\n');
                empty_run += 1;
            }
        } else {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(trimmed_end);
            empty_run = 0;
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn validates_http_and_https_and_rejects_other_schemes() {
        assert!(validate_mention_url("https://docs.example.com/api").is_ok());
        assert!(validate_mention_url("http://example.com/page").is_ok());
        assert_eq!(
            validate_mention_url("file:///etc/passwd"),
            Err(UrlMentionError::UnsupportedScheme("file".into()))
        );
        assert_eq!(
            validate_mention_url("data:text/plain;base64,SGVsbG8="),
            Err(UrlMentionError::UnsupportedScheme("data".into()))
        );
        assert_eq!(
            validate_mention_url("not a url"),
            Err(UrlMentionError::InvalidUrl)
        );
    }

    #[test]
    fn blocks_ssrf_hosts_and_private_ips() {
        for blocked in [
            "http://localhost:8080/secret",
            "http://api.localhost/test",
            "http://printer.local/",
            "http://metadata.google.internal/computeMetadata/v1/",
            "http://127.0.0.1/admin",
            "http://10.0.0.5/internal",
            "http://172.16.0.1/",
            "http://192.168.1.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://[fc00::1]/",
            "http://[::ffff:127.0.0.1]/",
        ] {
            assert_eq!(
                validate_mention_url(blocked),
                Err(UrlMentionError::BlockedHost),
                "expected {blocked} to be blocked"
            );
        }
        assert!(validate_mention_url("https://93.184.216.34/docs").is_ok());
    }

    #[test]
    fn converts_html_article_to_clean_markdown() {
        let html = r#"
        <html>
          <head><title>API Docs</title><style>body { color: red; }</style></head>
          <body>
            <nav><a href="https://example.com/home">Home</a></nav>
            <main>
              <h1>Authentication</h1>
              <p>Use <code>Bearer</code> tokens &amp; <a href="https://example.com/keys">API keys</a>.</p>
              <ul>
                <li>First step</li>
                <li>Second step</li>
              </ul>
              <pre><code>curl https://api.example.com/v1</code></pre>
            </main>
            <footer>Copyright 2026</footer>
          </body>
        </html>
        "#;
        let md = html_to_markdown(html);
        assert!(md.contains("# Authentication"), "got:\n{md}");
        assert!(
            md.contains("Use `Bearer` tokens & [API keys](https://example.com/keys)."),
            "got:\n{md}"
        );
        assert!(md.contains("- First step"), "got:\n{md}");
        assert!(md.contains("- Second step"), "got:\n{md}");
        assert!(
            md.contains("```\ncurl https://api.example.com/v1\n```"),
            "got:\n{md}"
        );
        assert!(!md.contains("Home"), "nav should be stripped: {md}");
        assert!(!md.contains("Copyright"), "footer should be stripped: {md}");
        assert!(!md.contains("color: red"), "style should be stripped: {md}");
    }

    #[test]
    fn formats_compact_chip_labels() {
        assert_eq!(
            format_url_chip_label("https://docs.example.com/api/v1/auth"),
            "docs.example.com/api/v1/auth"
        );
        assert_eq!(format_url_chip_label("https://example.com/"), "example.com");
        let long = format_url_chip_label(
            "https://docs.example.com/very/long/path/to/some/deeply/nested/reference",
        );
        assert!(long.chars().count() <= 42);
        assert!(long.ends_with('…'));
    }

    fn spawn_test_server(responses: Vec<&'static str>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for response in responses {
                let Ok((mut socket, _)) = listener.accept() else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf);
                let _ = socket.write_all(response.as_bytes());
                let _ = socket.flush();
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn fetches_html_redacts_secrets_and_sets_mention_item_fields() {
        let base = spawn_test_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<main><h1>Guide</h1><p>Token: ghp_abcdefghijklmnopqrstuvwxyz1234567890</p></main>",
        ]);
        let client = build_url_mention_client().unwrap();
        let url = format!("{base}/docs");
        let item =
            fetch_url_mention_item_with_policy(&client, &url, true, TokenEncoding::O200kBase, true)
                .await
                .unwrap();
        assert_eq!(item.id, format!("mention:url:{url}"));
        assert_eq!(item.kind, "mention");
        assert!(item.content.contains("# Guide"));
        assert!(
            !item
                .content
                .contains("ghp_abcdefghijklmnopqrstuvwxyz1234567890")
        );
        assert!(item.secrets_masked >= 1);
    }

    #[tokio::test]
    async fn enforces_redirect_limit_of_three() {
        let base = spawn_test_server(vec![
            "HTTP/1.1 302 Found\r\nLocation: /hop1\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 302 Found\r\nLocation: /hop2\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 302 Found\r\nLocation: /hop3\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 302 Found\r\nLocation: /hop4\r\nConnection: close\r\n\r\n",
        ]);
        let client = build_url_mention_client().unwrap();
        let err = fetch_url_mention_item_with_policy(
            &client,
            &format!("{base}/start"),
            true,
            TokenEncoding::O200kBase,
            true,
        )
        .await
        .unwrap_err();
        assert_eq!(err, UrlMentionError::TooManyRedirects);
    }

    #[tokio::test]
    async fn rejects_binary_content_type() {
        let base = spawn_test_server(vec![
            "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nConnection: close\r\n\r\n%PDF-1.7",
        ]);
        let client = build_url_mention_client().unwrap();
        let err = fetch_url_mention_item_with_policy(
            &client,
            &format!("{base}/doc.pdf"),
            true,
            TokenEncoding::O200kBase,
            true,
        )
        .await
        .unwrap_err();
        assert_eq!(
            err,
            UrlMentionError::UnsupportedContentType("application/pdf".into())
        );
    }
}
