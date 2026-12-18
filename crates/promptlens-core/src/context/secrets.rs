//! Máscara de segredos (port de `src/context/secrets.ts`).
//!
//! Toda substituição preserva a contagem de quebras de linha, para que os
//! números de linha dos trechos continuem corretos. Redija sempre ANTES de
//! truncar, para que um segredo cortado ao meio nunca fique parcialmente à vista.
//!
//! Cada função `*_counted` devolve também quantos segredos foram mascarados;
//! as variantes `*_detailed` devolvem placeholders tipados (`[REDACTED_*]`) e
//! metadados estruturados (sem nunca armazenar o valor original).

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};
use memchr::memmem;
use regex::{Captures, Regex, RegexSet};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

pub const REDACTED: &str = "[redacted]";

/// Um segredo mascarado (sem nunca expor o valor bruto).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactionEntry {
    /// Nome legível da variável ou categoria (`OPENAI_API_KEY`, `GITHUB_TOKEN`, `PRIVATE_KEY`...).
    pub label: String,
    /// Placeholder tipado (`[REDACTED_OPENAI_API_KEY]`, `[REDACTED_GITHUB_TOKEN_1]`...).
    pub placeholder: String,
    /// Quantas ocorrências foram mascaradas sob esta entrada.
    pub count: usize,
}

/// Resultado detalhado da redação: texto mascarado, contagem total e entradas nomeadas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RedactionReport {
    pub text: String,
    pub count: usize,
    pub entries: Vec<RedactionEntry>,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|e| panic!("regex inválida `{pattern}`: {e}"))
}

fn re_i(pattern: &str) -> Regex {
    re(&format!("(?i){pattern}"))
}

fn group<'a>(c: &'a Captures<'_>, i: usize) -> &'a str {
    c.get(i).map_or("", |m| m.as_str())
}

fn is_already_redacted(value: &str) -> bool {
    value.starts_with(REDACTED) || value.starts_with("[REDACTED_")
}

/// O valor é só uma marca, sem nada do segredo sobrando em volta.
fn is_exact_marker(value: &str) -> bool {
    value == REDACTED
        || value
            .strip_prefix("[REDACTED_")
            .and_then(|rest| rest.strip_suffix(']'))
            .is_some_and(|kind| kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

fn normalize_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(48));
    let mut prev_sep = true;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_uppercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "SECRET".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Extrai o nome de variável imediatamente antes de `=` ou `:` na mesma linha (ex.: `OPENAI_API_KEY=sk-...`).
fn preceding_var_name(text: &str, start: usize) -> Option<&str> {
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let prefix = text[line_start..start].trim_end();
    let prefix = prefix.trim_end_matches(['"', '\'', '`']).trim_end();
    let prefix = prefix
        .strip_suffix('=')
        .or_else(|| prefix.strip_suffix(':'))?
        .trim_end();
    let prefix = prefix.trim_end_matches(['"', '\'']).trim_end();
    let candidate = prefix
        .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        .next()
        .unwrap_or("");
    if candidate.len() >= 3
        && candidate.chars().any(|c| c.is_ascii_alphabetic())
        && !DASHED_KEY.is_match(candidate)
        && !SECRET_PATTERNS_SET
            .matches(candidate)
            .into_iter()
            .any(|idx| SECRET_PATTERNS[idx].is_match(candidate))
    {
        Some(candidate)
    } else {
        None
    }
}

struct Tracker {
    typed: bool,
    count: usize,
    entries: Vec<RedactionEntry>,
    kind_seq: HashMap<String, usize>,
}

impl Tracker {
    fn new(typed: bool) -> Self {
        Self {
            typed,
            count: 0,
            entries: Vec::new(),
            kind_seq: HashMap::new(),
        }
    }

    /// Registra uma redação e devolve o token substituto (preservando `\n` de `matched`).
    fn mask(&mut self, matched: &str, label: &str, named: bool) -> String {
        self.count += 1;
        let norm = normalize_label(label);
        let typed_placeholder = if named {
            let ph = format!("[REDACTED_{norm}]");
            if let Some(existing) = self
                .entries
                .iter_mut()
                .find(|e| e.label == norm && e.placeholder == ph)
            {
                existing.count += 1;
            } else {
                self.entries.push(RedactionEntry {
                    label: norm,
                    placeholder: ph.clone(),
                    count: 1,
                });
            }
            ph
        } else {
            let seq = self.kind_seq.entry(norm.clone()).or_insert(0);
            *seq += 1;
            let ph = format!("[REDACTED_{norm}_{seq}]");
            self.entries.push(RedactionEntry {
                label: norm,
                placeholder: ph.clone(),
                count: 1,
            });
            ph
        };
        let token = if self.typed {
            typed_placeholder.as_str()
        } else {
            REDACTED
        };
        let newlines = matched.bytes().filter(|&b| b == b'\n').count();
        if newlines == 0 {
            token.to_string()
        } else {
            let mut out = String::with_capacity(token.len() + newlines);
            out.push_str(token);
            for _ in 0..newlines {
                out.push('\n');
            }
            out
        }
    }
}

/// Substitui cada ocorrência de `r` sem alocar quando há zero substituições (sem grupos de captura).
fn sub_find<'a>(
    r: &Regex,
    text: Cow<'a, str>,
    mut f: impl FnMut(&str, regex::Match<'_>) -> Option<String>,
) -> Cow<'a, str> {
    let s: &str = text.as_ref();
    let mut out: Option<String> = None;
    let mut last = 0usize;
    for m in r.find_iter(s) {
        if let Some(rep) = f(s, m) {
            let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
            buf.push_str(&s[last..m.start()]);
            buf.push_str(&rep);
            last = m.end();
        }
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            Cow::Owned(buf)
        }
        None => text,
    }
}

/// Substitui cada ocorrência de `r` sem alocar quando há zero substituições.
fn sub<'a>(
    r: &Regex,
    text: Cow<'a, str>,
    mut f: impl FnMut(&str, &Captures<'_>) -> Option<String>,
) -> Cow<'a, str> {
    let s: &str = text.as_ref();
    let mut out: Option<String> = None;
    let mut last = 0usize;
    for c in r.captures_iter(s) {
        let Some(m) = c.get(0) else { continue };
        if let Some(rep) = f(s, &c) {
            let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
            buf.push_str(&s[last..m.start()]);
            buf.push_str(&rep);
            last = m.end();
        }
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            Cow::Owned(buf)
        }
        None => text,
    }
}

// ---------------------------------------------------------------------------
// Formatos de credencial (todos lineares via `regex`)
// ---------------------------------------------------------------------------

static KEY_END: LazyLock<Regex> =
    LazyLock::new(|| re(r"^[ \t]*[+-]?[ \t]*-----END [A-Z ]*PRIVATE KEY-----"));
static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^[ \t]*[+-]?[ \t]*[A-Za-z0-9+/=]+\s*$"));
static DASHED_KEY: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:sk-|pk-|rk-)[A-Za-z0-9_-]{16,}"));

