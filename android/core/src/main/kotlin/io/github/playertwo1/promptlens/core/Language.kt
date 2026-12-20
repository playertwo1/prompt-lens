package io.github.playertwo1.promptlens.core

import java.util.regex.Pattern

/** Palavra de prosa com a posição (índice UTF-16) no texto já sem código e citações. */
private class Word(val text: String, val start: Int)

/** Intervalos CJK do Rust: U+3040-30FF, U+3400-9FFF, U+F900-FAFF. */
private fun isCjk(cp: Int): Boolean =
    cp in 0x3040..0x30FF || cp in 0x3400..0x9FFF || cp in 0xF900..0xFAFF

private val FENCED: Pattern = Rx.compile("```[\\s\\S]*?```")
private val INLINE: Pattern = Rx.compile("`[^`\\n]*`")
private val DOUBLE_QUOTED: Pattern = Rx.compile("\"[^\"\\n]*\"|\u201C[^\u201D\\n]*\u201D")
private val GLUE: Pattern = Rx.compile(
    "^(?:the|of|and|or|is|are|was|were|this|that|these|those|it|its|for|with|from|into|on|at|by|as|if|then|when|why|how|what|which|should|would|could|not|but|please|my|your|we|you)\\z",
    true,
)
private val ACCENTED: Pattern = Rx.compile("[\\u00C0-\\u024F\\u1E00-\\u1EFF]")
private val VIETNAMESE_ONLY: Pattern =
    Rx.compile("[\\u0103\\u01A1\\u01B0\\u0111\\u0102\\u01A0\\u01AF\\u0110\\u1EA0-\\u1EF9]")

private fun stripSingleQuoted(text: String): String {
    val cps = text.codePoints().toArray()
    val out = StringBuilder(text.length)
    var i = 0
    while (i < cps.size) {
        if (cps[i] == '\''.code && (i == 0 || !isRustAlphanumeric(cps[i - 1]))) {
            var j = i + 1
            var close = -1
            while (j < cps.size && cps[j] != '\n'.code) {
                if (cps[j] == '\''.code && (j + 1 == cps.size || !isRustAlphanumeric(cps[j + 1]))) {
                    close = j
                    break
                }
                j++
            }
            if (close >= 0) {
                out.append(' ')
                i = close + 1
                continue
            }
        }
        out.appendCodePoint(cps[i])
        i++
    }
    return out.toString()
}

/** Texto sem blocos de código, código inline, textos entre aspas e entre aspas simples. */
private fun stripNonProse(text: String): String {
    var t = FENCED.matcher(text).replaceAll(" ")
    t = INLINE.matcher(t).replaceAll(" ")
    t = DOUBLE_QUOTED.matcher(t).replaceAll(" ")
    return stripSingleQuoted(t)
}

/** Palavras: corrida de letras/marcas (fora de CJK) ou um caractere CJK isolado. */
private fun wordsOf(stripped: String): List<Word> {
    val out = mutableListOf<Word>()
    var i = 0
    val n = stripped.length
    while (i < n) {
        val cp = stripped.codePointAt(i)
        val size = Character.charCount(cp)
        if (!isCjk(cp) && isLetterOrMark(cp)) {
            var j = i + size
            while (j < n) {
                val cp2 = stripped.codePointAt(j)
                if (isCjk(cp2) || !isLetterOrMark(cp2)) break
                j += Character.charCount(cp2)
            }
            out += Word(stripped.substring(i, j), i)
            i = j
        } else {
            if (isCjk(cp)) out += Word(stripped.substring(i, i + size), i)
            i += size
        }
    }
    return out
}

/** `proseWords`: as palavras do texto "falado", sem código nem trechos citados. */
fun proseWords(text: String): List<String> = wordsOf(stripNonProse(text)).map { it.text }

private fun shareAtLeast(count: Int, total: Int, num: Int, den: Int): Boolean =
    total > 0 && count * den >= total * num

private fun startsUpper(word: String): Boolean =
    word.isNotEmpty() && Character.isUpperCase(word.codePointAt(0))

