//! Busca de relevância de código (port de `src/context/relevance.ts`).

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

/// Palavra-chave com peso (5 = caminho/identificador explícito ... 1 = palavra comum).
#[derive(Debug, Clone, PartialEq)]
pub struct Weighted {
    pub word: String,
    pub weight: u8,
}

impl Weighted {
    pub fn new(word: &str, weight: u8) -> Self {
        Self {
            word: word.to_string(),
            weight,
        }
    }
}

/// Fator aplicado ao peso: `>=4` vale 1, `>=2` vale 0,6, senão 0,35.
pub fn keyword_factor(weight: u8) -> f64 {
    if weight >= 4 {
        1.0
    } else if weight >= 2 {
        0.6
    } else {
        0.35
    }
}

/// Stop words (EN + VI + algumas PT/ES comuns em prompts).
static STOP: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        // EN
        "the",
        "and",
        "for",
        "with",
        "that",
        "this",
        "from",
        "into",
        "have",
        "has",
        "was",
        "were",
        "are",
        "but",
        "not",
        "you",
        "your",
        "all",
        "any",
        "can",
        "could",
        "would",
        "should",
        "will",
        "just",
        "also",
        "than",
        "then",
        "them",
        "they",
        "their",
        "there",
        "here",
        "when",
        "what",
        "which",
        "who",
        "how",
        "why",
        "where",
        "does",
        "did",
        "doing",
        "done",
        "been",
        "being",
        "its",
        "our",
        "out",
        "off",
        "too",
        "very",
        "some",
        "more",
        "most",
        "such",
        "only",
        "own",
        "same",
        "make",
        "made",
        "want",
        "need",
        "needs",
        "like",
        "let",
        "lets",
        "get",
        "got",
        "use",
        "using",
        "used",
        "please",
        "fix",
        "add",
        "change",
        "update",
        "remove",
        "show",
        "see",
        "look",
        "check",
        "try",
        "help",
        "now",
        "still",
        "again",
        "about",
        "after",
        "before",
        "over",
        "under",
        "does",
        "dont",
        "cant",
        "wont",
        "isnt",
        "thing",
        "things",
        "something",
        "stuff",
        // VI
        "của",
        "và",
        "các",
        "những",
        "một",
        "được",
        "không",
        "trong",
        "cho",
        "khi",
        "với",
        "này",
        "đó",
        "để",
        "thì",
        "là",
        "có",
        "bị",
        "đã",
        "đang",
        "sẽ",
        "rồi",
        "nhé",
        "giúp",
        "mình",
        "tôi",
        "bạn",
        "xoá",
        "xóa",
        "sửa",
        "lỗi",
        "kiểm",
        "tra",
        "lại",
        "trang",
        "hãy",
        "vào",
        "ra",
        "lên",
        "xuống",
        "nhưng",
        "nếu",
        "vì",
        "nên",
        "cũng",
        "còn",
        "thêm",
        "bớt",
        "đổi",
        "làm",
        "cần",
        "muốn",
        "thử",
        "xem",
        "nào",
        "gì",
        "sao",
        "đây",
        "kia",
        "ơi",
        "thôi",
        "luôn",
        "hết",
        "từ",
        "tới",
        "theo",
        "bằng",
        "hay",
        "hoặc",
        "mà",
        "ở",
        "trên",
        "dưới",
        "sau",
        "trước",
        "qua",
        "nữa",
        "vẫn",
        "chưa",
    ]
    .into_iter()
    .collect()
});

fn re(p: &str) -> Regex {
    Regex::new(p).unwrap_or_else(|e| panic!("regex inválida `{p}`: {e}"))
}

static BACKTICK: LazyLock<Regex> = LazyLock::new(|| re(r"`([^`]{2,80})`"));
static PATH_RE: LazyLock<Regex> = LazyLock::new(|| re(r"[\p{L}@.\-]*[/\\][\p{L}@./\\\-]+"));
static FILE_RE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\b[\p{L}\d_-]+(?:\.[\p{L}\d_-]+)*\.(?:ts|tsx|js|jsx|py|go|rs|java|kt|rb|php|cs|vue|svelte|css|scss|md|json|yaml|yml|toml|sql)\b",
    )
});
static DOTTED: LazyLock<Regex> = LazyLock::new(|| re(r"[\p{L}_$][\w$]*(?:\.[\w$]+){1,4}"));
static EXT_END: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\.(?:ts|tsx|js|jsx|py|go|rs|java|kt|rb|php|cs|vue|svelte|css|scss|md|json|yaml|yml|toml|sql)$",
    )
});
static IDENT_SHAPE: LazyLock<Regex> = LazyLock::new(|| re(r"[a-z][A-Z]|_|^[A-Z][a-z]+[A-Z]"));
static DIGITS: LazyLock<Regex> = LazyLock::new(|| re(r"^\d+$"));

