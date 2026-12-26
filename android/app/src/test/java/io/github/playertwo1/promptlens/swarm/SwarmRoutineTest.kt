package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.concurrent.atomic.AtomicInteger

/** S17 (CPS17): rotinas com validação prévia, isolamento de campos, retomada e falha paralela. */
@OptIn(ExperimentalCoroutinesApi::class)
class SwarmRoutineTest {
    @get:Rule val folder = TemporaryFolder()

    private val account = AccountRef("simulado", "conta-a", null)
    private val seat = SwarmSeat(account, "m1", "Conta A", "Modelo 1")

    private fun fixtureRoot(): JsonObject {
        val candidates = listOf(
            File("../docs/qa/spec-kit/fixtures/rotinas.json"),
            File("docs/qa/spec-kit/fixtures/rotinas.json"),
            File("../../docs/qa/spec-kit/fixtures/rotinas.json"),
        )
        val file = candidates.firstOrNull { it.isFile }
            ?: error("Fixture rotinas.json não encontrada em ${File(".").absolutePath}")
        return requireNotNull(SessionCodec.parse(file.readText()))
    }

    private fun decodeSpecFromFixture(key: String): Pair<RoutineSpec, Map<String, RoutineSpec>> {
        val node = fixtureRoot().getValue(key) as JsonObject
        return if ("root" in node) {
            val root = RoutineCodec.decodeSpec(node.getValue("root") as JsonObject)
            val subs = (node["subroutines"] as? JsonObject).orEmpty().mapValues { (_, v) ->
                RoutineCodec.decodeSpec(v as JsonObject)
            }
            root to subs
        } else {
            RoutineCodec.decodeSpec(node) to emptyMap()
        }
    }

    private fun basePlan(maxConcurrency: Int = 2, context: List<SwarmContext> = emptyList()) = SwarmPlan(
        id = "plano-rotina",
        version = 1,
        mode = SwarmMode.Parallel,
        goal = "Validar entrega S17",
        criteria = listOf("Sem vazamento de conversa"),
        budget = SwarmBudget(maxCalls = 4, maxConcurrency = maxConcurrency, maxIterations = 1),
        tasks = emptyList(),
        context = context,
    )

    @Test
    fun cps17ValidacoesFalhamAntesDaPrimeiraChamadaComZeroEnvios() = runTest {
        val cases = listOf(
            "cycle_ab" to { e: RoutineValidationError -> e is RoutineValidationError.RoutineCycle },
            "wrong_type" to { e: RoutineValidationError -> e is RoutineValidationError.TypeMismatch },
            "missing_ref" to { e: RoutineValidationError -> e is RoutineValidationError.MissingInputReference },
            "depth_exceeded" to { e: RoutineValidationError -> e is RoutineValidationError.MaxDepthExceeded },
            "budget_insufficient" to { e: RoutineValidationError -> e is RoutineValidationError.BudgetExceeded },
            "unknown_skill" to { e: RoutineValidationError -> e is RoutineValidationError.UnknownSkill },
            "missing_required_input" to { e: RoutineValidationError -> e is RoutineValidationError.MissingRequiredInput },
        )

        for ((fixtureKey, predicate) in cases) {
            val (spec, subs) = decodeSpecFromFixture(fixtureKey)
            val plan = routinePlan(basePlan(), spec, seat, subroutines = subs)
            val errors = validatePlan(plan)
            assertTrue(
                "Caso $fixtureKey deveria falhar na validação, mas deu: $errors",
                errors.any { it is PlanValidationError.RoutineInvalid && predicate(it.error) },
            )

            val calls = AtomicInteger(0)
            val scope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
            val engine = SwarmEngine(
                send = {
                    calls.incrementAndGet()
                    flowOf(AgentEvent.Completed("{}"))
                },
                scope = scope,
                ids = { "id-${calls.get()}" },
                clock = { 100L },
                persist = { true },
            )
            assertFalse("Caso $fixtureKey não pode iniciar", engine.start(plan))
            advanceUntilIdle()
            assertEquals("Caso $fixtureKey não pode chamar provedor", 0, calls.get())
            scope.cancel()
        }
    }

