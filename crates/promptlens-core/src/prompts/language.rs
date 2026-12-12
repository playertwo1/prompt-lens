//! Detecção do idioma do pedido (`detectLanguage`/`plainlyNotEnglish` de `src/prompts.ts`).

use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

const CJK: &str = r"\x{3040}-\x{30ff}\x{3400}-\x{9fff}\x{f900}-\x{faff}";

static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"[\p{{L}}\p{{M}}&&[^{CJK}]]+|[{CJK}]")).unwrap());
static FENCED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)```.*?```").unwrap());
static INLINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`[^`\n]*`").unwrap());
static DOUBLE_QUOTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""[^"\n]*"|“[^”\n]*”"#).unwrap());
static GLUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:the|of|and|or|is|are|was|were|this|that|these|those|it|its|for|with|from|into|on|at|by|as|if|then|when|why|how|what|which|should|would|could|not|but|please|my|your|we|you)$",
    )
    .unwrap()
});
static HIRA_KATA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Hiragana}\p{Katakana}]").unwrap());
static HAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Han}").unwrap());
static HANGUL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Hangul}").unwrap());
static CYRILLIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Cyrillic}").unwrap());
/// Letras que só existem em vietnamita (as de tom empilhado e `ăơưđ`; `â ê ô` são comuns ao português/francês).
static VIETNAMESE_ONLY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ăơưđĂƠƯĐ\x{1ea0}-\x{1ef9}]").unwrap());
static ACCENTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\x{00c0}-\x{024f}\x{1e00}-\x{1eff}]").unwrap());

#[derive(Debug, Clone)]
struct Word {
    text: String,
    /// Byte no texto já sem trechos de código/aspas.
    start: usize,
}

fn strip_single_quoted(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' && (i == 0 || !chars[i - 1].is_alphanumeric()) {
            let mut j = i + 1;
            let mut close = None;
            while j < chars.len() && chars[j] != '\n' {
                if chars[j] == '\'' && (j + 1 == chars.len() || !chars[j + 1].is_alphanumeric()) {
                    close = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(end) = close {
                out.push(' ');
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Texto sem blocos de código, código inline, textos entre aspas e entre aspas simples (apóstrofos de contração ficam).
fn strip_non_prose(text: &str) -> String {
    let t = FENCED.replace_all(text, " ");
    let t = INLINE.replace_all(&t, " ");
    let t = DOUBLE_QUOTED.replace_all(&t, " ");
    strip_single_quoted(&t)
}

fn words_of(stripped: &str) -> Vec<Word> {
    WORD.find_iter(stripped)
        .map(|m| Word {
            text: m.as_str().to_string(),
            start: m.start(),
        })
        .collect()
}

/// `proseWords`: as palavras do texto "falado", sem código nem trechos citados.
pub fn prose_words(text: &str) -> Vec<String> {
    words_of(&strip_non_prose(text))
        .into_iter()
        .map(|w| w.text)
        .collect()
}

fn share_at_least(count: usize, total: usize, num: usize, den: usize) -> bool {
    total > 0 && count * den >= total * num
}

fn is_marked(word: &str) -> bool {
    ACCENTED.is_match(word)
}

fn starts_upper(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_uppercase)
}

fn starts_lower(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_lowercase)
}

fn sentence_initial(stripped: &str, start: usize) -> bool {
    for c in stripped[..start].chars().rev() {
        match c {
            ' ' | '\t' => continue,
            '\n' | '.' | '!' | '?' | '…' | '。' | '！' | '？' => return true,
            _ => return false,
        }
    }
    true
}

/// `withoutLabels`: tira nomes/rótulos de UI (palavra capitalizada com marcas, fora do início da
/// frase, mais até 3 palavras minúsculas com marcas logo depois), ex.: `Rename tab Lịch sử to Nhật ký`.
fn without_labels(stripped: &str, words: &[Word]) -> Vec<String> {
    let mut drop: HashSet<usize> = HashSet::new();
    let mut i = 0;
    while i < words.len() {
        let w = &words[i];
        if is_marked(&w.text) && starts_upper(&w.text) && !sentence_initial(stripped, w.start) {
            drop.insert(i);
            let mut taken = 0;
            while taken < 3 && i + 1 + taken < words.len() {
                let next = &words[i + 1 + taken].text;
                if is_marked(next) && starts_lower(next) {
                    drop.insert(i + 1 + taken);
                    taken += 1;
                } else {
                    break;
                }
            }
            i += taken;
        }
        i += 1;
    }
    words
        .iter()
        .enumerate()
        .filter(|(i, _)| !drop.contains(i))
        .map(|(_, w)| w.text.clone())
        .collect()
}

fn names_labels_only(stripped: &str, words: &[Word]) -> bool {
    if !words.iter().any(|w| !w.text.is_ascii()) {
        return false;
    }
    let rest = without_labels(stripped, words);
    rest.len() >= 2
        && rest
            .iter()
            .all(|w| w.bytes().all(|b| b.is_ascii_alphabetic()))
}

struct LatinLang {
    code: &'static str,
    words: &'static [&'static str],
    letters: &'static str,
}

const LATIN: &[LatinLang] = &[
    LatinLang {
        code: "es",
        words: &[
            "el", "la", "los", "las", "un", "una", "unos", "unas", "del", "de", "que", "en", "y",
            "es", "por", "para", "con", "se", "su", "al", "lo", "como", "pero", "más", "muy",
            "sin", "sobre", "también", "hasta", "hay", "donde", "cuando", "esta", "este", "esto",
            "ese", "eso", "nos", "les", "todo", "todos", "otro", "otra", "mi", "tu", "ya", "fue",
            "son", "está", "están", "ser",
        ],
        letters: "ñ¿¡",
    },
    LatinLang {
        code: "pt",
        words: &[
            "o", "os", "as", "um", "uma", "uns", "umas", "do", "da", "dos", "das", "de", "em",
            "no", "na", "nos", "nas", "que", "não", "por", "para", "com", "se", "seu", "sua", "ao",
            "como", "mas", "mais", "muito", "sem", "sobre", "também", "até", "há", "onde",
            "quando", "esta", "este", "isto", "esse", "isso", "você", "pode", "está", "são", "ser",
            "foi",
        ],
        letters: "ãõ",
    },
    LatinLang {
        code: "fr",
        words: &[
            "le", "la", "les", "un", "une", "des", "du", "de", "et", "est", "en", "que", "qui",
            "ne", "pas", "pour", "dans", "sur", "avec", "ce", "cette", "il", "elle", "nous",
            "vous", "ils", "au", "aux", "mais", "ou", "où", "si", "plus", "très", "sont", "être",
            "fait", "mon", "ma", "mes",
        ],
        letters: "èëîïûùœ",
    },
    LatinLang {
        code: "de",
        words: &[
            "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer",
            "und", "ist", "nicht", "mit", "für", "auf", "von", "zu", "im", "in", "es", "auch",
            "wie", "bitte", "oder", "aber", "wenn", "dass", "sich", "nach", "bei", "aus", "wird",
            "sind", "noch", "nur", "kann",
        ],
        letters: "äöüß",
    },
];

struct Cues {
    code: &'static str,
    kinds: usize,
    hits: usize,
}

fn latin_language(words: &[Word]) -> Option<&'static str> {
    let mut scored: Vec<Cues> = LATIN
        .iter()
        .map(|lang| {
            let mut kinds: HashSet<String> = HashSet::new();
            let mut hits = 0;
            for (i, w) in words.iter().enumerate() {
                let probe = if i == 0 {
                    w.text.to_lowercase()
                } else {
                    w.text.clone()
                };
                let mut hit = false;
                if probe == probe.to_lowercase() && lang.words.contains(&probe.as_str()) {
                    kinds.insert(probe);
                    hit = true;
                }
                if w.text
                    .to_lowercase()
                    .chars()
                    .any(|c| lang.letters.contains(c))
                {
                    kinds.insert("<letters>".to_string());
                    hit = true;
                }
                hits += usize::from(hit);
            }
            Cues {
                code: lang.code,
                kinds: kinds.len(),
                hits,
            }
        })
        .collect();
    scored.sort_by(|a, b| b.kinds.cmp(&a.kinds).then(b.hits.cmp(&a.hits)));
    let (best, next) = (&scored[0], &scored[1]);
    (best.kinds >= 2
        && share_at_least(best.hits, words.len(), 1, 12)
        && best.kinds >= 2 * next.kinds)
        .then_some(best.code)
}

fn glue_count(words: &[Word]) -> usize {
    words.iter().filter(|w| GLUE.is_match(&w.text)).count()
}

fn count_matching(words: &[Word], re: &Regex) -> usize {
    words.iter().filter(|w| re.is_match(&w.text)).count()
}

/// Código do idioma (`en`, `vi`, `zh`, `ja`, `ko`, `ru`, `es`, `pt`, `fr`, `de`) ou `None`
/// quando não há certeza (o modelo decide).
pub fn detect_language(text: &str) -> Option<&'static str> {
    let stripped = strip_non_prose(text);
    let words = words_of(&stripped);
    if words.is_empty() {
        return None;
    }
    let total = words.len();
    if names_labels_only(&stripped, &words) {
        return Some("en");
    }
    if share_at_least(glue_count(&words), total, 1, 10) {
        return None;
    }
    let kana = count_matching(&words, &HIRA_KATA);
    let han = count_matching(&words, &HAN);
    if kana > 0 && share_at_least(han + kana, total, 3, 10) {
        return Some("ja");
    }
    if share_at_least(han, total, 3, 10) {
        return Some("zh");
    }
    if share_at_least(count_matching(&words, &HANGUL), total, 3, 10) {
        return Some("ko");
    }
    if share_at_least(count_matching(&words, &CYRILLIC), total, 3, 10) {
        return Some("ru");
    }
    if words.iter().any(|w| VIETNAMESE_ONLY.is_match(&w.text)) {
        let rest: Vec<Word> = {
            let kept = without_labels(&stripped, &words);
            kept.into_iter()
                .map(|text| Word { text, start: 0 })
                .collect()
        };
        let marked = rest
            .iter()
            .filter(|w| VIETNAMESE_ONLY.is_match(&w.text) || ACCENTED.is_match(&w.text))
            .count();
        if share_at_least(marked, rest.len(), 3, 10) {
            return Some("vi");
        }
    }
    latin_language(&words)
}

/// `plainlyNotEnglish`: ao menos 2 palavras, quase nenhuma "cola" do inglês e alguma não-ASCII.
pub fn plainly_not_english(text: &str) -> bool {
    let words = words_of(&strip_non_prose(text));
    words.len() >= 2
        && !share_at_least(glue_count(&words), words.len(), 1, 10)
        && words.iter().any(|w| !w.text.is_ascii())
}

/// Nome do idioma para o prompt do sistema (`LANGUAGE_NAMES`).
pub fn language_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "en" => "English",
        "vi" => "Vietnamese",
        "zh" => "Chinese (Simplified)",
        "ja" => "Japanese",
        "ko" => "Korean",
        "es" => "Spanish",
        "fr" => "French",
        "de" => "German",
        "pt" => "Portuguese",
        "ru" => "Russian",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_language_fixture_cases() {
        let cases: &[(&str, Option<&str>)] = &[
            ("panel mở chậm quá, sửa đi", Some("vi")),
            ("把 History 标签改名为 Log", Some("zh")),
            ("履歴タブの名前を変えて", Some("ja")),
            ("설정에 다크 모드 추가", Some("ko")),
            ("добавь тёмную тему в настройки", Some("ru")),
            (
                "añade un botón para exportar el historial a un archivo CSV",
                Some("es"),
            ),
            (
                "Você pode corrigir o botão de português que não aparece?",
                Some("pt"),
            ),
            (
                "Corrige le bogue: la fenêtre ne s'ouvre pas après la mise à jour",
                Some("fr"),
            ),
            (
                "Bitte füge einen dunklen Modus in den Einstellungen hinzu",
                Some("de"),
            ),
            ("add a dark mode toggle", None),
            ("Rename tab Lịch sử to Nhật ký", Some("en")),
            (
                "rename the Save button to \"Lưu lại\" in the vi translation",
                None,
            ),
            (
                "sửa lỗi Cannot read properties of undefined khi mở tab Lịch sử",
                Some("vi"),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(detect_language(input), *expected, "input: {input}");
        }
    }

    #[test]
    fn prose_words_skip_code_and_quotes() {
        let t = "fix `src/auth.ts` and \"Lưu lại\" and 'đã xong' don't ```\nlet x = 1\n``` ok";
        assert_eq!(prose_words(t), ["fix", "and", "and", "don", "t", "ok"]);
        assert_eq!(
            prose_words("修复validateSession函数"),
            ["修", "复", "validateSession", "函", "数"]
        );
    }

    #[test]
    fn plainly_not_english_requires_non_ascii_and_no_glue() {
        assert!(plainly_not_english("ok, dùng cách 2 đi"));
        assert!(plainly_not_english("добавь тёмную тему"));
        assert!(!plainly_not_english("add a dark mode toggle"));
        assert!(!plainly_not_english("the café is open"));
        assert!(!plainly_not_english("ok"));
    }

    #[test]
    fn follow_up_in_vietnamese_is_detected() {
        assert_eq!(detect_language("ok, dùng cách 2 đi"), Some("vi"));
    }

    #[test]
    fn empty_and_code_only_text_is_undetermined() {
        assert_eq!(detect_language(""), None);
        assert_eq!(detect_language("```\nfn main() {}\n```"), None);
    }

    #[test]
    fn language_names() {
        assert_eq!(language_name("pt"), Some("Portuguese"));
        assert_eq!(language_name("zh"), Some("Chinese (Simplified)"));
        assert_eq!(language_name("xx"), None);
    }
}
