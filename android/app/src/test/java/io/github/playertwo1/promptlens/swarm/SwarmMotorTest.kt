package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.sources.SourceCheck
import io.github.playertwo1.promptlens.sources.SourceGate
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** Motor, hub, armazenamento e montagem de planos: os casos de borda. */
@OptIn(ExperimentalCoroutinesApi::class)
class SwarmMotorTest {
    @get:Rule val folder = TemporaryFolder()

    private val accountA = AccountRef("simulado", "conta-a", null)
    private val accountB = AccountRef("simulado", "conta-b", null)
    private val approve = AgentEvent.Completed("""{"verdict":"approve"}""")
    private val reject = AgentEvent.Completed("""{"verdict":"reject","objections":["falta X"]}""")

    private fun TestScope.engineScope() = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())

    private fun idOf(request: AgentRequest) = request.system.orEmpty().substringAfter("Tarefa: ").lineSequence().first().trim()

    private fun task(id: String, role: SwarmRole = SwarmRole.Worker, dependsOn: List<String> = emptyList()) = SwarmTaskSpec(id = id, title = id, role = role, account = accountA, modelId = "m", dependsOn = dependsOn)

    /** Plano com a equipe padrão do modo; o título de cada tarefa é o próprio id. */
    private fun crew(mode: SwarmMode): SwarmPlan {
        var seq = 0
        val base = SwarmPlan("p", 1, mode, "Objetivo", budget = SwarmBudget(1, 1, 1), tasks = emptyList())
        val plan = crewPlan(base, mode, SwarmSeat(accountA, "m"), { "t${seq++}" }) { _, _ -> "" }
        return plan.copy(tasks = plan.tasks.map { it.copy(title = it.id) })
    }

    private fun engine(
        scope: CoroutineScope,
        calls: MutableList<String>,
        reply: (String) -> Flow<AgentEvent>,
    ): SwarmEngine {
        var seq = 0
        return SwarmEngine(
            send = {
                val id = idOf(it)
                calls += id
                reply(id)
            },
            scope = scope,
            ids = { "n${seq++}" },
            clock = { seq.toLong() },
            persist = { true },
        )
    }

    private fun SwarmEngine.run() = requireNotNull(state.value)

    @Test
    fun debateComUmaHipoteseFalhaNaoEscondeAFalhaNaCritica() = runTest {
        val scope = engineScope()
        try {
            val calls = mutableListOf<String>()
            var fail = true
            val engine = engine(scope, calls) { id ->
                when (id) {
                    "t0" -> if (fail) flowOf(AgentEvent.Failed(AgentFailure.Offline)) else flowOf(AgentEvent.Completed("tese 0"))
                    "t2" -> flowOf(approve)
                    else -> flowOf(AgentEvent.Completed("tese 1"))
                }
            }
            engine.start(crew(SwarmMode.Debate))
            advanceUntilIdle()
            assertEquals(1, calls.count { it == "t0" })
            assertEquals(SwarmTaskStatus.Failed, engine.run().tasks.getValue("t0").status)
            assertEquals(SwarmOutcome.Partial, engine.run().outcome)
            // Sem as duas propostas não há debate: ninguém critica nem julga.
            assertEquals(listOf("t0", "t1"), calls.sorted())
            assertEquals(SwarmTaskStatus.Blocked, engine.run().tasks.getValue("t2").status)

            fail = false
            calls.clear()
            assertTrue(engine.retry("t0"))
            advanceUntilIdle()
            assertEquals(listOf("t0", "t0", "t1", "t2"), calls.sorted())
            assertEquals(SwarmOutcome.Complete, engine.run().outcome)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun debateDeTresRepeteSoAPropostaPedidaECabeNoLimite() = runTest {
        val scope = engineScope()
        try {
            val calls = mutableListOf<String>()
            var down = setOf("a", "b")
            val base = crew(SwarmMode.Debate)
            val debater = base.tasks.first()
            val plan = base.copy(
                tasks = listOf("a", "b", "c").map { debater.copy(id = it, title = it) } +
                    base.tasks.last().copy(id = "arb", title = "arb", dependsOn = listOf("a", "b", "c")),
            ).let { it.copy(budget = it.budget.copy(maxCalls = estimateCalls(it))) }
            val engine = engine(scope, calls) { id ->
                when {
                    id in down -> flowOf(AgentEvent.Failed(AgentFailure.Offline))
                    id == "arb" -> flowOf(approve)
                    else -> flowOf(AgentEvent.Completed("tese $id"))
                }
            }
            assertTrue(engine.start(plan))
            advanceUntilIdle()
            down = emptySet()
            calls.clear()

            assertTrue(engine.retry("a"))
            advanceUntilIdle()
            // B falhou também e não foi pedido: não volta sozinho e segura o árbitro.
            assertEquals(listOf("a"), calls)
            assertEquals(SwarmTaskStatus.Failed, engine.run().tasks.getValue("b").status)
            assertEquals(SwarmTaskStatus.Blocked, engine.run().tasks.getValue("arb").status)

            assertTrue(engine.retry("b"))
            advanceUntilIdle()
            assertEquals(listOf("a", "a", "arb", "b", "b", "c"), calls.sorted())
            assertEquals(SwarmOutcome.Complete, engine.run().outcome)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun parecerSobreOutraVersaoNaoConcluiParaleloNemDebate() = runTest {
        val scope = engineScope()
        try {
            val stale = AgentEvent.Completed("""{"verdict":"approve","artifactVersion":2}""")
            listOf(SwarmMode.Parallel, SwarmMode.Debate).forEach { mode ->
                val plan = crew(mode)
                val judge = plan.tasks.last().id
                val engine = engine(scope, mutableListOf()) { id -> flowOf(if (id == judge) stale else AgentEvent.Completed("texto $id")) }
                engine.start(plan)
                advanceUntilIdle()
                assertTrue(engine.run().reviews.single().invalidated)
                assertEquals(SwarmOutcome.Partial, engine.run().outcome)
            }
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun parecerDescartadoAindaPermiteOutraRodada() = runTest {
        val scope = engineScope()
        try {
            listOf(SwarmMode.Teamwork, SwarmMode.Boost).forEach { mode ->
                val plan = crew(mode)
                val producers = plan.tasks.filter { it.role.produces }.map { it.id }
                var stale = true
                var text = 0
                val engine = engine(scope, mutableListOf()) { id ->
                    val verdict = if (stale) """{"verdict":"approve","artifactVersion":99}""" else """{"verdict":"approve"}"""
                    flowOf(AgentEvent.Completed(if (id in producers) "texto ${text++}" else verdict))
                }
                engine.start(plan)
                advanceUntilIdle()
                val run = engine.run()
                assertEquals(SwarmOutcome.Partial, run.outcome)
                assertTrue(run.openObjections().isEmpty())
                assertTrue(plan.tasks.any { run.discardedReview(it.id) != null })
                stale = false
                assertTrue(engine.addRound())
                advanceUntilIdle()
                assertEquals(SwarmOutcome.Complete, engine.run().outcome)
                assertFalse(canAddRound(engine.run()))
            }
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun parcialDoParaleloJuntaAsEntregasNaOrdemDoPlano() = runTest {
        val scope = engineScope()
        try {
            val base = crew(SwarmMode.Parallel)
            val worker = base.tasks.first()
            val plan = base.copy(
                budget = base.budget.copy(maxCalls = 5, maxConcurrency = 3),
                tasks = listOf("a", "b", "c").map { worker.copy(id = it, title = it) } +
                    base.tasks.first { it.role == SwarmRole.Integrator }.copy(id = "int", title = "int", dependsOn = listOf("a", "b", "c")),
            )
            val late = CompletableDeferred<Unit>()
            val engine = engine(scope, mutableListOf()) { id ->
                when (id) {
                    "a" -> flow {
                        late.await()
                        emit(AgentEvent.Completed("texto a"))
                    }
                    "b" -> flowOf(AgentEvent.Failed(AgentFailure.Offline))
                    else -> flowOf(AgentEvent.Completed("texto $id"))
                }
            }
            assertTrue(engine.start(plan))
            advanceUntilIdle()
            late.complete(Unit)
            advanceUntilIdle()
            assertEquals("texto a\n\ntexto c", engine.run().finalSummary)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun repetirDepoisDaPausaTambemRetomaOQueFicouParado() = runTest {
        val scope = engineScope()
        try {
            val calls = mutableListOf<String>()
            var hang = true
            val plan = crew(SwarmMode.Parallel).let { it.copy(tasks = listOf(task("a"), task("b"))) }
            val engine = engine(scope, calls) { id ->
                when {
                    !hang -> flowOf(AgentEvent.Completed("texto $id"))
                    id == "a" -> flowOf(AgentEvent.Failed(AgentFailure.Offline))
                    else -> flow { awaitCancellation() }
                }
            }
            engine.start(plan)
            advanceUntilIdle()
            engine.pause()
            hang = false
            assertTrue(engine.retry("a"))
            advanceUntilIdle()
            assertEquals(listOf("a", "a", "b", "b"), calls.sorted())
            assertEquals(SwarmOutcome.Complete, engine.run().outcome)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun hipotesesNaoSeVeemAntesDaCritica() = runTest {
        val scope = engineScope()
        try {
            val prompts = mutableListOf<Pair<String, String>>()
            var seq = 0
            val engine = SwarmEngine(
                send = { request ->
                    val id = idOf(request)
                    prompts += id to request.history.last().text
                    flowOf(if (id == "t2") approve else AgentEvent.Completed("TESE_$id"))
                },
                scope = scope,
                ids = { "n${seq++}" },
                clock = { 1L },
                persist = { true },
            )
            engine.start(crew(SwarmMode.Debate))
            advanceUntilIdle()
            prompts.take(2).forEach { assertFalse(it.second.contains("TESE_")) }
            val critiques = prompts.subList(2, 4).toMap()
            assertTrue(critiques.getValue("t0").contains("TESE_t1"))
            assertFalse(critiques.getValue("t0").contains("TESE_t0"))
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun responderPerguntaFuncionaComOLimiteDaEquipePadrao() = runTest {
        val scope = engineScope()
        try {
            val calls = mutableListOf<String>()
            val engine = engine(scope, calls) { id ->
                when {
                    id != "t2" -> flowOf(AgentEvent.Completed("tese $id"))
                    calls.count { it == "t2" } == 1 -> flowOf(AgentEvent.Completed("""{"verdict":"tie","question":"Qual?"}"""))
                    else -> flowOf(approve)
                }
            }
            val plan = crew(SwarmMode.Debate)
            engine.start(plan)
            advanceUntilIdle()
            assertEquals(estimateCalls(plan), calls.size)
            assertTrue(engine.answer("A"))
            advanceUntilIdle()
            assertEquals(estimateCalls(plan) + 1, calls.size)
            assertEquals(estimateCalls(plan) + 1, engine.run().plan.budget.maxCalls)
            assertEquals(SwarmOutcome.Complete, engine.run().outcome)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun repetirRamoFalhoConcluiMesmoComOLimiteJusto() = runTest {
        val scope = engineScope()
        try {
            val calls = mutableListOf<String>()
            var fail = true
            val engine = engine(scope, calls) { id ->
                if (id == "t1" && fail) {
                    flowOf(AgentEvent.Failed(AgentFailure.Offline))
                } else {
                    flowOf(if (id == "t3") approve else AgentEvent.Completed("ok $id"))
                }
            }
            engine.start(crew(SwarmMode.Parallel))
            advanceUntilIdle()
            assertEquals(SwarmTaskStatus.Blocked, engine.run().tasks.getValue("t2").status)
            fail = false
            calls.clear()
            assertTrue(engine.retry("t1"))
            advanceUntilIdle()
            assertEquals(listOf("t1", "t2", "t3"), calls)
            assertEquals(SwarmOutcome.Complete, engine.run().outcome)
            assertEquals(5, engine.run().plan.budget.maxCalls)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun retomarRespeitaOLimiteERepetirConcluiOQueFaltou() = runTest {
        val scope = engineScope()
        try {
            val calls = mutableListOf<String>()
            var stuck = true
            val engine = engine(scope, calls) { id ->
                when {
                    id == "t1" && stuck -> flow { awaitCancellation() }
                    id == "t3" -> flowOf(approve)
                    else -> flowOf(AgentEvent.Completed("ok $id"))
                }
            }
            engine.start(crew(SwarmMode.Parallel))
            advanceUntilIdle()
            engine.pause()
            stuck = false
            calls.clear()
            assertTrue(engine.resume())
            advanceUntilIdle()
            // A chamada cortada pela pausa já foi enviada e conta: retomar não passa do limite aceito.
            assertEquals(listOf("t1", "t2"), calls)
            assertEquals(4, engine.run().callsSpent)
            assertEquals(SwarmOutcome.Partial, engine.run().outcome)
            assertTrue(engine.retry("t3"))
            advanceUntilIdle()
            assertEquals(SwarmOutcome.Complete, engine.run().outcome)
            assertEquals(5, engine.run().callsSpent)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun pausarAntesDaRedeDevolveACota() = runTest {
        val scope = engineScope()
        try {
            var sent = 0
            var seq = 0
            val checking = CompletableDeferred<String?>()
            val engine = SwarmEngine(
                send = {
                    sent++
                    flowOf(AgentEvent.Completed("ok"))
                },
                scope = scope,
                ids = { "n${seq++}" },
                clock = { 1 },
                persist = { true },
                blocked = { _, _ -> checking.await() },
            )
            engine.start(crew(SwarmMode.Parallel))
            advanceUntilIdle()
            assertEquals(2, engine.run().callsSpent)
            engine.pause()
            advanceUntilIdle()
            assertEquals(0, sent)
            assertEquals(0, engine.run().callsSpent)
        } finally {
            scope.cancel()
        }
    }

    /** Como na thread principal do app: o cancelamento executa a limpeza da chamada na mesma hora. */
    @Test
    fun pausarOuCancelarNaThreadDoMotorTambemDevolveACota() = runTest {
        listOf(SwarmEngine::pause, SwarmEngine::cancel).forEach { stop ->
            val scope = CoroutineScope(UnconfinedTestDispatcher(testScheduler) + Job())
            var seq = 0
            val engine = SwarmEngine(
                send = { flowOf(AgentEvent.Completed("ok")) },
                scope = scope,
                ids = { "n${seq++}" },
                clock = { 1 },
                persist = { true },
                blocked = { _, _ -> awaitCancellation() },
            )
            engine.start(crew(SwarmMode.Parallel))
            assertEquals(2, engine.run().callsSpent)
            stop(engine)
            advanceUntilIdle()
            assertEquals(0, engine.run().callsSpent)
            scope.cancel()
        }
    }

    @Test
    fun semConseguirMascararNadaSaiEACotaVolta() = runTest {
        val scope = engineScope()
        try {
            var sent = 0
            var seq = 0
            val engine = SwarmEngine(
                send = {
                    sent++
                    flowOf(AgentEvent.Completed("ok"))
                },
                scope = scope,
                ids = { "n${seq++}" },
                clock = { 1 },
                persist = { true },
                redact = { error("falhou") },
            )
            engine.start(crew(SwarmMode.Parallel))
            advanceUntilIdle()
            assertEquals(0, sent)
            assertEquals(0, engine.run().callsSpent)
            assertEquals("mask_failed", engine.run().tasks.getValue("t0").lastFailure)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun rodadaExtraDepoisDeSemProgressoFazChamadaNova() = runTest {
        val scope = engineScope()
        try {
            val calls = mutableListOf<String>()
            var fixed = false
            val engine = engine(scope, calls) { id ->
                when (id) {
                    "t0" -> flowOf(AgentEvent.Completed(if (fixed) "corrigido" else "igual"))
                    else -> flowOf(if (fixed) approve else reject)
                }
            }
            engine.start(crew(SwarmMode.Boost))
            advanceUntilIdle()
            assertEquals(SwarmOutcome.Partial, engine.run().outcome)
            assertTrue(canAddRound(engine.run()))
            fixed = true
            calls.clear()
            assertTrue(engine.addRound())
            advanceUntilIdle()
            assertEquals(listOf("t0", "t1", "t2"), calls)
            assertEquals(SwarmOutcome.Complete, engine.run().outcome)
            assertFalse(engine.addRound())
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun cancelarExecucaoEncerradaNaoApagaOResultado() = runTest {
        val scope = engineScope()
        try {
            val engine = engine(scope, mutableListOf()) { flowOf(AgentEvent.Completed("ok")) }
            engine.start(SwarmPlan("p", 1, SwarmMode.Parallel, "o", budget = SwarmBudget(1, 1, 1), tasks = listOf(task("A"))))
            advanceUntilIdle()
            engine.cancel()
            assertEquals(SwarmTaskStatus.Completed, engine.run().status)
            assertEquals(SwarmOutcome.Complete, engine.run().outcome)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun equipesPadraoSaoValidasEEstimativaEOPiorCasoDoMotor() = runTest {
        val scope = engineScope()
        try {
            SwarmMode.entries.forEach { mode ->
                val plan = crew(mode)
                assertEquals(mode.name, emptyList<PlanValidationError>(), validatePlan(plan))
                val calls = mutableListOf<String>()
                val seen = HashMap<String, Int>()
                // Pior caso: cada revisor rejeita uma vez antes de aprovar.
                val engine = engine(scope, calls) { id ->
                    val role = plan.tasks.first { it.id == id }.role
                    val n = (seen[id] ?: 0) + 1
                    seen[id] = n
                    val bad = when (mode) {
                        SwarmMode.Boost -> role == SwarmRole.Verifier && n == 1
                        SwarmMode.Teamwork -> role == SwarmRole.Reviewer && n % 2 == 1
                        else -> false
                    }
                    if (role.produces || role == SwarmRole.Integrator) {
                        flowOf(AgentEvent.Completed("$id v$n"))
                    } else {
                        flowOf(if (bad) reject else approve)
                    }
                }
                engine.start(plan)
                advanceUntilIdle()
                assertEquals(mode.name, estimateCalls(plan), calls.size)
                assertEquals(mode.name, SwarmOutcome.Complete, engine.run().outcome)
            }
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun estimativaDoDebateComCriticoContaUmaChamadaPorCritico() {
        val plan = crew(SwarmMode.Debate)
        assertEquals(4, estimateCalls(plan.copy(tasks = plan.tasks + task("c", SwarmRole.Critic))))
    }

    @Test
    fun entregasRespeitamLimitesEDependencias() {
        SwarmMode.entries.forEach { mode ->
            var plan = crew(mode)
            repeat(10) { plan = plan.withDelivery("x$it", "x$it") }
            assertEquals(mode.name, mode.deliveries().last, plan.tasks.count { it.role.produces })
            assertEquals(emptyList<PlanValidationError>(), validatePlan(plan))
            plan.tasks.filter { it.role.produces }.map { it.id }.forEach { plan = plan.withoutDelivery(it) }
            assertEquals(mode.name, mode.deliveries().first, plan.tasks.count { it.role.produces })
            assertEquals(emptyList<PlanValidationError>(), validatePlan(plan.relinked()))
        }
    }

    // Hub

    private val context = SwarmContext(SourceAttachmentId("fonte", false, "n").encode(), "doc", "texto secreto")

    private inner class HubRig(test: TestScope, val dir: File = folder.newFolder()) {
        val scope = test.engineScope()
        val io = StandardTestDispatcher(test.testScheduler)
        val store = SwarmRunStore(dir)
        val sent = mutableListOf<AgentRequest>()
        var usable: (AccountRef) -> Boolean = { true }
        var gate = SourceCheck.Ok
        var now = 1_000L
        var reply: () -> Flow<AgentEvent> = { flowOf(AgentEvent.Completed("ok")) }
        private var seq = 0
        val hub = SwarmHub(
            scope = scope, store = store, send = {
                sent += it
                reply()
            }, isUsable = { usable(it) },
            sourceGate = SourceGate { gate }, redact = { it }, clock = { now }, ids = { "h${seq++}" }, io = io,
        )

        fun plan(vararg ids: String = arrayOf("A"), material: List<SwarmContext> = emptyList()) = SwarmPlan(
            "p",
            1,
            SwarmMode.Parallel,
            "o",
            budget = SwarmBudget(ids.size, 2, 1),
            tasks = ids.map { task(it) },
            context = material,
        )

        suspend fun start(plan: SwarmPlan = plan(), private: Boolean = false): String {
            hub.setDraft(SwarmDraft(plan, isPrivate = private))
            return (hub.start() as SwarmHub.Result.Started).id
        }

        fun run(id: String) = hub.runs.value.getValue(id)

        fun files() = dir.listFiles().orEmpty().toList()
    }

    private fun hubTest(block: suspend TestScope.(HubRig) -> Unit) = runTest {
        val rig = HubRig(this)
        try {
            block(rig)
        } finally {
            rig.scope.cancel()
        }
    }

    @Test
    fun inicioRecusaCadaCasoEDoisToquesIniciamUmaVez() = hubTest { rig ->
        suspend fun refused(draft: SwarmDraft?): SwarmStart {
            rig.hub.setDraft(draft)
            return (rig.hub.start() as SwarmHub.Result.Refused).reason
        }
        assertEquals(SwarmStart.InvalidPlan, refused(null))
        assertEquals(SwarmStart.InvalidPlan, refused(SwarmDraft(rig.plan().copy(goal = " "))))
        val two = rig.plan("A", "B").let { it.copy(tasks = listOf(it.tasks[0], it.tasks[1].copy(account = accountB))) }
        assertEquals(SwarmStart.NeedsConsent, refused(SwarmDraft(two)))
        // Aceitar uma conta não vale para a outra.
        assertEquals(SwarmStart.NeedsConsent, refused(SwarmDraft(two, consented = setOf(accountA))))
        rig.usable = { false }
        assertEquals(SwarmStart.AccountUnavailable, refused(SwarmDraft(rig.plan())))
        rig.usable = { true }
        rig.gate = SourceCheck.Unconfirmed
        assertEquals(SwarmStart.SourceBlocked, refused(SwarmDraft(rig.plan(material = listOf(context)))))
        rig.gate = SourceCheck.Ok
        advanceUntilIdle()
        assertTrue(rig.sent.isEmpty())

        rig.hub.setDraft(SwarmDraft(rig.plan()))
        val first = async { rig.hub.start() }
        val second = async { rig.hub.start() }
        val results = listOf(first.await(), second.await())
        advanceUntilIdle()
        assertEquals(1, results.count { it is SwarmHub.Result.Started })
        assertEquals(1, rig.sent.size)
    }

    @Test
    fun execucaoPrivadaNuncaChegaAoDiscoENaoVenceNaRetencao() = hubTest { rig ->
        val id = rig.start(private = true)
        advanceUntilIdle()
        assertTrue(rig.hub.isPrivate(id))
        assertTrue(rig.files().isEmpty())
        rig.now += 40L * 24 * 60 * 60 * 1000
        assertEquals(0, rig.hub.expiredCount(30))
    }

    @Test
    fun apagarDuranteAExecucaoNaoRessuscitaOArquivo() = hubTest { rig ->
        rig.reply = { flow { awaitCancellation() } }
        val id = rig.start()
        advanceUntilIdle()
        assertEquals(1, rig.files().size)
        rig.hub.delete(id)
        advanceUntilIdle()
        assertTrue(rig.files().isEmpty())
        assertNull(rig.hub.runs.value[id])
    }

    @Test
    fun retencaoNaoApagaAQueEstaRodandoERestaurarNaoEnviaNada() = hubTest { rig ->
        val done = rig.start()
        advanceUntilIdle()
        rig.reply = { flow { awaitCancellation() } }
        val running = rig.start()
        advanceUntilIdle()

        // Outro processo lê o mesmo disco: o que estava rodando volta interrompido, sem envio.
        val second = HubRig(this, rig.dir)
        try {
            second.hub.restore(0)
            advanceUntilIdle()
            assertEquals(SwarmTaskStatus.Interrupted, second.run(running).status)
            assertEquals(SwarmTaskStatus.Completed, second.run(done).status)
            assertTrue(second.sent.isEmpty())
        } finally {
            second.scope.cancel()
        }

        rig.now += 40L * 24 * 60 * 60 * 1000
        rig.hub.applyRetention(30)
        advanceUntilIdle()
        assertEquals(setOf(running), rig.hub.runs.value.keys)
    }

    @Test
    fun restaurarAplicaRetencaoAntesDeMostrar() = hubTest { rig ->
        rig.start()
        advanceUntilIdle()
        val second = HubRig(this, rig.dir)
        try {
            second.now += 40L * 24 * 60 * 60 * 1000
            second.hub.restore(30)
            advanceUntilIdle()
            assertTrue(second.hub.runs.value.isEmpty())
            assertTrue(second.files().isEmpty())
        } finally {
            second.scope.cancel()
        }
    }

    @Test
    fun contaOuFonteBloqueadaBarraAntesDaRedeEDevolveACota() = hubTest { rig ->
        listOf(
            SwarmHub.BLOCK_ACCOUNT to { rig.usable = { false } },
            SwarmHub.BLOCK_SOURCE to { rig.gate = SourceCheck.entries.first { it != SourceCheck.Ok && it != SourceCheck.Unconfirmed } },
            SwarmHub.BLOCK_UNCONFIRMED to { rig.gate = SourceCheck.Unconfirmed },
        ).forEach { (reason, block) ->
            rig.usable = { true }
            rig.gate = SourceCheck.Ok
            val id = rig.start(rig.plan(material = listOf(context)))
            block()
            advanceUntilIdle()
            assertEquals(reason, rig.run(id).tasks.getValue("A").lastFailure)
            assertEquals(0, rig.run(id).callsSpent)
        }
        assertTrue(rig.sent.isEmpty())
    }

    @Test
    fun retirarFonteLimpaPlanoExecucoesEArquivo() = hubTest { rig ->
        val id = rig.start(rig.plan(material = listOf(context)))
        advanceUntilIdle()
        rig.hub.setDraft(SwarmDraft(rig.plan(material = listOf(context))))
        rig.hub.dropSources(setOf("fonte"))
        advanceUntilIdle()
        assertEquals("", rig.run(id).plan.context.single().text)
        assertTrue(rig.hub.draft.value!!.plan.context.isEmpty())
        assertFalse(rig.files().single().readText().contains("texto secreto"))
    }

    @Test
    fun fontePerdidaAntesDaLeituraSaiDoArquivoGuardado() = hubTest { rig ->
        rig.start(rig.plan(material = listOf(context)))
        advanceUntilIdle()
        val second = HubRig(this, rig.dir)
        try {
            second.hub.dropSources(setOf("fonte"))
            advanceUntilIdle()
            second.hub.restore(0)
            advanceUntilIdle()
            assertEquals("", second.hub.runs.value.values.single().plan.context.single().text)
            assertFalse(second.files().single().readText().contains("texto secreto"))
            assertTrue(second.sent.isEmpty())
        } finally {
            second.scope.cancel()
        }
    }

    // Armazenamento

    @Test
    fun armazenamentoPreservaOQueNaoLeENaoSaiDaPasta() = hubTest { rig ->
        val id = rig.start()
        advanceUntilIdle()
        val saved = rig.run(id)
        assertEquals(saved, rig.store.load().first.single())

        val broken = File(rig.dir, "quebrado.json").apply { writeText("{nao") }
        val future = File(rig.dir, "futuro.json").apply { writeText("""{"schema":99}""") }
        // Gravação interrompida: sobra o temporário e o arquivo anterior continua valendo.
        val real = rig.files().first { it != broken && it != future }
        val temp = File(rig.dir, "${real.name}.tmp").apply { writeText("""{"schema":1""") }
        val (runs, unreadable) = rig.store.load()
        assertEquals(listOf(saved), runs)
        assertEquals(2, unreadable)
        assertTrue(broken.exists() && future.exists())

        rig.store.delete(id)
        assertFalse(real.exists())
        assertFalse("o temporário guarda o conteúdo apagado", temp.exists())

        assertTrue(rig.store.save(saved.copy(id = "../../fora")))
        assertFalse(File(rig.dir.parentFile, "fora.json").exists())
        assertEquals("../../fora", rig.store.load().first.single().id)
    }
}
