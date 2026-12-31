package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.ui.swarm.SwarmRunActions
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * Opção C (E6 / C0.4): histórico salvo congelado em formato puramente estático somente leitura,
 * com migração idempotente de JSON legado, preservação integral de dados, exclusão local
 * e ausência completa de execução/retomada em [SwarmHub] e [SwarmRunActions].
 */
@OptIn(ExperimentalCoroutinesApi::class)
class SwarmStaticHistoryTest {
    @get:Rule val folder = TemporaryFolder()

    private val account = AccountRef("simulado", "conta-a", null)

    private fun samplePlan(
        id: String = "plan-1",
        mode: SwarmMode = SwarmMode.Debate,
        context: List<SwarmContext> = listOf(SwarmContext("ctx-1", "Spec.md", "Requisitos originais")),
    ) = SwarmPlan(
        id = id,
        version = 1,
        mode = mode,
        goal = "Decidir arquitetura de cache",
        criteria = listOf("Sem perda de dados", "Offline first"),
        budget = SwarmBudget(maxCalls = 6, maxConcurrency = 2, maxIterations = 2),
        tasks = listOf(
            SwarmTaskSpec("A", "Hipótese A", SwarmRole.Debater, "Defender cache local", account, "m1"),
            SwarmTaskSpec("B", "Árbitro", SwarmRole.Arbiter, "Comparar evidências", account, "m2", dependsOn = listOf("A")),
        ),
        context = context,
        projectName = "PromptLens",
        projectId = "proj-1",
    )

    private fun legacyArtifacts(): List<SwarmArtifact> = listOf(
        SwarmArtifact(
            id = "A",
            version = 1,
            taskId = "A",
            authorRole = SwarmRole.Debater,
            account = account,
            modelId = "m1",
            content = "Proposta inicial de cache local",
            createdAt = 100L,
            invalidated = true,
            step = "proposal:1",
        ),
        SwarmArtifact(
            id = "A",
            version = 2,
            taskId = "A",
            authorRole = SwarmRole.Debater,
            account = account,
            modelId = "m1",
            content = "Proposta revisada com invalidação determinística",
            inputRefs = listOf(ArtifactRef("A", 1)),
            createdAt = 200L,
            invalidated = false,
            step = "proposal:2",
        ),
    )

    private fun legacyTasks(status: SwarmTaskStatus): Map<String, SwarmTaskState> {
        val secondStatus = if (status == SwarmTaskStatus.Running) SwarmTaskStatus.Running else SwarmTaskStatus.Interrupted
        return mapOf(
            "A" to SwarmTaskState(
                taskId = "A",
                status = SwarmTaskStatus.Completed,
                attempts = listOf(
                    SwarmAttempt("att-a1", "req-a1", "A", 1, SwarmTaskStatus.Completed, 100L, 200L, artifactId = "A", artifactVersion = 2),
                ),
                latestArtifactId = "A",
                latestArtifactVersion = 2,
            ),
            "B" to SwarmTaskState(
                taskId = "B",
                status = secondStatus,
                attempts = listOf(SwarmAttempt("att-b1", "req-b1", "B", 1, secondStatus, 210L)),
            ),
        )
    }

    private fun legacyRun(
        id: String,
        status: SwarmTaskStatus,
        outcome: SwarmOutcome?,
        paused: Boolean = false,
        updatedAt: Long = 1_000L,
        plan: SwarmPlan = samplePlan(),
    ): SwarmRun {
        val review = SwarmReview(
            id = "B@1",
            taskId = "B",
            reviewerRole = SwarmRole.Arbiter,
            account = account,
            modelId = "m2",
            targetArtifactId = "A",
            targetArtifactVersion = 2,
            verdict = Verdict.NeedsInput,
            objections = listOf("Falta definir limite de memória"),
            question = "Qual o limite máximo em MB?",
            minority = listOf("Cache apenas em memória é mais simples"),
            rawText = """{"verdict":"needs_input","question":"Qual o limite máximo em MB?"}""",
            createdAt = 250L,
        )
        val objection = SwarmObjection(
            id = "obj-1",
            taskId = "B",
            reviewerRole = SwarmRole.Arbiter,
            targetArtifactId = "A",
            targetArtifactVersion = 2,
            message = "Falta definir limite de memória",
            resolved = false,
        )
        return SwarmRun(
            id = id,
            plan = plan,
            status = status,
            outcome = outcome,
            paused = paused,
            callsSpent = 3,
            iterationsUsed = 1,
            tasks = legacyTasks(status),
            artifacts = legacyArtifacts(),
            reviews = listOf(review),
            objections = listOf(objection),
            finalSummary = "Resumo consolidado preservado no histórico",
            pendingQuestion = "Qual o limite máximo em MB?",
            minorityArguments = listOf("Cache apenas em memória é mais simples"),
            ownerAnswers = listOf("Até 50 MB"),
            createdAt = 50L,
            updatedAt = updatedAt,
            archived = false,
        )
    }

