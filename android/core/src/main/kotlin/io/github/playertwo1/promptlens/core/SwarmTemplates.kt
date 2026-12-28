package io.github.playertwo1.promptlens.core

import java.util.Locale

/** Agrupamento oficial dos modelos de prompt de enxame e padrões multiagente. */
enum class SwarmTemplateGroup {
    Swarm,
    MultiAgent,
}

/** Os 7 tipos oficiais de prompts multiagente do Antigravity (sem Debate). */
enum class SwarmTemplateId(val wireName: String) {
    SwarmParallelImpl("swarm_parallel_impl"),
    SwarmCrossModel("swarm_cross_model"),
    SwarmInvestigation("swarm_investigation"),
    SwarmTestRepair("swarm_test_repair"),
    Boost("boost"),
    Teamwork("teamwork"),
    Subagents("subagents"),
    ;

    companion object {
        fun fromWireName(wireName: String): SwarmTemplateId? = entries.firstOrNull { it.wireName == wireName }
    }
}

/** Destino oficial para o qual o prompt multiagente é gerado. */
enum class SwarmTarget(val wireName: String) {
    Antigravity("antigravity"),
    CodexSubagents("codex_subagents"),
    ClaudeSubagents("claude_subagents"),
    ClaudeAgentTeams("claude_agent_teams"),
    ;

    companion object {
        fun fromWireName(wireName: String): SwarmTarget? = entries.firstOrNull { it.wireName == wireName }
    }
}

/** Caminhos de execução suportados pelo padrão `/teamwork`. */
enum class TeamworkPath {
    DistributedCoding,
    IterativeCoding,
    DocumentReview,
    MathProof,
}

/** Estratégia de isolamento de workspace para workers que editam arquivos em paralelo. */
enum class WorkspaceIsolation {
    Shared,
    PerWorkerCopy,
}

/** Especificação estática de um modelo de prompt multiagente. */
data class SwarmPromptSpec(
    val id: SwarmTemplateId,
    val group: SwarmTemplateGroup,
    val command: String,
    val supportsWorkspaceIsolation: Boolean,
    val supportsVerifierModel: Boolean,
    val supportsTeamworkPath: Boolean,
    val supportsSubagentTarget: Boolean,
    val readOnly: Boolean,
    val structureSections: List<String>,
)

/** Contrato de uma fatia de trabalho. Só [owns] é obrigatório. */
data class WorkerSlice(
    val name: String = "",
    val owns: String = "",
    val avoid: String = "",
    val dependsOn: String = "",
    val doneWhen: String = "",
    val returns: String = "",
)

/** Modo de renderização do Criador de Prompts de Enxame. */
enum class SwarmRenderMode {
    /** Texto pronto para copiar ou abrir no editor (placeholders estáticos). */
    PlainCopy,

    /** Template reutilizável para Quick Prompts com placeholders interativos. */
    QuickTemplate,
}

/** Rascunho editável usado para renderizar um prompt reutilizável pronto para uso. */
data class SwarmPromptDraft(
    val template: SwarmTemplateId = SwarmTemplateId.SwarmParallelImpl,
    val target: SwarmTarget = SwarmTarget.Antigravity,
    val goal: String = "",
    val slices: List<WorkerSlice> = emptyList(),
    val constraints: List<String> = emptyList(),
    val verification: String = "",
    val workspaceIsolation: WorkspaceIsolation = WorkspaceIsolation.Shared,
    val verifierModel: String = "",
    val teamworkPath: TeamworkPath = TeamworkPath.DistributedCoding,
    val teamworkDone: String = "",
    val teamworkKeep: String = "",
    val teamworkCheck: String = "",
    val subagentTarget: String = "research",
    val contextNotes: List<Pair<String, String>> = emptyList(),
    val leanMode: Boolean = false,
) {
    /** Cópia segura para persistência local, sem notas de contexto nem anexos privados. */
    fun withoutContextNotes(): SwarmPromptDraft = copy(contextNotes = emptyList())

    /** Verdadeiro quando o rascunho não difere do estado padrão vazio (ignorando [contextNotes]). */
    fun isEffectivelyEmpty(): Boolean = withoutContextNotes() == SwarmPromptDraft()
}