const SECRET_PATTERN_SPECS: &[(&str, &str, bool)] = &[
    (
        r"\b(?:sk_live_|sk_test_|pk_live_|pk_test_|rk_live_|rk_test_)[A-Za-z0-9]{16,}",
        "STRIPE_KEY",
        false,
    ),
    (
        r"\b(?:ghp_|gho_|ghu_|ghs_|ghr_)[A-Za-z0-9]{20,}",
        "GITHUB_TOKEN",
        false,
    ),
    (r"\bgithub_pat_[A-Za-z0-9_]{20,}", "GITHUB_TOKEN", false),
    (r"\bglpat-[A-Za-z0-9_-]{20,}", "GITLAB_TOKEN", false),
    (r"\bnpm_[A-Za-z0-9]{36}\b", "NPM_TOKEN", false),
    (
        r"\bAIza[0-9A-Za-z_-]{35}(?:$|([^A-Za-z0-9_-]))",
        "GOOGLE_API_KEY",
        true,
    ),
    (r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b", "AWS_ACCESS_KEY", false),
    (
        r"\b(?:xoxa-|xoxb-|xoxp-|xoxr-|xoxs-|xapp-)[A-Za-z0-9-]{10,}",
        "SLACK_TOKEN",
        false,
    ),
    (
        r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
        "JWT_TOKEN",
        false,
    ),
    (r"\bhf_[A-Za-z0-9]{30,}\b", "HF_TOKEN", false),
    (r"\bxai-[A-Za-z0-9]{32,}", "XAI_API_KEY", false),
    (r"\bgsk_[A-Za-z0-9]{32,}", "GROQ_API_KEY", false),
    (
        r"\bSG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}",
        "SENDGRID_KEY",
        false,
    ),
    (r"\bwhsec_[A-Za-z0-9+/=]{24,}", "WEBHOOK_SECRET", false),
    (
        r"\b(?:dop_v1_|doo_v1_|dor_v1_)[a-f0-9]{64}\b",
        "DIGITALOCEAN_TOKEN",
        false,
    ),
    (
        r"\b[0-9]{8,10}:AA[A-Za-z0-9_-]{33}(?:$|([^A-Za-z0-9_-]))",
        "TELEGRAM_BOT_TOKEN",
        true,
    ),
    (
        r"\bhooks\.slack\.com/services/[A-Za-z0-9_/-]{20,}",
        "SLACK_WEBHOOK",
        false,
    ),
];

static SECRET_PATTERNS: LazyLock<Vec<Regex>> =
    LazyLock::new(|| SECRET_PATTERN_SPECS.iter().map(|(p, _, _)| re(p)).collect());

/// Prefiltro Aho-Corasick sensível a maiúsculas cobrindo todos os prefixos literais
/// dos 17 padrões de `SECRET_PATTERN_SPECS` (bits `0..17`), chaves com hífen (bit `17`)
/// e blocos de chave privada PEM (bit `18`).
const DASHED_PREFIX_BIT: usize = 17;
const PRIVATE_KEY_BIT: usize = 18;
const SECRET_FORMAT_MASK: u32 = (1u32 << 17) - 1;

const SECRET_FORMAT_LITERALS: &[(&str, usize)] = &[
    ("sk_live_", 0),
    ("sk_test_", 0),
    ("pk_live_", 0),
    ("pk_test_", 0),
    ("rk_live_", 0),
    ("rk_test_", 0),
    ("ghp_", 1),
    ("gho_", 1),
    ("ghu_", 1),
    ("ghs_", 1),
    ("ghr_", 1),
    ("github_pat_", 2),
    ("glpat-", 3),
    ("npm_", 4),
    ("AIza", 5),
    ("AKIA", 6),
    ("ASIA", 6),
    ("xoxa-", 7),
    ("xoxb-", 7),
    ("xoxp-", 7),
    ("xoxr-", 7),
    ("xoxs-", 7),
    ("xapp-", 7),
    ("eyJ", 8),
    ("hf_", 9),
    ("xai-", 10),
    ("gsk_", 11),
    ("SG.", 12),
    ("whsec_", 13),
    ("dop_v1_", 14),
    ("doo_v1_", 14),
    ("dor_v1_", 14),
    (":AA", 15),
    ("hooks.slack.com/services/", 16),
    ("sk-", DASHED_PREFIX_BIT),
    ("pk-", DASHED_PREFIX_BIT),
    ("rk-", DASHED_PREFIX_BIT),
    ("PRIVATE KEY-----", PRIVATE_KEY_BIT),
];

static SECRET_FORMAT_PREFILTER: LazyLock<AhoCorasick> = LazyLock::new(|| {
    AhoCorasickBuilder::new()
        .match_kind(MatchKind::LeftmostFirst)
        .build(SECRET_FORMAT_LITERALS.iter().map(|(lit, _)| *lit))
        .unwrap_or_else(|e| panic!("AhoCorasick inválido em SECRET_FORMAT_PREFILTER: {e}"))
});

fn scan_format_mask(text: &str) -> u32 {
    let mut mask: u32 = 0;
    for m in SECRET_FORMAT_PREFILTER.find_iter(text) {
        mask |= 1u32 << SECRET_FORMAT_LITERALS[m.pattern().as_usize()].1;
    }
    mask
}

/// Prefiltro literal ASCII (1:1 com `SECRET_PATTERN_SPECS`) mantido para `preceding_var_name`.
static SECRET_PATTERNS_SET: LazyLock<RegexSet> = LazyLock::new(|| {
    RegexSet::new([
        r"(?-u:(?:sk|pk|rk)_(?:live|test)_)",
        r"(?-u:gh[pousr]_)",
        r"(?-u:github_pat_)",
        r"(?-u:glpat-)",
        r"(?-u:npm_)",
        r"(?-u:AIza)",
        r"(?-u:(?:AKIA|ASIA))",
        r"(?-u:(?:xox[abprs]|xapp)-)",
        r"(?-u:eyJ)",
        r"(?-u:hf_)",
        r"(?-u:xai-)",
        r"(?-u:gsk_)",
        r"(?-u:SG\.)",
        r"(?-u:whsec_)",
        r"(?-u:do[por]_v1_)",
        r"(?-u::AA)",
        r"(?-u:hooks\.slack\.com/services/)",
    ])
    .unwrap_or_else(|e| panic!("RegexSet inválido em SECRET_PATTERNS: {e}"))
});

#[cfg(test)]
const SECRET_WORD: &str = r"(?:(?:api|private|access|auth|encryption|signing)[_-]?key|token|secret|passw(?:or)?d|credential)";
const MAX_SECRET_NAME_PAD: usize = 80;

const CONTEXTUAL_KEYWORD_PATTERNS: &[&str] = &[
    "authorization",
    "accountkey",
    "apikey",
    "api_key",
    "api-key",
    "privatekey",
    "private_key",
    "private-key",
    "accesskey",
    "access_key",
    "access-key",
    "authkey",
    "auth_key",
    "auth-key",
    "encryptionkey",
    "encryption_key",
    "encryption-key",
    "signingkey",
    "signing_key",
    "signing-key",
    "token",
    "secret",
    "password",
    "passwd",
    "credential",
];
const AUTH_HEADER_PAT_IDX: usize = 0;
const ACCOUNT_KEY_PAT_IDX: usize = 1;

static CONTEXTUAL_KEYWORD_AC: LazyLock<AhoCorasick> = LazyLock::new(|| {
    AhoCorasickBuilder::new()
        .ascii_case_insensitive(true)
        .match_kind(MatchKind::LeftmostFirst)
        .build(CONTEXTUAL_KEYWORD_PATTERNS)
        .unwrap_or_else(|e| panic!("AhoCorasick inválido em CONTEXTUAL_KEYWORD_AC: {e}"))
});

static UNICODE_WORD_CHAR: LazyLock<Regex> = LazyLock::new(|| re(r"\A\w"));

static BEARER: LazyLock<Regex> = LazyLock::new(|| re(r"\b(Bearer[ \t]+)([A-Za-z0-9._~+/=-]{16,})"));
static AUTH_HEADER_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| re_i(r#"\A(["']?[ \t]*[:=][ \t]*["']?(?:[A-Za-z]+[ \t]+)?)([^\s"',;]{6,})"#));
static ACCOUNT_KEY_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| re_i(r#"\A([ \t]*=[ \t]*)([^\s"',;]{6,})"#));
static USER_FLAG_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| re(r#"\A([ =]+["']?[^\s:"']+:)([^\s"']+)"#));
static SECRET_FLAG_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| re_i(r#"\A([ \t]+)("[^"\n]{6,}"|'[^'\n]{6,}'|[^\s-]\S{5,})"#));
static SECRET_QUOTED_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| re(r#"\A(["']?\s*[:=]\s*)(?:"([^"\n]{6,})"|'([^'\n]{6,})')"#));
static SECRET_ASSIGNMENT_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| re(r#"\A(["']?\s*[:=]\s*["']?)([^\s"',;]{6,})"#));

const GIVEN: &str = r#"(?:["']?\]?\s*(?::\s*[A-Za-z_][A-Za-z0-9_.<>\[\]|? ]{0,40}?\s*=|:=|=>|[:=])|["']\s*,|["']?[\])]{0,2}\s*(?:\?\?|\|\||\b(?i-u:or)\b))\s*"#;

static SECRET_LITERAL_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    re_i(&format!(
        r#"\A({GIVEN})(?:"([^"'`\s]{{12,}})"|'([^"'`\s]{{12,}})'|`([^"'`\s]{{12,}})`)"#
    ))
});
static PLAIN_URL: LazyLock<Regex> = LazyLock::new(|| re_i(r"^[a-z][a-z0-9+.-]*://[^@]*$"));
static TOKENS_NAME: LazyLock<Regex> = LazyLock::new(|| re_i(r"tokens\s*$"));
static DIGITS_VALUE: LazyLock<Regex> = LazyLock::new(|| re(r"^[0-9]+[\]})]*$"));

static CONFIG_ENDING: LazyLock<Regex> = LazyLock::new(|| {
    re_i(r"\.(?:ya?ml|properties|ini|conf|cfg|cnf|toml|env|sh|bash|zsh|ksh|fish|ps1|bat|cmd)$")
});
static SOURCE_ENDING: LazyLock<Regex> = LazyLock::new(|| {
    re_i(concat!(
        r"\.(?:rs|[cm]?[jt]s|[jt]sx|py|go|java|kts?|c|h|cc|cpp|cxx|hpp|cs|swift|rb|php|scala",
        r"|dart|lua|vue|svelte|astro|mm?|zig|exs?|clj|hs|ml)$"
    ))
});
static CONFIG_NAME: LazyLock<Regex> = LazyLock::new(|| {
    re_i(
        r"^(?:(?:[A-Za-z0-9_.-]+\.)?(?:dockerfile|containerfile)(?:\.[A-Za-z0-9_.-]+)?|\.[A-Za-z0-9_-]+rc|(?:npm|yarn|net|pypi|curl|wget)rc|\.?env(?:[._-](?:example|sample|template|dist|defaults?|local|dev|development|prod|production|stage|staging|test|ci|docker))*)$",
    )
});

/// Contagens como `max_tokens: 200000` não são segredos.
fn is_count(name: &str, value: &str) -> bool {
    TOKENS_NAME.is_match(name) && DIGITS_VALUE.is_match(value)
}

fn is_url_scheme_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')
}

/// Scanner ancorado em `://` equivalente a `\b([a-z][a-z0-9+.-]{1,20}://[^\s:@/]*:)([^\s@/]+)@` (`(?i)`).
fn sub_url_password_anchored<'a>(text: Cow<'a, str>, tracker: &mut Tracker) -> Cow<'a, str> {
    let s: &str = text.as_ref();
    let bytes = s.as_bytes();
    if memchr::memchr(b'@', bytes).is_none() {
        return text;
    }
    let mut out: Option<String> = None;
    let mut last = 0usize;
    let mut scan_pos = 0usize;

    for sep_pos in memmem::find_iter(bytes, b"://") {
        if sep_pos < scan_pos + 2 {
            continue;
        }
        let min_scheme = sep_pos.saturating_sub(21).max(scan_pos);
        let mut run_start = sep_pos;
        while run_start > min_scheme && is_url_scheme_cont(bytes[run_start - 1]) {
            run_start -= 1;
        }
        let max_scheme_start = sep_pos - 2;
        if run_start > max_scheme_start {
            continue;
        }
        let scheme_start = bytes[run_start..=max_scheme_start]
            .iter()
            .enumerate()
            .find_map(|(offset, &b)| {
                let cand = run_start + offset;
                (b.is_ascii_alphabetic() && is_word_boundary_before(s, cand)).then_some(cand)
            });
        let Some(start) = scheme_start else {
            continue;
        };

        let after_sep = sep_pos + 3;
        let mut colon_pos = None;
        for (rel, ch) in s[after_sep..].char_indices() {
            if ch == ':' {
                colon_pos = Some(after_sep + rel);
                break;
            }
            if ch.is_whitespace() || ch == '@' || ch == '/' {
                break;
            }
        }
        let Some(colon) = colon_pos else {
            continue;
        };
        let colon_end = colon + 1;

        let mut pass_end = colon_end;
        for (rel, ch) in s[colon_end..].char_indices() {
            if ch.is_whitespace() || ch == '@' || ch == '/' {
                break;
            }
            pass_end = colon_end + rel + ch.len_utf8();
        }
        if pass_end == colon_end || bytes.get(pass_end) != Some(&b'@') {
            continue;
        }
        let match_end = pass_end + 1;
        scan_pos = match_end;

        let value = &s[colon_end..pass_end];
        if !is_exact_marker(value) {
            let token = tracker.mask(value, "URL_PASSWORD", false);
            let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
            buf.push_str(&s[last..start]);
            buf.push_str(&s[start..colon_end]);
            buf.push_str(&token);
            buf.push('@');
            last = match_end;
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            Cow::Owned(buf)
        }
        None => text,
    }
}

/// Scanner ancorado em `-u` equivalente a `((?:^|\s)(?:-u|--user|--proxy-user)[ =]+["']?[^\s:"']+:)([^\s"']+)`.
fn sub_user_flag_anchored<'a>(text: Cow<'a, str>, tracker: &mut Tracker) -> Cow<'a, str> {
    let s: &str = text.as_ref();
    let bytes = s.as_bytes();
    let mut out: Option<String> = None;
    let mut last = 0usize;
    let mut scan_pos = 0usize;

    for pos in memmem::find_iter(bytes, b"-u") {
        let (flag_start, flag_end) =
            if pos >= 7 && &bytes[pos - 7..pos] == b"--proxy" && bytes[pos..].starts_with(b"-user")
            {
                (pos - 7, pos + 5)
            } else if pos >= 1 && bytes[pos - 1] == b'-' && bytes[pos..].starts_with(b"-user") {
                (pos - 1, pos + 5)
            } else {
                (pos, pos + 2)
            };

        if !matches!(bytes.get(flag_end), Some(b' ' | b'=')) {
            continue;
        }
        let match_start = if flag_start == 0 {
            0
        } else {
            let Some(prev) = s[..flag_start].chars().next_back() else {
                continue;
            };
            if !prev.is_whitespace() {
                continue;
            }
            flag_start - prev.len_utf8()
        };
        if match_start < scan_pos {
            continue;
        }

        let Some(caps) = USER_FLAG_SUFFIX.captures(&s[flag_end..]) else {
            continue;
        };
        let Some(suffix_m) = caps.get(0) else {
            continue;
        };
        let Some(prefix_suffix) = caps.get(1) else {
            continue;
        };
        let match_end = flag_end + suffix_m.end();
        scan_pos = match_end;

        let value = group(&caps, 2);
        let numeric = !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit());
        if !numeric && !is_already_redacted(value) {
            let token = tracker.mask(value, "USER_PASSWORD", false);
            let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
            buf.push_str(&s[last..match_start]);
            buf.push_str(&s[match_start..flag_end + prefix_suffix.end()]);
            buf.push_str(&token);
            last = match_end;
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            Cow::Owned(buf)
        }
        None => text,
    }
}

