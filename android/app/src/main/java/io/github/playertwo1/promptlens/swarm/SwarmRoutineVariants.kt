package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.versioned
import io.github.playertwo1.promptlens.agent.writeFileAtomically
import io.github.playertwo1.promptlens.skills.skillDigest
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.put
import java.io.File
import java.io.IOException

/** Versão do contrato JSON do arquivo de variantes de rotina (S18). */
const val ROUTINE_VARIANTS_SCHEMA_VERSION = 1

/** ID padrão da revisão de privacidade oferecida antes da entrega. */
const val PRIVACY_REVIEW_STEP_ID = "revisao-privacidade"

/** Código de bloqueio quando uma revisão anterior reprovou a etapa. */
const val ROUTINE_REVIEW_REJECTED = "review_rejected"

/** Inserção de uma revisão antes de uma etapa identificada da rotina base. */
data class RoutineVariantInsertion(
    val before: String,
    val step: RoutineStep,
)

/** Variante local por projeto, guardada separada da rotina base (S18). */
data class RoutineVariant(
    val routine: String,
    val version: Int,
    val digest: String,
    val project: String,
    val insert: List<RoutineVariantInsertion>,
    /** Última versão válida composta, guardada só para consulta em caso de conflito. */
    val lastValid: RoutineSpec? = null,
)

/** Erros de validação ou conflito ao aplicar uma variante (tudo ou nada). */
sealed interface RoutineVariantError {
    data object EmptyProject : RoutineVariantError
    data class RoutineMismatch(val expected: String, val actual: String) : RoutineVariantError
    data object EmptyInsertions : RoutineVariantError
    data class MissingAnchor(val before: String) : RoutineVariantError
    data class DuplicateAnchor(val before: String) : RoutineVariantError
    data class AnchorChanged(val before: String) : RoutineVariantError
    data class OnlyReviewAllowed(val stepId: String) : RoutineVariantError
    data class MissingVerdictOutput(val stepId: String) : RoutineVariantError
    data class DuplicateStepId(val stepId: String) : RoutineVariantError
    data class RoutineInvalid(val error: RoutineValidationError) : RoutineVariantError
    data object StorageFailed : RoutineVariantError
    data object VariantsUnreadable : RoutineVariantError
}

/** Resultado da aplicação tudo-ou-nada de uma variante sobre a rotina base. */
sealed interface RoutineVariantApplication {
    data class Applied(val spec: RoutineSpec, val totalCalls: Int) : RoutineVariantApplication
    data class Rejected(val errors: List<RoutineVariantError>) : RoutineVariantApplication
}

/** Resolução de uma variante salva frente à rotina base atual e ao projeto aberto. */
sealed interface RoutineVariantResolution {
    data object NotForProject : RoutineVariantResolution
    data class Applied(val spec: RoutineSpec, val updatedVariant: RoutineVariant) : RoutineVariantResolution
    data class Reapplied(val spec: RoutineSpec, val updatedVariant: RoutineVariant) : RoutineVariantResolution
    data class Conflict(
        val variant: RoutineVariant,
        val lastValid: RoutineSpec?,
        val errors: List<RoutineVariantError>,
    ) : RoutineVariantResolution
}

/**
 * Decisão única no núcleo: dada a rotina base, as variantes salvas e o `projectId`,
 * devolve a rotina a usar (base ou com variante) ou o conflito que bloqueia disparos.
 */
sealed interface ResolvedProjectRoutine {
    data class Base(val spec: RoutineSpec) : ResolvedProjectRoutine
    data class WithVariant(
        val spec: RoutineSpec,
        val variant: RoutineVariant,
        val reapplied: Boolean,
    ) : ResolvedProjectRoutine

    data class Conflict(
        val base: RoutineSpec,
        val variant: RoutineVariant,
        val lastValid: RoutineSpec?,
        val errors: List<RoutineVariantError>,
    ) : ResolvedProjectRoutine
}

