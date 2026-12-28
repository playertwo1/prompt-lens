package io.github.playertwo1.promptlens.core

import java.util.Locale

/** Parâmetro variável preenchido a cada execução de uma rotina (S23.1). */
data class RoutineParameter(
    val name: String,
    val description: String = "",
    val defaultValue: String? = null,
    val required: Boolean = true,
)

/** Etapa editável de uma rotina com responsável, entradas, saídas e verificações (S23.1). */
data class RoutineStep(
    val id: String,
    val name: String,
    val owner: String,
    val inputs: List<String> = emptyList(),
    val outputs: List<String> = emptyList(),
    val checks: List<String> = emptyList(),
    val instructions: String = "",
)

/** Prévia editável de rotina separando regras fixas de parâmetros por execução (S23). */
data class RoutineDraft(
    val id: String,
    val title: String,
    val fixedRules: List<String> = emptyList(),
    val parameters: List<RoutineParameter> = emptyList(),
    val steps: List<RoutineStep> = emptyList(),
    val initialInputs: Set<String> = emptySet(),
)

/** Tipo de inconsistência detectada na validação de dependências da rotina (S23.2). */
enum class RoutineIssueKind {
    EMPTY_STEPS,
    DUPLICATE_STEP_ID,
    MISSING_PRODUCER,
    OUT_OF_ORDER_INPUT,
    CYCLE,
}

/** Ocorrência de erro ou dependência quebrada na prévia da rotina. */
data class RoutineDependencyIssue(
    val kind: RoutineIssueKind,
    val stepId: String? = null,
    val field: String? = null,
    val cyclePath: List<String> = emptyList(),
    val message: String,
)

/** Resultado da validação de ordem, produtores e ciclos de uma rotina (S23.2 / CPS23). */
data class RoutineValidationResult(
    val valid: Boolean,
    val issues: List<RoutineDependencyIssue>,
    val missingProducerFields: List<String>,
    val outOfOrderInputs: List<Pair<String, String>>,
    val cycles: List<List<String>>,
)

/** Destino de renderização das instruções da rotina, sempre somente texto (S23.3). */
enum class RoutineDestination {
    INDIVIDUAL,
    SWARM,
}

/** Instruções geradas a partir de uma rotina sem disparar agentes (S23.3). */
data class RoutineInstructionOutput(
    val destination: RoutineDestination,
    val text: String,
    val agentsDispatched: Boolean = false,
    val validation: RoutineValidationResult,
)

/** Sessão de edição de rotina que garante que cancelar não grava alterações (S23.3). */
data class RoutineEditSession(
    val saved: RoutineDraft? = null,
    val working: RoutineDraft,
    val cancelled: Boolean = false,
) {
    /** Reordena etapas na prévia de trabalho preservando campos e responsáveis. */
    fun reorder(orderedStepIds: List<String>): RoutineEditSession = copy(working = reorderRoutineSteps(working, orderedStepIds), cancelled = false)

    /** Move uma etapa para [toIndex] preservando campos e responsáveis. */
    fun moveStep(stepId: String, toIndex: Int): RoutineEditSession = copy(working = moveRoutineStep(working, stepId, toIndex), cancelled = false)

    /** Cancela a edição descartando alterações não salvas e preservando [saved]. */
    fun cancel(): RoutineEditSession = copy(
        working = saved ?: working,
        cancelled = true,
    )

    /** Salva somente se a rotina estiver válida; caso contrário preserva [saved]. */
    fun save(): Pair<RoutineEditSession, RoutineValidationResult> {
        val validation = validateRoutine(working)
        val next = if (validation.valid) copy(saved = working, cancelled = false) else this
        return next to validation
    }
}

private val STEP_SPLIT_REGEX = Regex("\\s*(?:→|->|=>|\\n|;)\\s*")

private fun slugifyRoutineToken(text: String): String {
    val cleaned = text.trim()
        .lowercase(Locale.ROOT)
        .replace(Regex("[^a-z0-9\\u00C0-\\u024F]+"), "-")
        .trim('-')
    return cleaned.ifEmpty { "etapa" }
}

/**
 * Converte uma descrição em linguagem natural (ex.: "pesquisar → planejar → revisar")
 * em uma prévia editável de rotina com etapas, responsáveis, entradas, saídas e verificações,
 * sem executar nenhuma ação (S23.1 / CPS23).
 */
