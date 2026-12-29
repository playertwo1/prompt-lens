package io.github.playertwo1.promptlens.core

const val SLOT_COUNT = 8
const val MAX_QUICK_PROMPTS = 500
const val MAX_QUICK_FOLDERS = 100
const val MAX_QUICK_TITLE_CHARS = 80
const val MAX_QUICK_NAME_CHARS = 60
const val MAX_QUICK_TEXT_CHARS = 20_000
const val MAX_QUICK_TRIGGER_CHARS = 32
const val MAX_INLINE_TRIGGER_MATCHES = 6
const val MAX_PROJECT_PATH_CHARS = 400
const val MAX_QUICK_REVISIONS = 20

/** Onde o item vale: em todo lugar ou só num projeto (caminho canônico). */
sealed interface QuickScope {
    data object Global : QuickScope

    data class Project(val path: String) : QuickScope

    /** O item vale no projeto [projectKey]? Itens globais valem em qualquer lugar. */
    fun appliesTo(projectKey: String?): Boolean = when (this) {
        is Global -> true
        is Project -> projectKey == path
    }

    val isGlobal: Boolean get() = this is Global

    companion object {
        fun project(key: String): QuickScope = Project(key.takeChars(MAX_PROJECT_PATH_CHARS))
    }
}

/** Como entregar o texto expandido. */
enum class DeliveryMode {
    /** Coloca no composer, para revisão. */
    INSERT,

    /** Entrega direto, sem passar pelo composer. */
    SEND,
}

data class QuickFolder(
    val id: String,
    val name: String,
    val icon: String = "",
    val color: String = "",
    val scope: QuickScope = QuickScope.Global,
    val collapsed: Boolean = false,
    val updatedAt: Long = 0,
)

data class QuickPromptRevision(
    val savedAt: Long = 0,
    val title: String = "",
    val text: String = "",
)

data class QuickPrompt(
    val id: String,
    val title: String,
    val text: String,
    val folderId: String? = null,
    val icon: String = "",
    val color: String = "",
    val scope: QuickScope = QuickScope.Global,
    /** Slot fixo `1..8` (`Ctrl+1..8` no desktop), ou null. */
    val pinSlot: Int? = null,
    /** Gatilho digitado no composer para expansão inline (ex.: `:review`), ou null. */
    val trigger: String? = null,
    /** Alto impacto: exige dois toques (o 1º arma, o 2º dispara). */
    val confirm2Clicks: Boolean = false,
    val deliveryMode: DeliveryMode = DeliveryMode.INSERT,
    val updatedAt: Long = 0,
    /** Histórico limitado de revisões anteriores (mais antiga primeiro, mais nova no fim). */
    val revisions: List<QuickPromptRevision> = emptyList(),
)

/** Pastas + snippets, como ficam salvos. */
data class QuickLibrary(
    val folders: List<QuickFolder> = emptyList(),
    val prompts: List<QuickPrompt> = emptyList(),
)

private fun clip(text: String, max: Int): String = text.rustTrim().takeChars(max)

private fun resolveSnippetTitle(title: String, text: String): String {
    val clipped = clip(title, MAX_QUICK_TITLE_CHARS)
    if (clipped.isNotEmpty()) return clipped
    val firstLine = if (text.isEmpty()) "" else text.substringBefore('\n').removeSuffix("\r")
    return clip(firstLine, 40)
}

private fun sanitizeRevisions(revisions: List<QuickPromptRevision>): List<QuickPromptRevision> {
    val cleaned = revisions.mapNotNull { rev ->
        val text = rev.text.takeChars(MAX_QUICK_TEXT_CHARS)
        if (text.rustTrim().isEmpty()) return@mapNotNull null
        QuickPromptRevision(
            savedAt = rev.savedAt,
            title = resolveSnippetTitle(rev.title, text),
            text = text,
        )
    }.sortedBy { it.savedAt }
    return if (cleaned.size > MAX_QUICK_REVISIONS) {
        cleaned.takeLast(MAX_QUICK_REVISIONS)
    } else {
        cleaned
    }
}

/**
 * Atualiza um [QuickPrompt] existente preservando seu histórico de revisões e registrando a versão
 * anterior quando [title] ou [text] mudarem. Alterações sem mudança de título nem texto não criam revisão.
 */