    @Test
    fun pilotoRecebeSoCamposDeclaradosSemConversaNemCampoExtra() = runTest {
        val (pilot, subs) = decodeSpecFromFixture("pilot")
        val secretConversation = SwarmContext("conversa:42", "Conversa", "CONVERSA_SECRETA_NAO_ENVIAR")
        val plan = routinePlan(basePlan(context = listOf(secretConversation)), pilot, seat, subroutines = subs)
        assertEquals(3, estimateCalls(plan))
        assertEquals(
            listOf(
                "esclarecer-planejar-revisar/esclarecer",
                "esclarecer-planejar-revisar/planejar",
                "esclarecer-planejar-revisar/revisar",
            ),
            plan.tasks.map { it.id },
        )

        val requests = mutableListOf<AgentRequest>()
        val scope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        var seq = 0
        val engine = SwarmEngine(
            send = { req ->
                requests += req
                val body = req.history.joinToString("\n") { it.text }
                val reply = when {
                    body.contains("esclarecer-planejar-revisar/esclarecer") ->
                        """{"escopo":"Escopo fechado","criterios":["C1","C2"],"extra_nao_declarado":"VAZAMENTO_PROIBIDO"}"""
                    body.contains("esclarecer-planejar-revisar/planejar") ->
                        """{"plano":"Plano em 2 passos","etapas":["E1","E2"]}"""
                    else ->
                        """{"parecer":"approve","pendencias":[]}"""
                }
                flowOf(AgentEvent.Completed(reply))
            },
            scope = scope,
            ids = { "id-${seq++}" },
            clock = { 200L },
            persist = { true },
        )

        assertTrue(engine.start(plan))
        advanceUntilIdle()

        val run = requireNotNull(engine.state.value)
        assertEquals(SwarmTaskStatus.Completed, run.status)
        assertEquals(SwarmOutcome.Complete, run.outcome)
        assertEquals(3, requests.size)

        // Nenhum pedido pode levar a conversa nem campo não declarado.
        for (req in requests) {
            val sys = req.system.orEmpty()
            val sentText = sys + "\n" + req.history.joinToString("\n") { it.text }
            assertFalse("Conversa vazou no pedido", sentText.contains("CONVERSA_SECRETA_NAO_ENVIAR"))
            assertFalse("Prompt de sistema não pode citar conversa", sys.lowercase().contains("conversa"))
            assertTrue("Prompt de sistema precisa levar o roteiro da skill", sys.contains("Roteiro:"))
            assertFalse("Campo não declarado vazou", sentText.contains("VAZAMENTO_PROIBIDO"))
            assertFalse("Chave não declarada vazou", sentText.contains("extra_nao_declarado"))
        }
        // Prompt de sistema só descreve campos de saída declarados na etapa.
        val sys0 = requests[0].system.orEmpty()
        val sys1 = requests[1].system.orEmpty()
        val sys2 = requests[2].system.orEmpty()
        assertTrue(sys0.contains("escopo:"))
        assertTrue(sys0.contains("criterios:"))
        assertFalse(sys0.contains("plano:"))
        assertTrue(sys1.contains("plano:"))
        assertFalse(sys1.contains("parecer:"))
        assertTrue(sys2.contains("parecer:"))
        assertFalse(sys2.contains("etapas:"))
        // Revisar recebe escopo e plano, mas não etapas nem criterios.
        val reviewText = requests[2].history.joinToString("\n") { it.text }
        assertTrue(reviewText.contains("Escopo fechado"))
        assertTrue(reviewText.contains("Plano em 2 passos"))
        assertFalse(reviewText.contains("E1"))
        assertFalse(reviewText.contains("C1"))
        scope.cancel()
    }

