package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.flag
import io.github.playertwo1.promptlens.agent.history.long
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.strOrNull
import io.github.playertwo1.promptlens.agent.history.versioned
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

/** Versão do contrato JSON de plano do enxame, compartilhado pelas fixtures. */
const val SWARM_PLAN_SCHEMA_VERSION = 1

/** Versão do contrato JSON de execução persistida do enxame. */
const val SWARM_RUN_SCHEMA_VERSION = 1

/** Modo de orquestração do enxame. Cada modo define uma sequência distinta de chamadas. */
enum class SwarmMode(val wireName: String) {
    Parallel("parallel"),
    Boost("boost"),
    Teamwork("teamwork"),
    Debate("debate"),
    ;

    companion object {
        fun fromWire(value: String): SwarmMode? = entries.firstOrNull { it.wireName == value }
    }
}

/** Papel desempenhado por uma tarefa dentro do enxame. */
enum class SwarmRole(val wireName: String) {
    Worker("worker"),
    Integrator("integrator"),
    Verifier("verifier"),
    Candidate("candidate"),
    Challenger("challenger"),
    Executor("executor"),
    Reviewer("reviewer"),
    Debater("debater"),
    Critic("critic"),
    Arbiter("arbiter"),
    ;

    companion object {
        fun fromWire(value: String): SwarmRole? = entries.firstOrNull { it.wireName == value }
    }
}

/** Limites de orçamento e concorrência de um plano do enxame. */
data class SwarmBudget(
    val maxCalls: Int,
    val maxConcurrency: Int,
    val maxIterations: Int,
)

/** Especificação de uma tarefa no plano do enxame. */
data class SwarmTaskSpec(
    val id: String,
    val title: String,
    val role: SwarmRole,
    val instructions: String = "",
    val account: AccountRef,
    val modelId: String,
    val dependsOn: List<String> = emptyList(),
    val effort: String? = null,
    /** Nomes para a tela; quem vale no envio é [account] e [modelId]. */
    val modelName: String = "",
    val accountName: String = "",
)

/**
 * Material que acompanha todas as chamadas, já mascarado. [id] é o do anexo: se ele nasceu de uma fonte
 * remota, o acesso é conferido antes de cada chamada. Texto vazio é material retirado depois da revogação.
 */
data class SwarmContext(val id: String, val name: String, val text: String) {
    override fun toString(): String = "SwarmContext(id=$id, chars=${text.length})"
}

/** Plano versionado e editável de execução do enxame. */
data class SwarmPlan(
    val id: String,
    val version: Int,
    val mode: SwarmMode,
    val goal: String,
    val criteria: List<String> = emptyList(),
    val budget: SwarmBudget,
    val tasks: List<SwarmTaskSpec>,
    val context: List<SwarmContext> = emptyList(),
    val projectName: String? = null,
    /** Identidade do projeto de origem; execução guardada antes dele só tem o nome. */
    val projectId: String? = null,
    /** Rotina compilada neste plano (S17); omitida no JSON quando ausente. */
    val routine: SwarmRoutine? = null,
)

/** Projeto aberto agora. */
data class SwarmProject(val id: String, val name: String)

/** A execução só continua no projeto em que nasceu. Plano sem projeto continua em qualquer um. */
fun SwarmPlan.belongsTo(open: SwarmProject?): Boolean = when {
    projectId != null -> open?.id == projectId
    projectName != null -> open?.name == projectName
    else -> true
}

