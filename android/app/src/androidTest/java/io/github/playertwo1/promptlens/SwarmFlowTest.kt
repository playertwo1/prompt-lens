package io.github.playertwo1.promptlens

import android.content.Context
import android.content.ContextWrapper
import android.content.SharedPreferences
import android.graphics.Bitmap
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.swarm.SwarmContext
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmSeat
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.swarm.crewPlan
import io.github.playertwo1.promptlens.ui.navigation.LensApp
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Enxame ligado ao app (A14 a A18): a navegação real, o grafo real e arquivos próprios, com o provedor
 * simulado do debug. Nada toca os dados do app instalado.
 */
@RunWith(AndroidJUnit4::class)
class SwarmFlowTest {
    @get:Rule
    val rule = createComposeRule()

    private val base = InstrumentationRegistry.getInstrumentation().targetContext
    private val context = Isolated(base)
    private val agent = FakeAgent()
    private var theme by mutableStateOf(ThemeMode.Dark)
    private var graph by mutableStateOf<AppGraph?>(null)

    @After
    fun tearDown() {
        context.clear()
    }

    /** Segundo provedor simulado, para o plano usar uma conta diferente da conversa de origem. */
    private class Other(val inner: FakeAgent = FakeAgent()) : AgentAdapter by inner {
        override val providerId = REF.providerId
        override val displayName = "Outra"
        override val accounts = MutableStateFlow(inner.accounts.value.map { it.copy(ref = REF, displayName = "Outra conta") })

        companion object {
            val REF = AccountRef("simulado-b", "conta-b")
        }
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

    private fun waitText(text: String) =
        rule.waitUntil(WAIT) { rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }

    private fun waitTag(tag: String) =
        rule.waitUntil(WAIT) { rule.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty() }

    private fun click(text: String) {
        waitText(text)
        rule.onAllNodes(hasText(text)).onFirst().performScrollTo().performClick()
    }

    private fun tap(tag: String) {
        waitTag(tag)
        rule.onNodeWithTag(tag).performScrollTo().performClick()
    }

    /** Item da barra de baixo. */
    private fun area(id: Int) = rule.openArea(str(id))

    private fun openFromList(goal: String) {
        area(R.string.area_agentes)
        waitText(str(R.string.agents_filter_swarms))
        rule.onNodeWithText(str(R.string.agents_filter_swarms)).performClick()
        waitText(goal)
        rule.onNodeWithText(goal).performClick()
        waitTag("swarm_run")
    }

    private fun AppGraph.run(): SwarmRun = swarm.runs.value.values.single()

    private fun waitDone(graph: AppGraph) = rule.waitUntil(WAIT) {
        graph.swarm.runs.value.values.singleOrNull()?.status.let { it != null && it != SwarmTaskStatus.Running }
    }

    private fun stored(): List<File> = File(context.noBackupFilesDir, "swarm").listFiles().orEmpty().toList()

    /** Só o que a próxima abertura lê: o temporário da gravação atômica ainda não vale. */
    private fun saved(): List<File> = stored().filter { it.name.endsWith(".json") }

    private fun reply(text: String) = FakeAgent.Script.success(text, chunks = 1, delayMs = 10)

    private val approve = """{"verdict":"approve","summary":"Cobre o pedido."}"""

    @Test
    fun editorToRunAndInsert() {
        val app = open(agent)
        agent.enqueue(reply("Requisitos"), reply("Riscos"), reply("Resultado integrado"), reply(approve))
        rule.onNode(hasSetTextAction()).performTextInput("Plano de busca")
        click(str(R.string.shortcut_swarm))
        tap("swarm_mode_parallel")
        tap("swarm_define")
        waitTag("swarm_start")
        rule.waitUntil(WAIT) { app.swarm.draft.value?.plan?.tasks?.isNotEmpty() == true }
        // Voltar guarda o plano em montagem.
        rule.onNode(hasContentDescription(str(R.string.action_back))).performClick()
        tap("swarm_define")
        assertEquals("Plano de busca", app.swarm.draft.value?.plan?.goal)
        tap("swarm_start")
        waitTag("swarm_run")
        waitDone(app)
        waitTag("swarm_insert")
        assertEquals("Resultado integrado", app.run().finalSummary)
        assertEquals(4, agent.requestCount.get())
        tap("swarm_insert")
        rule.waitUntil(WAIT) { app.editor.state.value.draft.text == "Resultado integrado" }
        waitText("Resultado integrado")
    }