fun updateQuickPrompt(
    existing: QuickPrompt,
    title: String,
    text: String,
    now: Long,
): QuickPrompt {
    val prevTitle = resolveSnippetTitle(existing.title, existing.text)
    val nextTitle = resolveSnippetTitle(title, text)
    val nextRevisions = if (
        (prevTitle != nextTitle || existing.text != text) &&
        existing.text.rustTrim().isNotEmpty()
    ) {
        existing.revisions + QuickPromptRevision(
            savedAt = existing.updatedAt,
            title = existing.title,
            text = existing.text,
        )
    } else {
        existing.revisions
    }
    return existing.copy(
        title = title,
        text = text,
        updatedAt = now,
        revisions = sanitizeRevisions(nextRevisions),
    )
}

/**
 * Restaura uma revisão anterior de forma não destrutiva: anexa o estado atual ao histórico antes
 * de aplicar o título e o texto da revisão selecionada.
 */
fun restoreQuickRevision(
    existing: QuickPrompt,
    revisionIndex: Int,
    now: Long,
): QuickPrompt? {
    val target = existing.revisions.getOrNull(revisionIndex) ?: return null
    val nextRevisions = if (existing.text.rustTrim().isNotEmpty()) {
        existing.revisions + QuickPromptRevision(
            savedAt = existing.updatedAt,
            title = existing.title,
            text = existing.text,
        )
    } else {
        existing.revisions
    }
    return existing.copy(
        title = target.title,
        text = target.text,
        updatedAt = now,
        revisions = sanitizeRevisions(nextRevisions),
    )
}

private fun cleanScope(scope: QuickScope): QuickScope = when (scope) {
    is QuickScope.Project -> if (scope.path.rustTrim().isNotEmpty()) {
        QuickScope.project(scope.path.rustTrim())
    } else {
        QuickScope.Global
    }
    is QuickScope.Global -> scope
}

/**
 * Normaliza um gatilho: remove espaços das pontas, recusa espaço interno e corta em
 * [MAX_QUICK_TRIGGER_CHARS]. Null se ficar vazio ou inválido.
 */
fun sanitizeTrigger(raw: String): String? {
    val trimmed = raw.rustTrim()
    if (trimmed.isEmpty() || trimmed.codePoints().anyMatch(::isRustWhitespace)) return null
    return trimmed.takeChars(MAX_QUICK_TRIGGER_CHARS).takeIf { it.isNotEmpty() }
}

/**
 * Limpa a biblioteca antes de gravar: limites de tamanho, ids únicos, pasta existente, slots
 * válidos e no máximo um snippet por slot ou gatilho dentro de cada escopo (o primeiro fica).
 */
fun sanitizeLibrary(lib: QuickLibrary): QuickLibrary {
    val seenFolders = HashSet<String>()
    val folders = mutableListOf<QuickFolder>()
    for (f0 in lib.folders) {
        val id = f0.id.rustTrim()
        val name = clip(f0.name, MAX_QUICK_NAME_CHARS)
        if (id.isEmpty() || name.isEmpty() || !seenFolders.add(id)) continue
        folders += f0.copy(
            id = id,
            name = name,
            icon = clip(f0.icon, 8),
            color = clip(f0.color, 16),
            scope = cleanScope(f0.scope),
        )
        if (folders.size >= MAX_QUICK_FOLDERS) break
    }
    val folderIds = folders.map { it.id }.toHashSet()

    val seenPrompts = HashSet<String>()
    val takenSlots = HashSet<Pair<QuickScope, Int>>()
    val takenTriggers = HashSet<Pair<QuickScope, String>>()
    val prompts = mutableListOf<QuickPrompt>()
    for (p0 in lib.prompts) {
        val id = p0.id.rustTrim()
        val text = p0.text.takeChars(MAX_QUICK_TEXT_CHARS)
        if (id.isEmpty() || text.rustTrim().isEmpty() || !seenPrompts.add(id)) continue
        val title = resolveSnippetTitle(p0.title, text)
        val scope = cleanScope(p0.scope)
        var pin = p0.pinSlot?.takeIf { it in 1..SLOT_COUNT }
        if (pin != null && !takenSlots.add(Pair(scope, pin))) pin = null
        var trigger = p0.trigger?.let { sanitizeTrigger(it) }
        if (trigger != null && !takenTriggers.add(Pair(scope, trigger.lowercase()))) trigger = null
        prompts += p0.copy(
            id = id,
            title = title,
            text = text,
            folderId = p0.folderId?.takeIf { it in folderIds },
            icon = clip(p0.icon, 8),
            color = clip(p0.color, 16),
            scope = scope,
            pinSlot = pin,
            trigger = trigger,
            revisions = sanitizeRevisions(p0.revisions),
        )
        if (prompts.size >= MAX_QUICK_PROMPTS) break
    }
    return QuickLibrary(folders, prompts)
}

