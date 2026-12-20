package io.github.playertwo1.promptlens.core

import java.util.regex.Matcher
import java.util.regex.Pattern

/**
 * Ponto único de criação de regex do núcleo (porte do `regex` do Rust).
 *
 * O `java.util.regex` do Android é o motor ICU, que não é igual ao do JVM. Por isso:
 * - nenhum padrão usa `UNICODE_CHARACTER_CLASS` nem `(?U)`: as classes do Rust (`\s`, `\w`, `\b`)
 *   são escritas à mão com `\p{...}` e intervalos, idênticas nos dois motores;
 * - `$` do Rust (fim do texto) é `\z`; `[` e `}` literais dentro de classe ficam escapados;
 * - só `CASE_INSENSITIVE | UNICODE_CASE`, flags aceitas pelos dois motores;
 * - padrões são constantes compiladas uma vez (campos `private val` nos módulos).
 *
 * Todas as constantes abaixo são strings de padrão, sem `$` literal (os `$` são templates Kotlin).
 */
internal object Rx {
    /** Corpo de classe equivalente ao `\s` do Rust (propriedade White_Space). */
    const val SPACE_BODY =
        "\\t\\n\\u000B\\f\\r \\u0085\\u00A0\\u1680\\u2000-\\u200A\\u2028\\u2029\\u202F\\u205F\\u3000"

    /** Corpo de classe equivalente ao `\w` do Rust (Alphabetic, M, Nd, Pc, Join_Control). */
    const val WORD_BODY = "\\p{IsAlphabetic}\\p{M}\\p{Nd}\\p{Pc}\\u200C\\u200D"

    /** `\s` */
    const val SP = "[$SPACE_BODY]"

    /** `\S` */
    const val NSP = "[^$SPACE_BODY]"

    /** `\w` */
    const val W = "[$WORD_BODY]"

    /** `\b`, escrito como lookaround para não depender de flags de classe. */
    const val B = "(?:(?<=$W)(?!$W)|(?<!$W)(?=$W))"

    /** `\s*` do Rust em forma portátil. */
    const val SPS = "$SP*"

    fun compile(pattern: String, caseInsensitive: Boolean = false): Pattern =
        if (caseInsensitive) {
            Pattern.compile(pattern, Pattern.CASE_INSENSITIVE or Pattern.UNICODE_CASE)
        } else {
            Pattern.compile(pattern)
        }
}

/** `find()` sobre o texto inteiro. */
internal fun Pattern.hits(text: CharSequence): Boolean = matcher(text).find()

/** `lookingAt()` a partir de `from` (equivale a casar em `&s[from..]` com `\A` no Rust). */
internal fun Pattern.lookingAtFrom(text: String, from: Int): Matcher? {
    val m = matcher(text)
    m.region(from, text.length)
    return if (m.lookingAt()) m else null
}

/** Substitui cada ocorrência de [pattern] pelo retorno de [replacement] (null = mantém o trecho). */
internal inline fun Pattern.replaceEach(text: String, replacement: (Matcher) -> String?): String {
    val m = matcher(text)
    var out: StringBuilder? = null
    var last = 0
    while (m.find()) {
        val rep = replacement(m) ?: continue
        val buf = out ?: StringBuilder(text.length).also { out = it }
        buf.append(text, last, m.start()).append(rep)
        last = m.end()
    }
    val buf = out ?: return text
    return buf.append(text, last, text.length).toString()
}

// ---------------------------------------------------------------------------
// Semântica de caracteres do Rust (char::is_whitespace, is_alphanumeric, trim...)
// ---------------------------------------------------------------------------

/** `char::is_whitespace` do Rust (White_Space). */
internal fun isRustWhitespace(cp: Int): Boolean =
    cp in 9..13 || cp == 32 || cp == 0x85 || cp == 0xA0 || cp == 0x1680 ||
        cp in 0x2000..0x200A || cp == 0x2028 || cp == 0x2029 || cp == 0x202F ||
        cp == 0x205F || cp == 0x3000