/** Estado visível da seção de variante para o plano atual (inclui modo privado e erro de leitura). */
sealed interface RoutineVariantUiState {
    data object Unavailable : RoutineVariantUiState
    data object Unreadable : RoutineVariantUiState
    data class Conflict(val lastValid: RoutineSpec?) : RoutineVariantUiState
    data class Active(val isPrivateOnly: Boolean) : RoutineVariantUiState
    data class Outdated(val spec: RoutineSpec) : RoutineVariantUiState
    data object Offer : RoutineVariantUiState
}

/** Resultado da leitura do arquivo de variantes em disco. */
sealed interface VariantLoadResult {
    data class Loaded(val variants: List<RoutineVariant>) : VariantLoadResult
    data object Unreadable : VariantLoadResult
}

/** Chave de projeto válida para variantes: usa exclusivamente `projectId` (nunca `projectName`). */
fun routineVariantProjectId(plan: SwarmPlan): String? = plan.projectId?.trim()?.takeIf { it.isNotEmpty() }

/** Decisão única usada pela seleção do piloto, pela troca de projeto e pelo `start` do hub. */
fun resolveProjectRoutine(
    base: RoutineSpec,
    variants: List<RoutineVariant>,
    projectId: String?,
    subroutines: Map<String, RoutineSpec> = emptyMap(),
    maxCallsBudget: Int? = null,
): ResolvedProjectRoutine {
    val pid = projectId?.trim()?.takeIf { it.isNotEmpty() } ?: return ResolvedProjectRoutine.Base(base)
    val saved = variants.firstOrNull { it.routine == base.id && it.project == pid }
        ?: return ResolvedProjectRoutine.Base(base)
    return when (val res = resolveRoutineVariant(base, saved, pid, subroutines, maxCallsBudget)) {
        RoutineVariantResolution.NotForProject -> ResolvedProjectRoutine.Base(base)
        is RoutineVariantResolution.Applied -> ResolvedProjectRoutine.WithVariant(
            spec = res.spec,
            variant = res.updatedVariant,
            reapplied = false,
        )
        is RoutineVariantResolution.Reapplied -> ResolvedProjectRoutine.WithVariant(
            spec = res.spec,
            variant = res.updatedVariant,
            reapplied = true,
        )
        is RoutineVariantResolution.Conflict -> ResolvedProjectRoutine.Conflict(
            base = base,
            variant = res.variant,
            lastValid = res.lastValid,
            errors = res.errors,
        )
    }
}

/** Confere se o plano já contém exatamente a rotina resolvida com a variante do projeto. */
fun planMatchesResolvedVariant(
    plan: SwarmPlan,
    resolvedSpec: RoutineSpec,
    subroutines: Map<String, RoutineSpec> = emptyMap(),
): Boolean {
    val routine = plan.routine ?: return false
    if (routine.spec.id != resolvedSpec.id ||
        routine.spec.version != resolvedSpec.version ||
        routine.spec.steps != resolvedSpec.steps ||
        routine.spec.inputs != resolvedSpec.inputs
    ) {
        return false
    }
    val expectedIds = compileRoutine(resolvedSpec, subroutines).steps.map { it.qualifiedId }
    return plan.tasks.map { it.id } == expectedIds
}

/** Indica se o plano atual contém etapas extras inseridas em relação à rotina base (ex.: modo privado). */
fun planHasVariantSteps(plan: SwarmPlan, base: RoutineSpec): Boolean {
    val routine = plan.routine ?: return false
    return routine.spec.id == base.id &&
        routine.spec.steps.size > base.steps.size &&
        routine.spec.steps != base.steps
}

