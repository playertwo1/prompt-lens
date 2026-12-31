package io.github.playertwo1.promptlens.core

/*
 * Confere se o prompt melhorado manteve os detalhes do pedido (R5).
 *
 * Espelho de `fidelity.rs`: mesmas listas, mesmas escolhas, mesma ordem. Os dois rodam os casos de
 * `docs/qa/refinamento/fidelidade-casos.json`. O texto é tratado em code points, como o `char` do Rust.
 */

/** Máximo de achados em cada lista. */
private const val MAX_PER_LIST = 20

private fun codePointSet(chars: String): Set<Int> = chars.codePoints().toArray().toHashSet()

/** Caracteres que grudam em um token e não fazem parte de caminho, URL ou número. */
private const val LEAD_CHARS = "([{\"'“‘«<¿¡`"
private const val TRAIL_CHARS = ")]}\"'”’»>.,;:!?`"
private val LEAD = codePointSet(LEAD_CHARS)
private val TRAIL = codePointSet(TRAIL_CHARS)

/** Símbolos que dão cara de comando a um trecho entre crases. */
private val SYMBOLS = codePointSet("/\\()=$<>{}[]|&;:_")

private val KNOWN_EXTENSIONS = setOf(
    "rs", "kt", "kts", "toml", "json", "md", "txt", "py", "tsx", "jsx", "html", "css", "yml",
    "yaml", "xml", "gradle", "lock", "sh", "ps1", "bat", "sql", "java", "swift", "dart", "png",
    "jpg", "jpeg", "pdf", "csv", "properties", "ini", "cfg",
    "js", "ts", "mjs", "cjs", "vue", "svelte", "cpp",
    "cs", "go", "rb", "php", "scss",
)

/** Nomes de tecnologia que parecem arquivo. */
private val NOT_FILES = setOf(
    "node.js", "next.js", "nuxt.js", "nest.js", "vue.js", "react.js", "angular.js",
    "three.js", "express.js", "d3.js", "chart.js", "alpine.js", "ember.js", "backbone.js",
)

/** Unidades que tornam um número relevante mesmo com um dígito. */
private val UNITS = setOf(
    "ms", "s", "seg", "segundos", "sec", "secs", "seconds", "min", "mins", "minutos", "minutes",
    "h", "horas", "hours", "hr", "hrs", "kb", "mb", "gb", "tb", "px", "dp", "sp", "pt", "kg",
    "km", "dias", "days", "semanas", "weeks", "anos", "years", "linhas", "lines", "caracteres",
    "characters", "tokens", "palavras", "words", "arquivos", "files", "itens", "items", "passos",
    "steps", "tentativas", "retries", "agentes", "agents", "workers",
)

/** Palavras que, antes de um número, marcam versão ou porta. */
private val VERSION_WORDS = setOf("versão", "versao", "version", "ver", "porta", "port", "release")
private val NEGATORS = setOf(
    "não", "nao", "nunca", "jamais", "sem", "not", "never", "without", "don't", "dont", "don’t",
)

/** O que vem logo depois do negador numa ordem. "Não funciona" descreve um defeito, não proíbe. */
private val FORBIDDEN_ACTIONS = setOf(
    "altere", "alterar", "altera", "mexa", "mexer", "mexe", "mude",
    "mudar", "muda", "toque", "tocar", "toca", "adicione", "adicionar",
    "acrescente", "acrescentar", "use", "usar", "crie", "criar", "remova",
    "remover", "edite", "editar", "edita", "apague", "apagar", "exclua",
    "excluir", "quebre", "quebrar", "instale", "instalar", "invente", "inventar",
    "escreva", "escrever", "coloque", "colocar", "inclua", "incluir", "renomeie",
    "renomear", "refatore", "refatorar", "publique", "publicar", "execute", "executar",
    "rode", "rodar", "faça", "faca", "fazer", "mova", "mover",
    "envie", "enviar", "troque", "trocar",
    "change", "changing", "touch", "touching", "modify", "modifying", "alter",
    "altering", "edit", "editing", "add", "adding", "remove", "removing",
    "delete", "deleting", "using", "create", "creating", "break", "breaking",
    "write", "writing", "rename", "renaming", "install", "installing", "commit",
    "committing", "push", "pushing", "publish", "publishing", "log", "logging",
    "include", "including", "introduce", "introducing", "refactor", "refactoring", "move",
    "moving", "rewrite", "rewriting", "replace", "replacing",
)

