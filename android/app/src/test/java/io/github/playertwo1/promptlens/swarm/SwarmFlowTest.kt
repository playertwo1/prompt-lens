package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.history.Decoded
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

/** S9 (CPS9): interromper antes do envio, depois do efeito e depois do recibo sem repetir a chamada. */
@OptIn(ExperimentalCoroutinesApi::class)
class SwarmFlowTest {
    @get:Rule val folder = TemporaryFolder()

    private val account = AccountRef("simulado", "conta-a", null)
    private val atlas = SwarmProject("p1", "Atlas")
    private val ok: () -> Flow<AgentEvent> = { flowOf(AgentEvent.Completed("ok")) }
    private val silent: () -> Flow<AgentEvent> = { flow { awaitCancellation() } }

    private fun task(id: String, vararg dependsOn: String) = SwarmTaskSpec(
        id = id,
        title = id,
        role = SwarmRole.Worker,
        account = account,
        modelId = "m",
        dependsOn = dependsOn.toList(),
    )

    private fun plan(vararg tasks: SwarmTaskSpec = arrayOf(task("A"), task("B", "A"))) = SwarmPlan(
        "p",
        1,
        SwarmMode.Parallel,
        "objetivo",
        budget = SwarmBudget(4, 1, 1),
        tasks = tasks.toList(),
        projectName = atlas.name,
        projectId = atlas.id,
    )

    /** Um processo novo sobre a mesma pasta, com o projeto do plano aberto. */
    private inner class Process(
        test: TestScope,
        dir: File,
        name: String,
        var reply: () -> Flow<AgentEvent> = ok,
        retired: Boolean = false,
    ) {
        val sent = mutableListOf<AgentRequest>()
        val scope = CoroutineScope(StandardTestDispatcher(test.testScheduler) + Job())
        private var seq = 0
        val hub = SwarmHub(
            scope = scope,
            store = SwarmRunStore(dir),
            send = {
                sent += it
                reply()
            },
            isUsable = { true },
            redact = { it },
            ids = { "$name${seq++}" },
            io = StandardTestDispatcher(test.testScheduler),
            isRetired = { _, _ -> retired },
        ).also { it.project = atlas }

        suspend fun start(plan: SwarmPlan = plan()): String {
            hub.setDraft(SwarmDraft(plan))
            return (hub.start() as SwarmHub.Result.Started).id
        }

        fun run(id: String) = hub.runs.value.getValue(id)

        fun status(id: String, task: String) = run(id).tasks.getValue(task).status
    }

    @Test
    fun gravaOPassoAntesDeEnviar() = runTest {
        val scope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        var sends = 0
        val saved = mutableListOf<Pair<Int, String>>()
        val engine = SwarmEngine(
            send = {
                sends++
                ok()
            },
            scope = scope,
            ids = { "i${saved.size}-$sends" },
            clock = { 7L },
            persist = {
                saved += sends to SwarmCodec.encodeRun(it)
                true
            },
        )
        assertTrue(engine.start(plan(task("A"))))
        advanceUntilIdle()

        val (sendsAtSave, json) = saved.first()
        assertEquals(0, sendsAtSave)
        val run = (SwarmCodec.decodeRun(json) as Decoded.Ok).value
        // Lido depois de uma queda neste ponto: não dá para saber se saiu.
        assertEquals(SwarmTaskStatus.Uncertain, run.tasks.getValue("A").status)
        assertEquals("p1", run.plan.projectId)
        assertEquals(1, run.plan.version)
        assertEquals(listOf(emptyList<String>()), run.plan.tasks.map { it.dependsOn })
        assertTrue(run.tasks.getValue("A").attempts.single().requestId.isNotEmpty())
        scope.cancel()
    }

    @Test
    fun semGravarNadaSai() = runTest {
        // Uma pasta que é um arquivo: toda gravação falha.
        val process = Process(this, folder.newFile(), "um")
        val id = process.start()
        advanceUntilIdle()

        assertEquals(0, process.sent.size)
        assertEquals(0, process.run(id).callsSpent)
        assertEquals("storage_unavailable", process.run(id).tasks.getValue("A").lastFailure)
        process.scope.cancel()
    }

