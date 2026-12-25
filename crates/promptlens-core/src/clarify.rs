//! Detecta lacunas reais no pedido antes de Melhorar e gera até 3 perguntas curtas (R7).
//!
//! Função pura, zero chamada paga. Espelho byte-a-byte de `Clarify.kt`; os dois rodam os casos de
//! `docs/qa/refinamento/perguntas-casos.json`.

use crate::prompts::{is_bare_command, sdd_phase_hint};

const MAX_QUESTIONS: usize = 3;

const SWARM_PREFIXES: &[&str] = &["/swarm", "/boost", "/teamwork", "@subagent"];
const SDD_PREFIXES: &[&str] = &[
    "/speckit.",
    "/speckit-",
    "/openspec.",
    "/openspec:",
    "/openspec-",
];

const KNOWN_EXTENSIONS: &[&str] = &[
    ".rs", ".kt", ".ts", ".tsx", ".js", ".py", ".md", ".json", ".xml", ".sql", ".yaml", ".yml",
    ".toml",
];

const TARGET_NOUNS: &[&str] = &[
    "tela",
    "arquivo",
    "módulo",
    "modulo",
    "função",
    "funcao",
    "endpoint",
    "componente",
    "tabela",
    "classe",
    "screen",
    "file",
    "module",
    "function",
    "component",
    "table",
    "class",
];

const TARGET_CONNECTORS: &[&str] = &["de", "do", "da", "dos", "das", "of"];

const TARGET_STOPWORDS: &[&str] = &[
    "de", "do", "da", "dos", "das", "em", "no", "na", "o", "a", "os", "as", "e", "ou", "que",
    "com", "para", "por", "sem", "não", "nao", "apenas", "somente", "the", "of", "in", "on", "to",
    "for", "and", "or", "that", "with", "without", "from", "is", "are", "this", "it", "um", "uma",
    "while", "when", "before", "after", "only",
];

const DONE_KEYWORDS: &[&str] = &[
    "teste",
    "testes",
    "rodar",
    "passar",
    "retornar",
    "exibir",
    "mostrar",
    "pronto quando",
    "esperado",
    "deveria",
    "test",
    "tests",
    "run ",
    "pass",
    "return",
    "show",
    "display",
    "done when",
    "expected",
    "should ",
];

const BUG_KEYWORDS: &[&str] = &[
    "bug", "erro", "falha", "quebr", "crash", "fix", "broken", "fail", "error",
];

const BROAD_CHANGE_KEYWORDS: &[&str] = &[
    "refator",
    "refactor",
    "reestrutur",
    "migrar",
    "migrate",
    "otimiz",
    "optimiz",
    "melhorar",
    "improve",
    "reescrev",
    "rewrite",
];

const SCOPE_RESTRICTION_KEYWORDS: &[&str] = &[
    "não ", "nao ", "sem ", "manter", "preservar", "apenas ", "somente ", "only ", "do not",
    "don't", "without ", "keep ", "preserve", "must not",
];

const EDGE_CHARS: &[char] = &[
    '(', '[', '{', '"', '\'', '“', '‘', '«', '<', '`', ')', ']', '}', '”', '’', '»', '>', ',', ';',
    ':', '!', '?', '.',
];

/// Tipo da pergunta de esclarecimento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClarifyKind {
    Target,
    ExpectedOrDone,
    ScopeBoundary,
}

impl ClarifyKind {
    /// Nome estável usado nos casos JSON e nos testes de paridade com Kotlin.
    pub fn as_str(self) -> &'static str {
        match self {
            ClarifyKind::Target => "target",
            ClarifyKind::ExpectedOrDone => "expected_or_done",
            ClarifyKind::ScopeBoundary => "scope_boundary",
        }
    }
}

/// Pergunta curta gerada localmente quando falta informação que muda o resultado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClarifyQuestion {
    pub kind: ClarifyKind,
    pub prompt: String,
}

fn is_pt(lang: &str) -> bool {
    lang.trim().to_ascii_lowercase().starts_with("pt")
}

fn is_skip_command(trimmed: &str) -> bool {
    if is_bare_command(trimmed, &[]) {
        return true;
    }
    let first = trimmed.split_whitespace().next().unwrap_or("");
    let lower = first.to_ascii_lowercase();
    if SWARM_PREFIXES.contains(&lower.as_str()) {
        return true;
    }
    if SDD_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    sdd_phase_hint(Some(first), None).is_some()
}

fn has_backtick_snippet(text: &str) -> bool {
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else {
            return false;
        };
        if !after[..end].trim().is_empty() {
            return true;
        }
        rest = &after[end + 1..];
    }
    false
}