/** Coisas que podem vir direto depois do negador ("sem dependências novas"). */
private val FORBIDDEN_THINGS = setOf("dependências", "dependencias", "dependencies", "bibliotecas", "libraries")

/** Antes de "not", só estas palavras formam uma ordem ("does not" descreve). */
private val NOT_ORDERS = setOf("do", "must", "should", "shall")

/** Palavras que, com o mesmo termo, também restringem (ex.: "mantenha os testes", "leave X alone"). */
private val KEEP_PREFIXES = listOf(
    "mantenh", "manter", "keep", "preserv", "intact", "intoc", "unchang", "inaltera", "inalter",
    "nenhum", "leave", "deixe",
)

/** Radical do objeto proibido e outro que diz o mesmo ("não muda o código" / "não altere arquivos"). */
private val SAME_OBJECT = listOf("códi" to "arqu", "codi" to "arqu", "code" to "file")

/** Programas que só executam o comando que vem depois. */
private val RUNNERS = setOf("bash", "sh")

private val STOPWORDS = setOf(
    "para", "pela", "pelo", "como", "mais", "muito", "antes", "depois", "qualquer", "nenhum",
    "nenhuma", "isso", "este", "esta", "esse", "essa", "tudo", "sobre", "dentro", "fora", "pode",
    "deve", "seja", "sejam", "apenas", "somente", "também", "ainda", "that", "this", "with",
    "from", "into", "about", "should", "would", "could", "have", "there", "their", "them", "they",
    "only", "just", "also", "any", "your", "what", "when", "where", "which", "while", "other",
    "than", "then",
)

/** Fim de cláusula para a checagem de proibições. */
private val CLAUSE_END = codePointSet(".;!?\n")

/** Tipo de detalhe encontrado. [wire] é o nome estável dos casos JSON. */
enum class FindingKind(val wire: String) {
    Path("path"),
    Url("url"),
    Number("number"),
    Code("code"),
    Quoted("quoted"),
    Command("command"),
    Prohibition("prohibition"),
}

/** Um detalhe encontrado, com o texto como aparece na origem (sem pontuação final). */
data class Finding(val kind: FindingKind, val text: String)

/** Cada lista tem no máximo 20 itens, sem duplicatas, na ordem de aparição. */
data class FidelityReport(
    /** Detalhes do pedido original que sumiram do prompt melhorado. */
    val missing: List<Finding>,
    /** Caminhos, URLs ou comandos no prompt melhorado sem origem no pedido nem no contexto. */
    val added: List<Finding>,
)

/** Candidato a achado. [stems] só é usado por proibições. */
private class Candidate(
    val pos: Int,
    val kind: FindingKind,
    val text: String,
    val stems: List<String> = emptyList(),
)

/** Cláusula do prompt melhorado: se restringe (negador ou verbo de manutenção) e seus radicais. */
private class Restriction(val restricts: Boolean, val stems: Set<String>)

/** Compara o pedido original (com o contexto que o acompanha) com o prompt melhorado. */
fun checkFidelity(original: String, context: String, improved: String): FidelityReport {
    val originalChars = original.codePoints().toArray()
    val improvedChars = improved.codePoints().toArray()
    val originalNorm = normalize(original)
    val contextNorm = normalize(context)
    val improvedNorm = normalize(improved)
    val clauses = improvedRestrictions(improvedChars)
    // Traduzido, o termo muda: basta o resultado ainda ter alguma restrição.
    val translated = detectLanguage(original) != detectLanguage(improved)

    val missing = collect(originalCandidates(originalChars)) { candidate, key ->
        when (candidate.kind) {
            FindingKind.Prohibition ->
                if (translated) clauses.none { it.restricts } else !restrictionPresent(candidate.stems, clauses)
            FindingKind.Number -> !containsNumber(improvedNorm, key)
            else -> key !in improvedNorm
        }
    }
    val known = { part: String -> part in originalNorm || part in contextNorm }
    val added = collect(improvedCandidates(improvedChars)) { candidate, key ->
        !known(key) &&
            when (candidate.kind) {
                FindingKind.Code -> !builtFromKnownParts(key, known)
                FindingKind.Path -> documentStem(candidate.text)?.let(known) != true
                else -> true
            }
    }
    return FidelityReport(missing, added)
}