/** Calcula o estado da seção de variante para a tela, refletindo o plano atual (inclusive no modo privado). */
fun routineVariantUiState(
    plan: SwarmPlan,
    base: RoutineSpec,
    variants: List<RoutineVariant>,
    variantsUnreadable: Boolean,
): RoutineVariantUiState {
    val routine = plan.routine ?: return RoutineVariantUiState.Unavailable
    if (variantsUnreadable) return RoutineVariantUiState.Unreadable
    val pid = routineVariantProjectId(plan) ?: return RoutineVariantUiState.Unavailable
    return when (val resolved = resolveProjectRoutine(base, variants, pid, routine.subroutines)) {
        is ResolvedProjectRoutine.Conflict -> RoutineVariantUiState.Conflict(resolved.lastValid)
        is ResolvedProjectRoutine.WithVariant -> {
            if (routine.variantConflict) {
                RoutineVariantUiState.Conflict(null)
            } else if (planMatchesResolvedVariant(plan, resolved.spec, routine.subroutines) ||
                (routine.isolatedStepId != null && routine.spec.steps == resolved.spec.steps)
            ) {
                RoutineVariantUiState.Active(isPrivateOnly = false)
            } else {
                RoutineVariantUiState.Outdated(resolved.spec)
            }
        }
        is ResolvedProjectRoutine.Base -> {
            if (routine.variantConflict) {
                RoutineVariantUiState.Conflict(null)
            } else if (planHasVariantSteps(plan, base)) {
                RoutineVariantUiState.Active(isPrivateOnly = true)
            } else {
                RoutineVariantUiState.Offer
            }
        }
    }
}

/** Prévia comparativa de ordem, custo e responsáveis, antes e depois da variante. */
data class RoutineVariantPreview(
    val beforeOrder: List<String>,
    val afterOrder: List<String>,
    val beforeCalls: Int,
    val afterCalls: Int,
    val beforeOwners: List<Pair<String, String>>,
    val afterOwners: List<Pair<String, String>>,
)

/** JSON canônico da rotina com chaves de mapas ordenadas, idêntico ao Rust. */
fun canonicalRoutineJson(spec: RoutineSpec): String = buildJsonObject {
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
                        put(
                            "inputs",
                            buildJsonObject {
                                step.inputs.keys.sorted().forEach { k -> put(k, step.inputs.getValue(k)) }
                            },
                        )
                        put(
                            "outputs",
                            buildJsonObject {
                                step.outputs.keys.sorted().forEach { k -> put(k, step.outputs.getValue(k).wireName) }
                            },
                        )
                        put("dependsOn", buildJsonArray { step.dependsOn.forEach { add(JsonPrimitive(it)) } })
                    },
                )
            }
        },
    )
    put(
        "inputs",
        buildJsonObject {
            spec.inputs.keys.sorted().forEach { k -> put(k, spec.inputs.getValue(k).wireName) }
        },
    )
    put(
        "budget",
        buildJsonObject {
            put("maxCalls", spec.budget.maxCalls)
            put("maxDepth", spec.budget.maxDepth)
        },
    )
}.toString()

/** 16 primeiros hex do SHA-256 do JSON canônico da rotina, reutilizando [skillDigest]. */
fun routineDigest(spec: RoutineSpec): String = skillDigest(canonicalRoutineJson(spec))

/** Oferta principal: insere "revisão de privacidade" antes da entrega (ou da etapa escolhida). */
fun privacyReviewVariant(
    base: RoutineSpec,
    project: String,
    beforeStepId: String = base.steps.lastOrNull()?.id.orEmpty(),
): RoutineVariant {
    val anchorIndex = base.steps.indexOfFirst { it.id == beforeStepId }
    val priorSteps = if (anchorIndex >= 0) base.steps.take(anchorIndex) else emptyList()
    val anchor = base.steps.getOrNull(anchorIndex)
    val inputs = linkedMapOf<String, String>()
    priorSteps.lastOrNull { "escopo" in it.outputs }?.let { inputs["escopo"] = "${it.id}.escopo" }
    priorSteps.lastOrNull { "plano" in it.outputs }?.let { inputs["plano"] = "${it.id}.plano" }
    if ("escopo" !in inputs && "pedido" in base.inputs) {
        inputs["escopo"] = "input.pedido"
    }
    val dependsOn = anchor?.dependsOn?.toList().orEmpty()
    val step = RoutineStep(
        id = PRIVACY_REVIEW_STEP_ID,
        skill = "revisar",
        inputs = inputs,
        outputs = linkedMapOf(
            "parecer" to RoutineValueType.Veredito,
            "pendencias" to RoutineValueType.Lista,
        ),
        dependsOn = dependsOn,
    )
    return RoutineVariant(
        routine = base.id,
        version = base.version,
        digest = routineDigest(base),
        project = project,
        insert = listOf(RoutineVariantInsertion(before = beforeStepId, step = step)),
    )
}