private val ALL_SPECS: List<SwarmPromptSpec> = listOf(
    SwarmPromptSpec(
        id = SwarmTemplateId.SwarmParallelImpl,
        group = SwarmTemplateGroup.Swarm,
        command = "/swarm",
        supportsWorkspaceIsolation = true,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Named workers",
            "Workspace",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.SwarmCrossModel,
        group = SwarmTemplateGroup.Swarm,
        command = "/swarm",
        supportsWorkspaceIsolation = true,
        supportsVerifierModel = true,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Modules",
            "Cross-model verifier",
            "Workspace",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.SwarmInvestigation,
        group = SwarmTemplateGroup.Swarm,
        command = "/swarm",
        supportsWorkspaceIsolation = false,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = true,
        structureSections = listOf(
            "Goal",
            "Hypotheses",
            "Shared board",
            "Constraints",
            "Output",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.SwarmTestRepair,
        group = SwarmTemplateGroup.Swarm,
        command = "/swarm",
        supportsWorkspaceIsolation = true,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Failing packages",
            "Workspace",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.Boost,
        group = SwarmTemplateGroup.MultiAgent,
        command = "/boost",
        supportsWorkspaceIsolation = false,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Focus areas",
            "Iterative pipeline",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.Teamwork,
        group = SwarmTemplateGroup.MultiAgent,
        command = "/teamwork",
        supportsWorkspaceIsolation = false,
        supportsVerifierModel = false,
        supportsTeamworkPath = true,
        supportsSubagentTarget = false,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Teamwork path",
            "Roles and gates",
            "Scope (what, not how)",
            "Milestones",
            "Constraints",
            "Verification",
        ),
    ),
    SwarmPromptSpec(
        id = SwarmTemplateId.Subagents,
        group = SwarmTemplateGroup.MultiAgent,
        command = "@subagent",
        supportsWorkspaceIsolation = false,
        supportsVerifierModel = false,
        supportsTeamworkPath = false,
        supportsSubagentTarget = true,
        readOnly = false,
        structureSections = listOf(
            "Goal",
            "Scope",
            "Constraints",
            "Return format",
            "Verification",
        ),
    ),
)

private val SPEC_BY_ID: Map<SwarmTemplateId, SwarmPromptSpec> =
    ALL_SPECS.associateBy { it.id }

/** Retorna a lista ordenada dos 7 modelos oficiais de prompt multiagente. */
fun allSwarmTemplateSpecs(): List<SwarmPromptSpec> = ALL_SPECS

/** Retorna a especificação estática do modelo [id]. */
fun swarmTemplateSpec(id: SwarmTemplateId): SwarmPromptSpec = SPEC_BY_ID.getValue(id)

/**
 * Sanitiza o identificador do subagente: remove `@` duplicados, converte espaços em `-` e descarta
 * caracteres inválidos (paridade exata com `crates/promptlens-core/src/swarm/templates.rs`).
 */
fun sanitizeSubagentTarget(raw: String): String {
    val stripped = raw.trim().trimStart('@')
    val out = StringBuilder(stripped.length)
    var pendingDash = false
    for (ch in stripped) {
        if (ch.isWhitespace()) {
            if (out.isNotEmpty()) {
                pendingDash = true
            }
        } else if (
            ch in 'a'..'z' ||
            ch in 'A'..'Z' ||
            ch in '0'..'9' ||
            ch == '-' ||
            ch == '_' ||
            ch == '.'
        ) {
            if (pendingDash && out.isNotEmpty() && out[out.length - 1] != '-' && ch != '-') {
                out.append('-')
            }
            pendingDash = false
            out.append(ch)
        }
    }
    val cleaned = out.toString().trim('-')
    return cleaned.ifEmpty { "research" }
}

