//! Confere se o prompt melhorado manteve os detalhes do pedido (R5).
//!
//! Função pura, sem rede nem modelo. `check_fidelity` lista o que o pedido original tem e o
//! resultado perdeu (`missing`) e o que o resultado trouxe sem origem (`added`). Na dúvida,
//! não acusa. O espelho Kotlin (`Fidelity.kt`) faz as mesmas escolhas, na mesma ordem; os dois
//! rodam os mesmos casos de `docs/qa/refinamento/fidelidade-casos.json`.
//!
//! Posições são contadas em code points, como no Kotlin, para a ordem de aparição ser igual.

use crate::prompts::detect_language;
use std::collections::HashSet;

/// Máximo de achados em cada lista.
const MAX_PER_LIST: usize = 20;

/// Caracteres que grudam em um token e não fazem parte de caminho, URL ou número.
const LEAD: &[char] = &['(', '[', '{', '"', '\'', '“', '‘', '«', '<', '¿', '¡', '`'];
const TRAIL: &[char] = &[
    ')', ']', '}', '"', '\'', '”', '’', '»', '>', '.', ',', ';', ':', '!', '?', '`',
];
/// Símbolos que dão cara de comando a um trecho entre crases.
const SYMBOLS: &[char] = &[
    '/', '\\', '(', ')', '=', '$', '<', '>', '{', '}', '[', ']', '|', '&', ';', ':', '_',
];
const KNOWN_EXTENSIONS: &[&str] = &[
    "rs",
    "kt",
    "kts",
    "toml",
    "json",
    "md",
    "txt",
    "py",
    "tsx",
    "jsx",
    "html",
    "css",
    "yml",
    "yaml",
    "xml",
    "gradle",
    "lock",
    "sh",
    "ps1",
    "bat",
    "sql",
    "java",
    "swift",
    "dart",
    "png",
    "jpg",
    "jpeg",
    "pdf",
    "csv",
    "properties",
    "ini",
    "cfg",
    "js",
    "ts",
    "mjs",
    "cjs",
    "vue",
    "svelte",
    "cpp",
    "cs",
    "go",
    "rb",
    "php",
    "scss",
];
/// Nomes de tecnologia que parecem arquivo.
const NOT_FILES: &[&str] = &[
    "node.js",
    "next.js",
    "nuxt.js",
    "nest.js",
    "vue.js",
    "react.js",
    "angular.js",
    "three.js",
    "express.js",
    "d3.js",
    "chart.js",
    "alpine.js",
    "ember.js",
    "backbone.js",
];
/// Unidades que tornam um número relevante mesmo com um dígito.
const UNITS: &[&str] = &[
    "ms",
    "s",
    "seg",
    "segundos",
    "sec",
    "secs",
    "seconds",
    "min",
    "mins",
    "minutos",
    "minutes",
    "h",
    "horas",
    "hours",
    "hr",
    "hrs",
    "kb",
    "mb",
    "gb",
    "tb",
    "px",
    "dp",
    "sp",
    "pt",
    "kg",
    "km",
    "dias",
    "days",
    "semanas",
    "weeks",
    "anos",
    "years",
    "linhas",
    "lines",
    "caracteres",
    "characters",
    "tokens",
    "palavras",
    "words",
    "arquivos",
    "files",
    "itens",
    "items",
    "passos",
    "steps",
    "tentativas",
    "retries",
    "agentes",
    "agents",
    "workers",
];
/// Palavras que, antes de um número, marcam versão ou porta.
const VERSION_WORDS: &[&str] = &[
    "versão", "versao", "version", "ver", "porta", "port", "release",
];
const NEGATORS: &[&str] = &[
    "não", "nao", "nunca", "jamais", "sem", "not", "never", "without", "don't", "dont", "don’t",
];
/// O que vem logo depois do negador numa ordem. "Não funciona" descreve um defeito, não proíbe.
const FORBIDDEN_ACTIONS: &[&str] = &[
    "altere",
    "alterar",
    "altera",
    "mexa",
    "mexer",
    "mexe",
    "mude",
    "mudar",
    "muda",
    "toque",
    "tocar",
    "toca",
    "adicione",
    "adicionar",
    "acrescente",
    "acrescentar",
    "use",
    "usar",
    "crie",
    "criar",
    "remova",
    "remover",
    "edite",
    "editar",
    "edita",
    "apague",
    "apagar",
    "exclua",
    "excluir",
    "quebre",
    "quebrar",
    "instale",
    "instalar",
    "invente",
    "inventar",
    "escreva",
    "escrever",
    "coloque",
    "colocar",
    "inclua",
    "incluir",
    "renomeie",
    "renomear",
    "refatore",
    "refatorar",
    "publique",
    "publicar",
    "execute",
    "executar",
    "rode",
    "rodar",
    "faça",
    "faca",
    "fazer",
    "mova",
    "mover",
    "envie",
    "enviar",
    "troque",
    "trocar",
    "change",
    "changing",
    "touch",
    "touching",
    "modify",
    "modifying",
    "alter",
    "altering",
    "edit",
    "editing",
    "add",
    "adding",
    "remove",
    "removing",
    "delete",
    "deleting",
    "using",
    "create",
    "creating",
    "break",
    "breaking",
    "write",
    "writing",
    "rename",
    "renaming",
    "install",
    "installing",
    "commit",
    "committing",
    "push",
    "pushing",
    "publish",
    "publishing",
    "log",
    "logging",
    "include",
    "including",
    "introduce",
    "introducing",
    "refactor",
    "refactoring",
    "move",
    "moving",
    "rewrite",
    "rewriting",
    "replace",
    "replacing",
];
/// Coisas que podem vir direto depois do negador ("sem dependências novas").
const FORBIDDEN_THINGS: &[&str] = &[
    "dependências",
    "dependencias",
    "dependencies",
    "bibliotecas",
    "libraries",
];
/// Antes de "not", só estas palavras formam uma ordem ("does not" descreve).
const NOT_ORDERS: &[&str] = &["do", "must", "should", "shall"];
/// Palavras que, com o mesmo termo, também restringem (ex.: "mantenha os testes", "leave X alone").
const KEEP_PREFIXES: &[&str] = &[
    "mantenh", "manter", "keep", "preserv", "intact", "intoc", "unchang", "inaltera", "inalter",
    "nenhum", "leave", "deixe",
];
const STOPWORDS: &[&str] = &[
    "para", "pela", "pelo", "como", "mais", "muito", "antes", "depois", "qualquer", "nenhum",
    "nenhuma", "isso", "este", "esta", "esse", "essa", "tudo", "sobre", "dentro", "fora", "pode",
    "deve", "seja", "sejam", "apenas", "somente", "também", "ainda", "that", "this", "with",
    "from", "into", "about", "should", "would", "could", "have", "there", "their", "them", "they",
    "only", "just", "also", "any", "your", "what", "when", "where", "which", "while", "other",
    "than", "then",
];
/// Radical do objeto proibido e outro que diz o mesmo ("não muda o código" / "não altere arquivos").
const SAME_OBJECT: &[(&str, &str)] = &[("códi", "arqu"), ("codi", "arqu"), ("code", "file")];
/// Programas que só executam o comando que vem depois.
const RUNNERS: &[&str] = &["bash", "sh"];
/// Fim de cláusula para a checagem de proibições.
const CLAUSE_END: &[char] = &['.', ';', '!', '?', '\n'];

