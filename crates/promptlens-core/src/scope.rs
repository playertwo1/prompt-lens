//! Ajuste local e reversível de amplitude/escopo do pedido (CPS26).
//!
//! Funções 100% puras: zero chamadas de modelo, zero rede, zero gravação.

use crate::i18n::Lang;
use crate::prompts::detect_language;
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// Modos de amplitude do pedido, na ordem do contrato CPS26.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScopeMode {
    Essencial,
    Equilibrado,
    Expandido,
    Livre,
}

impl ScopeMode {
    pub const ALL: [Self; 4] = [
        Self::Essencial,
        Self::Equilibrado,
        Self::Expandido,
        Self::Livre,
    ];
}

/// Trechos literais do pedido separados em requisitos, limites/exclusões e sugestões.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopeParts {
    pub requirements: Vec<String>,
    pub exclusions: Vec<String>,
    pub suggestions: Vec<String>,
}

const WHOLE_EXCLUSION_PREFIXES: &[&str] =
    &["do not", "don't", "never", "avoid", "nunca", "evite", "nao"];

const MID_EXCLUSION_MARKERS: &[&str] = &[
    "but do not",
    "but don't",
    "without",
    "mas nao",
    "and do not",
    "and don't",
    "e nao",
    "except",
    "exceto",
    "sem",
];

const SUGGESTION_MARKERS: &[&str] = &[
    "nice to have",
    "if possible",
    "se possivel",
    "seria bom",
    "se der",
    "opcional",
    "optional",
    "talvez",
    "maybe",
];

// Imperativos que, depois de um limite, começam uma ordem nova ("sem mexer no menu, e rode os
// testes"). Lista fechada de propósito: na dúvida o trecho continua inteiro no limite.
const ORDER_VERBS_PT: &str = "adicione|ajuste|apague|atualize|avalie|commite|compare|compile|confira|corrija|crie|descreva|documente|entregue|envie|escreva|execute|explique|faca|gere|instale|liste|mantenha|mostre|mova|mude|proponha|publique|refatore|remova|renomeie|resuma|revise|rode|substitua|teste|traduza|troque|use|valide|verifique";
/// Sem vírgula, só os verbos que não se confundem com substantivo ("sem mudar código e teste").
const ORDER_VERBS_PT_STRICT: &str = "adicione|ajuste|apague|atualize|avalie|commite|compare|compile|confira|corrija|crie|descreva|documente|entregue|envie|escreva|explique|faca|gere|instale|liste|mantenha|mostre|mova|mude|proponha|publique|refatore|remova|renomeie|resuma|revise|rode|substitua|traduza|troque|valide|verifique";
const ORDER_VERBS_EN: &str = "add|check|compare|create|delete|deploy|describe|explain|fix|list|make|move|publish|remove|rename|replace|run|send|show|summarize|translate|update|use|validate|verify|write";

/// Ordem nova depois de vírgula, válida para qualquer limite.
static ORDER_AFTER_COMMA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r",\s*((?:(?:(?:(?:e|mas)\s+)?(?:depois|entao|em\s+seguida)|e|mas)\s+(?:{ORDER_VERBS_PT})|(?:(?:(?:and|but)\s+)?then|but)\s+(?:{ORDER_VERBS_EN}))\b)"
    ))
    .unwrap()
});
/// Depois de "sem"/"without", o imperativo não se confunde com o verbo do limite.
static ORDER_AFTER_WITHOUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"\s(e\s+(?:depois\s+)?(?:{ORDER_VERBS_PT_STRICT})\b)|,\s*(and\s+(?:{ORDER_VERBS_EN})\b)"
    ))
    .unwrap()
});
/// Marcador de sugestão depois de vírgula: separa o que é obrigatório do que é opcional.
static SUGGESTION_AFTER_COMMA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r",\s*((?:(?:e|mas|and|but)\s+)?(?:{}))\b",
        SUGGESTION_MARKERS.join("|").replace(' ', r"\s+")
    ))
    .unwrap()
});
static ORDER_AFTER_SUGGESTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*,\s*((?:e|mas|depois|and|but|then)\s)").unwrap());