internal fun isSwarmPt(lang: String): Boolean {
    val lower = lang.trim().lowercase(Locale.ROOT)
    return lower.isEmpty() || lower.startsWith("pt")
}

internal fun nonEmptyLines(items: List<String>): List<String> = items.map { it.trim() }.filter { it.isNotEmpty() }

private const val NAME_MAX = 32

/** Reduz um texto a `[a-z0-9-]`, sem acento, com no máximo [NAME_MAX] caracteres. */
private fun slug(raw: String): String {
    val out = StringBuilder()
    for (c in raw.lowercase(Locale.ROOT)) {
        // Acentos decompostos somem sem virar separador.
        if (c in '\u0300'..'\u036f') continue
        val ch = when (c) {
            'á', 'à', 'â', 'ã', 'ä', 'å' -> 'a'
            'é', 'è', 'ê', 'ë' -> 'e'
            'í', 'ì', 'î', 'ï' -> 'i'
            'ó', 'ò', 'ô', 'õ', 'ö' -> 'o'
            'ú', 'ù', 'û', 'ü' -> 'u'
            'ç' -> 'c'
            'ñ' -> 'n'
            'ý', 'ÿ' -> 'y'
            else -> c
        }
        if (ch in 'a'..'z' || ch in '0'..'9') {
            out.append(ch)
        } else if (out.isNotEmpty() && out.last() != '-') {
            out.append('-')
        }
    }
    return out.toString().take(NAME_MAX).trimEnd('-')
}

/** `notes.md` -> `notes`; `.env` e `v1.2` ficam como estão. */
private fun fileStem(segment: String): String? {
    val dot = segment.lastIndexOf('.')
    if (dot <= 0) return null
    val ext = segment.substring(dot + 1)
    val isExt = ext.length in 1..8 &&
        ext.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' } &&
        ext.any { it in 'a'..'z' || it in 'A'..'Z' }
    return if (isExt) segment.substring(0, dot) else null
}

private fun nameFromOwns(owns: String): String {
    // Mesmos separadores do `split_whitespace` do Rust.
    val words = mutableListOf<String>()
    var rest = owns.rustTrim()
    while (rest.isNotEmpty()) {
        val word = rest.takeWhile { it.toString().rustTrim().isNotEmpty() }
        words += word
        rest = rest.drop(word.length).rustTrim()
    }
    val only = words.singleOrNull()
    if (only != null && (only.contains('/') || only.contains('\\') || fileStem(only) != null)) {
        // Ignora curingas finais como `src/auth/**`.
        val last = only.split('/', '\\')
            .lastOrNull { part -> !part.all { it == '*' || it == '.' } }
            .orEmpty()
        return slug(fileStem(last) ?: last)
    }
    return slug(words.take(3).joinToString(" "))
}

/** `verifier` e `verifier-N` são reservados aos verificadores. */
private fun isReservedName(name: String): Boolean {
    if (name == "verifier") return true
    if (!name.startsWith("verifier-")) return false
    val number = name.removePrefix("verifier-")
    return number.isNotEmpty() && number.all { it in '0'..'9' }
}

/** Um nome único por fatia, na ordem recebida. */
internal fun workerNames(slices: List<WorkerSlice>, prefix: String): List<String> {
    val names = mutableListOf<String>()
    slices.forEachIndexed { i, slice ->
        var base = slug(slice.name).ifEmpty { nameFromOwns(slice.owns) }
        if (base.isEmpty() || isReservedName(base)) base = "$prefix-${i + 1}"
        var name = base
        var n = 2
        while (name in names) {
            val suffix = "-$n"
            name = base.take(NAME_MAX - suffix.length).trimEnd('-') + suffix
            n++
        }
        names += name
    }
    return names
}

