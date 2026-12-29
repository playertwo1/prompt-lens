package io.github.playertwo1.promptlens.core

import java.text.Normalizer
import java.util.Locale
import java.util.regex.Pattern

/** Modo de amplitude do escopo (S26). Ordem fixa: essencial, equilibrado, expandido, livre. */
enum class ScopeMode(val wire: String) {
    ESSENCIAL("essencial"),
    EQUILIBRADO("equilibrado"),
    EXPANDIDO("expandido"),
    LIVRE("livre"),
}

/** Partes literais extraídas do pedido na ordem original. */
data class ScopeParts(
    val requirements: List<String>,
    val exclusions: List<String>,
    val suggestions: List<String>,
)

private val WHOLE_CLAUSE_EXCLUSION: Pattern = Rx.compile(
    "^(?:nao|nunca|evite|don['’]t|do${Rx.SP}+not|never|avoid)(?:\\z|(?!${Rx.W}))",
)

private val INLINE_EXCLUSION: Pattern = Rx.compile(
    "(?:^|(?<!${Rx.W}))(?:sem|(?:mas|e)${Rx.SP}+nao|exceto|without|(?:but|and)${Rx.SP}+don['’]t|(?:but|and)${Rx.SP}+do${Rx.SP}+not|except)(?=${Rx.SP})",
)

private val OPTIONAL_MARKER: Pattern = Rx.compile(
    "(?:^|(?<!${Rx.W}))(?:se${Rx.SP}+possivel|se${Rx.SP}+der|opcional|talvez|seria${Rx.SP}+bom|if${Rx.SP}+possible|optional|maybe|nice${Rx.SP}+to${Rx.SP}+have)(?!${Rx.W})",
)

// Imperativos que, depois de um limite, começam uma ordem nova ("sem mexer no menu, e rode os
// testes"). Lista fechada de propósito: na dúvida o trecho continua inteiro no limite.
private const val ORDER_VERBS_PT =
    "adicione|ajuste|apague|atualize|avalie|commite|compare|compile|confira|corrija|crie|descreva|documente|entregue|envie|escreva|execute|explique|faca|gere|instale|liste|mantenha|mostre|mova|mude|proponha|publique|refatore|remova|renomeie|resuma|revise|rode|substitua|teste|traduza|troque|use|valide|verifique"

/** Sem vírgula, só os verbos que não se confundem com substantivo ("sem mudar código e teste"). */
private const val ORDER_VERBS_PT_STRICT =
    "adicione|ajuste|apague|atualize|avalie|commite|compare|compile|confira|corrija|crie|descreva|documente|entregue|envie|escreva|explique|faca|gere|instale|liste|mantenha|mostre|mova|mude|proponha|publique|refatore|remova|renomeie|resuma|revise|rode|substitua|traduza|troque|valide|verifique"
private const val ORDER_VERBS_EN =
    "add|check|compare|create|delete|deploy|describe|explain|fix|list|make|move|publish|remove|rename|replace|run|send|show|summarize|translate|update|use|validate|verify|write"
private const val SUGGESTIONS =
    "se${Rx.SP}+possivel|seria${Rx.SP}+bom|se${Rx.SP}+der|opcional|talvez|nice${Rx.SP}+to${Rx.SP}+have|if${Rx.SP}+possible|optional|maybe"

/** Ordem nova depois de vírgula, válida para qualquer limite. */
private val ORDER_AFTER_COMMA: Pattern = Rx.compile(
    ",${Rx.SPS}((?:(?:(?:(?:e|mas)${Rx.SP}+)?(?:depois|entao|em${Rx.SP}+seguida)|e|mas)${Rx.SP}+(?:$ORDER_VERBS_PT)|" +
        "(?:(?:(?:and|but)${Rx.SP}+)?then|but)${Rx.SP}+(?:$ORDER_VERBS_EN))(?!${Rx.W}))",
)

/** Depois de "sem"/"without", o imperativo não se confunde com o verbo do limite. */
private val ORDER_AFTER_WITHOUT: Pattern = Rx.compile(
    "${Rx.SP}(e${Rx.SP}+(?:depois${Rx.SP}+)?(?:$ORDER_VERBS_PT_STRICT)(?!${Rx.W}))|" +
        ",${Rx.SPS}(and${Rx.SP}+(?:$ORDER_VERBS_EN)(?!${Rx.W}))",
)
private val WITHOUT_START: Pattern = Rx.compile("^(?:sem|exceto|without|except)(?!${Rx.W})")

