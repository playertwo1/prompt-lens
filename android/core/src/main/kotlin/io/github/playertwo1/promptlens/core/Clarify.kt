package io.github.playertwo1.promptlens.core

/*
 * Detecta lacunas reais no pedido antes de Melhorar e gera até 3 perguntas curtas (R7).
 *
 * Espelho byte-a-byte de `clarify.rs`: os dois rodam os casos de
 * `docs/qa/refinamento/perguntas-casos.json`.
 */

private const val MAX_QUESTIONS = 3

private val SWARM_PREFIXES = setOf("/swarm", "/boost", "/teamwork", "@subagent")
private val SDD_PREFIXES = listOf(
    "/speckit.",
    "/speckit-",
    "/openspec.",
    "/openspec:",
    "/openspec-",
)

private val KNOWN_EXTENSIONS = listOf(
    ".rs", ".kt", ".ts", ".tsx", ".js", ".py", ".md", ".json", ".xml", ".sql", ".yaml", ".yml",
    ".toml",
)

private val TARGET_NOUNS = setOf(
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
)

private val TARGET_CONNECTORS = setOf("de", "do", "da", "dos", "das", "of")

private val TARGET_STOPWORDS = setOf(
    "de", "do", "da", "dos", "das", "em", "no", "na", "o", "a", "os", "as", "e", "ou", "que",
    "com", "para", "por", "sem", "não", "nao", "apenas", "somente", "the", "of", "in", "on", "to",
    "for", "and", "or", "that", "with", "without", "from", "is", "are", "this", "it", "um", "uma",
    "while", "when", "before", "after", "only",
)

private val DONE_KEYWORDS = listOf(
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
)

private val BUG_KEYWORDS = listOf(
    "bug", "erro", "falha", "quebr", "crash", "fix", "broken", "fail", "error",
)

private val BROAD_CHANGE_KEYWORDS = listOf(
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
)

private val SCOPE_RESTRICTION_KEYWORDS = listOf(
    "não ", "nao ", "sem ", "manter", "preservar", "apenas ", "somente ", "only ", "do not",
    "don't", "without ", "keep ", "preserve", "must not",
)

private val EDGE_CHARS = setOf(
    '(', '[', '{', '"', '\'', '“', '‘', '«', '<', '`', ')', ']', '}', '”', '’', '»', '>', ',', ';',
    ':', '!', '?', '.',
)

/** Tipo da pergunta de esclarecimento. [wire] é o nome estável dos casos JSON. */
enum class ClarifyKind(val wire: String) {
    Target("target"),
    ExpectedOrDone("expected_or_done"),
    ScopeBoundary("scope_boundary"),
}

/** Pergunta curta gerada localmente quando falta informação que muda o resultado. */
data class ClarifyQuestion(
    val kind: ClarifyKind,
    val prompt: String,
)

private fun isPt(lang: String): Boolean = lang.trim().lowercase().startsWith("pt")

private fun isSkipCommand(trimmed: String): Boolean {
    if (isBareCommand(trimmed, emptyList())) return true
    val first = trimmed.split(Regex("\\s+")).firstOrNull().orEmpty()
    val lower = first.lowercase()
    if (lower in SWARM_PREFIXES) return true
    if (SDD_PREFIXES.any { lower.startsWith(it) }) return true
    return sddPhaseHint(first, null) != null
}

private fun hasBacktickSnippet(text: String): Boolean {
    var rest = text
    while (true) {
        val start = rest.indexOf('`')
        if (start < 0) return false
        val after = rest.substring(start + 1)
        val end = after.indexOf('`')
        if (end < 0) return false
        if (after.substring(0, end).rustTrim().isNotEmpty()) return true
        rest = after.substring(end + 1)
    }
}

private fun trimEdge(token: String): String = token.trim { it in EDGE_CHARS }

private fun hasSlashPath(token: String): Boolean {
    for (sep in charArrayOf('/', '\\')) {
        val pos = token.indexOf(sep)
        if (pos >= 0) {
            val before = token.substring(0, pos)
            val after = token.substring(pos + 1)
            if (before.any(::isAsciiAlnum) && after.any(::isAsciiAlnum)) return true
        }
    }
    return false
}

private fun hasKnownExtension(token: String): Boolean {
    val lower = token.lowercase()
    return KNOWN_EXTENSIONS.any { ext -> lower.length > ext.length && lower.endsWith(ext) }
}

private fun hasConcreteReference(text: String): Boolean {
    val lower = text.lowercase()
    if ("http://" in lower || "https://" in lower) return true
    if (hasBacktickSnippet(text)) return true
    return text.splitWhitespace().any { raw ->
        val tok = trimEdge(raw)
        hasSlashPath(tok) || hasKnownExtension(tok)
    }
}

private fun isIdentifierWord(word: String): Boolean = word !in TARGET_STOPWORDS && word.count { it.isLetterOrDigit() } >= 2