    @Test
    fun migracaoCongelaEstadosAtivosDeFormaIdempotenteEPreservaTodosOsDados() = runTest {
        val dir = folder.newFolder()
        val store = SwarmRunStore(dir)

        val running = legacyRun("run-running", SwarmTaskStatus.Running, outcome = null, paused = true)
        val interrupted = legacyRun("run-interrupted", SwarmTaskStatus.Interrupted, SwarmOutcome.Interrupted, paused = true)
        val needsInput = legacyRun("run-needs-input", SwarmTaskStatus.Completed, SwarmOutcome.NeedsInput, paused = false)

        // Grava JSON legado (sem archived=true e com status ativos).
        assertTrue(store.save(running))
        assertTrue(store.save(interrupted))
        assertTrue(store.save(needsInput))

        // Primeira leitura: congela e migra no disco.
        val (loadedFirst, unreadableFirst) = store.load()
        assertEquals(0, unreadableFirst)
        assertEquals(3, loadedFirst.size)

        val byId = loadedFirst.associateBy { it.id }

        val frozenRunning = byId.getValue("run-running")
        assertTrue(frozenRunning.archived)
        assertFalse(frozenRunning.paused)
        assertEquals(SwarmTaskStatus.Interrupted, frozenRunning.status)
        assertEquals(SwarmOutcome.Interrupted, frozenRunning.outcome)
        assertEquals(SwarmTaskStatus.Uncertain, frozenRunning.tasks.getValue("B").status)
        assertEquals(SwarmTaskStatus.Uncertain, frozenRunning.tasks.getValue("B").attempts.single().status)

        val frozenInterrupted = byId.getValue("run-interrupted")
        assertTrue(frozenInterrupted.archived)
        assertFalse(frozenInterrupted.paused)
        assertEquals(SwarmTaskStatus.Interrupted, frozenInterrupted.status)
        assertEquals(SwarmOutcome.Interrupted, frozenInterrupted.outcome)

        val frozenNeedsInput = byId.getValue("run-needs-input")
        assertTrue(frozenNeedsInput.archived)
        assertFalse(frozenNeedsInput.paused)
        assertEquals(SwarmTaskStatus.Completed, frozenNeedsInput.status)
        assertEquals(SwarmOutcome.Interrupted, frozenNeedsInput.outcome)

        // Preservação integral de artefatos, versões/diffs, pareceres, objeções, texto final e metadados.
        assertEquals(2, frozenNeedsInput.artifacts.size)
        assertEquals(listOf(ArtifactRef("A", 1)), frozenNeedsInput.artifacts[1].inputRefs)
        assertEquals("Proposta revisada com invalidação determinística", frozenNeedsInput.artifacts[1].content)
        assertEquals(1, frozenNeedsInput.reviews.size)
        assertEquals(1, frozenNeedsInput.objections.size)
        assertEquals("Resumo consolidado preservado no histórico", frozenNeedsInput.finalSummary)
        assertEquals("Qual o limite máximo em MB?", frozenNeedsInput.pendingQuestion)
        assertEquals(listOf("Cache apenas em memória é mais simples"), frozenNeedsInput.minorityArguments)
        assertEquals(listOf("Até 50 MB"), frozenNeedsInput.ownerAnswers)

        // Idempotência: re-congelar ou recarregar do disco produz exatamente o mesmo estado e não regrava.
        val snapshotsBefore = dir.listFiles { f -> f.name.endsWith(".json") }.orEmpty().associate { it.name to it.readText() }
        val (loadedSecond, unreadableSecond) = store.load()
        assertEquals(0, unreadableSecond)
        assertEquals(byId, loadedSecond.associateBy { it.id })
        loadedSecond.forEach { run ->
            assertEquals(run, run.freezeAsStaticHistory())
        }
        val snapshotsAfter = dir.listFiles { f -> f.name.endsWith(".json") }.orEmpty().associate { it.name to it.readText() }
        assertEquals(snapshotsBefore, snapshotsAfter)
        snapshotsAfter.values.forEach { raw ->
            assertTrue("JSON migrado deve marcar archived=true", "\"archived\":true" in raw)
            val decoded = SwarmCodec.decodeRun(raw) as Decoded.Ok
            assertTrue(decoded.value.archived)
        }
    }