    @Test
    fun efeitoSemReciboSaiUmaVezEEsperaAPessoa() = runTest {
        val dir = folder.newFolder()
        val first = Process(this, dir, "um", silent)
        val id = first.start()
        advanceUntilIdle()
        assertEquals(1, first.sent.size)
        first.scope.cancel()

        val second = Process(this, dir, "dois")
        repeat(2) { second.hub.restore(0) }
        advanceUntilIdle()
        assertEquals(SwarmTaskStatus.Uncertain, second.status(id, "A"))

        listOf(SwarmProject("p2", "Outro"), null).forEach {
            second.hub.project = it
            assertFalse(second.hub.resume(id))
            assertFalse(second.hub.retry(id, "A"))
        }
        second.hub.project = atlas
        assertTrue(second.hub.resume(id))
        advanceUntilIdle()
        assertEquals("nada repete sozinho", 0, second.sent.size)

        assertTrue(second.hub.retry(id, "A"))
        assertFalse("o segundo executor é recusado", second.hub.retry(id, "A"))
        assertFalse(second.hub.resume(id))
        advanceUntilIdle()
        assertEquals(2, second.sent.size)
        assertEquals(SwarmOutcome.Complete, second.run(id).outcome)
        second.scope.cancel()
    }

    @Test
    fun depoisDoReciboAbrirDuasVezesNaoRepete() = runTest {
        val dir = folder.newFolder()
        val first = Process(this, dir, "um")
        val id = first.start()
        advanceUntilIdle()
        assertEquals(2, first.sent.size)
        first.scope.cancel()

        listOf("dois", "tres").forEach { name ->
            val next = Process(this, dir, name)
            next.hub.restore(0)
            advanceUntilIdle()
            assertFalse(next.hub.resume(id))
            assertFalse(next.hub.retry(id, "A"))
            val receipt = next.run(id).tasks.getValue("A").attempts.single()
            assertEquals(SwarmTaskStatus.Completed, receipt.status)
            assertNotNull(receipt.finishedAt)
            assertTrue(receipt.requestId.startsWith("um"))
            assertEquals(0, next.sent.size)
            next.scope.cancel()
        }
    }

    @Test
    fun modeloRetiradoNaoRecebeChamada() = runTest {
        val process = Process(this, folder.newFolder(), "um", retired = true)
        val id = process.start()
        advanceUntilIdle()

        assertEquals(0, process.sent.size)
        assertEquals(SwarmHub.BLOCK_MODEL, process.run(id).tasks.getValue("A").lastFailure)
        process.scope.cancel()
    }

    @Test
    fun repetirUmaEtapaSoRefazOQueDependeDela() = runTest {
        var calls = 0
        val process = Process(this, folder.newFolder(), "um", {
            flowOf(if (calls++ == 0) AgentEvent.Failed(AgentFailure.Offline) else AgentEvent.Completed("ok"))
        })
        val id = process.start(plan(task("A"), task("B"), task("C", "A")))
        advanceUntilIdle()
        val kept = process.run(id).latestValidArtifact("B")
        assertNotNull(kept)

        assertTrue(process.hub.retry(id, "A"))
        advanceUntilIdle()
        assertEquals(4, process.sent.size) // A, B, A de novo e C
        assertEquals(kept, process.run(id).latestValidArtifact("B"))
        process.scope.cancel()
    }

    @Test
    fun execucaoGuardadaSemProjetoIdValePeloNome() {
        val old = plan().copy(projectId = null)
        assertNull((SwarmCodec.decodePlan(SwarmCodec.encodePlan(old)) as Decoded.Ok).value.projectId)
        assertFalse("projectId" in SwarmCodec.encodePlan(old))
        assertTrue(old.belongsTo(SwarmProject("x", "Atlas")))
        assertFalse(old.belongsTo(SwarmProject("x", "Outro")))
        assertFalse(old.belongsTo(null))
        assertTrue(old.copy(projectName = null).belongsTo(null))
    }
}