const CONTINUATION_FILLERS: &[&str] = &["sim", "ok", "pode", "yes"];
const CONTINUATION_SINGLE: &[&str] = &[
    "continue",
    "continua",
    "continuar",
    "prossiga",
    "segue",
    "seguir",
    "siga",
    "proceed",
];

/// Normaliza sem acentos e em minúsculas, colapsando espaços seguidos em `' '` e mantendo um mapa
/// de cada byte da string normalizada para o byte de início correspondente em `original`.
fn fold_with_byte_map(original: &str) -> (String, Vec<usize>) {
    let mut folded = String::with_capacity(original.len());
    let mut byte_map = Vec::with_capacity(original.len() + 1);
    for (orig_idx, ch) in original.char_indices() {
        if ch.is_whitespace() {
            if !folded.is_empty() && !folded.ends_with(' ') {
                folded.push(' ');
                byte_map.push(orig_idx);
            }
            continue;
        }
        // Apóstrofo tipográfico vale como o simples ("don’t").
        let ch = if ch == '’' { '\'' } else { ch };
        decompose_canonical(ch, |base| {
            if is_combining_mark(base) {
                return;
            }
            for lc in base.to_lowercase() {
                let start = folded.len();
                folded.push(lc);
                for _ in start..folded.len() {
                    byte_map.push(orig_idx);
                }
            }
        });
    }
    byte_map.push(original.len());
    (folded, byte_map)
}

fn fold_plain(text: &str) -> String {
    fold_with_byte_map(text).0
}

fn clean_clause(raw: &str) -> &str {
    raw.trim().trim_end_matches(['.', ';', '!', '?']).trim()
}

/// Tira o marcador de lista (`- `, `* `, `• `, `1) `) para o limite de um item ser reconhecido.
fn strip_list_marker(clause: &str) -> &str {
    let rest = clause.strip_prefix(['-', '*', '•']).or_else(|| {
        let digits = clause.trim_start_matches(|c: char| c.is_ascii_digit());
        (digits.len() < clause.len())
            .then(|| digits.strip_prefix(')'))
            .flatten()
    });
    match rest {
        Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => rest.trim(),
        _ => clause,
    }
}

fn clean_split_prefix(raw: &str) -> &str {
    raw.trim()
        .trim_end_matches(['.', ';', '!', '?', ',', ':'])
        .trim()
}

fn split_clauses(text: &str) -> Vec<&str> {
    let mut clauses = Vec::new();
    let mut start = 0usize;
    let mut iter = text.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        if ch == '\n' {
            clauses.push(&text[start..idx]);
            start = idx + 1;
        } else if matches!(ch, '.' | ';' | '!' | '?') {
            let next_is_space_or_end = iter.peek().is_none_or(|&(_, next)| next.is_whitespace());
            if next_is_space_or_end {
                let end = idx + ch.len_utf8();
                clauses.push(&text[start..end]);
                start = end;
            }
        }
    }
    if start < text.len() {
        clauses.push(&text[start..]);
    }
    clauses
}

fn has_left_word_boundary(folded: &str, byte_pos: usize) -> bool {
    folded[..byte_pos]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric())
}

fn has_right_word_boundary(folded: &str, end_byte_pos: usize) -> bool {
    folded[end_byte_pos..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_alphanumeric())
}

fn starts_with_whole_exclusion(folded: &str) -> bool {
    WHOLE_EXCLUSION_PREFIXES.iter().any(|prefix| {
        folded
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphanumeric()))
    })
}

fn find_earliest_mid_exclusion(folded: &str) -> Option<usize> {
    let mut best: Option<usize> = None;
    for marker in MID_EXCLUSION_MARKERS {
        let mut search_from = 0usize;
        while let Some(rel) = folded[search_from..].find(marker) {
            let pos = search_from + rel;
            let after = pos + marker.len();
            if has_left_word_boundary(folded, pos) && folded[after..].starts_with(' ') {
                best = Some(best.map_or(pos, |cur| cur.min(pos)));
                break;
            }
            search_from = pos + 1;
        }
    }
    best
}

