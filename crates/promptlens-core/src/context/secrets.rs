//! Máscara de segredos (port de `src/context/secrets.ts`).
//!
//! Toda substituição preserva a contagem de quebras de linha, para que os
//! números de linha dos trechos continuem corretos. Redija sempre ANTES de
//! truncar, para que um segredo cortado ao meio nunca fique parcialmente à vista.
//!
//! Cada função `*_counted` devolve também quantos segredos foram mascarados.

use fancy_regex::{Captures, Regex};
use std::borrow::Cow;
use std::sync::LazyLock;

pub const REDACTED: &str = "[redacted]";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|e| panic!("regex inválida `{pattern}`: {e}"))
}

fn re_i(pattern: &str) -> Regex {
    re(&format!("(?i){pattern}"))
}

fn std_re(pattern: &str) -> regex::Regex {
    regex::Regex::new(pattern).unwrap_or_else(|e| panic!("regex inválida `{pattern}`: {e}"))
}

fn std_set(patterns: &[&str]) -> regex::RegexSet {
    regex::RegexSet::new(patterns).unwrap_or_else(|e| panic!("regex set inválido: {e}"))
}

fn is_match(r: &Regex, s: &str) -> bool {
    r.is_match(s).unwrap_or(false)
}

fn group<'a>(c: &'a Captures<'_>, i: usize) -> &'a str {
    c.get(i).map_or("", |m| m.as_str())
}

/// `[redacted]` seguido de tantas quebras de linha quanto o trecho original tinha.
fn mask_for(m: &str) -> String {
    format!("{REDACTED}{}", "\n".repeat(m.matches('\n').count()))
}

/// Substitui cada ocorrência de `r`. `f` devolve `Some(novo)` para mascarar
/// (contando) ou `None` para manter o trecho original.
/// Em zero substituições, devolve `Cow::Borrowed(text)` sem alocar.
fn sub<'a>(
    r: &Regex,
    text: &'a str,
    masked: &mut usize,
    mut f: impl FnMut(&Captures<'_>) -> Option<String>,
) -> Cow<'a, str> {
    let mut out: Option<String> = None;
    let mut last_end = 0usize;
    for cap in r.captures_iter(text) {
        let Ok(cap) = cap else {
            break;
        };
        let Some(m) = cap.get(0) else {
            continue;
        };
        if let Some(replacement) = f(&cap) {
            *masked += 1;
            let buf = out.get_or_insert_with(|| String::with_capacity(text.len()));
            buf.push_str(&text[last_end..m.start()]);
            buf.push_str(&replacement);
            last_end = m.end();
        }
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&text[last_end..]);
            Cow::Owned(buf)
        }
        None => Cow::Borrowed(text),
    }
}

fn apply_sub(
    text: &mut Cow<'_, str>,
    r: &Regex,
    masked: &mut usize,
    f: impl FnMut(&Captures<'_>) -> Option<String>,
) {
    if let Cow::Owned(updated) = sub(r, text.as_ref(), masked, f) {
        *text = Cow::Owned(updated);
    }
}

// ---------------------------------------------------------------------------
// Formatos de credencial
// ---------------------------------------------------------------------------

static KEY_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    re(r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)")
});
static KEY_END: LazyLock<Regex> =
    LazyLock::new(|| re(r"^[ \t]*[+-]?[ \t]*-----END [A-Z ]*PRIVATE KEY-----"));
static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"^[ \t]*[+-]?[ \t]*[A-Za-z0-9+/=]+\s*$"));
static DASHED_KEY: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}"));
static DASHED_KEY_PREFILTER: LazyLock<regex::Regex> =
    LazyLock::new(|| std_re(r"\b(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}"));

static SECRET_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"\b(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{16,}",
        r"\bgh[pousr]_[A-Za-z0-9]{20,}",
        r"\bgithub_pat_[A-Za-z0-9_]{20,}",
        r"\bglpat-[A-Za-z0-9_-]{20,}",
        r"\bnpm_[A-Za-z0-9]{36}\b",
        r"\bAIza[0-9A-Za-z_-]{35}(?![A-Za-z0-9_-])",
        r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"\b(?:xox[abprs]|xapp)-[A-Za-z0-9-]{10,}",
        r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
        r"\bhf_[A-Za-z0-9]{30,}\b",
        r"\bxai-[A-Za-z0-9]{32,}",
        r"\bgsk_[A-Za-z0-9]{32,}",
        r"\bSG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}",
        r"\bwhsec_[A-Za-z0-9+/=]{24,}",
        r"\bdo[por]_v1_[a-f0-9]{64}\b",
        r"\b[0-9]{8,10}:AA[A-Za-z0-9_-]{33}(?![A-Za-z0-9_-])",
        r"\bhooks\.slack\.com/services/[A-Za-z0-9_/-]{20,}",
    ]
    .iter()
    .map(|p| re(p))
    .collect()
});