    @Test
    fun conversationBecomesContextWithConsent() {
        val other = Other()
        val app = open(agent, other)
        app.agentPreferences.setSwarm(FunctionChoice(Other.REF, "simulado-padrao"))
        converse(app, private = false)
        rule.onNode(hasContentDescription(str(R.string.conversa_swarm))).performClick()
        tap("swarm_define")
        rule.onNodeWithTag("swarm_goal").performScrollTo().performTextInput("Revisar a resposta")
        rule.waitUntil(WAIT) { app.swarm.draft.value?.plan?.tasks?.isNotEmpty() == true }
        val draft = app.swarm.draft.value!!
        assertTrue(draft.plan.tasks.all { it.account == Other.REF && it.modelId == "simulado-padrao" })
        assertEquals(1, draft.plan.context.size)
        assertTrue("Como salvar os filtros?" in draft.plan.context.single().text)
        assertEquals(AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID), draft.originAccount)
        rule.onNodeWithTag("swarm_start").performScrollTo().assertIsNotEnabled()
        tap("swarm_consent")
        rule.onNodeWithTag("swarm_start").performScrollTo().assertIsEnabled()
        tap("swarm_start")
        waitTag("swarm_run")
        waitDone(app)
        assertEquals(4, other.inner.requestCount.get())
    }

    @Test
    fun privateRunLeavesNoFile() {
        val app = open(agent)
        converse(app, private = true)
        rule.onNode(hasContentDescription(str(R.string.conversa_swarm))).performClick()
        tap("swarm_define")
        rule.onNodeWithTag("swarm_goal").performScrollTo().performTextInput("Segredo do plano")
        tap("swarm_start")
        waitTag("swarm_run")
        waitDone(app)
        waitTag("swarm_insert")
        assertTrue(app.swarm.isPrivate(app.run().id))
        assertTrue(rule.onAllNodes(hasText(str(R.string.swarm_run_continue))).fetchSemanticsNodes().isEmpty())
        rule.waitForIdle()
        assertTrue(stored().isEmpty())
        // Aparece em Agentes enquanto o processo vive.
        repeat(2) { rule.onNode(hasContentDescription(str(R.string.action_back))).performClick() }
        openFromList("Segredo do plano")
    }

    @Test
    fun recreatedHubShowsRunWithoutResending() {
        val first = open(agent)
        agent.enqueue(reply("Requisitos"), reply("Riscos"), reply("Resultado guardado"), reply(approve))
        start(first, plan(first, SwarmMode.Parallel, "Plano guardado"))
        waitDone(first)
        // Só o estado final gravado serve: o texto do integrador chega ao arquivo antes.
        rule.waitUntil(WAIT) { saved().any { "\"finalSummary\":\"Resultado guardado\"" in it.readText() } }

        val again = FakeAgent()
        val second = build(again)
        rule.runOnIdle { graph = second }
        openFromList("Plano guardado")
        waitText("Resultado guardado")
        assertEquals(0, again.requestCount.get())
    }

