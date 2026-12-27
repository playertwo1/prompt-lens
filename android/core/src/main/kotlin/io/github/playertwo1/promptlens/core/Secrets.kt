package io.github.playertwo1.promptlens.core

import java.util.regex.Matcher
import java.util.regex.Pattern

/**
 * Máscara de segredos (porte de `context/secrets.rs`).
 *
 * Toda substituição preserva a contagem de quebras de linha. Redige-se antes de truncar.
 * Os padrões seguem a tabela `SECRET_PATTERN_SPECS` na ordem do Rust, e as entradas são contadas por
 * rótulo, sem nunca guardar o valor original.
 *
 * Complexidade: cada varredura é linear ou quase linear no tamanho do texto. Os caminhos de
 * "segredo contextual" partem de ocorrências de [SECRET_WORD] (não de varredura não-ancorada),
 * como no Rust, para que 1 MiB de entrada hostil não cause retrocesso (ver teste de desempenho).
 */
const val REDACTED = "[redacted]"

/** Um segredo mascarado (sem o valor bruto). */
data class RedactionEntry(
    /** Nome legível: variável, flag ou categoria (`OPENAI_API_KEY`, `GITHUB_TOKEN`...). */
    val label: String,
    /** Placeholder tipado (`[REDACTED_OPENAI_API_KEY]`, `[REDACTED_GITHUB_TOKEN_1]`...). */
    val placeholder: String,
    /** Ocorrências sob esta entrada. */
    val count: Int,
)

/** Texto mascarado, contagem total e entradas nomeadas. */
data class RedactionReport(
    val text: String,
    val count: Int,
    val entries: List<RedactionEntry>,
)

private const val MAX_SECRET_NAME_PAD = 80

private fun isAlreadyRedacted(value: String): Boolean = value.startsWith(REDACTED) || value.startsWith("[REDACTED_")

/** O valor é só uma marca, sem nada do segredo sobrando em volta. */
private fun isExactMarker(value: String): Boolean {
    if (value == REDACTED) return true
    val prefix = "[REDACTED_"
    if (!value.startsWith(prefix)) return false
    val rest = value.substring(prefix.length)
    if (!rest.endsWith("]")) return false
    return rest.dropLast(1).all { isAsciiAlnum(it) || it == '_' }
}

/** Rótulo: alfanuméricos ASCII em maiúsculas, separadores viram `_` único, máximo 48, vazio = SECRET. */
private fun normalizeLabel(raw: String): String {
    val out = StringBuilder()
    var prevSep = true
    for (ch in raw) {
        if (isAsciiAlnum(ch)) {
            out.append(ch.uppercaseChar())
            prevSep = false
        } else if (!prevSep && out.isNotEmpty()) {
            out.append('_')
            prevSep = true
        }
        if (out.length >= 48) break
    }
    val trimmed = out.toString().trim('_')
    return if (trimmed.isEmpty()) "SECRET" else trimmed
}

/** Caractere de palavra do Rust (`\w`), igual a [Rx.WORD_BODY]. */
private fun isRustWordCp(cp: Int): Boolean {
    if (Character.isAlphabetic(cp) || cp == 0x200C || cp == 0x200D) return true
    return when (Character.getType(cp)) {
        Character.NON_SPACING_MARK.toInt(), Character.COMBINING_SPACING_MARK.toInt(),
        Character.ENCLOSING_MARK.toInt(), Character.DECIMAL_DIGIT_NUMBER.toInt(),
        Character.CONNECTOR_PUNCTUATION.toInt(),
        -> true
        else -> false
    }
}

private fun isAsciiIdent(c: Char): Boolean = isAsciiAlnum(c) || c == '_'

private fun isAsciiFlag(c: Char): Boolean = isAsciiAlnum(c) || c == '_' || c == '-'

private val DASHED_KEY: Pattern = Rx.compile("${Rx.B}(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}")