/// Tipo de detalhe encontrado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FindingKind {
    Path,
    Url,
    Number,
    Code,
    Quoted,
    Command,
    Prohibition,
}

impl FindingKind {
    /// Nome estável usado nos casos JSON e nos testes de paridade com Kotlin.
    pub fn as_str(self) -> &'static str {
        match self {
            FindingKind::Path => "path",
            FindingKind::Url => "url",
            FindingKind::Number => "number",
            FindingKind::Code => "code",
            FindingKind::Quoted => "quoted",
            FindingKind::Command => "command",
            FindingKind::Prohibition => "prohibition",
        }
    }
}

/// Um detalhe encontrado, com o texto como aparece na origem (sem pontuação final).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: FindingKind,
    pub text: String,
}

/// Resultado da comparação. Cada lista tem no máximo 20 itens, sem duplicatas, na ordem de aparição.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FidelityReport {
    /// Detalhes do pedido original que sumiram do prompt melhorado.
    pub missing: Vec<Finding>,
    /// Caminhos, URLs ou comandos no prompt melhorado sem origem no pedido nem no contexto.
    pub added: Vec<Finding>,
}

/// Compara o pedido original (com o contexto que o acompanha) com o prompt melhorado.
pub fn check_fidelity(original: &str, context: &str, improved: &str) -> FidelityReport {
    let original_chars: Vec<char> = original.chars().collect();
    let improved_chars: Vec<char> = improved.chars().collect();
    let original_norm = normalize(original);
    let context_norm = normalize(context);
    let improved_norm = normalize(improved);
    let improved_clauses = improved_restrictions(&improved_chars);
    // Traduzido, o termo muda: basta o resultado ainda ter alguma restrição.
    let translated = detect_language(original) != detect_language(improved);

    let mut candidates = original_candidates(&original_chars);
    candidates.sort_by_key(|c| c.pos);
    let mut seen: HashSet<(FindingKind, String)> = HashSet::new();
    let mut missing = Vec::new();
    for c in candidates {
        if missing.len() == MAX_PER_LIST {
            break;
        }
        let key = normalize(&c.text);
        if key.is_empty() || !seen.insert((c.kind, key.clone())) {
            continue;
        }
        let present = match c.kind {
            FindingKind::Prohibition if translated => improved_clauses.iter().any(|r| r.restricts),
            FindingKind::Prohibition => restriction_present(&c.stems, &improved_clauses),
            FindingKind::Number => contains_number(&improved_norm, &key),
            _ => improved_norm.contains(&key),
        };
        if !present {
            missing.push(c.into_finding());
        }
    }

    let mut candidates = improved_candidates(&improved_chars);
    candidates.sort_by_key(|c| c.pos);
    seen.clear();
    let mut added = Vec::new();
    for c in candidates {
        if added.len() == MAX_PER_LIST {
            break;
        }
        let key = normalize(&c.text);
        if key.is_empty() || !seen.insert((c.kind, key.clone())) {
            continue;
        }
        let known = |part: &str| original_norm.contains(part) || context_norm.contains(part);
        let has_origin = known(&key)
            || match c.kind {
                FindingKind::Code => built_from_known_parts(&key, known),
                FindingKind::Path => document_stem(&c.text).is_some_and(|stem| known(&stem)),
                _ => false,
            };
        if !has_origin {
            added.push(c.into_finding());
        }
    }

    FidelityReport { missing, added }
}