fn is_ascii_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_ascii_flag_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Verifica `\b` imediatamente antes de `idx` (onde `s[idx..]` começa em caractere ASCII `\w`).
fn is_word_boundary_before(s: &str, idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev_byte = s.as_bytes()[idx - 1];
    if prev_byte < 128 {
        !is_ascii_ident_byte(prev_byte)
    } else {
        let prev_char = s[..idx].chars().next_back().unwrap();
        let mut buf = [0u8; 4];
        !UNICODE_WORD_CHAR.is_match(prev_char.encode_utf8(&mut buf))
    }
}

/// Resultado de uma única passagem do autômato `CONTEXTUAL_KEYWORD_AC`.
struct KeywordScan {
    secret_word_hits: Vec<(usize, usize)>,
    auth_header_hits: Vec<(usize, usize)>,
    account_key_hits: Vec<(usize, usize)>,
}

fn is_non_secret_word_pattern(pat_idx: usize) -> bool {
    pat_idx == AUTH_HEADER_PAT_IDX || pat_idx == ACCOUNT_KEY_PAT_IDX
}

fn scan_contextual_keywords(text: &str) -> KeywordScan {
    let mut secret_word_hits = Vec::new();
    let mut auth_header_hits = Vec::new();
    let mut account_key_hits = Vec::new();
    for m in CONTEXTUAL_KEYWORD_AC.find_iter(text) {
        match m.pattern().as_usize() {
            AUTH_HEADER_PAT_IDX => auth_header_hits.push((m.start(), m.end())),
            ACCOUNT_KEY_PAT_IDX => account_key_hits.push((m.start(), m.end())),
            _ => secret_word_hits.push((m.start(), m.end())),
        }
    }
    KeywordScan {
        secret_word_hits,
        auth_header_hits,
        account_key_hits,
    }
}

/// Substitui ocorrências de `AUTH_HEADER` ou `ACCOUNT_KEY` ancoradas nos hits de
/// `CONTEXTUAL_KEYWORD_AC`, evitando varrer o buffer inteiro com regex case-insensitive.
fn sub_anchored_keyword_suffix<'a>(
    suffix: &Regex,
    hits: &[(usize, usize)],
    text: Cow<'a, str>,
    mut f: impl FnMut(&str, &str, &str) -> Option<String>,
) -> Cow<'a, str> {
    let s: &str = text.as_ref();
    let mut out: Option<String> = None;
    let mut last = 0usize;
    let mut scan_pos = 0usize;

    for &(start, end) in hits {
        if start < scan_pos || !is_word_boundary_before(s, start) {
            continue;
        }
        let Some(caps) = suffix.captures(&s[end..]) else {
            continue;
        };
        let Some(suffix_m) = caps.get(0) else {
            continue;
        };
        let match_end = end + suffix_m.end();
        scan_pos = match_end;

        let kw = &s[start..end];
        let sep = group(&caps, 1);
        let value = group(&caps, 2);
        if let Some(rep) = f(kw, sep, value) {
            let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
            buf.push_str(&s[last..start]);
            buf.push_str(&rep);
            last = match_end;
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            Cow::Owned(buf)
        }
        None => text,
    }
}

fn match_private_key_marker(bytes: &[u8], after_prefix: usize) -> Option<usize> {
    let mut p = after_prefix;
    while p < bytes.len() && (bytes[p].is_ascii_uppercase() || bytes[p] == b' ') {
        p += 1;
    }
    const KEY_SUFFIX: &[u8] = b"PRIVATE KEY";
    const DASHES: &[u8] = b"-----";
    (bytes[after_prefix..p].ends_with(KEY_SUFFIX) && bytes[p..].starts_with(DASHES))
        .then_some(p + DASHES.len())
}

/// Scanner ancorado em `-----BEGIN ` equivalente a
/// `-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)`.
fn sub_key_block_anchored<'a>(text: Cow<'a, str>, tracker: &mut Tracker) -> Cow<'a, str> {
    let s: &str = text.as_ref();
    let bytes = s.as_bytes();
    const BEGIN: &[u8] = b"-----BEGIN ";
    const END: &[u8] = b"-----END ";
    let mut out: Option<String> = None;
    let mut last = 0usize;
    let mut scan_pos = 0usize;

    for pos in memmem::find_iter(bytes, BEGIN) {
        if pos < scan_pos {
            continue;
        }
        let Some(after_begin) = match_private_key_marker(bytes, pos + BEGIN.len()) else {
            continue;
        };
        let mut match_end = bytes.len();
        for rel_end in memmem::find_iter(&bytes[after_begin..], END) {
            let end_pos = after_begin + rel_end;
            if let Some(after_end) = match_private_key_marker(bytes, end_pos + END.len()) {
                match_end = after_end;
                break;
            }
        }
        scan_pos = match_end;
        let rep = tracker.mask(&s[pos..match_end], "PRIVATE_KEY", false);
        let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
        buf.push_str(&s[last..pos]);
        buf.push_str(&rep);
        last = match_end;
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            Cow::Owned(buf)
        }
        None => text,
    }
}

fn can_start_quoted_suffix(bytes: &[u8], mut p: usize) -> bool {
    if p < bytes.len() && matches!(bytes[p], b'"' | b'\'') {
        p += 1;
    }
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    let Some(&op) = bytes.get(p) else {
        return false;
    };
    if op >= 128 {
        return true;
    }
    if !matches!(op, b':' | b'=') {
        return false;
    }
    p += 1;
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    bytes
        .get(p)
        .is_some_and(|&b| matches!(b, b'"' | b'\'') || b >= 128)
}

fn can_start_assignment_suffix(bytes: &[u8], mut p: usize) -> bool {
    if p < bytes.len() && matches!(bytes[p], b'"' | b'\'') {
        p += 1;
    }
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    bytes
        .get(p)
        .is_some_and(|&b| matches!(b, b':' | b'=') || b >= 128)
}

