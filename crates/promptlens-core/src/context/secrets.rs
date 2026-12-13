//! Máscara de segredos (port de `src/context/secrets.ts`).
//!
//! Toda substituição preserva a contagem de quebras de linha, para que os
//! números de linha dos trechos continuem corretos. Redija sempre ANTES de
//! truncar, para que um segredo cortado ao meio nunca fique parcialmente à vista.
//!
//! Cada função `*_counted` devolve também quantos segredos foram mascarados;
//! as variantes `*_detailed` devolvem placeholders tipados (`[REDACTED_*]`) e
//! metadados estruturados (sem nunca armazenar o valor original).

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

static KEY_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    re(r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)")
});
static KEY_END: LazyLock<Regex> =
    LazyLock::new(|| re(r"^[ \t]*[+-]?[ \t]*-----END [A-Z ]*PRIVATE KEY-----"));
static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^[ \t]*[+-]?[ \t]*[A-Za-z0-9+/=]+\s*$"));
static DASHED_KEY: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}"));

const SECRET_PATTERN_SPECS: &[(&str, &str, bool)] = &[
    (
        r"\b(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{16,}",
        "STRIPE_KEY",
        false,
    ),
    (r"\bgh[pousr]_[A-Za-z0-9]{20,}", "GITHUB_TOKEN", false),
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
        r"\b(?:xox[abprs]|xapp)-[A-Za-z0-9-]{10,}",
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
    (r"\bdo[por]_v1_[a-f0-9]{64}\b", "DIGITALOCEAN_TOKEN", false),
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

/// Prefiltro literal ASCII (1:1 com `SECRET_PATTERN_SPECS`) que roda em SIMD
/// antes de acionar cada regex individual em `SECRET_PATTERNS`.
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

const SECRET_WORD: &str = r"(?:(?:api|private|access|auth|encryption|signing)[_-]?key|token|secret|passw(?:or)?d|credential)";
const MAX_SECRET_NAME_PAD: usize = 80;

static SECRET_WORD_GATE: LazyLock<Regex> = LazyLock::new(|| re_i(SECRET_WORD));
static UNICODE_WORD_CHAR: LazyLock<Regex> = LazyLock::new(|| re(r"\A\w"));

static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| re_i(r"\b([a-z][a-z0-9+.-]{1,20}://[^\s:@/]*:)([^\s@/]+)@"));
static BEARER: LazyLock<Regex> = LazyLock::new(|| re(r"\b(Bearer[ \t]+)([A-Za-z0-9._~+/=-]{16,})"));
static AUTH_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    re_i(r#"\b(authorization["']?[ \t]*[:=][ \t]*["']?(?:[A-Za-z]+[ \t]+)?)([^\s"',;]{6,})"#)
});
static ACCOUNT_KEY: LazyLock<Regex> =
    LazyLock::new(|| re_i(r#"\b(AccountKey[ \t]*=[ \t]*)([^\s"',;]{6,})"#));
static USER_FLAG: LazyLock<Regex> =
    LazyLock::new(|| re(r#"((?:^|\s)(?:-u|--user|--proxy-user)[ =]+["']?[^\s:"']+:)([^\s"']+)"#));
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

fn has_dashed_prefix(text: &str) -> bool {
    text.contains("sk-") || text.contains("pk-") || text.contains("rk-")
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

/// Ancora buscas de identificadores contendo `SECRET_WORD` nos hits pré-calculados de
/// `SECRET_WORD_GATE`, evitando varreduras não-ancoradas sobre o buffer inteiro.
/// Devolve o texto (sem alocar quando há zero substituições) e um booleano indicando se houve
/// substituição.
fn sub_secret_ident_hits<'a>(
    suffix: &Regex,
    hits: &[(usize, usize)],
    text: Cow<'a, str>,
    mut f: impl FnMut(&str, &Captures<'_>) -> Option<String>,
) -> (Cow<'a, str>, bool) {
    let s: &str = text.as_ref();
    let bytes = s.as_bytes();
    let mut out: Option<String> = None;
    let mut last = 0usize;
    let mut scan_pos = 0usize;
    let mut last_tested: Option<(usize, usize)> = None;

    for &(hit_start, hit_end) in hits {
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
            buf.push_str(&rep);
            last = match_end;
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            (Cow::Owned(buf), true)
        }
        None => (text, false),
    }
}

/// Ancora buscas de flags CLI (`-flag` / `--flag`) contendo `SECRET_WORD` nos hits pré-calculados
/// de `SECRET_WORD_GATE`.
fn sub_secret_flag_hits<'a>(
    hits: &[(usize, usize)],
    text: Cow<'a, str>,
    mut f: impl FnMut(&str, &str, &str) -> Option<String>,
) -> (Cow<'a, str>, bool) {
    let s: &str = text.as_ref();
    let bytes = s.as_bytes();
    let mut out: Option<String> = None;
    let mut last = 0usize;
    let mut scan_pos = 0usize;
    let mut last_tested: Option<(usize, usize)> = None;

    for &(hit_start, hit_end) in hits {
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
            buf.push_str(&rep);
            last = match_end;
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&s[last..]);
            (Cow::Owned(buf), true)
        }
        None => (text, false),
    }
}

fn secret_word_hits(text: &str) -> Vec<(usize, usize)> {
    SECRET_WORD_GATE
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect()
}

fn mask_formats<'a>(mut out: Cow<'a, str>, tracker: &mut Tracker) -> Cow<'a, str> {
    if out.contains("PRIVATE KEY-----") {
        out = sub(&KEY_BLOCK, out, |_, c| {
            Some(tracker.mask(group(c, 0), "PRIVATE_KEY", false))
        });
        out = mask_key_tails_cow(out, tracker);
    }
    for (pattern, &(_, kind, check_boundary)) in SECRET_PATTERNS.iter().zip(SECRET_PATTERN_SPECS) {
        if !pattern.is_match(&out) {
            continue;
        }
        out = sub(pattern, out, |s, c| {
            let m = c.get(0)?;
            // Nos padrões com fronteira, o grupo 1 é o caractere que segue o segredo.
            let after = if check_boundary { group(c, 1) } else { "" };
            let secret = &m.as_str()[..m.len() - after.len()];
            let token = match preceding_var_name(s, m.start()) {
                Some(var_name) => tracker.mask(secret, var_name, true),
                None => tracker.mask(secret, kind, false),
            };
            Some(token + after)
        });
    }
    out
}