/// Pré-filtro DFA (1:1 com `SECRET_PATTERNS`, sem lookaheads negativos) para
/// pular todas as regex `fancy-regex` em entradas limpas.
static SECRET_PATTERNS_PREFILTER: LazyLock<regex::RegexSet> = LazyLock::new(|| {
    std_set(&[
        r"\b(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{16,}",
        r"\bgh[pousr]_[A-Za-z0-9]{20,}",
        r"\bgithub_pat_[A-Za-z0-9_]{20,}",
        r"\bglpat-[A-Za-z0-9_-]{20,}",
        r"\bnpm_[A-Za-z0-9]{36}\b",
        r"\bAIza[0-9A-Za-z_-]{35}",
        r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"\b(?:xox[abprs]|xapp)-[A-Za-z0-9-]{10,}",
        r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
        r"\bhf_[A-Za-z0-9]{30,}\b",
        r"\bxai-[A-Za-z0-9]{32,}",
        r"\bgsk_[A-Za-z0-9]{32,}",
        r"\bSG\.[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}",
        r"\bwhsec_[A-Za-z0-9+/=]{24,}",
        r"\bdo[por]_v1_[a-f0-9]{64}\b",
        r"\b[0-9]{8,10}:AA[A-Za-z0-9_-]{33}",
        r"\bhooks\.slack\.com/services/[A-Za-z0-9_/-]{20,}",
    ])
});

const SECRET_WORD: &str = r"(?:(?:api|private|access|auth|encryption|signing)[_-]?key|token|secret|passw(?:or)?d|credential)";

static SECRET_WORD_PREFILTER: LazyLock<regex::Regex> =
    LazyLock::new(|| std_re(&format!("(?i){SECRET_WORD}")));

/// Pré-filtro DFA para as regras contextuais de `redact_contextual_secrets`:
/// 0=URL_PASSWORD, 1=BEARER, 2=AUTH_HEADER, 3=ACCOUNT_KEY, 4=USER_FLAG,
/// 5=SECRET_WORD (cobre SECRET_FLAG, SECRET_QUOTED e SECRET_ASSIGNMENT).
static CONTEXTUAL_PREFILTER: LazyLock<regex::RegexSet> = LazyLock::new(|| {
    let secret_word = format!("(?i){SECRET_WORD}");
    std_set(&[
        r"(?i)[a-z][a-z0-9+.-]{1,20}://[^\s:@/]*:[^\s@/]+@",
        r"\bBearer[ \t]+[A-Za-z0-9._~+/=-]{16,}",
        r#"(?i)\bauthorization["']?[ \t]*[:=]"#,
        r"(?i)\bAccountKey[ \t]*=",
        r"(?:^|\s)(?:-u|--user|--proxy-user)[ =]",
        &secret_word,
    ])
});

fn secret_name() -> String {
    format!("[A-Za-z0-9_]{{0,80}}{SECRET_WORD}[A-Za-z0-9_]{{0,80}}")
}

static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| re_i(r"\b([a-z][a-z0-9+.-]{1,20}://[^\s:@/]*:)([^\s@/]+)(?=@)"));
static BEARER: LazyLock<Regex> = LazyLock::new(|| re(r"\b(Bearer[ \t]+)([A-Za-z0-9._~+/=-]{16,})"));
static AUTH_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    re_i(r#"\b(authorization["']?[ \t]*[:=][ \t]*["']?(?:[A-Za-z]+[ \t]+)?)([^\s"',;]{6,})"#)
});
static ACCOUNT_KEY: LazyLock<Regex> =
    LazyLock::new(|| re_i(r#"\b(AccountKey[ \t]*=[ \t]*)([^\s"',;]{6,})"#));
static USER_FLAG: LazyLock<Regex> =
    LazyLock::new(|| re(r#"((?:^|\s)(?:-u|--user|--proxy-user)[ =]+["']?[^\s:"']+:)([^\s"']+)"#));
static SECRET_FLAG: LazyLock<Regex> = LazyLock::new(|| {
    re_i(&format!(
        r#"(^|\s)(--?[A-Za-z0-9_-]{{0,80}}{SECRET_WORD}[A-Za-z0-9_-]{{0,80}}[ \t]+)(?!-)("[^"\n]{{6,}}"|'[^'\n]{{6,}}'|\S{{6,}})"#
    ))
});
static SECRET_QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    re_i(&format!(
        r#"\b({})(["']?\s*[:=]\s*)(?:"([^"\n]{{6,}})"|'([^'\n]{{6,}})')"#,
        secret_name()
    ))
});
static SECRET_ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    re_i(&format!(
        r#"\b({})(["']?\s*[:=]\s*["']?)([^\s"',;]{{6,}})"#,
        secret_name()
    ))
});