private val KEY_BLOCK: Pattern = Rx.compile(
    "-----BEGIN [A-Z ]*PRIVATE KEY-----[\\s\\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|\\z)",
)
private val KEY_END: Pattern = Rx.compile("^[ \\t]*[+-]?[ \\t]*-----END [A-Z ]*PRIVATE KEY-----")
private val KEY_LINE: Pattern = Rx.compile("^[ \\t]*[+-]?[ \\t]*[A-Za-z0-9+/=]+${Rx.SPS}\\z")

private const val B = Rx.B

/**
 * Formato de credencial, na ordem da tabela do Rust. [boundaryGroup]: o grupo 1 é um limite de palavra
 * que volta para o texto. [anyOf]: literais de que o padrão depende (ao menos um tem de aparecer no
 * texto); se nenhum aparece, o regex não pode casar e é pulado (pré-filtro exato, sem mudar resultado).
 */
private class FormatSpec(val pattern: Pattern, val kind: String, val anyOf: List<String>, val boundaryGroup: Boolean)

private fun spec(regex: String, kind: String, anyOf: List<String>, boundaryGroup: Boolean = false) = FormatSpec(Rx.compile(regex), kind, anyOf, boundaryGroup)

private val SECRET_PATTERN_SPECS: List<FormatSpec> = listOf(
    spec("$B(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{16,}", "STRIPE_KEY", listOf("_live_", "_test_")),
    spec("${B}gh[pousr]_[A-Za-z0-9]{20,}", "GITHUB_TOKEN", listOf("gh")),
    spec("${B}github_pat_[A-Za-z0-9_]{20,}", "GITHUB_TOKEN", listOf("github_pat_")),
    spec("${B}glpat-[A-Za-z0-9_-]{20,}", "GITLAB_TOKEN", listOf("glpat-")),
    spec("${B}npm_[A-Za-z0-9]{36}$B", "NPM_TOKEN", listOf("npm_")),
    spec("${B}AIza[0-9A-Za-z_-]{35}(?:\\z|([^A-Za-z0-9_-]))", "GOOGLE_API_KEY", listOf("AIza"), true),
    spec("$B(?:AKIA|ASIA)[0-9A-Z]{16}$B", "AWS_ACCESS_KEY", listOf("AKIA", "ASIA")),
    spec("$B(?:xox[abprs]|xapp)-[A-Za-z0-9-]{10,}", "SLACK_TOKEN", listOf("xox", "xapp")),
    spec("${B}eyJ[A-Za-z0-9_-]{10,}\\.[A-Za-z0-9_-]{10,}\\.[A-Za-z0-9_-]{10,}", "JWT_TOKEN", listOf("eyJ")),
    spec("${B}hf_[A-Za-z0-9]{30,}$B", "HF_TOKEN", listOf("hf_")),
    spec("${B}xai-[A-Za-z0-9]{32,}", "XAI_API_KEY", listOf("xai-")),
    spec("${B}gsk_[A-Za-z0-9]{32,}", "GROQ_API_KEY", listOf("gsk_")),
    spec("${B}SG\\.[A-Za-z0-9_-]{22}\\.[A-Za-z0-9_-]{43}", "SENDGRID_KEY", listOf("SG.")),
    spec("${B}whsec_[A-Za-z0-9+/=]{24,}", "WEBHOOK_SECRET", listOf("whsec_")),
    spec("${B}do[por]_v1_[a-f0-9]{64}$B", "DIGITALOCEAN_TOKEN", listOf("_v1_")),
    spec("$B[0-9]{8,10}:AA[A-Za-z0-9_-]{33}(?:\\z|([^A-Za-z0-9_-]))", "TELEGRAM_BOT_TOKEN", listOf(":AA"), true),
    spec("${B}hooks\\.slack\\.com/services/[A-Za-z0-9_/-]{20,}", "SLACK_WEBHOOK", listOf("hooks.slack.com/services/")),
)