/// Ideogramas CJK/kana separam palavras (o texto chinês não tem espaços).
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF)
}

fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if (c.is_alphanumeric() || c == '_') && !is_cjk(c) {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Parte `fooBarBaz`/`foo_bar` em `foo`, `bar`, `baz`.
fn split_identifier(word: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    for c in word.chars() {
        if c == '_' {
            if !cur.is_empty() {
                parts.push(std::mem::take(&mut cur));
            }
        } else if c.is_uppercase() && !cur.is_empty() {
            parts.push(std::mem::take(&mut cur));
            cur.push(c);
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    parts
}

struct Acc(HashMap<String, u8>);

impl Acc {
    fn add(&mut self, word: &str, weight: u8) {
        let key = word.trim().to_lowercase();
        if key.chars().count() < 3 || STOP.contains(key.as_str()) || DIGITS.is_match(&key) {
            return;
        }
        let e = self.0.entry(key).or_insert(0);
        *e = (*e).max(weight);
    }
}

/// Extrai até `max` palavras-chave ponderadas do prompt, ordenadas por peso e,
/// em empate, pelas mais longas.
pub fn weighted_keywords(prompt: &str, max: usize) -> Vec<Weighted> {
    let text: String = prompt.nfc().collect();
    // Caminhos e arquivos não podem "vazar" para dentro de texto CJK colado a eles.
    let flat: String = text
        .chars()
        .map(|c| if is_cjk(c) { ' ' } else { c })
        .collect();
    let mut acc = Acc(HashMap::new());

    for c in BACKTICK.captures_iter(&text) {
        if let Some(m) = c.get(1) {
            acc.add(m.as_str(), 5);
        }
    }
    for m in PATH_RE.find_iter(&flat) {
        let path = m.as_str().replace('\\', "/");
        let path = path.trim_start_matches("./").trim_matches('/');
        if path.is_empty() {
            continue;
        }
        acc.add(path, 5);
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if let Some(base) = segments.last() {
            acc.add(base, 4);
        }
        for dir in segments.iter().take(segments.len().saturating_sub(1)) {
            acc.add(dir, 2);
        }
    }
    for m in FILE_RE.find_iter(&flat) {
        acc.add(m.as_str(), 5);
    }
    for m in DOTTED.find_iter(&flat) {
        let s = m.as_str();
        if !EXT_END.is_match(s) {
            acc.add(s, 5);
        }
    }
    for tok in tokens(&text) {
        if tok.chars().count() < 3 {
            continue;
        }
        if IDENT_SHAPE.is_match(&tok) {
            acc.add(&tok, 4);
            for part in split_identifier(&tok) {
                acc.add(&part, 2);
            }
        } else if tok.chars().count() >= 6 {
            acc.add(&tok, 2);
        } else {
            acc.add(&tok, 1);
        }
    }
    let mut list: Vec<Weighted> = acc
        .0
        .into_iter()
        .map(|(word, weight)| Weighted { word, weight })
        .collect();
    list.sort_by(|a, b| {
        b.weight
            .cmp(&a.weight)
            .then(b.word.chars().count().cmp(&a.word.chars().count()))
            .then(a.word.cmp(&b.word))
    });
    list.truncate(max);
    list
}

/// Alvos de grep: palavras com 4+ letras, no máximo 8.
pub fn grep_targets(keywords: &[Weighted]) -> Vec<Weighted> {
    keywords
        .iter()
        .filter(|k| k.word.chars().count() >= 4)
        .take(8)
        .cloned()
        .collect()
}

/// Limite de document frequency acima do qual um termo é comum demais para pontuar.
pub(crate) fn max_content_df(total_files: usize) -> usize {
    20f64.max(total_files as f64 * 0.05).floor() as usize
}

/// Pontuação por conteúdo (TF-IDF simplificado): `per_word` traz, para cada
/// palavra, a contagem de linhas com acerto por arquivo.
pub fn content_scores(
    per_word: &[(Weighted, HashMap<String, usize>)],
    total_files: usize,
) -> HashMap<String, f64> {
    let mut scores: HashMap<String, f64> = HashMap::new();
    let total = total_files as f64;
    let max_df = max_content_df(total_files);
    for (kw, counts) in per_word {
        let df = counts.len();
        if df == 0 || df > max_df {
            continue;
        }
        let k = keyword_factor(kw.weight);
        let idf = ((total + 1.0) / (df as f64 + 1.0)).ln();
        for (path, &count) in counts {
            *scores.entry(path.clone()).or_default() += k * idf * (1.0 + (count as f64).ln());
        }
    }
    scores
}

static LOW_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)(^|/)(test-fixtures|fixtures|__snapshots__|snapshots|migrations|generated|locales?|i18n)/",
    )
});
static TEST_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)(\.|_)(test|spec)\.|(^|/)tests?/"));
static PROSE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\.(md|mdx|rst|txt)$"));
static SPEC_OR_DOC: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^(?:docs|specs|openspec|\.openspec|\.specify/memory|_bmad-output)/"));
static TESTS_IN_PROMPT: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\btest|spec|kiểm thử"));