/** Erros estruturais detectados antes de reservar cota ou iniciar a execução. */
sealed interface PlanValidationError {
    data object EmptyId : PlanValidationError
    data object InvalidVersion : PlanValidationError
    data object EmptyGoal : PlanValidationError
    data object EmptyTasks : PlanValidationError
    data class InvalidBudgetLimit(val field: String, val value: Int) : PlanValidationError
    data class EmptyTaskId(val index: Int) : PlanValidationError
    data class DuplicateTaskId(val taskId: String) : PlanValidationError
    data class MissingDependency(val taskId: String, val dependencyId: String) : PlanValidationError
    data class SelfDependency(val taskId: String) : PlanValidationError
    data class DependencyCycle(val cycle: List<String>) : PlanValidationError
    data class TeamworkSameRole(val milestoneId: String, val reviewerId: String, val role: SwarmRole) : PlanValidationError
    data class TeamworkMissingReviewer(val milestoneId: String) : PlanValidationError
    data class RoutineInvalid(val error: RoutineValidationError) : PlanValidationError
}

/** Valida integridade estrutural, limites, dependências, ciclos e papéis do plano. */
fun validatePlan(plan: SwarmPlan): List<PlanValidationError> {
    val errors = mutableListOf<PlanValidationError>()
    if (plan.id.isBlank()) errors += PlanValidationError.EmptyId
    if (plan.version < 1) errors += PlanValidationError.InvalidVersion
    if (plan.goal.isBlank()) errors += PlanValidationError.EmptyGoal

    val routineErrors = plan.routine?.let { routine ->
        buildList {
            if (routine.variantConflict && routine.isolatedStepId == null) add(RoutineValidationError.VariantConflict)
            addAll(
                compileRoutine(
                    spec = routine.spec,
                    subroutines = routine.subroutines,
                    maxCallsLimit = plan.budget.maxCalls,
                    isolatedStepId = routine.isolatedStepId,
                    inputValues = routine.inputValues,
                ).errors,
            )
        }
    }.orEmpty()
    routineErrors.forEach { errors += PlanValidationError.RoutineInvalid(it) }

    if (plan.tasks.isEmpty() && routineErrors.isEmpty()) errors += PlanValidationError.EmptyTasks

    if (plan.budget.maxCalls < 1) errors += PlanValidationError.InvalidBudgetLimit("maxCalls", plan.budget.maxCalls)
    if (plan.budget.maxConcurrency < 1) errors += PlanValidationError.InvalidBudgetLimit("maxConcurrency", plan.budget.maxConcurrency)
    if (plan.budget.maxIterations < 1) errors += PlanValidationError.InvalidBudgetLimit("maxIterations", plan.budget.maxIterations)

    val seenIds = mutableSetOf<String>()
    val byId = linkedMapOf<String, SwarmTaskSpec>()
    plan.tasks.forEachIndexed { index, task ->
        if (task.id.isBlank()) {
            errors += PlanValidationError.EmptyTaskId(index)
        } else if (!seenIds.add(task.id)) {
            errors += PlanValidationError.DuplicateTaskId(task.id)
        } else {
            byId[task.id] = task
        }
    }

    for (task in plan.tasks) {
        if (task.id.isBlank()) continue
        for (dep in task.dependsOn) {
            when {
                dep == task.id -> errors += PlanValidationError.SelfDependency(task.id)
                dep !in byId -> errors += PlanValidationError.MissingDependency(task.id, dep)
            }
        }
    }

    // Detecção de ciclos por busca em profundidade com três cores (0 = novo, 1 = em visita, 2 = fechado).
    val color = mutableMapOf<String, Int>()
    val stack = mutableListOf<String>()
    val reportedCycles = mutableSetOf<Set<String>>()

    fun dfs(id: String) {
        color[id] = 1
        stack += id
        val task = byId[id]
        if (task != null) {
            for (dep in task.dependsOn) {
                if (dep == id || dep !in byId) continue
                when (color[dep] ?: 0) {
                    1 -> {
                        val start = stack.indexOf(dep)
                        if (start >= 0) {
                            val cycle = stack.subList(start, stack.size) + dep
                            if (reportedCycles.add(cycle.toSet())) {
                                errors += PlanValidationError.DependencyCycle(cycle)
                            }
                        }
                    }
                    0 -> dfs(dep)
                }
            }
        }
        stack.removeAt(stack.lastIndex)
        color[id] = 2
    }

    for (id in byId.keys) {
        if ((color[id] ?: 0) == 0) dfs(id)
    }

    if (plan.mode == SwarmMode.Teamwork && plan.tasks.isNotEmpty()) {
        validateTeamworkRoles(plan, errors)
    }

    return errors
}