private const val SECRET_WORD =
    "(?:(?:api|private|access|auth|encryption|signing)[_-]?key|token|secret|passw(?:or)?d|credential)"

private val SECRET_WORD_GATE: Pattern = Rx.compile(SECRET_WORD, true)

private val URL_PASSWORD: Pattern = Rx.compile(
    "$B([a-z][a-z0-9+.-]{1,20}://[^${Rx.SPACE_BODY}:@/]*:)([^${Rx.SPACE_BODY}@/]+)@",
    true,
)
private val BEARER: Pattern = Rx.compile("$B(Bearer[ \\t]+)([A-Za-z0-9._~+/=-]{16,})")
private val AUTH_HEADER: Pattern = Rx.compile(
    "$B(authorization[\"']?[ \\t]*[:=][ \\t]*[\"']?(?:[A-Za-z]+[ \\t]+)?)([^${Rx.SPACE_BODY}\"',;]{6,})",
    true,
)
private val ACCOUNT_KEY: Pattern = Rx.compile(
    "$B(AccountKey[ \\t]*=[ \\t]*)([^${Rx.SPACE_BODY}\"',;]{6,})",
    true,
)
private val USER_FLAG: Pattern = Rx.compile(
    "((?:^|${Rx.SP})(?:-u|--user|--proxy-user)[ =]+[\"']?[^${Rx.SPACE_BODY}:\"']+:)([^${Rx.SPACE_BODY}\"']+)",
)
private val FLAG_SUFFIX: Pattern = Rx.compile(
    "\\A([ \\t]+)(\"[^\"\\n]{6,}\"|'[^'\\n]{6,}'|[^${Rx.SPACE_BODY}\\-]${Rx.NSP}{5,})",
    true,
)
private val QUOTED_SUFFIX: Pattern = Rx.compile(
    "\\A([\"']?${Rx.SPS}[:=]${Rx.SPS})(?:\"([^\"\\n]{6,})\"|'([^\"\\n]{6,})')",
)
private val ASSIGNMENT_SUFFIX: Pattern = Rx.compile(
    "\\A([\"']?${Rx.SPS}[:=]${Rx.SPS}[\"']?)([^${Rx.SPACE_BODY}\"',;]{6,})",
)

private const val GIVEN =
    "(?:[\"']?\\]?${Rx.SPS}(?::${Rx.SPS}[A-Za-z_][A-Za-z0-9_.<>\\[\\]|? ]{0,40}?${Rx.SPS}=|:=|=>|[:=])" +
        "|[\"']${Rx.SPS},|[\"']?[\\])]{0,2}${Rx.SPS}(?:\\?\\?|\\|\\||${B}or$B))${Rx.SPS}"

private val LITERAL_SUFFIX: Pattern = Rx.compile(
    "\\A($GIVEN)(?:\"([^\"'`${Rx.SPACE_BODY}]{12,})\"|'([^\"'`${Rx.SPACE_BODY}]{12,})'|`([^\"'`${Rx.SPACE_BODY}]{12,})`)",
    true,
)
private val PLAIN_URL: Pattern = Rx.compile("^[a-z][a-z0-9+.-]*://[^@]*\\z", true)
private val TOKENS_NAME: Pattern = Rx.compile("tokens${Rx.SPS}\\z", true)
private val DIGITS_VALUE: Pattern = Rx.compile("^[0-9]+[\\]\\}\\)]*\\z")