fn mask_key_tails_cow<'a>(text: Cow<'a, str>, tracker: &mut Tracker) -> Cow<'a, str> {
    if !text.contains("PRIVATE KEY-----") {
        return text;
    }
    let raw_lines: Vec<&str> = text.split('\n').collect();
    let has_end = raw_lines.iter().skip(1).any(|l| KEY_END.is_match(l));
    if !has_end {
        return text;
    }
    let mut lines: Vec<String> = raw_lines.into_iter().map(str::to_string).collect();
    let mut i = 1;
    while i < lines.len() {
        if KEY_END.is_match(&lines[i]) {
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
    precomputed_hits: Option<Vec<(usize, usize)>>,
) -> Cow<'a, str> {
    let before_count = tracker.count;
    if out.contains("://") && out.contains('@') {
        out = sub(&URL_PASSWORD, out, |_, c| {
            let value = group(c, 2);
            (!is_exact_marker(value)).then(|| {
                let token = tracker.mask(value, "URL_PASSWORD", false);
                format!("{}{token}@", group(c, 1))
            })
        });
    }
    if out.contains("Bearer") {
        out = sub(&BEARER, out, |_, c| {
            let value = group(c, 2);
            (!is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "BEARER_TOKEN", false);
                format!("{}{token}", group(c, 1))
            })
        });
    }
    if AUTH_HEADER.is_match(&out) {
        out = sub(&AUTH_HEADER, out, |_, c| {
            let value = group(c, 2);
            (!is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "AUTH_HEADER", false);
                format!("{}{token}", group(c, 1))
            })
        });
    }
    if ACCOUNT_KEY.is_match(&out) {
        out = sub(&ACCOUNT_KEY, out, |_, c| {
            let value = group(c, 2);
            (!is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "ACCOUNT_KEY", true);
                format!("{}{token}", group(c, 1))
            })
        });
    }
    if out.contains("-u") && USER_FLAG.is_match(&out) {
        out = sub(&USER_FLAG, out, |_, c| {
            let value = group(c, 2);
            let numeric = !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit());
            (!numeric && !is_already_redacted(value)).then(|| {
                let token = tracker.mask(value, "USER_PASSWORD", false);
                format!("{}{token}", group(c, 1))
            })
        });
    }
    let mut hits = match precomputed_hits {
        Some(h) if tracker.count == before_count => h,
        _ => secret_word_hits(&out),
    };
    if !hits.is_empty() {
        let (next, changed) = sub_secret_flag_hits(&hits, out, |leading_ws, flag, value| {
            let bare = value.trim_matches(|ch| ch == '"' || ch == '\'');
            (!is_count(flag.trim_end(), bare) && !is_already_redacted(bare)).then(|| {
                let label = flag.trim().trim_start_matches('-');
                let token = tracker.mask(bare, label, true);
                format!("{leading_ws}{flag}{token}")
            })
        });
        out = next;
        if changed {
            hits = secret_word_hits(&out);
        }
        let (next, changed) =
            sub_secret_ident_hits(&SECRET_QUOTED_SUFFIX, &hits, out, |name, c| {
                let (value, quote) = match c.get(2) {
                    Some(m) => (m.as_str(), '"'),
                    None => (group(c, 3), '\''),
                };
                (!is_count(name, value) && !is_exact_marker(value)).then(|| {
                    let token = tracker.mask(value, name, true);
                    format!("{name}{}{quote}{token}{quote}", group(c, 1))
                })
            });
        out = next;
        if changed {
            hits = secret_word_hits(&out);
        }
        let (next, _) = sub_secret_ident_hits(&SECRET_ASSIGNMENT_SUFFIX, &hits, out, |name, c| {
            let value = group(c, 2);
            // Valores que são chamadas de função (`readPassword()`) são código, não segredo.
            (!is_count(name, value) && !is_already_redacted(value) && !value.contains('(')).then(
                || {
                    let token = tracker.mask(value, name, true);
                    format!("{name}{}{token}", group(c, 1))
                },
            )
        });
        out = next;
    }
    out
}