private fun startsLower(word: String): Boolean =
    word.isNotEmpty() && Character.isLowerCase(word.codePointAt(0))

private fun isMarked(word: String): Boolean = ACCENTED.matcher(word).find()

/** Início de frase: só espaços/tabs antes, e a fronteira é quebra ou pontuação final. */
private fun sentenceInitial(stripped: String, start: Int): Boolean {
    var i = start
    while (i > 0) {
        val cp = stripped.codePointBefore(i)
        when (cp) {
            ' '.code, '\t'.code -> i -= Character.charCount(cp)
            '\n'.code, '.'.code, '!'.code, '?'.code, 0x2026, 0x3002, 0xFF01, 0xFF1F -> return true
            else -> return false
        }
    }
    return true
}

/** `withoutLabels`: tira rótulos de UI (palavra capitalizada com marcas fora do início de frase, mais até 3 minúsculas marcadas). */
private fun withoutLabels(stripped: String, words: List<Word>): List<String> {
    val drop = HashSet<Int>()
    var i = 0
    while (i < words.size) {
        val w = words[i]
        if (isMarked(w.text) && startsUpper(w.text) && !sentenceInitial(stripped, w.start)) {
            drop += i
            var taken = 0
            while (taken < 3 && i + 1 + taken < words.size) {
                val next = words[i + 1 + taken].text
                if (isMarked(next) && startsLower(next)) {
                    drop += i + 1 + taken
                    taken++
                } else {
                    break
                }
            }
            i += taken
        }
        i++
    }
    return words.filterIndexed { idx, _ -> idx !in drop }.map { it.text }
}

private fun namesLabelsOnly(stripped: String, words: List<Word>): Boolean {
    if (words.none { w -> w.text.any { it.code > 0x7F } }) return false
    val rest = withoutLabels(stripped, words)
    return rest.size >= 2 && rest.all { w -> w.all { it in 'a'..'z' || it in 'A'..'Z' } }
}

private class LatinLang(val code: String, val words: Set<String>, val letters: String)

private val LATIN = listOf(
    LatinLang(
        "es",
        setOf(
            "el", "la", "los", "las", "un", "una", "unos", "unas", "del", "de", "que", "en", "y",
            "es", "por", "para", "con", "se", "su", "al", "lo", "como", "pero", "más", "muy",
            "sin", "sobre", "también", "hasta", "hay", "donde", "cuando", "esta", "este", "esto",
            "ese", "eso", "nos", "les", "todo", "todos", "otro", "otra", "mi", "tu", "ya", "fue",
            "son", "está", "están", "ser",
        ),
        "ñ¿¡",
    ),
    LatinLang(
        "pt",
        setOf(
            "o", "os", "as", "um", "uma", "uns", "umas", "do", "da", "dos", "das", "de", "em",
            "no", "na", "nos", "nas", "que", "não", "por", "para", "com", "se", "seu", "sua", "ao",
            "como", "mas", "mais", "muito", "sem", "sobre", "também", "até", "há", "onde",
            "quando", "esta", "este", "isto", "esse", "isso", "você", "pode", "está", "são", "ser",
            "foi",
        ),
        "ãõ",
    ),
    LatinLang(
        "fr",
        setOf(
            "le", "la", "les", "un", "une", "des", "du", "de", "et", "est", "en", "que", "qui",
            "ne", "pas", "pour", "dans", "sur", "avec", "ce", "cette", "il", "elle", "nous",
            "vous", "ils", "au", "aux", "mais", "ou", "où", "si", "plus", "très", "sont", "être",
            "fait", "mon", "ma", "mes",
        ),
        "èëîïûùœ",
    ),
    LatinLang(
        "de",
        setOf(
            "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer",
            "und", "ist", "nicht", "mit", "für", "auf", "von", "zu", "im", "in", "es", "auch",
            "wie", "bitte", "oder", "aber", "wenn", "dass", "sich", "nach", "bei", "aus", "wird",
            "sind", "noch", "nur", "kann",
        ),
        "äöüß",
    ),
)