private val CONFIG_ENDING: Pattern = Rx.compile(
    """\.(?:ya?ml|properties|ini|conf|cfg|cnf|toml|env|sh|bash|zsh|ksh|fish|ps1|bat|cmd)\z""",
    true,
)
private val SOURCE_ENDING: Pattern = Rx.compile(
    """\.(?:rs|[cm]?[jt]s|[jt]sx|py|go|java|kts?|c|h|cc|cpp|cxx|hpp|cs|swift|rb|php|scala|dart|lua|vue|svelte|astro|mm?|zig|exs?|clj|hs|ml)\z""",
    true,
)
private val CONFIG_NAME: Pattern = Rx.compile(
    """^(?:(?:[A-Za-z0-9_.-]+\.)?(?:dockerfile|containerfile)(?:\.[A-Za-z0-9_.-]+)?|\.[A-Za-z0-9_-]+rc|(?:npm|yarn|net|pypi|curl|wget)rc|\.?env(?:[._-](?:example|sample|template|dist|defaults?|local|dev|development|prod|production|stage|staging|test|ci|docker))*)\z""",
    true,
)

/** Contagens como `max_tokens: 200000` não são segredos. */
private fun isCount(name: String, value: String): Boolean = TOKENS_NAME.matcher(name).find() && DIGITS_VALUE.matcher(value).find()

private fun hasDashedPrefix(text: String): Boolean = text.contains("sk-") || text.contains("pk-") || text.contains("rk-")

/** `\b` do Rust antes de [idx], onde o identificador começa. */
private fun isWordBoundaryBefore(s: String, idx: Int): Boolean {
    if (idx == 0) return true
    val prev = s[idx - 1]
    return if (prev.code < 128) !isAsciiIdent(prev) else !isRustWordCp(s.codePointBefore(idx))
}

/** `-sk-…` precedido de nome (`my-sk-card`, `--rk-colors`) é identificador, não chave. */
private fun continuesName(text: String, offset: Int): Boolean {
    if (offset == 0) return false
    val prev = text.codePointBefore(offset)
    val beforePrev = offset - Character.charCount(prev)
    val earlier = if (beforePrev > 0) text.codePointBefore(beforePrev) else null
    if (prev == '-'.code && earlier != '\n'.code && earlier != ':'.code) return true
    return isRustAlphanumeric(prev) || prev == '_'.code
}

/** Nome de variável imediatamente antes de `=` ou `:` na mesma linha (ex.: `OPENAI_API_KEY=sk-…`). */
private fun precedingVarName(text: String, start: Int): String? {
    val lineStart = if (start == 0) 0 else text.lastIndexOf('\n', start - 1).let { if (it < 0) 0 else it + 1 }
    var prefix = text.substring(lineStart, start).rustTrimEnd()
    prefix = prefix.trimEnd('"', '\'', '`').rustTrimEnd()
    prefix = when {
        prefix.endsWith("=") -> prefix.dropLast(1)
        prefix.endsWith(":") -> prefix.dropLast(1)
        else -> return null
    }.rustTrimEnd()
    prefix = prefix.trimEnd('"', '\'').rustTrimEnd()
    val cut = prefix.indexOfLast { !(isAsciiAlnum(it) || it == '_' || it == '-') }
    val candidate = prefix.substring(cut + 1)
    val ok = candidate.length >= 3 &&
        candidate.any { it in 'a'..'z' || it in 'A'..'Z' } &&
        !DASHED_KEY.matcher(candidate).find() &&
        SECRET_PATTERN_SPECS.none { it.pattern.matcher(candidate).find() }
    return if (ok) candidate else null
}

/** Acumula entradas e contagem, e devolve o token substituto (preserva as quebras de linha). */
private class Tracker(private val typed: Boolean) {
    var count = 0
        private set
    val entries = mutableListOf<RedactionEntry>()
    private val kindSeq = HashMap<String, Int>()