/// Comando montado só com partes já conhecidas ("RUST_LOG=debug cargo test").
fn built_from_known_parts(key: &str, known: impl Fn(&str) -> bool) -> bool {
    let mut parts = key.split_whitespace().map(normalize).peekable();
    parts.next_if(|p| RUNNERS.contains(&p.as_str()));
    parts.peek().is_some() && parts.all(|p| known(&p))
}

/// `README.md` -> `readme`: nome em maiúsculas é documento citado muitas vezes sem extensão.
fn document_stem(path: &str) -> Option<String> {
    let (stem, _) = extension_of(path)?;
    (stem.len() >= 4 && stem.chars().all(|c| c.is_ascii_uppercase())).then(|| stem.to_lowercase())
}

/// Candidato a achado. `stems` só é usado por proibições.
struct Candidate {
    pos: usize,
    kind: FindingKind,
    text: String,
    stems: Vec<String>,
}

impl Candidate {
    fn new(pos: usize, kind: FindingKind, text: String) -> Self {
        Self {
            pos,
            kind,
            text,
            stems: Vec::new(),
        }
    }

    fn into_finding(self) -> Finding {
        Finding {
            kind: self.kind,
            text: self.text,
        }
    }
}

fn original_candidates(chars: &[char]) -> Vec<Candidate> {
    let mut out = Vec::new();
    token_candidates(chars, &mut out);
    number_candidates(chars, &mut out);
    for (pos, display) in snippets(chars) {
        if !is_path_or_url(&display) {
            out.push(Candidate::new(pos, FindingKind::Code, display));
        }
    }
    quoted_candidates(chars, &mut out);
    if let Some(command) = command_candidate(chars) {
        out.push(command);
    }
    out.extend(prohibition_candidates(chars));
    out
}

