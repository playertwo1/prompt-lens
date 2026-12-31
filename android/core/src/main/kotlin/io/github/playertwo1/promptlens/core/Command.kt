package io.github.playertwo1.promptlens.core

import java.util.regex.Pattern

/** Comando inicial do prompt (`/skill`, `$skill`, `@agente`) e o que vem depois. */
data class LeadCommand(
    val command: String,
    /** O que vem depois do comando (`""` se o prompt é só o comando). */
    val rest: String,
)

/** Estado da resolução de um comando inicial (C2.1). */
enum class CommandResolutionStatus {
    BUILTIN_SWARM,
    EXACT,
    UNIQUE_ALIAS,
    COLLISION,
    NAMESPACED,
    UNKNOWN,
}

/** Candidato conhecido para resolução determinística de comandos e diagnóstico de colisão. */
data class CommandCandidate(
    val trigger: String,
    val origin: String? = null,
    val kind: String? = null,
    val scope: String? = null,
)

/** Resultado estruturado da resolução de comando inicial (nunca desempata colisões em silêncio). */
sealed class LeadCommandResolution {
    data class Resolved(
        val lead: LeadCommand,
        val status: CommandResolutionStatus,
        val matched: CommandCandidate? = null,
    ) : LeadCommandResolution()

    data class Collision(
        val lead: LeadCommand,
        val candidates: List<CommandCandidate>,
    ) : LeadCommandResolution()

    data object Unknown : LeadCommandResolution()
}

// Padrões do Rust em forma portátil (ver Rx). `$` do Rust virou `\z`.
private val LEAD: Pattern = Rx.compile(
    "^([/$@][A-Za-z][A-Za-z0-9._:-]{0,63})(?:${Rx.SP}+([\\s\\S]*))?\\z",
)
private val BARE: Pattern = Rx.compile("^[/$][A-Za-z][A-Za-z0-9._:-]{0,63}\\z")
private val SKILL_NAME: Pattern = Rx.compile("^[a-z][a-z0-9-]*\\z")
private val TOOL_NAMESPACED: Pattern =
    Rx.compile("^(?:speckit|openspec|bmad|ecc|impeccable)[._:-][a-z][a-z0-9._:-]*\\z", true)
private val COLON_NAMESPACED: Pattern =
    Rx.compile("^[A-Za-z][A-Za-z0-9_-]*:[A-Za-z][A-Za-z0-9._:-]*\\z", true)
private val FILE_EXT: Pattern = Rx.compile(
    "\\.(?:ts|tsx|js|jsx|mjs|cjs|py|go|rs|java|kt|rb|php|cs|vue|svelte|css|scss|html|md|mdx|json|ya?ml|toml|sql|sh|ps1|txt|env|lock)\\z",
    true,
)
private val PREAMBLE: Pattern =
    Rx.compile("^(here(?:'s| is)[^\\n]*?(?:prompt|version)[^\\n]*:)${Rx.SPS}\\n", true)
private val FENCE: Pattern =
    Rx.compile("^```[${Rx.WORD_BODY}\\-]*\\n([\\s\\S]*?)\\n```\\z")
private val THINK: Pattern = Rx.compile("<think>[\\s\\S]*?</think>")

/** `normalizeCmd`: sem o prefixo, `- _ :` viram `.`, em minúsculas ASCII. */
private fun normalizeCmd(cmd: String): String {
    val body = if (cmd.isNotEmpty() && cmd[0] in "/$@") cmd.substring(1) else cmd
    return buildString {
        body.forEach { c ->
            append(
                when (c) {
                    '-', '_', ':' -> '.'
                    in 'A'..'Z' -> c + 32
                    else -> c
                },
            )
        }
    }
}

/** Valida referência `$skill` (distinta de variáveis de ambiente como `$HOME`). */
fun isValidSkillReference(command: String): Boolean {
    if (!command.startsWith("$") || command.length < 2) return false
    return SKILL_NAME.matcher(command.substring(1)).find()
}

private fun aliasCompatible(prefix: Char, name: String, trigger: String): Boolean {
    val tPrefix = trigger.firstOrNull() ?: '/'
    if (prefix == '@') {
        if (tPrefix != '@') return false
    } else if (tPrefix == '@') {
        return false
    }
    if (prefix == '$' && tPrefix != '$' && !SKILL_NAME.matcher(name).find()) return false
    return true
}