/** Comando montado só com partes já conhecidas ("RUST_LOG=debug cargo test"). */
private fun builtFromKnownParts(key: String, known: (String) -> Boolean): Boolean {
    val all = tokens(key.codePoints().toArray()).map { normalize(it.second) }
    val parts = if (all.firstOrNull() in RUNNERS) all.drop(1) else all
    return parts.isNotEmpty() && parts.all(known)
}

/** `README.md` -> `readme`: nome em maiúsculas é documento citado muitas vezes sem extensão. */
private fun documentStem(path: String): String? {
    val stem = extensionOf(path)?.first ?: return null
    return stem.lowercase().takeIf { stem.length >= 4 && stem.all { it in 'A'..'Z' } }
}

/** Ordena por aparição, remove duplicatas, aplica [isFinding] e corta em [MAX_PER_LIST]. */
private fun collect(
    candidates: List<Candidate>,
    isFinding: (Candidate, String) -> Boolean,
): List<Finding> {
    val seen = HashSet<Pair<FindingKind, String>>()
    val out = ArrayList<Finding>()
    for (candidate in candidates.sortedBy { it.pos }) {
        if (out.size == MAX_PER_LIST) break
        val key = normalize(candidate.text)
        if (key.isEmpty() || !seen.add(candidate.kind to key)) continue
        if (isFinding(candidate, key)) out.add(Finding(candidate.kind, candidate.text))
    }
    return out
}

private fun originalCandidates(chars: IntArray): List<Candidate> {
    val out = ArrayList<Candidate>()
    tokenCandidates(chars, out)
    numberCandidates(chars, out)
    for ((pos, display) in snippets(chars)) {
        if (!isPathOrUrl(display)) out.add(Candidate(pos, FindingKind.Code, display))
    }
    quotedCandidates(chars, out)
    commandCandidate(chars)?.let { out.add(it) }
    out.addAll(prohibitionCandidates(chars))
    return out
}

private fun improvedCandidates(chars: IntArray): List<Candidate> {
    val out = ArrayList<Candidate>()
    tokenCandidates(chars, out)
    for ((pos, display) in snippets(chars)) {
        // Um símbolo solto (`;`, `\n`) não é código inventado.
        val symbolOnly = display.codePoints().filter(Character::isLetterOrDigit).count() < 2
        if (!isPathOrUrl(display) && !symbolOnly && display.codePoints().anyMatch { it in SYMBOLS }) {
            out.add(Candidate(pos, FindingKind.Code, display))
        }
    }
    return out
}

private fun tokenCandidates(chars: IntArray, out: MutableList<Candidate>) {
    for ((pos, token) in tokens(chars)) {
        // "`--locked`/`Cargo.lock`" são dois trechos, não um caminho.
        for (t in token.split('`').map(::clean)) {
            if (isUrl(t)) {
                out.add(Candidate(pos, FindingKind.Url, t))
            } else if (isPath(t)) {
                out.add(Candidate(pos, FindingKind.Path, t))
            }
        }
    }
}

private fun text(chars: IntArray, from: Int, to: Int): String = String(chars, from, to - from)

/** Mesmo conjunto do `char::is_whitespace` do Rust (propriedade White_Space). */
private fun isSpace(c: Int): Boolean = c in 9..13 ||
    c == 32 ||
    c == 0x85 ||
    c == 0xA0 ||
    c == 0x1680 ||
    c in 0x2000..0x200A ||
    c == 0x2028 ||
    c == 0x2029 ||
    c == 0x202F ||
    c == 0x205F ||
    c == 0x3000

private fun isAsciiDigit(c: Int): Boolean = c in '0'.code..'9'.code

private fun isAsciiLetter(c: Int): Boolean = c in 'a'.code..'z'.code || c in 'A'.code..'Z'.code

private fun isWord(c: Int): Boolean = isAsciiLetter(c) ||
    isAsciiDigit(c) ||
    c == '_'.code ||
    (c >= 0xC0 && c != 0xD7 && c != 0xF7 && c !in 0x2000..0x206F && c !in 0x3000..0x303F)

private fun isWordPart(c: Int): Boolean = isWord(c) || c == '\''.code || c == '’'.code