fn contains_suggestion_marker(folded: &str) -> bool {
    for marker in SUGGESTION_MARKERS {
        let mut search_from = 0usize;
        while let Some(rel) = folded[search_from..].find(marker) {
            let pos = search_from + rel;
            let after = pos + marker.len();
            if has_left_word_boundary(folded, pos) && has_right_word_boundary(folded, after) {
                return true;
            }
            search_from = pos + 1;
        }
    }
    false
}

fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

/// Onde o limite termina e começa uma ordem nova ou uma sugestão, em bytes de `folded`.
fn find_exclusion_end(folded: &str) -> Option<usize> {
    let without = ["sem", "exceto", "without", "except"]
        .iter()
        .any(|m| folded.starts_with(m) && has_right_word_boundary(folded, m.len()));
    let start_of = |re: &Regex| {
        re.captures(folded)
            .and_then(|c| c.iter().skip(1).flatten().next().map(|m| m.start()))
    };
    let suggestion = SUGGESTION_AFTER_COMMA
        .captures(folded)
        .and_then(|c| c.get(1))
        .filter(|m| has_words(&folded[m.end()..]))
        .map(|m| m.start());
    [
        start_of(&ORDER_AFTER_COMMA),
        start_of(&ORDER_AFTER_WITHOUT).filter(|_| without),
        suggestion,
    ]
    .into_iter()
    .flatten()
    .min()
}

/// Limite até o fim, ou até uma ordem ou sugestão nova, que é classificada à parte.
fn push_exclusion(clause: &str, parts: &mut ScopeParts) {
    let (folded, byte_map) = fold_with_byte_map(clause);
    let end = find_exclusion_end(&folded).map_or(clause.len(), |pos| byte_map[pos]);
    let limit = clean_split_prefix(&clause[..end]);
    if !limit.is_empty() {
        parts.exclusions.push(limit.to_string());
    }
    if end < clause.len() {
        classify_clause(clause[end..].trim(), parts);
    }
}

/// Trecho sem limite: requisito, sugestão ou os dois separados pelo marcador depois da vírgula.
fn push_wanted(clause: &str, parts: &mut ScopeParts) {
    let (folded, byte_map) = fold_with_byte_map(clause);
    if let Some(marker) = SUGGESTION_AFTER_COMMA
        .captures(&folded)
        .and_then(|c| c.get(1))
        .filter(|m| has_words(&folded[m.end()..]))
    {
        let after = &folded[marker.end()..];
        if let Some(next) = ORDER_AFTER_SUGGESTION
            .captures(after)
            .and_then(|c| c.get(1))
        {
            // "troque X, se der, e revise Y": o marcador vale para X.
            let suggestion = clean_split_prefix(&clause[..byte_map[marker.end()]]);
            parts.suggestions.push(suggestion.to_string());
            push_wanted(
                clause[byte_map[marker.end() + next.start()]..].trim(),
                parts,
            );
        } else {
            // "troque X, se der, revise Y": o marcador vale para Y.
            let start = byte_map[marker.start()];
            push_wanted(clean_split_prefix(&clause[..start]), parts);
            parts.suggestions.push(clause[start..].trim().to_string());
        }
        return;
    }
    if !has_words(&folded) {
        return;
    }
    if contains_suggestion_marker(&folded) {
        parts.suggestions.push(clause.to_string());
    } else {
        parts.requirements.push(clause.to_string());
    }
}

fn classify_clause(clause: &str, parts: &mut ScopeParts) {
    let (folded, byte_map) = fold_with_byte_map(clause);
    if starts_with_whole_exclusion(&folded) {
        push_exclusion(clause, parts);
    } else if let Some(pos) = find_earliest_mid_exclusion(&folded) {
        let split = byte_map[pos];
        push_wanted(clean_split_prefix(&clause[..split]), parts);
        push_exclusion(clean_clause(&clause[split..]), parts);
    } else {
        push_wanted(clause, parts);
    }
}

/// Separa o pedido em trechos literais de requisitos, exclusões/limites e sugestões.
pub fn split_scope(text: &str) -> ScopeParts {
    let mut parts = ScopeParts::default();
    for raw_clause in split_clauses(text) {
        let clause = strip_list_marker(clean_clause(raw_clause));
        // Só dígitos é o número de um item de lista ("1. "), não um requisito.
        if clause.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        classify_clause(clause, &mut parts);
    }
    parts
}

