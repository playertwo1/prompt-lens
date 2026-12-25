package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.TeamworkPath
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.core.WorkspaceIsolation
import io.github.playertwo1.promptlens.core.allSwarmTemplateSpecs
import io.github.playertwo1.promptlens.core.renderSwarmPrompt
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.swarm.PRIVACY_REVIEW_STEP_ID
import io.github.playertwo1.promptlens.swarm.RoutineValueType
import io.github.playertwo1.promptlens.swarm.SwarmBudget
import io.github.playertwo1.promptlens.swarm.SwarmContext
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.swarm.SwarmRunStore
import io.github.playertwo1.promptlens.swarm.crewPlan
import io.github.playertwo1.promptlens.swarm.estimateCalls
import io.github.playertwo1.promptlens.swarm.pilotRoutine
import io.github.playertwo1.promptlens.swarm.privacyReviewVariant
import io.github.playertwo1.promptlens.swarm.validatePlan
import io.github.playertwo1.promptlens.swarm.withIsolatedRoutineStep
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.file.Files

class SwarmPlanLogicTest {
    private val first = SwarmAccount(AccountRef("p", "a"), "Conta A", listOf(AgentModel("m1", "Modelo 1")))
    private val second = SwarmAccount(AccountRef("p", "b"), "Conta B", listOf(AgentModel("m2", "Modelo 2")))
    private var next = 0
    private val newId = { "t${next++}" }
    private val titles = { role: SwarmRole, number: Int -> "${role.wireName} $number" }

    private fun draft() = SwarmDraft(
        SwarmPlan(
            id = "plano",
            version = 1,
            mode = SwarmMode.Parallel,
            goal = "objetivo",
            criteria = listOf("um"),
            budget = SwarmBudget(1, 2, 1),
            tasks = emptyList(),
            context = listOf(SwarmContext("c", "nota", "texto")),
        ),
    ).withFirstCrew(listOf(first), newId, titles)

    @Test
    fun trocarDeModoGuardaObjetivoCriteriosContextoEAssento() {
        val changed = draft().withMode(SwarmMode.Debate, newId, titles)
        assertEquals(SwarmMode.Debate, changed.plan.mode)
        assertEquals("objetivo", changed.plan.goal)
        assertEquals(listOf("um"), changed.plan.criteria)
        assertEquals(1, changed.plan.context.size)
        assertTrue(changed.plan.tasks.all { it.account == first.ref && it.modelId == "m1" })
        assertEquals(estimateCalls(changed.plan), changed.plan.budget.maxCalls)
    }

    @Test
    fun escolherOMesmoModoNaoDesfazEdicoes() {
        val draft = draft()
        assertEquals(draft, draft.withMode(SwarmMode.Parallel, newId, titles))
    }

    @Test
    fun entregaNovaTemNomeLivreERefazOLimite() {
        val plan = draft().plan
        val removedFirst = plan.copy(tasks = plan.addDelivery("x", titles).tasks.filter { it.title != "worker 1" })
        val added = removedFirst.addDelivery("y", titles)
        assertEquals("worker 1", added.tasks.first { it.id == "y" }.title)
        assertEquals(estimateCalls(added), added.budget.maxCalls)
    }

    @Test
    fun outraContaPedeConsentimentoEUsarEmTodosDesfaz() {
        val draft = draft()
        val task = draft.plan.tasks.first()
        val mixed = draft.copy(plan = draft.plan.copy(tasks = listOf(task.seated(second, second.models[0])) + draft.plan.tasks.drop(1)))
        val accounts = listOf(first, second)
        assertFalse(canStart(mixed, accounts, starting = false))
        assertTrue(canStart(mixed.copy(consented = mixed.transfers()), accounts, starting = false))
        val same = mixed.plan.seatAll(task.id)
        assertTrue(same.tasks.all { it.account == second.ref && it.modelId == "m2" })
    }

    @Test
    fun escolhaQueSaiuDoArFicaNoPlanoEImpedeOInicioEmVezDeSerTrocada() {
        val accounts = listOf(first, second)
        val vazio = draft().let { it.copy(plan = it.plan.copy(tasks = emptyList())) }
        fun comecar(choice: FunctionChoice): SwarmDraft {
            val seat = checkNotNull(seatOf(choice, accounts))
            return vazio.copy(plan = crewPlan(vazio.plan, vazio.plan.mode, seat, newId, titles)).withFirstCrew(accounts, newId, titles)
        }
        val ok = comecar(FunctionChoice(second.ref, "m2"))
        assertTrue(ok.plan.tasks.all { it.account == second.ref && it.modelId == "m2" })
        val sumidos = listOf(
            FunctionChoice(second.ref, "aposentado"),
            FunctionChoice(AccountRef("p", "saiu"), "m1"),
            FunctionChoice(AccountRef("p", "saiu"), null),
        )
        sumidos.forEach { choice ->
            val draft = comecar(choice)
            assertTrue(draft.plan.tasks.all { it.account == choice.account && it.modelId == choice.modelId.orEmpty() })
            assertEquals(draft.plan.tasks, missingSeat(draft.plan, accounts))
            assertFalse(canStart(draft, accounts, starting = false))
        }
        assertEquals(null, seatOf(FunctionChoice(null, null), accounts))
    }