const GIVEN: &str = r#"(?:["']?\]?\s*(?::\s*[A-Za-z_][A-Za-z0-9_.<>\[\]|? ]{0,40}?\s*=|:=|=>|[:=])|["']\s*,|["']?[\])]{0,2}\s*(?:\?\?|\|\||\bor\b))\s*"#;

static SECRET_LITERAL: LazyLock<Regex> = LazyLock::new(|| {
    re_i(&format!(
        r#"\b({}{GIVEN})(["'`])([^"'`\s]{{12,}})\2"#,
        secret_name()
    ))
});
static PLAIN_URL: LazyLock<Regex> = LazyLock::new(|| re_i(r"^[a-z][a-z0-9+.-]*://[^@]*$"));
static TOKENS_NAME: LazyLock<Regex> = LazyLock::new(|| re_i(r"tokens\s*$"));
static DIGITS_VALUE: LazyLock<Regex> = LazyLock::new(|| re(r"^[0-9]+[\]})]*$"));

static CONFIG_ENDING: LazyLock<Regex> = LazyLock::new(|| {
    re_i(r"\.(?:ya?ml|properties|ini|conf|cfg|cnf|toml|env|sh|bash|zsh|ksh|fish|ps1|bat|cmd)$")
});
static CONFIG_NAME: LazyLock<Regex> = LazyLock::new(|| {
    re_i(
        r"^(?:(?:[A-Za-z0-9_.-]+\.)?(?:dockerfile|containerfile)(?:\.[A-Za-z0-9_.-]+)?|\.[A-Za-z0-9_-]+rc|(?:npm|yarn|net|pypi|curl|wget)rc|\.?env(?:[._-](?:example|sample|template|dist|defaults?|local|dev|development|prod|production|stage|staging|test|ci|docker))*)$",
    )
});

/// Contagens como `max_tokens: 200000` não são segredos.
fn is_count(name: &str, value: &str) -> bool {
    is_match(&TOKENS_NAME, name) && is_match(&DIGITS_VALUE, value)
}

fn mask_formats_cow(out: &mut Cow<'_, str>, masked: &mut usize) {
    if out.contains("PRIVATE KEY-----") {
        apply_sub(out, &KEY_BLOCK, masked, |c| Some(mask_for(group(c, 0))));
        let (tails, n) = mask_key_tails_counted(out.as_ref());
        *masked += n;
        if let Cow::Owned(updated) = tails {
            *out = Cow::Owned(updated);
        }
    }
    let matches = SECRET_PATTERNS_PREFILTER.matches(out.as_ref());
    if matches.matched_any() {
        for idx in matches.iter() {
            apply_sub(out, &SECRET_PATTERNS[idx], masked, |c| {
                Some(mask_for(group(c, 0)))
            });
        }
    }
}

/// Mascara o "rabo" de uma chave privada cujo cabeçalho foi cortado
/// (por exemplo, linhas de contexto de um diff).
pub fn mask_key_tails(text: &str) -> String {
    mask_key_tails_counted(text).0.into_owned()
}

pub fn mask_key_tails_counted(text: &str) -> (Cow<'_, str>, usize) {
    if !text.contains("PRIVATE KEY-----") {
        return (Cow::Borrowed(text), 0);
    }
    let mut lines: Vec<&str> = text.split('\n').collect();
    let mut count = 0;
    let mut i = 1;
    while i < lines.len() {
        if is_match(&KEY_END, lines[i]) {
            let mut start = i;
            while start > 0 && is_match(&KEY_LINE, lines[start - 1]) {
                start -= 1;
            }
            lines[start] = REDACTED;
            for line in lines.iter_mut().take(i + 1).skip(start + 1) {
                *line = "";
            }
            count += 1;
        }
        i += 1;
    }
    if count == 0 {
        (Cow::Borrowed(text), 0)
    } else {
        (Cow::Owned(lines.join("\n")), count)
    }
}