fn can_start_literal_suffix(bytes: &[u8], mut p: usize) -> bool {
    if p < bytes.len() && matches!(bytes[p], b'"' | b'\'') {
        p += 1;
    }
    for _ in 0..2 {
        if p < bytes.len() && matches!(bytes[p], b']' | b')') {
            p += 1;
        }
    }
    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
        p += 1;
    }
    bytes
        .get(p)
        .is_some_and(|&b| matches!(b, b':' | b'=' | b',' | b'?' | b'|' | b'o' | b'O') || b >= 128)
}

fn scan_secret_word_hits(text: &str) -> Vec<(usize, usize)> {
    CONTEXTUAL_KEYWORD_AC
        .find_iter(text)
        .filter(|m| !is_non_secret_word_pattern(m.pattern().as_usize()))
        .map(|m| (m.start(), m.end()))
        .collect()
}

/// Atualiza `hits` incrementalmente após substituições não-sobrepostas `(orig_start, orig_end,
/// new_start, new_end)` em `new_text`, deslocando offsets sobreviventes pelo delta acumulado e
/// reescaneando apenas os trechos recém-inseridos.
fn update_secret_word_hits(
    hits: &mut Vec<(usize, usize)>,
    new_text: &str,
    replacements: &[(usize, usize, usize, usize)],
) {
    if replacements.is_empty() {
        return;
    }
    let mut updated = Vec::with_capacity(hits.len());
    let mut hit_idx = 0usize;
    let mut delta: isize = 0;

    for &(orig_start, orig_end, new_start, new_end) in replacements {
        let mut rep_scan_from = new_start;
        while hit_idx < hits.len() && hits[hit_idx].0 < orig_start {
            let (hs, he) = hits[hit_idx];
            let shifted_s = (hs as isize + delta) as usize;
            let shifted_e = (he as isize + delta) as usize;
            updated.push((shifted_s, shifted_e));
            if he > orig_start {
                rep_scan_from = rep_scan_from.max(shifted_e);
            }
            hit_idx += 1;
        }
        while hit_idx < hits.len() && hits[hit_idx].0 < orig_end {
            hit_idx += 1;
        }
        if rep_scan_from < new_end {
            for m in CONTEXTUAL_KEYWORD_AC.find_iter(&new_text[rep_scan_from..new_end]) {
                if !is_non_secret_word_pattern(m.pattern().as_usize()) {
                    updated.push((rep_scan_from + m.start(), rep_scan_from + m.end()));
                }
            }
        }
        delta = new_end as isize - orig_end as isize;
    }

    while hit_idx < hits.len() {
        let (hs, he) = hits[hit_idx];
        updated.push((
            (hs as isize + delta) as usize,
            (he as isize + delta) as usize,
        ));
        hit_idx += 1;
    }

    *hits = updated;
}

/// Ancora buscas de identificadores contendo `SECRET_WORD` nos hits pré-calculados de
/// `CONTEXTUAL_KEYWORD_AC`, evitando varreduras não-ancoradas sobre o buffer inteiro.
/// Atualiza `hits` incrementalmente quando `update_hits` é verdadeiro e houve substituição.
fn sub_secret_ident_hits<'a>(
    suffix: &Regex,
    suffix_may_match: fn(&[u8], usize) -> bool,
    hits: &mut Vec<(usize, usize)>,
    text: Cow<'a, str>,
    update_hits: bool,
    mut f: impl FnMut(&str, &Captures<'_>) -> Option<String>,
) -> Cow<'a, str> {
    let s: &str = text.as_ref();
    let bytes = s.as_bytes();
    let mut out: Option<String> = None;
    let mut replacements: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut last = 0usize;
    let mut scan_pos = 0usize;
    let mut last_tested: Option<(usize, usize)> = None;

    for &(hit_start, hit_end) in hits.iter() {
        if hit_start < scan_pos {
            continue;
        }
        let min_start = hit_start.saturating_sub(MAX_SECRET_NAME_PAD);
        let mut ident_start = hit_start;
        while ident_start > min_start && is_ascii_ident_byte(bytes[ident_start - 1]) {
            ident_start -= 1;
        }
        if ident_start > 0 && is_ascii_ident_byte(bytes[ident_start - 1]) {
            continue;
        }
        let max_end = (hit_end + MAX_SECRET_NAME_PAD).min(bytes.len());
        let mut ident_end = hit_end;
        while ident_end < max_end && is_ascii_ident_byte(bytes[ident_end]) {
            ident_end += 1;
        }
        if ident_end < bytes.len() && is_ascii_ident_byte(bytes[ident_end]) {
            continue;
        }
        if ident_start < scan_pos || last_tested == Some((ident_start, ident_end)) {
            continue;
        }
        if !suffix_may_match(bytes, ident_end) {
            continue;
        }
        if !is_word_boundary_before(s, ident_start) {
            continue;
        }
        last_tested = Some((ident_start, ident_end));

        let Some(caps) = suffix.captures(&s[ident_end..]) else {
            continue;
        };
        let Some(suffix_m) = caps.get(0) else {
            continue;
        };
        let match_end = ident_end + suffix_m.end();
        scan_pos = match_end;

        let name = &s[ident_start..ident_end];
        if let Some(rep) = f(name, &caps) {
            let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
            buf.push_str(&s[last..ident_start]);
            let new_start = buf.len();
            buf.push_str(&rep);
            let new_end = buf.len();
            if update_hits {
                replacements.push((ident_start, match_end, new_start, new_end));
            }
            last = match_end;
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            if update_hits {
                update_secret_word_hits(hits, &buf, &replacements);
            }
            Cow::Owned(buf)
        }
        None => text,
    }
}

/// Ancora buscas de flags CLI (`-flag` / `--flag`) contendo `SECRET_WORD` nos hits pré-calculados
/// de `CONTEXTUAL_KEYWORD_AC`. Atualiza `hits` incrementalmente quando houve substituição.
fn sub_secret_flag_hits<'a>(
    hits: &mut Vec<(usize, usize)>,
    text: Cow<'a, str>,
    mut f: impl FnMut(&str, &str, &str) -> Option<String>,
) -> Cow<'a, str> {
    let s: &str = text.as_ref();
    let bytes = s.as_bytes();
    let mut out: Option<String> = None;
    let mut replacements: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut last = 0usize;
    let mut scan_pos = 0usize;
    let mut last_tested: Option<(usize, usize)> = None;

    for &(hit_start, hit_end) in hits.iter() {
        if hit_start < scan_pos {
            continue;
        }
        let min_start = hit_start.saturating_sub(MAX_SECRET_NAME_PAD + 2);
        let mut run_start = hit_start;
        while run_start > min_start && is_ascii_flag_byte(bytes[run_start - 1]) {
            run_start -= 1;
        }
        if run_start > 0 && is_ascii_flag_byte(bytes[run_start - 1]) {
            continue;
        }
        if bytes[run_start] != b'-' {
            continue;
        }
        let leading_dashes = if s[run_start..].starts_with("--") {
            2
        } else {
            1
        };
        if hit_start - (run_start + leading_dashes) > MAX_SECRET_NAME_PAD {
            continue;
        }
        let max_end = (hit_end + MAX_SECRET_NAME_PAD).min(bytes.len());
        let mut run_end = hit_end;
        while run_end < max_end && is_ascii_flag_byte(bytes[run_end]) {
            run_end += 1;
        }
        if run_end < bytes.len() && is_ascii_flag_byte(bytes[run_end]) {
            continue;
        }
        let match_start = if run_start == 0 {
            0
        } else {
            let Some(prev) = s[..run_start].chars().next_back() else {
                continue;
            };
            if !prev.is_whitespace() {
                continue;
            }
            run_start - prev.len_utf8()
        };
        if match_start < scan_pos || last_tested == Some((run_start, run_end)) {
            continue;
        }
        if !matches!(bytes.get(run_end), Some(b' ' | b'\t')) {
            continue;
        }
        last_tested = Some((run_start, run_end));

        let Some(caps) = SECRET_FLAG_SUFFIX.captures(&s[run_end..]) else {
            continue;
        };
        let Some(suffix_m) = caps.get(0) else {
            continue;
        };
        let Some(ws_after_flag) = caps.get(1) else {
            continue;
        };
        let value = group(&caps, 2);
        let match_end = run_end + suffix_m.end();
        scan_pos = match_end;

        let leading_ws = &s[match_start..run_start];
        let flag = &s[run_start..run_end + ws_after_flag.end()];
        if let Some(rep) = f(leading_ws, flag, value) {
            let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
            buf.push_str(&s[last..match_start]);
            let new_start = buf.len();
            buf.push_str(&rep);
            let new_end = buf.len();
            replacements.push((match_start, match_end, new_start, new_end));
            last = match_end;
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            update_secret_word_hits(hits, &buf, &replacements);
            Cow::Owned(buf)
        }
        None => text,
    }
}

fn mask_formats<'a>(
    mut out: Cow<'a, str>,
    tracker: &mut Tracker,
    format_mask: u32,
) -> Cow<'a, str> {
    if (format_mask & (1u32 << PRIVATE_KEY_BIT)) != 0 {
        if out.contains("-----BEGIN ") {
            out = sub_key_block_anchored(out, tracker);
        }
        out = mask_key_tails_cow(out, tracker);
    }
    let mut mask = format_mask & SECRET_FORMAT_MASK;
    while mask != 0 {
        let idx = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        let pattern = &SECRET_PATTERNS[idx];
        let (_, kind, check_boundary) = SECRET_PATTERN_SPECS[idx];
        if check_boundary {
            out = sub(pattern, out, |s, c| {
                let m = c.get(0)?;
                // Nos padrões com fronteira, o grupo 1 é o caractere que segue o segredo.
                let after = group(c, 1);
                let secret = &m.as_str()[..m.len() - after.len()];
                let token = match preceding_var_name(s, m.start()) {
                    Some(var_name) => tracker.mask(secret, var_name, true),
                    None => tracker.mask(secret, kind, false),
                };
                Some(token + after)
            });
        } else {
            out = sub_find(pattern, out, |s, m| {
                let secret = m.as_str();
                let token = match preceding_var_name(s, m.start()) {
                    Some(var_name) => tracker.mask(secret, var_name, true),
                    None => tracker.mask(secret, kind, false),
                };
                Some(token)
            });
        }
    }
    out
}

