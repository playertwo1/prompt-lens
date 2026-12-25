package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.strOrNull
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.put

/** Profundidade máxima de chamadas aninhadas entre rotinas (S17). */
const val MAX_ROUTINE_DEPTH = 3

/** Identificador do piloto embutido esclarecer -> planejar -> revisar. */
const val PILOT_ROUTINE_ID = "esclarecer-planejar-revisar"

/** Código de falha quando a resposta de uma etapa não bate com os tipos declarados. */
const val ROUTINE_INVALID_OUTPUT = "invalid_output_type"

/** Tipos aceitos para entradas e saídas declaradas de uma rotina. */
enum class RoutineValueType(val wireName: String) {
    Texto("texto"),
    Lista("lista"),
    Veredito("veredito"),
    ;

    companion object {
        fun fromWire(value: String): RoutineValueType? = entries.firstOrNull { it.wireName == value }
    }
}

/** Limites de chamadas e profundidade de uma rotina. */
data class RoutineBudget(
    val maxCalls: Int,
    val maxDepth: Int = MAX_ROUTINE_DEPTH,
)

/** Etapa reutilizável de uma rotina: aponta para uma skill ou para outra rotina. */
data class RoutineStep(
    val id: String,
    val skill: String? = null,
    val routine: String? = null,
    val inputs: Map<String, String> = emptyMap(),
    val outputs: Map<String, RoutineValueType> = emptyMap(),
    val dependsOn: List<String> = emptyList(),
)

/** Definição serializável de uma rotina, no contrato compartilhado com o Windows. */
data class RoutineSpec(
    val id: String,
    val version: Int = 1,
    val steps: List<RoutineStep>,
    val inputs: Map<String, RoutineValueType> = emptyMap(),
    val budget: RoutineBudget,
)

/** Rotina anexada a um [SwarmPlan] (opcional, omitida no JSON quando ausente). */
data class SwarmRoutine(
    val spec: RoutineSpec,
    val subroutines: Map<String, RoutineSpec> = emptyMap(),
    val inputValues: Map<String, JsonElement> = emptyMap(),
    val isolatedStepId: String? = null,
    val variantConflict: Boolean = false,
)

/** Origem resolvida de um campo de entrada de uma etapa compilada. */
sealed interface RoutineInputSource {
    data class RootInput(val field: String, val type: RoutineValueType) : RoutineInputSource
    data class StepOutput(val taskId: String, val field: String, val type: RoutineValueType) : RoutineInputSource
}

/** Etapa folha expandida com ID qualificado (`rotina/etapa`) e ligações de entrada resolvidas. */
data class CompiledRoutineStep(
    val qualifiedId: String,
    val stepId: String,
    val skill: String,
    val inputs: Map<String, RoutineInputSource>,
    val outputs: Map<String, RoutineValueType>,
    val dependsOn: List<String>,
)

/** Erros de validação detectados antes da primeira chamada ao modelo. */
sealed interface RoutineValidationError {
    data object EmptyRoutineId : RoutineValidationError
    data class InvalidVersion(val routineId: String) : RoutineValidationError
    data class EmptySteps(val routineId: String) : RoutineValidationError
    data class InvalidBudget(val routineId: String, val field: String, val value: Int) : RoutineValidationError
    data class EmptyStepId(val routineId: String, val index: Int) : RoutineValidationError
    data class DuplicateStepId(val routineId: String, val stepId: String) : RoutineValidationError
    data class InvalidStepTarget(val routineId: String, val stepId: String) : RoutineValidationError
    data class MissingRoutine(val routineId: String, val stepId: String, val targetRoutineId: String) : RoutineValidationError
    data class RoutineCycle(val chain: List<String>) : RoutineValidationError
    data class MaxDepthExceeded(val routineId: String, val depth: Int, val maxDepth: Int) : RoutineValidationError
    data class MissingStepDependency(val routineId: String, val stepId: String, val dependencyId: String) : RoutineValidationError
    data class StepCycle(val routineId: String, val cycle: List<String>) : RoutineValidationError
    data class MissingInputReference(
        val routineId: String,
        val stepId: String,
        val field: String,
        val reference: String,
    ) : RoutineValidationError

    data class TypeMismatch(
        val routineId: String,
        val stepId: String,
        val field: String,
        val expected: RoutineValueType,
        val actual: RoutineValueType,
    ) : RoutineValidationError

    data class BudgetExceeded(val routineId: String, val requiredCalls: Int, val maxCalls: Int) : RoutineValidationError
    data class MissingIsolatedStep(val stepId: String) : RoutineValidationError
    data class UnknownSkill(val routineId: String, val stepId: String, val skill: String) : RoutineValidationError
    data class MissingRequiredInput(
        val routineId: String,
        val stepId: String,
        val skill: String,
        val field: String,
    ) : RoutineValidationError

    data class MissingIsolatedInput(
        val routineId: String,
        val stepId: String,
        val field: String,
        val expected: RoutineValueType,
    ) : RoutineValidationError

    data object VariantConflict : RoutineValidationError
}

/** Resultado da validação e expansão de uma rotina. */
data class RoutineCompilation(
    val steps: List<CompiledRoutineStep>,
    val errors: List<RoutineValidationError>,
    val totalCalls: Int,
) {
    val isValid: Boolean get() = errors.isEmpty()
}

