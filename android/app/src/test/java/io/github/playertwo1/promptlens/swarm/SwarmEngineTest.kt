package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.history.Decoded
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicInteger

/** Testes determinísticos do motor do enxame para os quatro modos, cota, falhas e retomada. */
@OptIn(ExperimentalCoroutinesApi::class)
class SwarmEngineTest {
    private val accountA = AccountRef("simulado", "conta-a", null)

    private fun TestScope.newEngineScope(): CoroutineScope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())

    private fun idGen(): () -> String {
        val seq = AtomicInteger(0)
        return { "id-${seq.incrementAndGet()}" }
    }

    private fun clockGen(): () -> Long {
        var now = 1000L
        return {
            now += 10L
            now
        }
    }

    private fun task(
        id: String,
        role: SwarmRole = SwarmRole.Worker,
        dependsOn: List<String> = emptyList(),
        instructions: String = "",
    ) = SwarmTaskSpec(
        id = id,
        title = "Tarefa $id",
        role = role,
        instructions = instructions,
        account = accountA,
        modelId = "modelo-x",
        dependsOn = dependsOn,
    )

    @Test
    fun concorrenciaRealDeDoisComLimiteDoisEFilaDeTres() = runTest {
        val engineScope = newEngineScope()
        try {
            val gates = mapOf(
                "A" to CompletableDeferred<Unit>(),
                "B" to CompletableDeferred<Unit>(),
                "C" to CompletableDeferred<Unit>(),
            )
            var active = 0
            var peak = 0
            val started = mutableListOf<String>()

            val plan = SwarmPlan(
                id = "p-conc",
                version = 1,
                mode = SwarmMode.Parallel,
                goal = "Executar 3 tarefas com limite 2",
                budget = SwarmBudget(maxCalls = 5, maxConcurrency = 2, maxIterations = 1),
                tasks = listOf(task("A"), task("B"), task("C")),
            )

            val engine = SwarmEngine(
                send = { req ->
                    flow {
                        val taskId = extractTaskId(req)
                        started += taskId
                        active += 1
                        if (active > peak) peak = active
                        emit(AgentEvent.Started)
                        gates.getValue(taskId).await()
                        active -= 1
                        emit(AgentEvent.Completed("Saída $taskId"))
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            assertTrue(engine.start(plan))
            advanceUntilIdle()

            // Exatamente 2 em andamento simultâneo e a 3ª aguardando na fila.
            assertEquals(2, active)
            assertEquals(2, peak)
            assertEquals(2, started.size)

            gates.getValue(started[0]).complete(Unit)
            advanceUntilIdle()

            // A 3ª entrou assim que uma vaga liberou, sem nunca exceder 2.
            assertEquals(3, started.size)
            assertEquals(2, peak)

            gates.values.forEach { it.complete(Unit) }
            advanceUntilIdle()

            val run = requireNotNull(engine.state.value)
            assertEquals(SwarmOutcome.Complete, run.outcome)
            assertEquals(3, run.callsSpent)
            assertEquals(2, peak)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun ordemDeConclusaoTrocadaNaoAlteraOrdemDeIntegracaoEVerificadorApontaLacuna() = runTest {
        val engineScope = newEngineScope()
        try {
            val gateA = CompletableDeferred<Unit>()
            val gateB = CompletableDeferred<Unit>()
            var integratorPrompt = ""

            val plan = SwarmPlan(
                id = "p-order",
                version = 1,
                mode = SwarmMode.Parallel,
                goal = "Comparar requisitos e riscos",
                criteria = listOf("Cobrir requisitos e riscos"),
                budget = SwarmBudget(maxCalls = 6, maxConcurrency = 2, maxIterations = 1),
                tasks = listOf(
                    task("A", SwarmRole.Worker),
                    task("B", SwarmRole.Worker),
                    task("C", SwarmRole.Integrator, dependsOn = listOf("A", "B")),
                    task("V", SwarmRole.Verifier, dependsOn = listOf("C")),
                ),
            )

            val engine = SwarmEngine(
                send = { req ->
                    flow {
                        when (extractTaskId(req)) {
                            "A" -> {
                                gateA.await()
                                emit(AgentEvent.Completed("CONTEUDO_A"))
                            }
                            "B" -> {
                                gateB.await()
                                emit(AgentEvent.Completed("CONTEUDO_B"))
                            }
                            "C" -> {
                                integratorPrompt = req.history.last().text
                                emit(AgentEvent.Completed("INTEGRADO_AB"))
                            }
                            "V" -> emit(
                                AgentEvent.Completed(
                                    """{"verdict":"reject","objections":["Falta risco operacional"],"question":null,"minority":[]}""",
                                ),
                            )
                        }
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()

            // B termina antes de A.
            gateB.complete(Unit)
            advanceUntilIdle()
            gateA.complete(Unit)
            advanceUntilIdle()

            val idxA = integratorPrompt.indexOf("CONTEUDO_A")
            val idxB = integratorPrompt.indexOf("CONTEUDO_B")
            assertTrue("Integrador deve receber A antes de B", idxA in 0 until idxB)
            assertTrue("Conteúdo deve estar delimitado como dado", integratorPrompt.contains("<<<DADO_INICIO"))

            val run = requireNotNull(engine.state.value)
            assertEquals(SwarmOutcome.Partial, run.outcome)
            assertTrue(run.openObjections().any { it.message.contains("Falta risco operacional") })
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun boostRejeitaPrimeiroCandidatoEAprovaCorrecao() = runTest {
        val engineScope = newEngineScope()
        try {
            val sequence = mutableListOf<String>()
            var candidateCalls = 0
            var challengerCalls = 0

            val plan = SwarmPlan(
                id = "p-boost",
                version = 1,
                mode = SwarmMode.Boost,
                goal = "Resolver algoritmo",
                criteria = listOf("Tratar lista vazia"),
                budget = SwarmBudget(maxCalls = 6, maxConcurrency = 1, maxIterations = 3),
                tasks = listOf(
                    task("CAND", SwarmRole.Candidate),
                    task("DESAF", SwarmRole.Challenger),
                    task("VERIF", SwarmRole.Verifier),
                ),
            )

            val engine = SwarmEngine(
                send = { req ->
                    val id = extractTaskId(req)
                    sequence += id
                    when (id) {
                        "CAND" -> {
                            candidateCalls += 1
                            if (candidateCalls == 1) {
                                flowOf(AgentEvent.Completed("Solução v1"))
                            } else {
                                assertTrue(req.history.last().text.contains("Falha com lista vazia"))
                                flowOf(AgentEvent.Completed("Solução v2 corrigida"))
                            }
                        }
                        "DESAF" -> {
                            challengerCalls += 1
                            if (challengerCalls == 1) {
                                flowOf(
                                    AgentEvent.Completed(
                                        """{"verdict":"reject","objections":["Falha com lista vazia"],"question":null,"minority":[]}""",
                                    ),
                                )
                            } else {
                                flowOf(AgentEvent.Completed("""{"verdict":"approve","objections":[]}"""))
                            }
                        }
                        "VERIF" -> flowOf(AgentEvent.Completed("""{"verdict":"approve","objections":[]}"""))
                        else -> emptyFlow()
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()

            assertEquals(listOf("CAND", "DESAF", "CAND", "DESAF", "VERIF"), sequence)
            val run = requireNotNull(engine.state.value)
            assertEquals(SwarmOutcome.Complete, run.outcome)
            assertEquals("Solução v2 corrigida", run.finalSummary)
            // Parecer da v1 foi invalidado quando a v2 foi produzida.
            assertTrue(run.reviews.first { it.targetArtifactVersion == 1 }.invalidated)
            assertFalse(run.reviews.last { it.targetArtifactVersion == 2 }.invalidated)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun boostSemProgressoEncerraPartialComObjecoesAbertas() = runTest {
        val engineScope = newEngineScope()
        try {
            var verifierCalls = 0
            val plan = SwarmPlan(
                id = "p-boost-stale",
                version = 1,
                mode = SwarmMode.Boost,
                goal = "Melhorar texto",
                budget = SwarmBudget(maxCalls = 8, maxConcurrency = 1, maxIterations = 3),
                tasks = listOf(
                    task("CAND", SwarmRole.Candidate),
                    task("DESAF", SwarmRole.Challenger),
                ),
            )

            val engine = SwarmEngine(
                send = { req ->
                    when (extractTaskId(req)) {
                        "CAND" -> flowOf(AgentEvent.Completed("Resposta idêntica"))
                        "DESAF" -> {
                            verifierCalls += 1
                            flowOf(
                                AgentEvent.Completed(
                                    """{"verdict":"reject","objections":["Faltam exemplos"],"question":null,"minority":[]}""",
                                ),
                            )
                        }
                        else -> emptyFlow()
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()

            val run = requireNotNull(engine.state.value)
            assertEquals(SwarmOutcome.Partial, run.outcome)
            // Não contou a repetição como nova verificação.
            assertEquals(1, verifierCalls)
            assertTrue(run.openObjections().any { it.message.contains("Faltam exemplos") })
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun teamworkBarraParecerDesatualizadoESoAvancaMarcoAposAceite() = runTest {
        val engineScope = newEngineScope()
        try {
            val sequence = mutableListOf<String>()
            var m1Calls = 0
            var revCalls = 0

            val plan = SwarmPlan(
                id = "p-tw",
                version = 1,
                mode = SwarmMode.Teamwork,
                goal = "Entregar dois marcos revisados",
                criteria = listOf("Sem ambiguidades"),
                budget = SwarmBudget(maxCalls = 10, maxConcurrency = 1, maxIterations = 3),
                tasks = listOf(
                    task("M1", SwarmRole.Executor),
                    task("M2", SwarmRole.Executor, dependsOn = listOf("M1")),
                    task("REV", SwarmRole.Reviewer),
                ),
            )

            val engine = SwarmEngine(
                send = { req ->
                    val id = extractTaskId(req)
                    sequence += id
                    when (id) {
                        "M1" -> {
                            m1Calls += 1
                            flowOf(AgentEvent.Completed("Entrega M1 v$m1Calls"))
                        }
                        "M2" -> flowOf(AgentEvent.Completed("Entrega M2 v1"))
                        "REV" -> {
                            revCalls += 1
                            when (revCalls) {
                                // Parecer sobre versão 0 (antiga) para M1 v1 -> nunca libera!
                                1 -> flowOf(
                                    AgentEvent.Completed(
                                        """{"verdict":"approve","artifactVersion":0,"objections":[]}""",
                                    ),
                                )
                                // Aprova M1 v2 com versão exata.
                                2 -> flowOf(
                                    AgentEvent.Completed(
                                        """{"verdict":"approve","artifactVersion":2,"objections":[]}""",
                                    ),
                                )
                                // Aprova M2 v1.
                                else -> flowOf(
                                    AgentEvent.Completed(
                                        """{"verdict":"approve","artifactVersion":1,"objections":[]}""",
                                    ),
                                )
                            }
                        }
                        else -> emptyFlow()
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()

            // M2 só executou depois que M1 v2 foi aceito.
            assertEquals(listOf("M1", "REV", "M1", "REV", "M2", "REV"), sequence)
            val run = requireNotNull(engine.state.value)
            assertEquals(SwarmOutcome.Complete, run.outcome)
            assertTrue(run.reviews.first().invalidated)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun debateComEmpateDevolveNeedsInputEPreservaMinoritariosNoResumo() = runTest {
        val engineScope = newEngineScope()
        try {
            val plan = SwarmPlan(
                id = "p-debate",
                version = 1,
                mode = SwarmMode.Debate,
                goal = "Escolher banco local",
                budget = SwarmBudget(maxCalls = 8, maxConcurrency = 2, maxIterations = 1),
                tasks = listOf(
                    task("H1", SwarmRole.Debater, instructions = "Defender SQLite"),
                    task("H2", SwarmRole.Debater, instructions = "Defender arquivos JSON"),
                    task("ARB", SwarmRole.Arbiter),
                ),
            )

            val engine = SwarmEngine(
                send = { req ->
                    when (extractTaskId(req)) {
                        "H1" -> flowOf(AgentEvent.Completed("Hipótese SQLite"))
                        "H2" -> flowOf(AgentEvent.Completed("Hipótese JSON"))
                        "ARB" -> flowOf(
                            AgentEvent.Completed(
                                """{
                                  "verdict":"tie",
                                  "objections":[],
                                  "question":"Qual o volume esperado de registros?",
                                  "minority":["JSON reduz migrações iniciais"],
                                  "summary":"Empate técnico entre SQLite e JSON."
                                }
                                """.trimIndent(),
                            ),
                        )
                        else -> emptyFlow()
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()

            val run = requireNotNull(engine.state.value)
            assertEquals(SwarmOutcome.NeedsInput, run.outcome)
            assertEquals("Qual o volume esperado de registros?", run.pendingQuestion)
            assertEquals(listOf("JSON reduz migrações iniciais"), run.minorityArguments)
            // O resumo não traz a minoria com rótulo fixo: a tela junta os dois no idioma do app.
            assertFalse(run.finalSummary.orEmpty().contains("Argumentos minoritários"))
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun falhaEmBBloqueiaCDeixaASeguirERetryNaoRepeteA() = runTest {
        val engineScope = newEngineScope()
        try {
            val counts = mutableMapOf<String, Int>()
            var failB = true

            val plan = SwarmPlan(
                id = "p-branch",
                version = 1,
                mode = SwarmMode.Parallel,
                goal = "A e B alimentam C",
                budget = SwarmBudget(maxCalls = 6, maxConcurrency = 2, maxIterations = 1),
                tasks = listOf(
                    task("A", SwarmRole.Worker),
                    task("B", SwarmRole.Worker),
                    task("C", SwarmRole.Integrator, dependsOn = listOf("A", "B")),
                ),
            )

            val engine = SwarmEngine(
                send = { req ->
                    val id = extractTaskId(req)
                    counts[id] = (counts[id] ?: 0) + 1
                    when (id) {
                        "A" -> flowOf(AgentEvent.Completed("OK A"))
                        "B" -> if (failB) {
                            flowOf(AgentEvent.Failed(AgentFailure.Offline))
                        } else {
                            flowOf(AgentEvent.Completed("OK B"))
                        }
                        "C" -> flowOf(AgentEvent.Completed("OK C"))
                        else -> emptyFlow()
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()

            val afterFailure = requireNotNull(engine.state.value)
            assertEquals(SwarmTaskStatus.Completed, afterFailure.tasks.getValue("A").status)
            assertEquals(SwarmTaskStatus.Failed, afterFailure.tasks.getValue("B").status)
            assertEquals(SwarmTaskStatus.Blocked, afterFailure.tasks.getValue("C").status)
            assertEquals(SwarmOutcome.Partial, afterFailure.outcome)

            // Retry em A concluída válida é recusado.
            assertFalse(engine.retry("A"))

            failB = false
            assertTrue(engine.retry("B"))
            advanceUntilIdle()

            val afterRetry = requireNotNull(engine.state.value)
            assertEquals(SwarmOutcome.Complete, afterRetry.outcome)
            assertEquals(1, counts["A"])
            assertEquals(2, counts["B"])
            assertEquals(1, counts["C"])
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun cancelarDuranteTransmissaoIgnoraEventosTardiosSemDuplicarChamada() = runTest {
        val engineScope = newEngineScope()
        try {
            val stream = MutableSharedFlow<AgentEvent>(extraBufferCapacity = 4)
            var sendCalls = 0
            val plan = SwarmPlan(
                id = "p-cancel",
                version = 1,
                mode = SwarmMode.Parallel,
                goal = "Cancelar no meio",
                budget = SwarmBudget(maxCalls = 4, maxConcurrency = 1, maxIterations = 1),
                tasks = listOf(task("A")),
            )

            val engine = SwarmEngine(
                send = {
                    sendCalls += 1
                    stream
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()
            stream.tryEmit(AgentEvent.Started)
            stream.tryEmit(AgentEvent.Delta("Parcial"))
            advanceUntilIdle()

            engine.cancel()
            advanceUntilIdle()

            // Evento tardio após cancelamento deve ser ignorado.
            stream.tryEmit(AgentEvent.Completed("Tardio"))
            advanceUntilIdle()

            val run = requireNotNull(engine.state.value)
            assertEquals(SwarmTaskStatus.Cancelled, run.status)
            assertEquals(SwarmTaskStatus.Cancelled, run.tasks.getValue("A").status)
            assertTrue(run.artifacts.isEmpty())
            assertEquals(1, sendCalls)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun processoMortoDeixaAChamadaIncertaESoRepeteAPedido() = runTest {
        val engineScope = newEngineScope()
        try {
            val gateB = CompletableDeferred<Unit>()
            var lastPersistedJson: String? = null
            val plan = SwarmPlan(
                id = "p-restore",
                version = 1,
                mode = SwarmMode.Parallel,
                goal = "Retomar após morte do processo",
                budget = SwarmBudget(maxCalls = 4, maxConcurrency = 2, maxIterations = 1),
                tasks = listOf(task("A"), task("B")),
            )

            val engine1 = SwarmEngine(
                send = { req ->
                    flow {
                        if (extractTaskId(req) == "A") {
                            emit(AgentEvent.Completed("Feito A"))
                        } else {
                            emit(AgentEvent.Started)
                            gateB.await()
                            emit(AgentEvent.Completed("Feito B"))
                        }
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { run ->
                    lastPersistedJson = SwarmCodec.encodeRun(run)
                    true
                },
            )

            engine1.start(plan)
            advanceUntilIdle()
            engine1.cancel()
            advanceUntilIdle()

            // Simula reinício do processo restaurando o JSON onde B ainda estava Running (forçado antes do cancel).
            val rawJson = requireNotNull(lastPersistedJson).replace("\"status\":\"cancelled\"", "\"status\":\"running\"")
            val restoredRun = (SwarmCodec.decodeRun(rawJson) as Decoded.Ok).value
            assertEquals(SwarmTaskStatus.Interrupted, restoredRun.status)
            assertEquals(SwarmTaskStatus.Uncertain, restoredRun.tasks.getValue("B").status)

            val resumedCalls = mutableListOf<String>()
            val engine2 = SwarmEngine(
                send = { req ->
                    resumedCalls += extractTaskId(req)
                    flowOf(AgentEvent.Completed("Feito B retomado"))
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
                initialRun = restoredRun,
            )

            advanceUntilIdle()
            // Nada foi reenviado sozinho ao restaurar.
            assertTrue(resumedCalls.isEmpty())

            // Retomar não basta: a chamada pode ter sido cobrada.
            assertTrue(engine2.resume())
            advanceUntilIdle()
            assertTrue(resumedCalls.isEmpty())
            assertEquals(SwarmTaskStatus.Uncertain, engine2.state.value?.status)

            assertTrue(engine2.retry("B"))
            advanceUntilIdle()
            assertEquals(listOf("B"), resumedCalls)
            assertEquals(SwarmOutcome.Complete, engine2.state.value?.outcome)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun maxCallsAtingidoImpedeNovasChamadasEEncerraPartial() = runTest {
        val engineScope = newEngineScope()
        try {
            var calls = 0
            val plan = SwarmPlan(
                id = "p-max",
                version = 1,
                mode = SwarmMode.Parallel,
                goal = "Limite de 1 chamada",
                budget = SwarmBudget(maxCalls = 1, maxConcurrency = 1, maxIterations = 1),
                tasks = listOf(task("A"), task("B")),
            )

            val engine = SwarmEngine(
                send = {
                    calls += 1
                    flowOf(AgentEvent.Completed("OK"))
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()

            val run = requireNotNull(engine.state.value)
            assertEquals(1, calls)
            assertEquals(1, run.callsSpent)
            assertEquals(SwarmOutcome.Partial, run.outcome)
            assertEquals(SwarmTaskStatus.Pending, run.tasks.getValue("B").status)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun persistFalsoNaoChamaRede() = runTest {
        val engineScope = newEngineScope()
        try {
            var networkCalls = 0
            val plan = SwarmPlan(
                id = "p-persist",
                version = 1,
                mode = SwarmMode.Parallel,
                goal = "Falha de disco",
                budget = SwarmBudget(maxCalls = 2, maxConcurrency = 1, maxIterations = 1),
                tasks = listOf(task("A")),
            )

            val engine = SwarmEngine(
                send = {
                    networkCalls += 1
                    flowOf(AgentEvent.Completed("Nunca deve rodar"))
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { false },
            )

            engine.start(plan)
            advanceUntilIdle()

            assertEquals(0, networkCalls)
            val run = requireNotNull(engine.state.value)
            assertEquals(0, run.callsSpent)
            assertEquals(SwarmTaskStatus.Failed, run.tasks.getValue("A").status)
            assertEquals("storage_unavailable", run.tasks.getValue("A").lastFailure)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun outcomeUnknownEFluxoFechadoSemTerminalViramUncertainSemRepeticaoAutomatica() = runTest {
        val engineScope = newEngineScope()
        try {
            val calls = mutableMapOf<String, Int>()
            val plan = SwarmPlan(
                id = "p-uncertain",
                version = 1,
                mode = SwarmMode.Parallel,
                goal = "Testar incerto",
                budget = SwarmBudget(maxCalls = 4, maxConcurrency = 2, maxIterations = 1),
                tasks = listOf(task("A"), task("B")),
            )

            val engine = SwarmEngine(
                send = { req ->
                    val id = extractTaskId(req)
                    calls[id] = (calls[id] ?: 0) + 1
                    if (id == "A") {
                        flowOf(AgentEvent.Failed(AgentFailure.OutcomeUnknown))
                    } else {
                        // Fluxo encerra sem Completed nem Failed.
                        flowOf(AgentEvent.Started, AgentEvent.Delta("meio"))
                    }
                },
                scope = engineScope,
                ids = idGen(),
                clock = clockGen(),
                persist = { true },
            )

            engine.start(plan)
            advanceUntilIdle()

            val run = requireNotNull(engine.state.value)
            assertEquals(SwarmTaskStatus.Uncertain, run.tasks.getValue("A").status)
            assertEquals(SwarmTaskStatus.Uncertain, run.tasks.getValue("B").status)
            assertEquals(1, calls["A"])
            assertEquals(1, calls["B"])
            assertEquals(SwarmOutcome.Partial, run.outcome)
        } finally {
            engineScope.cancel()
        }
    }

    private fun extractTaskId(req: AgentRequest): String {
        val system = req.system.orEmpty()
        val marker = "Tarefa: Tarefa "
        val idx = system.indexOf(marker)
        assertNotNull(if (idx >= 0) idx else null)
        return system.substring(idx + marker.length).lineSequence().first().trim()
    }

    /** Mata a execução na enésima chamada e devolve o que o disco guardou. */
    private fun planOf(mode: SwarmMode, vararg tasks: SwarmTaskSpec, maxCalls: Int = 9) = SwarmPlan(
        id = "p",
        version = 1,
        mode = mode,
        goal = "Objetivo",
        budget = SwarmBudget(maxCalls = maxCalls, maxConcurrency = 2, maxIterations = 3),
        tasks = tasks.toList(),
    )

    private fun engineFor(
        engineScope: CoroutineScope,
        saved: MutableList<String> = mutableListOf(),
        initial: SwarmRun? = null,
        prefix: String = "n",
        send: (String) -> kotlinx.coroutines.flow.Flow<AgentEvent>,
    ): SwarmEngine {
        var seq = 0
        return SwarmEngine(
            send = { send(extractTaskId(it)) },
            scope = engineScope,
            ids = { "$prefix${seq++}" },
            clock = clockGen(),
            persist = {
                saved += SwarmCodec.encodeRun(it)
                true
            },
            initialRun = initial,
        )
    }

    private val approve = AgentEvent.Completed("""{"verdict":"approve"}""")
    private val reject = AgentEvent.Completed("""{"verdict":"reject","objections":["falta X"]}""")

    @Test
    fun boostMortoNaVerificacaoRetomaSemRepetirCandidatoNemDesafio() = runTest {
        val engineScope = newEngineScope()
        try {
            val saved = mutableListOf<String>()
            val calls = mutableListOf<String>()
            val plan = planOf(
                SwarmMode.Boost,
                task("CAND", SwarmRole.Candidate),
                task("DES", SwarmRole.Challenger),
                task("VER", SwarmRole.Verifier),
            )
            engineFor(engineScope, saved) { id ->
                calls += id
                when (id) {
                    "CAND" -> flowOf(AgentEvent.Completed("versão ${calls.count { it == "CAND" }}"))
                    "DES" -> flowOf(if (calls.count { it == "DES" } == 1) reject else approve)
                    else -> flow { kotlinx.coroutines.awaitCancellation() }
                }
            }.start(plan)
            advanceUntilIdle()
            assertEquals(listOf("CAND", "DES", "CAND", "DES", "VER"), calls)

            // O disco ainda diz "running": é o que sobra de um processo morto.
            val restored = (SwarmCodec.decodeRun(saved.last()) as Decoded.Ok).value
            calls.clear()
            val second = engineFor(engineScope, initial = restored, prefix = "m") { id ->
                calls += id
                flowOf(approve)
            }
            assertTrue(second.retry("VER"))
            advanceUntilIdle()

            val run = requireNotNull(second.state.value)
            assertEquals(listOf("VER"), calls)
            assertEquals(SwarmOutcome.Complete, run.outcome)
            assertEquals("versão 2", run.finalSummary)
            assertEquals(3, run.reviews.size)
            // A chamada perdida na morte do processo também conta no teto.
            assertEquals(6, run.callsSpent)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun teamworkMortoNaRevisaoNaoRefazOExecutor() = runTest {
        val engineScope = newEngineScope()
        try {
            val saved = mutableListOf<String>()
            val calls = mutableListOf<String>()
            engineFor(engineScope, saved) { id ->
                calls += id
                if (id == "EXE") flowOf(AgentEvent.Completed("artefato")) else flow { kotlinx.coroutines.awaitCancellation() }
            }.start(planOf(SwarmMode.Teamwork, task("EXE", SwarmRole.Executor), task("REV", SwarmRole.Reviewer)))
            advanceUntilIdle()
            val restored = (SwarmCodec.decodeRun(saved.last()) as Decoded.Ok).value
            calls.clear()
            val second = engineFor(engineScope, initial = restored, prefix = "m") { id ->
                calls += id
                flowOf(approve)
            }
            assertTrue(second.retry("REV"))
            advanceUntilIdle()
            assertEquals(listOf("REV"), calls)
            assertEquals(SwarmOutcome.Complete, second.state.value?.outcome)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun respostaDoDonoPedeSoNovoArbitro() = runTest {
        val engineScope = newEngineScope()
        try {
            val calls = mutableListOf<String>()
            val engine = engineFor(engineScope) { id ->
                calls += id
                if (id != "ARB") {
                    flowOf(AgentEvent.Completed("tese $id"))
                } else {
                    flowOf(if (calls.count { it == "ARB" } == 1) AgentEvent.Completed("""{"verdict":"tie","question":"Prazo ou custo?"}""") else approve)
                }
            }
            engine.start(planOf(SwarmMode.Debate, task("H1", SwarmRole.Debater), task("H2", SwarmRole.Debater), task("ARB", SwarmRole.Arbiter)))
            advanceUntilIdle()
            assertEquals("Prazo ou custo?", engine.state.value?.pendingQuestion)
            calls.clear()
            calls += "ARB"
            assertTrue(engine.answer("Prazo"))
            advanceUntilIdle()
            assertEquals(listOf("ARB", "ARB"), calls)
            assertEquals(SwarmOutcome.Complete, engine.state.value?.outcome)
            assertEquals(listOf("Prazo"), engine.state.value?.ownerAnswers)
            assertFalse(engine.answer("de novo"))
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun resultadoIncertoNaoVoltaPelaRetomadaEExcecaoDoTransporteNaoDerrubaOEscopo() = runTest {
        val engineScope = newEngineScope()
        try {
            var calls = 0
            val engine = engineFor(engineScope) {
                calls++
                flow {
                    emit(AgentEvent.Started)
                    throw java.io.IOException("queda")
                }
            }
            engine.start(planOf(SwarmMode.Boost, task("CAND", SwarmRole.Candidate), task("DES", SwarmRole.Challenger)))
            advanceUntilIdle()
            assertEquals(SwarmTaskStatus.Uncertain, engine.state.value?.status)
            assertFalse(engine.resume())
            advanceUntilIdle()
            assertEquals(1, calls)
            assertTrue(engineScope.coroutineContext[Job]!!.isActive)
            assertTrue(engine.retry("CAND"))
            // Com a execução andando, outro toque não abre um segundo orquestrador.
            assertFalse(engine.retry("CAND"))
            advanceUntilIdle()
            assertEquals(2, calls)
        } finally {
            engineScope.cancel()
        }
    }

    @Test
    fun pausarERetomarRepetidasVezesNaoFuraOTetoDeChamadas() = runTest {
        val engineScope = newEngineScope()
        try {
            var calls = 0
            val engine = engineFor(engineScope) {
                calls++
                flow { kotlinx.coroutines.awaitCancellation() }
            }
            engine.start(planOf(SwarmMode.Parallel, task("A"), maxCalls = 2))
            repeat(4) {
                advanceUntilIdle()
                engine.pause()
                advanceUntilIdle()
                engine.resume()
            }
            advanceUntilIdle()
            assertEquals(2, calls)
            assertEquals(SwarmOutcome.Partial, engine.state.value?.outcome)
        } finally {
            engineScope.cancel()
        }
    }
}