    @Test
    fun naoIniciaSemContaSemObjetivoOuEnquantoInicia() {
        val draft = draft()
        assertTrue(validatePlan(draft.plan).isEmpty())
        assertTrue(canStart(draft, listOf(first), starting = false))
        assertFalse(canStart(draft, listOf(first), starting = true))
        assertFalse(canStart(draft, emptyList(), starting = false))
        assertFalse(canStart(draft, listOf(second), starting = false))
        // Sem lista confirmada pelo provedor, o modelo guardado no plano não basta.
        assertFalse(canStart(draft, listOf(first.copy(models = emptyList())), starting = false))
        assertFalse(canStart(draft.copy(plan = draft.plan.copy(goal = " ")), listOf(first), starting = false))
    }

    @Test
    fun criteriosEEntrevistaDividemAMesmaLista() {
        assertEquals(emptyList<String>(), criteriaLines(""))
        assertEquals("a\n", criteriaLines("a\n").joinToString("\n"))
        val prefix = "Como conferir: "
        val added = withAnswer(listOf("um", ""), prefix, "rodar ")
        assertEquals(listOf("um", "Como conferir: rodar "), added)
        assertEquals("rodar ", answerOf(added, prefix))
        assertEquals(listOf("um", "Como conferir: testar"), withAnswer(added, prefix, "testar"))
        assertEquals(listOf("um"), withAnswer(added, prefix, ""))
    }

    @Test
    fun etapaIsoladaExigeEntradasEConverteListaPorLinha() {
        val routineDraft = draft().withPilotRoutine()
        val isolated = routineDraft.copy(
            plan = routineDraft.plan.withIsolatedRoutineStep("esclarecer-planejar-revisar/planejar"),
        )
        assertFalse(canStart(isolated, listOf(first), starting = false))

        val parsed = parseRoutineInputDraft("Item 1\n\n Item 2 ", RoutineValueType.Lista)
        assertEquals(JsonArray(listOf(JsonPrimitive("Item 1"), JsonPrimitive("Item 2"))), parsed)
        assertEquals("Item 1\nItem 2", formatRoutineInput(parsed, RoutineValueType.Lista))
    }

    @Test
    fun withPilotRoutineAplicaVarianteDoProjetoEConflitoMarcaFlag() {
        val base = pilotRoutine()
        val variant = privacyReviewVariant(base, "proj-a")
        val draftA = draft().let { it.copy(plan = it.plan.copy(projectId = "proj-a", projectName = "A")) }
        val resolvedA = draftA.withPilotRoutine(listOf(variant), base)
        assertEquals(4, resolvedA.plan.tasks.size)
        assertTrue(resolvedA.plan.tasks.any { it.id.endsWith("/$PRIVACY_REVIEW_STEP_ID") })
        assertFalse(resolvedA.plan.routine!!.variantConflict)

        val draftB = draft().let { it.copy(plan = it.plan.copy(projectId = "proj-b", projectName = "B")) }
        val resolvedB = draftB.withPilotRoutine(listOf(variant), base)
        assertEquals(3, resolvedB.plan.tasks.size)

        val baseNoAnchor = base.copy(version = 2, steps = base.steps.filterNot { it.id == "revisar" }, budget = base.budget.copy(maxCalls = 2))
        val conflictDraft = draftA.withPilotRoutine(listOf(variant), baseNoAnchor)
        assertTrue(conflictDraft.plan.routine!!.variantConflict)
        assertFalse(canStart(conflictDraft, listOf(first), starting = false))

        // Etapa isolada continua permitida mesmo em conflito.
        val isolatedConflict = conflictDraft.copy(
            plan = conflictDraft.plan.withIsolatedRoutineStep("esclarecer-planejar-revisar/esclarecer"),
        )
        assertTrue(canStart(isolatedConflict, listOf(first), starting = false))
    }