fn mask_key_tails_cow<'a>(text: Cow<'a, str>, tracker: &mut Tracker) -> Cow<'a, str> {
    if !text.contains("PRIVATE KEY-----") || !text.contains("-----END ") {
        return text;
    }
    let has_end = text
        .split('\n')
        .skip(1)
        .any(|l| l.contains("-----END ") && KEY_END.is_match(l));
    if !has_end {
        return text;
    }
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let mut i = 1;
    while i < lines.len() {
        if lines[i].contains("-----END ") && KEY_END.is_match(&lines[i]) {
            let mut start = i;
            while start > 0 && KEY_LINE.is_match(&lines[start - 1]) {
                start -= 1;
            }
            lines[start] = tracker.mask("", "PRIVATE_KEY", false);
            for line in lines.iter_mut().take(i + 1).skip(start + 1) {
                line.clear();
            }
        }
        i += 1;
    }
    Cow::Owned(lines.join("\n"))
}

/// Mascara o "rabo" de uma chave privada cujo cabeçalho foi cortado
/// (por exemplo, linhas de contexto de um diff).
pub fn mask_key_tails(text: &str) -> String {
    mask_key_tails_counted(text).0
}

pub fn mask_key_tails_counted(text: &str) -> (String, usize) {
    let mut tracker = Tracker::new(false);
    let out = mask_key_tails_cow(Cow::Borrowed(text), &mut tracker);
    (out.into_owned(), tracker.count)
}

/// Regras contextuais (usadas em `redact_secrets` e na segunda fase de arquivos de config).
fn mask_contextual_secrets<'a>(
    mut out: Cow<'a, str>,
    tracker: &mut Tracker,
    precomputed_scan: Option<KeywordScan>,
) -> Cow<'a, str> {
    let before_count = tracker.count;
    out = sub_url_password_anchored(out, tracker);
    if out.contains("Bearer") {
        out = sub(&BEARER, out, |_, c| {
            let value = group(c, 2);
            (!is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "BEARER_TOKEN", false);
                format!("{}{token}", group(c, 1))
            })
        });
    }
    let scan = match precomputed_scan {
        Some(s) if tracker.count == before_count => s,
        _ => scan_contextual_keywords(&out),
    };
    let before_mid = tracker.count;
    if !scan.auth_header_hits.is_empty() {
        out = sub_anchored_keyword_suffix(
            &AUTH_HEADER_SUFFIX,
            &scan.auth_header_hits,
            out,
            |kw, sep, value| {
                (!is_already_redacted(value)).then(|| {
                    let token = tracker.mask(value, "AUTH_HEADER", false);
                    format!("{kw}{sep}{token}")
                })
            },
        );
    }
    if !scan.account_key_hits.is_empty() {
        let acct_hits = if tracker.count == before_mid {
            Cow::Borrowed(scan.account_key_hits.as_slice())
        } else {
            Cow::Owned(
                CONTEXTUAL_KEYWORD_AC
                    .find_iter(out.as_ref())
                    .filter(|m| m.pattern().as_usize() == ACCOUNT_KEY_PAT_IDX)
                    .map(|m| (m.start(), m.end()))
                    .collect(),
            )
        };
        out =
            sub_anchored_keyword_suffix(&ACCOUNT_KEY_SUFFIX, &acct_hits, out, |kw, sep, value| {
                (!is_already_redacted(value)).then(|| {
                    let token = tracker.mask(value, "ACCOUNT_KEY", true);
                    format!("{kw}{sep}{token}")
                })
            });
    }
    out = sub_user_flag_anchored(out, tracker);
    let mut hits = if tracker.count == before_mid {
        scan.secret_word_hits
    } else {
        scan_secret_word_hits(&out)
    };
    if !hits.is_empty() {
        out = sub_secret_flag_hits(&mut hits, out, |leading_ws, flag, value| {
            let bare = value.trim_matches(|ch| ch == '"' || ch == '\'');
            (!is_count(flag.trim_end(), bare) && !is_already_redacted(bare)).then(|| {
                let label = flag.trim().trim_start_matches('-');
                let token = tracker.mask(bare, label, true);
                format!("{leading_ws}{flag}{token}")
            })
        });
        out = sub_secret_ident_hits(
            &SECRET_QUOTED_SUFFIX,
            can_start_quoted_suffix,
            &mut hits,
            out,
            true,
            |name, c| {
                let (value, quote) = match c.get(2) {
                    Some(m) => (m.as_str(), '"'),
                    None => (group(c, 3), '\''),
                };
                (!is_count(name, value) && !is_exact_marker(value)).then(|| {
                    let token = tracker.mask(value, name, true);
                    format!("{name}{}{quote}{token}{quote}", group(c, 1))
                })
            },
        );
        out = sub_secret_ident_hits(
            &SECRET_ASSIGNMENT_SUFFIX,
            can_start_assignment_suffix,
            &mut hits,
            out,
            false,
            |name, c| {
                let value = group(c, 2);
                // Valores que são chamadas de função (`readPassword()`) são código, não segredo.
                (!is_count(name, value) && !is_already_redacted(value) && !value.contains('('))
                    .then(|| {
                        let token = tracker.mask(value, name, true);
                        format!("{name}{}{token}", group(c, 1))
                    })
            },
        );
    }
    out
}

fn redact_secrets_cow<'a>(text: &'a str, tracker: &mut Tracker) -> Cow<'a, str> {
    let mut out = Cow::Borrowed(text);
    let format_mask = scan_format_mask(&out);
    if (format_mask & (1u32 << DASHED_PREFIX_BIT)) != 0 {
        out = sub_find(&DASHED_KEY, out, |s, m| {
            if let Some(var_name) = preceding_var_name(s, m.start()) {
                Some(tracker.mask(m.as_str(), var_name, true))
            } else {
                Some(tracker.mask(m.as_str(), "API_KEY", false))
            }
        });
    }
    out = mask_formats(out, tracker, format_mask);
    mask_contextual_secrets(out, tracker, None)
}

/// `-sk-…` precedido de nome (`my-sk-card`, `--rk-colors-…`) é identificador, não chave.
fn continues_name(text: &str, offset: usize) -> bool {
    let mut before = text[..offset].chars().rev();
    let Some(prev) = before.next() else {
        return false;
    };
    let earlier = before.next();
    if prev == '-' && earlier != Some('\n') && earlier != Some(':') {
        return true;
    }
    prev.is_alphanumeric() || prev == '_'
}

fn redact_code_cow<'a>(text: &'a str, tracker: &mut Tracker) -> Cow<'a, str> {
    redact_code_cow_with_scan(text, tracker, false).0
}

fn redact_code_cow_with_scan<'a>(
    text: &'a str,
    tracker: &mut Tracker,
    keep_scan: bool,
) -> (Cow<'a, str>, KeywordScan, bool) {
    let mut out = Cow::Borrowed(text);
    let format_mask = scan_format_mask(&out);
    let had_dashed = (format_mask & (1u32 << DASHED_PREFIX_BIT)) != 0;
    if had_dashed {
        out = sub_find(&DASHED_KEY, out, |s, m| {
            let has_digit = m.as_str().chars().any(|ch| ch.is_ascii_digit());
            if !(has_digit && !continues_name(s, m.start())) {
                return None;
            }
            if let Some(var_name) = preceding_var_name(s, m.start()) {
                Some(tracker.mask(m.as_str(), var_name, true))
            } else {
                Some(tracker.mask(m.as_str(), "API_KEY", false))
            }
        });
    }
    out = mask_formats(out, tracker, format_mask);
    let mut scan = scan_contextual_keywords(&out);
    if scan.secret_word_hits.is_empty() {
        return (out, scan, had_dashed);
    }
    out = sub_secret_ident_hits(
        &SECRET_LITERAL_SUFFIX,
        can_start_literal_suffix,
        &mut scan.secret_word_hits,
        out,
        keep_scan,
        |name, c| {
            let (value, quote) = if let Some(m) = c.get(2) {
                (m.as_str(), '"')
            } else if let Some(m) = c.get(3) {
                (m.as_str(), '\'')
            } else {
                let m = c.get(4)?;
                (m.as_str(), '`')
            };
            let plausible = value.chars().any(|ch| ch.is_ascii_alphabetic())
                && value.chars().any(|ch| ch.is_ascii_digit())
                && !PLAIN_URL.is_match(value);
            plausible.then(|| {
                let given = group(c, 1);
                let label = name
                    .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
                    .find(|part| !part.is_empty())
                    .unwrap_or("SECRET");
                let token = tracker.mask(value, label, true);
                format!("{name}{given}{quote}{token}{quote}")
            })
        },
    );
    (out, scan, had_dashed)
}

fn redact_file_cow<'a>(path: &str, text: &'a str, tracker: &mut Tracker) -> Cow<'a, str> {
    redact_code_and_config_cow(text, is_config_file(path), tracker)
}