    fun mask(matched: String, label: String, named: Boolean): String {
        count++
        val norm = normalizeLabel(label)
        val typedPlaceholder: String
        if (named) {
            val ph = "[REDACTED_$norm]"
            val idx = entries.indexOfFirst { it.label == norm && it.placeholder == ph }
            if (idx >= 0) {
                entries[idx] = entries[idx].copy(count = entries[idx].count + 1)
            } else {
                entries += RedactionEntry(norm, ph, 1)
            }
            typedPlaceholder = ph
        } else {
            val seq = (kindSeq[norm] ?: 0) + 1
            kindSeq[norm] = seq
            typedPlaceholder = "[REDACTED_${norm}_$seq]"
            entries += RedactionEntry(norm, typedPlaceholder, 1)
        }
        val token = if (typed) typedPlaceholder else REDACTED
        val newlines = matched.count { it == '\n' }
        return if (newlines == 0) token else token + "\n".repeat(newlines)
    }
}

/**
 * Varre as ocorrências de [SECRET_WORD] (início, fim, em UTF-16). Equivale a `find_iter` do Rust
 * e é a âncora de todos os caminhos contextuais.
 */
private fun secretWordHits(text: String): List<Pair<Int, Int>> {
    val m = SECRET_WORD_GATE.matcher(text)
    val out = ArrayList<Pair<Int, Int>>()
    while (m.find()) out += Pair(m.start(), m.end())
    return out
}

/**
 * Para cada ocorrência de palavra-segredo, procura o identificador que a contém e aplica [suffix]
 * logo após ele. Devolve o texto novo e se houve troca.
 */
private fun subSecretIdentHits(
    suffix: Pattern,
    hits: List<Pair<Int, Int>>,
    text: String,
    f: (name: String, m: Matcher) -> String?,
): Pair<String, Boolean> {
    val s = text
    val n = s.length
    var out: StringBuilder? = null
    var last = 0
    var scanPos = 0
    var lastTested: Pair<Int, Int>? = null
    for ((hitStart, hitEnd) in hits) {
        if (hitStart < scanPos) continue
        val minStart = maxOf(0, hitStart - MAX_SECRET_NAME_PAD)
        var identStart = hitStart
        while (identStart > minStart && isAsciiIdent(s[identStart - 1])) identStart--
        if (identStart > 0 && isAsciiIdent(s[identStart - 1])) continue
        val maxEnd = minOf(hitEnd + MAX_SECRET_NAME_PAD, n)
        var identEnd = hitEnd
        while (identEnd < maxEnd && isAsciiIdent(s[identEnd])) identEnd++
        if (identEnd < n && isAsciiIdent(s[identEnd])) continue
        if (identStart < scanPos || lastTested == Pair(identStart, identEnd)) continue
        if (!isWordBoundaryBefore(s, identStart)) continue
        lastTested = Pair(identStart, identEnd)
        val m = suffix.lookingAtFrom(s, identEnd) ?: continue
        val matchEnd = m.end()
        scanPos = matchEnd
        val rep = f(s.substring(identStart, identEnd), m) ?: continue
        val buf = out ?: StringBuilder(n).also { out = it }
        buf.append(s, last, identStart).append(rep)
        last = matchEnd
    }
    val buf = out ?: return Pair(text, false)
    return Pair(buf.append(s, last, n).toString(), true)
}

