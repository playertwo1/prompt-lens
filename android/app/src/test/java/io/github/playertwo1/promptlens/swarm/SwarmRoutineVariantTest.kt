package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.writeFileAtomically
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.io.IOException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference

/** S18 (CPS18): variantes locais de rotina por projeto, prévia, conflito, bloqueio e desfazer. */
@OptIn(ExperimentalCoroutinesApi::class)
class SwarmRoutineVariantTest {
    @get:Rule val folder = TemporaryFolder()

    private val account = AccountRef("simulado", "conta-a", null)
    private val seat = SwarmSeat(account, "m1", "Conta A", "Modelo 1")

    private fun basePlan(projectId: String? = "proj-a", projectName: String? = "Projeto A") = SwarmPlan(
        id = "plano-s18",
        version = 1,
        mode = SwarmMode.Parallel,
        goal = "Entregar resumo semanal com privacidade",
        criteria = listOf("Sem dados sensíveis"),
        budget = SwarmBudget(maxCalls = 4, maxConcurrency = 2, maxIterations = 1),
        tasks = emptyList(),
        projectName = projectName,
        projectId = projectId,
    )

    @Test
    fun digestCanonicoDaRotinaPilotoTemValorFixoIgualAoRust() {
        val pilot = pilotRoutine()
        val digest = routineDigest(pilot)
        assertEquals(16, digest.length)
        assertTrue(digest.all { it in '0'..'9' || it in 'a'..'f' })
        // Valor fixo compartilhado com o teste Rust em crates/promptlens-core/src/swarm/tests/routine.rs.
        assertEquals(EXPECTED_PILOT_DIGEST, digest)

        // Alterar qualquer campo muda o digest.
        val changed = pilot.copy(version = 2)
        assertNotEquals(digest, routineDigest(changed))
    }

    @Test
    fun cps18PrivacidadeAntesDaEntregaValeSoNoProjetoAEPreviaMostraOrdemCustoEResponsaveis() {
        val base = pilotRoutine()
        val variant = privacyReviewVariant(base, project = "proj-a")

        // Contrato JSON exato da variante (sem lastValid quando nulo).
        val json = RoutineVariantCodec.encodeVariant(variant)
        assertEquals(setOf("routine", "version", "digest", "project", "insert"), json.keys)
        val decoded = RoutineVariantCodec.decodeVariant(json)
        assertEquals(variant, decoded)

        // Prévia mostra ordem, custo e responsáveis antes e depois.
        val preview = previewRoutineVariant(base, variant, ownerOf = { "Conta A · Modelo 1" })
        assertNotNull(preview)
        assertEquals(listOf("esclarecer", "planejar", "revisar"), preview!!.beforeOrder)
        assertEquals(listOf("esclarecer", "planejar", PRIVACY_REVIEW_STEP_ID, "revisar"), preview.afterOrder)
        assertEquals(3, preview.beforeCalls)
        assertEquals(4, preview.afterCalls)
        assertEquals(3, preview.beforeOwners.size)
        assertEquals(4, preview.afterOwners.size)

        // Projeto A recebe a variante; Projeto B continua com a base.
        val resA = resolveRoutineVariant(base, variant, currentProject = "proj-a", maxCallsBudget = preview.afterCalls)
        assertTrue(resA is RoutineVariantResolution.Applied)
        val composedA = (resA as RoutineVariantResolution.Applied).spec
        assertEquals(listOf("esclarecer", "planejar", PRIVACY_REVIEW_STEP_ID, "revisar"), composedA.steps.map { it.id })
        assertTrue(PRIVACY_REVIEW_STEP_ID in composedA.steps.last().dependsOn)

        val resB = resolveRoutineVariant(base, variant, currentProject = "proj-b")
        assertEquals(RoutineVariantResolution.NotForProject, resB)
    }