/** Linha do dono mais um subitem por campo preenchido. */
internal fun workerLines(
    slices: List<WorkerSlice>,
    names: List<String>,
    id: SwarmTemplateId,
    pt: Boolean,
): List<String> = slices.zip(names) { slice, name ->
    val owns = slice.owns
    val line = StringBuilder(
        when (id) {
            SwarmTemplateId.SwarmCrossModel ->
                if (pt) "- `@$name`: responsável por $owns." else "- `@$name`: owns $owns."
            SwarmTemplateId.SwarmTestRepair ->
                if (pt) "- `@$name`: corrige falhas em $owns." else "- `@$name`: repairs failures in $owns."
            else -> if (pt) {
                "- `@$name`: dono exclusivo de $owns (implementação + testes locais)."
            } else {
                "- `@$name`: exclusive owner of $owns (implementation + local tests)."
            }
        },
    )
    listOf(
        Triple(slice.avoid, "Não tocar", "Do not touch"),
        Triple(slice.dependsOn, "Depende de", "Depends on"),
        Triple(slice.doneWhen, "Pronto quando", "Done when"),
        Triple(slice.returns, "Entrega", "Returns"),
    ).forEach { (value, labelPt, labelEn) ->
        if (value.isNotEmpty()) {
            line.append("\n  - ").append(if (pt) labelPt else labelEn).append(": ").append(value)
        }
    }
    line.toString()
}

/** Frase para o coordenador, omitida quando todo contrato já veio completo. */
internal fun briefGapNote(slices: List<WorkerSlice>, pt: Boolean): String? {
    val complete = slices.isNotEmpty() &&
        slices.all { it.avoid.isNotEmpty() && it.doneWhen.isNotEmpty() && it.returns.isNotEmpty() }
    return when {
        complete -> null
        pt -> "No brief de cada worker, complete o que faltar (o que possui, o que não toca, pronto quando e o que devolver) e dê um só dono a cada interface compartilhada."
        else -> "In each worker's brief, fill in whatever is missing (what it owns, what it must not touch, done when, and what to return) and give every shared interface a single owner."
    }
}

/** `ceil(N/4)` verificadores, cada um com seus workers, equilibrados e em ordem. */
internal fun verifierGroups(names: List<String>): List<Pair<String, String>> {
    val count = maxOf((names.size + 3) / 4, 1)
    var rest = names
    return List(count) { i ->
        val left = count - i
        val size = (rest.size + left - 1) / left
        val group = rest.take(size)
        rest = rest.drop(size)
        val handle = if (count == 1) "@verifier" else "@verifier-${i + 1}"
        handle to group.joinToString(", ") { "`@$it`" }
    }
}

internal fun verifierLines(names: List<String>, duty: String, pt: Boolean): List<String> {
    val groups = verifierGroups(names)
    if (groups.size == 1) return listOf("- `${groups[0].first}`: $duty")
    val checks = if (pt) "confere" else "checks"
    return groups.map { (handle, workers) -> "- `$handle` ($checks $workers): $duty" }
}

internal fun pushSection(out: StringBuilder, heading: String, body: String) {
    val trimmed = body.trim()
    if (trimmed.isEmpty()) return
    if (out.isNotEmpty()) {
        out.append("\n\n")
    }
    out.append("## ").append(heading).append('\n').append(trimmed)
}

internal fun formatBullets(items: List<String>): String = items.joinToString("\n") { "- $it" }