    @Test
    fun seteTiposOficiaisSemDebateEConversaoDoDraft() {
        val specs = allSwarmTemplateSpecs()
        assertEquals(7, specs.size)
        assertFalse(specs.any { it.id.wireName.contains("debate", ignoreCase = true) })

        val promptDraft = swarmPromptDraftFrom(draft(), SwarmTemplateId.SwarmCrossModel).copy(
            slices = splitPromptLines("modA.kt\nmodB.kt").map { WorkerSlice(owns = it) },
            workspaceIsolation = WorkspaceIsolation.PerWorkerCopy,
            verifierModel = "Claude Opus",
            verification = "rodar testes",
        )
        assertEquals("objetivo", promptDraft.goal)
        assertEquals(listOf("um"), promptDraft.constraints)
        assertEquals(listOf("nota" to "texto"), promptDraft.contextNotes)

        val rendered = renderSwarmPrompt(promptDraft, lang = "pt-BR")
        assertTrue(rendered.startsWith("/swarm objetivo"))
        assertTrue(rendered.contains("modA.kt"))
        assertTrue(rendered.contains("Claude Opus"))
        assertTrue(rendered.contains("Cópias de trabalho isoladas"))
        assertTrue(rendered.contains("nota"))
    }

    @Test
    fun mapeamentoDeModoEValidacaoDoQuickSave() {
        assertEquals(SwarmTemplateId.SwarmParallelImpl, defaultTemplateFor(SwarmMode.Parallel))
        assertEquals(SwarmTemplateId.Boost, defaultTemplateFor(SwarmMode.Boost))
        assertEquals(SwarmTemplateId.Teamwork, defaultTemplateFor(SwarmMode.Teamwork))
        assertEquals(SwarmTemplateId.SwarmInvestigation, defaultTemplateFor(SwarmMode.Debate))

        var called = false
        val tooLong = evaluateQuickSaveStatus(MAX_QUICK_TEXT_CHARS + 1) {
            called = true
            true
        }
        assertEquals(SwarmPromptSaveStatus.TooLong, tooLong)
        assertFalse(called)

        assertEquals(SwarmPromptSaveStatus.Saved, evaluateQuickSaveStatus(100) { true })
        assertEquals(SwarmPromptSaveStatus.Failed, evaluateQuickSaveStatus(100) { false })

        val teamworkPrompt = renderSwarmPrompt(
            swarmPromptDraftFrom(draft(), SwarmTemplateId.Teamwork).copy(
                teamworkPath = TeamworkPath.IterativeCoding,
                teamworkDone = "Testes verdes",
            ),
            lang = "pt-BR",
        )
        assertTrue(teamworkPrompt.startsWith("/teamwork objetivo"))
        assertTrue(teamworkPrompt.contains("keep it small"))
        assertTrue(teamworkPrompt.contains("Testes verdes"))
    }

    private fun newHub(dir: java.io.File): SwarmHub = SwarmHub(
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        store = SwarmRunStore(dir),
        send = { emptyFlow() },
        isUsable = { true },
        redact = { it },
        io = Dispatchers.Unconfined,
    )