/**
 * Resolve os 8 slots de forma posicional: o slot `n` só depende de quem tem `pinSlot == n`.
 * Dentro do slot, o snippet do projeto vence o global; empate no mesmo escopo: o mais novo e,
 * persistindo o empate, o de menor id (mesma escolha do `max_by` do Rust).
 */
fun resolveSlots(prompts: List<QuickPrompt>, projectKey: String?): List<QuickPrompt?> = (1..SLOT_COUNT).map { n ->
    fun best(projectScoped: Boolean): QuickPrompt? {
        var best: QuickPrompt? = null
        for (p in prompts) {
            if (p.pinSlot != n || !p.scope.appliesTo(projectKey)) continue
            if (!p.scope.isGlobal != projectScoped) continue
            best = if (best == null || compareForSlot(best, p) > 0) best ?: p else p
        }
        return best
    }
    best(true) ?: best(false)
}

/** Ordem do `max_by` de [resolveSlots]: mais novo primeiro; empate, menor id. */
private fun compareForSlot(a: QuickPrompt, b: QuickPrompt): Int {
    val byUpdate = a.updatedAt.compareTo(b.updatedAt)
    return if (byUpdate != 0) byUpdate else b.id.compareTo(a.id)
}

/**
 * Fixa [id] no slot [slot] (ou desafixa com null). Quem já ocupava o slot **no mesmo escopo** é
 * desafixado; nenhum outro slot muda. False se o id não existe ou o slot é inválido.
 */
fun assignSlot(prompts: MutableList<QuickPrompt>, id: String, slot: Int?, now: Long): Boolean {
    if (slot != null && slot !in 1..SLOT_COUNT) return false
    val scope = prompts.firstOrNull { it.id == id }?.scope ?: return false
    for (i in prompts.indices) {
        var p = prompts[i]
        if (slot != null && p.id != id && p.scope == scope && p.pinSlot == slot) {
            p = p.copy(pinSlot = null, updatedAt = now)
        }
        if (p.id == id && p.pinSlot != slot) {
            p = p.copy(pinSlot = slot, updatedAt = now)
        }
        prompts[i] = p
    }
    return true
}

/** Texto pronto para entregar, com o modo. */
data class QuickRun(val text: String, val mode: DeliveryMode)

/** Expande as variáveis vivas e devolve o que entregar. Sem I/O. */
fun runQuick(prompt: QuickPrompt, vars: Variables): QuickRun = QuickRun(expand(prompt.text, vars), prompt.deliveryMode)

/**
 * Token final do rascunho, quando começa no início ou logo após espaço em branco. A faixa é em
 * bytes UTF-8 (como o restante do núcleo). Null se vazio ou se termina em espaço.
 */
data class TriggerToken(val token: String, val startByte: Int, val endByte: Int)

fun extractTrailingTriggerToken(draft: String): TriggerToken? {
    if (draft.isEmpty()) return null
    if (isRustWhitespace(draft.codePointBefore(draft.length))) return null
    var start = 0
    var i = draft.length
    while (i > 0) {
        val cp = draft.codePointBefore(i)
        if (isRustWhitespace(cp)) {
            start = i
            break
        }
        i -= Character.charCount(cp)
    }
    val token = draft.substring(start)
    if (token.isEmpty()) return null
    return TriggerToken(token, utf8Len(draft, 0, start), utf8Len(draft))
}

/** Correspondência individual de gatilho inline. */
data class InlineTriggerMatch(val prompt: QuickPrompt, val trigger: String, val exact: Boolean)

/** Resultado da busca de gatilhos para o token final. [range] em bytes UTF-8. */
data class InlineTriggerLookup(
    val token: String,
    val startByte: Int,
    val endByte: Int,
    val matches: List<InlineTriggerMatch>,
)