internal fun externalTargetCoordination(target: SwarmTarget, pt: Boolean): String = when (target) {
    SwarmTarget.CodexSubagents -> if (pt) {
        "Destino: OpenAI Codex CLI (subagentes via `spawn_agent` e `wait`). Se a ferramenta de subagentes não estiver disponível neste ambiente, avise e não simule. Divida em fatias independentes sem sobreposição de arquivos, aguarde todos os subagentes concluírem com `wait` antes de consolidar e peça em cada resumo: o que foi lido/alterado, evidências, verificação e o que faltou."
    } else {
        "Target: OpenAI Codex CLI (subagents via `spawn_agent` and `wait`). If subagent tools are unavailable in this environment, report it and do not simulate them. Split into independent slices with no file overlap, wait for all subagents with `wait` before consolidating, and require each summary to report: what was read/changed, evidence, verification, and what was left out."
    }
    SwarmTarget.ClaudeSubagents -> if (pt) {
        "Destino: Claude Code (subagentes via ferramenta `Agent`). Se a ferramenta `Agent` não estiver disponível neste ambiente, avise e não simule. Delegue fatias independentes em contexto isolado sem sobreposição de arquivos, aguarde o retorno de todos antes de consolidar e peça em cada resumo: o que foi lido/alterado, evidências, verificação e o que faltou."
    } else {
        "Target: Claude Code (subagents via the `Agent` tool). If the `Agent` tool is unavailable in this environment, report it and do not simulate it. Delegate independent slices in isolated context with no file overlap, wait for all subagents to return before consolidating, and require each summary to report: what was read/changed, evidence, verification, and what was left out."
    }
    SwarmTarget.ClaudeAgentTeams -> if (pt) {
        "Destino: Claude Code — Agent Teams [Experimental]. Se Agent Teams não estiver habilitado neste ambiente, avise e não simule. Atribua donos exclusivos por arquivo sem sobreposição, coordene os colegas aguardando todos concluírem antes de consolidar e peça em cada resumo: o que foi lido/alterado, evidências, verificação e o que faltou."
    } else {
        "Target: Claude Code — Agent Teams [Experimental]. If Agent Teams is not enabled in this environment, report it and do not simulate it. Assign exclusive file owners with no overlap, coordinate teammates waiting for all to finish before consolidating, and require each summary to report: what was read/changed, evidence, verification, and what was left out."
    }
    SwarmTarget.Antigravity -> ""
}

internal fun externalSliceLines(slices: List<WorkerSlice>, pt: Boolean): List<String> = slices.mapIndexed { i, slice ->
    val label = slice.name.ifEmpty { "${i + 1}" }
    val line = StringBuilder("- **$label**: ${slice.owns}")
    listOf(
        Triple(slice.avoid, "Não tocar", "Do not touch"),
        Triple(slice.dependsOn, "Depende de", "Depends on"),
        Triple(slice.doneWhen, "Pronto quando", "Done when"),
        Triple(slice.returns, "Entrega", "Returns"),
    ).forEach { (value, labelPt, labelEn) ->
        if (value.isNotEmpty()) {
            line.append("\n  - ").append(if (pt) labelPt else labelEn).append(": ").append(value)
        }
    }
    line.toString()
}

internal fun subagentReturnBody(subagentTarget: String, pt: Boolean): String = when (sanitizeSubagentTarget(subagentTarget).lowercase(Locale.ROOT)) {
    "research" -> if (pt) {
        "Execute esta pesquisa em contexto isolado (somente leitura) e retorne: o que foi lido (arquivos/fontes), evidências com caminhos e linhas, conclusões objetivas e o que faltou investigar."
    } else {
        "Run this research in isolated read-only context and return: what was read (files/sources), evidence with paths and lines, concise conclusions, and what could not be checked."
    }
    "browser" -> if (pt) {
        "Execute esta tarefa de navegador em contexto isolado e retorne: URLs/telas visitadas, passos executados, estado observado (e capturas, se houver), problemas encontrados e o que faltou verificar."
    } else {
        "Run this browser task in isolated context and return: URLs/screens visited, steps taken, observed state (and screenshots if any), issues found, and what could not be verified."
    }
    "review" -> if (pt) {
        "Faça esta revisão em contexto isolado (somente leitura) e retorne: achados agrupados por severidade com arquivo:linha e prova, o que foi lido e o que ficou fora da revisão."
    } else {
        "Run this review in isolated read-only context and return: findings grouped by severity with file:line and evidence, what was read, and what was left out of the review."
    }
    "test" -> if (pt) {
        "Execute os testes em contexto isolado e retorne: comandos rodados, contagem de passou/falhou/não executado, causa raiz das falhas e o que não pôde ser executado."
    } else {
        "Run the tests in isolated context and return: commands run, passed/failed/not-run counts, root cause of failures, and what could not be run."
    }
    else -> if (pt) {
        "Execute esta tarefa autocontida em segundo plano com contexto isolado e retorne um relatório objetivo com evidências (caminhos, trechos relevantes, conclusões e próximos passos) ao agente principal."
    } else {
        "Execute this self-contained task in the background with isolated context and return a concise report with evidence (paths, relevant excerpts, conclusions, and next steps) to the main agent."
    }
}