fn trim_edge(token: &str) -> &str {
    token.trim_matches(|c: char| EDGE_CHARS.contains(&c))
}

fn has_slash_path(token: &str) -> bool {
    for sep in ['/', '\\'] {
        if let Some(pos) = token.find(sep) {
            let before = &token[..pos];
            let after = &token[pos + 1..];
            if before.chars().any(|c| c.is_ascii_alphanumeric())
                && after.chars().any(|c| c.is_ascii_alphanumeric())
            {
                return true;
            }
        }
    }
    false
}

fn has_known_extension(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    KNOWN_EXTENSIONS
        .iter()
        .any(|ext| lower.len() > ext.len() && lower.ends_with(ext))
}

fn has_concrete_reference(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("http://") || lower.contains("https://") {
        return true;
    }
    if has_backtick_snippet(text) {
        return true;
    }
    text.split_whitespace().any(|raw| {
        let tok = trim_edge(raw);
        has_slash_path(tok) || has_known_extension(tok)
    })
}

fn is_identifier_word(word: &str) -> bool {
    !TARGET_STOPWORDS.contains(&word) && word.chars().filter(|c| c.is_alphanumeric()).count() >= 2
}

fn has_named_target(text: &str) -> bool {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| trim_edge(w).to_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    for (i, w) in words.iter().enumerate() {
        if !TARGET_NOUNS.contains(&w.as_str()) {
            continue;
        }
        if let Some(next) = words.get(i + 1) {
            if is_identifier_word(next) {
                return true;
            }
            if TARGET_CONNECTORS.contains(&next.as_str())
                && words.get(i + 2).is_some_and(|w2| is_identifier_word(w2))
            {
                return true;
            }
        }
    }
    false
}

fn has_any(lower: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|k| lower.contains(k))
}

fn sentence_or_line_count(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut count = 0usize;
    let mut has_content = false;
    for (i, &c) in chars.iter().enumerate() {
        if matches!(c, '\n' | '!' | '?') {
            if has_content {
                count += 1;
                has_content = false;
            }
        } else if c == '.' && chars.get(i + 1).is_none_or(|n| n.is_whitespace()) {
            if has_content {
                count += 1;
                has_content = false;
            }
        } else if !c.is_whitespace() {
            has_content = true;
        }
    }
    if has_content {
        count += 1;
    }
    count
}

fn question_text(kind: ClarifyKind, is_bug: bool, pt: bool) -> &'static str {
    match (kind, pt) {
        (ClarifyKind::Target, true) => "Onde exatamente mexer (arquivo, tela ou módulo)?",
        (ClarifyKind::Target, false) => {
            "Where exactly should this change happen (file, screen, or module)?"
        }
        (ClarifyKind::ExpectedOrDone, true) if is_bug => {
            "O que acontece hoje e qual deveria ser o comportamento esperado?"
        }
        (ClarifyKind::ExpectedOrDone, false) if is_bug => {
            "What happens today, and what should happen instead?"
        }
        (ClarifyKind::ExpectedOrDone, true) => {
            "Como você vai conferir que está pronto (teste, comando ou comportamento)?"
        }
        (ClarifyKind::ExpectedOrDone, false) => {
            "How will you verify it is done (test, command, or behavior)?"
        }
        (ClarifyKind::ScopeBoundary, true) => {
            "Há algo que não pode mudar (API, comportamento ou arquivos fora do escopo)?"
        }
        (ClarifyKind::ScopeBoundary, false) => {
            "Is there anything that must not change (API, behavior, or out-of-scope files)?"
        }
    }
}