/** Marcador de sugestão depois de vírgula: separa o que é obrigatório do que é opcional. */
private val SUGGESTION_AFTER_COMMA: Pattern = Rx.compile(
    ",${Rx.SPS}((?:(?:e|mas|and|but)${Rx.SP}+)?(?:$SUGGESTIONS))(?!${Rx.W})",
)
private val ORDER_AFTER_SUGGESTION: Pattern = Rx.compile(
    "^${Rx.SPS},${Rx.SPS}((?:e|mas|depois|and|but|then)${Rx.SP})",
)

private val CONTINUATION_LEADERS = setOf("sim", "ok", "pode", "yes")
private val CONTINUATION_SINGLE = setOf(
    "continue",
    "continua",
    "continuar",
    "prossiga",
    "segue",
    "seguir",
    "siga",
    "proceed",
)
private val CONTINUATION_PAIRS = setOf("go" to "on", "keep" to "going")
private val SENTENCE_PUNCT = setOf('.', ';', '!', '?')
private val SPLIT_PUNCT = setOf(',', ';', ':', '.', '!', '?')
private val EDGE_PUNCT = setOf('.', ',', ';', ':', '!', '?', '(', ')', '[', ']', '"', '\'', '“', '”', '‘', '’')

private const val MAX_CONTINUATION_WORDS = 4

private class FoldedText(val folded: String, val origStart: IntArray)

private fun isCombiningMark(cp: Int): Boolean {
    val t = Character.getType(cp)
    return t == Character.NON_SPACING_MARK.toInt() ||
        t == Character.COMBINING_SPACING_MARK.toInt() ||
        t == Character.ENCLOSING_MARK.toInt()
}

private fun foldForMatch(text: String): FoldedText {
    val sb = StringBuilder(text.length)
    var offsets = IntArray(maxOf(16, text.length))
    var count = 0
    var i = 0
    while (i < text.length) {
        val ch = text[i]
        if (ch.code < 0x80) {
            if (count >= offsets.size) offsets = offsets.copyOf(offsets.size * 2)
            sb.append(if (ch in 'A'..'Z') (ch.code + 32).toChar() else ch)
            offsets[count++] = i
            i++
            continue
        }
        val cp = text.codePointAt(i)
        val step = Character.charCount(cp)
        if (!isCombiningMark(cp)) {
            val nfd = Normalizer.normalize(text.substring(i, i + step), Normalizer.Form.NFD)
            offsets = appendNfdFolded(nfd, i, sb, offsets, count).also { count = it.first }.second
        }
        i += step
    }
    return FoldedText(sb.toString(), offsets.copyOf(count))
}

private fun appendNfdFolded(
    nfd: String,
    origOffset: Int,
    sb: StringBuilder,
    initialOffsets: IntArray,
    initialCount: Int,
): Pair<Int, IntArray> {
    var offsets = initialOffsets
    var count = initialCount
    var j = 0
    while (j < nfd.length) {
        val ncp = nfd.codePointAt(j)
        val nstep = Character.charCount(ncp)
        if (!isCombiningMark(ncp)) {
            val lower = String(intArrayOf(ncp), 0, 1).lowercase(Locale.ROOT)
            for (k in lower.indices) {
                if (count >= offsets.size) offsets = offsets.copyOf(offsets.size * 2)
                sb.append(lower[k])
                offsets[count++] = origOffset
            }
        }
        j += nstep
    }
    return count to offsets
}

private fun String.trimTrailingChars(chars: Set<Char>): String {
    var end = length
    while (end > 0 && this[end - 1] in chars) end--
    return if (end == length) this else substring(0, end)
}

private val LIST_MARKER: Pattern = Rx.compile("^(?:[-*•]|[0-9]+\\))(?=${Rx.SP}|\\z)")

/** Tira o marcador de lista (`- `, `* `, `• `, `1) `) para o limite de um item ser reconhecido. */
private fun stripListMarker(clause: String): String {
    val matcher = LIST_MARKER.matcher(clause)
    return if (matcher.find()) clause.substring(matcher.end()).rustTrim() else clause
}