/** Tokens separados por espaço, com a posição (em code points) do primeiro caractere. */
private fun tokens(chars: IntArray): List<Pair<Int, String>> {
    val out = ArrayList<Pair<Int, String>>()
    var i = 0
    while (i < chars.size) {
        if (isSpace(chars[i])) {
            i++
            continue
        }
        val start = i
        while (i < chars.size && !isSpace(chars[i])) i++
        out.add(start to text(chars, start, i))
    }
    return out
}

// Os conjuntos são todos do plano básico, então aparar por `Char` equivale a aparar por code point.
private fun isEdge(c: Char): Boolean = c.code in LEAD || c.code in TRAIL

/** Procura o número inteiro: "5" não está em "15" nem em "2.5". */
private fun containsNumber(text: String, number: String): Boolean {
    fun digit(i: Int) = i in text.indices && isAsciiDigit(text[i].code)
    fun separator(i: Int) = i in text.indices && (text[i] == '.' || text[i] == ',')
    var at = text.indexOf(number)
    while (at >= 0) {
        val end = at + number.length
        val whole = !digit(at - 1) &&
            !digit(end) &&
            !(separator(at - 1) && digit(at - 2)) &&
            !(separator(end) && digit(end + 1))
        if (whole) return true
        at = text.indexOf(number, end)
    }
    return false
}

private fun clean(token: String): String = token.trim(::isEdge)

private fun isUrl(t: String): Boolean {
    val lower = t.lowercase()
    return (lower.startsWith("http://") || lower.startsWith("https://")) && lower.length > "https://".length
}

private fun isPath(t: String): Boolean {
    if ("://" in t) return false
    if (t.length > 3 && isAsciiLetter(t[0].code) && t[1] == ':' && (t[2] == '\\' || t[2] == '/')) return true
    if ('/' in t || '\\' in t) {
        val segment = t.substring(maxOf(t.lastIndexOf('/'), t.lastIndexOf('\\')) + 1)
        val parts = extensionOf(segment) ?: return false
        return hasLetter(parts.first)
    }
    val (name, ext) = extensionOf(t) ?: return false
    if (t.lowercase() in NOT_FILES) return false
    return ext.lowercase() in KNOWN_EXTENSIONS &&
        name.all { isAsciiLetter(it.code) || isAsciiDigit(it.code) || it == '_' || it == '-' } &&
        hasLetter(name)
}

private fun isPathOrUrl(display: String): Boolean {
    val t = clean(display)
    return isUrl(t) || isPath(t)
}

private fun extensionOf(segment: String): Pair<String, String>? {
    val dot = segment.lastIndexOf('.')
    if (dot <= 0) return null
    val ext = segment.substring(dot + 1)
    val valid = ext.length in 1..8 && ext.all { isAsciiLetter(it.code) || isAsciiDigit(it.code) }
    return if (valid) segment.substring(0, dot) to ext else null
}

private fun hasLetter(s: String): Boolean = s.any { isAsciiLetter(it.code) }

/** Números com significado: 2+ dígitos, unidade, versão ou porta. Ignora numeração de lista. */
private fun numberCandidates(chars: IntArray, out: MutableList<Candidate>) {
    var i = 0
    while (i < chars.size) {
        if (!isAsciiDigit(chars[i])) {
            i++
            continue
        }
        val end = digitRunEnd(chars, i)
        numberCandidate(chars, i, end)?.let { out.add(it) }
        i = end
    }
}

private fun digitRunEnd(chars: IntArray, start: Int): Int {
    var j = start
    while (true) {
        while (j < chars.size && isAsciiDigit(chars[j])) j++
        val separatorThenDigit = j + 1 < chars.size &&
            (chars[j] == '.'.code || chars[j] == ','.code) &&
            isAsciiDigit(chars[j + 1])
        if (!separatorThenDigit) return j
        j++
    }
}