fn redact_code_and_config_cow<'a>(
    text: &'a str,
    config: bool,
    tracker: &mut Tracker,
) -> Cow<'a, str> {
    let (mut out, scan, had_dashed) = redact_code_cow_with_scan(text, tracker, config);
    if config {
        let mut scan = Some(scan);
        // Evita reexecutar `mask_formats` (KEY_BLOCK, mask_key_tails, SECRET_PATTERNS) em configs:
        // apenas `DASHED_KEY` irrestrito e as regras contextuais precisam rodar.
        if had_dashed {
            let before_count = tracker.count;
            out = sub_find(&DASHED_KEY, out, |s, m| {
                if let Some(var_name) = preceding_var_name(s, m.start()) {
                    Some(tracker.mask(m.as_str(), var_name, true))
                } else {
                    Some(tracker.mask(m.as_str(), "API_KEY", false))
                }
            });
            if tracker.count != before_count {
                scan = None;
            }
        }
        out = mask_contextual_secrets(out, tracker, scan);
    }
    out
}

// ---------------------------------------------------------------------------
// API pública
// ---------------------------------------------------------------------------

/// Para saída de terminal, logs, linhas de comando e arquivos de configuração.
pub fn redact_secrets(text: &str) -> String {
    redact_secrets_counted(text).0
}

pub fn redact_secrets_counted(text: &str) -> (String, usize) {
    let mut tracker = Tracker::new(false);
    let out = redact_secrets_cow(text, &mut tracker);
    (out.into_owned(), tracker.count)
}

/// Verifica se o texto parece conter um segredo sem alocar `String` quando nada é mascarado.
pub fn contains_secret(text: &str) -> bool {
    let mut tracker = Tracker::new(false);
    let _ = redact_secrets_cow(text, &mut tracker);
    tracker.count > 0
}

/// Como [`redact_secrets_counted`], mas com placeholders tipados `[REDACTED_*]` e metadados.
pub fn redact_secrets_detailed(text: &str) -> RedactionReport {
    let mut tracker = Tracker::new(true);
    let out = redact_secrets_cow(text, &mut tracker);
    RedactionReport {
        text: out.into_owned(),
        count: tracker.count,
        entries: tracker.entries,
    }
}

/// Como [`redact_secrets_counted`], mantendo `[redacted]` no texto e devolvendo entradas nomeadas.
pub fn redact_secrets_with_entries(text: &str) -> RedactionReport {
    let mut tracker = Tracker::new(false);
    let out = redact_secrets_cow(text, &mut tracker);
    RedactionReport {
        text: out.into_owned(),
        count: tracker.count,
        entries: tracker.entries,
    }
}

