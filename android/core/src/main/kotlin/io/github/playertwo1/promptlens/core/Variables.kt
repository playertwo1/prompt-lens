package io.github.playertwo1.promptlens.core

import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.format.DateTimeFormatter
import java.util.Locale
import java.util.UUID

/**
 * Valores das variáveis vivas. `null` = indisponível (o marcador fica como o usuário escreveu).
 * `branch` e `workspace` vêm do projeto; no celular a leitura de `.git` não existe (A2.1 §6).
 */
data class Variables(
    val branch: String? = null,
    val workspace: String? = null,
    val clipboard: String? = null,
    val date: String? = null,
    val time: String? = null,
    val datetime: String? = null,
    val selection: String? = null,
) {
    /** Valor da variável [name] já normalizada (minúsculas), ou null. */
    fun value(name: String): String? = when (name) {
        "branch" -> branch
        "workspace" -> workspace
        "clipboard" -> clipboard
        "date" -> date
        "time" -> time
        "datetime" -> datetime
        "selection" -> selection
        "uuid" -> UUID.randomUUID().toString()
        "day" -> resolveDayName(date, datetime)
        else -> null
    }

    companion object {
        val KNOWN_NAMES: Set<String> =
            setOf("branch", "workspace", "clipboard", "date", "time", "datetime", "selection", "uuid", "day")
    }
}

private enum class PipeModifier {
    Uppercase,
    Lowercase,
    Trim,
    PercentEncode,
}

private data class ParsedToken(
    val name: String,
    val offset: String?,
    val format: String?,
    val modifiers: List<PipeModifier>,
)

private fun asciiLowercase(s: String): String = buildString(s.length) {
    s.forEach { append(if (it in 'A'..'Z') it + 32 else it) }
}

/** Nome do marcador `{{...}}`: aparado e em minúsculas ASCII (espaços internos não são removidos). */
private fun markerName(inner: String): String = asciiLowercase(inner.rustTrim())

private fun parseModifier(raw: String): PipeModifier? = when (asciiLowercase(raw.rustTrim())) {
    "uppercase", "upper" -> PipeModifier.Uppercase
    "lowercase", "lower" -> PipeModifier.Lowercase
    "trim" -> PipeModifier.Trim
    "percent-encode", "urlencode", "percent_encode" -> PipeModifier.PercentEncode
    else -> null
}

private fun applyModifier(value: String, modifier: PipeModifier): String = when (modifier) {
    PipeModifier.Uppercase -> value.uppercase(Locale.ROOT)
    PipeModifier.Lowercase -> value.lowercase(Locale.ROOT)
    PipeModifier.Trim -> value.trim()
    PipeModifier.PercentEncode -> percentEncode(value)
}

private fun percentEncode(input: String): String {
    val bytes = input.toByteArray(Charsets.UTF_8)
    val sb = StringBuilder(bytes.size)
    for (b in bytes) {
        val u = b.toInt() and 0xFF
        val ch = u.toChar()
        val unreserved = (ch in 'A'..'Z') ||
            (ch in 'a'..'z') ||
            (ch in '0'..'9') ||
            ch == '-' ||
            ch == '_' ||
            ch == '.' ||
            ch == '~'
        if (unreserved) {
            sb.append(ch)
        } else {
            sb.append('%')
            sb.append(HEX_CHARS[(u ushr 4) and 0xF])
            sb.append(HEX_CHARS[u and 0xF])
        }
    }
    return sb.toString()
}

private const val HEX_CHARS = "0123456789ABCDEF"

private fun splitPipeSegments(inner: String): List<String> {
    val segments = mutableListOf<String>()
    val current = StringBuilder()
    var inQuotes = false
    for (ch in inner) {
        when {
            ch == '"' -> {
                inQuotes = !inQuotes
                current.append(ch)
            }
            ch == '|' && !inQuotes -> {
                segments.add(current.toString())
                current.setLength(0)
            }
            else -> current.append(ch)
        }
    }
    segments.add(current.toString())
    return segments
}

private fun parseQuotedParam(rest: String, key: String): Pair<String, String>? {
    val idx = rest.indexOf("$key=\"")
    if (idx < 0) return null
    val valStart = idx + key.length + 2
    val valEnd = rest.indexOf('"', valStart)
    if (valEnd < 0) return null
    val value = rest.substring(valStart, valEnd)
    val remaining = (rest.substring(0, idx) + " " + rest.substring(valEnd + 1)).trim()
    return value to remaining
}

private fun parseToken(inner: String): ParsedToken? {
    val segments = splitPipeSegments(inner)
    val head = segments.firstOrNull()?.rustTrim().orEmpty()
    if (head.isEmpty()) return null
    val modifiers = parseModifiers(segments) ?: return null
    val spaceIdx = head.indexOfFirst { it == ' ' || it == '\t' }
    return if (spaceIdx < 0) {
        ParsedToken(name = asciiLowercase(head), offset = null, format = null, modifiers = modifiers)
    } else {
        parseParameterizedToken(head, spaceIdx, modifiers)
    }
}