/// Reconhece continuações curtas (até 4 palavras começando por continue/prossiga/siga/etc.,
/// opcionalmente após `sim`/`ok`/`pode`/`yes`).
pub fn is_short_continuation(text: &str) -> bool {
    let words: Vec<String> = text
        .split_whitespace()
        .filter_map(|token| {
            let trimmed = token.trim_matches(|c: char| ".,;:!?()[]\"'“”‘’".contains(c));
            if trimmed.is_empty() {
                None
            } else {
                Some(fold_plain(trimmed))
            }
        })
        .collect();
    if words.is_empty() || words.len() > 4 {
        return false;
    }
    let mut rest = words.as_slice();
    while let Some((first, tail)) = rest.split_first() {
        if CONTINUATION_FILLERS.contains(&first.as_str()) {
            rest = tail;
        } else {
            break;
        }
    }
    let Some((first, tail)) = rest.split_first() else {
        return false;
    };
    if CONTINUATION_SINGLE.contains(&first.as_str()) {
        return true;
    }
    matches!(
        (first.as_str(), tail.first().map(String::as_str)),
        ("go", Some("on")) | ("keep", Some("going"))
    )
}

fn scope_copy(mode: ScopeMode, pt: bool) -> (&'static str, &'static str) {
    if pt {
        match mode {
            ScopeMode::Essencial => (
                "Essencial",
                "Faça só o que foi pedido, com a menor mudança que resolve. Não acrescente extras.",
            ),
            ScopeMode::Equilibrado => (
                "Equilibrado",
                "Faça o que foi pedido e o necessário para funcionar bem. Liste extras como sugestão, sem fazer.",
            ),
            ScopeMode::Expandido => (
                "Expandido",
                "Faça o que foi pedido e proponha melhorias relacionadas, marcadas como opcionais. Só faça as que eu aprovar.",
            ),
            ScopeMode::Livre => (
                "Exploração livre",
                "Explore alternativas diferentes, dentro dos limites do pedido. Tudo além dele é opcional.",
            ),
        }
    } else {
        match mode {
            ScopeMode::Essencial => (
                "Essential",
                "Do only what was asked, with the smallest change that works. Add no extras.",
            ),
            ScopeMode::Equilibrado => (
                "Balanced",
                "Do what was asked and what it needs to work well. List extras as suggestions without doing them.",
            ),
            ScopeMode::Expandido => (
                "Expanded",
                "Do what was asked and propose related improvements, marked as optional. Only do the ones I approve.",
            ),
            ScopeMode::Livre => (
                "Free exploration",
                "Explore different alternatives, within the limits of the request. Anything beyond it is optional.",
            ),
        }
    }
}

fn build_scope_block(parts: &ScopeParts, mode: ScopeMode, pt: bool) -> String {
    let (name, phrase) = scope_copy(mode, pt);
    let header_prefix = if pt { "Escopo" } else { "Scope" };
    let mut out = format!("{header_prefix}: {name}\n- {phrase}");
    if !parts.exclusions.is_empty() {
        let quoted: Vec<String> = parts
            .exclusions
            .iter()
            .map(|e| format!("\"{e}\""))
            .collect();
        let limits_prefix = if pt {
            "Limites do pedido, valem em qualquer escopo"
        } else {
            "Limits in the request, valid in any scope"
        };
        out.push_str(&format!("\n- {limits_prefix}: {}", quoted.join("; ")));
    }
    if parts.requirements.len() >= 2 {
        let order_line = if pt {
            "Mantenha a ordem pedida."
        } else {
            "Keep the requested order."
        };
        out.push_str(&format!("\n- {order_line}"));
    }
    out
}