    @Test
    fun reviewedResultSavesPromptOnce() {
        val app = open(agent)
        val reject = """{"verdict":"reject","objections":["Falta o produto esgotado."]}"""
        agent.enqueue(reply("Plano v1"), reply(reject), reply("Plano v2"), reply(approve), reply("Casos"), reply(approve))
        start(
            app,
            plan(app, SwarmMode.Teamwork, "Plano revisado").copy(
                projectName = "Atlas",
                context = (1..3).map { SwarmContext("c$it", "Nota $it", "x") },
            ),
        )
        waitDone(app)
        openFromList("Plano revisado")
        waitText(base.resources.getQuantityString(R.plurals.swarm_milestones_approved, 2, 2))
        waitText(str(R.string.swarm_run_version_reviewed, 2))
        waitText("Falta o produto esgotado.")
        waitText(str(R.string.swarm_run_open_review))
        shot("A19")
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
    fun routineRunsInOrderAndReadsAsText() {
        val app = open(agent)
        agent.enqueue(reply(CLARIFIED), reply(PLANNED), reply(REVIEWED))
        chooseRoutine("Busca salva")
        audit()
        tap("swarm_start")
        waitTag("swarm_run")
        waitDone(app)
        waitTag("swarm_insert")
        assertEquals(listOf("esclarecer", "planejar", "revisar"), app.run().artifacts.map { it.taskId.substringAfterLast('/') })
        assertEquals(3, agent.requestCount.get())
        val expected = "**${str(R.string.swarm_routine_field_verdict)}**\n\n${str(R.string.swarm_verdict_approve)}\n\n" +
            "**${str(R.string.swarm_routine_field_pending)}**\n\n- Medir a abertura"
        waitText("Medir a abertura")
        assertNoText("\"parecer\"")
        waitText(base.resources.getQuantityString(R.plurals.swarm_tasks_done, 3, 3, 3))
        audit()
        shot("S17-rotina")

        // O detalhe do plano e o da revisão mostram os campos, não JSON nem "parecer ilegível".
        click("planejar")
        waitText("Guardar os filtros por produto")
        assertNoText("\"plano\"")
        rule.onNode(hasContentDescription(str(R.string.action_back))).performClick()
        waitTag("swarm_run")
        click("revisar")
        waitText(str(R.string.swarm_art_author))
        waitText("Medir a abertura")
        assertNoText(str(R.string.swarm_verdict_invalid))
        audit()
        shot("S17-revisao")
        tap("swarm_insert")
        rule.waitUntil(WAIT) { app.editor.state.value.draft.text == expected }
    }

    @Test
    fun routineVariantStaysInItsProject() {
        val app = open(agent)
        project(app, "alpha")
        val alpha = checkNotNull(app.projects.state.value.activeProject).id
        chooseRoutine("Busca salva")
        fun steps() = app.swarm.draft.value?.plan?.tasks?.size
        assertEquals(3, steps())
        tap("swarm_variant_offer")
        waitText(str(R.string.swarm_variant_cost_compare, 3, 4))
        audit()
        shot("S18-previa")
        assertEquals(3, steps())
        tap("swarm_variant_apply")
        rule.waitUntil(WAIT) { steps() == 4 }
        waitText(str(R.string.swarm_variant_active_note, "alpha"))
        shot("S18-ativa")

        project(app, "beta")
        rule.waitUntil(WAIT) { steps() == 3 }
        waitTag("swarm_variant_offer")
        rule.runOnIdle { app.projects.selectRecentProject(alpha) }
        rule.waitUntil(WAIT) { steps() == 4 }
        tap("swarm_variant_undo")
        rule.waitUntil(WAIT) { steps() == 3 && app.swarm.variants.value.isEmpty() }

        tap("swarm_variant_offer")
        tap("swarm_variant_apply")
        rule.waitUntil(WAIT) { steps() == 4 }
        assertEquals(0, agent.requestCount.get())
        agent.enqueue(reply(CLARIFIED), reply(PLANNED), reply(REVIEWED), reply(REVIEWED))
        tap("swarm_start")
        waitTag("swarm_run")
        waitDone(app)
        assertEquals(4, agent.requestCount.get())
        assertEquals(SwarmTaskStatus.Completed, app.run().status)
    }

    /** Do editor ao plano da rotina pronta, só com toques. */
    private fun chooseRoutine(goal: String) {
        rule.onNode(hasSetTextAction()).performTextInput(goal)
        click(str(R.string.shortcut_swarm))
        tap("swarm_routine_pilot")
        audit()
        tap("swarm_define")
        waitTag("swarm_start")
        rule.waitUntil(WAIT) { rule.onAllNodes(hasText("revisar")).fetchSemanticsNodes().isNotEmpty() }
    }

    private fun project(app: AppGraph, name: String) {
        rule.runOnIdle { app.projects.createProject(name) }
        rule.waitUntil(WAIT) { app.projects.state.value.activeProject?.name == name }
    }

    private fun assertNoText(text: String) =
        assertTrue(text, rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isEmpty())

    /** O que o leitor de tela anuncia: todo controle tem nome e, se não estiver cortado pela rolagem, 48 dp de toque. */
    private fun audit() {
        rule.waitForIdle()
        val min = with(rule.density) { 48.dp.toPx() } - 1f
        val problems = rule.onAllNodes(hasClickAction()).fetchSemanticsNodes().mapNotNull { node ->
            val config = node.config
            val names = config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } +
                config.getOrNull(SemanticsProperties.ContentDescription).orEmpty() +
                listOfNotNull(config.getOrNull(SemanticsProperties.EditableText)?.text)
            val whole = node.boundsInRoot.height >= node.size.height - 1f && node.boundsInRoot.width >= node.size.width - 1f
            val touch = node.touchBoundsInRoot
            when {
                names.all { it.isBlank() } -> "sem nome: $config"
                whole && (touch.height < min || touch.width < min) -> "alvo pequeno ${touch.width}x${touch.height}: $names"
                else -> null
            }
        }
        assertTrue(problems.joinToString("\n"), problems.isEmpty())
    }