    @Test
    fun aplicarETudoOuNadaRecusaSemGravarEmArquivo() = runTest {
        val base = pilotRoutine()
        val dir = folder.newFolder()
        val store = SwarmRunStore(dir)
        val dispatcher = StandardTestDispatcher(testScheduler)
        val scope = CoroutineScope(dispatcher + Job())
        val hub = SwarmHub(
            scope = scope,
            store = store,
            io = dispatcher,
        )

        val validPrivacy = privacyReviewVariant(base, "proj-a").insert.single().step
        val invalidCases = listOf(
            // Passo âncora inexistente.
            privacyReviewVariant(base, "proj-a", beforeStepId = "etapa-inexistente") to 4,
            // Dois inseridos antes da mesma etapa.
            RoutineVariant(
                routine = base.id,
                version = base.version,
                digest = routineDigest(base),
                project = "proj-a",
                insert = listOf(
                    RoutineVariantInsertion("revisar", validPrivacy),
                    RoutineVariantInsertion("revisar", validPrivacy.copy(id = "revisao-2")),
                ),
            ) to 5,
            // ID repetido com etapa existente.
            RoutineVariant(
                routine = base.id,
                version = base.version,
                digest = routineDigest(base),
                project = "proj-a",
                insert = listOf(RoutineVariantInsertion("revisar", validPrivacy.copy(id = "planejar"))),
            ) to 4,
            // Skill que não é revisão.
            RoutineVariant(
                routine = base.id,
                version = base.version,
                digest = routineDigest(base),
                project = "proj-a",
                insert = listOf(RoutineVariantInsertion("revisar", validPrivacy.copy(skill = "planejar"))),
            ) to 4,
            // Ciclo (revisão inserida antes de revisar depende da própria revisar).
            RoutineVariant(
                routine = base.id,
                version = base.version,
                digest = routineDigest(base),
                project = "proj-a",
                insert = listOf(RoutineVariantInsertion("revisar", validPrivacy.copy(dependsOn = listOf("revisar")))),
            ) to 4,
            // Orçamento excedido (exige 4 chamadas, limite aceito é 3).
            privacyReviewVariant(base, "proj-a") to 3,
        )

        for ((bad, budget) in invalidCases) {
            val result = hub.saveRoutineVariant(base, bad, isPrivate = false, maxCallsBudget = budget)
            assertTrue("Variante inválida deveria ser recusada: $bad", result is RoutineVariantApplication.Rejected)
        }
        assertTrue(hub.variants.value.isEmpty())
        assertFalse(File(dir, "variants/routine-variants.json").exists())
        scope.cancel()
    }

    @Test
    fun cps18BaseMudouConflitoBloqueiaDisparoNaoMoveParaOFimEDesfazerRestauraBase() {
        val base = pilotRoutine()
        val initial = privacyReviewVariant(base, "proj-a")
        val applied = resolveRoutineVariant(base, initial, "proj-a", maxCallsBudget = 4) as RoutineVariantResolution.Applied
        val savedVariant = applied.updatedVariant

        // Base mudou sem mexer na âncora -> recalcula e reaplica.
        val baseBumped = base.copy(version = 2)
        val reapplied = resolveRoutineVariant(baseBumped, savedVariant, "proj-a", maxCallsBudget = 4)
        assertTrue(reapplied is RoutineVariantResolution.Reapplied)

        // Base removeu a âncora ("revisar") -> conflito, revisão NUNCA vai para o fim, lastValid fica só para consulta.
        val baseWithoutAnchor = base.copy(
            version = 3,
            steps = base.steps.filterNot { it.id == "revisar" },
            budget = base.budget.copy(maxCalls = 2),
        )
        val conflictMissing = resolveRoutineVariant(baseWithoutAnchor, savedVariant, "proj-a")
        assertTrue(conflictMissing is RoutineVariantResolution.Conflict)
        val cMissing = conflictMissing as RoutineVariantResolution.Conflict
        assertTrue(cMissing.errors.any { it is RoutineVariantError.MissingAnchor })
        assertEquals(applied.spec, cMissing.lastValid)
        assertFalse(baseWithoutAnchor.steps.any { it.id == PRIVACY_REVIEW_STEP_ID })

        // Base alterou a âncora ("revisar") -> conflito também.
        val baseChangedAnchor = base.copy(
            version = 4,
            steps = base.steps.map {
                if (it.id == "revisar") it.copy(outputs = linkedMapOf("parecer" to RoutineValueType.Veredito)) else it
            },
        )
        val conflictChanged = resolveRoutineVariant(baseChangedAnchor, savedVariant, "proj-a")
        assertTrue(conflictChanged is RoutineVariantResolution.Conflict)
        assertTrue((conflictChanged as RoutineVariantResolution.Conflict).errors.any { it is RoutineVariantError.AnchorChanged })

        // Plano com conflito de variante falha na validação.
        val blockedPlan = routinePlan(basePlan(), applied.spec, seat).let { p ->
            p.copy(routine = p.routine!!.copy(variantConflict = true))
        }
        assertTrue(
            validatePlan(blockedPlan).any {
                it is PlanValidationError.RoutineInvalid && it.error == RoutineValidationError.VariantConflict
            },
        )
    }

