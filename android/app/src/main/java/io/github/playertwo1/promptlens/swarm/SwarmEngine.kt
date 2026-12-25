package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.firstOrNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.sync.withPermit
import kotlinx.serialization.json.JsonPrimitive

/**
 * Motor puro de execução do enxame. Controla cota, concorrência, persistência antes de envio,
 * isolamento de falhas por dependência, invalidação de artefatos e os quatro modos distintos.
 *
 * Todas as transições de estado são serializadas por [stateLock], permitindo que [scope] rode em
 * um dispatcher de fundo enquanto comandos da interface (`pause`, `resume`, `dropContext`, etc.)
 * chegam da thread principal sem corrida. [persist] troca de thread por conta própria.
 */
class SwarmEngine(
    private val send: (AgentRequest) -> Flow<AgentEvent>,
    private val scope: CoroutineScope,
    private val ids: () -> String,
    private val clock: () -> Long,
    private val persist: suspend (SwarmRun) -> Boolean,
    private val redact: (String) -> String = { it },
    /** Conferido depois de reservar e antes da rede. Devolve o motivo do bloqueio ou nulo para seguir. */
    private val blocked: suspend (SwarmTaskSpec, List<SwarmContext>) -> String? = { _, _ -> null },
    initialRun: SwarmRun? = null,
    /** Falso quando o projeto aberto não é o da execução: nada recomeça. */
    private val canContinue: (SwarmPlan) -> Boolean = { true },
) {
    private val _state = MutableStateFlow(initialRun)
    val state: StateFlow<SwarmRun?> = _state.asStateFlow()

    private val stateLock = Any()
    private var epoch = 0L
    private var orchestratorJob: Job? = null
    private val activeAttempts = mutableSetOf<String>()

    /** Tentativas que já gastaram cota mas ainda não chegaram à rede. */
    private val unsent = mutableSetOf<String>()
    private val saveLock = Mutex()
    private var concurrencyGate: Semaphore? = null

    /** Grava sempre o estado mais novo; a fila impede que uma gravação atrasada desfaça outra. */
    private suspend fun save(): Boolean = saveLock.withLock { _state.value?.let { persist(it) } ?: false }

    /** Restaura um estado desserializado sem reenviar nada automaticamente. */
    fun restore(run: SwarmRun) {
        val toCancel = synchronized(stateLock) {
            epoch += 1
            val prev = orchestratorJob
            orchestratorJob = null
            activeAttempts.clear()
            unsent.clear()
            concurrencyGate = Semaphore(run.plan.budget.maxConcurrency)
            _state.value = run
            prev
        }
        toCancel?.cancel()
    }

    /** Valida o plano e inicia a execução do enxame. Devolve false se o plano for inválido. */
    fun start(plan: SwarmPlan): Boolean {
        if (validatePlan(plan).isNotEmpty()) return false
        val now = clock()
        val initialTasks = plan.tasks.associate { it.id to SwarmTaskState(taskId = it.id) }
        val run = SwarmRun(
            id = ids(),
            plan = plan,
            status = SwarmTaskStatus.Running,
            outcome = null,
            paused = false,
            callsSpent = 0,
            iterationsUsed = 0,
            tasks = initialTasks,
            createdAt = now,
            updatedAt = now,
        )
        val (toCancel, nextEpoch) = synchronized(stateLock) {
            epoch += 1
            val prev = orchestratorJob
            orchestratorJob = null
            activeAttempts.clear()
            unsent.clear()
            concurrencyGate = Semaphore(plan.budget.maxConcurrency)
            _state.value = run
            prev to epoch
        }
        toCancel?.cancel()
        launchOrchestrator(nextEpoch)
        return true
    }

    /** Pausa a execução; interrompe chamadas ativas sem perder artefatos concluídos. */
    fun pause() {
        val toCancel = synchronized(stateLock) {
            val current = _state.value ?: return
            if (current.status != SwarmTaskStatus.Running) return
            val notSent = unsent.toSet()
            epoch += 1
            val prev = orchestratorJob
            orchestratorJob = null
            activeAttempts.clear()
            unsent.clear()

            val updated = markActiveAs(current, notSent, SwarmTaskStatus.Interrupted, paused = true, outcome = SwarmOutcome.Interrupted)
            _state.value = updated
            prev
        }
        toCancel?.cancel()
        scope.launch { save() }
    }

    /** Retoma uma execução pausada ou interrompida sem refazer tarefas concluídas válidas. */
    fun resume(): Boolean {
        val nextEpoch = synchronized(stateLock) {
            val current = _state.value ?: return false
            // Falha e resultado incerto pedem escolha do ramo (retry); aqui só volta o que foi parado.
            if (current.status != SwarmTaskStatus.Interrupted && current.status != SwarmTaskStatus.Cancelled) return false
            if (!canContinue(current.plan)) return false

            val resumedTasks = current.tasks.mapValues { (_, ts) ->
                if (ts.status in STOPPED) {
                    ts.copy(status = SwarmTaskStatus.Pending)
                } else {
                    ts
                }
            }
            val updated = current.copy(
                status = SwarmTaskStatus.Running,
                outcome = null,
                paused = false,
                tasks = resumedTasks,
                updatedAt = clock(),
            )
            epoch += 1
            concurrencyGate = Semaphore(current.plan.budget.maxConcurrency)
            _state.value = updated
            epoch
        }
        launchOrchestrator(nextEpoch)
        return true
    }

    /** Cancela a execução imediatamente; eventos tardios de tentativas canceladas são ignorados. */
    fun cancel() {
        val toCancel = synchronized(stateLock) {
            val current = _state.value ?: return
            // Execução já encerrada não tem o que cancelar; marcar aqui apagaria o resultado dela.
            if (current.status != SwarmTaskStatus.Running && current.status != SwarmTaskStatus.Interrupted) return
            val notSent = unsent.toSet()
            epoch += 1
            val prev = orchestratorJob
            orchestratorJob = null
            activeAttempts.clear()
            unsent.clear()

            val updated = markActiveAs(current, notSent, SwarmTaskStatus.Cancelled, paused = false, outcome = SwarmOutcome.Interrupted)
            _state.value = updated
            prev
        }
        toCancel?.cancel()
        scope.launch { save() }
    }

    /**
     * Repete apenas [taskId] e seu ramo dependente bloqueado, sem refazer tarefas concluídas válidas.
     * Devolve false se a tarefa não existir ou já estiver concluída com artefato válido.
     */
    fun retry(taskId: String): Boolean {
        val nextEpoch = synchronized(stateLock) {
            val current = _state.value ?: return false
            if (current.status == SwarmTaskStatus.Running || !canContinue(current.plan)) return false
            val plan = current.plan
            if (plan.tasks.none { it.id == taskId }) return false
            val targetState = current.tasks[taskId] ?: return false

            val hasValidArtifact = targetState.latestArtifactId?.let { current.latestValidArtifact(it) != null } ?: false
            if (targetState.status == SwarmTaskStatus.Completed && hasValidArtifact) {
                return false
            }

            val descendants = findDescendants(plan, taskId)
            // Outro ramo parado continua segurando o que depende dele, até a pessoa repetir esse ramo também.
            val held = current.tasks.values
                .filter { it.taskId != taskId && it.taskId !in descendants && it.status in NEEDS_RETRY }
                .flatMap { findDescendants(plan, it.taskId) }.toSet()

            val updatedTasks = current.tasks.mapValues { (id, ts) ->
                when {
                    id == taskId || (id in descendants && id !in held && ts.status in RETRY_WITH_PARENT) ->
                        ts.copy(status = SwarmTaskStatus.Pending, lastFailure = null, partialText = "")
                    // Repetir também retoma o que a pausa tinha parado; senão ficaria sem saída.
                    ts.status in STOPPED && id !in held -> ts.copy(status = SwarmTaskStatus.Pending)
                    else -> ts
                }
            }

            // A equipe padrão nasce com o limite justo: a repetição pedida cresce o teto só o que falta.
            val calls = maxOf(plan.budget.maxCalls, current.callsSpent + callsToRetry(current, updatedTasks))
            val updated = current.copy(
                plan = plan.copy(budget = plan.budget.copy(maxCalls = calls)),
                status = SwarmTaskStatus.Running,
                outcome = null,
                paused = false,
                tasks = updatedTasks,
                updatedAt = clock(),
            )
            epoch += 1
            concurrencyGate = Semaphore(plan.budget.maxConcurrency)
            _state.value = updated
            epoch
        }
        launchOrchestrator(nextEpoch)
        return true
    }

    private fun callsToRetry(run: SwarmRun, tasks: Map<String, SwarmTaskState>): Int {
        val plan = run.plan
        val pending = plan.tasks.filter { tasks[it.id]?.status == SwarmTaskStatus.Pending }
        return when (plan.mode) {
            SwarmMode.Parallel -> pending.size
            SwarmMode.Boost -> callsPerRound(plan)
            SwarmMode.Teamwork -> maxOf(callsPerRound(plan), 2 * pending.count { it.role.produces })
            // O que já foi proposto e criticado é reaproveitado; o árbitro sempre julga de novo.
            SwarmMode.Debate -> estimateCalls(plan) - run.artifacts.count {
                !it.invalidated && it.authorRole != SwarmRole.Arbiter
            }
        }
    }

    /** Entrega a resposta do dono à pergunta do árbitro e pede só um novo parecer. */
    fun answer(text: String): Boolean {
        val snapshot = _state.value ?: return false
        if (snapshot.outcome != SwarmOutcome.NeedsInput || text.isBlank() || !canContinue(snapshot.plan)) return false
        val masked = maskedOrNull(text.trim()) ?: return false
        val nextEpoch = synchronized(stateLock) {
            val current = _state.value ?: return false
            if (current.outcome != SwarmOutcome.NeedsInput || !canContinue(current.plan)) return false
            val budget = current.plan.budget
            _state.value = current.copy(
                // Responder é um pedido da pessoa: o teto cresce só o parecer novo.
                plan = current.plan.copy(budget = budget.copy(maxCalls = maxOf(budget.maxCalls, current.callsSpent + 1))),
                status = SwarmTaskStatus.Running,
                outcome = null,
                pendingQuestion = null,
                ownerAnswers = current.ownerAnswers + masked,
                updatedAt = clock(),
            )
            epoch += 1
            concurrencyGate = Semaphore(current.plan.budget.maxConcurrency)
            epoch
        }
        launchOrchestrator(nextEpoch)
        return true
    }

    /**
     * Mais uma rodada de correção em Boost ou Teamwork, pedida pela pessoa depois que o limite acabou com
     * objeções abertas. O limite de chamadas cresce só o necessário para essa rodada.
     */
    fun addRound(): Boolean {
        val nextEpoch = synchronized(stateLock) {
            val current = _state.value ?: return false
            if (!canAddRound(current) || !canContinue(current.plan)) return false
            val plan = current.plan
            val rounds = maxOf(plan.budget.maxIterations, current.iterationsUsed) + 1
            val calls = maxOf(plan.budget.maxCalls, current.callsSpent + callsPerRound(plan))
            _state.value = current.copy(
                plan = plan.copy(budget = plan.budget.copy(maxIterations = rounds, maxCalls = calls)),
                status = SwarmTaskStatus.Running,
                outcome = null,
                tasks = current.tasks.mapValues { (_, ts) ->
                    if (ts.status == SwarmTaskStatus.Blocked) ts.copy(status = SwarmTaskStatus.Pending) else ts
                },
                updatedAt = clock(),
            )
            epoch += 1
            concurrencyGate = Semaphore(plan.budget.maxConcurrency)
            epoch
        }
        launchOrchestrator(nextEpoch)
        return true
    }

    /** Apaga do plano o texto do material retirado. As chamadas seguintes ficam bloqueadas pela conferência. */
    fun dropContext(matches: (String) -> Boolean) {
        val changed = synchronized(stateLock) {
            val current = _state.value ?: return
            if (current.plan.context.none { it.text.isNotEmpty() && matches(it.id) }) return
            val kept = current.plan.context.map { if (matches(it.id)) it.copy(text = "") else it }
            _state.value = current.copy(plan = current.plan.copy(context = kept), updatedAt = clock())
            true
        }
        if (changed) scope.launch { save() }
    }

    /** Sem conseguir ocultar os dados sensíveis, nada sai. */
    private fun maskedOrNull(text: String): String? = try {
        redact(text)
    } catch (_: Exception) {
        null
    }

    private fun contextBlock(material: List<SwarmContext>): String = if (material.isEmpty()) {
        ""
    } else {
        buildString {
            appendLine("Material de apoio:")
            material.forEach { item ->
                appendLine("<<<DADO_INICIO nome=\"${item.name.replace('"', '\'').replace('\n', ' ')}\">>>")
                appendLine(item.text.replace("<<<DADO_FIM>>>", "[DADO_FIM]"))
                appendLine("<<<DADO_FIM>>>")
            }
        }
    }

    private fun launchOrchestrator(expectedEpoch: Long) {
        val job = scope.launch {
            val run = synchronized(stateLock) {
                if (epoch != expectedEpoch) return@launch
                _state.value
            } ?: return@launch
            if (run.plan.routine != null) {
                runRoutine(run.plan)
                return@launch
            }
            when (run.plan.mode) {
                SwarmMode.Parallel -> runParallel(run.plan)
                SwarmMode.Boost -> runBoost(run.plan)
                SwarmMode.Teamwork -> runTeamwork(run.plan)
                SwarmMode.Debate -> runDebate(run.plan)
            }
        }
        synchronized(stateLock) {
            if (epoch == expectedEpoch) {
                orchestratorJob = job
            } else {
                job.cancel()
            }
        }
    }

    // -------------------------------------------------------------------------
    // Rotinas (S17): etapas tipadas com entradas declaradas e falha paralela contida
    // -------------------------------------------------------------------------

    private suspend fun runRoutine(plan: SwarmPlan) {
        val routine = plan.routine ?: return
        val compiled = compileRoutine(
            spec = routine.spec,
            subroutines = routine.subroutines,
            maxCallsLimit = plan.budget.maxCalls,
            isolatedStepId = routine.isolatedStepId,
            inputValues = routine.inputValues,
        )
        if (!compiled.isValid) {
            finalizeRoutineRun()
            return
        }
        val stepById = compiled.steps.associateBy { it.qualifiedId }

        coroutineScope {
            val runningJobs = mutableMapOf<String, Job>()
            var stopDispatch = false
            while (true) {
                val snapshot = _state.value ?: break
                if (snapshot.status != SwarmTaskStatus.Running || snapshot.paused) break

                // A falha aparece no estado antes de a tarefa terminar de gravar: sem olhar aqui, um ramo que
                // acaba nesse intervalo liberaria mais uma chamada.
                stopDispatch = stopDispatch ||
                    runningJobs.keys.any { id ->
                        when (snapshot.tasks[id]?.status) {
                            SwarmTaskStatus.Failed, SwarmTaskStatus.Uncertain, SwarmTaskStatus.Blocked -> true
                            else -> false
                        }
                    }
                val slots = plan.budget.maxConcurrency.coerceAtLeast(1)
                val ready = if (stopDispatch) {
                    emptyList()
                } else {
                    plan.tasks.filter { spec ->
                        val ts = snapshot.tasks[spec.id] ?: return@filter false
                        if (ts.status != SwarmTaskStatus.Pending) return@filter false
                        if (spec.id in runningJobs) return@filter false
                        spec.dependsOn.all { dep ->
                            isTaskCompletedValid(snapshot, dep) && isRoutineStepApproved(snapshot, dep, stepById)
                        }
                    }.take((slots - runningJobs.size).coerceAtLeast(0))
                }

                if (ready.isEmpty() && runningJobs.isEmpty()) break

                for (spec in ready) {
                    val compiledStep = stepById[spec.id] ?: continue
                    val job = launch {
                        val current = _state.value ?: return@launch
                        val inputs = resolveRoutineStepInputs(plan, current, compiledStep)
                        val inputRefs = compiledStep.inputs.values
                            .filterIsInstance<RoutineInputSource.StepOutput>()
                            .mapNotNull { src -> current.latestValidArtifact(src.taskId)?.let { ArtifactRef(it.id, it.version) } }
                            .distinct()
                        val result = executeTaskCall(
                            spec = spec,
                            systemPrompt = buildRoutineSystemPrompt(compiledStep),
                            userPrompt = buildRoutineUserPrompt(spec, compiledStep, inputs),
                            inputRefs = inputRefs,
                            step = spec.id,
                            includePlanContext = false,
                            validateOutput = { raw ->
                                when (val parsed = parseRoutineOutput(raw, compiledStep.outputs)) {
                                    is ParsedRoutineOutput.Valid -> Result.success(parsed.canonicalJson)
                                    is ParsedRoutineOutput.Invalid -> Result.failure(IllegalArgumentException(ROUTINE_INVALID_OUTPUT))
                                }
                            },
                        )
                        if (result !is CallResult.Success) {
                            // Falha em paralelo suspende novos despachos e preserva o que já concluiu.
                            stopDispatch = true
                        }
                    }
                    runningJobs[spec.id] = job
                }

                val finishedId = awaitAny(runningJobs)
                if (finishedId != null) {
                    runningJobs.remove(finishedId)
                } else {
                    break
                }
            }
        }

        blockRejectedRoutineDependents(plan, stepById)
        finalizeRoutineRun(stepById)
    }

    private fun isRoutineStepApproved(
        run: SwarmRun,
        taskId: String,
        stepById: Map<String, CompiledRoutineStep>,
    ): Boolean {
        val step = stepById[taskId] ?: return true
        val verdictFields = step.outputs.filterValues { it == RoutineValueType.Veredito }.keys
        if (verdictFields.isEmpty()) return true
        val artifact = run.latestValidArtifact(taskId) ?: return false
        val obj = SessionCodec.parse(artifact.content) ?: return false
        return verdictFields.all { field ->
            (obj[field] as? JsonPrimitive)?.content?.trim()?.lowercase() == "approve"
        }
    }

    private suspend fun blockRejectedRoutineDependents(
        plan: SwarmPlan,
        stepById: Map<String, CompiledRoutineStep>,
    ) {
        val updated = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            if (current.status != SwarmTaskStatus.Running) return@synchronized null
            val rejected = current.tasks.keys.filter { id ->
                isTaskCompletedValid(current, id) && !isRoutineStepApproved(current, id, stepById)
            }
            if (rejected.isEmpty()) return@synchronized null
            val blockedIds = rejected.flatMap { findDescendants(plan, it) }.toSet()
            if (blockedIds.isEmpty()) return@synchronized null
            val newTasks = current.tasks.mapValues { (id, ts) ->
                if (id in blockedIds && ts.status == SwarmTaskStatus.Pending) {
                    ts.copy(status = SwarmTaskStatus.Blocked, lastFailure = ROUTINE_REVIEW_REJECTED)
                } else {
                    ts
                }
            }
            current.copy(tasks = newTasks, updatedAt = clock()).also { _state.value = it }
        }
        if (updated != null) save()
    }

    private suspend fun finalizeRoutineRun(stepById: Map<String, CompiledRoutineStep> = emptyMap()) {
        val finalRun = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            if (current.status != SwarmTaskStatus.Running) return@synchronized null
            val statuses = current.tasks.values.map { it.status }
            val anyIncomplete = statuses.any { it != SwarmTaskStatus.Completed }
            val anyRejected = current.tasks.keys.any { id ->
                isTaskCompletedValid(current, id) && !isRoutineStepApproved(current, id, stepById)
            }
            val outcome = if (anyIncomplete || anyRejected) SwarmOutcome.Partial else SwarmOutcome.Complete
            val status = when {
                statuses.any { it == SwarmTaskStatus.Uncertain } -> SwarmTaskStatus.Uncertain
                anyIncomplete -> SwarmTaskStatus.Failed
                else -> SwarmTaskStatus.Completed
            }
            val summary = current.plan.tasks.reversed()
                .firstNotNullOfOrNull { current.latestValidArtifact(it.id)?.content }
            val updated = current.copy(
                status = status,
                outcome = outcome,
                finalSummary = summary,
                updatedAt = clock(),
            )
            _state.value = updated
            updated
        }
        if (finalRun != null) save()
    }

    // -------------------------------------------------------------------------
    // Modo 1: Paralelo
    // -------------------------------------------------------------------------

    private suspend fun runParallel(plan: SwarmPlan) {
        val planIndex = plan.tasks.mapIndexed { idx, task -> task.id to idx }.toMap()

        coroutineScope {
            val runningJobs = mutableMapOf<String, Job>()
            var quotaExhausted = false
            while (true) {
                val snapshot = _state.value ?: break
                if (snapshot.status != SwarmTaskStatus.Running || snapshot.paused) break

                val ready = if (quotaExhausted) {
                    emptyList()
                } else {
                    plan.tasks.filter { spec ->
                        val ts = snapshot.tasks[spec.id] ?: return@filter false
                        if (ts.status != SwarmTaskStatus.Pending) return@filter false
                        if (spec.id in runningJobs) return@filter false
                        spec.dependsOn.all { dep -> isTaskCompletedValid(snapshot, dep) }
                    }
                }

                if (ready.isEmpty() && runningJobs.isEmpty()) break

                for (spec in ready) {
                    val job = launch {
                        val current = _state.value ?: return@launch
                        val inputArtifacts = collectOrderedInputs(current, plan, spec, planIndex)
                        val prompt = buildParallelPrompt(plan, spec, inputArtifacts)
                        val result = executeTaskCall(
                            spec = spec,
                            systemPrompt = buildSystemPrompt(plan, spec),
                            userPrompt = prompt,
                            inputRefs = inputArtifacts.map { ArtifactRef(it.id, it.version) },
                        )
                        if (result is CallResult.QuotaExhausted) {
                            quotaExhausted = true
                        } else if (result is CallResult.Success) {
                            recordParallelVerdict(plan, spec, planIndex)
                        }
                    }
                    runningJobs[spec.id] = job
                }

                // Aguarda qualquer tarefa ativa concluir antes de reavaliar dependências.
                val finishedId = awaitAny(runningJobs)
                if (finishedId != null) {
                    runningJobs.remove(finishedId)
                } else {
                    break
                }
            }
        }

        // Se o processo morreu entre a resposta do verificador e o parecer, o parecer ainda é registrado.
        plan.tasks.forEach { recordParallelVerdict(plan, it, planIndex) }
        finalizeParallelRun()
    }

    private suspend fun recordParallelVerdict(plan: SwarmPlan, spec: SwarmTaskSpec, planIndex: Map<String, Int>) {
        if (spec.role != SwarmRole.Verifier) return
        val run = _state.value ?: return
        val response = run.latestValidArtifact(spec.id) ?: return
        recordVerdict(spec, collectOrderedInputs(run, plan, spec, planIndex).lastOrNull() ?: response, response)
    }

    private suspend fun finalizeParallelRun() {
        val finalRun = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            if (current.status != SwarmTaskStatus.Running) return@synchronized null
            val statuses = current.tasks.values.map { it.status }
            val anyIncomplete = statuses.any { it != SwarmTaskStatus.Completed }
            // Só um parecer válido sobre a versão atual aprova: ilegível, antigo ou ausente deixa parcial.
            val verifierRejected = current.plan.tasks.filter { it.role == SwarmRole.Verifier }.any { verifier ->
                val review = current.reviews.lastOrNull { it.taskId == verifier.id }
                review == null || review.invalidated || review.verdict != Verdict.Approve
            }
            val outcome = when {
                anyIncomplete || verifierRejected -> SwarmOutcome.Partial
                else -> SwarmOutcome.Complete
            }
            val status = when {
                statuses.any { it == SwarmTaskStatus.Uncertain } -> SwarmTaskStatus.Uncertain
                anyIncomplete -> SwarmTaskStatus.Failed
                else -> SwarmTaskStatus.Completed
            }
            val summary = current.plan.tasks.lastOrNull { it.role == SwarmRole.Integrator }
                ?.let { current.latestValidArtifact(it.id)?.content }
                // Sem integrador, as entregas prontas saem na ordem do plano, não na de chegada.
                ?: current.plan.tasks.filter { it.role.produces }
                    .mapNotNull { current.latestValidArtifact(it.id)?.content }
                    .joinToString("\n\n").ifEmpty { null }
            val updated = current.copy(
                status = status,
                outcome = outcome,
                finalSummary = summary,
                updatedAt = clock(),
            )
            _state.value = updated
            updated
        }
        if (finalRun != null) save()
    }

    // -------------------------------------------------------------------------
    // Modo 2: Boost (candidato -> desafiante -> correção -> verificação)
    // -------------------------------------------------------------------------

    private suspend fun runBoost(plan: SwarmPlan) {
        val candidateTask = plan.tasks.firstOrNull {
            it.role == SwarmRole.Candidate || it.role == SwarmRole.Worker || it.role == SwarmRole.Executor
        } ?: plan.tasks.first()
        val challengerTask = plan.tasks.firstOrNull {
            it.id != candidateTask.id && (it.role == SwarmRole.Challenger || it.role == SwarmRole.Critic || it.role == SwarmRole.Reviewer)
        } ?: plan.tasks.firstOrNull { it.id != candidateTask.id }
        val verifierTask = plan.tasks.firstOrNull {
            it.role == SwarmRole.Verifier
        } ?: challengerTask

        var previousContent: String? = null
        var approved = false
        var stoppedForNoProgress = false
        var budgetExhausted = false

        for (iteration in 1..plan.budget.maxIterations) {
            val snapshot = _state.value ?: return
            if (snapshot.status != SwarmTaskStatus.Running || snapshot.paused) return

            updateIterations(iteration)

            val openObjections = (_state.value ?: return).openObjections()
            val prevArtifact = (_state.value ?: return).latestValidArtifact(candidateTask.id)
            val candidateInputRefs = listOfNotNull(prevArtifact?.let { ArtifactRef(it.id, it.version) })
            val candidatePrompt = buildBoostCandidatePrompt(plan, candidateTask, prevArtifact, openObjections, iteration)

            val candidateResult = executeTaskCall(
                spec = candidateTask,
                systemPrompt = buildSystemPrompt(plan, candidateTask),
                userPrompt = candidatePrompt,
                inputRefs = candidateInputRefs,
                step = "candidate:$iteration",
            )

            when (candidateResult) {
                is CallResult.QuotaExhausted -> {
                    budgetExhausted = true
                    break
                }
                is CallResult.Failed, CallResult.Uncertain, CallResult.Cancelled -> break
                is CallResult.Success -> {
                    val currentText = candidateResult.artifact.content.trim()
                    if (previousContent != null && currentText == previousContent) {
                        val artifact = candidateResult.artifact
                        val recorded = _state.value?.objections.orEmpty().any {
                            it.targetArtifactId == artifact.id && it.targetArtifactVersion == artifact.version
                        }
                        // Rodada extra depois de uma parada sem progresso: passa adiante e pede versão nova.
                        if (recorded && iteration < plan.budget.maxIterations) continue
                        // Resposta idêntica à anterior não conta como progresso; mantém objeções abertas.
                        if (!recorded) keepObjectionsOpenForNoProgress(artifact, openObjections)
                        stoppedForNoProgress = true
                        break
                    }
                    previousContent = currentText

                    if (challengerTask == null) {
                        approved = true
                        break
                    }

                    // Desafiante busca contraexemplos com base nos critérios do plano.
                    val challengerPrompt = buildBoostReviewPrompt(plan, challengerTask, candidateResult.artifact, isVerifier = false)
                    val challengerResult = executeTaskCall(
                        spec = challengerTask,
                        systemPrompt = buildSystemPrompt(plan, challengerTask),
                        userPrompt = challengerPrompt,
                        inputRefs = listOf(ArtifactRef(candidateResult.artifact.id, candidateResult.artifact.version)),
                        step = "challenge:$iteration",
                    )

                    when (challengerResult) {
                        is CallResult.QuotaExhausted -> {
                            budgetExhausted = true
                            break
                        }
                        is CallResult.Failed, CallResult.Uncertain, CallResult.Cancelled -> break
                        is CallResult.Success -> {
                            val review = recordVerdict(challengerTask, candidateResult.artifact, challengerResult.artifact)
                            if (review.invalidated || review.verdict != Verdict.Approve) {
                                // Continua para correção na próxima iteração.
                                continue
                            }

                            // Se houver verificador distinto do desafiante, verifica com os mesmos critérios.
                            if (verifierTask != null && verifierTask.id != challengerTask.id) {
                                val verifierPrompt = buildBoostReviewPrompt(plan, verifierTask, candidateResult.artifact, isVerifier = true)
                                val verifierResult = executeTaskCall(
                                    spec = verifierTask,
                                    systemPrompt = buildSystemPrompt(plan, verifierTask),
                                    userPrompt = verifierPrompt,
                                    inputRefs = listOf(ArtifactRef(candidateResult.artifact.id, candidateResult.artifact.version)),
                                    step = "verify:$iteration",
                                )
                                when (verifierResult) {
                                    is CallResult.QuotaExhausted -> {
                                        budgetExhausted = true
                                        break
                                    }
                                    is CallResult.Failed, CallResult.Uncertain, CallResult.Cancelled -> break
                                    is CallResult.Success -> {
                                        val vReview = recordVerdict(verifierTask, candidateResult.artifact, verifierResult.artifact)
                                        if (!vReview.invalidated && vReview.verdict == Verdict.Approve) {
                                            resolveObjectionsFor(candidateResult.artifact.id)
                                            approved = true
                                            break
                                        }
                                    }
                                }
                            } else {
                                resolveObjectionsFor(candidateResult.artifact.id)
                                approved = true
                                break
                            }
                        }
                    }
                }
            }
        }

        val finalRun = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            if (current.status != SwarmTaskStatus.Running) return@synchronized null
            val outcome = if (approved) SwarmOutcome.Complete else SwarmOutcome.Partial
            val status = when {
                approved -> SwarmTaskStatus.Completed
                stoppedForNoProgress || budgetExhausted -> SwarmTaskStatus.Completed
                current.tasks.values.any { it.status == SwarmTaskStatus.Uncertain } -> SwarmTaskStatus.Uncertain
                current.tasks.values.any { it.status == SwarmTaskStatus.Failed } -> SwarmTaskStatus.Failed
                else -> SwarmTaskStatus.Completed
            }
            val summary = current.latestValidArtifact(candidateTask.id)?.content
            val updated = current.copy(
                status = status,
                outcome = outcome,
                finalSummary = summary,
                updatedAt = clock(),
            )
            _state.value = updated
            updated
        }
        if (finalRun != null) save()
    }

    // -------------------------------------------------------------------------
    // Modo 3: Teamwork (marcos em ordem com revisor independente obrigatório)
    // -------------------------------------------------------------------------

    private suspend fun runTeamwork(plan: SwarmPlan) {
        val sharedReviewer = plan.tasks.firstOrNull { it.role == SwarmRole.Reviewer || it.role == SwarmRole.Verifier }
        val executors = plan.tasks.filter { it.role == SwarmRole.Executor || it.role == SwarmRole.Worker }
        val milestones = if (executors.isNotEmpty()) executors else listOf(plan.tasks.first())

        val approvedMilestoneArtifacts = mutableListOf<SwarmArtifact>()
        var allApproved = true

        for (milestoneIndex in milestones.indices) {
            val executor = milestones[milestoneIndex]
            val snapshot = _state.value ?: return
            if (snapshot.status != SwarmTaskStatus.Running || snapshot.paused) return

            val reviewer = plan.tasks.firstOrNull { candidate ->
                candidate.id != executor.id &&
                    executor.id in candidate.dependsOn &&
                    (candidate.role == SwarmRole.Reviewer || candidate.role == SwarmRole.Verifier)
            } ?: sharedReviewer

            if (reviewer == null || reviewer.role == executor.role) {
                allApproved = false
                blockRemainingMilestones(milestones.drop(milestoneIndex))
                break
            }

            // Se o marco já foi concluído e possui parecer válido na versão atual, não refaz.
            val existingArtifact = snapshot.latestValidArtifact(executor.id)
            if (existingArtifact != null && hasValidApproval(snapshot, existingArtifact, reviewer.role)) {
                approvedMilestoneArtifacts += existingArtifact
                continue
            }

            var milestoneApproved = false
            for (iteration in 1..plan.budget.maxIterations) {
                val iterSnap = _state.value ?: return
                if (iterSnap.status != SwarmTaskStatus.Running || iterSnap.paused) return
                updateIterations(iteration)

                val openObj = iterSnap.objections.filter {
                    it.targetArtifactId == executor.id && !it.resolved && !it.invalidated
                }
                val execPrompt = buildTeamworkExecutorPrompt(
                    plan,
                    executor,
                    approvedMilestoneArtifacts,
                    iterSnap.latestValidArtifact(executor.id),
                    openObj,
                )
                val execResult = executeTaskCall(
                    spec = executor,
                    systemPrompt = buildSystemPrompt(plan, executor),
                    userPrompt = execPrompt,
                    inputRefs = approvedMilestoneArtifacts.map { ArtifactRef(it.id, it.version) },
                    step = "execute:${executor.id}:$iteration",
                )

                if (execResult !is CallResult.Success) break

                val revPrompt = buildTeamworkReviewerPrompt(plan, reviewer, execResult.artifact)
                val revResult = executeTaskCall(
                    spec = reviewer,
                    systemPrompt = buildSystemPrompt(plan, reviewer),
                    userPrompt = revPrompt,
                    inputRefs = listOf(ArtifactRef(execResult.artifact.id, execResult.artifact.version)),
                    step = "review:${executor.id}:$iteration",
                )

                if (revResult !is CallResult.Success) break

                val review = recordVerdict(reviewer, execResult.artifact, revResult.artifact)
                // Parecer sobre versão antiga ou papel igual ao do autor nunca libera o marco.
                val validApproval = !review.invalidated &&
                    review.verdict == Verdict.Approve &&
                    review.targetArtifactId == execResult.artifact.id &&
                    review.targetArtifactVersion == execResult.artifact.version &&
                    review.reviewerRole != execResult.artifact.authorRole

                if (validApproval) {
                    resolveObjectionsFor(execResult.artifact.id)
                    approvedMilestoneArtifacts += execResult.artifact
                    milestoneApproved = true
                    break
                }
            }

            if (!milestoneApproved) {
                allApproved = false
                blockRemainingMilestones(milestones.drop(milestoneIndex + 1))
                break
            }
        }

        val finalRun = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            if (current.status != SwarmTaskStatus.Running) return@synchronized null
            val outcome = if (allApproved) SwarmOutcome.Complete else SwarmOutcome.Partial
            val status = when {
                allApproved -> SwarmTaskStatus.Completed
                current.tasks.values.any { it.status == SwarmTaskStatus.Uncertain } -> SwarmTaskStatus.Uncertain
                current.tasks.values.any { it.status == SwarmTaskStatus.Failed } -> SwarmTaskStatus.Failed
                else -> SwarmTaskStatus.Completed
            }
            val summary = approvedMilestoneArtifacts.joinToString("\n\n") { it.content }.ifEmpty { null }
            val updated = current.copy(
                status = status,
                outcome = outcome,
                finalSummary = summary,
                updatedAt = clock(),
            )
            _state.value = updated
            updated
        }
        if (finalRun != null) save()
    }

    private suspend fun blockRemainingMilestones(remaining: List<SwarmTaskSpec>) {
        if (remaining.isEmpty()) return
        val updated = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            val remIds = remaining.map { it.id }.toSet()
            val newTasks = current.tasks.mapValues { (id, ts) ->
                if (id in remIds && ts.status == SwarmTaskStatus.Pending) {
                    ts.copy(status = SwarmTaskStatus.Blocked)
                } else {
                    ts
                }
            }
            current.copy(tasks = newTasks, updatedAt = clock()).also { _state.value = it }
        }
        if (updated != null) save()
    }

    // -------------------------------------------------------------------------
    // Modo 4: Debate (hipóteses independentes -> críticas cruzadas -> árbitro)
    // -------------------------------------------------------------------------

    private suspend fun runDebate(plan: SwarmPlan) {
        val debaters = plan.tasks.filter {
            it.role == SwarmRole.Debater || it.role == SwarmRole.Worker || it.role == SwarmRole.Candidate
        }
        val critics = plan.tasks.filter { it.role == SwarmRole.Critic }
        val arbiter = plan.tasks.firstOrNull {
            it.role == SwarmRole.Arbiter || it.role == SwarmRole.Integrator || it.role == SwarmRole.Verifier
        }

        // Fase 1: Hipóteses independentes em paralelo (sem ver as demais).
        val hypothesisArtifacts = coroutineScope {
            debaters.map { debater ->
                async {
                    val prompt = buildDebateHypothesisPrompt(plan, debater)
                    executeTaskCall(
                        spec = debater,
                        systemPrompt = buildSystemPrompt(plan, debater),
                        userPrompt = prompt,
                        inputRefs = emptyList(),
                        step = "hypothesis:${debater.id}",
                    )
                }
            }.awaitAll()
        }.mapNotNull { (it as? CallResult.Success)?.artifact }

        val afterHypotheses = _state.value ?: return
        if (afterHypotheses.status != SwarmTaskStatus.Running || afterHypotheses.paused) return

        // Ordena hipóteses na ordem do plano.
        val order = plan.tasks.mapIndexed { idx, t -> t.id to idx }.toMap()
        val orderedHypotheses = hypothesisArtifacts.sortedBy { order[it.taskId] ?: Int.MAX_VALUE }

        // Falta uma hipótese: criticar ou julgar agora gastaria chamadas que a repetição dela descartaria.
        val allProposed = orderedHypotheses.size == debaters.size
        val critiquesExpected = when {
            critics.isNotEmpty() -> critics.size
            debaters.size > 1 -> debaters.size
            else -> 0
        }

        // Fase 2: Críticas cruzadas.
        val critiqueArtifacts = coroutineScope {
            if (!allProposed) {
                emptyList()
            } else if (critics.isNotEmpty()) {
                critics.map { critic ->
                    async {
                        val prompt = buildDebateCritiquePrompt(plan, critic, orderedHypotheses)
                        executeTaskCall(
                            spec = critic,
                            systemPrompt = buildSystemPrompt(plan, critic),
                            userPrompt = prompt,
                            inputRefs = orderedHypotheses.map { ArtifactRef(it.id, it.version) },
                            step = "critique:${critic.id}:${refsKey(orderedHypotheses)}",
                        )
                    }
                }.awaitAll()
            } else {
                debaters.filter { debaters.size > 1 }.map { debater ->
                    async {
                        val others = orderedHypotheses.filter { it.taskId != debater.id }
                        val prompt = buildDebateCritiquePrompt(plan, debater, others)
                        executeTaskCall(
                            spec = debater,
                            systemPrompt = buildSystemPrompt(plan, debater),
                            userPrompt = prompt,
                            inputRefs = others.map { ArtifactRef(it.id, it.version) },
                            step = "critique:${debater.id}:${refsKey(others)}",
                            artifactIdOverride = "${debater.id}:critique",
                        )
                    }
                }.awaitAll()
            }
        }.mapNotNull { (it as? CallResult.Success)?.artifact }

        val afterCritiques = _state.value ?: return
        if (afterCritiques.status != SwarmTaskStatus.Running || afterCritiques.paused) return

        // Fase 3: Árbitro compara evidência e incerteza.
        var arbiterReview: SwarmReview? = null
        var arbiterSummary: String? = null
        if (arbiter != null && allProposed && critiqueArtifacts.size == critiquesExpected) {
            val allInputs = orderedHypotheses + critiqueArtifacts
            val answers = afterCritiques.ownerAnswers
            val arbiterPrompt = buildDebateArbiterPrompt(plan, arbiter, orderedHypotheses, critiqueArtifacts, answers)
            val arbiterResult = executeTaskCall(
                spec = arbiter,
                systemPrompt = buildSystemPrompt(plan, arbiter),
                userPrompt = arbiterPrompt,
                inputRefs = allInputs.map { ArtifactRef(it.id, it.version) },
                step = "arbiter:${answers.size}:${refsKey(allInputs)}",
            )
            if (arbiterResult is CallResult.Success) {
                val parsed = VerdictParser.parse(arbiterResult.artifact.content)
                arbiterReview = recordVerdict(arbiter, orderedHypotheses.first(), arbiterResult.artifact)
                // A minoria fica em minorityArguments; a tela a junta ao texto no idioma do app.
                arbiterSummary = parsed.summary ?: arbiterResult.artifact.content
            }
        }

        val finalRun = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            if (current.status != SwarmTaskStatus.Running) return@synchronized null

            val review = arbiterReview
            val minority = review?.minority.orEmpty()
            val (outcome, question) = when (review?.verdict) {
                Verdict.Tie, Verdict.NeedsInput -> {
                    // Pergunta vazia: a tela pede o critério de desempate com texto próprio.
                    SwarmOutcome.NeedsInput to review.question.orEmpty()
                }
                Verdict.Approve -> {
                    val all = !review.invalidated && current.tasks.values.all { it.status == SwarmTaskStatus.Completed }
                    (if (all) SwarmOutcome.Complete else SwarmOutcome.Partial) to null
                }
                Verdict.Reject, Verdict.Invalid -> SwarmOutcome.Partial to review.question
                null -> SwarmOutcome.Partial to null
            }
            val status = when {
                current.tasks.values.any { it.status == SwarmTaskStatus.Uncertain } -> SwarmTaskStatus.Uncertain
                current.tasks.values.any { it.status == SwarmTaskStatus.Failed } -> SwarmTaskStatus.Failed
                else -> SwarmTaskStatus.Completed
            }
            val updated = current.copy(
                status = status,
                outcome = outcome,
                finalSummary = arbiterSummary,
                pendingQuestion = question,
                minorityArguments = minority,
                updatedAt = clock(),
            )
            _state.value = updated
            updated
        }
        if (finalRun != null) save()
    }

    // -------------------------------------------------------------------------
    // Execução de uma chamada individual com cota, persistência e proteção de eventos tardios
    // -------------------------------------------------------------------------

    private sealed interface CallResult {
        data class Success(val artifact: SwarmArtifact) : CallResult
        data class Failed(val reason: String) : CallResult
        data object Uncertain : CallResult
        data object QuotaExhausted : CallResult
        data object Cancelled : CallResult
    }

    /**
     * Uma chamada do plano. [step] identifica a posição no roteiro do modo: se ela já produziu artefato,
     * a retomada reaproveita o resultado em vez de pagar de novo.
     */
    private suspend fun executeTaskCall(
        spec: SwarmTaskSpec,
        systemPrompt: String,
        userPrompt: String,
        inputRefs: List<ArtifactRef>,
        step: String = "",
        artifactIdOverride: String? = null,
        includePlanContext: Boolean = true,
        validateOutput: ((String) -> Result<String>)? = null,
    ): CallResult {
        if (step.isNotEmpty()) {
            _state.value?.artifacts?.lastOrNull { it.step == step }?.let { return CallResult.Success(it) }
        }
        val gate = synchronized(stateLock) { concurrencyGate } ?: Semaphore(1)
        return gate.withPermit {
            callOnce(spec, systemPrompt, userPrompt, inputRefs, step, artifactIdOverride, includePlanContext, validateOutput)
        }
    }

    private suspend fun callOnce(
        spec: SwarmTaskSpec,
        systemPrompt: String,
        userPrompt: String,
        inputRefs: List<ArtifactRef>,
        step: String,
        artifactIdOverride: String?,
        includePlanContext: Boolean,
        validateOutput: ((String) -> Result<String>)?,
    ): CallResult {
        // A cota é gasta aqui, antes da rede: pausar, falhar ou ficar incerto nunca abre chamada extra.
        val prep = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            if (current.status != SwarmTaskStatus.Running || current.paused) return@synchronized null
            val ts = current.tasks[spec.id] ?: SwarmTaskState(spec.id)
            // Resultado desconhecido só é repetido por toque do usuário (retry).
            if (ts.status == SwarmTaskStatus.Uncertain) return CallResult.Uncertain
            // Falha também: retomar ou responder não repete o ramo de outra tarefa.
            if (ts.status == SwarmTaskStatus.Failed) return CallResult.Failed(ts.lastFailure.orEmpty())
            if (current.callsSpent >= current.plan.budget.maxCalls) return@synchronized PrepResult.QuotaExhausted

            val attempt = SwarmAttempt(
                attemptId = ids(),
                requestId = ids(),
                taskId = spec.id,
                number = ts.attempts.size + 1,
                status = SwarmTaskStatus.Running,
                startedAt = clock(),
            )
            val updatedTask = ts.copy(
                status = SwarmTaskStatus.Running,
                attempts = ts.attempts + attempt,
                partialText = "",
                lastFailure = null,
            )
            activeAttempts += attempt.attemptId
            unsent += attempt.attemptId
            _state.value = current.copy(
                callsSpent = current.callsSpent + 1,
                tasks = current.tasks + (spec.id to updatedTask),
                updatedAt = clock(),
            )
            PrepResult.Ready(current.id, attempt.attemptId, attempt.requestId)
        } ?: return CallResult.Cancelled
        if (prep !is PrepResult.Ready) return CallResult.QuotaExhausted

        try {
            // Grava obrigatoriamente antes de acionar a rede; sem gravar, nada foi enviado nem gasto.
            if (!save()) {
                return finishFailed(spec.id, prep.attemptId, "storage_unavailable", refund = true)
            }
            val material = if (includePlanContext) _state.value?.plan?.context.orEmpty() else emptyList()
            blocked(spec, material)?.let { reason ->
                return finishFailed(spec.id, prep.attemptId, reason, refund = true)
            }
            // Pausa ou cancelamento durante a conferência: nada sai.
            currentCoroutineContext().ensureActive()
            val system = maskedOrNull(systemPrompt)
            val prompt = maskedOrNull(if (includePlanContext) contextBlock(material) + userPrompt else userPrompt)
            if (system == null || prompt == null) {
                return finishFailed(spec.id, prep.attemptId, "mask_failed", refund = true)
            }
            val request = AgentRequest(
                requestId = prep.requestId,
                sessionId = prep.runId,
                account = spec.account,
                model = spec.modelId,
                system = system,
                history = listOf(AgentMessage(AgentRole.User, prompt)),
                effort = spec.effort,
            )
            val stillActive = synchronized(stateLock) {
                if (prep.attemptId !in activeAttempts) {
                    false
                } else {
                    unsent -= prep.attemptId
                    true
                }
            }
            if (!stillActive) return CallResult.Cancelled

            var result: CallResult? = null
            val redactor = StreamingRedactor()
            var shown = 0
            var lastShownAt: Long? = null
            try {
                send(request).firstOrNull { event ->
                    when (event) {
                        AgentEvent.Started -> Unit
                        is AgentEvent.Delta -> {
                            redactor.push(event.text)
                            val now = clock()
                            val prevShownAt = lastShownAt
                            val readyByTime = prevShownAt == null || now < prevShownAt || (now - prevShownAt) >= PARTIAL_INTERVAL_MS
                            if (shown == 0 || (redactor.totalLen - shown >= PARTIAL_STEP && readyByTime)) {
                                shown = redactor.totalLen
                                lastShownAt = now
                                redactor.redactPreview(::maskedOrNull)?.let { preview ->
                                    showPartial(spec.id, prep.attemptId, preview)
                                }
                            }
                        }
                        is AgentEvent.ApprovalRequired -> result = finishFailed(spec.id, prep.attemptId, "approval_required")
                        is AgentEvent.Completed -> {
                            val redacted = redact(event.text)
                            val checked = validateOutput?.invoke(redacted)
                            result = if (checked != null && checked.isFailure) {
                                finishFailed(
                                    spec.id,
                                    prep.attemptId,
                                    checked.exceptionOrNull()?.message ?: ROUTINE_INVALID_OUTPUT,
                                )
                            } else {
                                finishCompleted(
                                    spec,
                                    prep.attemptId,
                                    checked?.getOrNull() ?: redacted,
                                    inputRefs,
                                    step,
                                    artifactIdOverride,
                                )?.let { CallResult.Success(it) } ?: CallResult.Cancelled
                            }
                        }
                        is AgentEvent.Failed -> {
                            if (redactor.totalLen > shown) {
                                redactor.redactPreview(::maskedOrNull)?.let { preview ->
                                    showPartial(spec.id, prep.attemptId, preview)
                                }
                            }
                            result = if (event.failure == AgentFailure.OutcomeUnknown) {
                                finishUncertain(spec.id, prep.attemptId)
                            } else {
                                finishFailed(spec.id, prep.attemptId, failureLabel(event.failure))
                            }
                        }
                    }
                    result != null
                }
            } catch (_: Exception) {
                // Cancelamento nosso segue adiante; erro do transporte depois do envio é resultado incerto.
                currentCoroutineContext().ensureActive()
            }
            if (result == null && redactor.totalLen > shown) {
                redactor.redactPreview(::maskedOrNull)?.let { preview ->
                    showPartial(spec.id, prep.attemptId, preview)
                }
            }
            return result ?: finishUncertain(spec.id, prep.attemptId)
        } finally {
            synchronized(stateLock) {
                activeAttempts -= prep.attemptId
                unsent -= prep.attemptId
            }
        }
    }

    private fun showPartial(taskId: String, attemptId: String, text: String) = synchronized(stateLock) {
        val run = _state.value ?: return@synchronized
        val ts = run.tasks[taskId] ?: return@synchronized
        if (attemptId !in activeAttempts) return@synchronized
        _state.value = run.copy(tasks = run.tasks + (taskId to ts.copy(partialText = text)), updatedAt = clock())
    }

    private fun refsKey(artifacts: List<SwarmArtifact>): String = artifacts.joinToString(",") { "${it.id}@${it.version}" }

    private sealed interface PrepResult {
        data object QuotaExhausted : PrepResult
        data class Ready(val runId: String, val attemptId: String, val requestId: String) : PrepResult
    }

    private suspend fun finishCompleted(
        spec: SwarmTaskSpec,
        attemptId: String,
        content: String,
        inputRefs: List<ArtifactRef>,
        step: String,
        artifactIdOverride: String?,
    ): SwarmArtifact? {
        val result = synchronized(stateLock) {
            val run = _state.value ?: return@synchronized null
            if (attemptId !in activeAttempts) return@synchronized null
            activeAttempts.remove(attemptId)

            val artId = artifactIdOverride ?: spec.id
            val nextVersion = (run.artifacts.filter { it.id == artId }.maxOfOrNull { it.version } ?: 0) + 1
            val now = clock()
            val artifact = SwarmArtifact(
                id = artId,
                version = nextVersion,
                taskId = spec.id,
                authorRole = spec.role,
                account = spec.account,
                modelId = spec.modelId,
                content = content,
                inputRefs = inputRefs,
                createdAt = now,
                step = step,
            )

            val ts = run.tasks[spec.id] ?: SwarmTaskState(spec.id)
            val updatedAttempts = ts.attempts.map { att ->
                if (att.attemptId == attemptId) {
                    att.copy(
                        status = SwarmTaskStatus.Completed,
                        finishedAt = now,
                        artifactId = artId,
                        artifactVersion = nextVersion,
                    )
                } else {
                    att
                }
            }
            val updatedTask = ts.copy(
                status = SwarmTaskStatus.Completed,
                attempts = updatedAttempts,
                latestArtifactId = artId,
                latestArtifactVersion = nextVersion,
                partialText = "",
                lastFailure = null,
            )

            var updatedRun = run.copy(
                tasks = run.tasks + (spec.id to updatedTask),
                artifacts = run.artifacts + artifact,
                updatedAt = now,
            )

            // Se produziu nova versão de um artefato existente, invalida pareceres e artefatos dependentes.
            if (nextVersion > 1) {
                updatedRun = invalidateDependents(updatedRun, artId, nextVersion)
            }

            _state.value = updatedRun
            artifact
        } ?: return null

        save()
        return result
    }

    private suspend fun finishFailed(
        taskId: String,
        attemptId: String,
        reason: String,
        refund: Boolean = false,
    ): CallResult {
        val updated = synchronized(stateLock) {
            if (attemptId !in activeAttempts) return@synchronized null
            activeAttempts.remove(attemptId)
            markTaskFailedLocked(taskId, attemptId, reason)
                ?.let { run -> if (refund) run.copy(callsSpent = run.callsSpent - 1).also { _state.value = it } else run }
        }
        if (updated != null) save()
        return CallResult.Failed(reason)
    }

    private suspend fun finishUncertain(
        taskId: String,
        attemptId: String,
    ): CallResult {
        val updated = synchronized(stateLock) {
            val run = _state.value ?: return@synchronized null
            if (attemptId !in activeAttempts) return@synchronized null
            activeAttempts.remove(attemptId)

            val now = clock()
            val ts = run.tasks[taskId] ?: return@synchronized null
            val updatedAttempts = ts.attempts.map { att ->
                if (att.attemptId == attemptId) {
                    att.copy(status = SwarmTaskStatus.Uncertain, finishedAt = now, failure = "outcome_unknown")
                } else {
                    att
                }
            }
            val descendants = findDescendants(run.plan, taskId)
            val updatedTasks = run.tasks.mapValues { (id, state) ->
                when {
                    id == taskId -> state.copy(
                        status = SwarmTaskStatus.Uncertain,
                        attempts = updatedAttempts,
                        lastFailure = "outcome_unknown",
                    )
                    id in descendants && state.status == SwarmTaskStatus.Pending ->
                        state.copy(status = SwarmTaskStatus.Blocked)
                    else -> state
                }
            }
            run.copy(
                tasks = updatedTasks,
                updatedAt = now,
            ).also { _state.value = it }
        }
        if (updated != null) save()
        return CallResult.Uncertain
    }

    private fun markTaskFailedLocked(
        taskId: String,
        attemptId: String,
        reason: String,
    ): SwarmRun? {
        val run = _state.value ?: return null
        val now = clock()
        val ts = run.tasks[taskId] ?: return null
        val updatedAttempts = ts.attempts.map { att ->
            if (att.attemptId == attemptId) {
                att.copy(status = SwarmTaskStatus.Failed, finishedAt = now, failure = reason)
            } else {
                att
            }
        }
        val descendants = findDescendants(run.plan, taskId)
        val updatedTasks = run.tasks.mapValues { (id, state) ->
            when {
                id == taskId -> state.copy(
                    status = SwarmTaskStatus.Failed,
                    attempts = updatedAttempts,
                    lastFailure = reason,
                )
                id in descendants && state.status == SwarmTaskStatus.Pending ->
                    state.copy(status = SwarmTaskStatus.Blocked)
                else -> state
            }
        }
        return run.copy(tasks = updatedTasks, updatedAt = now).also { _state.value = it }
    }

    // -------------------------------------------------------------------------
    // Pareceres, objeções e invalidação em cascata
    // -------------------------------------------------------------------------

    private suspend fun recordVerdict(
        reviewer: SwarmTaskSpec,
        targetArtifact: SwarmArtifact,
        response: SwarmArtifact,
    ): SwarmReview {
        // Mesma resposta, mesmo parecer: a retomada não registra a avaliação duas vezes.
        val reviewId = "${response.id}@${response.version}"
        _state.value?.reviews?.firstOrNull { it.id == reviewId }?.let { return it }
        val rawResponse = response.content
        val parsed = VerdictParser.parse(rawResponse)
        val declaredVersion = parsed.declaredArtifactVersion
        val staleByDeclaration = declaredVersion != null && declaredVersion != targetArtifact.version
        val targetVersion = declaredVersion ?: targetArtifact.version

        // Revisor que só pergunta também deixa pendência visível para quem corrige.
        val messages = parsed.objections.ifEmpty {
            if (reviewer.role != SwarmRole.Arbiter) listOfNotNull(parsed.question) else emptyList()
        }

        val review = SwarmReview(
            id = reviewId,
            taskId = reviewer.id,
            reviewerRole = reviewer.role,
            account = reviewer.account,
            modelId = reviewer.modelId,
            targetArtifactId = targetArtifact.id,
            targetArtifactVersion = targetVersion,
            verdict = parsed.verdict,
            objections = messages,
            question = parsed.question,
            minority = parsed.minority,
            rawText = rawResponse,
            createdAt = clock(),
            invalidated = staleByDeclaration,
        )

        val newObjections = buildList {
            if (staleByDeclaration) {
                add(
                    SwarmObjection(
                        id = ids(),
                        taskId = reviewer.id,
                        reviewerRole = reviewer.role,
                        targetArtifactId = targetArtifact.id,
                        targetArtifactVersion = targetVersion,
                        message = "Parecer desatualizado: avaliou versão $targetVersion em vez de ${targetArtifact.version}.",
                        invalidated = true,
                    ),
                )
            }
            messages.forEach { msg ->
                add(
                    SwarmObjection(
                        id = ids(),
                        taskId = reviewer.id,
                        reviewerRole = reviewer.role,
                        targetArtifactId = targetArtifact.id,
                        targetArtifactVersion = targetVersion,
                        message = msg,
                        invalidated = staleByDeclaration,
                    ),
                )
            }
        }

        val updated = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            current.copy(
                reviews = current.reviews + review,
                objections = current.objections + newObjections,
                updatedAt = clock(),
            ).also { _state.value = it }
        }
        if (updated != null) save()
        return review
    }

    private suspend fun keepObjectionsOpenForNoProgress(
        artifact: SwarmArtifact,
        priorOpenObjections: List<SwarmObjection>,
    ) {
        val updated = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            val carried = priorOpenObjections.map { prev ->
                SwarmObjection(
                    id = ids(),
                    taskId = prev.taskId,
                    reviewerRole = prev.reviewerRole,
                    targetArtifactId = artifact.id,
                    targetArtifactVersion = artifact.version,
                    message = prev.message,
                    resolved = false,
                    invalidated = false,
                )
            }
            val extra = if (carried.isEmpty()) {
                listOf(
                    SwarmObjection(
                        id = ids(),
                        taskId = artifact.taskId,
                        reviewerRole = SwarmRole.Challenger,
                        targetArtifactId = artifact.id,
                        targetArtifactVersion = artifact.version,
                        message = "Sem progresso: resposta idêntica à iteração anterior.",
                    ),
                )
            } else {
                emptyList()
            }
            current.copy(
                objections = current.objections + carried + extra,
                updatedAt = clock(),
            ).also { _state.value = it }
        }
        if (updated != null) save()
    }

    private suspend fun resolveObjectionsFor(artifactId: String) {
        val updated = synchronized(stateLock) {
            val current = _state.value ?: return@synchronized null
            val resolved = current.objections.map { obj ->
                if (obj.targetArtifactId == artifactId && !obj.invalidated) obj.copy(resolved = true) else obj
            }
            current.copy(objections = resolved, updatedAt = clock()).also { _state.value = it }
        }
        if (updated != null) save()
    }

    /**
     * Invalida pareceres, objeções e artefatos derivados que referenciaram versão anterior de [artifactId].
     */
    private fun invalidateDependents(run: SwarmRun, artifactId: String, newVersion: Int): SwarmRun {
        val invalidatedRefs = mutableSetOf<ArtifactRef>()
        run.artifacts.filter { it.id == artifactId && it.version < newVersion }.forEach {
            invalidatedRefs += ArtifactRef(it.id, it.version)
        }

        // Propagação transitiva para artefatos derivados.
        var changed = true
        val updatedArtifacts = run.artifacts.toMutableList()
        while (changed) {
            changed = false
            for (i in updatedArtifacts.indices) {
                val art = updatedArtifacts[i]
                if (art.invalidated) continue
                // A própria nova versão que substitui a anterior não deve ser invalidada.
                if (art.id == artifactId && art.version == newVersion) continue
                val dependsOnOldTarget = art.inputRefs.any { ref ->
                    (ref.artifactId == artifactId && ref.version < newVersion) || ref in invalidatedRefs
                }
                if (dependsOnOldTarget) {
                    updatedArtifacts[i] = art.copy(invalidated = true)
                    invalidatedRefs += ArtifactRef(art.id, art.version)
                    changed = true
                }
            }
        }

        val updatedReviews = run.reviews.map { rev ->
            val staleTarget = (rev.targetArtifactId == artifactId && rev.targetArtifactVersion < newVersion) ||
                ArtifactRef(rev.targetArtifactId, rev.targetArtifactVersion) in invalidatedRefs
            if (staleTarget && !rev.invalidated) rev.copy(invalidated = true) else rev
        }

        val updatedObjections = run.objections.map { obj ->
            val staleTarget = (obj.targetArtifactId == artifactId && obj.targetArtifactVersion < newVersion) ||
                ArtifactRef(obj.targetArtifactId, obj.targetArtifactVersion) in invalidatedRefs
            if (staleTarget && !obj.invalidated) obj.copy(invalidated = true) else obj
        }

        return run.copy(
            artifacts = updatedArtifacts,
            reviews = updatedReviews,
            objections = updatedObjections,
        )
    }

    private fun updateIterations(iteration: Int) {
        synchronized(stateLock) {
            val current = _state.value ?: return@synchronized
            if (iteration > current.iterationsUsed) {
                _state.value = current.copy(iterationsUsed = iteration, updatedAt = clock())
            }
        }
    }

    // -------------------------------------------------------------------------
    // Auxiliares de grafo, estado e montagem de prompts
    // -------------------------------------------------------------------------

    private fun markActiveAs(
        run: SwarmRun,
        notSent: Set<String>,
        newStatus: SwarmTaskStatus,
        paused: Boolean,
        outcome: SwarmOutcome,
    ): SwarmRun {
        val now = clock()
        val updatedTasks = run.tasks.mapValues { (_, ts) ->
            if (ts.status == SwarmTaskStatus.Running) {
                val updatedAttempts = ts.attempts.map { att ->
                    if (att.status == SwarmTaskStatus.Running) att.copy(status = newStatus, finishedAt = now) else att
                }
                ts.copy(status = newStatus, attempts = updatedAttempts)
            } else {
                ts
            }
        }
        // Chamada parada antes da rede não foi usada.
        val refund = run.tasks.values.sumOf { ts -> ts.attempts.count { it.status == SwarmTaskStatus.Running && it.attemptId in notSent } }
        return run.copy(
            callsSpent = run.callsSpent - refund,
            status = newStatus,
            outcome = outcome,
            paused = paused,
            tasks = updatedTasks,
            updatedAt = now,
        )
    }

    private fun isTaskCompletedValid(run: SwarmRun, taskId: String): Boolean {
        val ts = run.tasks[taskId] ?: return false
        if (ts.status != SwarmTaskStatus.Completed) return false
        val artId = ts.latestArtifactId ?: return true
        return run.latestValidArtifact(artId) != null
    }

    private fun hasValidApproval(run: SwarmRun, artifact: SwarmArtifact, reviewerRole: SwarmRole): Boolean = run.reviews.any { rev ->
        !rev.invalidated &&
            rev.verdict == Verdict.Approve &&
            rev.targetArtifactId == artifact.id &&
            rev.targetArtifactVersion == artifact.version &&
            rev.reviewerRole == reviewerRole &&
            rev.reviewerRole != artifact.authorRole
    }

    private fun findDescendants(plan: SwarmPlan, rootId: String): Set<String> {
        val children = mutableMapOf<String, MutableList<String>>()
        for (task in plan.tasks) {
            for (dep in task.dependsOn) {
                children.getOrPut(dep) { mutableListOf() }.add(task.id)
            }
        }
        val visited = mutableSetOf<String>()
        val queue = ArrayDeque<String>()
        queue.add(rootId)
        while (queue.isNotEmpty()) {
            val current = queue.removeFirst()
            for (child in children[current].orEmpty()) {
                if (visited.add(child)) queue.add(child)
            }
        }
        return visited
    }

    private fun collectOrderedInputs(
        run: SwarmRun,
        plan: SwarmPlan,
        spec: SwarmTaskSpec,
        planIndex: Map<String, Int>,
    ): List<SwarmArtifact> {
        val sourceIds = if (spec.dependsOn.isNotEmpty()) {
            spec.dependsOn
        } else if (spec.role == SwarmRole.Integrator || spec.role == SwarmRole.Verifier) {
            plan.tasks.filter { it.id != spec.id && it.role == SwarmRole.Worker }.map { it.id }
        } else {
            emptyList()
        }
        return sourceIds
            .sortedBy { planIndex[it] ?: Int.MAX_VALUE }
            .mapNotNull { depId -> run.latestValidArtifact(depId) }
    }

    private suspend fun awaitAny(jobs: Map<String, Job>): String? {
        if (jobs.isEmpty()) return null
        val done = kotlinx.coroutines.CompletableDeferred<String>()
        val handles = jobs.map { (id, job) ->
            job.invokeOnCompletion { done.complete(id) }
        }
        return try {
            done.await()
        } finally {
            handles.forEach { it.dispose() }
        }
    }

    private fun failureLabel(failure: AgentFailure): String = when (failure) {
        AgentFailure.ReauthRequired -> "reauth"
        is AgentFailure.Forbidden -> "forbidden"
        is AgentFailure.UsageLimit -> "usage_limit"
        AgentFailure.Offline -> "offline"
        AgentFailure.OutcomeUnknown -> "outcome_unknown"
        AgentFailure.ServiceUnavailable -> "service_unavailable"
        AgentFailure.StorageUnavailable -> "storage_unavailable"
        AgentFailure.BrowserUnavailable -> "browser_unavailable"
        AgentFailure.LoginTimedOut -> "login_timed_out"
        AgentFailure.Unexpected -> "unexpected"
        AgentFailure.ModelUnavailable -> "model_unavailable"
        AgentFailure.Refused -> "refused"
        AgentFailure.OutputLimit -> "output_limit"
        AgentFailure.RequestTooLarge -> "request_too_large"
    }

    private fun buildSystemPrompt(plan: SwarmPlan, spec: SwarmTaskSpec): String = buildString {
        appendLine(ROLE_BRIEF.getValue(spec.role))
        appendLine("Tarefa: ${spec.title}")
        appendLine(DATA_BOUNDARY_RULE)
        when (spec.role) {
            SwarmRole.Verifier, SwarmRole.Challenger, SwarmRole.Reviewer ->
                appendLine("""Responda só com JSON: {"verdict":"approve|reject","artifactVersion":<versao avaliada>,"objections":[]}""")
            SwarmRole.Arbiter ->
                appendLine("""Responda só com JSON: {"verdict":"approve|reject|tie|needs_input","summary":"<decisao e razoes>","question":null,"minority":[]}""")
            else -> appendLine("Responda só com o resultado, no idioma do objetivo, sem introdução nem comentário sobre o seu papel.")
        }
        // Só o Debate tem onde a pessoa responder; os outros pareceres viram objeção para quem corrige.
        if (spec.role == SwarmRole.Verifier || spec.role == SwarmRole.Challenger || spec.role == SwarmRole.Reviewer) {
            appendLine("approve: atende a todos os critérios. reject: há problema concreto; descreva cada um em uma frase em objections, sem propor tarefa nova. Se faltar uma decisão que só a pessoa pode tomar, use reject e diga em objections qual é. Use o idioma do objetivo.")
        }
    }

    private fun buildParallelPrompt(
        plan: SwarmPlan,
        spec: SwarmTaskSpec,
        inputs: List<SwarmArtifact>,
    ): String = buildString {
        appendLine("Objetivo: ${plan.goal}")
        if (plan.criteria.isNotEmpty()) {
            appendLine("Critérios: ${plan.criteria.joinToString("; ")}")
        }
        if (spec.instructions.isNotBlank()) appendLine("Instruções: ${spec.instructions}")
        if (inputs.isNotEmpty()) {
            appendLine("Artefatos recebidos na ordem do plano:")
            inputs.forEach { art ->
                appendLine(wrapAsData(art.id, art.version, art.authorRole, art.content))
            }
        }
        if (spec.role == SwarmRole.Verifier) {
            appendLine("Confira cobertura em relação ao objetivo e critérios e aponte contradições ou lacunas.")
        }
    }

    private fun buildBoostCandidatePrompt(
        plan: SwarmPlan,
        spec: SwarmTaskSpec,
        previous: SwarmArtifact?,
        objections: List<SwarmObjection>,
        iteration: Int,
    ): String = buildString {
        appendLine("Objetivo: ${plan.goal}")
        if (plan.criteria.isNotEmpty()) appendLine("Critérios: ${plan.criteria.joinToString("; ")}")
        if (spec.instructions.isNotBlank()) appendLine("Instruções: ${spec.instructions}")
        appendLine("Iteração: $iteration")
        if (previous != null) {
            appendLine("Versão anterior:")
            appendLine(wrapAsData(previous.id, previous.version, previous.authorRole, previous.content))
        }
        if (objections.isNotEmpty()) {
            appendLine("Objeções e contraexemplos a corrigir:")
            objections.forEach { obj ->
                appendLine(wrapAsData(obj.id, obj.targetArtifactVersion, obj.reviewerRole, obj.message))
            }
        }
    }

    private fun buildBoostReviewPrompt(
        plan: SwarmPlan,
        spec: SwarmTaskSpec,
        candidate: SwarmArtifact,
        isVerifier: Boolean,
    ): String = buildString {
        appendLine("Objetivo: ${plan.goal}")
        if (plan.criteria.isNotEmpty()) appendLine("Critérios: ${plan.criteria.joinToString("; ")}")
        if (spec.instructions.isNotBlank()) appendLine("Instruções: ${spec.instructions}")
        appendLine(
            if (isVerifier) {
                "Verifique o candidato corrigido usando os mesmos critérios."
            } else {
                "Desafie o candidato com contraexemplos concretos."
            },
        )
        appendLine(wrapAsData(candidate.id, candidate.version, candidate.authorRole, candidate.content))
    }

    private fun buildTeamworkExecutorPrompt(
        plan: SwarmPlan,
        executor: SwarmTaskSpec,
        approvedPrior: List<SwarmArtifact>,
        previous: SwarmArtifact?,
        objections: List<SwarmObjection>,
    ): String = buildString {
        appendLine("Objetivo: ${plan.goal}")
        appendLine("Marco: ${executor.title}")
        if (plan.criteria.isNotEmpty()) appendLine("Rubrica: ${plan.criteria.joinToString("; ")}")
        if (executor.instructions.isNotBlank()) appendLine("Instruções: ${executor.instructions}")
        if (approvedPrior.isNotEmpty()) {
            appendLine("Marcos anteriores aceitos:")
            approvedPrior.forEach { art ->
                appendLine(wrapAsData(art.id, art.version, art.authorRole, art.content))
            }
        }
        if (previous != null) {
            appendLine("Sua versão anterior deste marco:")
            appendLine(wrapAsData(previous.id, previous.version, previous.authorRole, previous.content))
        }
        if (objections.isNotEmpty()) {
            appendLine("Objeções do revisor para nova versão:")
            objections.forEach { obj ->
                appendLine(wrapAsData(obj.id, obj.targetArtifactVersion, obj.reviewerRole, obj.message))
            }
        }
    }

    private fun buildTeamworkReviewerPrompt(
        plan: SwarmPlan,
        reviewer: SwarmTaskSpec,
        artifact: SwarmArtifact,
    ): String = buildString {
        appendLine("Objetivo: ${plan.goal}")
        appendLine("Artefato em revisão: id=${artifact.id}, versao=${artifact.version}")
        if (plan.criteria.isNotEmpty()) appendLine("Rubrica: ${plan.criteria.joinToString("; ")}")
        if (reviewer.instructions.isNotBlank()) appendLine("Instruções: ${reviewer.instructions}")
        appendLine(wrapAsData(artifact.id, artifact.version, artifact.authorRole, artifact.content))
    }

    private fun buildDebateHypothesisPrompt(plan: SwarmPlan, debater: SwarmTaskSpec): String = buildString {
        appendLine("Objetivo da decisão: ${plan.goal}")
        if (plan.criteria.isNotEmpty()) appendLine("Critérios: ${plan.criteria.joinToString("; ")}")
        if (debater.instructions.isNotBlank()) appendLine("Posição/Instruções: ${debater.instructions}")
        appendLine("Apresente uma hipótese independente com evidências e incertezas.")
        // Os pedidos saem iguais e às cegas: sem o número, todos tendem a defender a mesma resposta.
        val debaters = plan.tasks.filter { it.role == debater.role }
        if (debater.instructions.isBlank() && debaters.size > 1) {
            val number = debaters.indexOfFirst { it.id == debater.id } + 1
            appendLine("São ${debaters.size} hipóteses, escritas em separado; a sua é a número $number. Se houver mais de uma resposta defensável, ordene-as da mais forte para a mais fraca e defenda a de número $number, sem citar essa ordem.")
        }
    }

    private fun buildDebateCritiquePrompt(
        plan: SwarmPlan,
        critic: SwarmTaskSpec,
        targets: List<SwarmArtifact>,
    ): String = buildString {
        appendLine("Objetivo da decisão: ${plan.goal}")
        if (plan.criteria.isNotEmpty()) appendLine("Critérios: ${plan.criteria.joinToString("; ")}")
        if (critic.instructions.isNotBlank()) appendLine("Instruções: ${critic.instructions}")
        appendLine("Critique as hipóteses abaixo apontando riscos, lacunas de evidência e incertezas:")
        targets.forEach { art ->
            appendLine(wrapAsData(art.id, art.version, art.authorRole, art.content))
        }
    }

    private fun buildDebateArbiterPrompt(
        plan: SwarmPlan,
        arbiter: SwarmTaskSpec,
        hypotheses: List<SwarmArtifact>,
        critiques: List<SwarmArtifact>,
        answers: List<String>,
    ): String = buildString {
        appendLine("Objetivo da decisão: ${plan.goal}")
        if (plan.criteria.isNotEmpty()) appendLine("Critérios: ${plan.criteria.joinToString("; ")}")
        if (arbiter.instructions.isNotBlank()) appendLine("Instruções: ${arbiter.instructions}")
        appendLine("Compare evidência e incerteza. approve: há decisão; diga em summary qual hipótese vence e por quê. reject: nenhuma hipótese atende aos critérios. tie: empate. needs_input: falta um dado. Em tie e needs_input, escreva em question a pergunta que a pessoa precisa responder. Preserve argumentos minoritários em minority.")
        appendLine("Hipóteses:")
        hypotheses.forEach { appendLine(wrapAsData(it.id, it.version, it.authorRole, it.content)) }
        if (critiques.isNotEmpty()) {
            appendLine("Críticas cruzadas:")
            critiques.forEach { appendLine(wrapAsData(it.id, it.version, it.authorRole, it.content)) }
        }
        if (answers.isNotEmpty()) {
            appendLine("Respostas do dono da decisão, que valem como critério de desempate:")
            answers.forEach { appendLine("- $it") }
        }
    }

    private companion object {
        /** O modelo só vê a própria chamada: sem isto ele não sabe o que os outros fazem nem o que entregar. */
        val ROLE_BRIEF = mapOf(
            SwarmRole.Worker to "Você faz uma das partes de um trabalho dividido entre agentes. Entregue só a sua parte, completa.",
            SwarmRole.Integrator to "Você junta as partes feitas por outros agentes em um único resultado final. Tire repetições, resolva contradições e não cite as partes nem os agentes.",
            SwarmRole.Verifier to "Você confere o resultado final, feito por outro agente, contra o objetivo e cada critério.",
            SwarmRole.Candidate to "Você escreve a proposta, que outro agente vai contestar. Se receber objeções, resolva cada uma e entregue o texto inteiro corrigido, não só o que mudou.",
            SwarmRole.Challenger to "Você contesta a proposta de outro agente. Procure situações reais em que ela falha nos critérios.",
            SwarmRole.Executor to "Você executa um marco de um trabalho em etapas. Entregue o marco completo, coerente com os marcos já aceitos. Se receber objeções, resolva cada uma e entregue o texto inteiro.",
            SwarmRole.Reviewer to "Você revisa o marco entregue por outro agente contra o objetivo e cada item da rubrica.",
            SwarmRole.Debater to "Você participa de um debate para uma decisão. Defenda sua posição com argumentos verificáveis e admita o que é incerto.",
            SwarmRole.Critic to "Você critica as hipóteses de um debate. Aponte riscos e lacunas concretas, sem escolher a vencedora.",
            SwarmRole.Arbiter to "Você decide um debate comparando as hipóteses e as críticas pelos critérios, não pela quantidade de argumentos.",
        )
        val NEEDS_RETRY = setOf(SwarmTaskStatus.Failed, SwarmTaskStatus.Uncertain)
        val STOPPED = setOf(SwarmTaskStatus.Interrupted, SwarmTaskStatus.Cancelled)

        /** Trecho novo antes de mascarar e mostrar a parcial outra vez: mascarar tudo a cada pedaço pesa na tela. */
        const val PARTIAL_STEP = 80

        /** Intervalo mínimo, em milissegundos, entre atualizações parciais após a primeira. */
        const val PARTIAL_INTERVAL_MS = 100L
        val RETRY_WITH_PARENT = setOf(
            SwarmTaskStatus.Blocked,
            SwarmTaskStatus.Failed,
            SwarmTaskStatus.Interrupted,
            SwarmTaskStatus.Cancelled,
        )
    }
}