/** Contrato de entradas das skills de etapa conhecidas para validar presença e tipos antes da execução. */
private val BUILTIN_SKILL_INPUTS: Map<String, Map<String, RoutineValueType>> = mapOf(
    "esclarecer" to mapOf("pedido" to RoutineValueType.Texto),
    "planejar" to mapOf("escopo" to RoutineValueType.Texto, "criterios" to RoutineValueType.Lista),
    "revisar" to mapOf("escopo" to RoutineValueType.Texto, "plano" to RoutineValueType.Texto),
)

/** Entradas obrigatórias de cada skill de etapa conhecida. */
private val BUILTIN_SKILL_REQUIRED_INPUTS: Map<String, Set<String>> = mapOf(
    "esclarecer" to setOf("pedido"),
    "planejar" to setOf("escopo"),
    "revisar" to setOf("escopo"),
)

/** Piloto embutido esclarecer -> planejar -> revisar. */
fun pilotRoutine(): RoutineSpec = RoutineSpec(
    id = PILOT_ROUTINE_ID,
    version = 1,
    inputs = linkedMapOf("pedido" to RoutineValueType.Texto),
    budget = RoutineBudget(maxCalls = 3, maxDepth = MAX_ROUTINE_DEPTH),
    steps = listOf(
        RoutineStep(
            id = "esclarecer",
            skill = "esclarecer",
            inputs = linkedMapOf("pedido" to "input.pedido"),
            outputs = linkedMapOf(
                "escopo" to RoutineValueType.Texto,
                "criterios" to RoutineValueType.Lista,
            ),
        ),
        RoutineStep(
            id = "planejar",
            skill = "planejar",
            inputs = linkedMapOf(
                "escopo" to "esclarecer.escopo",
                "criterios" to "esclarecer.criterios",
            ),
            outputs = linkedMapOf(
                "plano" to RoutineValueType.Texto,
                "etapas" to RoutineValueType.Lista,
            ),
            dependsOn = listOf("esclarecer"),
        ),
        RoutineStep(
            id = "revisar",
            skill = "revisar",
            inputs = linkedMapOf(
                "escopo" to "esclarecer.escopo",
                "plano" to "planejar.plano",
            ),
            outputs = linkedMapOf(
                "parecer" to RoutineValueType.Veredito,
                "pendencias" to RoutineValueType.Lista,
            ),
            dependsOn = listOf("planejar"),
        ),
    ),
)

/** Valida referências, tipos, ciclos, profundidade e orçamento (contando filhas) e expande as etapas. */
fun compileRoutine(
    spec: RoutineSpec,
    subroutines: Map<String, RoutineSpec> = emptyMap(),
    maxCallsLimit: Int? = null,
    isolatedStepId: String? = null,
    inputValues: Map<String, JsonElement>? = null,
): RoutineCompilation {
    val errors = mutableListOf<RoutineValidationError>()
    val allRoutines = LinkedHashMap<String, RoutineSpec>(subroutines.size + 1)
    allRoutines.putAll(subroutines)
    if (spec.id.isNotBlank()) allRoutines[spec.id] = spec

    val rootInputBindings = spec.inputs.mapValues { (field, type) ->
        RoutineInputSource.RootInput(field, type)
    }

    val expanded = mutableListOf<CompiledRoutineStep>()
    expandRoutine(
        routine = spec,
        prefix = spec.id.trim(),
        depth = 1,
        depthLimit = minOf(spec.budget.maxDepth.coerceAtLeast(1), MAX_ROUTINE_DEPTH),
        callStack = listOf(spec.id),
        parentDeps = emptyList(),
        inputBindings = rootInputBindings,
        allRoutines = allRoutines,
        outSteps = expanded,
        errors = errors,
    )

    val totalCalls = expanded.size
    val effectiveMaxCalls = maxCallsLimit ?: spec.budget.maxCalls
    if (isolatedStepId == null && spec.budget.maxCalls >= 1 && totalCalls > spec.budget.maxCalls) {
        errors += RoutineValidationError.BudgetExceeded(spec.id, totalCalls, spec.budget.maxCalls)
    }
    if (isolatedStepId == null && maxCallsLimit != null && maxCallsLimit >= 1 && totalCalls > maxCallsLimit && maxCallsLimit != spec.budget.maxCalls) {
        errors += RoutineValidationError.BudgetExceeded(spec.id, totalCalls, maxCallsLimit)
    }
    if (isolatedStepId != null) {
        val chosen = expanded.firstOrNull { it.qualifiedId == isolatedStepId || it.stepId == isolatedStepId }
        if (chosen == null) {
            errors += RoutineValidationError.MissingIsolatedStep(isolatedStepId)
            return RoutineCompilation(emptyList(), errors, totalCalls)
        }
        if (effectiveMaxCalls < 1) {
            errors += RoutineValidationError.InvalidBudget(spec.id, "maxCalls", effectiveMaxCalls)
        }
        if (inputValues != null) {
            for ((field, source) in chosen.inputs) {
                if (source is RoutineInputSource.StepOutput) {
                    val provided = inputValues[field] ?: inputValues["${source.taskId}.${source.field}"]
                    if (provided == null || validateRoutineInputValue(provided, source.type) == null) {
                        errors += RoutineValidationError.MissingIsolatedInput(
                            routineId = spec.id,
                            stepId = chosen.qualifiedId,
                            field = field,
                            expected = source.type,
                        )
                    }
                }
            }
        }
        val isolated = chosen.copy(dependsOn = emptyList())
        return RoutineCompilation(listOf(isolated), errors, 1)
    }

    return RoutineCompilation(expanded, errors, totalCalls)
}