    @Test
    fun modoPrivadoNaoGravaVarianteEDesfazerRestauraOrdemBase() = runTest {
        val base = pilotRoutine()
        val variant = privacyReviewVariant(base, "proj-a")
        val dir = folder.newFolder()
        val store = SwarmRunStore(dir)
        val dispatcher = StandardTestDispatcher(testScheduler)
        val scope = CoroutineScope(dispatcher + Job())
        val hub = SwarmHub(
            scope = scope,
            store = store,
            io = dispatcher,
        )

        // Modo privado: valida e retorna Applied, mas não grava em disco.
        val privRes = hub.saveRoutineVariant(base, variant, isPrivate = true, maxCallsBudget = 4)
        assertTrue(privRes is RoutineVariantApplication.Applied)
        assertFalse(File(dir, "variants/routine-variants.json").exists())
        assertNull(hub.routineVariant(base.id, "proj-a"))

        // Modo normal: grava em arquivo separado, não dentro da rotina.
        val savedRes = hub.saveRoutineVariant(base, variant, isPrivate = false, maxCallsBudget = 4)
        assertTrue(savedRes is RoutineVariantApplication.Applied)
        val variantFile = File(dir, "variants/routine-variants.json")
        assertTrue(variantFile.isFile)
        val decodedFile = RoutineVariantCodec.decodeFile(variantFile.readText())
        assertTrue(decodedFile is Decoded.Ok && decodedFile.value.size == 1)

        // Desfazer apaga a variante do projeto.
        hub.deleteRoutineVariant(base.id, "proj-a")
        assertNull(hub.routineVariant(base.id, "proj-a"))

        // Novo plano no projeto volta à ordem e orçamento da base (3 etapas, 3 chamadas).
        val baseAgain = routinePlan(basePlan(), base, seat)
        assertEquals(listOf("esclarecer", "planejar", "revisar"), baseAgain.routine!!.spec.steps.map { it.id })
        assertEquals(3, estimateCalls(baseAgain))
        assertEquals(3, baseAgain.budget.maxCalls)

        scope.cancel()
    }

    // =========================================================================
    // S18 · testes dos achados da auditoria (1 a 7)
    // =========================================================================