private class Cues(val code: String, val kinds: Int, val hits: Int)

private fun latinLanguage(words: List<Word>): String? {
    val scored = LATIN.map { lang ->
        val kinds = HashSet<String>()
        var hits = 0
        words.forEachIndexed { i, w ->
            val probe = if (i == 0) w.text.lowercase() else w.text
            var hit = false
            if (probe == probe.lowercase() && probe in lang.words) {
                kinds += probe
                hit = true
            }
            if (w.text.lowercase().any { lang.letters.indexOf(it) >= 0 }) {
                kinds += "<letters>"
                hit = true
            }
            if (hit) hits++
        }
        Cues(lang.code, kinds.size, hits)
    }.sortedWith(compareByDescending<Cues> { it.kinds }.thenByDescending { it.hits })
    val best = scored[0]
    val next = scored[1]
    return if (best.kinds >= 2 && shareAtLeast(best.hits, words.size, 1, 12) && best.kinds >= 2 * next.kinds) {
        best.code
    } else {
        null
    }
}

private fun countWithScript(words: List<Word>, scripts: Set<Character.UnicodeScript>): Int =
    words.count { w ->
        w.text.codePoints().anyMatch { cp -> Character.UnicodeScript.of(cp) in scripts }
    }

private val KANA = setOf(Character.UnicodeScript.HIRAGANA, Character.UnicodeScript.KATAKANA)

/**
 * Código do idioma (`en`, `vi`, `zh`, `ja`, `ko`, `ru`, `es`, `pt`, `fr`, `de`) ou null quando
 * não há certeza (o modelo decide).
 */
fun detectLanguage(text: String): String? {
    val stripped = stripNonProse(text)
    val words = wordsOf(stripped)
    if (words.isEmpty()) return null
    val total = words.size
    if (namesLabelsOnly(stripped, words)) return "en"
    val glue = words.count { GLUE.matcher(it.text).find() }
    if (shareAtLeast(glue, total, 1, 10)) return null
    val kana = countWithScript(words, KANA)
    val han = countWithScript(words, setOf(Character.UnicodeScript.HAN))
    if (kana > 0 && shareAtLeast(han + kana, total, 3, 10)) return "ja"
    if (shareAtLeast(han, total, 3, 10)) return "zh"
    if (shareAtLeast(countWithScript(words, setOf(Character.UnicodeScript.HANGUL)), total, 3, 10)) return "ko"
    if (shareAtLeast(countWithScript(words, setOf(Character.UnicodeScript.CYRILLIC)), total, 3, 10)) return "ru"
    if (words.any { VIETNAMESE_ONLY.matcher(it.text).find() }) {
        val rest = withoutLabels(stripped, words)
        val marked = rest.count { VIETNAMESE_ONLY.matcher(it).find() || ACCENTED.matcher(it).find() }
        if (shareAtLeast(marked, rest.size, 3, 10)) return "vi"
    }
    return latinLanguage(words)
}

/** `plainlyNotEnglish`: ao menos 2 palavras, quase nenhuma "cola" do inglês e alguma não-ASCII. */
fun plainlyNotEnglish(text: String): Boolean {
    val words = wordsOf(stripNonProse(text))
    val glue = words.count { GLUE.matcher(it.text).find() }
    return words.size >= 2 &&
        !shareAtLeast(glue, words.size, 1, 10) &&
        words.any { w -> w.text.any { it.code > 0x7F } }
}

/** Nome do idioma para o prompt do sistema (`LANGUAGE_NAMES`). */
fun languageName(code: String): String? = when (code) {
    "en" -> "English"
    "vi" -> "Vietnamese"
    "zh" -> "Chinese (Simplified)"
    "ja" -> "Japanese"
    "ko" -> "Korean"
    "es" -> "Spanish"
    "fr" -> "French"
    "de" -> "German"
    "pt" -> "Portuguese"
    "ru" -> "Russian"
    else -> null
}