private fun splitClauses(text: String): List<String> {
    val clauses = mutableListOf<String>()
    var start = 0
    var i = 0
    while (i < text.length) {
        val cp = text.codePointAt(i)
        val step = Character.charCount(cp)
        val isNewline = cp == '\n'.code
        val isPunct = cp <= 0x7F && cp.toChar() in SENTENCE_PUNCT
        val endsAtPunct = isPunct && (i + step >= text.length || isRustWhitespace(text.codePointAt(i + step)))
        if (isNewline || endsAtPunct) {
            val slice = text.substring(start, i).rustTrim().trimTrailingChars(SENTENCE_PUNCT).rustTrim()
            if (slice.isNotEmpty()) clauses += slice
            start = i + step
        }
        i += step
    }
    if (start < text.length) {
        val tail = text.substring(start).rustTrim().trimTrailingChars(SENTENCE_PUNCT).rustTrim()
        if (tail.isNotEmpty()) clauses += tail
    }
    return clauses
}

private fun hasWords(text: String): Boolean = text.codePoints().anyMatch(::isRustAlphanumeric)

private fun cleanEdge(text: String): String = text.rustTrim().trimTrailingChars(SPLIT_PUNCT).rustTrim()

private class ScopeCollector {
    val requirements = mutableListOf<String>()
    val exclusions = mutableListOf<String>()
    val suggestions = mutableListOf<String>()

    fun classify(clause: String) {
        val folded = foldForMatch(clause)
        val inline = INLINE_EXCLUSION.matcher(folded.folded)
        if (WHOLE_CLAUSE_EXCLUSION.hits(folded.folded)) {
            addExclusion(clause, folded)
        } else if (inline.find()) {
            val split = folded.origStart[inline.start()]
            addWanted(cleanEdge(clause.substring(0, split)), null)
            addExclusion(clause.substring(split).rustTrim().trimTrailingChars(SENTENCE_PUNCT).rustTrim(), null)
        } else {
            addWanted(clause, folded)
        }
    }

    /** Limite até o fim, ou até uma ordem ou sugestão nova, que é classificada à parte. */
    private fun addExclusion(clause: String, prefolded: FoldedText?) {
        val folded = prefolded ?: foldForMatch(clause)
        val end = exclusionEnd(folded.folded)?.let { folded.origStart[it] } ?: clause.length
        val limit = cleanEdge(clause.substring(0, end))
        if (limit.isNotEmpty()) exclusions += limit
        if (end < clause.length) classify(clause.substring(end).rustTrim())
    }

    /** Trecho sem limite: requisito, sugestão ou os dois separados pelo marcador depois da vírgula. */
    private fun addWanted(clause: String, prefolded: FoldedText?) {
        val folded = prefolded ?: foldForMatch(clause)
        val text = folded.folded
        val marker = SUGGESTION_AFTER_COMMA.matcher(text)
        if (marker.find() && hasWords(text.substring(marker.end(1)))) {
            val next = ORDER_AFTER_SUGGESTION.matcher(text.substring(marker.end(1)))
            if (next.find()) {
                // "troque X, se der, e revise Y": o marcador vale para X.
                suggestions += cleanEdge(clause.substring(0, folded.origStart[marker.end(1)]))
                addWanted(clause.substring(folded.origStart[marker.end(1) + next.start(1)]).rustTrim(), null)
            } else {
                // "troque X, se der, revise Y": o marcador vale para Y.
                val start = folded.origStart[marker.start(1)]
                addWanted(cleanEdge(clause.substring(0, start)), null)
                suggestions += clause.substring(start).rustTrim()
            }
        } else if (hasWords(text)) {
            if (OPTIONAL_MARKER.hits(text)) suggestions += clause else requirements += clause
        }
    }

    /** Onde o limite termina e começa uma ordem nova ou uma sugestão, como índice de [folded]. */
    private fun exclusionEnd(folded: String): Int? {
        val order = ORDER_AFTER_COMMA.matcher(folded)
        val without = ORDER_AFTER_WITHOUT.matcher(folded)
        val suggestion = SUGGESTION_AFTER_COMMA.matcher(folded)
        return listOfNotNull(
            if (order.find()) order.start(1) else null,
            if (WITHOUT_START.hits(folded) && without.find()) maxOf(without.start(1), without.start(2)) else null,
            if (suggestion.find() && hasWords(folded.substring(suggestion.end(1)))) suggestion.start(1) else null,
        ).minOrNull()
    }
}