private val BUILTIN_SWARM_COMMANDS = setOf("/swarm", "/boost", "/teamwork")

private fun matchCandidates(
    lead: LeadCommand,
    matches: List<CommandCandidate>,
    status: CommandResolutionStatus,
): LeadCommandResolution? = when {
    matches.size == 1 -> LeadCommandResolution.Resolved(lead, status, matches[0])
    matches.size > 1 -> LeadCommandResolution.Collision(lead, matches)
    else -> null
}

private fun resolveNamespacedCommand(
    lead: LeadCommand,
    name: String,
    listRead: Boolean,
): LeadCommandResolution {
    if (listRead || !lead.command.startsWith("/")) return LeadCommandResolution.Unknown
    val namespaced = TOOL_NAMESPACED.matcher(name).find() || COLON_NAMESPACED.matcher(name).find()
    return if (namespaced && !FILE_EXT.matcher(name).find()) {
        LeadCommandResolution.Resolved(lead, CommandResolutionStatus.NAMESPACED)
    } else {
        LeadCommandResolution.Unknown
    }
}

private fun resolveKnownOrNamespaced(
    lead: LeadCommand,
    lower: String,
    candidates: List<CommandCandidate>,
    listRead: Boolean,
): LeadCommandResolution {
    val unique = candidates.distinctBy {
        listOf(it.trigger.lowercase(), it.origin, it.kind, it.scope)
    }
    val exact = matchCandidates(
        lead,
        unique.filter { it.trigger.lowercase() == lower },
        CommandResolutionStatus.EXACT,
    )
    if (exact != null) return exact

    val prefix = lead.command[0]
    val name = lead.command.substring(1)
    val normalized = normalizeCmd(lead.command)
    val alias = matchCandidates(
        lead,
        unique.filter { aliasCompatible(prefix, name, it.trigger) && normalizeCmd(it.trigger) == normalized },
        CommandResolutionStatus.UNIQUE_ALIAS,
    )
    return alias ?: resolveNamespacedCommand(lead, name, listRead)
}

/**
 * Resolve o comando inicial aplicando a ordem C2.1:
 * 1. Comandos embutidos (`/swarm`, `/boost`, `/teamwork`).
 * 2. Correspondência exata no conjunto conhecido.
 * 3. Alias único dentro do tipo/prefixo (normalizando `- _ :` ↔ `.`).
 * 4. Em colisão (mais de um candidato concorrente), retorna [LeadCommandResolution.Collision]
 *    sem desempate silencioso.
 * 5. Sem lista lida (`listRead == false`), `/` aceita namespaces conhecidos ou `ns:nome`
 *    que não pareçam arquivos.
 */
fun resolveLeadCommand(
    prompt: String,
    candidates: List<CommandCandidate>,
    listRead: Boolean,
): LeadCommandResolution {
    val m = LEAD.matcher(prompt.rustTrim())
    if (!m.matches()) return LeadCommandResolution.Unknown
    val command = m.group(1)
    val lead = LeadCommand(command, m.group(2) ?: "")
    val lower = command.lowercase()
    return if (lower in BUILTIN_SWARM_COMMANDS) {
        LeadCommandResolution.Resolved(lead, CommandResolutionStatus.BUILTIN_SWARM)
    } else {
        resolveKnownOrNamespaced(lead, lower, candidates, listRead)
    }
}

/** Conveniência de [resolveLeadCommand] quando há apenas a lista de gatilhos conhecidos. */
@JvmName("resolveLeadCommandTriggers")
fun resolveLeadCommand(
    prompt: String,
    knownTriggers: List<String>,
    listRead: Boolean,
): LeadCommandResolution = resolveLeadCommand(
    prompt = prompt,
    candidates = knownTriggers.map { CommandCandidate(trigger = it, origin = it) },
    listRead = listRead,
)