fun extractRoutineDraft(
    id: String,
    title: String,
    processDescription: String,
    fixedRules: List<String> = emptyList(),
    parameters: List<RoutineParameter> = emptyList(),
    initialInputs: Set<String> = setOf("objetivo"),
): RoutineDraft {
    val rawParts = processDescription.split(STEP_SPLIT_REGEX)
        .map { it.trim() }
        .filter { it.isNotEmpty() }

    val steps = rawParts.mapIndexed { index, raw ->
        val colonIdx = raw.indexOf(':')
        val (owner, name) = if (colonIdx > 0) {
            raw.substring(0, colonIdx).trim() to raw.substring(colonIdx + 1).trim()
        } else {
            "responsavel-${index + 1}" to raw
        }
        val slug = slugifyRoutineToken(name)
        val inputField = if (index == 0) {
            initialInputs.firstOrNull() ?: "objetivo"
        } else {
            "saida_${slugifyRoutineToken(rawParts[index - 1].substringAfter(':'))}"
        }
        val outputField = "saida_$slug"
        RoutineStep(
            id = slug,
            name = name,
            owner = owner,
            inputs = listOf(inputField),
            outputs = listOf(outputField),
            checks = listOf("Confirmar entrega de $outputField"),
        )
    }

    return RoutineDraft(
        id = id,
        title = title,
        fixedRules = fixedRules,
        parameters = parameters,
        steps = steps,
        initialInputs = initialInputs,
    )
}

/**
 * Reordena as etapas de [draft] conforme [orderedStepIds], preservando integralmente
 * todos os campos, responsáveis, entradas, saídas e verificações.
 */
fun reorderRoutineSteps(draft: RoutineDraft, orderedStepIds: List<String>): RoutineDraft {
    val byId = draft.steps.associateBy { it.id }
    val reordered = mutableListOf<RoutineStep>()
    val seen = linkedSetOf<String>()
    for (stepId in orderedStepIds) {
        val step = byId[stepId]
        if (step != null && seen.add(stepId)) {
            reordered += step
        }
    }
    for (step in draft.steps) {
        if (seen.add(step.id)) {
            reordered += step
        }
    }
    return draft.copy(steps = reordered)
}

/**
 * Move a etapa [stepId] para a posição [toIndex] preservando todos os seus campos e responsáveis.
 */
fun moveRoutineStep(draft: RoutineDraft, stepId: String, toIndex: Int): RoutineDraft {
    val currentIndex = draft.steps.indexOfFirst { it.id == stepId }
    if (currentIndex < 0) return draft
    val mutable = draft.steps.toMutableList()
    val item = mutable.removeAt(currentIndex)
    val clamped = toIndex.coerceIn(0, mutable.size)
    mutable.add(clamped, item)
    return draft.copy(steps = mutable)
}

private fun detectRoutineCycles(steps: List<RoutineStep>): List<List<String>> {
    val producersByField = linkedMapOf<String, MutableList<String>>()
    for (step in steps) {
        for (output in step.outputs) {
            producersByField.getOrPut(output) { mutableListOf() }.add(step.id)
        }
    }
    val adjacency = linkedMapOf<String, List<String>>()
    for (step in steps) {
        val deps = linkedSetOf<String>()
        for (input in step.inputs) {
            producersByField[input].orEmpty().forEach { deps += it }
        }
        adjacency[step.id] = deps.toList()
    }

    val state = mutableMapOf<String, Int>() // 0 = unvisited, 1 = visiting, 2 = visited
    val stack = mutableListOf<String>()
    val foundCycles = mutableListOf<List<String>>()

    fun dfs(node: String) {
        state[node] = 1
        stack.add(node)
        for (dep in adjacency[node].orEmpty()) {
            when (state[dep] ?: 0) {
                0 -> dfs(dep)
                1 -> {
                    val start = stack.indexOf(dep)
                    if (start >= 0) {
                        foundCycles += stack.subList(start, stack.size) + dep
                    }
                }
            }
        }
        stack.removeAt(stack.lastIndex)
        state[node] = 2
    }

    for (step in steps) {
        if ((state[step.id] ?: 0) == 0) {
            dfs(step.id)
        }
    }
    return foundCycles.distinct()
}

/**
 * Valida [draft] quanto a etapas vazias, IDs duplicados, campos sem produtor,
 * entradas consumidas antes da etapa produtora e ciclos de dependência (S23.2 / CPS23).
 */