fn parse_known_scope_block(block: &str) -> Option<ScopeMode> {
    let lines: Vec<&str> = block
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .collect();
    if lines.len() < 2 || lines.len() > 4 {
        return None;
    }
    let (mode, pt) = ScopeMode::ALL.into_iter().find_map(|mode| {
        let (pt_name, pt_phrase) = scope_copy(mode, true);
        if lines[0] == format!("Escopo: {pt_name}") && lines[1] == format!("- {pt_phrase}") {
            return Some((mode, true));
        }
        let (en_name, en_phrase) = scope_copy(mode, false);
        if lines[0] == format!("Scope: {en_name}") && lines[1] == format!("- {en_phrase}") {
            return Some((mode, false));
        }
        None
    })?;
    let limits_prefix = if pt {
        "- Limites do pedido, valem em qualquer escopo: \""
    } else {
        "- Limits in the request, valid in any scope: \""
    };
    let order_line = if pt {
        "- Mantenha a ordem pedida."
    } else {
        "- Keep the requested order."
    };
    let mut idx = 2usize;
    if let Some(line) = lines.get(idx)
        && line.starts_with(limits_prefix)
        && line.ends_with('"')
    {
        idx += 1;
    }
    if let Some(line) = lines.get(idx)
        && *line == order_line
    {
        idx += 1;
    }
    (idx == lines.len()).then_some(mode)
}

/// Detecta o modo de escopo ativo no bloco final conhecido, caso exista.
pub fn detect_scope_mode(text: &str) -> Option<ScopeMode> {
    for sep in ["\n\n", "\r\n\r\n"] {
        if let Some(pos) = text.rfind(sep) {
            let candidate = &text[pos + sep.len()..];
            if let Some(mode) = parse_known_scope_block(candidate) {
                return Some(mode);
            }
        }
    }
    None
}

/// Remove o bloco final conhecido de escopo, devolvendo o texto original exato.
pub fn strip_scope(text: &str) -> &str {
    let mut cur = text;
    loop {
        let mut stripped = None;
        for sep in ["\n\n", "\r\n\r\n"] {
            if let Some(pos) = cur.rfind(sep) {
                let candidate = &cur[pos + sep.len()..];
                if parse_known_scope_block(candidate).is_some() {
                    stripped = Some(&cur[..pos]);
                    break;
                }
            }
        }
        match stripped {
            Some(next) => cur = next,
            None => return cur,
        }
    }
}