    @Test
    fun achado1VarianteSalvaEntraNoPlanoNovoNoProjetoAENaoNoBComTrocaDeProjeto() = runTest {
        val base = pilotRoutine()
        val dir = folder.newFolder()
        val store = SwarmRunStore(dir)
        val dispatcher = StandardTestDispatcher(testScheduler)
        val scope = CoroutineScope(dispatcher + Job())
        val hub = SwarmHub(
            scope = scope,
            store = store,
            io = dispatcher,
        )

        val saved = hub.saveRoutineVariant(base, privacyReviewVariant(base, "proj-a"), isPrivate = false, maxCallsBudget = 4)
        assertTrue(saved is RoutineVariantApplication.Applied)

        // Plano novo no projeto A nasce com a variante resolvida (4 etapas).
        val planA = resolvedRoutinePlan(basePlan("proj-a", "Projeto A"), base, hub.variants.value, seat)
        assertEquals(listOf("esclarecer", "planejar", PRIVACY_REVIEW_STEP_ID, "revisar"), planA.routine!!.spec.steps.map { it.id })

        // Plano novo no projeto B fica sem a revisão de privacidade (3 etapas).
        val planB = resolvedRoutinePlan(basePlan("proj-b", "Projeto B"), base, hub.variants.value, seat)
        assertEquals(listOf("esclarecer", "planejar", "revisar"), planB.routine!!.spec.steps.map { it.id })

        // Troca de projeto no rascunho recalcula usando a mesma decisão única.
        assertEquals(4, planA.tasks.size)
        hub.setDraft(SwarmDraft(planA))
        hub.project = SwarmProject("proj-b", "Projeto B")
        assertEquals(3, hub.draft.value!!.plan.tasks.size)
        hub.project = SwarmProject("proj-a", "Projeto A")
        assertEquals(4, hub.draft.value!!.plan.tasks.size)

        scope.cancel()
    }

    @Test
    fun achado4FalhaDeDiscoAoSalvarEDesfazerNaoMudaNada() = runTest {
        val base = pilotRoutine()
        val dir = folder.newFolder()
        var failSave = true
        val store = object : SwarmRunStore(dir) {
            override fun saveVariants(variants: List<RoutineVariant>): Boolean {
                if (failSave) return false
                return super.saveVariants(variants)
            }
        }
        val dispatcher = StandardTestDispatcher(testScheduler)
        val scope = CoroutineScope(dispatcher + Job())
        val hub = SwarmHub(
            scope = scope,
            store = store,
            io = dispatcher,
        )

        val variant = privacyReviewVariant(base, "proj-a")
        val failedSave = hub.saveRoutineVariant(base, variant, isPrivate = false, maxCallsBudget = 4)
        assertEquals(RoutineVariantApplication.Rejected(listOf(RoutineVariantError.StorageFailed)), failedSave)
        assertTrue(hub.variants.value.isEmpty())

        // Salva com disco funcionando, depois falha no desfazer.
        failSave = false
        assertTrue(hub.saveRoutineVariant(base, variant, isPrivate = false, maxCallsBudget = 4) is RoutineVariantApplication.Applied)
        assertEquals(1, hub.variants.value.size)

        failSave = true
        assertFalse(hub.deleteRoutineVariant(base.id, "proj-a"))
        assertNotNull(hub.routineVariant(base.id, "proj-a"))
        assertEquals(1, store.loadVariants().size)

        scope.cancel()
    }

    @Test
    fun achado5ArquivoIlegivelOuVersaoMaisNovaFicaIntactoERecusaGravacao() = runTest {
        val base = pilotRoutine()
        val cases = listOf(
            "corrompido" to "{json-quebrado",
            "versao-futura" to """{"schema":99,"variants":[{"future":true}]}""",
        )
        for ((label, raw) in cases) {
            val dir = folder.newFolder()
            val file = File(dir, "variants/routine-variants.json").apply {
                parentFile?.mkdirs()
                writeText(raw)
            }
            val store = SwarmRunStore(dir)
            val dispatcher = StandardTestDispatcher(testScheduler)
            val scope = CoroutineScope(dispatcher + Job())
            val hub = SwarmHub(
                scope = scope,
                store = store,
                io = dispatcher,
            )

            hub.restore(0)
            assertTrue("Caso $label deveria sinalizar variantsUnreadable", hub.variantsUnreadable.value)
            assertTrue(hub.variants.value.isEmpty())

            val saveRes = hub.saveRoutineVariant(base, privacyReviewVariant(base, "proj-a"), isPrivate = false, maxCallsBudget = 4)
            assertEquals(RoutineVariantApplication.Rejected(listOf(RoutineVariantError.VariantsUnreadable)), saveRes)
            assertEquals("Caso $label: arquivo precisa ficar intacto", raw, file.readText())

            val rplan = routinePlan(basePlan("proj-a", "Projeto A"), base, seat)
            assertEquals(
                RoutineVariantUiState.Unreadable,
                routineVariantUiState(rplan, base, hub.variants.value, hub.variantsUnreadable.value),
            )
            scope.cancel()
        }
    }