fun validateRoutine(draft: RoutineDraft): RoutineValidationResult {
    val issues = mutableListOf<RoutineDependencyIssue>()
    val missingProducers = linkedSetOf<String>()
    val outOfOrder = mutableListOf<Pair<String, String>>()

    if (draft.steps.isEmpty()) {
        issues += RoutineDependencyIssue(
            kind = RoutineIssueKind.EMPTY_STEPS,
            message = "A rotina não possui etapas definidas.",
        )
    }

    val seenIds = linkedSetOf<String>()
    for (step in draft.steps) {
        if (!seenIds.add(step.id)) {
            issues += RoutineDependencyIssue(
                kind = RoutineIssueKind.DUPLICATE_STEP_ID,
                stepId = step.id,
                message = "Etapa duplicada: ${step.id}",
            )
        }
    }

    val allProduced = draft.steps.flatMap { it.outputs }.toSet()
    val available = linkedSetOf<String>().apply {
        addAll(draft.initialInputs)
        addAll(draft.parameters.map { it.name })
    }

    for (step in draft.steps) {
        for (input in step.inputs) {
            when {
                input in available -> Unit
                input in allProduced -> {
                    outOfOrder += step.id to input
                    issues += RoutineDependencyIssue(
                        kind = RoutineIssueKind.OUT_OF_ORDER_INPUT,
                        stepId = step.id,
                        field = input,
                        message = "Etapa '${step.name}' depende de '$input', que ainda não foi produzido nesta ordem.",
                    )
                }
                else -> {
                    missingProducers += input
                    issues += RoutineDependencyIssue(
                        kind = RoutineIssueKind.MISSING_PRODUCER,
                        stepId = step.id,
                        field = input,
                        message = "Campo '$input' exigido por '${step.name}' não tem produtor nem parâmetro.",
                    )
                }
            }
        }
        available.addAll(step.outputs)
    }

    val cycles = detectRoutineCycles(draft.steps)
    for (cycle in cycles) {
        issues += RoutineDependencyIssue(
            kind = RoutineIssueKind.CYCLE,
            cyclePath = cycle,
            message = "Ciclo detectado entre etapas: ${cycle.joinToString(" -> ")}",
        )
    }

    return RoutineValidationResult(
        valid = issues.isEmpty(),
        issues = issues,
        missingProducerFields = missingProducers.toList(),
        outOfOrderInputs = outOfOrder,
        cycles = cycles,
    )
}

/**
 * Gera instruções textuais para execução individual ou em enxame a partir de [draft],
 * separando regras fixas de parâmetros por execução e sem nunca disparar agentes (S23.3).
 */
fun renderRoutineInstructions(
    draft: RoutineDraft,
    destination: RoutineDestination,
    runParameterValues: Map<String, String> = emptyMap(),
): RoutineInstructionOutput {
    val validation = validateRoutine(draft)
    val sb = StringBuilder()
    sb.appendLine("# Rotina: ${draft.title}")
    sb.appendLine(
        when (destination) {
            RoutineDestination.INDIVIDUAL -> "Modo: instrução individual (somente texto; nenhum agente disparado)"
            RoutineDestination.SWARM -> "Modo: divisão para enxame (somente texto; nenhum agente disparado)"
        },
    )

    if (draft.fixedRules.isNotEmpty()) {
        sb.appendLine()
        sb.appendLine("## Regras fixas")
        draft.fixedRules.forEach { sb.appendLine("- $it") }
    }

    if (draft.parameters.isNotEmpty()) {
        sb.appendLine()
        sb.appendLine("## Parâmetros desta execução")
        for (param in draft.parameters) {
            val value = runParameterValues[param.name] ?: param.defaultValue ?: "<pendente>"
            sb.appendLine("- ${param.name}: $value")
        }
    }

    sb.appendLine()
    sb.appendLine(if (destination == RoutineDestination.SWARM) "## Fatias por responsável" else "## Etapas em ordem")
    draft.steps.forEachIndexed { idx, step ->
        val header = if (destination == RoutineDestination.SWARM) {
            "${idx + 1}. [${step.owner}] ${step.name} (${step.id})"
        } else {
            "${idx + 1}. ${step.name} — responsável: ${step.owner}"
        }
        sb.appendLine(header)
        if (step.inputs.isNotEmpty()) sb.appendLine("   - Entradas: ${step.inputs.joinToString(", ")}")
        if (step.outputs.isNotEmpty()) sb.appendLine("   - Saídas: ${step.outputs.joinToString(", ")}")
        if (step.checks.isNotEmpty()) sb.appendLine("   - Verificações: ${step.checks.joinToString("; ")}")
        if (step.instructions.isNotBlank()) sb.appendLine("   - Instruções: ${step.instructions}")
    }

    return RoutineInstructionOutput(
        destination = destination,
        text = sb.toString().trimEnd(),
        agentsDispatched = false,
        validation = validation,
    )
}

// ---------------------------------------------------------------------------
// Serialização pura em Kotlin (formato textual estruturado escapado) para
// preservar integralmente campos, parâmetros, regras fixas e responsáveis.
// ---------------------------------------------------------------------------

private fun escapeRoutineValue(value: String): String = buildString(value.length) {
    for (ch in value) {
        when (ch) {
            '\\' -> append("\\\\")
            '\n' -> append("\\n")
            '\r' -> append("\\r")
            '\t' -> append("\\t")
            '|' -> append("\\p")
            else -> append(ch)
        }
    }
}