/** Entradas vindas de etapas anteriores que precisam ser preenchidas ao rodar uma etapa isolada. */
fun isolatedStepRequiredInputs(routine: SwarmRoutine): List<Pair<String, RoutineValueType>> {
    val isolatedId = routine.isolatedStepId ?: return emptyList()
    val compiled = compileRoutine(routine.spec, routine.subroutines, isolatedStepId = isolatedId)
    val step = compiled.steps.firstOrNull() ?: return emptyList()
    return step.inputs.entries.mapNotNull { (field, source) ->
        if (source is RoutineInputSource.StepOutput) field to source.type else null
    }
}

/** Valida um valor fornecido pela pessoa para uma entrada de etapa isolada (lista não pode ser vazia). */
private fun validateRoutineInputValue(value: JsonElement, expected: RoutineValueType): JsonElement? {
    val normalized = validateRoutineValue(value, expected) ?: return null
    if (expected == RoutineValueType.Lista && (normalized as? JsonArray)?.isEmpty() == true) return null
    return normalized
}

private data class ExpandedStepResult(
    val exitTaskIds: List<String>,
    val outputSources: Map<String, RoutineInputSource.StepOutput>,
    val leafCount: Int,
)

private fun expandRoutine(
    routine: RoutineSpec,
    prefix: String,
    depth: Int,
    depthLimit: Int,
    callStack: List<String>,
    parentDeps: List<String>,
    inputBindings: Map<String, RoutineInputSource>,
    allRoutines: Map<String, RoutineSpec>,
    outSteps: MutableList<CompiledRoutineStep>,
    errors: MutableList<RoutineValidationError>,
): ExpandedStepResult {
    if (routine.id.isBlank()) errors += RoutineValidationError.EmptyRoutineId
    if (routine.version < 1) errors += RoutineValidationError.InvalidVersion(routine.id)
    if (routine.steps.isEmpty()) errors += RoutineValidationError.EmptySteps(routine.id)
    if (routine.budget.maxCalls < 1) {
        errors += RoutineValidationError.InvalidBudget(routine.id, "maxCalls", routine.budget.maxCalls)
    }
    if (routine.budget.maxDepth !in 1..MAX_ROUTINE_DEPTH) {
        errors += RoutineValidationError.InvalidBudget(routine.id, "maxDepth", routine.budget.maxDepth)
    }

    val byId = LinkedHashMap<String, RoutineStep>()
    routine.steps.forEachIndexed { index, step ->
        if (step.id.isBlank()) {
            errors += RoutineValidationError.EmptyStepId(routine.id, index)
        } else if (byId.containsKey(step.id)) {
            errors += RoutineValidationError.DuplicateStepId(routine.id, step.id)
        } else {
            byId[step.id] = step
        }
    }

    // Grafo de dependências (explícitas + inferidas por referência em inputs).
    val depsByStep = LinkedHashMap<String, LinkedHashSet<String>>()
    for (step in byId.values) {
        val deps = LinkedHashSet<String>()
        for (dep in step.dependsOn) {
            if (dep == step.id) {
                errors += RoutineValidationError.StepCycle(routine.id, listOf(step.id, step.id))
            } else if (dep !in byId) {
                errors += RoutineValidationError.MissingStepDependency(routine.id, step.id, dep)
            } else {
                deps += dep
            }
        }
        for ((_, ref) in step.inputs) {
            val dot = ref.indexOf('.')
            if (dot > 0) {
                val owner = ref.substring(0, dot)
                if (owner != "input" && owner in byId) {
                    if (owner == step.id) {
                        errors += RoutineValidationError.StepCycle(routine.id, listOf(step.id, step.id))
                    } else {
                        deps += owner
                    }
                }
            }
        }
        depsByStep[step.id] = deps
    }

    // Ordenação topológica + detecção de ciclos entre etapas.
    val order = mutableListOf<String>()
    val state = HashMap<String, Int>()
    val stack = mutableListOf<String>()
    val reportedCycles = HashSet<Set<String>>()
    fun dfs(id: String) {
        state[id] = 1
        stack += id
        for (dep in depsByStep[id].orEmpty()) {
            when (state[dep] ?: 0) {
                1 -> {
                    val start = stack.indexOf(dep)
                    if (start >= 0) {
                        val cycle = stack.subList(start, stack.size) + dep
                        if (reportedCycles.add(cycle.toSet())) {
                            errors += RoutineValidationError.StepCycle(routine.id, cycle)
                        }
                    }
                }
                0 -> dfs(dep)
            }
        }
        stack.removeAt(stack.lastIndex)
        state[id] = 2
        order += id
    }
    for (id in byId.keys) {
        if ((state[id] ?: 0) == 0) dfs(id)
    }

    val stepResults = LinkedHashMap<String, ExpandedStepResult>()
    val referencedAsDep = HashSet<String>()
    var subtreeLeaves = 0

    for (stepId in order) {
        val step = byId[stepId] ?: continue
        val hasSkill = !step.skill.isNullOrBlank()
        val hasRoutine = !step.routine.isNullOrBlank()
        if (hasSkill == hasRoutine) {
            errors += RoutineValidationError.InvalidStepTarget(routine.id, step.id)
            continue
        }

        // Resolve referências de entrada contra inputs da rotina ou saídas de etapas anteriores.
        val resolvedInputs = LinkedHashMap<String, RoutineInputSource>()
        for ((field, ref) in step.inputs) {
            val dot = ref.indexOf('.')
            if (dot <= 0 || dot == ref.lastIndex) {
                errors += RoutineValidationError.MissingInputReference(routine.id, step.id, field, ref)
                continue
            }
            val owner = ref.substring(0, dot)
            val sourceField = ref.substring(dot + 1)
            val resolved: RoutineInputSource? = if (owner == "input") {
                inputBindings[sourceField]
            } else {
                stepResults[owner]?.outputSources?.get(sourceField)
            }
            if (resolved == null) {
                errors += RoutineValidationError.MissingInputReference(routine.id, step.id, field, ref)
            } else {
                resolvedInputs[field] = resolved
            }
        }

        val stepDeps = depsByStep[step.id].orEmpty()
        referencedAsDep.addAll(stepDeps)
        val leafDeps = if (stepDeps.isEmpty()) {
            parentDeps
        } else {
            stepDeps.flatMap { depId -> stepResults[depId]?.exitTaskIds.orEmpty() }.distinct()
        }
        val qualified = if (prefix.isEmpty()) step.id else "$prefix/${step.id}"

        if (hasSkill) {
            val skillName = step.skill!!.trim()
            val expectedSchema = BUILTIN_SKILL_INPUTS[skillName]
            if (expectedSchema == null) {
                errors += RoutineValidationError.UnknownSkill(routine.id, step.id, skillName)
            } else {
                for (requiredField in BUILTIN_SKILL_REQUIRED_INPUTS[skillName].orEmpty()) {
                    if (requiredField !in step.inputs) {
                        errors += RoutineValidationError.MissingRequiredInput(
                            routine.id,
                            step.id,
                            skillName,
                            requiredField,
                        )
                    }
                }
                for ((field, source) in resolvedInputs) {
                    val expected = expectedSchema[field] ?: continue
                    val actual = source.valueType
                    if (actual != expected) {
                        errors += RoutineValidationError.TypeMismatch(routine.id, step.id, field, expected, actual)
                    }
                }
            }
            outSteps += CompiledRoutineStep(
                qualifiedId = qualified,
                stepId = step.id,
                skill = skillName,
                inputs = resolvedInputs,
                outputs = step.outputs,
                dependsOn = leafDeps,
            )
            val outputs = step.outputs.mapValues { (outField, outType) ->
                RoutineInputSource.StepOutput(qualified, outField, outType)
            }
            stepResults[step.id] = ExpandedStepResult(listOf(qualified), outputs, 1)
            subtreeLeaves += 1
        } else {
            val childId = step.routine!!.trim()
            val child = allRoutines[childId]
            if (child == null) {
                errors += RoutineValidationError.MissingRoutine(routine.id, step.id, childId)
                continue
            }
            val cycleIdx = callStack.indexOf(childId)
            if (cycleIdx >= 0) {
                errors += RoutineValidationError.RoutineCycle(callStack.subList(cycleIdx, callStack.size) + childId)
                continue
            }
            val nextDepth = depth + 1
            val effectiveLimit = minOf(depthLimit, child.budget.maxDepth.coerceAtLeast(1), MAX_ROUTINE_DEPTH)
            if (nextDepth > effectiveLimit) {
                errors += RoutineValidationError.MaxDepthExceeded(childId, nextDepth, effectiveLimit)
                continue
            }
            // Confere tipos e presença das entradas declaradas pela rotina filha.
            for ((expectedField, expectedType) in child.inputs) {
                val provided = resolvedInputs[expectedField]
                if (provided == null) {
                    errors += RoutineValidationError.MissingInputReference(
                        routine.id,
                        step.id,
                        expectedField,
                        "input.$expectedField",
                    )
                } else if (provided.valueType != expectedType) {
                    errors += RoutineValidationError.TypeMismatch(
                        routine.id,
                        step.id,
                        expectedField,
                        expectedType,
                        provided.valueType,
                    )
                }
            }
            val childResult = expandRoutine(
                routine = child,
                prefix = qualified,
                depth = nextDepth,
                depthLimit = effectiveLimit,
                callStack = callStack + childId,
                parentDeps = leafDeps,
                inputBindings = resolvedInputs,
                allRoutines = allRoutines,
                outSteps = outSteps,
                errors = errors,
            )
            if (child.budget.maxCalls >= 1 && childResult.leafCount > child.budget.maxCalls) {
                errors += RoutineValidationError.BudgetExceeded(child.id, childResult.leafCount, child.budget.maxCalls)
            }
            // Mapeia saídas declaradas do passo filho a partir das saídas produzidas pela sub-rotina.
            val mappedOutputs = LinkedHashMap<String, RoutineInputSource.StepOutput>()
            for ((outField, expectedType) in step.outputs) {
                val produced = childResult.outputSources[outField]
                if (produced == null) {
                    errors += RoutineValidationError.MissingInputReference(
                        routine.id,
                        step.id,
                        outField,
                        "$childId.$outField",
                    )
                } else if (produced.type != expectedType) {
                    errors += RoutineValidationError.TypeMismatch(
                        routine.id,
                        step.id,
                        outField,
                        expectedType,
                        produced.type,
                    )
                } else {
                    mappedOutputs[outField] = produced
                }
            }
            stepResults[step.id] = ExpandedStepResult(childResult.exitTaskIds, mappedOutputs, childResult.leafCount)
            subtreeLeaves += childResult.leafCount
        }
    }

    val exitTaskIds = order
        .filter { it !in referencedAsDep }
        .flatMap { stepResults[it]?.exitTaskIds.orEmpty() }
    val allProduced = LinkedHashMap<String, RoutineInputSource.StepOutput>()
    for (stepId in order) {
        stepResults[stepId]?.outputSources?.let { allProduced.putAll(it) }
    }
    return ExpandedStepResult(exitTaskIds, allProduced, subtreeLeaves)
}