private fun hasNamedTargetAt(words: List<String>, index: Int): Boolean {
    if (words[index] !in TARGET_NOUNS) return false
    val next = words.getOrNull(index + 1) ?: return false
    return isIdentifierWord(next) ||
        (next in TARGET_CONNECTORS && words.getOrNull(index + 2)?.let(::isIdentifierWord) == true)
}

private fun hasNamedTarget(text: String): Boolean {
    val words = text.splitWhitespace()
        .map { trimEdge(it).lowercase() }
        .filter { it.isNotEmpty() }
    return words.indices.any { hasNamedTargetAt(words, it) }
}

private fun String.splitWhitespace(): List<String> = trim().let { if (it.isEmpty()) emptyList() else it.split(Regex("\\s+")).filter(String::isNotEmpty) }

private fun hasAny(lower: String, keywords: List<String>): Boolean = keywords.any { it in lower }

private fun sentenceOrLineCount(text: String): Int {
    var count = 0
    var hasContent = false
    for (i in text.indices) {
        val c = text[i]
        val isSentenceBreak = c == '\n' ||
            c == '!' ||
            c == '?' ||
            (c == '.' && (i + 1 >= text.length || text[i + 1].isWhitespace()))
        when {
            isSentenceBreak -> if (hasContent) {
                count++
                hasContent = false
            }
            !c.isWhitespace() -> hasContent = true
        }
    }
    if (hasContent) count++
    return count
}

private fun questionText(kind: ClarifyKind, isBug: Boolean, pt: Boolean): String = when (kind) {
    ClarifyKind.Target -> if (pt) {
        "Onde exatamente mexer (arquivo, tela ou módulo)?"
    } else {
        "Where exactly should this change happen (file, screen, or module)?"
    }
    ClarifyKind.ExpectedOrDone -> if (isBug) {
        if (pt) {
            "O que acontece hoje e qual deveria ser o comportamento esperado?"
        } else {
            "What happens today, and what should happen instead?"
        }
    } else {
        if (pt) {
            "Como você vai conferir que está pronto (teste, comando ou comportamento)?"
        } else {
            "How will you verify it is done (test, command, or behavior)?"
        }
    }
    ClarifyKind.ScopeBoundary -> if (pt) {
        "Há algo que não pode mudar (API, comportamento ou arquivos fora do escopo)?"
    } else {
        "Is there anything that must not change (API, behavior, or out-of-scope files)?"
    }
}

/** Retorna até 3 perguntas curtas quando o pedido tem lacunas reais que mudam o resultado. */
fun clarifyQuestions(prompt: String, isContinuation: Boolean, lang: String): List<ClarifyQuestion> {
    val trimmed = prompt.rustTrim()
    if (isContinuation || trimmed.isEmpty() || isSkipCommand(trimmed)) return emptyList()

    val lower = trimmed.lowercase()
    val hasRef = hasConcreteReference(trimmed)
    val doneOk = hasAny(lower, DONE_KEYWORDS)
    val wordCount = trimmed.splitWhitespace().size
    val segments = sentenceOrLineCount(trimmed)

    val isDetailed = wordCount >= 28 && segments >= 2
    if (hasRef && (doneOk || isDetailed)) return emptyList()

    val pt = isPt(lang)
    val targetOk = hasRef || hasNamedTarget(trimmed)
    val isBug = hasAny(lower, BUG_KEYWORDS)
    val broad = hasAny(lower, BROAD_CHANGE_KEYWORDS)
    val hasRestriction = hasAny(lower, SCOPE_RESTRICTION_KEYWORDS)

    val out = ArrayList<ClarifyQuestion>(MAX_QUESTIONS)
    if (!targetOk) {
        out.add(ClarifyQuestion(ClarifyKind.Target, questionText(ClarifyKind.Target, isBug, pt)))
    }
    if (!doneOk) {
        out.add(
            ClarifyQuestion(
                ClarifyKind.ExpectedOrDone,
                questionText(ClarifyKind.ExpectedOrDone, isBug, pt),
            ),
        )
    }
    if ((!targetOk || broad) && !hasRestriction) {
        out.add(
            ClarifyQuestion(
                ClarifyKind.ScopeBoundary,
                questionText(ClarifyKind.ScopeBoundary, isBug, pt),
            ),
        )
    }
    return out.take(MAX_QUESTIONS)
}

/** Anexa ao pedido original somente as respostas não vazias. */
fun applyClarifyAnswers(
    original: String,
    answers: List<Pair<ClarifyQuestion, String>>,
    lang: String,
): String {
    val filled = answers.mapNotNull { (question, answer) ->
        val trimmed = answer.rustTrim()
        if (trimmed.isEmpty()) null else question.prompt to trimmed
    }
    if (filled.isEmpty()) return original
    val header = if (isPt(lang)) "\n\nEsclarecimentos:" else "\n\nClarifications:"
    return buildString {
        append(original)
        append(header)
        for ((prompt, answer) in filled) {
            append("\n- ")
            append(prompt)
            append(": ")
            append(answer)
        }
    }
}