// ---------------------------------------------------------------------------
// redactSecrets / redactCode / redactFile
// ---------------------------------------------------------------------------

fn redact_contextual_secrets(text: &mut Cow<'_, str>, n: &mut usize) {
    let matches = CONTEXTUAL_PREFILTER.matches(text.as_ref());
    if !matches.matched_any() {
        return;
    }
    if matches.matched(0) {
        apply_sub(text, &URL_PASSWORD, n, |c| {
            (group(c, 2) != REDACTED).then(|| format!("{}{REDACTED}", group(c, 1)))
        });
    }
    if matches.matched(1) {
        apply_sub(text, &BEARER, n, |c| {
            (group(c, 2) != REDACTED).then(|| format!("{}{REDACTED}", group(c, 1)))
        });
    }
    if matches.matched(2) {
        apply_sub(text, &AUTH_HEADER, n, |c| {
            (!group(c, 2).starts_with(REDACTED)).then(|| format!("{}{REDACTED}", group(c, 1)))
        });
    }
    if matches.matched(3) {
        apply_sub(text, &ACCOUNT_KEY, n, |c| {
            (!group(c, 2).starts_with(REDACTED)).then(|| format!("{}{REDACTED}", group(c, 1)))
        });
    }
    if matches.matched(4) {
        apply_sub(text, &USER_FLAG, n, |c| {
            let value = group(c, 2);
            let numeric = !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit());
            (!numeric && !value.starts_with(REDACTED)).then(|| format!("{}{REDACTED}", group(c, 1)))
        });
    }
    if matches.matched(5) {
        apply_sub(text, &SECRET_FLAG, n, |c| {
            let flag = group(c, 2);
            let value = group(c, 3);
            let bare = value.trim_matches(|ch| ch == '"' || ch == '\'');
            (!is_count(flag.trim_end(), bare) && !bare.starts_with(REDACTED))
                .then(|| format!("{}{flag}{REDACTED}", group(c, 1)))
        });
        apply_sub(text, &SECRET_QUOTED, n, |c| {
            let (value, quote) = match c.get(3) {
                Some(m) => (m.as_str(), '"'),
                None => (group(c, 4), '\''),
            };
            (!is_count(group(c, 1), value) && value != REDACTED)
                .then(|| format!("{}{}{quote}{REDACTED}{quote}", group(c, 1), group(c, 2)))
        });
        apply_sub(text, &SECRET_ASSIGNMENT, n, |c| {
            let value = group(c, 3);
            // Valores que são chamadas de função (`readPassword()`) são código, não segredo.
            (!is_count(group(c, 1), value) && !value.starts_with(REDACTED) && !value.contains('('))
                .then(|| format!("{}{}{REDACTED}", group(c, 1), group(c, 2)))
        });
    }
}

fn redact_code_literal(text: &mut Cow<'_, str>, n: &mut usize) {
    if !SECRET_WORD_PREFILTER.is_match(text.as_ref()) {
        return;
    }
    apply_sub(text, &SECRET_LITERAL, n, |c| {
        let value = group(c, 3);
        let plausible = value.chars().any(|ch| ch.is_ascii_alphabetic())
            && value.chars().any(|ch| ch.is_ascii_digit())
            && !is_match(&PLAIN_URL, value);
        let quote = group(c, 2);
        plausible.then(|| format!("{}{quote}{REDACTED}{quote}", group(c, 1)))
    });
}

fn redact_secrets_cow(text: &str) -> (Cow<'_, str>, usize) {
    let mut n = 0usize;
    let mut out = Cow::Borrowed(text);
    if DASHED_KEY_PREFILTER.is_match(out.as_ref()) {
        apply_sub(&mut out, &DASHED_KEY, &mut n, |_| {
            Some(REDACTED.to_string())
        });
    }
    mask_formats_cow(&mut out, &mut n);
    redact_contextual_secrets(&mut out, &mut n);
    (out, n)
}