    @Test
    fun saidaComTipoInvalidoFalhaEtapaENaoRepassaTexto() = runTest {
        val (pilot, subs) = decodeSpecFromFixture("pilot")
        val plan = routinePlan(basePlan(), pilot, seat, subroutines = subs)
        assertEquals(listOf("esclarecer", "planejar", "revisar"), plan.tasks.map { it.title })
        val calls = AtomicInteger(0)
        val scope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        var seq = 0
        val engine = SwarmEngine(
            send = {
                calls.incrementAndGet()
                // Texto solto fora do tipo declarado (texto + lista).
                flowOf(AgentEvent.Completed("isso não é JSON tipado"))
            },
            scope = scope,
            ids = { "id-${seq++}" },
            clock = { 300L },
            persist = { true },
        )

        assertTrue(engine.start(plan))
        advanceUntilIdle()

        val run = requireNotNull(engine.state.value)
        assertEquals(1, calls.get())
        assertEquals(SwarmTaskStatus.Failed, run.tasks.getValue("esclarecer-planejar-revisar/esclarecer").status)
        assertEquals(ROUTINE_INVALID_OUTPUT, run.tasks.getValue("esclarecer-planejar-revisar/esclarecer").lastFailure)
        assertEquals(SwarmTaskStatus.Blocked, run.tasks.getValue("esclarecer-planejar-revisar/planejar").status)
        assertEquals(SwarmTaskStatus.Blocked, run.tasks.getValue("esclarecer-planejar-revisar/revisar").status)
        assertTrue(run.artifacts.isEmpty())
        scope.cancel()
    }

    @Test
    fun cps17InterromperSegundaRevisaoReabrirERetomarRefazSoASegunda() = runTest {
        val (spec, subs) = decodeSpecFromFixture("double_review")
        val plan = routinePlan(basePlan(maxConcurrency = 1), spec, seat, subroutines = subs)
        val dir = folder.newFolder()
        val store = SwarmRunStore(dir)

        val secondReviewStarted = CompletableDeferred<Unit>()
        val firstCalls = mutableListOf<String>()
        val scope1 = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        var seq1 = 0
        val engine1 = SwarmEngine(
            send = { req ->
                val text = req.history.joinToString("\n") { it.text }
                val step = when {
                    text.contains("duas-revisoes/esclarecer") -> "esclarecer"
                    text.contains("duas-revisoes/revisao-1/revisar") -> "rev1"
                    text.contains("duas-revisoes/planejar") -> "planejar"
                    else -> "rev2"
                }
                firstCalls += step
                when (step) {
                    "esclarecer" -> flowOf(AgentEvent.Completed("""{"escopo":"E"}"""))
                    "rev1" -> flowOf(AgentEvent.Completed("""{"parecer":"approve"}"""))
                    "planejar" -> flowOf(AgentEvent.Completed("""{"plano":"P"}"""))
                    else -> flow {
                        secondReviewStarted.complete(Unit)
                        awaitCancellation()
                    }
                }
            },
            scope = scope1,
            ids = { "p1-${seq1++}" },
            clock = { 400L },
            persist = { store.save(it) },
        )

        assertTrue(engine1.start(plan))
        advanceUntilIdle()
        assertTrue(secondReviewStarted.isCompleted)
        assertEquals(listOf("esclarecer", "rev1", "planejar", "rev2"), firstCalls)

        // Pausa durante a segunda revisão e grava no disco.
        engine1.pause()
        advanceUntilIdle()
        scope1.cancel()

        // Reabre do disco: nada sai sozinho.
        val (loadedRuns, unreadable) = store.load()
        assertEquals(0, unreadable)
        assertEquals(1, loadedRuns.size)
        val restored = loadedRuns.single()
        assertEquals(SwarmTaskStatus.Completed, restored.tasks.getValue("duas-revisoes/revisao-1/revisar").status)
        assertEquals(SwarmTaskStatus.Interrupted, restored.tasks.getValue("duas-revisoes/revisao-2/revisar").status)

        val secondCalls = mutableListOf<String>()
        val scope2 = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        var seq2 = 0
        val engine2 = SwarmEngine(
            send = { req ->
                val text = req.history.joinToString("\n") { it.text }
                val step = if (text.contains("duas-revisoes/revisao-2/revisar")) "rev2" else "outro"
                secondCalls += step
                flowOf(AgentEvent.Completed("""{"parecer":"approve"}"""))
            },
            scope = scope2,
            ids = { "p2-${seq2++}" },
            clock = { 500L },
            persist = { store.save(it) },
        )
        engine2.restore(restored)
        advanceUntilIdle()
        assertTrue(secondCalls.isEmpty())

        // Retomar refaz exatamente a segunda revisão, sem repetir a primeira.
        assertTrue(engine2.resume())
        advanceUntilIdle()
        assertEquals(listOf("rev2"), secondCalls)
        assertEquals(SwarmTaskStatus.Completed, engine2.state.value?.status)
        assertEquals(SwarmOutcome.Complete, engine2.state.value?.outcome)
        scope2.cancel()
    }