    /** Capturas das telas A14 a A18 nos dois temas, com dados que imitam a referência. */
    @Test
    fun screenshots() {
        var app = open(agent)
        rule.onNode(hasSetTextAction()).performTextInput("Plano de busca")
        click(str(R.string.shortcut_swarm))
        tap("swarm_mode_teamwork")
        rule.runOnIdle {
            app.swarm.editDraft {
                it.copy(plan = it.plan.copy(projectName = "Atlas", context = (1..3).map { n -> SwarmContext("c$n", "Nota $n", "x") }))
            }
        }
        shot("A14")
        tap("swarm_define")
        waitTag("swarm_start")
        shot("A14-plano")

        // Cada modo num aplicativo limpo, como na referência: uma execução por tela.
        fun scene(name: String, mode: SwarmMode, goal: String, scripts: List<FakeAgent.Script>, calls: Int, edit: (SwarmPlan) -> SwarmPlan) {
            val fresh = FakeAgent()
            rule.runOnIdle { graph = null }
            context.clear()
            app = build(fresh)
            fresh.enqueue(*scripts.toTypedArray())
            start(app, edit(plan(app, mode, goal)))
            rule.waitUntil(WAIT) { fresh.requestCount.get() >= calls }
            rule.runOnIdle { graph = app }
            openFromList(goal)
            shot(name)
        }
        val hang = FakeAgent.Script.hang()

        scene("A15", SwarmMode.Parallel, "Plano de busca", listOf(reply("Lista"), reply("Riscos"), hang, hang), 4) { plan ->
            val named = plan.copy(projectName = "Atlas").withNames(
                listOf("Requisitos" to "Ana", "Riscos de navegação" to "Bruno", "Cenários de teste" to "Clara", "Acessibilidade" to "Davi"),
            )
            named.copy(budget = named.budget.copy(maxCalls = 6, maxConcurrency = 4))
        }
        scene(
            "A16", SwarmMode.Boost, "Restaurar os filtros",
            listOf(
                reply("Salvar estado da tela"),
                reply("""{"verdict":"reject","objections":["Processo encerrado em segundo plano"]}"""),
                reply("Restaurar o estado salvo"),
                hang,
            ),
            4,
        ) { it.copy(criteria = listOf("Restaurar sem duplicar.")) }
        val reject = """{"verdict":"reject","objections":["O plano não cobre o retorno quando o produto saiu do catálogo."]}"""
        scene(
            "A17", SwarmMode.Teamwork, "Revisão do plano",
            listOf(reply("Plano, primeira versão"), reply(reject), reply("Plano, segunda versão"), reply(reject)),
            4,
        ) { it.copy(projectName = "Atlas").titled("Plano", "Casos de teste", "Revisão").withModels(listOf("Ana", "Ana", "Bruno")) }
        scene(
            "A18", SwarmMode.Debate, "Onde salvar o estado?",
            listOf(
                reply("Em memória. Menos gravações, adequado para uma visita curta ao produto."),
                reply("Estado salvo. Recupera os filtros mesmo quando o Android recria a tela."),
                reply("Perde os filtros se o processo morrer."),
                reply("Grava um pouco mais."),
                reply("""{"verdict":"approve","summary":"Usar estado salvo. A recuperação após interrupção é um requisito do piloto."}"""),
            ),
            5,
        ) { it.titled("Ana", "Bruno", "Clara").withModels(listOf("em memória", "estado salvo", "árbitro")) }
    }

