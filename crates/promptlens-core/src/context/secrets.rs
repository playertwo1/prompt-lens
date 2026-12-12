//! Máscara de segredos (port de `src/context/secrets.ts`).
//!
//! Toda substituição preserva a contagem de quebras de linha, para que os
//! números de linha dos trechos continuem corretos. Redija sempre ANTES de
//! truncar, para que um segredo cortado ao meio nunca fique parcialmente à vista.
//!
//! Cada função `*_counted` devolve também quantos segredos foram mascarados.

use fancy_regex::{Captures, Regex};
use std::sync::LazyLock;

pub const REDACTED: &str = "[redacted]";

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|e| panic!("regex inválida `{pattern}`: {e}"))
}

fn re_i(pattern: &str) -> Regex {
    re(&format!("(?i){pattern}"))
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
fn sub(
    r: &Regex,
    text: &str,
    masked: &mut usize,
    mut f: impl FnMut(&Captures<'_>) -> Option<String>,
) -> String {
    r.replace_all(text, |c: &Captures<'_>| match f(c) {
        Some(s) => {
            *masked += 1;
            s
        }
        None => group(c, 0).to_string(),
    })
    .into_owned()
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

const SECRET_WORD: &str = r"(?:(?:api|private|access|auth|encryption|signing)[_-]?key|token|secret|passw(?:or)?d|credential)";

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

fn mask_formats(text: &str, masked: &mut usize) -> String {
    let mut out = sub(&KEY_BLOCK, text, masked, |c| Some(mask_for(group(c, 0))));
    let (tails, n) = mask_key_tails_counted(&out);
    *masked += n;
    out = tails;
    for r in SECRET_PATTERNS.iter() {
        out = sub(r, &out, masked, |c| Some(mask_for(group(c, 0))));
    }
    out
}

/// Mascara o "rabo" de uma chave privada cujo cabeçalho foi cortado
/// (por exemplo, linhas de contexto de um diff).
pub fn mask_key_tails(text: &str) -> String {
    mask_key_tails_counted(text).0
}

pub fn mask_key_tails_counted(text: &str) -> (String, usize) {
    if !text.contains("PRIVATE KEY-----") {
        return (text.to_string(), 0);
    }
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let mut count = 0;
    let mut i = 1;
    while i < lines.len() {
        if is_match(&KEY_END, &lines[i]) {
            let mut start = i;
            while start > 0 && is_match(&KEY_LINE, &lines[start - 1]) {
                start -= 1;
            }
            lines[start] = REDACTED.to_string();
            for line in lines.iter_mut().take(i + 1).skip(start + 1) {
                line.clear();
            }
            count += 1;
        }
        i += 1;
    }
    (lines.join("\n"), count)
}

// ---------------------------------------------------------------------------
// redactSecrets / redactCode / redactFile
// ---------------------------------------------------------------------------

/// Para saída de terminal, logs, linhas de comando e arquivos de configuração.
pub fn redact_secrets(text: &str) -> String {
    redact_secrets_counted(text).0
}

pub fn redact_secrets_counted(text: &str) -> (String, usize) {
    let mut n = 0usize;
    let text = sub(&DASHED_KEY, text, &mut n, |_| Some(REDACTED.to_string()));
    let text = mask_formats(&text, &mut n);

    let text = sub(&URL_PASSWORD, &text, &mut n, |c| {
        (group(c, 2) != REDACTED).then(|| format!("{}{REDACTED}", group(c, 1)))
    });
    let text = sub(&BEARER, &text, &mut n, |c| {
        (group(c, 2) != REDACTED).then(|| format!("{}{REDACTED}", group(c, 1)))
    });
    let text = sub(&AUTH_HEADER, &text, &mut n, |c| {
        (!group(c, 2).starts_with(REDACTED)).then(|| format!("{}{REDACTED}", group(c, 1)))
    });
    let text = sub(&ACCOUNT_KEY, &text, &mut n, |c| {
        (!group(c, 2).starts_with(REDACTED)).then(|| format!("{}{REDACTED}", group(c, 1)))
    });
    let text = sub(&USER_FLAG, &text, &mut n, |c| {
        let value = group(c, 2);
        let numeric = !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit());
        (!numeric && !value.starts_with(REDACTED)).then(|| format!("{}{REDACTED}", group(c, 1)))
    });
    let text = sub(&SECRET_FLAG, &text, &mut n, |c| {
        let flag = group(c, 2);
        let value = group(c, 3);
        let bare = value.trim_matches(|ch| ch == '"' || ch == '\'');
        (!is_count(flag.trim_end(), bare) && !bare.starts_with(REDACTED))
            .then(|| format!("{}{flag}{REDACTED}", group(c, 1)))
    });
    let text = sub(&SECRET_QUOTED, &text, &mut n, |c| {
        let (value, quote) = match c.get(3) {
            Some(m) => (m.as_str(), '"'),
            None => (group(c, 4), '\''),
        };
        (!is_count(group(c, 1), value) && value != REDACTED)
            .then(|| format!("{}{}{quote}{REDACTED}{quote}", group(c, 1), group(c, 2)))
    });
    let text = sub(&SECRET_ASSIGNMENT, &text, &mut n, |c| {
        let value = group(c, 3);
        // Valores que são chamadas de função (`readPassword()`) são código, não segredo.
        (!is_count(group(c, 1), value) && !value.starts_with(REDACTED) && !value.contains('('))
            .then(|| format!("{}{}{REDACTED}", group(c, 1), group(c, 2)))
    });
    (text, n)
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

/// Para código-fonte: bem mais conservadora, para não destruir identificadores.
pub fn redact_code(text: &str) -> String {
    redact_code_counted(text).0
}

pub fn redact_code_counted(text: &str) -> (String, usize) {
    let mut n = 0usize;
    let original = text;
    let text = sub(&DASHED_KEY, original, &mut n, |c| {
        let m = c.get(0)?;
        let has_digit = m.as_str().chars().any(|ch| ch.is_ascii_digit());
        (has_digit && !continues_name(original, m.start())).then(|| REDACTED.to_string())
    });
    let text = mask_formats(&text, &mut n);
    let text = sub(&SECRET_LITERAL, &text, &mut n, |c| {
        let value = group(c, 3);
        let plausible = value.chars().any(|ch| ch.is_ascii_alphabetic())
            && value.chars().any(|ch| ch.is_ascii_digit())
            && !is_match(&PLAIN_URL, value);
        let quote = group(c, 2);
        plausible.then(|| format!("{}{quote}{REDACTED}{quote}", group(c, 1)))
    });
    (text, n)
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub fn is_config_file(path: &str) -> bool {
    let name = basename(path);
    is_match(&CONFIG_ENDING, name) || is_match(&CONFIG_NAME, name)
}

/// Escolhe a máscara pelo tipo do arquivo: código recebe `redact_code`;
/// arquivos de configuração recebem também `redact_secrets`.
pub fn redact_file(path: &str, text: &str) -> String {
    redact_file_counted(path, text).0
}

pub fn redact_file_counted(path: &str, text: &str) -> (String, usize) {
    let (out, mut n) = redact_code_counted(text);
    if is_config_file(path) {
        let (out, m) = redact_secrets_counted(&out);
        n += m;
        return (out, n);
    }
    (out, n)
}