private val RoutineInputSource.valueType: RoutineValueType
    get() = when (this) {
        is RoutineInputSource.RootInput -> type
        is RoutineInputSource.StepOutput -> type
    }

/** Monta um [SwarmPlan] executável no motor existente a partir de uma rotina. */
fun routinePlan(
    base: SwarmPlan,
    spec: RoutineSpec,
    seat: SwarmSeat,
    subroutines: Map<String, RoutineSpec> = emptyMap(),
    inputValues: Map<String, JsonElement> = emptyMap(),
    isolatedStepId: String? = null,
    variantConflict: Boolean = false,
    // O nome da rotina é igual em todas as etapas e ocuparia a tela sem distinguir uma da outra.
    title: (CompiledRoutineStep) -> String = { it.qualifiedId.removePrefix("${spec.id}/") },
): SwarmPlan {
    val compiled = compileRoutine(spec, subroutines, isolatedStepId = isolatedStepId)
    val tasks = compiled.steps.map { step ->
        val role = if (RoutineValueType.Veredito in step.outputs.values) SwarmRole.Verifier else SwarmRole.Worker
        SwarmTaskSpec(
            id = step.qualifiedId,
            title = title(step),
            role = role,
            instructions = "",
            account = seat.account,
            modelId = seat.modelId,
            dependsOn = step.dependsOn,
            modelName = seat.modelName,
            accountName = seat.accountName,
        )
    }
    val maxCalls = if (isolatedStepId != null) 1 else spec.budget.maxCalls
    return base.copy(
        mode = SwarmMode.Parallel,
        tasks = tasks,
        budget = SwarmBudget(
            maxCalls = maxCalls,
            maxConcurrency = base.budget.maxConcurrency.coerceAtLeast(1),
            maxIterations = 1,
        ),
        routine = SwarmRoutine(
            spec = spec,
            subroutines = subroutines,
            inputValues = inputValues,
            isolatedStepId = isolatedStepId,
            variantConflict = variantConflict,
        ),
    )
}