/** Valida e aplica uma variante de forma tudo-ou-nada sobre [base]. */
fun applyRoutineVariant(
    base: RoutineSpec,
    variant: RoutineVariant,
    subroutines: Map<String, RoutineSpec> = emptyMap(),
    maxCallsBudget: Int? = null,
): RoutineVariantApplication {
    val errors = mutableListOf<RoutineVariantError>()
    if (variant.project.isBlank()) errors += RoutineVariantError.EmptyProject
    if (variant.routine != base.id) {
        errors += RoutineVariantError.RoutineMismatch(expected = base.id, actual = variant.routine)
    }
    if (variant.insert.isEmpty()) errors += RoutineVariantError.EmptyInsertions

    val baseStepIds = base.steps.mapTo(HashSet()) { it.id }
    val seenAnchors = HashSet<String>()
    val seenNewIds = HashSet<String>()
    val byAnchor = LinkedHashMap<String, RoutineStep>()

    for (ins in variant.insert) {
        if (ins.before !in baseStepIds) {
            errors += RoutineVariantError.MissingAnchor(ins.before)
        } else if (!seenAnchors.add(ins.before)) {
            errors += RoutineVariantError.DuplicateAnchor(ins.before)
        }
        val step = ins.step
        val isReview = step.skill?.trim() == "revisar" && step.routine.isNullOrBlank()
        if (!isReview) {
            errors += RoutineVariantError.OnlyReviewAllowed(step.id)
        }
        if (RoutineValueType.Veredito !in step.outputs.values) {
            errors += RoutineVariantError.MissingVerdictOutput(step.id)
        }
        if (step.id.isBlank() || step.id in baseStepIds || !seenNewIds.add(step.id)) {
            errors += RoutineVariantError.DuplicateStepId(step.id)
        }
        if (ins.before in baseStepIds && ins.before !in byAnchor) {
            byAnchor[ins.before] = step
        }
    }

    if (errors.isNotEmpty()) return RoutineVariantApplication.Rejected(errors)

    // Preserva todas as etapas e aprovações obrigatórias da base; a âncora passa a esperar a revisão inserida.
    val newSteps = buildList(base.steps.size + byAnchor.size) {
        for (step in base.steps) {
            val inserted = byAnchor[step.id]
            if (inserted != null) {
                add(inserted)
                val deps = if (inserted.id in step.dependsOn) step.dependsOn else step.dependsOn + inserted.id
                add(step.copy(dependsOn = deps))
            } else {
                add(step)
            }
        }
    }

    val targetMaxCalls = maxCallsBudget ?: (base.budget.maxCalls + variant.insert.size)
    val composed = base.copy(
        steps = newSteps,
        budget = base.budget.copy(maxCalls = targetMaxCalls),
    )
    val compiled = compileRoutine(composed, subroutines, maxCallsLimit = targetMaxCalls)
    if (!compiled.isValid) {
        return RoutineVariantApplication.Rejected(compiled.errors.map { RoutineVariantError.RoutineInvalid(it) })
    }
    return RoutineVariantApplication.Applied(composed, compiled.totalCalls)
}