private fun parseModifiers(segments: List<String>): List<PipeModifier>? {
    val modifiers = ArrayList<PipeModifier>((segments.size - 1).coerceAtLeast(0))
    for (i in 1 until segments.size) {
        val m = parseModifier(segments[i]) ?: return null
        modifiers.add(m)
    }
    return modifiers
}

private fun parseParameterizedToken(
    head: String,
    spaceIdx: Int,
    modifiers: List<PipeModifier>,
): ParsedToken? {
    val name = asciiLowercase(head.substring(0, spaceIdx))
    if (name != "date" && name != "time" && name != "datetime") return null
    var rest = head.substring(spaceIdx).trim()
    var offset: String? = null
    var format: String? = null
    parseQuotedParam(rest, "offset")?.let { (v, rem) ->
        offset = v
        rest = rem
    }
    parseQuotedParam(rest, "format")?.let { (v, rem) ->
        format = v
        rest = rem
    }
    return if (rest.isNotEmpty()) {
        null
    } else {
        ParsedToken(name = name, offset = offset, format = format, modifiers = modifiers)
    }
}

private fun parseBaseDateTime(vars: Variables): LocalDateTime? {
    vars.datetime?.let { dt ->
        runCatching { LocalDateTime.parse(dt, BASE_DATETIME_FMT) }.getOrNull()?.let { return it }
    }
    val date = vars.date?.let { d -> runCatching { LocalDate.parse(d, BASE_DATE_FMT) }.getOrNull() }
    val time = vars.time?.let { t -> runCatching { LocalTime.parse(t, BASE_TIME_FMT) }.getOrNull() }
    return when {
        date != null && time != null -> LocalDateTime.of(date, time)
        date != null -> date.atStartOfDay()
        time != null -> LocalDate.of(2000, 1, 1).atTime(time)
        else -> null
    }
}

private const val MIN_DATE_YEAR = 1
private const val MAX_DATE_YEAR = 9999

private fun applyDateOffset(base: LocalDateTime, offset: String): LocalDateTime? {
    val match = OFFSET_REGEX.matchEntire(offset.trim()) ?: return null
    val sign = if (match.groupValues[1] == "-") -1L else 1L
    val amount = match.groupValues[2].toLongOrNull()
        ?.let { magnitude -> runCatching { Math.multiplyExact(magnitude, sign) }.getOrNull() }
        ?: return null
    val shifted = runCatching {
        when (match.groupValues[3]) {
            "y", "Y" -> base.plusYears(amount)
            "M", "mo" -> base.plusMonths(amount)
            "w", "W" -> base.plusWeeks(amount)
            "d", "D" -> base.plusDays(amount)
            "h", "H" -> base.plusHours(amount)
            "m" -> base.plusMinutes(amount)
            else -> null
        }
    }.getOrNull()
    return shifted?.takeIf { it.year in MIN_DATE_YEAR..MAX_DATE_YEAR }
}

private fun formatDateTime(dt: LocalDateTime, pattern: String): String {
    val year = "%04d".format(Locale.ROOT, dt.year)
    val month = "%02d".format(Locale.ROOT, dt.monthValue)
    val day = "%02d".format(Locale.ROOT, dt.dayOfMonth)
    val hour = "%02d".format(Locale.ROOT, dt.hour)
    val minute = "%02d".format(Locale.ROOT, dt.minute)
    val second = "%02d".format(Locale.ROOT, dt.second)
    return pattern
        .replace("%Y", year)
        .replace("YYYY", year)
        .replace("yyyy", year)
        .replace("%m", month)
        .replace("MM", month)
        .replace("%d", day)
        .replace("DD", day)
        .replace("dd", day)
        .replace("%H", hour)
        .replace("HH", hour)
        .replace("%M", minute)
        .replace("mm", minute)
        .replace("%S", second)
        .replace("ss", second)
}

private fun resolveDayName(date: String?, datetime: String?): String? {
    val localDate = date?.let { runCatching { LocalDate.parse(it, BASE_DATE_FMT) }.getOrNull() }
        ?: datetime?.let { runCatching { LocalDateTime.parse(it, BASE_DATETIME_FMT).toLocalDate() }.getOrNull() }
        ?: return null
    return when (localDate.dayOfWeek) {
        DayOfWeek.MONDAY -> "Monday"
        DayOfWeek.TUESDAY -> "Tuesday"
        DayOfWeek.WEDNESDAY -> "Wednesday"
        DayOfWeek.THURSDAY -> "Thursday"
        DayOfWeek.FRIDAY -> "Friday"
        DayOfWeek.SATURDAY -> "Saturday"
        DayOfWeek.SUNDAY -> "Sunday"
    }
}