/** Igual a [subSecretIdentHits], mas para flags de CLI (`-flag` / `--flag`) com a palavra-segredo. */
private fun subSecretFlagHits(
    hits: List<Pair<Int, Int>>,
    text: String,
    f: (leadingWs: String, flag: String, value: String) -> String?,
): Pair<String, Boolean> {
    val s = text
    val n = s.length
    var out: StringBuilder? = null
    var last = 0
    var scanPos = 0
    var lastTested: Pair<Int, Int>? = null
    for ((hitStart, hitEnd) in hits) {
        if (hitStart < scanPos) continue
        val minStart = maxOf(0, hitStart - (MAX_SECRET_NAME_PAD + 2))
        var runStart = hitStart
        while (runStart > minStart && isAsciiFlag(s[runStart - 1])) runStart--
        if (runStart > 0 && isAsciiFlag(s[runStart - 1])) continue
        if (s[runStart] != '-') continue
        val leadingDashes = if (s.startsWith("--", runStart)) 2 else 1
        if (hitStart - (runStart + leadingDashes) > MAX_SECRET_NAME_PAD) continue
        val maxEnd = minOf(hitEnd + MAX_SECRET_NAME_PAD, n)
        var runEnd = hitEnd
        while (runEnd < maxEnd && isAsciiFlag(s[runEnd])) runEnd++
        if (runEnd < n && isAsciiFlag(s[runEnd])) continue
        val matchStart = if (runStart == 0) {
            0
        } else {
            val prev = s.codePointBefore(runStart)
            if (!isRustWhitespace(prev)) continue
            runStart - Character.charCount(prev)
        }
        if (matchStart < scanPos || lastTested == Pair(runStart, runEnd)) continue
        lastTested = Pair(runStart, runEnd)
        val m = FLAG_SUFFIX.lookingAtFrom(s, runEnd) ?: continue
        val value = m.group(2) ?: ""
        val matchEnd = m.end()
        scanPos = matchEnd
        val leadingWs = s.substring(matchStart, runStart)
        val flag = s.substring(runStart, m.end(1))
        val rep = f(leadingWs, flag, value) ?: continue
        val buf = out ?: StringBuilder(n).also { out = it }
        buf.append(s, last, matchStart).append(rep)
        last = matchEnd
    }
    val buf = out ?: return Pair(text, false)
    return Pair(buf.append(s, last, n).toString(), true)
}

/** Mascara o "rabo" de uma chave privada cujo cabeçalho foi cortado (linhas de contexto de diff). */
private fun maskKeyTails(text: String, tracker: Tracker): String {
    if (!text.contains("PRIVATE KEY-----")) return text
    val rawLines = text.split("\n")
    val hasEnd = rawLines.drop(1).any { KEY_END.matcher(it).find() }
    if (!hasEnd) return text
    val lines = rawLines.toMutableList()
    var i = 1
    while (i < lines.size) {
        if (KEY_END.matcher(lines[i]).find()) {
            var start = i
            while (start > 0 && KEY_LINE.matcher(lines[start - 1]).find()) start--
            lines[start] = tracker.mask("", "PRIVATE_KEY", false)
            for (k in start + 1..i) lines[k] = ""
        }
        i++
    }
    return lines.joinToString("\n")
}

private fun maskFormats(text: String, tracker: Tracker): String {
    var out = text
    if (out.contains("PRIVATE KEY-----")) {
        out = KEY_BLOCK.replaceEach(out) { m -> tracker.mask(m.group(), "PRIVATE_KEY", false) }
        out = maskKeyTails(out, tracker)
    }
    for (format in SECRET_PATTERN_SPECS) {
        if (format.anyOf.none { out.contains(it) }) continue
        if (!format.pattern.matcher(out).find()) continue
        val s = out
        out = format.pattern.replaceEach(s) { m ->
            val whole = m.group()
            val after = if (format.boundaryGroup) m.group(1) ?: "" else ""
            val secret = whole.substring(0, whole.length - after.length)
            val token = precedingVarName(s, m.start())?.let { tracker.mask(secret, it, true) }
                ?: tracker.mask(secret, format.kind, false)
            token + after
        }
    }
    return out
}