/** Recalcula uma variante salva frente à rotina base atual; conflito nunca move a revisão para o fim. */
fun resolveRoutineVariant(
    base: RoutineSpec,
    variant: RoutineVariant,
    currentProject: String?,
    subroutines: Map<String, RoutineSpec> = emptyMap(),
    maxCallsBudget: Int? = null,
): RoutineVariantResolution {
    if (currentProject.isNullOrBlank() || currentProject != variant.project) {
        return RoutineVariantResolution.NotForProject
    }
    val currentDigest = routineDigest(base)
    val baseChanged = currentDigest != variant.digest

    if (baseChanged) {
        val anchorErrors = mutableListOf<RoutineVariantError>()
        val baseById = base.steps.associateBy { it.id }
        val lastById = variant.lastValid?.steps?.associateBy { it.id }.orEmpty()
        for (ins in variant.insert) {
            val currentAnchor = baseById[ins.before]
            if (currentAnchor == null) {
                anchorErrors += RoutineVariantError.MissingAnchor(ins.before)
            } else {
                val previousAnchor = lastById[ins.before]
                if (previousAnchor != null) {
                    val normalizedPrevious = previousAnchor.copy(
                        dependsOn = previousAnchor.dependsOn.filterNot { it == ins.step.id },
                    )
                    if (normalizedPrevious != currentAnchor) {
                        anchorErrors += RoutineVariantError.AnchorChanged(ins.before)
                    }
                }
            }
        }
        if (anchorErrors.isNotEmpty()) {
            return RoutineVariantResolution.Conflict(variant, variant.lastValid, anchorErrors)
        }
    }

    return when (val applied = applyRoutineVariant(base, variant, subroutines, maxCallsBudget)) {
        is RoutineVariantApplication.Applied -> {
            val updated = variant.copy(
                version = base.version,
                digest = currentDigest,
                lastValid = applied.spec,
            )
            if (baseChanged) {
                RoutineVariantResolution.Reapplied(applied.spec, updated)
            } else {
                RoutineVariantResolution.Applied(applied.spec, updated)
            }
        }
        is RoutineVariantApplication.Rejected -> {
            RoutineVariantResolution.Conflict(variant, variant.lastValid, applied.errors)
        }
    }
}

/** Monta a prévia comparativa (ordem, custo e responsáveis) antes e depois da variante. */
fun previewRoutineVariant(
    base: RoutineSpec,
    variant: RoutineVariant,
    ownerOf: (String) -> String,
    subroutines: Map<String, RoutineSpec> = emptyMap(),
    maxCallsBudget: Int? = null,
): RoutineVariantPreview? {
    val beforeCompiled = compileRoutine(base, subroutines)
    if (!beforeCompiled.isValid) return null
    val applied = applyRoutineVariant(base, variant, subroutines, maxCallsBudget) as? RoutineVariantApplication.Applied
        ?: return null
    val afterCompiled = compileRoutine(applied.spec, subroutines, maxCallsLimit = applied.spec.budget.maxCalls)
    if (!afterCompiled.isValid) return null
    val beforeOrder = beforeCompiled.steps.map { it.stepId }
    val afterOrder = afterCompiled.steps.map { it.stepId }
    return RoutineVariantPreview(
        beforeOrder = beforeOrder,
        afterOrder = afterOrder,
        beforeCalls = beforeCompiled.totalCalls,
        afterCalls = afterCompiled.totalCalls,
        beforeOwners = beforeOrder.map { it to ownerOf(it) },
        afterOwners = afterOrder.map { it to ownerOf(it) },
    )
}

/** Codec JSON para variantes de rotina (S18), no mesmo contrato do Windows. */
object RoutineVariantCodec {
    fun encodeVariant(variant: RoutineVariant): JsonObject = buildJsonObject {
        put("routine", variant.routine)
        put("version", variant.version)
        put("digest", variant.digest)
        put("project", variant.project)
        put(
            "insert",
            buildJsonArray {
                variant.insert.forEach { ins ->
                    add(
                        buildJsonObject {
                            put("before", ins.before)
                            put("step", encodeStep(ins.step))
                        },
                    )
                }
            },
        )
        variant.lastValid?.let { put("lastValid", RoutineCodec.encodeSpec(it)) }
    }

