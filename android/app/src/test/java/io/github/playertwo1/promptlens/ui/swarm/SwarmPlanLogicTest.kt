package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.swarm.PRIVACY_REVIEW_STEP_ID
import io.github.playertwo1.promptlens.swarm.RoutineValueType
import io.github.playertwo1.promptlens.swarm.SwarmBudget
import io.github.playertwo1.promptlens.swarm.SwarmContext
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.swarm.crewPlan
import io.github.playertwo1.promptlens.swarm.estimateCalls
import io.github.playertwo1.promptlens.swarm.pilotRoutine
import io.github.playertwo1.promptlens.swarm.privacyReviewVariant
import io.github.playertwo1.promptlens.swarm.validatePlan
import io.github.playertwo1.promptlens.swarm.withIsolatedRoutineStep
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmPlanLogicTest {
    private val first = SwarmAccount(AccountRef("p", "a"), "Conta A", listOf(AgentModel("m1", "Modelo 1")))
    private val second = SwarmAccount(AccountRef("p", "b"), "Conta B", listOf(AgentModel("m2", "Modelo 2")))
    private var next = 0
    private val newId = { "t${next++}" }
    private val titles = { role: SwarmRole, number: Int -> "${role.wireName} $number" }

    private fun draft() = SwarmDraft(
        SwarmPlan(
            id = "plano", version = 1, mode = SwarmMode.Parallel, goal = "objetivo", criteria = listOf("um"),
            budget = SwarmBudget(1, 2, 1), tasks = emptyList(), context = listOf(SwarmContext("c", "nota", "texto")),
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
}