fn improved_candidates(chars: &[char]) -> Vec<Candidate> {
    let mut out = Vec::new();
    token_candidates(chars, &mut out);
    for (pos, display) in snippets(chars) {
        // Um símbolo solto (`;`, `\n`) não é código inventado.
        let symbol_only = display.chars().filter(|c| c.is_alphanumeric()).count() < 2;
        if !is_path_or_url(&display)
            && !symbol_only
            && display.chars().any(|c| SYMBOLS.contains(&c))
        {
            out.push(Candidate::new(pos, FindingKind::Code, display));
        }
    }
    out
}

fn token_candidates(chars: &[char], out: &mut Vec<Candidate>) {
    for (pos, token) in tokens(chars) {
        // "`--locked`/`Cargo.lock`" são dois trechos, não um caminho.
        for t in token.split('`').map(clean) {
            if is_url(t) {
                out.push(Candidate::new(pos, FindingKind::Url, t.to_string()));
            } else if is_path(t) {
                out.push(Candidate::new(pos, FindingKind::Path, t.to_string()));
            }
        }
    }
}

/// Tokens separados por espaço, com a posição (em code points) do primeiro caractere.
fn tokens(chars: &[char]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        out.push((start, chars[start..i].iter().collect()));
    }
    out
}

/// Procura o número inteiro: "5" não está em "15" nem em "2.5".
fn contains_number(text: &str, number: &str) -> bool {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    text.match_indices(number).any(|(at, _)| {
        let mut before = text[..at].chars().rev();
        let mut after = text[at + number.len()..].chars();
        let (b, a) = (before.next(), after.next());
        !digit(b)
            && !digit(a)
            && !(matches!(b, Some('.' | ',')) && digit(before.next()))
            && !(matches!(a, Some('.' | ',')) && digit(after.next()))
    })
}

fn clean(token: &str) -> &str {
    token.trim_matches(|c: char| LEAD.contains(&c) || TRAIL.contains(&c))
}

fn is_url(t: &str) -> bool {
    let lower = t.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && lower.len() > "https://".len()
}

fn is_path(t: &str) -> bool {
    if t.contains("://") {
        return false;
    }
    let b = t.as_bytes();
    if b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
    {
        return true;
    }
    if t.contains('/') || t.contains('\\') {
        let segment = t.rsplit(['/', '\\']).next().unwrap_or_default();
        return extension_of(segment).is_some_and(|(name, _)| has_letter(name));
    }
    match extension_of(t) {
        Some(_) if NOT_FILES.contains(&t.to_ascii_lowercase().as_str()) => false,
        Some((name, ext)) => {
            KNOWN_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                && has_letter(name)
        }
        None => false,
    }
}

fn is_path_or_url(display: &str) -> bool {
    let t = clean(display);
    is_url(t) || is_path(t)
}

fn extension_of(segment: &str) -> Option<(&str, &str)> {
    let dot = segment.rfind('.')?;
    let (name, ext) = (&segment[..dot], &segment[dot + 1..]);
    (!name.is_empty()
        && !ext.is_empty()
        && ext.len() <= 8
        && ext.chars().all(|c| c.is_ascii_alphanumeric()))
    .then_some((name, ext))
}

fn has_letter(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_alphabetic())
}

/// Números com significado: 2+ dígitos, unidade, versão ou porta. Ignora numeração de lista.
fn number_candidates(chars: &[char], out: &mut Vec<Candidate>) {
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let end = digit_run_end(chars, i);
        if let Some((pos, text)) = number_candidate(chars, i, end) {
            out.push(Candidate::new(pos, FindingKind::Number, text));
        }
        i = end;
    }
}