    @Test
    fun achado6ChaveDoProjetoUsaSoIdNuncaNomeESemIdNaoOfereceVariante() {
        val base = pilotRoutine()
        val variants = listOf(privacyReviewVariant(base, "proj-1"))

        val p1 = basePlan(projectId = "proj-1", projectName = "Mesmo Nome")
        val p2 = basePlan(projectId = "proj-2", projectName = "Mesmo Nome")
        val noId = basePlan(projectId = null, projectName = "proj-1")

        val r1 = resolvedRoutinePlan(p1, base, variants, seat)
        val r2 = resolvedRoutinePlan(p2, base, variants, seat)
        val rNoId = resolvedRoutinePlan(noId, base, variants, seat)

        assertEquals(4, r1.tasks.size)
        assertEquals(3, r2.tasks.size)
        assertEquals(3, rNoId.tasks.size)
        assertNull(routineVariantProjectId(noId))
        assertEquals(
            RoutineVariantUiState.Unavailable,
            routineVariantUiState(rNoId, base, variants, variantsUnreadable = false),
        )
    }

    @Test
    fun achado7ModoPrivadoMostraEstadoAtivoPeloPlanoAtualComDesfazerDisponivel() = runTest {
        val base = pilotRoutine()
        val dir = folder.newFolder()
        val store = SwarmRunStore(dir)
        val dispatcher = StandardTestDispatcher(testScheduler)
        val scope = CoroutineScope(dispatcher + Job())
        val hub = SwarmHub(
            scope = scope,
            store = store,
            io = dispatcher,
        )

        val baseP = basePlan("proj-a", "Projeto A")
        val initialPlan = routinePlan(baseP, base, seat)
        assertEquals(RoutineVariantUiState.Offer, routineVariantUiState(initialPlan, base, hub.variants.value, false))

        val privRes = hub.saveRoutineVariant(base, privacyReviewVariant(base, "proj-a"), isPrivate = true, maxCallsBudget = 4)
        assertTrue(privRes is RoutineVariantApplication.Applied)
        assertTrue(hub.variants.value.isEmpty())
        assertFalse(File(dir, "variants/routine-variants.json").exists())

        val appliedPlan = routinePlan(baseP, (privRes as RoutineVariantApplication.Applied).spec, seat)
        assertEquals(
            RoutineVariantUiState.Active(isPrivateOnly = true),
            routineVariantUiState(appliedPlan, base, hub.variants.value, false),
        )

        val undonePlan = routinePlan(baseP, base, seat)
        assertEquals(3, undonePlan.tasks.size)
        assertEquals(RoutineVariantUiState.Offer, routineVariantUiState(undonePlan, base, hub.variants.value, false))
        assertFalse(File(dir, "variants/routine-variants.json").exists())
        scope.cancel()
    }