/// Para código-fonte: bem mais conservadora, para não destruir identificadores.
/// Mantém `[redacted]` no texto e devolve entradas nomeadas.
pub fn redact_code_with_entries(text: &str) -> RedactionReport {
    let mut tracker = Tracker::new(false);
    let out = redact_code_cow(text, &mut tracker);
    RedactionReport {
        text: out.into_owned(),
        count: tracker.count,
        entries: tracker.entries,
    }
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn is_config_file(path: &str) -> bool {
    let name = basename(path);
    CONFIG_ENDING.is_match(name) || CONFIG_NAME.is_match(name)
}

/// Escolhe a máscara pelo tipo do arquivo: código recebe a máscara conservadora;
/// arquivos de configuração recebem também `redact_secrets`.
pub fn redact_file_counted(path: &str, text: &str) -> (String, usize) {
    let mut tracker = Tracker::new(false);
    let out = redact_file_cow(path, text, &mut tracker);
    (out.into_owned(), tracker.count)
}

/// Máscara para anexos de texto: só código-fonte reconhecido fica com a máscara conservadora;
/// o resto (`.txt`, `.log`, `.json`, sem extensão…) também recebe as regras de configuração.
pub fn redact_attachment_detailed(name: &str, text: &str) -> RedactionReport {
    let mut tracker = Tracker::new(true);
    let config = is_config_file(name) || !SOURCE_ENDING.is_match(basename(name));
    let out = redact_code_and_config_cow(text, config, &mut tracker);
    RedactionReport {
        text: out.into_owned(),
        count: tracker.count,
        entries: tracker.entries,
    }
}

/// Como [`redact_file_counted`], mantendo `[redacted]` no texto e devolvendo entradas nomeadas.
pub fn redact_file_with_entries(path: &str, text: &str) -> RedactionReport {
    let mut tracker = Tracker::new(false);
    let out = redact_file_cow(path, text, &mut tracker);
    RedactionReport {
        text: out.into_owned(),
        count: tracker.count,
        entries: tracker.entries,
    }
}

/// Verifica se o texto contém alguma marca de segredo já mascarado (`[redacted]` ou `[REDACTED_*]`).
pub fn contains_redaction_marker(text: &str) -> bool {
    text.contains(REDACTED) || text.contains("[REDACTED_")
}

#[cfg(test)]
mod zero_copy_tests {
    use super::*;

    fn redact_code_detailed(text: &str) -> RedactionReport {
        let mut tracker = Tracker::new(true);
        let out = redact_code_cow(text, &mut tracker);
        RedactionReport {
            text: out.into_owned(),
            count: tracker.count,
            entries: tracker.entries,
        }
    }

    fn redact_code_counted(text: &str) -> (String, usize) {
        let mut tracker = Tracker::new(false);
        let out = redact_code_cow(text, &mut tracker);
        (out.into_owned(), tracker.count)
    }

    #[test]
    fn clean_inputs_borrow_without_allocating() {
        let clean = "fn main() { println!(\"hello world\"); }";
        let mut t1 = Tracker::new(false);
        assert!(matches!(redact_code_cow(clean, &mut t1), Cow::Borrowed(_)));
        assert_eq!(t1.count, 0);

        let mut t2 = Tracker::new(false);
        assert!(matches!(
            redact_secrets_cow(clean, &mut t2),
            Cow::Borrowed(_)
        ));
        assert_eq!(t2.count, 0);

        let mut t3 = Tracker::new(false);
        assert!(matches!(
            redact_file_cow("config.toml", clean, &mut t3),
            Cow::Borrowed(_)
        ));
        assert_eq!(t3.count, 0);

        // Pattern matches, but callback rejects -> still borrows without allocating.
        let count_line = "max_tokens: 200000\nconst password = readPassword()\n";
        let mut t4 = Tracker::new(false);
        assert!(matches!(
            redact_secrets_cow(count_line, &mut t4),
            Cow::Borrowed(_)
        ));
        assert_eq!(t4.count, 0);

        // Contains marker on line 0 only, no KEY_END on subsequent lines -> borrows.
        let header_only = "-----BEGIN PRIVATE KEY-----";
        let mut t5 = Tracker::new(false);
        assert!(matches!(
            mask_key_tails_cow(Cow::Borrowed(header_only), &mut t5),
            Cow::Borrowed(_)
        ));
        assert_eq!(t5.count, 0);
    }

    #[test]
    fn config_file_redacts_formats_and_contextual_rules_once() {
        let input = "\
OPENAI_API_KEY=sk-abcdefghijklmnopqrstuvwxyz123456
GITHUB_TOKEN=ghp_abcdefghijklmnopqrstuvwxyz0123
DB_PASSWORD=plain-value-pw-2026
const apiKey = \"a1b2c3d4e5f6g7h8\";
-----BEGIN RSA PRIVATE KEY-----
MIIEowIBAAKCAQEA
-----END RSA PRIVATE KEY-----
";
        let (out, n) = redact_file_counted("deploy/app.yml", input);
        assert_eq!(n, 5, "{out}");
        assert!(out.contains("OPENAI_API_KEY=[redacted]"));
        assert!(out.contains("GITHUB_TOKEN=[redacted]"));
        assert!(out.contains("DB_PASSWORD=[redacted]"));
        assert!(out.contains("const apiKey = \"[redacted]\";"));
        assert!(!out.contains("MIIEowIBAAKCAQEA"));
        assert_eq!(out.matches('\n').count(), input.matches('\n').count());
    }

    #[test]
    fn prefilters_match_all_secret_patterns_and_contextual_rules() {
        assert_eq!(SECRET_PATTERNS.len(), SECRET_PATTERNS_SET.len());
        let samples = [
            concat!("sk_live_", "1234567890abcdef"),
            concat!("ghp_", "1234567890abcdefghij"),
            concat!("github_pat_", "1234567890abcdefghij"),
            concat!("glpat-", "1234567890abcdefghij"),
            concat!("npm_", "1234567890abcdefghijklmnopqrstuvwxyz"),
            concat!("AIza", "SyA12345678901234567890123456789012"),
            concat!("AKIA", "IOSFODNN7EXAMPLE"),
            concat!("xoxb-", "1234567890-abcdef"),
            concat!(
                "eyJ",
                "hbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnop"
            ),
            concat!("hf_", "1234567890abcdefghijklmnopqrstuvwxyz"),
            concat!("xai-", "1234567890abcdefghijklmnopqrstuvwxyz"),
            concat!("gsk_", "1234567890abcdefghijklmnopqrstuvwxyz"),
            concat!(
                "SG.",
                "1234567890123456789012.",
                "1234567890123456789012345678901234567890123"
            ),
            concat!("whsec_", "123456789012345678901234"),
            concat!(
                "dop_v1_",
                "0123456789abcdef0123456789abcdef",
                "0123456789abcdef0123456789abcdef"
            ),
            concat!("123456789:", "AA123456789012345678901234567890123"),
            concat!(
                "hooks.slack.com/",
                "services/T00000000/B00000000/XXXXXXXXXXXXXXXXXXXX"
            ),
        ];
        for sample in samples {
            let (out, n) = redact_secrets_counted(sample);
            assert_eq!(n, 1, "failed to redact {sample}: {out}");
            assert_eq!(out, REDACTED, "unexpected output for {sample}");
            assert!(contains_secret(sample), "contains_secret missed {sample}");
        }
        assert!(!contains_secret("normal text without any credentials"));
    }

    /// Referência não-ancorada equivalente aos regexes originais com `{0,80}` para provar
    /// equivalência byte-a-byte em casos de borda.
    fn baseline_redact_contextual_and_literal(input: &str, code_only: bool) -> RedactionReport {
        let secret_name = format!("[A-Za-z0-9_]{{0,80}}{SECRET_WORD}[A-Za-z0-9_]{{0,80}}");
        let secret_flag = re_i(&format!(
            r#"(^|\s)(--?[A-Za-z0-9_-]{{0,80}}{SECRET_WORD}[A-Za-z0-9_-]{{0,80}}[ \t]+)("[^"\n]{{6,}}"|'[^'\n]{{6,}}'|[^\s-]\S{{5,}})"#
        ));
        let secret_quoted = re_i(&format!(
            r#"\b({secret_name})(["']?\s*[:=]\s*)(?:"([^"\n]{{6,}})"|'([^'\n]{{6,}})')"#
        ));
        let secret_assignment = re_i(&format!(
            r#"\b({secret_name})(["']?\s*[:=]\s*["']?)([^\s"',;]{{6,}})"#
        ));
        let secret_literal = re_i(&format!(
            r#"\b({secret_name}{GIVEN})(?:"([^"'`\s]{{12,}})"|'([^"'`\s]{{12,}})'|`([^"'`\s]{{12,}})`)"#
        ));

        let mut tracker = Tracker::new(true);
        let mut out = Cow::Borrowed(input);
        if code_only {
            out = sub(&secret_literal, out, |_, c| {
                let (value, quote) = if let Some(m) = c.get(2) {
                    (m.as_str(), '"')
                } else if let Some(m) = c.get(3) {
                    (m.as_str(), '\'')
                } else {
                    let m = c.get(4)?;
                    (m.as_str(), '`')
                };
                let plausible = value.chars().any(|ch| ch.is_ascii_alphabetic())
                    && value.chars().any(|ch| ch.is_ascii_digit())
                    && !PLAIN_URL.is_match(value);
                plausible.then(|| {
                    let prefix = group(c, 1);
                    let label = prefix
                        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
                        .find(|part| !part.is_empty())
                        .unwrap_or("SECRET");
                    let token = tracker.mask(value, label, true);
                    format!("{prefix}{quote}{token}{quote}")
                })
            });
        } else {
            out = sub(&secret_flag, out, |_, c| {
                let flag = group(c, 2);
                let value = group(c, 3);
                let bare = value.trim_matches(|ch| ch == '"' || ch == '\'');
                (!is_count(flag.trim_end(), bare) && !is_already_redacted(bare)).then(|| {
                    let label = flag.trim().trim_start_matches('-');
                    let token = tracker.mask(bare, label, true);
                    format!("{}{flag}{token}", group(c, 1))
                })
            });
            out = sub(&secret_quoted, out, |_, c| {
                let name = group(c, 1);
                let (value, quote) = match c.get(3) {
                    Some(m) => (m.as_str(), '"'),
                    None => (group(c, 4), '\''),
                };
                (!is_count(name, value) && !is_exact_marker(value)).then(|| {
                    let token = tracker.mask(value, name, true);
                    format!("{name}{}{quote}{token}{quote}", group(c, 2))
                })
            });
            out = sub(&secret_assignment, out, |_, c| {
                let name = group(c, 1);
                let value = group(c, 3);
                (!is_count(name, value) && !is_already_redacted(value) && !value.contains('('))
                    .then(|| {
                        let token = tracker.mask(value, name, true);
                        format!("{name}{}{token}", group(c, 2))
                    })
            });
        }
        RedactionReport {
            text: out.into_owned(),
            count: tracker.count,
            entries: tracker.entries,
        }
    }

    #[test]
    fn anchored_scan_matches_baseline_across_edge_cases() {
        let pad80 = "a".repeat(80);
        let pad81 = "a".repeat(81);
        let cases = [
            // Single-line secrets: flags, quoted, assignments, hyphenated keywords
            "--token supersecret123 --api-key 'my_val_987654'\n".to_string(),
            "-secret \"quoted_val_123\" -x-api-key plainval123\n".to_string(),
            "x-api-key = \"supersecret123\"\nmy_api-key_val = plainsecret1\n".to_string(),
            // Multiline assignments spanning newline before `=` or `:`
            "my_secret_key\n  = \"supersecret123\"\nother_token\n:\n  plainvalue99\n".to_string(),
            "const api_token\n  : String = \"abc123def456\"\n".to_string(),
            "env[\"secret_val\"]\n  || `xyz987uvw654`\n".to_string(),
            // Multi-keyword identifiers (deduplication + hyphen boundary)
            "my_token_secret = \"supersecret123\"\n".to_string(),
            "my_token_secret_password = plainsecret99\n".to_string(),
            format!("{pad81}_api-key_token = \"supersecret123\"\n"),
            format!("--{pad80}token_{pad80} secretval123\n"),
            // Exact 80-byte and 81-byte boundaries (identifiers & flags)
            format!("{pad80}token = \"supersecret123\"\n"),
            format!("{pad81}token = \"supersecret123\"\n"),
            format!("token{pad80} = \"supersecret123\"\n"),
            format!("token{pad81} = \"supersecret123\"\n"),
            format!("--{pad80}secret value123456\n"),
            format!("--{pad81}secret value123456\n"),
            format!("-{pad80}secret value123456\n"),
            format!("-{pad81}secret value123456\n"),
            format!("--secret{pad80} value123456\n"),
            format!("--secret{pad81} value123456\n"),
            // Non-ASCII word boundary rejection & non-ASCII whitespace before flag
            "çtoken = \"supersecret123\"\n".to_string(),
            "foo\u{00A0}--token supersecret123\n".to_string(),
            // Code literal patterns (`:=`, `=>`, `??`, `or`, backtick, function call rejection)
            "api_token := \"abc123def456\"\nsecret_key => 'xyz789uvw012'\n".to_string(),
            "const password = readPassword()\nmax_tokens: 200000\n".to_string(),
            "token_val or `abc123def456`\npassword_val ?? \"qwe123rty456\"\n".to_string(),
        ];

        for input in &cases {
            let expected_secrets = baseline_redact_contextual_and_literal(input, false);
            let actual_secrets = redact_secrets_detailed(input);
            assert_eq!(
                actual_secrets, expected_secrets,
                "redact_secrets_detailed mismatch for:\n{input}"
            );
            assert_eq!(
                actual_secrets.text.matches('\n').count(),
                input.matches('\n').count(),
                "newline count mismatch (secrets) for:\n{input}"
            );

            let expected_code = baseline_redact_contextual_and_literal(input, true);
            let actual_code = redact_code_detailed(input);
            assert_eq!(
                actual_code, expected_code,
                "redact_code_detailed mismatch for:\n{input}"
            );
            assert_eq!(
                actual_code.text.matches('\n').count(),
                input.matches('\n').count(),
                "newline count mismatch (code) for:\n{input}"
            );
        }
    }

    /// Pipeline de referência totalmente não-ancorado e sem prefiltros Aho-Corasick para
    /// validação diferencial de equivalência byte-a-byte em entradas multi-match e tipadas.
    fn baseline_redact_secrets_unanchored(input: &str, typed: bool) -> RedactionReport {
        let key_block =
            re(r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)");
        let url_password = re_i(r"\b([a-z][a-z0-9+.-]{1,20}://[^\s:@/]*:)([^\s@/]+)@");
        let auth_header = re_i(
            r#"\b(authorization["']?[ \t]*[:=][ \t]*["']?(?:[A-Za-z]+[ \t]+)?)([^\s"',;]{6,})"#,
        );
        let account_key = re_i(r#"\b(AccountKey[ \t]*=[ \t]*)([^\s"',;]{6,})"#);
        let user_flag = re(r#"((?:^|\s)(?:-u|--user|--proxy-user)[ =]+["']?[^\s:"']+:)([^\s"']+)"#);
        let secret_name = format!("[A-Za-z0-9_]{{0,80}}{SECRET_WORD}[A-Za-z0-9_]{{0,80}}");
        let secret_flag = re_i(&format!(
            r#"(^|\s)(--?[A-Za-z0-9_-]{{0,80}}{SECRET_WORD}[A-Za-z0-9_-]{{0,80}}[ \t]+)("[^"\n]{{6,}}"|'[^'\n]{{6,}}'|[^\s-]\S{{5,}})"#
        ));
        let secret_quoted = re_i(&format!(
            r#"\b({secret_name})(["']?\s*[:=]\s*)(?:"([^"\n]{{6,}})"|'([^'\n]{{6,}})')"#
        ));
        let secret_assignment = re_i(&format!(
            r#"\b({secret_name})(["']?\s*[:=]\s*["']?)([^\s"',;]{{6,}})"#
        ));

        let mut tracker = Tracker::new(typed);
        let mut out = Cow::Borrowed(input);
        out = sub(&DASHED_KEY, out, |s, c| {
            let m = c.get(0)?;
            if let Some(var_name) = preceding_var_name(s, m.start()) {
                Some(tracker.mask(m.as_str(), var_name, true))
            } else {
                Some(tracker.mask(m.as_str(), "API_KEY", false))
            }
        });
        out = sub(&key_block, out, |_, c| {
            Some(tracker.mask(group(c, 0), "PRIVATE_KEY", false))
        });
        out = mask_key_tails_cow(out, &mut tracker);
        for (pattern, &(_, kind, check_boundary)) in
            SECRET_PATTERNS.iter().zip(SECRET_PATTERN_SPECS)
        {
            out = sub(pattern, out, |s, c| {
                let m = c.get(0)?;
                let after = if check_boundary { group(c, 1) } else { "" };
                let secret = &m.as_str()[..m.len() - after.len()];
                let token = match preceding_var_name(s, m.start()) {
                    Some(var_name) => tracker.mask(secret, var_name, true),
                    None => tracker.mask(secret, kind, false),
                };
                Some(token + after)
            });
        }
        out = sub(&url_password, out, |_, c| {
            let value = group(c, 2);
            (!is_exact_marker(value)).then(|| {
                let token = tracker.mask(value, "URL_PASSWORD", false);
                format!("{}{token}@", group(c, 1))
            })
        });
        out = sub(&BEARER, out, |_, c| {
            let value = group(c, 2);
            (!is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "BEARER_TOKEN", false);
                format!("{}{token}", group(c, 1))
            })
        });
        out = sub(&auth_header, out, |_, c| {
            let value = group(c, 2);
            (!is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "AUTH_HEADER", false);
                format!("{}{token}", group(c, 1))
            })
        });
        out = sub(&account_key, out, |_, c| {
            let value = group(c, 2);
            (!is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "ACCOUNT_KEY", true);
                format!("{}{token}", group(c, 1))
            })
        });
        out = sub(&user_flag, out, |_, c| {
            let value = group(c, 2);
            let numeric = !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit());
            (!numeric && !is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "USER_PASSWORD", false);
                format!("{}{token}", group(c, 1))
            })
        });
        out = sub(&secret_flag, out, |_, c| {
            let flag = group(c, 2);
            let value = group(c, 3);
            let bare = value.trim_matches(|ch| ch == '"' || ch == '\'');
            (!is_count(flag.trim_end(), bare) && !is_already_redacted(bare)).then(|| {
                let label = flag.trim().trim_start_matches('-');
                let token = tracker.mask(bare, label, true);
                format!("{}{flag}{token}", group(c, 1))
            })
        });
        out = sub(&secret_quoted, out, |_, c| {
            let name = group(c, 1);
            let (value, quote) = match c.get(3) {
                Some(m) => (m.as_str(), '"'),
                None => (group(c, 4), '\''),
            };
            (!is_count(name, value) && !is_exact_marker(value)).then(|| {
                let token = tracker.mask(value, name, true);
                format!("{name}{}{quote}{token}{quote}", group(c, 2))
            })
        });
        out = sub(&secret_assignment, out, |_, c| {
            let name = group(c, 1);
            let value = group(c, 3);
            (!is_count(name, value) && !is_already_redacted(value) && !value.contains('(')).then(
                || {
                    let token = tracker.mask(value, name, true);
                    format!("{name}{}{token}", group(c, 2))
                },
            )
        });
        RedactionReport {
            text: out.into_owned(),
            count: tracker.count,
            entries: tracker.entries,
        }
    }

    #[test]
    fn prefiltered_pipeline_matches_unanchored_baseline_on_multimatch_and_typed_inputs() {
        let pad81 = "a".repeat(81);
        let stripe = concat!("sk_live_", "1234567890abcdef");
        let gh = concat!("ghp_", "1234567890abcdefghij");
        let gpat = concat!("github_pat_", "1234567890abcdefghij");
        let google = concat!("AIza", "SyA12345678901234567890123456789012");
        let telegram = concat!("123456789:", "AA123456789012345678901234567890123");
        let aws = concat!("AKIA", "IOSFODNN7EXAMPLE");
        let slack = concat!("xoxb-", "1234567890-abcdef");
        let dashed = concat!("sk-", "abcdefghijklmnopqrstuvwxyz123456");

        let cases = [
            // Multi-match combining formats, URL passwords, Bearer, Auth/AccountKey, user flags,
            // CLI secret flags, quoted & unquoted assignments, and a PEM private key block.
            format!(
                "\
OPENAI_API_KEY={dashed}
STRIPE_KEY={stripe}
GH={gh} {gpat}
AWS={aws} SLACK={slack}
-----BEGIN RSA PRIVATE KEY-----
MIIEowIBAAKCAQEAtestpayload
-----END RSA PRIVATE KEY-----
db=postgres://admin:s3cr3t:p@ss@db.internal:5432/app
curl -u admin:hunter2 --user=bob:p@ssword --proxy-user 'carol:myPass99' -u root:12345 https://example.com
Authorization: Basic dXNlcjpwYXNzMTIz
aCcOuNtKeY = abcdef123456
Bearer eyJhbGciOiJIUzI1NiJ9.payload123456
--api-token \"flag_secret_val\" --my-secret plain_flag_val
primary_token = \"first_secret_token_val\"
secondary_password = 'second_secret_val'
plain_secret = unquoted_secret_99
"
            ),
            // Overlapping format prefixes (`:AA` + `AIza`) and adjacent tokens.
            format!("foo:AA{google} {telegram} {google}\n"),
            // Multiple URL passwords, scheme edge cases, and already-redacted markers.
            "\
http://a:b@http://c:d@host
http://:emptyuserpass@host
http://user:@host
123https://u:p@host
foo+bar-1.0://u:p@host
aaaaaaaaaaaaaaaaaaaaaa://u:p@host
https://u:[redacted]@host
https://u:[REDACTED_URL_PASSWORD_1]@host
"
            .to_string(),
            // User flag edge cases (start-of-string, `=`, `==:pass`, non-ASCII whitespace).
            "-u admin:secretpass\nfoo\u{00A0}-u alice:p4ssw0rd\n-u ==:pass123\n--user -u bob:secret99\n"
                .to_string(),
            // Incremental hit updates with typed placeholders containing secret words & partial overlap.
            format!(
                "\
--token \"my_secret_password\" --password second_token_val
{pad81}_api-key_token = \"supersecret123\"
first_token = \"nested_secret_value\"
second_secret = plain_password_val
third_api_key = 'quoted_key_val_99'
fourth_credential = unquoted_cred_88
"
            ),
        ];

        for input in &cases {
            for typed in [false, true] {
                let expected = baseline_redact_secrets_unanchored(input, typed);
                let actual = if typed {
                    redact_secrets_detailed(input)
                } else {
                    redact_secrets_with_entries(input)
                };
                assert_eq!(
                    actual, expected,
                    "differential mismatch (typed={typed}) for:\n{input}"
                );
                assert_eq!(
                    actual.text.matches('\n').count(),
                    input.matches('\n').count(),
                    "newline count mismatch (typed={typed}) for:\n{input}"
                );
            }
        }
    }

    #[test]
    fn benchmark_regression_guards_and_corpus_latency() {
        // Guard against reintroducing full-buffer RegexSet.matches or unanchored `{0,80}` scans
        // in production code (everything before `#[cfg(test)]`).
        let src = include_str!("secrets.rs");
        let prod_src = src
            .split("#[cfg(test)]")
            .next()
            .expect("secrets.rs must contain #[cfg(test)]");
        assert!(
            !prod_src.contains("SECRET_PATTERNS_SET.matches("),
            "mask_formats must not call SECRET_PATTERNS_SET.matches"
        );
        assert!(
            !prod_src.contains("{0,80}"),
            "production code must not reintroduce unanchored {{0,80}} secret-name regexes"
        );

        // Collect all `.rs` files in `crates/promptlens-core/src` (~800 KB corpus).
        fn collect_rs(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            let mut entries: Vec<_> = std::fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            entries.sort();
            for path in entries {
                if path.is_dir() {
                    collect_rs(&path, out);
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let name = path.file_name().unwrap().to_string_lossy().into_owned();
                    let text = std::fs::read_to_string(&path).unwrap();
                    out.push((name, text));
                }
            }
        }

        let src_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect_rs(&src_dir, &mut files);
        let total_bytes: usize = files.iter().map(|(_, c)| c.len()).sum();
        assert!(
            total_bytes >= 500_000,
            "expected substantial corpus, got {total_bytes} bytes"
        );

        // Warmup LazyLock regexes.
        let _ = redact_file_with_entries("config.toml", &files[0].1);

        let budget_ms: f64 = if cfg!(debug_assertions) {
            1_500.0
        } else {
            15.0
        };

        type CorpusMode = (&'static str, fn(&[(String, String)]));
        let modes: [CorpusMode; 4] = [
            ("redact_secrets_counted", |fs| {
                for (_, c) in fs {
                    let (out, _) = redact_secrets_counted(c);
                    assert_eq!(out.matches('\n').count(), c.matches('\n').count());
                }
            }),
            ("redact_code_counted", |fs| {
                for (_, c) in fs {
                    let (out, _) = redact_code_counted(c);
                    assert_eq!(out.matches('\n').count(), c.matches('\n').count());
                }
            }),
            ("redact_file_with_entries (.rs)", |fs| {
                for (name, c) in fs {
                    let rep = redact_file_with_entries(name, c);
                    assert_eq!(rep.text.matches('\n').count(), c.matches('\n').count());
                }
            }),
            ("redact_file_with_entries (config.toml)", |fs| {
                for (_, c) in fs {
                    let rep = redact_file_with_entries("config.toml", c);
                    assert_eq!(rep.text.matches('\n').count(), c.matches('\n').count());
                }
            }),
        ];

        for (label, run) in modes {
            let mut samples = Vec::with_capacity(3);
            for _ in 0..3 {
                let t0 = std::time::Instant::now();
                run(&files);
                samples.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            samples.sort_by(|a, b| a.total_cmp(b));
            let median = samples[samples.len() / 2];
            assert!(
                median < budget_ms,
                "{label} median {median:.2} ms exceeded budget {budget_ms:.2} ms on {total_bytes} bytes"
            );
        }
    }
}