fn digit_run_end(chars: &[char], start: usize) -> usize {
    let mut j = start;
    loop {
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        let separator_then_digit = j + 1 < chars.len()
            && (chars[j] == '.' || chars[j] == ',')
            && chars[j + 1].is_ascii_digit();
        if !separator_then_digit {
            return j;
        }
        j += 1;
    }
}

fn number_candidate(chars: &[char], start: usize, end: usize) -> Option<(usize, String)> {
    let version_prefix = start >= 1
        && matches!(chars[start - 1], 'v' | 'V')
        && (start < 2 || !is_word(chars[start - 2]));
    if start >= 1 && is_word(chars[start - 1]) && !version_prefix {
        return None;
    }

    let mut line_start = start;
    while line_start > 0 && (chars[line_start - 1] == ' ' || chars[line_start - 1] == '\t') {
        line_start -= 1;
    }
    let at_line_start = line_start == 0 || chars[line_start - 1] == '\n';
    let numbered = matches!(chars.get(end), Some('.') | Some(')'))
        && chars.get(end + 1).is_none_or(|c| c.is_whitespace());
    if at_line_start && numbered {
        return None;
    }

    let has_unit = if chars.get(end) == Some(&'%') {
        true
    } else {
        let mut k = end;
        while k < chars.len() && chars[k] == ' ' {
            k += 1;
        }
        let word_start = k;
        while k < chars.len() && is_word(chars[k]) {
            k += 1;
        }
        let word: String = chars[word_start..k]
            .iter()
            .collect::<String>()
            .to_lowercase();
        UNITS.contains(&word.as_str())
    };

    let mut b = start;
    while b > 0 && chars[b - 1] == ' ' {
        b -= 1;
    }
    let word_end = b;
    while b > 0 && is_word(chars[b - 1]) {
        b -= 1;
    }
    let previous: String = chars[b..word_end].iter().collect::<String>().to_lowercase();
    let keyword = VERSION_WORDS.contains(&previous.as_str());

    let digits = chars[start..end]
        .iter()
        .filter(|c| c.is_ascii_digit())
        .count();
    if digits < 2 && !version_prefix && !has_unit && !keyword {
        return None;
    }
    let text_start = if version_prefix { start - 1 } else { start };
    Some((text_start, chars[text_start..end].iter().collect()))
}

/// Trechos entre crases (inline) e blocos com ``` (vale a primeira linha não vazia do bloco).
fn snippets(chars: &[char]) -> Vec<(usize, String)> {
    let n = chars.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        if chars[i] != '`' {
            i += 1;
            continue;
        }
        if i + 2 < n && chars[i + 1] == '`' && chars[i + 2] == '`' {
            let body_start = i + 3;
            let Some(close) = (body_start..n.saturating_sub(2))
                .find(|&j| chars[j] == '`' && chars[j + 1] == '`' && chars[j + 2] == '`')
            else {
                break;
            };
            let body: String = chars[body_start..close].iter().collect();
            // A primeira linha de um bloco é a etiqueta de linguagem.
            let inner = match body.find('\n') {
                Some(newline) => &body[newline + 1..],
                None => body.as_str(),
            };
            if let Some(line) = inner.split('\n').map(str::trim).find(|l| !l.is_empty()) {
                out.push((i, line.to_string()));
            }
            i = close + 3;
            continue;
        }
        let closing = (i + 1..n)
            .take_while(|&j| chars[j] != '\n')
            .find(|&j| chars[j] == '`');
        let Some(j) = closing else {
            i += 1;
            continue;
        };
        let body: String = chars[i + 1..j].iter().collect();
        let trimmed = body.trim();
        if !trimmed.is_empty() {
            out.push((i, trimmed.to_string()));
        }
        i = j + 1;
    }
    out
}