/** Monta um [SwarmPlan] de rotina já resolvido para o projeto do plano (ou marcado em conflito). */
fun resolvedRoutinePlan(
    basePlan: SwarmPlan,
    baseRoutine: RoutineSpec,
    variants: List<RoutineVariant>,
    seat: SwarmSeat,
    subroutines: Map<String, RoutineSpec> = emptyMap(),
    inputValues: Map<String, JsonElement> = emptyMap(),
    isolatedStepId: String? = null,
    title: (CompiledRoutineStep) -> String = { it.qualifiedId.removePrefix("${baseRoutine.id}/") },
): SwarmPlan {
    val resolved = resolveProjectRoutine(
        base = baseRoutine,
        variants = variants,
        projectId = routineVariantProjectId(basePlan),
        subroutines = subroutines,
    )
    val (spec, conflict) = when (resolved) {
        is ResolvedProjectRoutine.Base -> resolved.spec to false
        is ResolvedProjectRoutine.WithVariant -> resolved.spec to false
        is ResolvedProjectRoutine.Conflict -> resolved.base to true
    }
    return routinePlan(
        base = basePlan,
        spec = spec,
        seat = seat,
        subroutines = subroutines,
        inputValues = inputValues,
        isolatedStepId = isolatedStepId,
        variantConflict = conflict,
        title = title,
    )
}