    @Test
    fun salvamentosParalelosDeProjetosDistintosPreservamTodasAsVariantes() = runBlocking {
        val base = pilotRoutine()
        val dir = folder.newFolder()
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val calls = AtomicInteger(0)
        val store = object : SwarmRunStore(dir) {
            override fun saveVariants(variants: List<RoutineVariant>): Boolean {
                if (calls.getAndIncrement() == 0) {
                    entered.countDown()
                    assertTrue(release.await(5, TimeUnit.SECONDS))
                }
                return super.saveVariants(variants)
            }
        }
        val scope = CoroutineScope(Dispatchers.Default + Job())
        val hub = SwarmHub(
            scope = scope,
            store = store,
            io = Dispatchers.IO,
        )

        val saveA = async(Dispatchers.Default) {
            hub.saveRoutineVariant(base, privacyReviewVariant(base, "proj-a"), isPrivate = false, maxCallsBudget = 4)
        }
        assertTrue(entered.await(5, TimeUnit.SECONDS))

        val saveB = async(Dispatchers.Default) {
            hub.saveRoutineVariant(base, privacyReviewVariant(base, "proj-b"), isPrivate = false, maxCallsBudget = 4)
        }
        repeat(8) { yield() }
        assertEquals(1, calls.get())

        release.countDown()
        assertTrue(saveA.await() is RoutineVariantApplication.Applied)
        assertTrue(saveB.await() is RoutineVariantApplication.Applied)

        assertNotNull(hub.routineVariant(base.id, "proj-a"))
        assertNotNull(hub.routineVariant(base.id, "proj-b"))
        val onDisk = store.loadVariants()
        assertEquals(2, onDisk.size)
        assertTrue(onDisk.any { it.project == "proj-a" })
        assertTrue(onDisk.any { it.project == "proj-b" })
        scope.cancel()
    }

    @Test
    fun salvarEDesfazerEmParaleloNaoPerdemEdicoes() = runBlocking {
        val base = pilotRoutine()
        val dir = folder.newFolder()
        val pauseNext = AtomicBoolean(false)
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val calls = AtomicInteger(0)
        val store = object : SwarmRunStore(dir) {
            override fun saveVariants(variants: List<RoutineVariant>): Boolean {
                calls.incrementAndGet()
                if (pauseNext.compareAndSet(true, false)) {
                    entered.countDown()
                    assertTrue(release.await(5, TimeUnit.SECONDS))
                }
                return super.saveVariants(variants)
            }
        }
        val scope = CoroutineScope(Dispatchers.Default + Job())
        val hub = SwarmHub(
            scope = scope,
            store = store,
            io = Dispatchers.IO,
        )

        assertTrue(
            hub.saveRoutineVariant(base, privacyReviewVariant(base, "proj-a"), isPrivate = false, maxCallsBudget = 4)
                is RoutineVariantApplication.Applied,
        )

        pauseNext.set(true)
        val delA = async(Dispatchers.Default) { hub.deleteRoutineVariant(base.id, "proj-a") }
        assertTrue(entered.await(5, TimeUnit.SECONDS))

        val saveB = async(Dispatchers.Default) {
            hub.saveRoutineVariant(base, privacyReviewVariant(base, "proj-b"), isPrivate = false, maxCallsBudget = 4)
        }
        repeat(8) { yield() }
        assertEquals(2, calls.get())

        release.countDown()
        assertTrue(delA.await())
        assertTrue(saveB.await() is RoutineVariantApplication.Applied)

        assertNull(hub.routineVariant(base.id, "proj-a"))
        assertNotNull(hub.routineVariant(base.id, "proj-b"))
        val onDisk = store.loadVariants()
        assertEquals(1, onDisk.size)
        assertEquals("proj-b", onDisk.single().project)
        scope.cancel()
    }