private fun numberCandidate(chars: IntArray, start: Int, end: Int): Candidate? {
    val versionPrefix = start >= 1 &&
        (chars[start - 1] == 'v'.code || chars[start - 1] == 'V'.code) &&
        (start < 2 || !isWord(chars[start - 2]))
    if (start >= 1 && isWord(chars[start - 1]) && !versionPrefix) return null

    var lineStart = start
    while (lineStart > 0 && (chars[lineStart - 1] == ' '.code || chars[lineStart - 1] == '\t'.code)) lineStart--
    val atLineStart = lineStart == 0 || chars[lineStart - 1] == '\n'.code
    val numbered = end < chars.size &&
        (chars[end] == '.'.code || chars[end] == ')'.code) &&
        (end + 1 >= chars.size || isSpace(chars[end + 1]))
    if (atLineStart && numbered) return null

    val hasUnit = if (end < chars.size && chars[end] == '%'.code) {
        true
    } else {
        var k = end
        while (k < chars.size && chars[k] == ' '.code) k++
        val wordStart = k
        while (k < chars.size && isWord(chars[k])) k++
        text(chars, wordStart, k).lowercase() in UNITS
    }

    var b = start
    while (b > 0 && chars[b - 1] == ' '.code) b--
    val wordEnd = b
    while (b > 0 && isWord(chars[b - 1])) b--
    val keyword = text(chars, b, wordEnd).lowercase() in VERSION_WORDS

    val digits = (start until end).count { isAsciiDigit(chars[it]) }
    if (digits < 2 && !versionPrefix && !hasUnit && !keyword) return null
    val textStart = if (versionPrefix) start - 1 else start
    return Candidate(textStart, FindingKind.Number, text(chars, textStart, end))
}

private fun isFence(chars: IntArray, at: Int): Boolean = at + 2 < chars.size && chars[at] == '`'.code && chars[at + 1] == '`'.code && chars[at + 2] == '`'.code

/** Trechos entre crases (inline) e blocos com ``` (vale a primeira linha não vazia do bloco). */
private fun snippets(chars: IntArray): List<Pair<Int, String>> {
    val n = chars.size
    val out = ArrayList<Pair<Int, String>>()
    var i = 0
    while (i < n) {
        if (chars[i] != '`'.code) {
            i++
            continue
        }
        if (isFence(chars, i)) {
            val bodyStart = i + 3
            var close = bodyStart
            while (close < n && !isFence(chars, close)) close++
            if (close >= n) break
            val body = text(chars, bodyStart, close)
            // A primeira linha de um bloco é a etiqueta de linguagem.
            val newline = body.indexOf('\n')
            val inner = if (newline >= 0) body.substring(newline + 1) else body
            val line = inner.split('\n').map { it.rustTrim() }.firstOrNull { it.isNotEmpty() }
            if (line != null) out.add(i to line)
            i = close + 3
            continue
        }
        var j = i + 1
        while (j < n && chars[j] != '\n'.code && chars[j] != '`'.code) j++
        if (j >= n || chars[j] != '`'.code) {
            i++
            continue
        }
        val trimmed = text(chars, i + 1, j).rustTrim()
        if (trimmed.isNotEmpty()) out.add(i to trimmed)
        i = j + 1
    }
    return out
}

/** Textos entre aspas duplas, curvas ou «». Só conta com 3+ caracteres. */
private fun quotedCandidates(chars: IntArray, out: MutableList<Candidate>) {
    val n = chars.size
    var i = 0
    while (i < n) {
        val close = when (chars[i]) {
            '"'.code -> '"'.code
            '“'.code -> '”'.code
            '«'.code -> '»'.code
            else -> null
        }
        if (close != null) {
            var j = i + 1
            while (j < n && chars[j] != close) j++
            if (j < n) {
                val trimmed = text(chars, i + 1, j).rustTrim()
                if (trimmed.codePointCount(0, trimmed.length) >= 3) {
                    out.add(Candidate(i, FindingKind.Quoted, trimmed))
                }
                i = j + 1
                continue
            }
        }
        i++
    }
}

/** `/comando` como primeira palavra do pedido. */
private fun commandCandidate(chars: IntArray): Candidate? {
    val (pos, token) = tokens(chars).firstOrNull() ?: return null
    val t = clean(token)
    if (!t.startsWith("/")) return null
    val body = t.substring(1)
    val valid = body.isNotEmpty() &&
        isAsciiLetter(body[0].code) &&
        body.all { isAsciiLetter(it.code) || isAsciiDigit(it.code) || it == '_' || it == '-' }
    return if (valid) Candidate(pos, FindingKind.Command, t) else null
}