/**
 * Separa o pedido em requisitos, exclusões e sugestões literais, na ordem do original.
 * Compara marcadores sem diferenciar maiúsculas nem acentos; preserva a grafia original.
 */
fun splitScope(text: String): ScopeParts {
    val parts = ScopeCollector()
    for (raw in splitClauses(text)) {
        val clause = stripListMarker(raw)
        // Só dígitos é o número de um item de lista ("1. "), não um requisito.
        if (!clause.all { it in '0'..'9' }) parts.classify(clause)
    }
    return ScopeParts(parts.requirements, parts.exclusions, parts.suggestions)
}

/**
 * Verdadeiro para continuações curtas (até 4 palavras começando por continue/siga/... ou após
 * sim/ok/pode/yes), que devem permanecer inalteradas em qualquer modo de escopo.
 */
fun isShortContinuation(text: String): Boolean {
    val words = splitWhitespaceTokens(text).mapNotNull { token ->
        token.trim { it in EDGE_PUNCT }.ifEmpty { null }?.let { foldForMatch(it).folded }
    }
    if (words.isEmpty() || words.size > MAX_CONTINUATION_WORDS) return false
    var idx = 0
    while (idx < words.size && words[idx] in CONTINUATION_LEADERS) idx++
    val first = words.getOrNull(idx) ?: return false
    val second = words.getOrNull(idx + 1)
    return first in CONTINUATION_SINGLE || (second != null && (first to second) in CONTINUATION_PAIRS)
}

private fun splitWhitespaceTokens(text: String): List<String> {
    val out = mutableListOf<String>()
    var start = -1
    var i = 0
    while (i < text.length) {
        val cp = text.codePointAt(i)
        val step = Character.charCount(cp)
        if (isRustWhitespace(cp)) {
            if (start >= 0) {
                out += text.substring(start, i)
                start = -1
            }
        } else if (start < 0) {
            start = i
        }
        i += step
    }
    if (start >= 0) out += text.substring(start)
    return out
}

private fun modeTitle(mode: ScopeMode, pt: Boolean): String = when (mode) {
    ScopeMode.ESSENCIAL -> if (pt) "Essencial" else "Essential"
    ScopeMode.EQUILIBRADO -> if (pt) "Equilibrado" else "Balanced"
    ScopeMode.EXPANDIDO -> if (pt) "Expandido" else "Expanded"
    ScopeMode.LIVRE -> if (pt) "Exploração livre" else "Free exploration"
}

private fun modePhrase(mode: ScopeMode, pt: Boolean): String = when (mode) {
    ScopeMode.ESSENCIAL -> if (pt) {
        "Faça só o que foi pedido, com a menor mudança que resolve. Não acrescente extras."
    } else {
        "Do only what was asked, with the smallest change that works. Add no extras."
    }
    ScopeMode.EQUILIBRADO -> if (pt) {
        "Faça o que foi pedido e o necessário para funcionar bem. Liste extras como sugestão, sem fazer."
    } else {
        "Do what was asked and what it needs to work well. List extras as suggestions without doing them."
    }
    ScopeMode.EXPANDIDO -> if (pt) {
        "Faça o que foi pedido e proponha melhorias relacionadas, marcadas como opcionais. Só faça as que eu aprovar."
    } else {
        "Do what was asked and propose related improvements, marked as optional. Only do the ones I approve."
    }
    ScopeMode.LIVRE -> if (pt) {
        "Explore alternativas diferentes, dentro dos limites do pedido. Tudo além dele é opcional."
    } else {
        "Explore different alternatives, within the limits of the request. Anything beyond it is optional."
    }
}

private const val PT_LIMITS_PREFIX = "- Limites do pedido, valem em qualquer escopo: \""
private const val EN_LIMITS_PREFIX = "- Limits in the request, valid in any scope: \""
private const val PT_ORDER_LINE = "- Mantenha a ordem pedida."
private const val EN_ORDER_LINE = "- Keep the requested order."
private val SCOPE_SEPARATORS = listOf("\n\n", "\r\n\r\n")