    @Test
    fun salvarAntesOuDuranteRestorePreservaDiscoENovaVariante() = runBlocking {
        val base = pilotRoutine()
        val diskVariant = privacyReviewVariant(base, "proj-disk").copy(
            version = base.version,
            digest = routineDigest(base),
        )

        // Caso A: salvar antes de restore() carrega o disco primeiro e sobrevive ao restore().
        val dirA = folder.newFolder()
        val storeA = SwarmRunStore(dirA)
        assertTrue(storeA.saveVariants(listOf(diskVariant)))
        val scopeA = CoroutineScope(Dispatchers.Default + Job())
        val hubA = SwarmHub(
            scope = scopeA,
            store = storeA,
            io = Dispatchers.IO,
        )

        assertTrue(
            hubA.saveRoutineVariant(base, privacyReviewVariant(base, "proj-before"), isPrivate = false, maxCallsBudget = 4)
                is RoutineVariantApplication.Applied,
        )
        assertNotNull(hubA.routineVariant(base.id, "proj-disk"))
        assertNotNull(hubA.routineVariant(base.id, "proj-before"))
        hubA.restore(0)
        assertNotNull(hubA.routineVariant(base.id, "proj-disk"))
        assertNotNull(hubA.routineVariant(base.id, "proj-before"))
        assertEquals(2, storeA.loadVariants().size)
        scopeA.cancel()

        // Caso B: salvar enquanto restore() carrega variantes do disco não é sobrescrito pelo restore().
        val dirB = folder.newFolder()
        assertTrue(SwarmRunStore(dirB).saveVariants(listOf(diskVariant)))
        val pauseLoad = AtomicBoolean(true)
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val storeB = object : SwarmRunStore(dirB) {
            override fun loadVariantsResult(): VariantLoadResult {
                if (pauseLoad.compareAndSet(true, false)) {
                    entered.countDown()
                    assertTrue(release.await(5, TimeUnit.SECONDS))
                }
                return super.loadVariantsResult()
            }
        }
        val scopeB = CoroutineScope(Dispatchers.Default + Job())
        val hubB = SwarmHub(
            scope = scopeB,
            store = storeB,
            io = Dispatchers.IO,
        )

        val restoreJob = async(Dispatchers.Default) { hubB.restore(0) }
        assertTrue(entered.await(5, TimeUnit.SECONDS))

        val saveDuring = async(Dispatchers.Default) {
            hubB.saveRoutineVariant(base, privacyReviewVariant(base, "proj-during"), isPrivate = false, maxCallsBudget = 4)
        }
        repeat(8) { yield() }
        release.countDown()

        restoreJob.await()
        assertTrue(saveDuring.await() is RoutineVariantApplication.Applied)
        assertNotNull(hubB.routineVariant(base.id, "proj-disk"))
        assertNotNull(hubB.routineVariant(base.id, "proj-during"))
        val onDiskB = storeB.loadVariants()
        assertEquals(2, onDiskB.size)
        assertTrue(onDiskB.any { it.project == "proj-disk" })
        assertTrue(onDiskB.any { it.project == "proj-during" })
        scopeB.cancel()
    }

    @Test
    fun desfazerComArquivoIlegivelMarcaVariantsUnreadableEMantemDiscoIntacto() = runTest {
        val base = pilotRoutine()
        val dispatcher = StandardTestDispatcher(testScheduler)

        // Caso A: arquivo corrompido antes de restore().
        val dirA = folder.newFolder()
        val fileA = File(dirA, "variants/routine-variants.json").apply {
            parentFile?.mkdirs()
            writeText("{json-corrompido")
        }
        val scopeA = CoroutineScope(dispatcher + Job())
        val hubA = SwarmHub(
            scope = scopeA,
            store = SwarmRunStore(dirA),
            io = dispatcher,
        )
        assertFalse(hubA.deleteRoutineVariant(base.id, "proj-a"))
        assertTrue(hubA.variantsUnreadable.value)
        assertEquals("{json-corrompido", fileA.readText())
        scopeA.cancel()

        // Caso B: variante salva e arquivo substituído por versão futura antes do delete().
        val dirB = folder.newFolder()
        val fileB = File(dirB, "variants/routine-variants.json")
        val scopeB = CoroutineScope(dispatcher + Job())
        val hubB = SwarmHub(
            scope = scopeB,
            store = SwarmRunStore(dirB),
            io = dispatcher,
        )
        assertTrue(
            hubB.saveRoutineVariant(base, privacyReviewVariant(base, "proj-a"), isPrivate = false, maxCallsBudget = 4)
                is RoutineVariantApplication.Applied,
        )
        assertFalse(hubB.variantsUnreadable.value)

        val rawFuture = """{"schema":99,"variants":[{"future":true}]}"""
        fileB.writeText(rawFuture)

        assertFalse(hubB.deleteRoutineVariant(base.id, "proj-a"))
        assertTrue(hubB.variantsUnreadable.value)
        assertEquals(rawFuture, fileB.readText())
        scopeB.cancel()
    }