private fun clauseSpans(chars: IntArray): List<Pair<Int, Int>> {
    val out = ArrayList<Pair<Int, Int>>()
    var start = 0
    for (i in chars.indices) {
        // O ponto de `auth.rs` ou `2.5` não termina a frase.
        val inside = chars[i] == '.'.code && i + 1 < chars.size && isWord(chars[i + 1])
        if (chars[i] in CLAUSE_END && !inside) {
            out.add(start to i)
            start = i + 1
        }
    }
    out.add(start to chars.size)
    return out
}

/** Palavras (minúsculas) de um trecho. */
private fun words(chars: IntArray, start: Int, end: Int): List<String> {
    val out = ArrayList<String>()
    var i = start
    while (i < end) {
        if (!isWordPart(chars[i])) {
            i++
            continue
        }
        val wordStart = i
        while (i < end && isWordPart(chars[i])) i++
        out.add(text(chars, wordStart, i).lowercase())
    }
    return out
}

/** Radical de comparação: 4 primeiros caracteres de palavras com 4+ caracteres. */
private fun stem(word: String): String? = if (word.codePointCount(0, word.length) >= 4) word.substring(0, word.offsetByCodePoints(0, 4)) else null

/** O negador na posição [k] abre uma ordem ("não altere", "sem mudar", "do not touch"). */
private fun isOrder(tokens: List<String>, k: Int): Boolean {
    val describes = tokens[k] == "not" && tokens.getOrNull(k - 1) !in NOT_ORDERS
    val next = tokens.getOrNull(k + 1)
    return tokens[k] in NEGATORS && !describes && (next in FORBIDDEN_ACTIONS || next in FORBIDDEN_THINGS)
}

/** Proibição do original: negador seguido de termos. Sem termo principal, não acusa. */
private fun prohibitionCandidates(chars: IntArray): List<Candidate> {
    val out = ArrayList<Candidate>()
    for ((start, end) in clauseSpans(chars)) {
        val tokens = words(chars, start, end)
        val k = tokens.indices.firstOrNull { isOrder(tokens, it) } ?: continue
        // Só o verbo ("o tema não muda") não diz o que é proibido.
        val hasObject = tokens.drop(k + 1).take(6).any {
            it !in FORBIDDEN_ACTIONS && it !in NEGATORS && it !in STOPWORDS && stem(it) != null
        }
        if (!hasObject) continue
        val stems = tokens.drop(k + 1)
            .take(6)
            .filter { it !in NEGATORS && it !in STOPWORDS }
            .mapNotNull(::stem)
        if (stems.isEmpty()) continue
        val same = SAME_OBJECT.filter { it.first in stems }.map { it.second }
        out.add(Candidate(start, FindingKind.Prohibition, text(chars, start, end).rustTrim(), stems + same))
    }
    return out
}

private fun improvedRestrictions(chars: IntArray): List<Restriction> = clauseSpans(chars).map { (start, end) ->
    val tokens = words(chars, start, end)
    val restricts = tokens.any { token ->
        token in NEGATORS || KEEP_PREFIXES.any { token.startsWith(it) }
    }
    Restriction(restricts, tokens.mapNotNull(::stem).toHashSet())
}

private fun restrictionPresent(stems: List<String>, clauses: List<Restriction>): Boolean = clauses.any { clause -> clause.restricts && stems.any { it in clause.stems } }

/** Forma comparável: minúsculas, `\` como `/`, sem espaço e pontuação nas pontas. */
private fun normalize(s: String): String = s.lowercase().replace('\\', '/').rustTrim().trim(::isEdge)

/** Categoria de preservação determinística (C2.5). */
enum class PreservationKind(val wire: String) {
    QUOTED_ARG("quoted_arg"),
    ARG_ORDER("arg_order"),
    DEPENDENCY_ORDER("dependency_order"),
    EXCEPTION("exception"),
    PRIOR_APPROVAL("prior_approval"),
}

/** Violação determinística de preservação de argumentos ou condições (C2.5). */
data class PreservationFinding(
    val kind: PreservationKind,
    val detail: String,
)