/**
 * `splitLeadCommand`. [listRead] = a lista de comandos do projeto foi lida de fato; nesse caso só
 * comandos conhecidos valem. Comandos embutidos `/swarm`, `/boost` e `/teamwork` são sempre
 * reconhecidos. Sem lista, `/` aceita nomes de ferramentas conhecidas ou `ns:nome`, desde que não
 * pareçam arquivos. Em colisão de aliases, retorna `null` (use [resolveLeadCommand] para diagnóstico).
 */
fun splitLeadCommand(prompt: String, knownTriggers: List<String>, listRead: Boolean): LeadCommand? = (resolveLeadCommand(prompt, knownTriggers, listRead) as? LeadCommandResolution.Resolved)?.lead

private fun scanQuotedArg(rest: String, start: Int, quote: Char): Int {
    var i = start + 1
    val n = rest.length
    var closed = false
    while (i < n && !closed) {
        val c = rest[i]
        if (c == '\\' && quote == '"' && i + 1 < n) {
            i += 2
        } else {
            closed = c == quote
            i++
        }
    }
    return i
}

/**
 * Extrai argumentos após o comando preservando aspas (`"..."` / `'...'`), ordem e valores literais.
 */
fun extractCommandArguments(rest: String): List<String> {
    val args = mutableListOf<String>()
    var i = 0
    val n = rest.length
    while (i < n) {
        while (i < n && isRustWhitespace(rest.codePointAt(i))) {
            i += Character.charCount(rest.codePointAt(i))
        }
        if (i < n) {
            val quote = rest[i]
            val start = i
            if (quote == '"' || quote == '\'') {
                i = scanQuotedArg(rest, start, quote)
            } else {
                while (i < n && !isRustWhitespace(rest.codePointAt(i))) {
                    i += Character.charCount(rest.codePointAt(i))
                }
            }
            args += rest.substring(start, i)
        }
    }
    return args
}

/**
 * Troca explicitamente o prefixo de enxame (`/swarm`, `/boost`, `/teamwork`) preservando
 * argumentos entre aspas e texto livre editável.
 */
fun switchSwarmCommandPrefix(prompt: String, targetCommand: String): String {
    val target = targetCommand.rustTrim()
    if (target.lowercase() !in BUILTIN_SWARM_COMMANDS) return prompt
    val trimmed = prompt.rustTrim()
    val m = LEAD.matcher(trimmed)
    if (!m.matches()) return prompt
    val current = m.group(1)
    if (current.lowercase() !in BUILTIN_SWARM_COMMANDS) return prompt
    val rest = m.group(2) ?: ""
    return if (rest.isEmpty()) target else "$target $rest"
}

/** O prompt é só o comando (nada para melhorar). */
fun isBareCommand(prompt: String, knownTriggers: List<String>): Boolean {
    val trimmed = prompt.rustTrim()
    return BARE.matcher(trimmed).find() ||
        splitLeadCommand(trimmed, knownTriggers, false)?.rest?.isEmpty() == true
}

/** Remove [command] do início de [text] (ignorando espaços iniciais), quando seguido de fim ou espaço. */
internal fun stripLeadCommand(command: String, text: String): String? {
    val trimmed = text.rustTrimStart()
    if (trimmed.length < command.length) return null
    val head = trimmed.substring(0, command.length)
    if (!head.equals(command, ignoreCase = true) || !head.all { it.code < 0x80 }) return null
    val tail = trimmed.substring(command.length)
    return if (tail.isEmpty() || isRustWhitespace(tail.codePointAt(0))) tail else null
}

internal fun hasLeadCommand(command: String, text: String): Boolean = stripLeadCommand(command, text) != null

/** `restoreLeadCommand`: devolve o comando na frente, sem duplicar se o modelo o repetiu. */
internal fun restoreLeadCommand(command: String, enhanced: String): String {
    val text = enhanced.rustTrim()
    val stripped = stripLeadCommand(command, text)?.rustTrim() ?: text
    return if (stripped.isEmpty()) command else "$command $stripped"
}

/** Remove `<think>…</think>` e aparas. */
fun stripThink(text: String): String = THINK.matcher(text).replaceAll("").rustTrim()

private fun unwrapTags(text: String): String {
    for (tag in listOf("request", "prompt", "final_prompt")) {
        val open = "<$tag>"
        val close = "</$tag>"
        if (text.startsWith(open) && text.substring(open.length).endsWith(close)) {
            val rest = text.substring(open.length)
            return rest.substring(0, rest.length - close.length).rustTrim()
        }
    }
    return text
}