private fun unescapeRoutineValue(value: String): String = buildString(value.length) {
    var i = 0
    while (i < value.length) {
        val ch = value[i]
        if (ch == '\\' && i + 1 < value.length) {
            when (value[i + 1]) {
                '\\' -> append('\\')
                'n' -> append('\n')
                'r' -> append('\r')
                't' -> append('\t')
                'p' -> append('|')
                else -> append(value[i + 1])
            }
            i += 2
        } else {
            append(ch)
            i++
        }
    }
}

private fun joinEscapedList(items: List<String>): String = items.joinToString("|") { escapeRoutineValue(it) }

private fun splitEscapedList(encoded: String): List<String> = if (encoded.isEmpty()) emptyList() else encoded.split('|').map(::unescapeRoutineValue)

/** Serializa [draft] em texto determinístico preservando campos, parâmetros e responsáveis. */
fun serializeRoutine(draft: RoutineDraft): String {
    val lines = mutableListOf<String>()
    lines += "ROUTINE_V1"
    lines += "ID=${escapeRoutineValue(draft.id)}"
    lines += "TITLE=${escapeRoutineValue(draft.title)}"
    lines += "INITIAL_INPUTS=${joinEscapedList(draft.initialInputs.toList())}"
    for (rule in draft.fixedRules) {
        lines += "RULE=${escapeRoutineValue(rule)}"
    }
    for (param in draft.parameters) {
        val defaultEncoded = param.defaultValue?.let { "1:${escapeRoutineValue(it)}" } ?: "0:"
        lines += listOf(
            "PARAM",
            escapeRoutineValue(param.name),
            escapeRoutineValue(param.description),
            defaultEncoded,
            param.required.toString(),
        ).joinToString("|")
    }
    for (step in draft.steps) {
        lines += listOf(
            "STEP",
            escapeRoutineValue(step.id),
            escapeRoutineValue(step.name),
            escapeRoutineValue(step.owner),
            escapeRoutineValue(joinEscapedList(step.inputs)),
            escapeRoutineValue(joinEscapedList(step.outputs)),
            escapeRoutineValue(joinEscapedList(step.checks)),
            escapeRoutineValue(step.instructions),
        ).joinToString("|")
    }
    return lines.joinToString("\n")
}

private fun decodeRoutineParam(line: String): RoutineParameter {
    val parts = line.split('|')
    require(parts.size >= 5) { "Parâmetro malformado: $line" }
    val defaultRaw = parts[3]
    val defaultValue = if (defaultRaw.startsWith("1:")) {
        unescapeRoutineValue(defaultRaw.removePrefix("1:"))
    } else {
        null
    }
    return RoutineParameter(
        name = unescapeRoutineValue(parts[1]),
        description = unescapeRoutineValue(parts[2]),
        defaultValue = defaultValue,
        required = parts[4].toBooleanStrictOrNull() ?: true,
    )
}

private fun decodeRoutineStep(line: String): RoutineStep {
    val parts = line.split('|')
    require(parts.size >= 8) { "Etapa malformada: $line" }
    return RoutineStep(
        id = unescapeRoutineValue(parts[1]),
        name = unescapeRoutineValue(parts[2]),
        owner = unescapeRoutineValue(parts[3]),
        inputs = splitEscapedList(unescapeRoutineValue(parts[4])),
        outputs = splitEscapedList(unescapeRoutineValue(parts[5])),
        checks = splitEscapedList(unescapeRoutineValue(parts[6])),
        instructions = unescapeRoutineValue(parts[7]),
    )
}

/** Reabre uma rotina previamente serializada por [serializeRoutine], preservando todos os campos. */
fun deserializeRoutine(raw: String): RoutineDraft {
    val lines = raw.replace("\r\n", "\n").split('\n').filter { it.isNotEmpty() }
    require(lines.firstOrNull() == "ROUTINE_V1") { "Formato de rotina desconhecido." }

    var id = ""
    var title = ""
    var initialInputs = emptySet<String>()
    val fixedRules = mutableListOf<String>()
    val parameters = mutableListOf<RoutineParameter>()
    val steps = mutableListOf<RoutineStep>()

    for (line in lines.drop(1)) {
        when {
            line.startsWith("ID=") -> id = unescapeRoutineValue(line.removePrefix("ID="))
            line.startsWith("TITLE=") -> title = unescapeRoutineValue(line.removePrefix("TITLE="))
            line.startsWith("INITIAL_INPUTS=") ->
                initialInputs = splitEscapedList(line.removePrefix("INITIAL_INPUTS=")).toSet()
            line.startsWith("RULE=") -> fixedRules += unescapeRoutineValue(line.removePrefix("RULE="))
            line.startsWith("PARAM|") -> parameters += decodeRoutineParam(line)
            line.startsWith("STEP|") -> steps += decodeRoutineStep(line)
        }
    }

    return RoutineDraft(
        id = id,
        title = title,
        fixedRules = fixedRules,
        parameters = parameters,
        steps = steps,
        initialInputs = initialInputs,
    )
}