internal fun crossModelVerifierLead(slicesEmpty: Boolean, handles: String, model: String, pt: Boolean): String = when {
    slicesEmpty && model.isEmpty() && pt -> "Use um verificador para cada 2 a 4 workers, em um modelo diferente dos workers,"
    slicesEmpty && model.isEmpty() -> "Use one verifier for every 2 to 4 workers, on a different model than the workers,"
    slicesEmpty && pt -> "Use um verificador para cada 2 a 4 workers, no modelo `$model`,"
    slicesEmpty -> "Use one verifier for every 2 to 4 workers, on model `$model`,"
    model.isEmpty() && pt -> "Use $handles em um modelo diferente dos workers"
    model.isEmpty() -> "Run $handles on a different model than the workers"
    pt -> "Use $handles no modelo `$model`"
    else -> "Run $handles on model `$model`"
}

internal fun teamworkSlicesHeading(path: TeamworkPath, pt: Boolean): String = when {
    path == TeamworkPath.IterativeCoding && pt -> "Passos iterativos"
    path == TeamworkPath.IterativeCoding -> "Iterative steps"
    pt -> "Marcos"
    else -> "Milestones"
}

internal fun teamworkRolesBody(path: TeamworkPath, pt: Boolean): String = when (path) {
    TeamworkPath.IterativeCoding -> if (pt) {
        "Sem decomposição em múltiplos marcos: avance em ciclos curtos e iterativos mantendo o escopo enxuto, com revisão adversarial antes de encerrar."
    } else {
        "No upfront multi-milestone decomposition: work in short iterative cycles within a tight scope, with adversarial review before finishing."
    }
    TeamworkPath.DocumentReview -> if (pt) {
        "Sentinel, Explorers e revisores analisam o documento/especificação; Critic, Challenger, Auditor e Success Auditor validam rigor, lacunas e consistência antes da aprovação."
    } else {
        "Sentinel, Explorers, and reviewers analyze the document/spec; Critic, Challenger, Auditor, and Success Auditor validate rigor, gaps, and consistency before approval."
    }
    TeamworkPath.MathProof -> if (pt) {
        "Sentinel e provadores desenvolvem os lemas e passos da demonstração; Critic, Challenger, Auditor e Success Auditor verificam cada passo de forma adversarial."
    } else {
        "Sentinel and provers develop the lemmas and proof steps; Critic, Challenger, Auditor, and Success Auditor verify each step adversarially."
    }
    TeamworkPath.DistributedCoding -> if (pt) {
        "Sentinel, Project Orchestrator, Explorers e Workers executam os marcos; Critic, Challenger, Auditor e Success Auditor revisam de forma adversarial antes de cada avanço."
    } else {
        "Sentinel, Project Orchestrator, Explorers, and Workers execute milestones; Critic, Challenger, Auditor, and Success Auditor run adversarial gates before each advance."
    }
}

/**
 * Renderiza um prompt reutilizável pronto para colar/usar. Nunca executa tarefas nem agentes.
 * Saída mantida idêntica byte-a-byte à implementação canônica em Rust.
 */
fun renderSwarmPrompt(
    draft: SwarmPromptDraft,
    lang: String = "pt-BR",
    mode: SwarmRenderMode = SwarmRenderMode.PlainCopy,
): String = renderSwarmPromptInternal(draft, lang, mode)