    private fun SwarmPlan.titled(vararg titles: String) =
        copy(tasks = tasks.mapIndexed { i, task -> task.copy(title = titles.getOrElse(i) { task.title }) })

    private fun SwarmPlan.withModels(names: List<String>) =
        copy(tasks = tasks.mapIndexed { i, task -> task.copy(modelName = names.getOrElse(i) { task.modelName }) })

    /** Quatro entregas nomeadas, mais integrador e verificador. */
    private fun SwarmPlan.withNames(names: List<Pair<String, String>>): SwarmPlan {
        val producer = tasks.first()
        val others = tasks.filter { it.role != SwarmRole.Worker }
        val workers = names.mapIndexed { i, (title, model) -> producer.copy(id = "w$i", title = title, modelName = model) }
        val ids = workers.map { it.id }
        return copy(tasks = workers + others.map { if (it.role == SwarmRole.Integrator) it.copy(dependsOn = ids) else it })
    }

    private fun plan(graph: AppGraph, mode: SwarmMode, goal: String): SwarmPlan {
        val seat = SwarmSeat(
            AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID),
            "simulado-rapido", "Simulado", "Simulado rápido",
        )
        val empty = SwarmPlan(
            id = graph.swarm.newId(), version = 1, mode = mode, goal = goal,
            budget = io.github.playertwo1.promptlens.swarm.SwarmBudget(1, 2, 2), tasks = emptyList(),
        )
        return crewPlan(empty, mode, seat, graph.swarm::newId) { role, number -> "${role.wireName} $number" }
    }

    private fun start(graph: AppGraph, plan: SwarmPlan) {
        val result = runBlocking(Dispatchers.Main) {
            graph.swarm.setDraft(SwarmDraft(plan))
            graph.swarm.start()
        }
        assertTrue("$result", result is SwarmHub.Result.Started)
    }

    /** Uma conversa com uma resposta, aberta a partir de Agentes. */
    private fun converse(app: AppGraph, private: Boolean) {
        val id = rule.runOnIdle {
            val ref = AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID)
            val created = checkNotNull(app.sessions.createSession(ref, "simulado-rapido", "Simulado rápido", isPrivate = private))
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

    private fun shot(name: String) {
        val out = File(base.getExternalFilesDir(null), "qa").apply { mkdirs() }
        listOf(ThemeMode.Dark to "escuro", ThemeMode.Light to "claro").forEach { (mode, label) ->
            rule.runOnIdle { theme = mode }
            rule.waitForIdle()
            File(out, "$name-$label.png").outputStream().use {
                rule.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it)
            }
        }
    }

    /** Arquivos e preferências só do teste; o app instalado não é tocado. */
    private class Isolated(base: Context) : ContextWrapper(base) {
        private val root = File(base.cacheDir, "swarm-flow-test")
        private val prefs = mutableSetOf<String>()

        override fun getApplicationContext(): Context = this
        override fun getFilesDir(): File = File(root, "files").apply { mkdirs() }
        override fun getNoBackupFilesDir(): File = File(root, "no_backup").apply { mkdirs() }
        override fun getCacheDir(): File = File(root, "cache").apply { mkdirs() }

        override fun getSharedPreferences(name: String, mode: Int): SharedPreferences {
            prefs += "teste_swarm_$name"
            return super.getSharedPreferences("teste_swarm_$name", mode)
        }

        fun clear() {
            prefs.forEach { baseContext.deleteSharedPreferences(it) }
            root.deleteRecursively()
        }
    }

    private companion object {
        const val WAIT = 15_000L
        const val CLARIFIED = """{"escopo":"Guardar a busca","criterios":["Restaura ao voltar"]}"""
        const val PLANNED = """{"plano":"Guardar os filtros por produto","etapas":["Salvar","Restaurar"]}"""
        const val REVIEWED = """{"parecer":"approve","pendencias":["Medir a abertura"]}"""
    }
}