/** Regras contextuais: URL, Bearer, Authorization, AccountKey, `-u`, flags, quoted e atribuição. */
private fun maskContextual(text: String, tracker: Tracker): String {
    var out = text
    if (out.contains("://") && out.contains('@')) {
        out = URL_PASSWORD.replaceEach(out) { m ->
            val value = m.group(2)
            if (isExactMarker(value)) {
                null
            } else {
                m.group(1) + tracker.mask(value, "URL_PASSWORD", false) + "@"
            }
        }
    }
    if (out.contains("Bearer")) {
        out = BEARER.replaceEach(out) { m ->
            val value = m.group(2)
            if (isAlreadyRedacted(value)) null else m.group(1) + tracker.mask(value, "BEARER_TOKEN", false)
        }
    }
    out = AUTH_HEADER.replaceEach(out) { m ->
        val value = m.group(2)
        if (isAlreadyRedacted(value)) null else m.group(1) + tracker.mask(value, "AUTH_HEADER", false)
    }
    out = ACCOUNT_KEY.replaceEach(out) { m ->
        val value = m.group(2)
        if (isAlreadyRedacted(value)) null else m.group(1) + tracker.mask(value, "ACCOUNT_KEY", true)
    }
    if (out.contains("-u")) {
        out = USER_FLAG.replaceEach(out) { m ->
            val value = m.group(2)
            val numeric = value.isNotEmpty() && value.all { it in '0'..'9' }
            if (numeric || isAlreadyRedacted(value)) null else m.group(1) + tracker.mask(value, "USER_PASSWORD", false)
        }
    }

    var hits = secretWordHits(out)
    if (hits.isEmpty()) return out

    var (next, changed) = subSecretFlagHits(hits, out) { leadingWs, flag, value ->
        val bare = value.trim { it == '"' || it == '\'' }
        if (isCount(flag.rustTrimEnd(), bare) || isAlreadyRedacted(bare)) {
            null
        } else {
            val label = flag.rustTrim().trimStart('-')
            leadingWs + flag + tracker.mask(bare, label, true)
        }
    }
    out = next
    if (changed) hits = secretWordHits(out)

    val quotedResult = subSecretIdentHits(QUOTED_SUFFIX, hits, out) { name, c ->
        val dq = c.group(2)
        val value = dq ?: (c.group(3) ?: "")
        val quote = if (dq != null) '"' else '\''
        if (isCount(name, value) || isExactMarker(value)) {
            null
        } else {
            name + c.group(1) + quote + tracker.mask(value, name, true) + quote
        }
    }
    next = quotedResult.first
    changed = quotedResult.second
    out = next
    if (changed) hits = secretWordHits(out)

    out = subSecretIdentHits(ASSIGNMENT_SUFFIX, hits, out) { name, c ->
        val value = c.group(2) ?: ""
        // Valores que são chamadas de função (`readPassword()`) são código, não segredo.
        if (isCount(name, value) || isAlreadyRedacted(value) || value.contains('(')) {
            null
        } else {
            name + c.group(1) + tracker.mask(value, name, true)
        }
    }.first
    return out
}

/** Caminho de código: formato + palavras-segredo literais (sem contexto de URL/flag). */
private fun redactCodeText(text: String, tracker: Tracker): String {
    var out = text
    if (hasDashedPrefix(out)) {
        val s0 = out
        out = DASHED_KEY.replaceEach(s0) { m ->
            val tok = m.group()
            val hasDigit = tok.any { it in '0'..'9' }
            if (!hasDigit || continuesName(s0, m.start())) {
                null
            } else {
                precedingVarName(s0, m.start())?.let { tracker.mask(tok, it, true) }
                    ?: tracker.mask(tok, "API_KEY", false)
            }
        }
    }
    out = maskFormats(out, tracker)
    val hits = secretWordHits(out)
    if (hits.isEmpty()) return out
    return subSecretIdentHits(LITERAL_SUFFIX, hits, out) { name, c ->
        val value: String
        val quote: Char
        when {
            c.group(2) != null -> {
                value = c.group(2)
                quote = '"'
            }
            c.group(3) != null -> {
                value = c.group(3)
                quote = '\''
            }
            c.group(4) != null -> {
                value = c.group(4)
                quote = '`'
            }
            else -> return@subSecretIdentHits null
        }
        val plausible = value.any { isAsciiAlpha(it) } && value.any { it in '0'..'9' } && !PLAIN_URL.matcher(value).find()
        if (!plausible) {
            null
        } else {
            // `name` é só identificador ASCII (letras, dígitos, `_`): é o próprio rótulo.
            name + c.group(1) + quote + tracker.mask(value, name, true) + quote
        }
    }.first
}