/** `char::is_alphanumeric` do Rust (Alphabetic ou Numeric). */
internal fun isRustAlphanumeric(cp: Int): Boolean {
    if (Character.isAlphabetic(cp)) return true
    val t = Character.getType(cp)
    return t == Character.DECIMAL_DIGIT_NUMBER.toInt() ||
        t == Character.LETTER_NUMBER.toInt() ||
        t == Character.OTHER_NUMBER.toInt()
}

/** `char::is_ascii_punctuation` do Rust. */
internal fun isAsciiPunctuation(cp: Int): Boolean =
    cp in 33..47 || cp in 58..64 || cp in 91..96 || cp in 123..126

/** Letra ou marca Unicode (`\p{L}` ou `\p{M}`). */
internal fun isLetterOrMark(cp: Int): Boolean {
    return when (Character.getType(cp)) {
        Character.UPPERCASE_LETTER.toInt(), Character.LOWERCASE_LETTER.toInt(),
        Character.TITLECASE_LETTER.toInt(), Character.MODIFIER_LETTER.toInt(),
        Character.OTHER_LETTER.toInt(), Character.NON_SPACING_MARK.toInt(),
        Character.COMBINING_SPACING_MARK.toInt(), Character.ENCLOSING_MARK.toInt() -> true
        else -> false
    }
}

internal fun isAsciiAlnum(c: Char): Boolean = c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9'

/** Espaço em branco nas pontas, como `str::trim` do Rust. */
internal fun String.rustTrimStart(): String {
    var i = 0
    while (i < length) {
        val cp = codePointAt(i)
        if (!isRustWhitespace(cp)) break
        i += Character.charCount(cp)
    }
    return if (i == 0) this else substring(i)
}

internal fun String.rustTrimEnd(): String {
    var e = length
    while (e > 0) {
        val cp = codePointBefore(e)
        if (!isRustWhitespace(cp)) break
        e -= Character.charCount(cp)
    }
    return if (e == length) this else substring(0, e)
}

internal fun String.rustTrim(): String = rustTrimStart().rustTrimEnd()

/** Número de caracteres Unicode (`chars().count()` do Rust). */
internal fun String.charCount(): Int = codePointCount(0, length)

/** Primeiros [n] caracteres Unicode (`chars().take(n)` do Rust). */
internal fun String.takeChars(n: Int): String {
    if (n <= 0) return ""
    val total = charCount()
    if (n >= total) return this
    return substring(0, offsetByCodePoints(0, n))
}

/** Bytes UTF-8 de `s[from until to]` (índices em UTF-16), sem alocar a string. */
internal fun utf8Len(s: CharSequence, from: Int = 0, to: Int = s.length): Int {
    var n = 0
    var i = from
    while (i < to) {
        val c = s[i]
        n += when {
            c.code < 0x80 -> 1
            c.code < 0x800 -> 2
            Character.isHighSurrogate(c) && i + 1 < to && Character.isLowSurrogate(s[i + 1]) -> {
                i++
                4
            }
            Character.isSurrogate(c) -> 1
            else -> 3
        }
        i++
    }
    return n
}

/**
 * Índice UTF-16 do offset em bytes UTF-8 [byteOffset], arredondado para baixo (fronteira anterior).
 * Os offsets expostos pelo núcleo (cursor, faixa de gatilho) são em bytes, como no Rust.
 */
internal fun byteToIndexFloor(s: String, byteOffset: Int): Int {
    var bytes = 0
    var i = 0
    while (i < s.length) {
        val cp = s.codePointAt(i)
        val n = Character.charCount(cp)
        val size = utf8Len(s, i, i + n)
        if (bytes + size > byteOffset) break
        bytes += size
        i += n
    }
    return i
}

/** Índice UTF-16 do offset em bytes UTF-8 [byteOffset], arredondado para cima (próxima fronteira). */
internal fun byteToIndexCeil(s: String, byteOffset: Int): Int {
    val floor = byteToIndexFloor(s, byteOffset)
    if (utf8Len(s, 0, floor) == byteOffset || floor >= s.length) return floor
    return floor + Character.charCount(s.codePointAt(floor))
}