/// Aplica o bloco do modo escolhido ao pedido, preservando o original byte a byte e
/// substituindo um bloco anterior se já existir.
pub fn apply_scope(text: &str, mode: ScopeMode, default_lang: Lang) -> String {
    let base = strip_scope(text);
    if base.trim().is_empty() || is_short_continuation(base) {
        return base.to_string();
    }
    let parts = split_scope(base);
    let pt = match detect_language(base) {
        Some("pt") => true,
        Some("en") => false,
        _ => matches!(default_lang, Lang::PtBr),
    };
    let block = build_scope_block(&parts, mode, pt);
    format!("{base}\n\n{block}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode_from_key(key: &str) -> ScopeMode {
        match key {
            "essencial" => ScopeMode::Essencial,
            "equilibrado" => ScopeMode::Equilibrado,
            "expandido" => ScopeMode::Expandido,
            "livre" => ScopeMode::Livre,
            other => panic!("unknown mode key {other}"),
        }
    }

    fn lang_from_code(code: &str) -> Lang {
        match code {
            "pt" => Lang::PtBr,
            "en" => Lang::En,
            other => panic!("unknown defaultLang {other}"),
        }
    }

    #[test]
    fn matches_escopo_json_fixture_cases() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/qa/contexto/fixtures/escopo.json");
        let raw = std::fs::read_to_string(&path).expect("read escopo.json");
        let doc: serde_json::Value = serde_json::from_str(&raw).expect("parse escopo.json");
        let cases = doc["cases"].as_array().expect("cases array");
        assert!(!cases.is_empty());

        for case in cases {
            let id = case["id"].as_str().unwrap();
            let text = case["text"].as_str().unwrap();
            let default_lang = lang_from_code(case["defaultLang"].as_str().unwrap());

            let parts = split_scope(text);
            let to_vec = |key: &str| -> Vec<String> {
                case[key]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().to_string())
                    .collect()
            };
            assert_eq!(parts.requirements, to_vec("requirements"), "case {id} reqs");
            assert_eq!(parts.exclusions, to_vec("exclusions"), "case {id} excl");
            assert_eq!(parts.suggestions, to_vec("suggestions"), "case {id} sugg");

            let expected = case["expected"].as_object().unwrap();
            for (mode_key, expected_val) in expected {
                let mode = mode_from_key(mode_key);
                let actual = apply_scope(text, mode, default_lang);
                assert_eq!(
                    actual,
                    expected_val.as_str().unwrap(),
                    "case {id} mode {mode_key}"
                );
            }
        }
    }

    #[test]
    fn reapplying_replaces_previous_block_and_strip_restores_exact_original() {
        let original = "troque a cor sem alterar o layout";
        let essencial = apply_scope(original, ScopeMode::Essencial, Lang::PtBr);
        let expandido = apply_scope(&essencial, ScopeMode::Expandido, Lang::PtBr);

        assert_eq!(
            expandido,
            apply_scope(original, ScopeMode::Expandido, Lang::PtBr)
        );
        assert_eq!(expandido.matches("Escopo:").count(), 1);
        assert_eq!(strip_scope(&essencial), original);
        assert_eq!(strip_scope(&expandido), original);

        // Texto arbitrário com "Escopo:" não conhecido não é removido por strip_scope.
        let custom = "meu texto\n\nEscopo: nota pessoal";
        assert_eq!(strip_scope(custom), custom);
    }

    #[test]
    fn handles_english_crlf_word_boundaries_and_slash_commands() {
        let en = "Rename the button without touching auth. Maybe add tests";
        let scoped_en = apply_scope(en, ScopeMode::Essencial, Lang::En);
        assert!(scoped_en.starts_with(en));
        assert!(scoped_en.contains("Scope: Essential"));
        assert!(
            scoped_en
                .contains("Limits in the request, valid in any scope: \"without touching auth\"")
        );
        let parts_en = split_scope(en);
        assert_eq!(parts_en.requirements, vec!["Rename the button"]);
        assert_eq!(parts_en.exclusions, vec!["without touching auth"]);
        assert_eq!(parts_en.suggestions, vec!["Maybe add tests"]);

        // CRLF preservado byte a byte e strip devolve idêntico.
        let crlf = "Primeiro rode os testes.\r\nDepois corrija sem quebrar a API\r\n";
        let scoped_crlf = apply_scope(crlf, ScopeMode::Equilibrado, Lang::PtBr);
        assert!(scoped_crlf.starts_with(crlf));
        assert_eq!(strip_scope(&scoped_crlf), crlf);
        let crlf_parts = split_scope(crlf);
        assert_eq!(
            crlf_parts.requirements,
            vec!["Primeiro rode os testes", "Depois corrija"]
        );
        assert_eq!(crlf_parts.exclusions, vec!["sem quebrar a API"]);

        // "sem" dentro de palavra não vira exclusão.
        let inside_word = "Melhore o desempenho da semente semestral";
        let inside_parts = split_scope(inside_word);
        assert_eq!(inside_parts.requirements, vec![inside_word]);
        assert!(inside_parts.exclusions.is_empty());

        // Comando /slash preservado intacto e não confundido com continuação.
        let slash = "/speckit.plan ajuste o filtro sem quebrar /continue";
        let slash_scoped = apply_scope(slash, ScopeMode::Essencial, Lang::PtBr);
        assert!(slash_scoped.starts_with(slash));
        assert_eq!(strip_scope(&slash_scoped), slash);
        let slash_parts = split_scope(slash);
        assert_eq!(
            slash_parts.requirements,
            vec!["/speckit.plan ajuste o filtro"]
        );
        assert_eq!(slash_parts.exclusions, vec!["sem quebrar /continue"]);

        assert!(!is_short_continuation("/continue"));
        assert!(is_short_continuation("ok, keep going"));
        assert!(is_short_continuation("yes proceed"));
        assert!(!is_short_continuation(
            "continue sem alterar o layout e publique"
        ));
    }

    #[test]
    fn detect_scope_mode_identifies_applied_mode_or_none() {
        let base = "Adicione paginação na lista de pedidos sem alterar o schema";
        assert_eq!(detect_scope_mode(base), None);
        for mode in ScopeMode::ALL {
            for lang in [Lang::PtBr, Lang::En] {
                let scoped = apply_scope(base, mode, lang);
                assert_eq!(detect_scope_mode(&scoped), Some(mode));
            }
        }
    }
}