/**
 * Busca local de gatilhos a partir do token final de [draft]. Só prompts aplicáveis ao projeto com
 * gatilho. Gatilho de projeto vence o global com o mesmo texto (sem diferenciar caixa). Token que
 * começa com símbolo casa desde o 1º caractere; token alfanumérico exige 2 caracteres (ou exato).
 */
fun matchInlineTriggers(prompts: List<QuickPrompt>, projectKey: String?, draft: String): InlineTriggerLookup? {
    val found = extractTrailingTriggerToken(draft) ?: return null
    val token = found.token
    val tokenLower = token.lowercase()
    val tokenChars = token.charCount()
    val startsWithSymbol = !isRustAlphanumeric(token.codePointAt(0))

    val byTrigger = LinkedHashMap<String, InlineTriggerMatch>()
    for (prompt in prompts) {
        if (!prompt.scope.appliesTo(projectKey)) continue
        val trigger = prompt.trigger ?: continue
        val triggerLower = trigger.lowercase()
        if (!triggerLower.startsWith(tokenLower)) continue
        val exact = triggerLower == tokenLower
        if (!startsWithSymbol && tokenChars < 2 && !exact) continue
        val candidate = InlineTriggerMatch(prompt, trigger, exact)
        val existing = byTrigger[triggerLower]
        if (existing == null) {
            byTrigger[triggerLower] = candidate
        } else if (isBetterTrigger(candidate, existing)) {
            byTrigger[triggerLower] = candidate
        }
    }
    if (byTrigger.isEmpty()) return null

    val matches = byTrigger.values.sortedWith { a, b ->
        var c = b.exact.compareTo(a.exact)
        if (c == 0) c = (!b.prompt.scope.isGlobal).compareTo(!a.prompt.scope.isGlobal)
        if (c == 0) c = utf8Len(a.trigger).compareTo(utf8Len(b.trigger))
        if (c == 0) c = a.trigger.lowercase().compareTo(b.trigger.lowercase())
        if (c == 0) c = b.prompt.updatedAt.compareTo(a.prompt.updatedAt)
        if (c == 0) c = a.prompt.id.compareTo(b.prompt.id)
        c
    }.take(MAX_INLINE_TRIGGER_MATCHES)

    return InlineTriggerLookup(token, found.startByte, found.endByte, matches)
}

/** Ordem de desempate de [matchInlineTriggers]: projeto, depois mais novo, depois menor id. */
private fun isBetterTrigger(candidate: InlineTriggerMatch, existing: InlineTriggerMatch): Boolean {
    val cp = !candidate.prompt.scope.isGlobal
    val ep = !existing.prompt.scope.isGlobal
    if (cp != ep) return cp
    if (candidate.prompt.updatedAt != existing.prompt.updatedAt) {
        return candidate.prompt.updatedAt > existing.prompt.updatedAt
    }
    return candidate.prompt.id < existing.prompt.id
}

/**
 * Substitui só a faixa em bytes [startByte, endByte) de [draft] por [replacement], respeitando
 * `{{cursor}}`. Devolve o texto final e o offset do cursor em bytes (ou null).
 */
fun replaceTriggerToken(draft: String, startByte: Int, endByte: Int, replacement: String): Pair<String, Int?> {
    val (cleanReplacement, relCursor) = extractCursor(replacement)
    val total = utf8Len(draft)
    val startB = startByte.coerceIn(0, total)
    val endB = endByte.coerceIn(startB, total)
    val start = byteToIndexFloor(draft, startB)
    val end = maxOf(start, byteToIndexCeil(draft, endB))
    val startAtBytes = utf8Len(draft, 0, start)
    val out = draft.substring(0, start) + cleanReplacement + draft.substring(end)
    val cursor = relCursor?.let { startAtBytes + it } ?: (startAtBytes + utf8Len(cleanReplacement))
    return Pair(out, cursor)
}

/** Modo anexar: acrescenta [snippet] ao rascunho, com uma linha em branco entre os dois. */
fun appendToDraft(draft: String, snippet: String): String {
    if (draft.rustTrim().isEmpty()) return snippet
    if (snippet.isEmpty()) return draft
    return draft.rustTrimEnd() + "\n\n" + snippet
}

/** Id determinístico da pasta do pacote inicial. */
const val STARTER_FOLDER_ID = "starter-pack"

/** Idiomas do pacote inicial. */
enum class StarterLanguage { PT_BR, EN }

private class StarterItem(val id: String, val title: String, val text: String, val slot: Int)