    @Test
    fun hubCarregaExcluiAplicaRetencaoERemoveFontesRevogadasSemExecutarAgentes() = runTest {
        val dir = folder.newFolder()
        val store = SwarmRunStore(dir)
        val remoteCtxId = SourceAttachmentId("drive-1", staleAccepted = false, nonce = "doc-1").encode()
        val oldRun = legacyRun(
            id = "run-old",
            status = SwarmTaskStatus.Completed,
            outcome = SwarmOutcome.Complete,
            updatedAt = 100L,
        )
        val recentRun = legacyRun(
            id = "run-recent",
            status = SwarmTaskStatus.Running,
            outcome = null,
            updatedAt = 100_000_000_000L,
            plan = samplePlan(
                id = "plan-recent",
                context = listOf(SwarmContext(remoteCtxId, "DriveDoc.md", "Conteúdo remoto sensível")),
            ),
        )
        assertTrue(store.save(oldRun))
        assertTrue(store.save(recentRun))

        val dispatcher = StandardTestDispatcher(testScheduler)
        val scope = CoroutineScope(dispatcher + Job())
        val hub = SwarmHub(
            scope = scope,
            store = store,
            clock = { 100_000_000_000L + 1_000L },
            io = dispatcher,
        )

        hub.restore(retentionDays = 30)
        advanceUntilIdle()

        // Registro antigo foi removido pela retenção; recente foi congelado e preservado.
        assertNull(hub.runs.value["run-old"])
        val loaded = requireNotNull(hub.runs.value["run-recent"])
        assertTrue(loaded.archived)
        assertEquals(SwarmTaskStatus.Interrupted, loaded.status)
        assertEquals("Resumo consolidado preservado no histórico", loaded.finalSummary)

        // Revogação de fonte limpa o texto do histórico estático em memória e no disco.
        hub.dropSources(setOf("drive-1"))
        advanceUntilIdle()
        assertEquals("", hub.runs.value.getValue("run-recent").plan.context.single().text)
        val reloadedFromDisk = store.load().first.single { it.id == "run-recent" }
        assertEquals("", reloadedFromDisk.plan.context.single().text)

        // Exclusão local remove da memória e do disco.
        hub.delete("run-recent")
        advanceUntilIdle()
        assertTrue(hub.runs.value.isEmpty())
        assertTrue(store.load().first.isEmpty())

        scope.cancel()
    }

    @Test
    fun hubEContratoDeAcoesNaoExpoemNenhumMetodoDeExecucaoOuRetomada() {
        val forbiddenHubMethods = setOf("start", "pause", "resume", "cancel", "retry", "answer", "addRound")
        val hubMethods = SwarmHub::class.java.declaredMethods.map { it.name }.toSet()
        val foundInHub = forbiddenHubMethods.intersect(hubMethods)
        assertTrue("SwarmHub não pode expor métodos de execução: $foundInHub", foundInHub.isEmpty())

        val actionFields = SwarmRunActions::class.java.declaredFields
            .filterNot { it.isSynthetic || java.lang.reflect.Modifier.isStatic(it.modifiers) }
            .map { it.name }
            .toSet()
        assertEquals(setOf("onDelete"), actionFields)
    }
}