private fun isAsciiAlpha(c: Char): Boolean = c in 'a'..'z' || c in 'A'..'Z'

/** Texto "com tipo" (prosa, logs, comandos, configs): formato, contexto e palavras-segredo. */
private fun redactSecretsText(text: String, tracker: Tracker): String {
    var out = text
    if (hasDashedPrefix(out)) {
        val s0 = out
        out = DASHED_KEY.replaceEach(s0) { m ->
            precedingVarName(s0, m.start())?.let { tracker.mask(m.group(), it, true) }
                ?: tracker.mask(m.group(), "API_KEY", false)
        }
    }
    out = maskFormats(out, tracker)
    return maskContextual(out, tracker)
}

/** Código-fonte e config: mesma máscara de código; config também recebe a parte contextual. */
private fun redactCodeAndConfigText(text: String, config: Boolean, tracker: Tracker): String {
    var out = redactCodeText(text, tracker)
    if (config) {
        if (hasDashedPrefix(out)) {
            val s0 = out
            out = DASHED_KEY.replaceEach(s0) { m ->
                precedingVarName(s0, m.start())?.let { tracker.mask(m.group(), it, true) }
                    ?: tracker.mask(m.group(), "API_KEY", false)
            }
        }
        out = maskContextual(out, tracker)
    }
    return out
}

private fun basename(path: String): String = path.substringAfterLast('/').substringAfterLast('\\')

/** Arquivo de configuração pelo nome (extensão ou nome conhecido como `.env`, `Dockerfile`, `.npmrc`). */
fun isConfigFile(path: String): Boolean {
    val name = basename(path)
    return CONFIG_ENDING.matcher(name).find() || CONFIG_NAME.matcher(name).find()
}

/** Redação com placeholders tipados `[REDACTED_*]` para qualquer texto. */
fun redactSecretsDetailed(text: String): RedactionReport {
    val tracker = Tracker(typed = true)
    val out = redactSecretsText(text, tracker)
    return RedactionReport(out, tracker.count, tracker.entries)
}

/** Código-fonte: máscara conservadora, para não destruir identificadores. Mantém `[redacted]`. */
fun redactCodeWithEntries(text: String): RedactionReport {
    val tracker = Tracker(typed = false)
    val out = redactCodeText(text, tracker)
    return RedactionReport(out, tracker.count, tracker.entries)
}

/** Arquivo pelo caminho: código, ou config (com a parte contextual) quando [isConfigFile]. */
fun redactFileWithEntries(path: String, text: String): RedactionReport {
    val tracker = Tracker(typed = false)
    val out = redactCodeAndConfigText(text, isConfigFile(path), tracker)
    return RedactionReport(out, tracker.count, tracker.entries)
}

/**
 * Anexo de texto com placeholders tipados. Só código-fonte reconhecido fica com a máscara
 * conservadora; o resto (`.txt`, `.log`, sem extensão...) também recebe as regras de configuração.
 */
fun redactAttachmentDetailed(name: String, text: String): RedactionReport {
    val tracker = Tracker(typed = true)
    val config = isConfigFile(name) || !SOURCE_ENDING.matcher(basename(name)).find()
    val out = redactCodeAndConfigText(text, config, tracker)
    return RedactionReport(out, tracker.count, tracker.entries)
}

/** Há algum segredo reconhecido no texto (sem devolver o texto mascarado). */
fun containsSecret(text: String): Boolean {
    val tracker = Tracker(typed = false)
    redactSecretsText(text, tracker)
    return tracker.count > 0
}

/** O texto já traz alguma marca de segredo mascarado (`[redacted]` ou `[REDACTED_*]`). */
fun containsRedactionMarker(text: String): Boolean = text.contains(REDACTED) || text.contains("[REDACTED_")