/** Atualiza o projeto do plano e, quando houver rotina, recalcula via [resolveProjectRoutine]. */
fun SwarmPlan.withProject(
    project: SwarmProject?,
    variants: List<RoutineVariant>,
    baseRoutine: (String) -> RoutineSpec? = { id -> if (id == PILOT_ROUTINE_ID) pilotRoutine() else null },
): SwarmPlan {
    val updated = copy(projectId = project?.id, projectName = project?.name)
    val current = routine ?: return updated
    val base = baseRoutine(current.spec.id) ?: return updated
    val first = tasks.firstOrNull()
    val seat = if (first != null) {
        SwarmSeat(first.account, first.modelId, first.accountName, first.modelName)
    } else {
        SwarmSeat(io.github.playertwo1.promptlens.agent.AccountRef("", ""), "")
    }
    val byId = tasks.associateBy { it.id }
    val isolated = current.isolatedStepId?.takeIf { iso ->
        val target = when (val res = resolveProjectRoutine(base, variants, routineVariantProjectId(updated), current.subroutines)) {
            is ResolvedProjectRoutine.Base -> res.spec
            is ResolvedProjectRoutine.WithVariant -> res.spec
            is ResolvedProjectRoutine.Conflict -> res.base
        }
        compileRoutine(target, current.subroutines, isolatedStepId = iso).isValid
    }
    val rebuilt = resolvedRoutinePlan(
        basePlan = updated,
        baseRoutine = base,
        variants = variants,
        seat = seat,
        subroutines = current.subroutines,
        inputValues = current.inputValues,
        isolatedStepId = isolated,
    )
    if (first == null) return rebuilt.copy(tasks = emptyList())
    return rebuilt.copy(
        tasks = rebuilt.tasks.map { task ->
            val old = byId[task.id]
            if (old != null) {
                task.copy(
                    title = old.title,
                    instructions = old.instructions,
                    account = old.account,
                    modelId = old.modelId,
                    accountName = old.accountName,
                    modelName = old.modelName,
                    effort = old.effort,
                )
            } else {
                task
            }
        },
    )
}

/** Alterna entre rodar a rotina inteira ou apenas uma etapa isolada, preservando conta e modelo. */
fun SwarmPlan.withIsolatedRoutineStep(stepId: String?): SwarmPlan {
    val current = routine ?: return this
    val first = tasks.firstOrNull() ?: return this
    val seat = SwarmSeat(first.account, first.modelId, first.accountName, first.modelName)
    val byId = tasks.associateBy { it.id }
    val rebuilt = routinePlan(
        base = this,
        spec = current.spec,
        seat = seat,
        subroutines = current.subroutines,
        inputValues = current.inputValues,
        isolatedStepId = stepId,
        variantConflict = current.variantConflict,
    )
    return rebuilt.copy(
        tasks = rebuilt.tasks.map { task ->
            val old = byId[task.id]
            if (old != null) {
                task.copy(
                    title = old.title,
                    instructions = old.instructions,
                    account = old.account,
                    modelId = old.modelId,
                    accountName = old.accountName,
                    modelName = old.modelName,
                    effort = old.effort,
                )
            } else {
                task
            }
        },
    )
}

/** Resultado validado da saída JSON de uma etapa de rotina. */
sealed interface ParsedRoutineOutput {
    data class Valid(val fields: Map<String, JsonElement>, val canonicalJson: String) : ParsedRoutineOutput
    data class Invalid(val reason: String) : ParsedRoutineOutput
}

private val ROUTINE_FENCE_REGEX = Regex("```(?:json|JSON)?\\s*\\R([\\s\\S]*?)```")
private val VALID_VERDICTS = setOf("approve", "reject", "tie", "needs_input")

/** Confere se a resposta da etapa é um objeto JSON com todos os campos e tipos declarados. */
fun parseRoutineOutput(raw: String, expectedOutputs: Map<String, RoutineValueType>): ParsedRoutineOutput {
    val candidate = extractRoutineJson(raw) ?: return ParsedRoutineOutput.Invalid("json_missing")
    val obj = SessionCodec.parse(candidate) ?: return ParsedRoutineOutput.Invalid("json_invalid")
    val kept = LinkedHashMap<String, JsonElement>()
    for ((field, expectedType) in expectedOutputs) {
        val value = obj[field] ?: return ParsedRoutineOutput.Invalid("missing_field:$field")
        val normalized = validateRoutineValue(value, expectedType)
            ?: return ParsedRoutineOutput.Invalid("wrong_type:$field:${expectedType.wireName}")
        kept[field] = normalized
    }
    val canonical = buildJsonObject { kept.forEach { (k, v) -> put(k, v) } }.toString()
    return ParsedRoutineOutput.Valid(kept, canonical)
}

private fun validateRoutineValue(value: JsonElement, expected: RoutineValueType): JsonElement? {
    return when (expected) {
        RoutineValueType.Texto -> {
            val prim = value as? JsonPrimitive ?: return null
            if (!prim.isString || prim.content.trim().isEmpty()) null else JsonPrimitive(prim.content.trim())
        }
        RoutineValueType.Lista -> {
            val arr = value as? JsonArray ?: return null
            val items = mutableListOf<JsonPrimitive>()
            for (el in arr) {
                val prim = el as? JsonPrimitive ?: return null
                if (!prim.isString || prim.content.trim().isEmpty()) return null
                items += JsonPrimitive(prim.content.trim())
            }
            JsonArray(items)
        }
        RoutineValueType.Veredito -> {
            val prim = value as? JsonPrimitive ?: return null
            if (!prim.isString) return null
            val verdict = prim.content.trim().lowercase()
            if (verdict in VALID_VERDICTS) JsonPrimitive(verdict) else null
        }
    }
}