private val ORDER_MARKERS = listOf(
    "antes de", "depois de", "primeiro", "em seguida", "somente após", "após", "depende de",
    "before ", "after ", "first", "then ", "only after", "depends on",
)
private val EXCEPTION_MARKERS = listOf(
    "exceto", "salvo", "a menos que", "menos ", "exceto quando",
    "except", "unless", "excluding", "other than",
)
private val APPROVAL_MARKERS = listOf(
    "peça autorização", "peca autorizacao", "pedir autorização", "pedir autorizacao",
    "aprovação prévia", "aprovacao previa", "peça aprovação", "peca aprovacao",
    "permissão antes", "permissao antes", "confirme antes", "aguarde confirmação", "aguarde confirmacao",
    "ask before", "prior approval", "wait for confirmation", "get permission", "requires approval",
)

private fun hasAnyMarker(lowerText: String, markers: List<String>): Boolean =
    markers.any { it in lowerText }

private fun extractLeadCommandArgs(text: String): List<String>? {
    val trimmed = text.rustTrim()
    val firstSpace = trimmed.indexOfFirst { isSpace(it.code) }
    if (firstSpace <= 0) return null
    val head = trimmed.substring(0, firstSpace)
    if (head.length < 2 || head[0] !in "/$@") return null
    val args = extractCommandArguments(trimmed.substring(firstSpace))
    return args.takeIf { it.isNotEmpty() }
}

private fun containsQuotedLiteral(haystack: String, quotedToken: String): Boolean =
    quotedToken in haystack

/**
 * Verificação determinística C2.5 para preservação de:
 * - aspas e ordem de argumentos em comandos iniciais (especialmente arquivos/valores com espaços);
 * - dependências/ordem, exceções e autorização prévia em pedidos condicionados ao encurtar.
 *
 * Pedidos curtos simples de uma linha sem marcadores condicionais não são penalizados.
 */
fun checkPreservation(original: String, improved: String): List<PreservationFinding> {
    val findings = mutableListOf<PreservationFinding>()

    // 1. Preservação de aspas e ordem de argumentos de comandos iniciais.
    val originalArgs = extractLeadCommandArgs(original)
    if (originalArgs != null) {
        val hasQuotedWithSpace = originalArgs.any { arg ->
            (arg.startsWith('"') && arg.endsWith('"') || arg.startsWith('\'') && arg.endsWith('\'')) &&
                arg.any { isSpace(it.code) }
        }
        if (hasQuotedWithSpace) {
            for (arg in originalArgs) {
                val isQuoted = (arg.startsWith('"') && arg.endsWith('"')) || (arg.startsWith('\'') && arg.endsWith('\''))
                if (isQuoted && !containsQuotedLiteral(improved, arg)) {
                    findings += PreservationFinding(
                        PreservationKind.QUOTED_ARG,
                        "Argumento entre aspas ausente ou sem aspas: $arg",
                    )
                }
            }
            var cursor = 0
            var outOfOrder = false
            for (arg in originalArgs) {
                val idx = improved.indexOf(arg, startIndex = cursor)
                if (idx >= 0) {
                    cursor = idx + arg.length
                } else {
                    val existsEarlier = improved.indexOf(arg) >= 0
                    if (existsEarlier) {
                        outOfOrder = true
                        break
                    }
                }
            }
            if (outOfOrder) {
                findings += PreservationFinding(
                    PreservationKind.ARG_ORDER,
                    "Ordem dos argumentos do comando foi alterada",
                )
            }
        }
    }

    // 2. Preservação de dependências/ordem, exceções e autorização prévia em pedidos condicionados.
    val origLower = original.lowercase()
    val impLower = improved.lowercase()
    if (hasAnyMarker(origLower, ORDER_MARKERS) && !hasAnyMarker(impLower, ORDER_MARKERS)) {
        findings += PreservationFinding(
            PreservationKind.DEPENDENCY_ORDER,
            "Marcador de ordem ou dependência perdido ao encurtar",
        )
    }
    if (hasAnyMarker(origLower, EXCEPTION_MARKERS) && !hasAnyMarker(impLower, EXCEPTION_MARKERS)) {
        findings += PreservationFinding(
            PreservationKind.EXCEPTION,
            "Exceção explícita perdida ao encurtar",
        )
    }
    if (hasAnyMarker(origLower, APPROVAL_MARKERS) && !hasAnyMarker(impLower, APPROVAL_MARKERS)) {
        findings += PreservationFinding(
            PreservationKind.PRIOR_APPROVAL,
            "Exigência de autorização prévia perdida ao encurtar",
        )
    }

    return findings
}