    @Test
    fun resultadoDesconhecidoNaSegundaRevisaoContinuaPedindoToque() = runTest {
        val (spec, subs) = decodeSpecFromFixture("double_review")
        val plan = routinePlan(basePlan(maxConcurrency = 1), spec, seat, subroutines = subs)
        val dir = folder.newFolder()
        val store = SwarmRunStore(dir)

        val scope1 = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        var seq1 = 0
        val engine1 = SwarmEngine(
            send = { req ->
                val text = req.history.joinToString("\n") { it.text }
                when {
                    text.contains("duas-revisoes/esclarecer") -> flowOf(AgentEvent.Completed("""{"escopo":"E"}"""))
                    text.contains("duas-revisoes/revisao-1/revisar") -> flowOf(AgentEvent.Completed("""{"parecer":"approve"}"""))
                    text.contains("duas-revisoes/planejar") -> flowOf(AgentEvent.Completed("""{"plano":"P"}"""))
                    else -> flow { awaitCancellation() }
                }
            },
            scope = scope1,
            ids = { "u1-${seq1++}" },
            clock = { 600L },
            persist = { store.save(it) },
        )
        assertTrue(engine1.start(plan))
        advanceUntilIdle()
        // Queda do processo sem pausar: no disco a segunda revisão estava Running -> volta Uncertain.
        scope1.cancel()

        val restored = store.load().first.single()
        assertEquals(SwarmTaskStatus.Uncertain, restored.tasks.getValue("duas-revisoes/revisao-2/revisar").status)

        val calls = mutableListOf<String>()
        val scope2 = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        var seq2 = 0
        val engine2 = SwarmEngine(
            send = { req ->
                calls += req.history.joinToString("\n") { it.text }
                flowOf(AgentEvent.Completed("""{"parecer":"approve"}"""))
            },
            scope = scope2,
            ids = { "u2-${seq2++}" },
            clock = { 700L },
            persist = { store.save(it) },
        )
        engine2.restore(restored)
        assertTrue(engine2.resume())
        advanceUntilIdle()
        assertEquals("Resultado desconhecido não repete sozinho", 0, calls.size)

        // Só repete ao tocar em repetir na segunda revisão.
        assertTrue(engine2.retry("duas-revisoes/revisao-2/revisar"))
        advanceUntilIdle()
        assertEquals(1, calls.size)
        assertTrue(calls.single().contains("duas-revisoes/revisao-2/revisar"))
        assertEquals(SwarmTaskStatus.Completed, engine2.state.value?.status)
        scope2.cancel()
    }