fn redact_secrets_cow<'a>(text: &'a str, tracker: &mut Tracker) -> Cow<'a, str> {
    let mut out = Cow::Borrowed(text);
    if has_dashed_prefix(&out) {
        out = sub(&DASHED_KEY, out, |s, c| {
            let m = c.get(0)?;
            if let Some(var_name) = preceding_var_name(s, m.start()) {
                Some(tracker.mask(m.as_str(), var_name, true))
            } else {
                Some(tracker.mask(m.as_str(), "API_KEY", false))
            }
        });
    }
    out = mask_formats(out, tracker);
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
    redact_code_cow_with_hits(text, tracker).0
}

fn redact_code_cow_with_hits<'a>(
    text: &'a str,
    tracker: &mut Tracker,
) -> (Cow<'a, str>, Option<Vec<(usize, usize)>>) {
    let mut out = Cow::Borrowed(text);
    if has_dashed_prefix(&out) {
        out = sub(&DASHED_KEY, out, |s, c| {
            let m = c.get(0)?;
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
    out = mask_formats(out, tracker);
    let hits = secret_word_hits(&out);
    if hits.is_empty() {
        return (out, Some(hits));
    }
    let (next, changed) = sub_secret_ident_hits(&SECRET_LITERAL_SUFFIX, &hits, out, |name, c| {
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
    });
    (next, (!changed).then_some(hits))
}

fn redact_file_cow<'a>(path: &str, text: &'a str, tracker: &mut Tracker) -> Cow<'a, str> {
    redact_code_and_config_cow(text, is_config_file(path), tracker)
}

fn redact_code_and_config_cow<'a>(
    text: &'a str,
    config: bool,
    tracker: &mut Tracker,
) -> Cow<'a, str> {
    let (mut out, mut hits) = redact_code_cow_with_hits(text, tracker);
    if config {
        // Evita reexecutar `mask_formats` (KEY_BLOCK, mask_key_tails, SECRET_PATTERNS) em configs:
        // apenas `DASHED_KEY` irrestrito e as regras contextuais precisam rodar.
        if has_dashed_prefix(&out) {
            let before_count = tracker.count;
            out = sub(&DASHED_KEY, out, |s, c| {
                let m = c.get(0)?;
                if let Some(var_name) = preceding_var_name(s, m.start()) {
                    Some(tracker.mask(m.as_str(), var_name, true))
                } else {
                    Some(tracker.mask(m.as_str(), "API_KEY", false))
                }
            });
            if tracker.count != before_count {
                hits = None;
            }
        }
        out = mask_contextual_secrets(out, tracker, hits);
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
pub fn redact_code(text: &str) -> String {
    redact_code_counted(text).0
}

pub fn redact_code_counted(text: &str) -> (String, usize) {
    let mut tracker = Tracker::new(false);
    let out = redact_code_cow(text, &mut tracker);
    (out.into_owned(), tracker.count)
}

/// Como [`redact_code_counted`], mas com placeholders tipados `[REDACTED_*]` e metadados.
pub fn redact_code_detailed(text: &str) -> RedactionReport {
    let mut tracker = Tracker::new(true);
    let out = redact_code_cow(text, &mut tracker);
    RedactionReport {
        text: out.into_owned(),
        count: tracker.count,
        entries: tracker.entries,
    }
}

/// Como [`redact_code_counted`], mantendo `[redacted]` no texto e devolvendo entradas nomeadas.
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

/// Escolhe a máscara pelo tipo do arquivo: código recebe `redact_code`;
/// arquivos de configuração recebem também `redact_secrets`.
pub fn redact_file(path: &str, text: &str) -> String {
    redact_file_counted(path, text).0
}

pub fn redact_file_counted(path: &str, text: &str) -> (String, usize) {
    let mut tracker = Tracker::new(false);
    let out = redact_file_cow(path, text, &mut tracker);
    (out.into_owned(), tracker.count)
}

/// Como [`redact_file_counted`], mas com placeholders tipados `[REDACTED_*]` e metadados.
pub fn redact_file_detailed(path: &str, text: &str) -> RedactionReport {
    let mut tracker = Tracker::new(true);
    let out = redact_file_cow(path, text, &mut tracker);
    RedactionReport {
        text: out.into_owned(),
        count: tracker.count,
        entries: tracker.entries,
    }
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
        }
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