pub fn prompt_mentions_tests(prompt: &str) -> bool {
    TESTS_IN_PROMPT.is_match(prompt)
}

/// Arquivos de prosa só entram no pool quando estão em pastas de docs/specs.
pub fn is_candidate(path: &str) -> bool {
    !super::files::is_binary_path(path) && (!PROSE.is_match(path) || SPEC_OR_DOC.is_match(path))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    pub path: String,
    pub score: f64,
}

struct PrecomputedKeyword<'a> {
    word: &'a str,
    factor: f64,
    has_slash: bool,
    dir_mid: String,
    dir_prefix: String,
}

/// Pontuação do caminho para uma palavra (só a primeira condição que casa vale).
fn path_score(lower: &str, name: &str, stem: &str, kw: &PrecomputedKeyword<'_>) -> f64 {
    let word = kw.word;
    let k = kw.factor;
    if kw.has_slash && lower.ends_with(word) {
        12.0
    } else if name == word {
        10.0 * k
    } else if stem == word {
        8.0 * k
    } else if stem.contains(word) {
        4.0 * k
    } else if lower.contains(kw.dir_mid.as_str()) || lower.starts_with(kw.dir_prefix.as_str()) {
        3.0 * k
    } else if lower.contains(word) {
        k
    } else {
        0.0
    }
}

/// Ordena os arquivos por relevância (maior primeiro; empate: caminho mais curto).
pub fn score_files(
    files: &[String],
    keywords: &[Weighted],
    content: &HashMap<String, f64>,
    changed: &HashSet<String>,
    prompt_mentions_tests: bool,
) -> Vec<Scored> {
    let precomputed: Vec<PrecomputedKeyword<'_>> = keywords
        .iter()
        .map(|kw| {
            let word = kw.word.as_str();
            PrecomputedKeyword {
                word,
                factor: keyword_factor(kw.weight),
                has_slash: word.contains('/'),
                dir_mid: format!("/{word}/"),
                dir_prefix: format!("{word}/"),
            }
        })
        .collect();
    let mut lower_buf = String::new();
    let mut out = Vec::new();
    for path in files {
        let lower: &str = if path
            .bytes()
            .all(|b| b.is_ascii() && !b.is_ascii_uppercase())
        {
            path.as_str()
        } else {
            lower_buf.clear();
            if path.is_ascii() {
                lower_buf.push_str(path);
                lower_buf.make_ascii_lowercase();
            } else {
                for ch in path.chars() {
                    lower_buf.extend(ch.to_lowercase());
                }
            }
            lower_buf.as_str()
        };
        let name = lower.rsplit('/').next().unwrap_or(lower);
        let stem = match name.rfind('.') {
            Some(i) if i > 0 => &name[..i],
            _ => name,
        };
        let mut score: f64 = precomputed
            .iter()
            .map(|kw| path_score(lower, name, stem, kw))
            .sum();
        score += content.get(path).copied().unwrap_or(0.0).min(24.0);
        if changed.contains(path) {
            score += if score > 0.0 { 4.0 } else { 1.5 };
        }
        if score <= 0.0 {
            continue;
        }
        if LOW_VALUE.is_match(path) {
            score *= 0.4;
        }
        if TEST_FILE.is_match(path) && !prompt_mentions_tests {
            score *= 0.6;
        }
        out.push(Scored {
            path: path.clone(),
            score,
        });
    }
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.path.len().cmp(&b.path.len()))
            .then(a.path.cmp(&b.path))
    });
    out
}