/// Retorna até 3 perguntas curtas quando o pedido tem lacunas reais que mudam o resultado.
pub fn clarify_questions(prompt: &str, is_continuation: bool, lang: &str) -> Vec<ClarifyQuestion> {
    let trimmed = prompt.trim();
    if is_continuation || trimmed.is_empty() || is_skip_command(trimmed) {
        return Vec::new();
    }

    let lower = trimmed.to_lowercase();
    let has_ref = has_concrete_reference(trimmed);
    let done_ok = has_any(&lower, DONE_KEYWORDS);
    let word_count = trimmed.split_whitespace().count();
    let segments = sentence_or_line_count(trimmed);

    if has_ref && (done_ok || (word_count >= 28 && segments >= 2)) {
        return Vec::new();
    }

    let pt = is_pt(lang);
    let target_ok = has_ref || has_named_target(trimmed);
    let is_bug = has_any(&lower, BUG_KEYWORDS);
    let broad = has_any(&lower, BROAD_CHANGE_KEYWORDS);
    let has_restriction = has_any(&lower, SCOPE_RESTRICTION_KEYWORDS);

    let mut out = Vec::new();
    if !target_ok {
        out.push(ClarifyQuestion {
            kind: ClarifyKind::Target,
            prompt: question_text(ClarifyKind::Target, is_bug, pt).to_string(),
        });
    }
    if !done_ok {
        out.push(ClarifyQuestion {
            kind: ClarifyKind::ExpectedOrDone,
            prompt: question_text(ClarifyKind::ExpectedOrDone, is_bug, pt).to_string(),
        });
    }
    if (!target_ok || broad) && !has_restriction {
        out.push(ClarifyQuestion {
            kind: ClarifyKind::ScopeBoundary,
            prompt: question_text(ClarifyKind::ScopeBoundary, is_bug, pt).to_string(),
        });
    }
    out.truncate(MAX_QUESTIONS);
    out
}

/// Anexa ao pedido original somente as respostas não vazias.
pub fn apply_clarify_answers(
    original: &str,
    answers: &[(ClarifyQuestion, String)],
    lang: &str,
) -> String {
    let filled: Vec<(&str, &str)> = answers
        .iter()
        .filter_map(|(q, a)| {
            let trimmed = a.trim();
            (!trimmed.is_empty()).then_some((q.prompt.as_str(), trimmed))
        })
        .collect();
    if filled.is_empty() {
        return original.to_string();
    }
    let header = if is_pt(lang) {
        "\n\nEsclarecimentos:"
    } else {
        "\n\nClarifications:"
    };
    let mut out = String::with_capacity(original.len() + header.len() + filled.len() * 64);
    out.push_str(original);
    out.push_str(header);
    for (prompt, answer) in filled {
        out.push_str("\n- ");
        out.push_str(prompt);
        out.push_str(": ");
        out.push_str(answer);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const CASES: &str = include_str!("../../../docs/qa/refinamento/perguntas-casos.json");

    fn kind_from_str(s: &str) -> ClarifyKind {
        match s {
            "target" => ClarifyKind::Target,
            "expected_or_done" => ClarifyKind::ExpectedOrDone,
            "scope_boundary" => ClarifyKind::ScopeBoundary,
            other => panic!("kind desconhecido: {other}"),
        }
    }

    #[test]
    fn casos_compartilhados_batem_com_o_esperado() {
        let cases: Value = serde_json::from_str(CASES).expect("JSON válido");
        let cases = cases.as_array().expect("lista de casos");
        assert!(cases.len() >= 10, "são pelo menos 10 casos");
        let mut failures = Vec::new();
        for case in cases {
            let id = case["id"].as_str().expect("id");
            let lang = case["lang"].as_str().expect("lang");
            if case.get("kind_test").and_then(Value::as_str) == Some("apply") {
                let original = case["original"].as_str().expect("original");
                let answers: Vec<(ClarifyQuestion, String)> = case["answers"]
                    .as_array()
                    .expect("answers")
                    .iter()
                    .map(|item| {
                        (
                            ClarifyQuestion {
                                kind: kind_from_str(item["kind"].as_str().expect("kind")),
                                prompt: item["prompt"].as_str().expect("prompt").to_string(),
                            },
                            item["answer"].as_str().expect("answer").to_string(),
                        )
                    })
                    .collect();
                let got = apply_clarify_answers(original, &answers, lang);
                let want = case["expected_applied"]
                    .as_str()
                    .expect("expected_applied");
                if got != want {
                    failures.push(format!("{id}: obtido {got:?}, esperado {want:?}"));
                }
                continue;
            }
            let prompt = case["prompt"].as_str().expect("prompt");
            let is_continuation = case["is_continuation"].as_bool().expect("is_continuation");
            let got: Vec<(String, String)> = clarify_questions(prompt, is_continuation, lang)
                .into_iter()
                .map(|q| (q.kind.as_str().to_string(), q.prompt))
                .collect();
            let want: Vec<(String, String)> = case["expected"]
                .as_array()
                .expect("expected")
                .iter()
                .map(|item| {
                    (
                        item["kind"].as_str().expect("kind").to_string(),
                        item["prompt"].as_str().expect("prompt").to_string(),
                    )
                })
                .collect();
            assert!(got.len() <= MAX_QUESTIONS, "{id}: excedeu limite de 3");
            if got != want {
                failures.push(format!("{id}: obtido {got:?}, esperado {want:?}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