    @Test
    fun falhaEmParaleloSuspendeNovosDespachosEPreservaOQueTerminou() = runTest {
        val (spec, subs) = decodeSpecFromFixture("parallel_branches")
        val plan = routinePlan(basePlan(maxConcurrency = 2), spec, seat, subroutines = subs)

        val ramoBRelease = CompletableDeferred<Unit>()
        val dispatched = mutableListOf<String>()
        val scope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        var seq = 0
        val engine = SwarmEngine(
            send = { req ->
                val text = req.history.joinToString("\n") { it.text }
                when {
                    text.contains("paralelo-falha/ramo-a") -> {
                        dispatched += "ramo-a"
                        flow {
                            ramoBRelease.complete(Unit)
                            emit(AgentEvent.Failed(AgentFailure.ServiceUnavailable))
                        }
                    }
                    text.contains("paralelo-falha/ramo-b") -> {
                        dispatched += "ramo-b"
                        flow {
                            ramoBRelease.await()
                            emit(AgentEvent.Completed("""{"escopo":"Ramo B pronto"}"""))
                        }
                    }
                    else -> {
                        dispatched += "ramo-c"
                        flowOf(AgentEvent.Completed("""{"escopo":"Ramo C"}"""))
                    }
                }
            },
            scope = scope,
            ids = { "par-${seq++}" },
            clock = { 800L },
            persist = { true },
        )

        assertTrue(engine.start(plan))
        advanceUntilIdle()

        val run = requireNotNull(engine.state.value)
        assertEquals(listOf("ramo-a", "ramo-b"), dispatched.sorted())
        assertEquals(SwarmTaskStatus.Failed, run.tasks.getValue("paralelo-falha/ramo-a").status)
        assertEquals(SwarmTaskStatus.Completed, run.tasks.getValue("paralelo-falha/ramo-b").status)
        assertEquals(SwarmTaskStatus.Pending, run.tasks.getValue("paralelo-falha/ramo-c").status)
        assertNotNull(run.latestValidArtifact("paralelo-falha/ramo-b"))
        assertTrue(run.latestValidArtifact("paralelo-falha/ramo-b")!!.content.contains("Ramo B pronto"))
        scope.cancel()
    }