    @Test
    fun anexoDeUmMiBFicaEmMemoriaNoHubSemGravarEmDisco() {
        val dir = Files.createTempDirectory("swarm-1mib").toFile()
        try {
            val hub = newHub(dir)
            val bigBody = "A".repeat(1_048_576)
            val bigDraft = SwarmDraft(
                SwarmPlan(
                    id = "plano-1mib",
                    version = 1,
                    mode = SwarmMode.Parallel,
                    goal = "Analisar log grande",
                    criteria = emptyList(),
                    budget = SwarmBudget(1, 2, 1),
                    tasks = emptyList(),
                    context = listOf(SwarmContext("c1", "log.txt", bigBody)),
                ),
            )
            hub.setDraft(bigDraft)
            val initial = { swarmPromptDraftFrom(bigDraft, defaultTemplateFor(bigDraft.plan.mode)) }
            val created = hub.ensurePromptDraft(bigDraft.plan.id, initial)
            assertEquals(1_048_576, created.contextNotes.single().second.length)

            hub.editPromptDraft(bigDraft.plan.id, initial) {
                it.copy(template = SwarmTemplateId.SwarmInvestigation, slices = listOf(WorkerSlice(owns = "hipotese-1")))
            }
            val stored = hub.promptDraft.value
            assertEquals("plano-1mib", stored?.first)
            assertEquals(SwarmTemplateId.SwarmInvestigation, stored?.second?.template)
            assertEquals(1_048_576, stored?.second?.contextNotes?.single()?.second?.length)
            assertTrue(dir.listFiles().orEmpty().isEmpty())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun rascunhoPrivadoFicaApenasEmMemoriaELimpaAoDescartar() {
        val dir = Files.createTempDirectory("swarm-priv").toFile()
        try {
            val hub = newHub(dir)
            val privDraft = SwarmDraft(
                plan = SwarmPlan(
                    id = "plano-privado",
                    version = 1,
                    mode = SwarmMode.Boost,
                    goal = "Segredo corporativo confidencial",
                    criteria = listOf("Não vazar"),
                    budget = SwarmBudget(1, 2, 1),
                    tasks = emptyList(),
                    context = listOf(SwarmContext("c1", "privado", "conteúdo sensível")),
                ),
                isPrivate = true,
            )
            hub.setDraft(privDraft)
            val initial = { swarmPromptDraftFrom(privDraft, defaultTemplateFor(privDraft.plan.mode)) }
            hub.editPromptDraft(privDraft.plan.id, initial) { it.copy(verification = "checar tudo") }

            assertEquals("plano-privado", hub.promptDraft.value?.first)
            assertEquals("checar tudo", hub.promptDraft.value?.second?.verification)
            assertTrue(dir.listFiles().orEmpty().isEmpty())

            hub.setDraft(null)
            assertEquals(null, hub.promptDraft.value)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun sairEVoltarNaMesmaOrigemMantemEdicoesENovaOrigemReinicia() {
        val dir = Files.createTempDirectory("swarm-return").toFile()
        try {
            val hub = newHub(dir)
            val originA = draft()
            hub.setDraft(originA)
            val initialA = { swarmPromptDraftFrom(originA, defaultTemplateFor(originA.plan.mode)) }
            hub.ensurePromptDraft(originA.plan.id, initialA)
            hub.editPromptDraft(originA.plan.id, initialA) {
                it.copy(
                    template = SwarmTemplateId.Teamwork,
                    teamworkPath = TeamworkPath.IterativeCoding,
                    goal = "Objetivo editado pelo usuário",
                    slices = listOf(WorkerSlice(owns = "passo-1")),
                )
            }

            // Sair e voltar à mesma origem mantém o mesmo plan.id e reaproveita o que foi digitado.
            hub.setDraft(originA)
            val resumed = hub.ensurePromptDraft(originA.plan.id, initialA)
            assertEquals(SwarmTemplateId.Teamwork, resumed.template)
            assertEquals(TeamworkPath.IterativeCoding, resumed.teamworkPath)
            assertEquals("Objetivo editado pelo usuário", resumed.goal)
            assertEquals(listOf("passo-1"), resumed.slices.map { it.owns })

            // Abrir de outra origem (novo plan.id) descarta o rascunho anterior.
            val originB = originA.copy(plan = originA.plan.copy(id = "plano-outro", goal = "Outro objetivo"))
            hub.setDraft(originB)
            assertEquals(null, hub.promptDraft.value)
            val fresh = hub.ensurePromptDraft(originB.plan.id) {
                swarmPromptDraftFrom(originB, defaultTemplateFor(originB.plan.mode))
            }
            assertEquals("Outro objetivo", fresh.goal)
            assertEquals(SwarmTemplateId.SwarmParallelImpl, fresh.template)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun retirarFonteLimpaNotasDoPromptDraftMantendoEdicoes() {
        val dir = Files.createTempDirectory("swarm-drop-source").toFile()
        try {
            val hub = newHub(dir)
            val remoteId = SourceAttachmentId("fonte-drive", staleAccepted = false, nonce = "doc-1").encode()
            val sourceDraft = SwarmDraft(
                SwarmPlan(
                    id = "plano-fonte",
                    version = 1,
                    mode = SwarmMode.Parallel,
                    goal = "Objetivo original",
                    criteria = listOf("Sem regressão"),
                    budget = SwarmBudget(1, 2, 1),
                    tasks = emptyList(),
                    context = listOf(
                        SwarmContext(remoteId, "spec.md", "texto secreto do drive"),
                        SwarmContext("local-1", "spec.md", "texto local permitido"),
                    ),
                ),
            )
            hub.setDraft(sourceDraft)
            val initial = { swarmPromptDraftFrom(sourceDraft, defaultTemplateFor(sourceDraft.plan.mode)) }
            hub.ensurePromptDraft(sourceDraft.plan.id, initial)
            hub.editPromptDraft(sourceDraft.plan.id, initial) {
                it.copy(
                    template = SwarmTemplateId.SwarmCrossModel,
                    goal = "Objetivo editado",
                    slices = listOf(WorkerSlice(owns = "modulo-a")),
                )
            }

            val before = renderSwarmPrompt(checkNotNull(hub.promptDraft.value).second, "pt-BR")
            assertTrue(before.contains("texto secreto do drive"))
            assertTrue(before.contains("texto local permitido"))

            hub.dropSources(setOf("fonte-drive"))

            val afterDraft = checkNotNull(hub.promptDraft.value).second
            assertEquals(SwarmTemplateId.SwarmCrossModel, afterDraft.template)
            assertEquals("Objetivo editado", afterDraft.goal)
            assertEquals(listOf("modulo-a"), afterDraft.slices.map { it.owns })
            assertEquals(listOf("spec.md" to "texto local permitido"), afterDraft.contextNotes)

            val after = renderSwarmPrompt(afterDraft, "pt-BR")
            assertFalse(after.contains("texto secreto do drive"))
            assertTrue(after.contains("texto local permitido"))
        } finally {
            dir.deleteRecursively()
        }
    }
}