private val STARTER_PT_BR = listOf(
    StarterItem(
        "starter-fix-bug",
        "Corrigir Bug",
        "Analise o problema na branch {{branch}} em {{workspace}} e proponha uma correção mínima com testes para:\n\n{{clipboard}}",
        1,
    ),
    StarterItem(
        "starter-review-diff",
        "Revisar Diff",
        "Revise as alterações na branch {{branch}} em {{workspace}} buscando bugs, casos de borda e regressões:\n\n{{clipboard}}",
        2,
    ),
    StarterItem(
        "starter-explain-code",
        "Explicar Código",
        "Explique o fluxo de controle, responsabilidades e efeitos colaterais deste código em {{workspace}}:\n\n{{clipboard}}",
        3,
    ),
    StarterItem(
        "starter-refactor",
        "Refatorar",
        "Refatore o trecho abaixo em {{workspace}} para melhorar clareza e manutenção mantendo o comportamento:\n\n{{clipboard}}",
        4,
    ),
)

private val STARTER_EN = listOf(
    StarterItem(
        "starter-fix-bug",
        "Fix Bug",
        "Analyze the issue on branch {{branch}} in {{workspace}} and propose a minimal fix with tests for:\n\n{{clipboard}}",
        1,
    ),
    StarterItem(
        "starter-review-diff",
        "Review Diff",
        "Review the changes on branch {{branch}} in {{workspace}} for bugs, edge cases, and regressions:\n\n{{clipboard}}",
        2,
    ),
    StarterItem(
        "starter-explain-code",
        "Explain Code",
        "Explain the control flow, responsibilities, and side effects of this code from {{workspace}}:\n\n{{clipboard}}",
        3,
    ),
    StarterItem(
        "starter-refactor",
        "Refactor",
        "Refactor the snippet below from {{workspace}} for clarity and maintainability while preserving behavior:\n\n{{clipboard}}",
        4,
    ),
)

/** Pacote inicial local (sem rede), com ids determinísticos, slots 1 a 4 e atalhos de contexto. */
fun starterPack(lang: StarterLanguage, now: Long): QuickLibrary {
    val (folderName, items) = when (lang) {
        StarterLanguage.PT_BR -> Pair("Pacote Inicial", STARTER_PT_BR)
        StarterLanguage.EN -> Pair("Starter Pack", STARTER_EN)
    }
    val folder = QuickFolder(STARTER_FOLDER_ID, folderName, updatedAt = now)
    val starterPrompts = items.map { item ->
        QuickPrompt(
            id = item.id,
            title = item.title,
            text = item.text,
            folderId = STARTER_FOLDER_ID,
            pinSlot = item.slot,
            updatedAt = now,
        )
    }
    val folders = listOf(folder, contextQualityFolder(lang, now))
    val prompts = starterPrompts + contextQualityPrompts(lang, now)
    return sanitizeLibrary(QuickLibrary(folders, prompts))
}

/** Restaura o pacote inicial que falta, sem duplicar ids nem sobrescrever o que o usuário tem. */
fun mergeStarterPack(existing: QuickLibrary, lang: StarterLanguage, now: Long): QuickLibrary = mergeImportedLibrary(existing, starterPack(lang, now)).first

/** Junta [imported] em [existing] pulando ids repetidos e preservando slots já ocupados. Devolve (biblioteca, adicionados). */
fun mergeImportedLibrary(existing: QuickLibrary, imported: QuickLibrary): Pair<QuickLibrary, Int> {
    val folders = existing.folders.toMutableList()
    val folderIds = folders.map { it.id }.toHashSet()
    for (folder in imported.folders) {
        if (folder.id !in folderIds) folders += folder
    }

    val promptIds = existing.prompts.map { it.id }.toHashSet()
    val takenSlots = existing.prompts
        .mapNotNull { p -> p.pinSlot?.let { Pair(p.scope, it) } }
        .toHashSet()

    val prompts = existing.prompts.toMutableList()
    var added = 0
    for (p0 in imported.prompts) {
        if (p0.id in promptIds) continue
        var p = p0
        val slot = p.pinSlot
        if (slot != null && Pair(p.scope, slot) in takenSlots) p = p.copy(pinSlot = null)
        prompts += p
        added++
    }
    return Pair(sanitizeLibrary(QuickLibrary(folders, prompts)), added)
}