    @Test
    fun etapaIsoladaRodaUmaUnicaChamadaEPlanoAntigoSemRotinaContinuaAbrindo() = runTest {
        val (pilot, subs) = decodeSpecFromFixture("pilot")
        val full = routinePlan(basePlan(), pilot, seat, subroutines = subs)
        assertEquals(3, estimateCalls(full))

        val isolatedEmpty = full.withIsolatedRoutineStep("esclarecer-planejar-revisar/planejar")
        assertEquals(1, estimateCalls(isolatedEmpty))
        assertEquals(listOf("esclarecer-planejar-revisar/planejar"), isolatedEmpty.tasks.map { it.id })
        assertEquals(
            listOf("escopo" to RoutineValueType.Texto, "criterios" to RoutineValueType.Lista),
            isolatedStepRequiredInputs(requireNotNull(isolatedEmpty.routine)),
        )

        // Etapa isolada sem preencher entradas de etapa anterior falha com 0 chamadas (não usa goal como escopo/plano).
        val emptyErrors = validatePlan(isolatedEmpty)
        assertTrue(
            "Deveria recusar etapa isolada com entradas vazias: $emptyErrors",
            emptyErrors.any { it is PlanValidationError.RoutineInvalid && it.error is RoutineValidationError.MissingIsolatedInput },
        )
        val emptyCalls = AtomicInteger(0)
        val emptyScope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        val emptyEngine = SwarmEngine(
            send = {
                emptyCalls.incrementAndGet()
                flowOf(AgentEvent.Completed("{}"))
            },
            scope = emptyScope,
            ids = { "empty-${emptyCalls.get()}" },
            clock = { 890L },
            persist = { true },
        )
        assertFalse(emptyEngine.start(isolatedEmpty))
        advanceUntilIdle()
        assertEquals(0, emptyCalls.get())
        emptyScope.cancel()

        // Preenchendo inputValues, valida e roda 1 chamada com os valores mascarados.
        val isolated = isolatedEmpty.copy(
            routine = isolatedEmpty.routine!!.copy(
                inputValues = mapOf(
                    "escopo" to JsonPrimitive("Escopo manual"),
                    "criterios" to JsonArray(listOf(JsonPrimitive("Criterio 1"), JsonPrimitive("Criterio 2"))),
                ),
            ),
        )

        // Round-trip JSON do plano com rotina.
        val decodedRoutine = SwarmCodec.decodePlan(SwarmCodec.encodePlan(isolated))
        assertTrue(decodedRoutine is Decoded.Ok)
        assertEquals(isolated, (decodedRoutine as Decoded.Ok).value)

        // Executa só a etapa isolada.
        val sentBodies = mutableListOf<String>()
        val scope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        val engine = SwarmEngine(
            send = { req ->
                sentBodies += req.history.joinToString("\n") { it.text }
                flowOf(AgentEvent.Completed("""{"plano":"Plano isolado","etapas":["E1"]}"""))
            },
            scope = scope,
            ids = { "iso-${sentBodies.size}" },
            clock = { 900L },
            persist = { true },
        )
        assertTrue(engine.start(isolated))
        advanceUntilIdle()
        assertEquals(1, sentBodies.size)
        assertTrue(sentBodies.single().contains("Escopo manual"))
        assertTrue(sentBodies.single().contains("Criterio 1"))
        assertFalse(sentBodies.single().contains("Validar entrega S17"))
        assertEquals(SwarmTaskStatus.Completed, engine.state.value?.status)
        scope.cancel()

        // Etapa isolada que depende só de input.* ainda aceita fallback pelo objetivo.
        val isolatedRoot = full.withIsolatedRoutineStep("esclarecer-planejar-revisar/esclarecer")
        assertTrue(validatePlan(isolatedRoot).isEmpty())

        // inputValues da etapa isolada passa pela máscara no SwarmHub antes de ir ao modelo e ao disco.
        val dir = folder.newFolder()
        val hubStore = SwarmRunStore(dir)
        val hubDispatcher = StandardTestDispatcher(testScheduler)
        val hubScope = CoroutineScope(hubDispatcher + Job())
        val hubSent = mutableListOf<String>()
        val hub = SwarmHub(
            scope = hubScope,
            store = hubStore,
            send = { req ->
                hubSent += req.history.joinToString("\n") { it.text }
                flowOf(AgentEvent.Completed("""{"plano":"OK","etapas":["E1"]}"""))
            },
            isUsable = { true },
            redact = { it.replace("SEGREDO_123", "[OCULTO]") },
            io = hubDispatcher,
        )
        val secretIsolated = isolated.copy(
            routine = isolated.routine!!.copy(
                inputValues = mapOf(
                    "escopo" to JsonPrimitive("Usar SEGREDO_123 no escopo"),
                    "criterios" to JsonArray(listOf(JsonPrimitive("Nao vazar SEGREDO_123"))),
                ),
            ),
        )
        hub.setDraft(SwarmDraft(secretIsolated))
        val started = hub.start()
        assertTrue(started is SwarmHub.Result.Started)
        advanceUntilIdle()
        assertEquals(1, hubSent.size)
        assertFalse(hubSent.single().contains("SEGREDO_123"))
        assertTrue(hubSent.single().contains("[OCULTO]"))
        val savedJson = dir.listFiles { f -> f.name.endsWith(".json") }!!.single().readText()
        assertFalse(savedJson.contains("SEGREDO_123"))
        assertTrue(savedJson.contains("[OCULTO]"))
        hubScope.cancel()

        // Plano antigo sem o campo "routine" continua abrindo igual.
        val legacyJson = """
            {"schema":1,"id":"antigo","version":1,"mode":"parallel","goal":"Objetivo antigo",
            "budget":{"maxCalls":1,"maxConcurrency":1,"maxIterations":1},
            "tasks":[{"id":"t1","title":"T1","role":"worker","account":{"provider":"simulado","account":"a"},"modelId":"m","dependsOn":[]}]}
        """.trimIndent()
        val decodedLegacy = SwarmCodec.decodePlan(legacyJson)
        assertTrue(decodedLegacy is Decoded.Ok)
        assertEquals(null, (decodedLegacy as Decoded.Ok).value.routine)
    }
}