    @Test
    fun writeFileAtomicallyParaleloNaoCorrompeJsonENaoDeixaResiduoTmp() {
        val base = pilotRoutine()
        val dir = folder.newFolder()
        val target = File(dir, "variants/routine-variants.json")
        val store = RoutineVariantStore(target)
        val threads = 6
        val iterations = 15
        val startGate = CountDownLatch(1)
        val doneGate = CountDownLatch(threads)
        val failure = AtomicReference<Throwable?>(null)
        val pool = Executors.newFixedThreadPool(threads)
        try {
            repeat(threads) { idx ->
                pool.submit {
                    try {
                        assertTrue(startGate.await(5, TimeUnit.SECONDS))
                        repeat(iterations) { step ->
                            val variant = privacyReviewVariant(base, "proj-$idx-$step").copy(
                                version = base.version,
                                digest = routineDigest(base),
                            )
                            val payload = RoutineVariantCodec.encodeFile(listOf(variant)).toByteArray(Charsets.UTF_8)
                            writeFileAtomically(target, payload)
                        }
                    } catch (err: Throwable) {
                        failure.compareAndSet(null, err)
                    } finally {
                        doneGate.countDown()
                    }
                }
            }
            startGate.countDown()
            assertTrue(doneGate.await(15, TimeUnit.SECONDS))
        } finally {
            pool.shutdownNow()
        }

        assertNull("Gravações paralelas não devem falhar", failure.get())
        val loaded = store.loadResult()
        assertTrue("JSON final deve permanecer legível", loaded is VariantLoadResult.Loaded)
        assertEquals(1, (loaded as VariantLoadResult.Loaded).variants.size)
        val leftovers = target.parentFile?.listFiles { f -> f.name.endsWith(".tmp") }.orEmpty()
        assertTrue("Não pode sobrar arquivo .tmp: ${leftovers.map { it.name }}", leftovers.isEmpty())

        // Falha no move precisa apagar o temporário criado.
        val dirTarget = folder.newFolder("destino-como-pasta")
        File(dirTarget, "filho.txt").writeText("impede-substituicao")
        var threw = false
        try {
            writeFileAtomically(dirTarget, "{}".toByteArray(Charsets.UTF_8))
        } catch (_: IOException) {
            threw = true
        }
        assertTrue("writeFileAtomically deve lançar IOException ao falhar", threw)
        val failedLeftovers = dirTarget.parentFile?.listFiles { f ->
            f.name.startsWith("${dirTarget.name}.") && f.name.endsWith(".tmp")
        }.orEmpty()
        assertTrue("Falha não pode deixar .tmp órfão", failedLeftovers.isEmpty())

        // SwarmRunStore.delete limpa arquivos ${target.name}.*.tmp e o legado ${target.name}.tmp.
        val runDir = folder.newFolder("runs")
        val runStore = SwarmRunStore(runDir)
        val runId = "exec-limpeza-tmp"
        val run = SwarmRun(
            id = runId,
            plan = basePlan("proj-a", "Projeto A"),
            status = SwarmTaskStatus.Completed,
            tasks = emptyMap(),
            callsSpent = 0,
            iterationsUsed = 1,
            createdAt = 1L,
            updatedAt = 2L,
        )
        assertTrue(runStore.save(run))
        val runFile = runDir.listFiles { f -> f.name.endsWith(".json") }!!.single()
        val uniqueTmp = File(runDir, "${runFile.name}.123456.tmp").apply { writeText("parcial") }
        val legacyTmp = File(runDir, "${runFile.name}.tmp").apply { writeText("legado") }

        runStore.delete(runId)
        assertFalse(runFile.exists())
        assertFalse(uniqueTmp.exists())
        assertFalse(legacyTmp.exists())
    }

    companion object {
        // Valor fixo do SHA-256 (16 hex) do JSON canônico de pilotRoutine(), conferido igual no Rust.
        const val EXPECTED_PILOT_DIGEST = "9f49e3dbd4a6320e"
    }
}
