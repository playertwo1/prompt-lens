package io.github.playertwo1.promptlens

import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.swarm.ArtifactRef
import io.github.playertwo1.promptlens.swarm.SwarmArtifact
import io.github.playertwo1.promptlens.swarm.SwarmBudget
import io.github.playertwo1.promptlens.swarm.SwarmContext
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmOutcome
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmReview
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmRunStore
import io.github.playertwo1.promptlens.swarm.SwarmSeat
import io.github.playertwo1.promptlens.swarm.SwarmTaskSpec
import io.github.playertwo1.promptlens.swarm.SwarmTaskState
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.swarm.Verdict
import io.github.playertwo1.promptlens.swarm.pilotRoutine
import io.github.playertwo1.promptlens.swarm.routinePlan
import io.github.playertwo1.promptlens.ui.navigation.LensApp
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * Criador de prompts de enxame e histórico estático somente leitura (Opção C · E6) ligados ao app real.
 */
@RunWith(AndroidJUnit4::class)
class SwarmFlowTest {
    @get:Rule
    val rule = createComposeRule()

    private val base = InstrumentationRegistry.getInstrumentation().targetContext
    private val context = IsolatedContext(base, "enxame")
    private val agent = FakeAgent()
    private val account = AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID)
    private var theme by mutableStateOf(ThemeMode.Dark)
    private var graph by mutableStateOf<AppGraph?>(null)

    @After
    fun tearDown() {
        context.clear()
    }

    private fun open(vararg adapters: AgentAdapter): AppGraph {
        context.clear()
        return build(*adapters).also { created -> show(created) }
    }

    private fun build(vararg adapters: AgentAdapter): AppGraph {
        val created = AppGraph(context, adapters.toList())
        runBlocking { created.agents.awaitRestored() }
        rule.waitUntil(WAIT) { created.swarm.loaded.value }
        return created
    }

    private fun show(created: AppGraph) {
        graph = created
        rule.setContent {
            PromptLensTheme(mode = theme) {
                graph?.let { current -> key(current) { LensApp(current, pendingRoute = null, onRouteConsumed = {}) } }
            }
        }
    }

    private fun str(id: Int, vararg args: Any): String = base.getString(id, *args)

    private fun waitText(text: String) = rule.waitUntil(WAIT) { rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }

    private fun waitTag(tag: String) = rule.waitUntil(WAIT) { rule.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty() }

    private fun click(text: String) {
        waitText(text)
        rule.onAllNodes(hasText(text)).onFirst().performScrollTo().performClick()
    }

    private fun tap(tag: String) {
        waitTag(tag)
        rule.onNodeWithTag(tag).performScrollTo().performClick()
    }

    private fun area(id: Int) = rule.openArea(str(id))

    private fun openFromList(goal: String) {
        area(R.string.area_agentes)
        waitText(str(R.string.agents_filter_swarms))
        rule.onNodeWithText(str(R.string.agents_filter_swarms)).performClick()
        waitText(goal)
        rule.onNodeWithText(goal).performClick()
        waitTag("swarm_run")
    }

    private fun seedRun(run: SwarmRun) {
        val store = SwarmRunStore(File(context.noBackupFilesDir, "swarm"))
        assertTrue(store.save(run))
    }

    private fun stored(): List<File> = File(context.noBackupFilesDir, "swarm").listFiles().orEmpty().toList()

    private fun reply(text: String) = FakeAgent.Script.success(text, chunks = 1, delayMs = 10)

    @Test
    fun emptyHomeOpensStandaloneSwarmCreatorAndReturnsOnBack() {
        val app = open()
        click(str(R.string.start_swarm_creator))
        waitTag("swarm_mode_swarm_parallel_impl")
        assertEquals("", app.swarm.draft.value?.plan?.goal)
        rule.onNode(hasContentDescription(str(R.string.action_back))).performClick()
        waitText(str(R.string.start_swarm_creator))
    }

    @Test
    fun agentsTabUnauthenticatedAndAuthenticatedOfferStandaloneSwarmCreator() {
        val app = open()
        area(R.string.area_agentes)
        waitText(str(R.string.agents_connect_first))
        // A barra de ações é fixa: não há área rolável até o botão.
        rule.onNodeWithText(str(R.string.agents_create_swarm_prompt)).performClick()
        waitTag("swarm_mode_swarm_parallel_impl")
        assertEquals("", app.swarm.draft.value?.plan?.goal)
        rule.onNode(hasContentDescription(str(R.string.action_back))).performClick()
        waitText(str(R.string.agents_connect_first))

        // O conteúdo só pode ser definido uma vez por teste: o novo grafo entra pelo estado.
        context.clear()
        val connected = build(agent)
        rule.runOnIdle { graph = connected }
        runBlocking { agent.connect { } }
        area(R.string.area_agentes)
        waitText(str(R.string.agents_new_conversation))
        waitText(str(R.string.agents_new_private))
        // A barra de ações é fixa: não há área rolável até o botão.
        rule.onNodeWithText(str(R.string.agents_create_swarm_prompt)).performClick()
        waitTag("swarm_mode_swarm_parallel_impl")
        assertEquals("", connected.swarm.draft.value?.plan?.goal)
        rule.onNode(hasContentDescription(str(R.string.action_back))).performClick()
        waitText(str(R.string.agents_new_conversation))
    }

    @Test
    fun editorGoalReachesTheBuilderAndReturnsToTheEditor() {
        val app = open(agent)
        rule.onNode(hasSetTextAction()).performTextInput("Plano de busca")
        click(str(R.string.shortcut_swarm))
        tap("swarm_mode_swarm_parallel_impl")
        tap("swarm_define")
        waitTag("swarm_goal")
        rule.onNode(hasContentDescription(str(R.string.action_back))).performClick()
        tap("swarm_define")
        assertEquals("Plano de busca", app.swarm.draft.value?.plan?.goal)
        agent.enqueue(reply("MODELOS: swarm_parallel_impl\nMOTIVO: partes independentes\nAVISOS: nenhum\nPROMPT:\n/swarm Plano de busca"))
        tap("swarm_enhance_ai")
        tap("swarm_open_editor")
        rule.waitUntil(WAIT) { app.editor.state.value.draft.text == "/swarm Plano de busca" }
        assertEquals(1, agent.requestCount.get())
    }

    @Test
    fun conversationBecomesContextInPromptBuilder() {
        val app = open(agent)
        converse(app, private = false)
        rule.onNode(hasContentDescription(str(R.string.conversa_swarm))).performClick()
        tap("swarm_define")
        rule.onNodeWithTag("swarm_goal").performScrollTo().performTextInput("Revisar a resposta")
        val draft = checkNotNull(app.swarm.draft.value)
        assertEquals(1, draft.plan.context.size)
        assertTrue("Como salvar os filtros?" in draft.plan.context.single().text)
        assertEquals(account, draft.originAccount)
    }

    @Test
    fun privateConversationDraftLeavesNoFile() {
        val app = open(agent)
        converse(app, private = true)
        rule.onNode(hasContentDescription(str(R.string.conversa_swarm))).performClick()
        tap("swarm_define")
        rule.onNodeWithTag("swarm_goal").performScrollTo().performTextInput("Segredo do plano")
        val draft = checkNotNull(app.swarm.draft.value)
        assertTrue(draft.isPrivate)
        rule.waitForIdle()
        assertTrue(stored().isEmpty())
    }

    @Test
    fun legacySavedRunOpensReadOnlyWithoutResending() {
        context.clear()
        val now = System.currentTimeMillis()
        val plan = SwarmPlan(
            id = "plan-saved",
            version = 1,
            mode = SwarmMode.Parallel,
            goal = "Plano guardado",
            budget = SwarmBudget(maxCalls = 4, maxConcurrency = 2, maxIterations = 1),
            tasks = listOf(SwarmTaskSpec("w1", "Requisitos", SwarmRole.Worker, "", account, "simulado-rapido")),
        )
        seedRun(
            SwarmRun(
                id = "run-saved",
                plan = plan,
                status = SwarmTaskStatus.Completed,
                outcome = SwarmOutcome.Complete,
                callsSpent = 1,
                tasks = mapOf("w1" to SwarmTaskState("w1", SwarmTaskStatus.Completed, latestArtifactId = "w1", latestArtifactVersion = 1)),
                artifacts = listOf(SwarmArtifact("w1", 1, "w1", SwarmRole.Worker, account, "simulado-rapido", "Resultado guardado", createdAt = now)),
                finalSummary = "Resultado guardado",
                createdAt = now,
                updatedAt = now,
            ),
        )

        val again = FakeAgent()
        val app = build(again)
        show(app)
        openFromList("Plano guardado")
        waitText("Resultado guardado")
        assertTrue(rule.onAllNodes(hasTestTag("swarm_resume")).fetchSemanticsNodes().isEmpty())
        assertTrue(rule.onAllNodes(hasTestTag("swarm_pause")).fetchSemanticsNodes().isEmpty())
        assertTrue(rule.onAllNodes(hasTestTag("swarm_cancel")).fetchSemanticsNodes().isEmpty())
        assertEquals(0, again.requestCount.get())
    }

    @Test
    fun reviewedResultSavesPromptOnce() {
        context.clear()
        val now = System.currentTimeMillis()
        val plan = SwarmPlan(
            id = "plan-rev",
            version = 1,
            mode = SwarmMode.Teamwork,
            goal = "Plano revisado",
            budget = SwarmBudget(maxCalls = 6, maxConcurrency = 1, maxIterations = 2),
            tasks = listOf(
                SwarmTaskSpec("m1", "Marco 1", SwarmRole.Executor, "", account, "simulado-rapido"),
                SwarmTaskSpec("m2", "Marco 2", SwarmRole.Executor, "", account, "simulado-rapido", dependsOn = listOf("m1")),
                SwarmTaskSpec("r1", "Revisão", SwarmRole.Reviewer, "", account, "simulado-rapido", dependsOn = listOf("m1", "m2")),
            ),
            context = (1..3).map { SwarmContext("c$it", "Nota $it", "x") },
            projectName = "Atlas",
        )
        val m1v1 = SwarmArtifact("m1", 1, "m1", SwarmRole.Executor, account, "simulado-rapido", "Plano v1", createdAt = now, invalidated = true)
        val r1v1 = SwarmArtifact("r1", 1, "r1", SwarmRole.Reviewer, account, "simulado-rapido", "{}", inputRefs = listOf(ArtifactRef("m1", 1)), createdAt = now)
        val m1v2 = SwarmArtifact("m1", 2, "m1", SwarmRole.Executor, account, "simulado-rapido", "Plano v2", createdAt = now)
        val r1v2 = SwarmArtifact("r1", 2, "r1", SwarmRole.Reviewer, account, "simulado-rapido", "{}", inputRefs = listOf(ArtifactRef("m1", 2)), createdAt = now)
        val m2v1 = SwarmArtifact("m2", 1, "m2", SwarmRole.Executor, account, "simulado-rapido", "Casos", createdAt = now)
        val r1v3 = SwarmArtifact("r1", 3, "r1", SwarmRole.Reviewer, account, "simulado-rapido", "{}", inputRefs = listOf(ArtifactRef("m2", 1)), createdAt = now)
        seedRun(
            SwarmRun(
                id = "run-rev",
                plan = plan,
                status = SwarmTaskStatus.Completed,
                outcome = SwarmOutcome.Complete,
                callsSpent = 6,
                tasks = mapOf(
                    "m1" to SwarmTaskState("m1", SwarmTaskStatus.Completed, latestArtifactId = "m1", latestArtifactVersion = 2),
                    "m2" to SwarmTaskState("m2", SwarmTaskStatus.Completed, latestArtifactId = "m2", latestArtifactVersion = 1),
                    "r1" to SwarmTaskState("r1", SwarmTaskStatus.Completed, latestArtifactId = "r1", latestArtifactVersion = 3),
                ),
                artifacts = listOf(m1v1, r1v1, m1v2, r1v2, m2v1, r1v3),
                reviews = listOf(
                    SwarmReview("r1@1", "r1", SwarmRole.Reviewer, account, "simulado-rapido", "m1", 1, Verdict.Reject, listOf("Falta o produto esgotado."), createdAt = now, invalidated = true),
                    SwarmReview("r1@2", "r1", SwarmRole.Reviewer, account, "simulado-rapido", "m1", 2, Verdict.Approve, createdAt = now),
                    SwarmReview("r1@3", "r1", SwarmRole.Reviewer, account, "simulado-rapido", "m2", 1, Verdict.Approve, createdAt = now),
                ),
                finalSummary = "Plano v2\n\nCasos",
                createdAt = now,
                updatedAt = now,
            ),
        )

        val app = build(agent)
        show(app)
        openFromList("Plano revisado")
        waitText(base.resources.getQuantityString(R.plurals.swarm_milestones_approved, 2, 2))
        waitText(str(R.string.swarm_run_version_reviewed, 2))
        waitText("Falta o produto esgotado.")
        waitText(str(R.string.swarm_run_open_review))
        tap("swarm_sources")
        waitText("Nota 3")
        tap("swarm_save_prompt")
        tap("swarm_save_prompt")
        waitText(str(R.string.swarm_run_saved_note))
        val prompts = app.library.state.value.quick.prompts.filter { it.title == "Plano revisado" }
        assertEquals(1, prompts.size)
        assertEquals("Plano v2\n\nCasos", prompts.single().text)
        tap("swarm_insert")
        rule.waitUntil(WAIT) { app.editor.state.value.draft.text == "Plano v2\n\nCasos" }
    }

    @Test
    fun savedRoutineRunReadsAsText() {
        context.clear()
        val now = System.currentTimeMillis()
        val seat = SwarmSeat(account, "simulado-rapido", "Simulado", "Simulado rápido")
        val plan = routinePlan(
            SwarmPlan("plan-rot", 1, SwarmMode.Parallel, "Busca salva", budget = SwarmBudget(3, 1, 1), tasks = emptyList()),
            pilotRoutine(),
            seat,
        )
        val taskIds = plan.tasks.map { it.id }
        seedRun(
            SwarmRun(
                id = "run-rot",
                plan = plan,
                status = SwarmTaskStatus.Completed,
                outcome = SwarmOutcome.Complete,
                callsSpent = 3,
                tasks = taskIds.associateWith { SwarmTaskState(it, SwarmTaskStatus.Completed, latestArtifactId = it, latestArtifactVersion = 1) },
                artifacts = listOf(
                    SwarmArtifact(taskIds[0], 1, taskIds[0], SwarmRole.Worker, account, "simulado-rapido", CLARIFIED, createdAt = now),
                    SwarmArtifact(taskIds[1], 1, taskIds[1], SwarmRole.Worker, account, "simulado-rapido", PLANNED, createdAt = now),
                    SwarmArtifact(taskIds[2], 1, taskIds[2], SwarmRole.Verifier, account, "simulado-rapido", REVIEWED, createdAt = now),
                ),
                finalSummary = REVIEWED,
                createdAt = now,
                updatedAt = now,
            ),
        )

        val app = build(agent)
        show(app)
        openFromList("Busca salva")
        waitTag("swarm_insert")
        val expected = "**${str(R.string.swarm_routine_field_verdict)}**\n\n${str(R.string.swarm_verdict_approve)}\n\n" +
            "**${str(R.string.swarm_routine_field_pending)}**\n\n- Medir a abertura"
        waitText("Medir a abertura")
        assertNoText("\"parecer\"")
        tap("swarm_insert")
        rule.waitUntil(WAIT) { app.editor.state.value.draft.text == expected }
    }

    private fun assertNoText(text: String) = assertTrue(text, rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isEmpty())

    private fun converse(app: AppGraph, private: Boolean) {
        val id = rule.runOnIdle {
            val created = checkNotNull(app.sessions.createSession(account, "simulado-rapido", "Simulado rápido", isPrivate = private))
            app.sessions.send(created, "Como salvar os filtros?")
            created
        }
        rule.waitUntil(WAIT) {
            app.sessions.sessions.value.first { it.id == id }.messages.lastOrNull()?.state == MessageState.Completed
        }
        agent.requestCount.set(0)
        area(R.string.area_agentes)
        waitText("Como salvar os filtros?")
        rule.onAllNodes(hasText("Como salvar os filtros?", substring = true)).onFirst().performClick()
        waitText("[Simulado]")
    }

    private companion object {
        const val WAIT = 15_000L
        const val CLARIFIED = """{"escopo":"Guardar a busca","criterios":["Restaura ao voltar"]}"""
        const val PLANNED = """{"plano":"Guardar os filtros por produto","etapas":["Salvar","Restaurar"]}"""
        const val REVIEWED = """{"parecer":"approve","pendencias":["Medir a abertura"]}"""
    }
}