/// Textos entre aspas duplas, curvas ou «». Só conta com 3+ caracteres.
fn quoted_candidates(chars: &[char], out: &mut Vec<Candidate>) {
    let n = chars.len();
    let mut i = 0;
    while i < n {
        let closer = match chars[i] {
            '"' => Some('"'),
            '“' => Some('”'),
            '«' => Some('»'),
            _ => None,
        };
        if let Some(close) = closer
            && let Some(j) = (i + 1..n).find(|&j| chars[j] == close)
        {
            let body: String = chars[i + 1..j].iter().collect();
            let trimmed = body.trim();
            if trimmed.chars().count() >= 3 {
                out.push(Candidate::new(i, FindingKind::Quoted, trimmed.to_string()));
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
}

/// `/comando` como primeira palavra do pedido.
fn command_candidate(chars: &[char]) -> Option<Candidate> {
    let (pos, token) = tokens(chars).into_iter().next()?;
    let t = clean(&token);
    let body = t.strip_prefix('/')?;
    let first = body.chars().next()?;
    let valid = first.is_ascii_alphabetic()
        && body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    valid.then(|| Candidate::new(pos, FindingKind::Command, t.to_string()))
}

fn clause_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, c) in chars.iter().enumerate() {
        // O ponto de `auth.rs` ou `2.5` não termina a frase.
        let inside = *c == '.' && chars.get(i + 1).is_some_and(|&next| is_word(next));
        if CLAUSE_END.contains(c) && !inside {
            out.push((start, i));
            start = i + 1;
        }
    }
    out.push((start, chars.len()));
    out
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || c == '_'
        || (c >= '\u{C0}'
            && c != '\u{D7}'
            && c != '\u{F7}'
            && !('\u{2000}'..='\u{206F}').contains(&c)
            && !('\u{3000}'..='\u{303F}').contains(&c))
}

fn is_word_part(c: char) -> bool {
    is_word(c) || c == '\'' || c == '’'
}

/// Palavras (minúsculas) de um trecho.
fn words(chars: &[char], start: usize, end: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = start;
    while i < end {
        if !is_word_part(chars[i]) {
            i += 1;
            continue;
        }
        let word_start = i;
        while i < end && is_word_part(chars[i]) {
            i += 1;
        }
        out.push(
            chars[word_start..i]
                .iter()
                .collect::<String>()
                .to_lowercase(),
        );
    }
    out
}

/// Radical de comparação: 4 primeiros caracteres de palavras com 4+ caracteres.
fn stem(word: &str) -> Option<String> {
    (word.chars().count() >= 4).then(|| word.chars().take(4).collect())
}

/// O negador na posição `k` abre uma ordem ("não altere", "sem mudar", "do not touch").
fn is_order(tokens: &[String], k: usize) -> bool {
    let has = |list: &[&str], i: usize| tokens.get(i).is_some_and(|t| list.contains(&t.as_str()));
    let describes = tokens[k] == "not" && !(k > 0 && has(NOT_ORDERS, k - 1));
    has(NEGATORS, k)
        && !describes
        && (has(FORBIDDEN_ACTIONS, k + 1) || has(FORBIDDEN_THINGS, k + 1))
}

/// Proibição do original: negador seguido de termos. Sem termo principal, não acusa.
fn prohibition_candidates(chars: &[char]) -> Vec<Candidate> {
    let mut out = Vec::new();
    for (start, end) in clause_spans(chars) {
        let tokens = words(chars, start, end);
        let Some(k) = (0..tokens.len()).find(|&k| is_order(&tokens, k)) else {
            continue;
        };
        let is_stem =
            |t: &&String| !NEGATORS.contains(&t.as_str()) && !STOPWORDS.contains(&t.as_str());
        // Só o verbo ("o tema não muda") não diz o que é proibido.
        let has_object = tokens[k + 1..]
            .iter()
            .take(6)
            .any(|t| !FORBIDDEN_ACTIONS.contains(&t.as_str()) && is_stem(&t) && stem(t).is_some());
        if !has_object {
            continue;
        }
        let mut stems: Vec<String> = tokens[k + 1..]
            .iter()
            .take(6)
            .filter(is_stem)
            .filter_map(|t| stem(t))
            .collect();
        if stems.is_empty() {
            continue;
        }
        for (object, same) in SAME_OBJECT {
            if stems.iter().any(|s| s == object) {
                stems.push((*same).to_string());
            }
        }
        let text: String = chars[start..end]
            .iter()
            .collect::<String>()
            .trim()
            .to_string();
        out.push(Candidate {
            pos: start,
            kind: FindingKind::Prohibition,
            text,
            stems,
        });
    }
    out
}

/// Cláusula do prompt melhorado: se restringe (negador ou verbo de manutenção) e seus radicais.
struct Restriction {
    restricts: bool,
    stems: HashSet<String>,
}

fn improved_restrictions(chars: &[char]) -> Vec<Restriction> {
    clause_spans(chars)
        .into_iter()
        .map(|(start, end)| {
            let tokens = words(chars, start, end);
            let restricts = tokens.iter().any(|t| {
                NEGATORS.contains(&t.as_str()) || KEEP_PREFIXES.iter().any(|p| t.starts_with(p))
            });
            let stems = tokens.iter().filter_map(|t| stem(t)).collect();
            Restriction { restricts, stems }
        })
        .collect()
}

fn restriction_present(stems: &[String], clauses: &[Restriction]) -> bool {
    clauses
        .iter()
        .any(|r| r.restricts && stems.iter().any(|s| r.stems.contains(s)))
}

/// Forma comparável: minúsculas, `\` como `/`, sem espaço e pontuação nas pontas.
fn normalize(s: &str) -> String {
    s.to_lowercase()
        .replace('\\', "/")
        .trim()
        .trim_matches(|c: char| LEAD.contains(&c) || TRAIL.contains(&c))
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const CASES: &str = include_str!("../../../docs/qa/refinamento/fidelidade-casos.json");

    fn pairs(list: &[Finding]) -> Vec<(String, String)> {
        list.iter()
            .map(|f| (f.kind.as_str().to_string(), f.text.clone()))
            .collect()
    }

    fn expected_pairs(case: &Value, key: &str) -> Vec<(String, String)> {
        case[key]
            .as_array()
            .expect("lista esperada")
            .iter()
            .map(|f| {
                (
                    f["kind"].as_str().expect("kind").to_string(),
                    f["text"].as_str().expect("text").to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn casos_compartilhados_batem_com_o_esperado() {
        let cases: Value = serde_json::from_str(CASES).expect("JSON válido");
        let cases = cases.as_array().expect("lista de casos");
        assert!(cases.len() >= 24, "são pelo menos 24 casos");
        let good = cases
            .iter()
            .filter(|c| {
                expected_pairs(c, "missing").is_empty() && expected_pairs(c, "added").is_empty()
            })
            .count();
        assert!(
            good * 2 >= cases.len(),
            "metade dos casos são reescritas boas"
        );
        let mut failures = Vec::new();
        for case in cases {
            let id = case["id"].as_str().expect("id");
            let report = check_fidelity(
                case["original"].as_str().expect("original"),
                case["context"].as_str().expect("context"),
                case["improved"].as_str().expect("improved"),
            );
            let got = (pairs(&report.missing), pairs(&report.added));
            let want = (
                expected_pairs(case, "missing"),
                expected_pairs(case, "added"),
            );
            if got != want {
                failures.push(format!("{id}: obtido {got:?}, esperado {want:?}"));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn listas_limitadas_a_vinte_e_sem_duplicatas() {
        let original: String = (0..50).map(|i| format!("dir{i}/arq{i}.rs\n")).collect();
        let report = check_fidelity(&original, "", "");
        assert_eq!(report.missing.len(), MAX_PER_LIST);
        assert_eq!(report.missing[0].text, "dir0/arq0.rs");
        let repeated = "src/main.rs ".repeat(10);
        let report = check_fidelity("", "", &repeated);
        assert_eq!(report.added.len(), 1);
    }

    #[test]
    fn texto_grande_termina_com_o_limite() {
        let big = "Use `src/a.rs` e 10 arquivos, não mexa nos testes. ".repeat(4000);
        assert!(big.chars().count() >= 200_000);
        let report = check_fidelity(&big, "", "");
        assert!(report.missing.len() <= MAX_PER_LIST);
        let report = check_fidelity("", "", &big);
        assert!(report.added.len() <= MAX_PER_LIST);
    }
}