private fun resolveToken(token: ParsedToken, vars: Variables): String? {
    val base = if (token.offset != null || token.format != null) {
        val dt = parseBaseDateTime(vars) ?: return null
        val shifted = token.offset?.let { applyDateOffset(dt, it) ?: return null } ?: dt
        val fmt = token.format ?: when (token.name) {
            "date" -> "YYYY-MM-DD"
            "time" -> "HH:mm"
            else -> "YYYY-MM-DD HH:mm"
        }
        formatDateTime(shifted, fmt)
    } else {
        vars.value(token.name) ?: return null
    }
    var result = base
    for (modifier in token.modifiers) {
        result = applyModifier(result, modifier)
    }
    return result
}

private val BASE_DATE_FMT: DateTimeFormatter = DateTimeFormatter.ISO_LOCAL_DATE
private val BASE_TIME_FMT: DateTimeFormatter = DateTimeFormatter.ofPattern("HH:mm")
private val BASE_DATETIME_FMT: DateTimeFormatter = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm")
private val OFFSET_REGEX: Regex = Regex("^([+-]?)(\\d+)(mo|[yYMwWdDhHm])$")

/**
 * Expande as variáveis conhecidas em [text]. Uma passada: o valor inserido não é reexpandido.
 * Marcador desconhecido, sem valor ou sem fechamento fica como está.
 */
fun expand(text: String, vars: Variables): String {
    val out = StringBuilder(text.length)
    var rest = text
    while (true) {
        val start = rest.indexOf("{{")
        if (start < 0) break
        out.append(rest, 0, start)
        val after = rest.substring(start + 2)
        val end = after.indexOf("}}")
        if (end < 0) {
            out.append(rest.substring(start))
            rest = ""
            break
        }
        val inner = after.substring(0, end)
        val value = parseToken(inner)?.let { resolveToken(it, vars) }
        if (value != null) {
            out.append(value)
        } else {
            out.append(rest, start, start + 2 + end + 2)
        }
        rest = after.substring(end + 2)
    }
    out.append(rest)
    return out.toString()
}

/**
 * Remove o primeiro marcador `{{cursor}}` (ignorando caixa e espaços das pontas) e devolve o texto
 * limpo com o offset em **bytes UTF-8** onde ele estava. Sem marcador: `(text, null)`.
 */
fun extractCursor(text: String): Pair<String, Int?> {
    var rest = text
    var prefixLen = 0
    while (true) {
        val start = rest.indexOf("{{")
        if (start < 0) break
        val after = rest.substring(start + 2)
        val end = after.indexOf("}}")
        if (end < 0) break
        if (asciiLowercase(after.substring(0, end).rustTrim()) == "cursor") {
            val offset = prefixLen + start
            val tail = after.substring(end + 2)
            val clean = text.substring(0, offset) + tail
            return Pair(clean, utf8Len(text, 0, offset))
        }
        val advance = start + 2 + end + 2
        prefixLen += advance
        rest = rest.substring(advance)
    }
    return Pair(text, null)
}

/** Expande cada texto de uma lista (regras aplicáveis). */
fun expandAll(texts: List<String>, vars: Variables): List<String> = texts.map { expand(it, vars) }

/** Estrutura com as variáveis expandidas nos cabeçalhos e no rótulo. */
fun expandStructure(structure: Structure, vars: Variables): Structure = Structure(
    id = structure.id,
    label = expand(structure.label, vars),
    sections = structure.sections.map { expand(it, vars) },
)

/** Marcador que [expand] deixaria como está. */
data class MissingVariable(
    /** Marcador completo como aparece no texto, por exemplo `{{clipboard}}`. */
    val marker: String,
    /** Nome normalizado (aparado, minúsculas). */
    val name: String,
    /** `true` = nome desconhecido; `false` = variável conhecida sem valor agora. */
    val unknown: Boolean,
)

/**
 * Função nova (não existe no Rust): lista os marcadores que [expand] NÃO substituiria, para bloquear
 * o envio. Um marcador é "faltando" quando o nome não é conhecido ou quando a variável não tem valor.
 * Sem fechamento `}}` não é marcador. Repetidos aparecem uma vez, na ordem do texto.
 */
fun missingVariables(text: String, vars: Variables): List<MissingVariable> {
    val found = LinkedHashMap<String, MissingVariable>()
    var rest = text
    while (true) {
        val start = rest.indexOf("{{")
        if (start < 0) break
        val after = rest.substring(start + 2)
        val end = after.indexOf("}}")
        if (end < 0) break
        val inner = after.substring(0, end)
        val marker = "{{$inner}}"
        val parsed = parseToken(inner)
        if (parsed == null) {
            val name = markerName(inner)
            found.putIfAbsent(marker, MissingVariable(marker, name, unknown = true))
        } else {
            val known = parsed.name in Variables.KNOWN_NAMES
            if (!known || resolveToken(parsed, vars) == null) {
                found.putIfAbsent(marker, MissingVariable(marker, parsed.name, unknown = !known))
            }
        }
        rest = after.substring(end + 2)
    }
    return found.values.toList()
}