/** `cleanOutput`: tira o "Here's the prompt:", a cerca de código externa e as tags externas. */
fun cleanOutput(text: String): String {
    var t = PREAMBLE.matcher(text.rustTrim()).replaceFirst("")
    FENCE.matcher(t).let { if (it.find()) t = it.group(1) }
    return unwrapTags(t.rustTrim()).rustTrim()
}

/**
 * Limpa um sufixo de continuação: remove `<think>`, preâmbulo, cercas externas e tags externas,
 * preservando espaços/quebras iniciais na fronteira de junção.
 */
fun cleanContinuationSuffix(raw: String): String {
    val hadLeadingThink = raw.rustTrimStart().startsWith("<think>")
    var t = THINK.matcher(raw).replaceAll("")
    if (hadLeadingThink) {
        if (t.startsWith("\r\n")) {
            t = t.substring(2)
        } else if (t.startsWith("\n")) {
            t = t.substring(1)
        }
    }
    val trimmedStart = t.rustTrimStart()
    if (PREAMBLE.matcher(trimmedStart).find()) {
        t = PREAMBLE.matcher(trimmedStart).replaceFirst("")
    }
    FENCE.matcher(t.rustTrim()).let { if (it.find()) t = it.group(1) }
    val trimmed = t.rustTrim()
    val unwrapped = unwrapTags(trimmed)
    if (unwrapped.length != trimmed.length) t = unwrapped
    return t.rustTrimEnd()
}

private fun isOverlapBoundaryStart(prefix: String, pos: Int): Boolean {
    if (pos == 0) return true
    val before = prefix.codePointBefore(pos)
    val at = prefix.codePointAt(pos)
    return isRustWhitespace(before) || isRustWhitespace(at)
}

private fun isValidOverlap(overlap: String, suffixRest: String): Boolean {
    val trimmed = overlap.rustTrim()
    if (trimmed.isEmpty()) return false
    if (trimmed.codePoints().anyMatch(::isRustWhitespace)) return true
    val charLen = trimmed.charCount()
    val restStartsBoundary = suffixRest.isEmpty() ||
        suffixRest.codePointAt(0).let {
            isRustWhitespace(it) || isAsciiPunctuation(it)
        }
    return (charLen >= 3 && restStartsBoundary) || charLen >= 5
}

/** Maior sobreposição (em UTF-16) entre a cauda de [prefix] e o início de [suffix]. */
private fun findOverlapLen(prefix: String, suffix: String): Int {
    if (prefix.isEmpty() || suffix.isEmpty()) return 0
    var pos = maxOf(0, prefix.length - suffix.length)
    while (pos < prefix.length &&
        Character.isLowSurrogate(prefix[pos]) &&
        pos > 0 &&
        Character.isHighSurrogate(prefix[pos - 1])
    ) {
        pos++
    }
    while (pos < prefix.length) {
        if (isOverlapBoundaryStart(prefix, pos)) {
            val candidate = prefix.substring(pos)
            if (suffix.startsWith(candidate) && isValidOverlap(candidate, suffix.substring(candidate.length))) {
                return candidate.length
            }
        }
        pos += Character.charCount(prefix.codePointAt(pos))
    }
    return 0
}

/** Costura [suffix] sobre [prefix], removendo a sobreposição duplicada na fronteira. */
fun stitchContinuation(prefix: String, suffix: String): String {
    if (prefix.isEmpty()) return suffix
    if (suffix.isEmpty()) return prefix
    val overlap = findOverlapLen(prefix, suffix)
    if (overlap > 0) return prefix + suffix.substring(overlap)
    val trimmedPrefix = prefix.rustTrimEnd()
    val trimmedSuffix = suffix.rustTrimStart()
    if (trimmedPrefix.length < prefix.length || trimmedSuffix.length < suffix.length) {
        val second = findOverlapLen(trimmedPrefix, trimmedSuffix)
        if (second > 0) return trimmedPrefix + trimmedSuffix.substring(second)
    }
    return prefix + suffix
}