private fun validateTeamworkRoles(plan: SwarmPlan, errors: MutableList<PlanValidationError>) {
    val sharedReviewer = plan.tasks.firstOrNull { it.role == SwarmRole.Reviewer || it.role == SwarmRole.Verifier }
    val executors = plan.tasks.filter { it.role == SwarmRole.Executor || it.role == SwarmRole.Worker }
    val milestones = if (executors.isNotEmpty()) executors else listOf(plan.tasks.first())

    for (milestone in milestones) {
        val dedicated = plan.tasks.firstOrNull { candidate ->
            candidate.id != milestone.id &&
                milestone.id in candidate.dependsOn &&
                (candidate.role == SwarmRole.Reviewer || candidate.role == SwarmRole.Verifier)
        }
        val reviewer = dedicated ?: sharedReviewer
        if (reviewer == null) {
            // Verifica se algum dependente tem o mesmo papel do executor (ex.: executor revisando executor).
            val sameRoleDependent = plan.tasks.firstOrNull { candidate ->
                candidate.id != milestone.id && milestone.id in candidate.dependsOn && candidate.role == milestone.role
            }
            if (sameRoleDependent != null) {
                errors += PlanValidationError.TeamworkSameRole(milestone.id, sameRoleDependent.id, milestone.role)
            } else {
                errors += PlanValidationError.TeamworkMissingReviewer(milestone.id)
            }
        } else if (reviewer.role == milestone.role) {
            errors += PlanValidationError.TeamworkSameRole(milestone.id, reviewer.id, milestone.role)
        }
    }
}

/** Codec JSON versionado para planos e execuções do enxame. */
object SwarmCodec {
    fun encodePlan(plan: SwarmPlan): String = encodePlanObject(plan).toString()

    fun encodePlanObject(plan: SwarmPlan): JsonObject = buildJsonObject {
        put("schema", SWARM_PLAN_SCHEMA_VERSION)
        put("id", plan.id)
        put("version", plan.version)
        put("mode", plan.mode.wireName)
        put("goal", plan.goal)
        if (plan.criteria.isNotEmpty()) {
            put("criteria", buildJsonArray { plan.criteria.forEach { add(JsonPrimitive(it)) } })
        }
        put(
            "budget",
            buildJsonObject {
                put("maxCalls", plan.budget.maxCalls)
                put("maxConcurrency", plan.budget.maxConcurrency)
                put("maxIterations", plan.budget.maxIterations)
            },
        )
        put(
            "tasks",
            buildJsonArray {
                plan.tasks.forEach { task ->
                    add(
                        buildJsonObject {
                            put("id", task.id)
                            put("title", task.title)
                            put("role", task.role.wireName)
                            if (task.instructions.isNotEmpty()) put("instructions", task.instructions)
                            put("account", SessionCodec.encodeAccount(task.account))
                            put("modelId", task.modelId)
                            put("dependsOn", buildJsonArray { task.dependsOn.forEach { add(JsonPrimitive(it)) } })
                            task.effort?.let { put("effort", it) }
                            if (task.modelName.isNotEmpty()) put("modelName", task.modelName)
                            if (task.accountName.isNotEmpty()) put("accountName", task.accountName)
                        },
                    )
                }
            },
        )
        if (plan.context.isNotEmpty()) {
            put(
                "context",
                buildJsonArray {
                    plan.context.forEach { item ->
                        add(
                            buildJsonObject {
                                put("id", item.id)
                                put("name", item.name)
                                put("text", item.text)
                            },
                        )
                    }
                },
            )
        }
        plan.projectName?.let { put("projectName", it) }
        plan.projectId?.let { put("projectId", it) }
        plan.routine?.let { put("routine", RoutineCodec.encodeSwarmRoutine(it)) }
    }