/// Para saída de terminal, logs, linhas de comando e arquivos de configuração.
pub fn redact_secrets(text: &str) -> String {
    redact_secrets_counted(text).0
}

pub fn redact_secrets_counted(text: &str) -> (String, usize) {
    let (out, n) = redact_secrets_cow(text);
    (out.into_owned(), n)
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

fn redact_code_cow(text: &str) -> (Cow<'_, str>, usize) {
    let mut n = 0usize;
    let mut out = Cow::Borrowed(text);
    if DASHED_KEY_PREFILTER.is_match(text) {
        out = sub(&DASHED_KEY, text, &mut n, |c| {
            let m = c.get(0)?;
            let has_digit = m.as_str().chars().any(|ch| ch.is_ascii_digit());
            (has_digit && !continues_name(text, m.start())).then(|| REDACTED.to_string())
        });
    }
    mask_formats_cow(&mut out, &mut n);
    redact_code_literal(&mut out, &mut n);
    (out, n)
}

/// Para código-fonte: bem mais conservadora, para não destruir identificadores.
pub fn redact_code(text: &str) -> String {
    redact_code_counted(text).0
}

pub fn redact_code_counted(text: &str) -> (String, usize) {
    let (out, n) = redact_code_cow(text);
    (out.into_owned(), n)
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn is_config_file(path: &str) -> bool {
    let name = basename(path);
    is_match(&CONFIG_ENDING, name) || is_match(&CONFIG_NAME, name)
}

fn redact_file_cow<'a>(path: &str, text: &'a str) -> (Cow<'a, str>, usize) {
    if is_config_file(path) {
        // Regras compartilhadas de formato rodam uma única vez; depois aplicam-se
        // tanto o literal de código quanto as regras contextuais de configuração.
        let mut n = 0usize;
        let mut out = Cow::Borrowed(text);
        if DASHED_KEY_PREFILTER.is_match(out.as_ref()) {
            apply_sub(&mut out, &DASHED_KEY, &mut n, |_| {
                Some(REDACTED.to_string())
            });
        }
        mask_formats_cow(&mut out, &mut n);
        redact_code_literal(&mut out, &mut n);
        redact_contextual_secrets(&mut out, &mut n);
        return (out, n);
    }
    redact_code_cow(text)
}

/// Escolhe a máscara pelo tipo do arquivo: código recebe `redact_code`;
/// arquivos de configuração recebem também `redact_secrets`.
pub fn redact_file(path: &str, text: &str) -> String {
    redact_file_counted(path, text).0
}

pub fn redact_file_counted(path: &str, text: &str) -> (String, usize) {
    let (out, n) = redact_file_cow(path, text);
    (out.into_owned(), n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_inputs_borrow_without_allocating() {
        let clean = "fn add(a: i32, b: i32) -> i32 { a + b }\n// no secrets here\n";
        let mut masked = 0;
        let out = sub(&DASHED_KEY, clean, &mut masked, |_| {
            Some(REDACTED.to_string())
        });
        assert!(matches!(out, Cow::Borrowed(_)));
        assert_eq!(masked, 0);

        // Pattern matches, but callback rejects -> still borrows without allocating.
        let count_line = "max_tokens: 200000\nconst password = readPassword()\n";
        let (cow_sec, n_sec) = redact_secrets_cow(count_line);
        assert!(matches!(cow_sec, Cow::Borrowed(_)));
        assert_eq!(n_sec, 0);

        let (cow_code, n_code) = redact_code_cow(clean);
        assert!(matches!(cow_code, Cow::Borrowed(_)));
        assert_eq!(n_code, 0);

        let (cow_cfg, n_cfg) = redact_file_cow("config.yaml", clean);
        assert!(matches!(cow_cfg, Cow::Borrowed(_)));
        assert_eq!(n_cfg, 0);

        let (cow_tail, n_tail) = mask_key_tails_counted(clean);
        assert!(matches!(cow_tail, Cow::Borrowed(_)));
        assert_eq!(n_tail, 0);

        // Contains marker on line 0 only, no KEY_END on subsequent lines -> borrows.
        let header_only = "-----BEGIN PRIVATE KEY-----";
        let (cow_header, n_header) = mask_key_tails_counted(header_only);
        assert!(matches!(cow_header, Cow::Borrowed(_)));
        assert_eq!(n_header, 0);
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
        assert_eq!(SECRET_PATTERNS.len(), SECRET_PATTERNS_PREFILTER.len());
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
}