    fun decodeVariant(obj: JsonObject): RoutineVariant {
        val version = (obj["version"] as? JsonPrimitive)?.also { require(!it.isString) }?.intOrNull ?: 1
        val insert = (obj.getValue("insert") as JsonArray).map { item ->
            val insObj = item as JsonObject
            RoutineVariantInsertion(
                before = insObj.str("before"),
                step = decodeStep(insObj.getValue("step") as JsonObject),
            )
        }
        val lastValid = (obj["lastValid"] as? JsonObject)?.let { RoutineCodec.decodeSpec(it) }
        return RoutineVariant(
            routine = obj.str("routine"),
            version = version,
            digest = obj.str("digest"),
            project = obj.str("project"),
            insert = insert,
            lastValid = lastValid,
        )
    }

    fun encodeFile(variants: List<RoutineVariant>): String = buildJsonObject {
        put("schema", ROUTINE_VARIANTS_SCHEMA_VERSION)
        put(
            "variants",
            buildJsonArray {
                variants.forEach { add(encodeVariant(it)) }
            },
        )
    }.toString()

    fun decodeFile(text: String): Decoded<List<RoutineVariant>> {
        val root = SessionCodec.parse(text) ?: return Decoded.Invalid
        return versioned(root, ROUTINE_VARIANTS_SCHEMA_VERSION) { obj ->
            val items = obj["variants"] as? JsonArray ?: throw IllegalArgumentException("variants ausente")
            items.map { decodeVariant(it as JsonObject) }
        }
    }

    private fun encodeStep(step: RoutineStep): JsonObject = buildJsonObject {
        put("id", step.id)
        step.skill?.let { put("skill", it) }
        step.routine?.let { put("routine", it) }
        put("inputs", buildJsonObject { step.inputs.forEach { (k, v) -> put(k, v) } })
        put("outputs", buildJsonObject { step.outputs.forEach { (k, v) -> put(k, v.wireName) } })
        put("dependsOn", buildJsonArray { step.dependsOn.forEach { add(JsonPrimitive(it)) } })
    }

    private fun decodeStep(sObj: JsonObject): RoutineStep {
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
        return RoutineStep(
            id = sObj.str("id"),
            skill = (sObj["skill"] as? JsonPrimitive)?.takeIf { it.isString }?.content,
            routine = (sObj["routine"] as? JsonPrimitive)?.takeIf { it.isString }?.content,
            inputs = stepInputs,
            outputs = stepOutputs,
            dependsOn = deps,
        )
    }
}

/** Arquivo próprio de variantes de rotina, separado das rotinas e das execuções. */
class RoutineVariantStore(private val file: File) {
    fun loadResult(): VariantLoadResult {
        if (!file.exists()) return VariantLoadResult.Loaded(emptyList())
        if (!file.isFile) return VariantLoadResult.Unreadable
        return try {
            when (val decoded = RoutineVariantCodec.decodeFile(file.readText())) {
                is Decoded.Ok -> VariantLoadResult.Loaded(decoded.value)
                else -> VariantLoadResult.Unreadable
            }
        } catch (_: IOException) {
            VariantLoadResult.Unreadable
        }
    }

    fun load(): List<RoutineVariant> = (loadResult() as? VariantLoadResult.Loaded)?.variants.orEmpty()

    fun save(variants: List<RoutineVariant>): Boolean {
        if (file.exists() && loadResult() is VariantLoadResult.Unreadable) {
            return false
        }
        return try {
            file.parentFile?.mkdirs()
            writeFileAtomically(file, RoutineVariantCodec.encodeFile(variants).toByteArray(Charsets.UTF_8))
            true
        } catch (_: IOException) {
            false
        }
    }
}