    fun decodePlan(text: String): Decoded<SwarmPlan> {
        val root = SessionCodec.parse(text) ?: return Decoded.Invalid
        return decodePlan(root)
    }

    fun decodePlan(root: JsonObject): Decoded<SwarmPlan> = versioned(root, SWARM_PLAN_SCHEMA_VERSION) { obj ->
        val plan = decodePlanUnchecked(obj)
        require(validatePlan(plan).isEmpty()) { "plano inválido" }
        plan
    }

    private fun decodePlanUnchecked(obj: JsonObject): SwarmPlan {
        val mode = SwarmMode.fromWire(obj.str("mode"))
            ?: throw IllegalArgumentException("modo desconhecido")
        val budgetObj = obj.getValue("budget") as JsonObject
        val budget = SwarmBudget(
            maxCalls = budgetObj.intExact("maxCalls"),
            maxConcurrency = budgetObj.intExact("maxConcurrency"),
            maxIterations = budgetObj.intExact("maxIterations"),
        )
        val criteria = (obj["criteria"] as? JsonArray).orEmpty().map { item ->
            (item as JsonPrimitive).also { require(it.isString) }.content
        }
        val tasks = (obj.getValue("tasks") as JsonArray).map { item ->
            val taskObj = item as JsonObject
            val role = SwarmRole.fromWire(taskObj.str("role"))
                ?: throw IllegalArgumentException("papel desconhecido")
            val dependsOn = (taskObj["dependsOn"] as? JsonArray).orEmpty().map { dep ->
                (dep as JsonPrimitive).also { require(it.isString) }.content
            }
            SwarmTaskSpec(
                id = taskObj.str("id"),
                title = taskObj.str("title"),
                role = role,
                instructions = taskObj.strOrNull("instructions") ?: "",
                account = SessionCodec.decodeAccount(taskObj.getValue("account") as JsonObject),
                modelId = taskObj.str("modelId"),
                dependsOn = dependsOn,
                effort = taskObj.strOrNull("effort"),
                modelName = taskObj.strOrNull("modelName") ?: "",
                accountName = taskObj.strOrNull("accountName") ?: "",
            )
        }
        return SwarmPlan(
            id = obj.str("id"),
            version = obj.intExact("version"),
            mode = mode,
            goal = obj.str("goal"),
            criteria = criteria,
            budget = budget,
            tasks = tasks,
            context = (obj["context"] as? JsonArray).orEmpty().map { item ->
                val entry = item as JsonObject
                SwarmContext(entry.str("id"), entry.str("name"), entry.str("text"))
            },
            projectName = obj.strOrNull("projectName"),
            projectId = obj.strOrNull("projectId"),
            routine = (obj["routine"] as? JsonObject)?.let { RoutineCodec.decodeSwarmRoutine(it) },
        )
    }