private fun extractRoutineJson(raw: String): String? {
    val trimmed = raw.trim()
    if (trimmed.isEmpty()) return null
    if (trimmed.startsWith("{") && trimmed.endsWith("}")) return trimmed
    val fenced = ROUTINE_FENCE_REGEX.find(trimmed)?.groupValues?.getOrNull(1)?.trim()
    if (!fenced.isNullOrEmpty()) return fenced
    val start = trimmed.indexOf('{')
    val end = trimmed.lastIndexOf('}')
    return if (start >= 0 && end > start) trimmed.substring(start, end + 1) else null
}

/** Resolve exclusivamente os campos declarados para [step], sem encaminhar conversa nem campos extras. */
internal fun resolveRoutineStepInputs(
    plan: SwarmPlan,
    run: SwarmRun,
    step: CompiledRoutineStep,
): Map<String, JsonElement> {
    val routine = plan.routine ?: return emptyMap()
    val resolved = LinkedHashMap<String, JsonElement>()
    for ((field, source) in step.inputs) {
        val value: JsonElement? = when (source) {
            is RoutineInputSource.RootInput -> {
                routine.inputValues[source.field] ?: fallbackRootInput(plan, source.type)
            }
            is RoutineInputSource.StepOutput -> {
                val artifact = run.latestValidArtifact(source.taskId)
                if (artifact != null) {
                    SessionCodec.parse(artifact.content)?.get(source.field)
                } else if (routine.isolatedStepId != null) {
                    routine.inputValues[field]
                        ?: routine.inputValues["${source.taskId}.${source.field}"]
                } else {
                    null
                }
            }
        }
        if (value != null) {
            resolved[field] = value
        }
    }
    return resolved
}

private fun fallbackRootInput(plan: SwarmPlan, type: RoutineValueType): JsonElement? = when (type) {
    RoutineValueType.Texto -> plan.goal.trim().takeIf { it.isNotEmpty() }?.let { JsonPrimitive(it) }
    RoutineValueType.Lista -> buildJsonArray { plan.criteria.filter { it.isNotBlank() }.forEach { add(JsonPrimitive(it)) } }
    RoutineValueType.Veredito -> null
}

internal fun routineSkillScript(skill: String, stepId: String = ""): String {
    if (stepId == PRIVACY_REVIEW_STEP_ID) {
        return "Roteiro: realize uma revisão de privacidade sobre as entradas declaradas, verificando dados pessoais, segredos e credenciais, permissões, coleta, retenção e compartilhamento; reprove (reject) se houver exposição sem justificativa."
    }
    return when (skill) {
        "esclarecer" -> "Roteiro: organize as entradas declaradas em um escopo claro, objetivo e verificável."
        "planejar" -> "Roteiro: transforme as entradas declaradas em um plano prático, coerente e executável."
        "revisar" -> "Roteiro: avalie as entradas declaradas quanto a lacunas, contradições, riscos e critérios de aceite."
        else -> "Roteiro: execute a etapa usando somente as entradas declaradas."
    }
}

private fun routineOutputFieldHint(field: String, type: RoutineValueType): String = when (field) {
    "escopo" -> "$field: resumo objetivo do que será entregue e seus limites."
    "criterios" -> "$field: lista de condições verificáveis de aceite."
    "plano" -> "$field: descrição objetiva da solução proposta."
    "etapas" -> "$field: lista ordenada de passos executáveis."
    "parecer" -> "$field: veredito final (approve, reject, tie ou needs_input)."
    "pendencias" -> "$field: lista de pontos que impedem aprovação ou precisam de ajuste (vazia se aprovado)."
    else -> when (type) {
        RoutineValueType.Texto -> "$field: texto objetivo correspondente ao campo."
        RoutineValueType.Lista -> "$field: lista de itens objetivos correspondentes ao campo."
        RoutineValueType.Veredito -> "$field: veredito final (approve, reject, tie ou needs_input)."
    }
}

internal fun buildRoutineSystemPrompt(step: CompiledRoutineStep): String = buildString {
    appendLine("Você executa a etapa \"${step.qualifiedId}\" (habilidade: ${step.skill}) de uma rotina.")
    appendLine("Tarefa: ${step.qualifiedId}")
    appendLine(routineSkillScript(step.skill, step.stepId))
    if (step.outputs.isNotEmpty()) {
        appendLine("Campos de saída:")
        for (key in step.outputs.keys.sorted()) {
            val type = step.outputs.getValue(key)
            appendLine("- ${routineOutputFieldHint(key, type)}")
        }
    }
    appendLine(DATA_BOUNDARY_RULE)
    val schema = step.outputs.keys.sorted().joinToString(", ") { k ->
        val sample = when (step.outputs.getValue(k)) {
            RoutineValueType.Texto -> "\"<texto>\""
            RoutineValueType.Lista -> "[\"<item>\"]"
            RoutineValueType.Veredito -> "\"approve|reject|tie|needs_input\""
        }
        "\"$k\":$sample"
    }
    appendLine("Responda somente com um objeto JSON contendo exatamente os campos: {$schema}")
}