private fun parseKnownScopeBlock(block: String, pt: Boolean): ScopeMode? {
    val lines = block.split('\n')
    if (lines.size !in 2..4) return null
    val headerPrefix = if (pt) "Escopo: " else "Scope: "
    val mode = ScopeMode.entries.firstOrNull { "$headerPrefix${modeTitle(it, pt)}" == lines[0] } ?: return null
    if (lines[1] != "- ${modePhrase(mode, pt)}") return null
    val limitsPrefix = if (pt) PT_LIMITS_PREFIX else EN_LIMITS_PREFIX
    val orderLine = if (pt) PT_ORDER_LINE else EN_ORDER_LINE
    var idx = 2
    if (idx < lines.size && lines[idx].startsWith(limitsPrefix) && lines[idx].endsWith("\"")) {
        idx++
    }
    if (idx < lines.size && lines[idx] == orderLine) {
        idx++
    }
    return mode.takeIf { idx == lines.size }
}

/** Detecta o [ScopeMode] do último bloco de escopo conhecido no fim de [text], se houver. */
fun detectScopeMode(text: String): ScopeMode? {
    for (sep in SCOPE_SEPARATORS) {
        val pos = text.lastIndexOf(sep)
        if (pos >= 0) {
            val candidate = text.substring(pos + sep.length)
            parseKnownScopeBlock(candidate, pt = true)?.let { return it }
            parseKnownScopeBlock(candidate, pt = false)?.let { return it }
        }
    }
    return null
}

/**
 * Remove todos os blocos finais de escopo conhecidos (em loop, igual ao Rust) e devolve o texto
 * original exato (byte a byte). Se não houver bloco conhecido no fim, devolve [text] inalterado.
 */
fun stripScope(text: String): String {
    var cur = text
    while (true) {
        var stripped: String? = null
        for (sep in SCOPE_SEPARATORS) {
            val pos = cur.lastIndexOf(sep)
            if (pos >= 0) {
                val candidate = cur.substring(pos + sep.length)
                if (parseKnownScopeBlock(candidate, pt = true) != null ||
                    parseKnownScopeBlock(candidate, pt = false) != null
                ) {
                    stripped = cur.substring(0, pos)
                    break
                }
            }
        }
        cur = stripped ?: return cur
    }
}

/**
 * Aplica [mode] usando [base] (já sem bloco de escopo) e [parts] pré-calculados, evitando
 * re-executar [stripScope] e [splitScope] em cada troca de modo na prévia.
 */
fun applyScopeWithParts(
    base: String,
    parts: ScopeParts,
    mode: ScopeMode,
    defaultLang: String = "pt",
    isContinuation: Boolean = isShortContinuation(base),
): String {
    if (base.rustTrim().isEmpty() || isContinuation) return base
    val resolvedLang = (detectLanguage(base) ?: defaultLang).trim().lowercase(Locale.ROOT)
    val pt = resolvedLang.startsWith("pt")
    val block = buildString {
        append(if (pt) "Escopo: " else "Scope: ")
        append(modeTitle(mode, pt))
        append('\n')
        append("- ")
        append(modePhrase(mode, pt))
        if (parts.exclusions.isNotEmpty()) {
            append('\n')
            append(if (pt) "- Limites do pedido, valem em qualquer escopo: " else "- Limits in the request, valid in any scope: ")
            append(parts.exclusions.joinToString("; ") { "\"$it\"" })
        }
        if (parts.requirements.size >= 2) {
            append('\n')
            append(if (pt) PT_ORDER_LINE else EN_ORDER_LINE)
        }
    }
    return "$base\n\n$block"
}

/**
 * Aplica [mode] ao pedido preservando o original byte a byte (ou substituindo bloco anterior
 * já aplicado). Texto vazio ou continuação curta retorna idêntico nos quatro modos.
 */
fun applyScope(text: String, mode: ScopeMode, defaultLang: String = "pt"): String {
    val base = stripScope(text)
    if (base.rustTrim().isEmpty() || isShortContinuation(base)) return base
    return applyScopeWithParts(
        base = base,
        parts = splitScope(base),
        mode = mode,
        defaultLang = defaultLang,
        isContinuation = false,
    )
}