    fun encodeRun(run: SwarmRun): String = buildJsonObject {
        put("schema", SWARM_RUN_SCHEMA_VERSION)
        put("id", run.id)
        put("plan", encodePlanObject(run.plan))
        put("status", run.status.wireName)
        run.outcome?.let { put("outcome", it.wireName) }
        put("paused", run.paused)
        put("callsSpent", run.callsSpent)
        put("iterationsUsed", run.iterationsUsed)
        put("createdAt", run.createdAt)
        put("updatedAt", run.updatedAt)
        run.finalSummary?.let { put("finalSummary", it) }
        run.pendingQuestion?.let { put("pendingQuestion", it) }
        if (run.minorityArguments.isNotEmpty()) {
            put("minorityArguments", buildJsonArray { run.minorityArguments.forEach { add(JsonPrimitive(it)) } })
        }
        if (run.ownerAnswers.isNotEmpty()) {
            put("ownerAnswers", buildJsonArray { run.ownerAnswers.forEach { add(JsonPrimitive(it)) } })
        }
        put(
            "tasks",
            buildJsonArray {
                run.tasks.values.forEach { ts ->
                    add(
                        buildJsonObject {
                            put("taskId", ts.taskId)
                            put("status", ts.status.wireName)
                            ts.latestArtifactId?.let { put("latestArtifactId", it) }
                            put("latestArtifactVersion", ts.latestArtifactVersion)
                            val settled = ts.partialText.dropLastWhile { !it.isWhitespace() }
                            if (settled.isNotEmpty()) put("partialText", settled)
                            ts.lastFailure?.let { put("lastFailure", it) }
                            put(
                                "attempts",
                                buildJsonArray {
                                    ts.attempts.forEach { att ->
                                        add(
                                            buildJsonObject {
                                                put("attemptId", att.attemptId)
                                                put("requestId", att.requestId)
                                                put("taskId", att.taskId)
                                                put("number", att.number)
                                                put("status", att.status.wireName)
                                                put("startedAt", att.startedAt)
                                                att.finishedAt?.let { put("finishedAt", it) }
                                                att.failure?.let { put("failure", it) }
                                                att.artifactId?.let { put("artifactId", it) }
                                                att.artifactVersion?.let { put("artifactVersion", it) }
                                            },
                                        )
                                    }
                                },
                            )
                        },
                    )
                }
            },
        )
        put(
            "artifacts",
            buildJsonArray {
                run.artifacts.forEach { art ->
                    add(
                        buildJsonObject {
                            put("id", art.id)
                            put("version", art.version)
                            put("taskId", art.taskId)
                            put("authorRole", art.authorRole.wireName)
                            put("account", SessionCodec.encodeAccount(art.account))
                            put("modelId", art.modelId)
                            put("content", art.content)
                            put("createdAt", art.createdAt)
                            put("invalidated", art.invalidated)
                            if (art.step.isNotEmpty()) put("step", art.step)
                            put(
                                "inputRefs",
                                buildJsonArray {
                                    art.inputRefs.forEach { ref ->
                                        add(
                                            buildJsonObject {
                                                put("artifactId", ref.artifactId)
                                                put("version", ref.version)
                                            },
                                        )
                                    }
                                },
                            )
                        },
                    )
                }
            },
        )
        put(
            "reviews",
            buildJsonArray {
                run.reviews.forEach { rev ->
                    add(
                        buildJsonObject {
                            put("id", rev.id)
                            put("taskId", rev.taskId)
                            put("reviewerRole", rev.reviewerRole.wireName)
                            put("account", SessionCodec.encodeAccount(rev.account))
                            put("modelId", rev.modelId)
                            put("targetArtifactId", rev.targetArtifactId)
                            put("targetArtifactVersion", rev.targetArtifactVersion)
                            put("verdict", rev.verdict.wireName)
                            put("objections", buildJsonArray { rev.objections.forEach { add(JsonPrimitive(it)) } })
                            rev.question?.let { put("question", it) }
                            put("minority", buildJsonArray { rev.minority.forEach { add(JsonPrimitive(it)) } })
                            put("rawText", rev.rawText)
                            put("createdAt", rev.createdAt)
                            put("invalidated", rev.invalidated)
                        },
                    )
                }
            },
        )
        put(
            "objections",
            buildJsonArray {
                run.objections.forEach { obj ->
                    add(
                        buildJsonObject {
                            put("id", obj.id)
                            put("taskId", obj.taskId)
                            put("reviewerRole", obj.reviewerRole.wireName)
                            put("targetArtifactId", obj.targetArtifactId)
                            put("targetArtifactVersion", obj.targetArtifactVersion)
                            put("message", obj.message)
                            put("resolved", obj.resolved)
                            put("invalidated", obj.invalidated)
                        },
                    )
                }
            },
        )
    }.toString()