internal fun buildRoutineUserPrompt(
    spec: SwarmTaskSpec,
    step: CompiledRoutineStep,
    inputs: Map<String, JsonElement>,
): String = buildString {
    appendLine("Etapa: ${step.qualifiedId}")
    if (spec.instructions.isNotBlank()) appendLine("Instruções: ${spec.instructions}")
    if (inputs.isNotEmpty()) {
        appendLine("Entradas declaradas:")
        val payload = buildJsonObject { inputs.forEach { (k, v) -> put(k, v) } }.toString()
        appendLine(wrapAsData(step.qualifiedId, 1, spec.role, payload))
    }
}

/** Codec JSON para rotinas, idêntico ao do Windows. */
object RoutineCodec {
    fun encodeSpec(spec: RoutineSpec): JsonObject = buildJsonObject {
        put("id", spec.id)
        put("version", spec.version)
        put(
            "steps",
            buildJsonArray {
                spec.steps.forEach { step ->
                    add(
                        buildJsonObject {
                            put("id", step.id)
                            step.skill?.let { put("skill", it) }
                            step.routine?.let { put("routine", it) }
                            put("inputs", buildJsonObject { step.inputs.forEach { (k, v) -> put(k, v) } })
                            put("outputs", buildJsonObject { step.outputs.forEach { (k, v) -> put(k, v.wireName) } })
                            put("dependsOn", buildJsonArray { step.dependsOn.forEach { add(JsonPrimitive(it)) } })
                        },
                    )
                }
            },
        )
        put("inputs", buildJsonObject { spec.inputs.forEach { (k, v) -> put(k, v.wireName) } })
        put(
            "budget",
            buildJsonObject {
                put("maxCalls", spec.budget.maxCalls)
                put("maxDepth", spec.budget.maxDepth)
            },
        )
    }

    fun decodeSpec(obj: JsonObject): RoutineSpec {
        val budgetObj = obj.getValue("budget") as JsonObject
        val maxCalls = (budgetObj.getValue("maxCalls") as JsonPrimitive).also { require(!it.isString) }.intOrNull
            ?: throw IllegalArgumentException("maxCalls inválido")
        val maxDepth = (budgetObj["maxDepth"] as? JsonPrimitive)?.also { require(!it.isString) }?.intOrNull
            ?: MAX_ROUTINE_DEPTH
        val inputs = (obj["inputs"] as? JsonObject).orEmpty().mapValues { (_, v) ->
            val raw = (v as JsonPrimitive).also { require(it.isString) }.content
            RoutineValueType.fromWire(raw) ?: throw IllegalArgumentException("tipo desconhecido: $raw")
        }
        val steps = (obj.getValue("steps") as JsonArray).map { item ->
            val sObj = item as JsonObject
            val stepInputs = (sObj["inputs"] as? JsonObject).orEmpty().mapValues { (_, v) ->
                (v as JsonPrimitive).also { require(it.isString) }.content
            }
            val stepOutputs = (sObj["outputs"] as? JsonObject).orEmpty().mapValues { (_, v) ->
                val raw = (v as JsonPrimitive).also { require(it.isString) }.content
                RoutineValueType.fromWire(raw) ?: throw IllegalArgumentException("tipo desconhecido: $raw")
            }
            val deps = (sObj["dependsOn"] as? JsonArray).orEmpty().map { dep ->
                (dep as JsonPrimitive).also { require(it.isString) }.content
            }
            RoutineStep(
                id = sObj.str("id"),
                skill = sObj.strOrNull("skill"),
                routine = sObj.strOrNull("routine"),
                inputs = stepInputs,
                outputs = stepOutputs,
                dependsOn = deps,
            )
        }
        val version = (obj["version"] as? JsonPrimitive)?.also { require(!it.isString) }?.intOrNull ?: 1
        return RoutineSpec(
            id = obj.str("id"),
            version = version,
            steps = steps,
            inputs = inputs,
            budget = RoutineBudget(maxCalls = maxCalls, maxDepth = maxDepth),
        )
    }

    fun encodeSwarmRoutine(routine: SwarmRoutine): JsonObject = buildJsonObject {
        put("spec", encodeSpec(routine.spec))
        if (routine.subroutines.isNotEmpty()) {
            put(
                "subroutines",
                buildJsonObject {
                    routine.subroutines.forEach { (k, v) -> put(k, encodeSpec(v)) }
                },
            )
        }
        if (routine.inputValues.isNotEmpty()) {
            put(
                "inputValues",
                buildJsonObject {
                    routine.inputValues.forEach { (k, v) -> put(k, v) }
                },
            )
        }
        routine.isolatedStepId?.let { put("isolatedStepId", it) }
        if (routine.variantConflict) put("variantConflict", true)
    }

    fun decodeSwarmRoutine(obj: JsonObject): SwarmRoutine {
        val spec = decodeSpec(obj.getValue("spec") as JsonObject)
        val subroutines = (obj["subroutines"] as? JsonObject).orEmpty().mapValues { (_, v) ->
            decodeSpec(v as JsonObject)
        }
        val inputValues = (obj["inputValues"] as? JsonObject).orEmpty().toMap()
        val isolatedStepId = obj.strOrNull("isolatedStepId")
        val variantConflict = (obj["variantConflict"] as? JsonPrimitive)?.content?.toBooleanStrictOrNull() ?: false
        return SwarmRoutine(
            spec = spec,
            subroutines = subroutines,
            inputValues = inputValues,
            isolatedStepId = isolatedStepId,
            variantConflict = variantConflict,
        )
    }
}