    fun decodeRun(text: String): Decoded<SwarmRun> {
        val root = SessionCodec.parse(text) ?: return Decoded.Invalid
        return decodeRun(root)
    }

    /**
     * Ao desserializar, qualquer estado `Running` vira `Interrupted` para garantir que nada
     * seja reenviado automaticamente após morte de processo.
     */
    fun decodeRun(root: JsonObject): Decoded<SwarmRun> = versioned(root, SWARM_RUN_SCHEMA_VERSION) { obj ->
        val planDecoded = decodePlan(obj.getValue("plan") as JsonObject)
        val plan = (planDecoded as? Decoded.Ok)?.value
            ?: throw IllegalArgumentException("plano da execução inválido")

        val rawRunStatus = SwarmTaskStatus.fromWire(obj.str("status"))
            ?: throw IllegalArgumentException("status desconhecido")
        val wasRunning = rawRunStatus == SwarmTaskStatus.Running
        val runStatus = if (wasRunning) SwarmTaskStatus.Interrupted else rawRunStatus

        val rawOutcome = obj.strOrNull("outcome")?.let {
            SwarmOutcome.fromWire(it) ?: throw IllegalArgumentException("resultado desconhecido")
        }
        val outcome = if (wasRunning && rawOutcome == null) SwarmOutcome.Interrupted else rawOutcome

        val taskMap = linkedMapOf<String, SwarmTaskState>()
        (obj["tasks"] as? JsonArray).orEmpty().forEach { item ->
            val tsObj = item as JsonObject
            val tsStatus = restoredCallStatus(
                SwarmTaskStatus.fromWire(tsObj.str("status"))
                    ?: throw IllegalArgumentException("status de tarefa desconhecido"),
            )
            val attempts = (tsObj["attempts"] as? JsonArray).orEmpty().map { attItem ->
                val attObj = attItem as JsonObject
                val attStatus = restoredCallStatus(
                    SwarmTaskStatus.fromWire(attObj.str("status"))
                        ?: throw IllegalArgumentException("status de tentativa desconhecido"),
                )
                SwarmAttempt(
                    attemptId = attObj.str("attemptId"),
                    requestId = attObj.str("requestId"),
                    taskId = attObj.str("taskId"),
                    number = attObj.intExact("number"),
                    status = attStatus,
                    startedAt = attObj.long("startedAt"),
                    finishedAt = (attObj["finishedAt"] as? JsonPrimitive)?.longOrNull,
                    failure = attObj.strOrNull("failure"),
                    artifactId = attObj.strOrNull("artifactId"),
                    artifactVersion = (attObj["artifactVersion"] as? JsonPrimitive)?.intOrNull,
                )
            }
            val taskId = tsObj.str("taskId")
            taskMap[taskId] = SwarmTaskState(
                taskId = taskId,
                status = tsStatus,
                attempts = attempts,
                latestArtifactId = tsObj.strOrNull("latestArtifactId"),
                latestArtifactVersion = (tsObj["latestArtifactVersion"] as? JsonPrimitive)?.intOrNull ?: 0,
                partialText = tsObj.strOrNull("partialText") ?: "",
                lastFailure = tsObj.strOrNull("lastFailure"),
            )
        }

        val artifacts = (obj["artifacts"] as? JsonArray).orEmpty().map { item ->
            val artObj = item as JsonObject
            val refs = (artObj["inputRefs"] as? JsonArray).orEmpty().map { refItem ->
                val refObj = refItem as JsonObject
                ArtifactRef(refObj.str("artifactId"), refObj.intExact("version"))
            }
            SwarmArtifact(
                id = artObj.str("id"),
                version = artObj.intExact("version"),
                taskId = artObj.str("taskId"),
                authorRole = SwarmRole.fromWire(artObj.str("authorRole"))
                    ?: throw IllegalArgumentException("papel do autor desconhecido"),
                account = SessionCodec.decodeAccount(artObj.getValue("account") as JsonObject),
                modelId = artObj.str("modelId"),
                content = artObj.str("content"),
                inputRefs = refs,
                createdAt = artObj.long("createdAt"),
                invalidated = artObj.flag("invalidated"),
                step = artObj.strOrNull("step") ?: "",
            )
        }

        val reviews = (obj["reviews"] as? JsonArray).orEmpty().map { item ->
            val revObj = item as JsonObject
            SwarmReview(
                id = revObj.str("id"),
                taskId = revObj.str("taskId"),
                reviewerRole = SwarmRole.fromWire(revObj.str("reviewerRole"))
                    ?: throw IllegalArgumentException("papel do revisor desconhecido"),
                account = SessionCodec.decodeAccount(revObj.getValue("account") as JsonObject),
                modelId = revObj.str("modelId"),
                targetArtifactId = revObj.str("targetArtifactId"),
                targetArtifactVersion = revObj.intExact("targetArtifactVersion"),
                verdict = Verdict.fromWire(revObj.str("verdict"))
                    ?: throw IllegalArgumentException("veredito desconhecido"),
                objections = (revObj["objections"] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content },
                question = revObj.strOrNull("question"),
                minority = (revObj["minority"] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content },
                rawText = revObj.strOrNull("rawText") ?: "",
                createdAt = revObj.long("createdAt"),
                invalidated = revObj.flag("invalidated"),
            )
        }

        val objections = (obj["objections"] as? JsonArray).orEmpty().map { item ->
            val oObj = item as JsonObject
            SwarmObjection(
                id = oObj.str("id"),
                taskId = oObj.str("taskId"),
                reviewerRole = SwarmRole.fromWire(oObj.str("reviewerRole"))
                    ?: throw IllegalArgumentException("papel da objeção desconhecido"),
                targetArtifactId = oObj.str("targetArtifactId"),
                targetArtifactVersion = oObj.intExact("targetArtifactVersion"),
                message = oObj.str("message"),
                resolved = oObj.flag("resolved"),
                invalidated = oObj.flag("invalidated"),
            )
        }

        val minorityArguments = (obj["minorityArguments"] as? JsonArray).orEmpty()
            .map { (it as JsonPrimitive).content }

        SwarmRun(
            id = obj.str("id"),
            plan = plan,
            status = runStatus,
            outcome = outcome,
            paused = obj.flag("paused"),
            callsSpent = (obj["callsSpent"] as? JsonPrimitive)?.intOrNull ?: 0,
            iterationsUsed = (obj["iterationsUsed"] as? JsonPrimitive)?.intOrNull ?: 0,
            tasks = taskMap,
            artifacts = artifacts,
            reviews = reviews,
            objections = objections,
            finalSummary = obj.strOrNull("finalSummary"),
            pendingQuestion = obj.strOrNull("pendingQuestion"),
            minorityArguments = minorityArguments,
            ownerAnswers = (obj["ownerAnswers"] as? JsonArray).orEmpty().map { (it as JsonPrimitive).content },
            createdAt = obj.long("createdAt"),
            updatedAt = obj.long("updatedAt"),
        )
    }

    /** O processo morreu com a chamada em curso: ela pode ter terminado e sido cobrada. Só repete a pedido. */
    private fun restoredCallStatus(status: SwarmTaskStatus): SwarmTaskStatus = if (status == SwarmTaskStatus.Running) SwarmTaskStatus.Uncertain else status

    private fun normalizeRestoredStatus(status: SwarmTaskStatus): SwarmTaskStatus = if (status == SwarmTaskStatus.Running) SwarmTaskStatus.Interrupted else status

    private fun JsonObject.intExact(key: String): Int {
        val primitive = getValue(key) as JsonPrimitive
        require(!primitive.isString) { "campo $key não é inteiro" }
        return requireNotNull(primitive.intOrNull) { "campo $key não é inteiro" }
    }
}
