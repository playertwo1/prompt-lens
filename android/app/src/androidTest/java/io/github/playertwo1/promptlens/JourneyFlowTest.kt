package io.github.playertwo1.promptlens

import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.history.HistoryStatus
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.github.GitHubAccountStore
import io.github.playertwo1.promptlens.github.GitHubProjectCache
import io.github.playertwo1.promptlens.github.GitHubRepository
import io.github.playertwo1.promptlens.github.KeystoreGitHubTokenStorage
import io.github.playertwo1.promptlens.github.OkHttpGitHubApiClient
import io.github.playertwo1.promptlens.project.ProjectRef
import io.github.playertwo1.promptlens.skills.InterviewStatus
import io.github.playertwo1.promptlens.sources.ConsentPrompt
import io.github.playertwo1.promptlens.sources.DriveAuth
import io.github.playertwo1.promptlens.sources.DriveAuthorizer
import io.github.playertwo1.promptlens.sources.DriveClient
import io.github.playertwo1.promptlens.sources.GitHubAccess
import io.github.playertwo1.promptlens.sources.GitHubLinker
import io.github.playertwo1.promptlens.sources.GitHubSourceClient
import io.github.playertwo1.promptlens.sources.KeystoreDriveAccounts
import io.github.playertwo1.promptlens.sources.KeystoreGitHubSourceAccounts
import io.github.playertwo1.promptlens.sources.KeystoreSourceCipher
import io.github.playertwo1.promptlens.sources.ProjectSources
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.sources.SourceCache
import io.github.playertwo1.promptlens.sources.SourceKind
import io.github.playertwo1.promptlens.sources.SourceState
import io.github.playertwo1.promptlens.sources.SourceStore
import io.github.playertwo1.promptlens.swarm.SwarmBudget
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmSeat
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import io.github.playertwo1.promptlens.swarm.crewPlan
import io.github.playertwo1.promptlens.ui.navigation.DetailFrame
import io.github.playertwo1.promptlens.ui.navigation.LensApp
import io.github.playertwo1.promptlens.ui.project.ProjectSourcesContent
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.runBlocking
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * Jornada principal e resiliência (E7.1 e E7.2): o app real sobre arquivos só do teste, com o provedor
 * simulado do debug. Drive e GitHub são um servidor local. "Segunda inicialização" é um [AppGraph] novo
 * sobre os mesmos arquivos, no mesmo processo.
 */
@RunWith(AndroidJUnit4::class)
class JourneyFlowTest {
    @get:Rule
    val rule = createComposeRule()

    private val base = InstrumentationRegistry.getInstrumentation().targetContext
    private val context = Isolated(base)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val server = MockWebServer()
    private var graph by mutableStateOf<AppGraph?>(null)
    private var linking by mutableStateOf<Linking?>(null)

    private class Linking(val project: ProjectRef, val sources: ProjectSources, val gitHub: GitHubLinker)

    /** Autorização do Google: concedida, ou retirada (só a pessoa pode reautorizar). */
    private class Authorizer(private val granted: Boolean) : DriveAuthorizer {
        @Volatile var silentCalls = 0

        override suspend fun pick(email: String?, fileIds: List<String>): DriveAuth = finish(null)
        override fun finish(data: Intent?): DriveAuth = DriveAuth.Granted("t", listOf("briefing"))
        override suspend fun silent(email: String): DriveAuth {
            silentCalls++
            return if (granted) DriveAuth.Granted("t") else DriveAuth.NeedsUser(ConsentPrompt(null))
        }
        override suspend fun clear(token: String) = Unit
        override suspend fun revoke(email: String): Boolean = true
    }

    /** O provedor tirou modelos do catálogo: como o adaptador real, recusa sem chamar a rede. */
    private class Retiring(val inner: FakeAgent, private val retired: Set<String>) : AgentAdapter by inner {
        @Volatile var refused = 0

        override suspend fun models(ref: AccountRef): List<AgentModel> = inner.models(ref).filterNot { it.id in retired }

        override fun send(request: AgentRequest): Flow<AgentEvent> {
            if (request.model !in retired) return inner.send(request)
            refused++
            return flowOf(AgentEvent.Failed(AgentFailure.ModelUnavailable))
        }
    }

    @Before
    fun setUp() {
        context.clear()
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse = answer(request.requestUrl!!.encodedPath)
        }
        server.start()
    }

    @After
    fun tearDown() {
        scope.cancel()
        server.shutdown()
        context.clear()
    }

    // ---- 1. jornada ------------------------------------------------------------------------------

    @Test
    fun journeyKeepsIdsAcrossSecondStartAndEndsInTheEditor() {
        val first = open(FakeAgent())
        val project = createProject(first, "Atlas")
        linkSources(project)

        // Editor, Brainstorm, escolha, Grill Me e decisão registrada.
        area(R.string.area_inicio)
        rule.onNode(hasSetTextAction()).performTextInput(GOAL)
        rule.onNode(hasContentDescription(str(R.string.skill_choose))).performScrollTo().performClick()
        press(str(R.string.skill_brainstorm))
        press(str(R.string.skill_start))
        waitQuestion(first, "caminho")
        press("02 · Fila com prazo curto")
        press(str(R.string.brainstorm_choose, 2))
        rule.waitUntil(WAIT) { first.session().interview?.decided?.size == 1 }
        press(str(R.string.skill_grill_me))
        waitQuestion(first, "ausencia")
        press(str(R.string.grill_register))
        waitQuestion(first, "duplicados")
        waitStored("O que fazer com dois avisos sobre o mesmo caso?")

        val before = first.session()
        val interview = checkNotNull(before.interview)
        assertEquals(project.id, before.projectId)
        val sourceIds = SourceStore(File(context.noBackupFilesDir, "sources/sources.json")).state.value.sources
        assertEquals(setOf(SourceKind.Drive, SourceKind.GitHub), sourceIds.map { it.kind }.toSet())
        assertTrue(sourceIds.all { it.projectId == project.id })

        val again = FakeAgent()
        val second = restart(again)
        assertEquals(project.id, second.projects.state.value.activeProject?.id)
        val after = second.session()
        assertEquals(before.id, after.id)
        assertEquals(before.projectId, after.projectId)
        assertEquals(interview.skill, after.interview?.skill)
        assertEquals(interview.decisions.map { it.id }, after.interview?.decisions?.map { it.id })
        assertEquals(interview.decisions.map { it.answer }, after.interview?.decisions?.map { it.answer })
        assertEquals("duplicados", after.interview?.currentId)
        assertEquals(InterviewStatus.Active, after.interview?.status)
        assertEquals(sourceIds.map { it.id }.toSet(), second.sources.state.value.sources.map { it.id }.toSet())

        // Retoma a conversa e gera o plano no editor.
        openConversation(GOAL)
        waitText("O que fazer com dois avisos")
        assertEquals(0, again.requestCount.get())
        press(str(R.string.option_leave_open))
        rule.waitUntil(WAIT) { second.session().let { it.activeRequestId == null && it.interview?.exhausted == true } }
        press(str(R.string.skill_plan))
        rule.waitUntil(WAIT) { second.session().let { it.activeRequestId == null && it.interview?.proposal != null } }
        press(str(R.string.proposal_use))
        rule.waitUntil(WAIT) { "Plano da triagem" in second.editor.state.value.draft.text }
        val plan = second.editor.state.value.draft.text
        assertTrue(plan, "O que fazer com dois avisos sobre o mesmo caso?" in plan)

        // Teamwork com uma objeção, corrigida na segunda versão.
        again.clearScripts()
        again.enqueue(
            reply("Fila, primeira versão"),
            reply("""{"verdict":"reject","objections":["$OBJECTION"]}"""),
            reply("Fila, segunda versão"),
            reply(APPROVE),
            reply("Aviso de prazo"),
            reply(APPROVE),
        )
        val sent = again.receivedRequests.size
        press(str(R.string.shortcut_swarm))
        tap("swarm_mode_teamwork")
        tap("swarm_define")
        waitTag("swarm_goal")
        assertEquals(plan.trim(), second.swarm.draft.value?.plan?.goal)
        // O Criador só gera o prompt; a execução parte do mesmo rascunho, pelo motor.
        startFromDraft(second, SwarmMode.Teamwork, plan.trim())
        waitDone(second)
        reopen(second)
        openFromList(plan.trim())
        waitTag("swarm_insert")
        val run = second.run()
        assertEquals(project.name, run.plan.projectName)
        assertEquals(SwarmTaskStatus.Completed, run.status)
        assertTrue(run.openObjections().isEmpty())
        val calls = again.receivedRequests.drop(sent)
        assertEquals(6, calls.size)
        assertTrue(OBJECTION in calls[2].history.single().text)
        val result = checkNotNull(run.finalSummary)
        assertTrue(result, "segunda versão" in result && "Aviso de prazo" in result)
        assertFalse(result, "primeira versão" in result)
        tap("swarm_insert")
        rule.waitUntil(WAIT) { second.editor.state.value.draft.text == result }
    }

    // ---- 2. modelo retirado ----------------------------------------------------------------------

    @Test
    fun retiredModelShowsSwitchOnOpenAndSendsNothingUntilChosen() {
        val (again, adapter, second) = retiredConversation()
        openConversation("Como salvar os filtros?")
        // O aviso e a troca aparecem ao abrir, antes de qualquer envio.
        waitText(str(R.string.contas_model_removed))
        waitText(str(R.string.switch_open))

        // Tocar em enviar não chega nem ao adaptador, e o texto fica no campo.
        send("E depois?")
        assertEquals(0, again.requestCount.get() + adapter.refused)
        assertEquals(2, second.session().messages.size)

        press(str(R.string.switch_open))
        press("Simulado padrão")
        press(str(R.string.switch_confirm))
        rule.waitUntil(WAIT) { second.session().modelId == "simulado-padrao" }
        rule.waitForIdle()
        // Trocar não envia nada sozinho.
        assertEquals(0, again.requestCount.get())
        assertTrue(rule.onAllNodes(hasText(str(R.string.contas_model_removed))).fetchSemanticsNodes().isEmpty())

        press(str(R.string.conversa_send))
        waitReply(second)
        assertEquals("simulado-padrao", again.receivedRequests.single().model)
        assertEquals("E depois?", again.receivedRequests.single().history.last().text)
        assertEquals(0, adapter.refused)
        assertEquals(4, second.session().messages.size)
    }

    private fun retiredConversation(): Triple<FakeAgent, Retiring, AppGraph> {
        val first = open(FakeAgent())
        converse(first, "Como salvar os filtros?")
        val again = FakeAgent()
        val adapter = Retiring(again, setOf("simulado-rapido"))
        return Triple(again, adapter, restart(adapter))
    }

    // ---- 3. permissão revogada -------------------------------------------------------------------

    @Test
    fun revokedSourceAfterSecondStartBlocksTheSend() {
        val first = open(FakeAgent())
        val project = createProject(first, "Atlas")
        linkSources(project)
        converse(first, "Como salvar os filtros?")

        val again = FakeAgent()
        val revoked = Authorizer(granted = false)
        val second = restart(again, revoked)
        val source = second.sources.state.value.sources.single { it.kind == SourceKind.Drive }
        val chat = second.session()
        openConversation("Como salvar os filtros?")
        val attachment = Attachment(SourceAttachmentId(source.id, false, "n1").encode(), "briefing.txt", AttachmentKind.File, "Trecho sintético")
        rule.runOnIdle { second.sessions.addDraftAttachment(chat.id, null, attachment) }
        send("Revise com o trecho")

        waitText(str(R.string.source_send_blocked))
        assertEquals(0, again.requestCount.get())
        // O bloqueio veio da autorização negada, não de outra falha.
        assertTrue(revoked.silentCalls > 0)
        assertEquals(SourceState.ReauthRequired, second.sources.health.value[source.id])
        assertTrue(second.session().draftAttachments.isEmpty())
        assertEquals(2, second.session().messages.size)
    }

    // ---- 4. trabalhador interrompido -------------------------------------------------------------

    @Test
    fun interruptedWorkerIsUncertainAndRetryMakesOnlyTheMissingCalls() {
        val agent = FakeAgent()
        val first = open(agent)
        agent.enqueue(reply("Requisitos prontos"), FakeAgent.Script.hang())
        startSwarm(first, SwarmMode.Parallel, "Plano interrompido")
        rule.waitUntil(WAIT) {
            agent.requestCount.get() == 2 && first.run().tasks.values.any { it.status == SwarmTaskStatus.Completed }
        }
        waitStored("Requisitos prontos")
        val started = first.run()
        val hung = started.tasks.values.single { it.status == SwarmTaskStatus.Running }.taskId
        val done = started.tasks.values.single { it.status == SwarmTaskStatus.Completed }.taskId

        val again = FakeAgent()
        val second = restart(again)
        rule.waitUntil(WAIT) { second.swarm.loaded.value }
        assertEquals(started.id, second.run().id)
        assertEquals(SwarmTaskStatus.Uncertain, second.run().tasks.getValue(hung).status)
        openFromList("Plano interrompido")
        Thread.sleep(1_000)
        rule.waitForIdle()
        assertEquals(0, again.requestCount.get())

        again.enqueue(reply("Riscos prontos"), reply("Resultado integrado"), reply(APPROVE))
        assertTrue(rule.runOnIdle { second.swarm.retry(started.id, hung) })
        rule.waitUntil(WAIT) { second.run().status == SwarmTaskStatus.Completed }
        waitTag("swarm_insert")
        // A entrega que faltava, o integrador e o verificador; a pronta não se repete.
        assertEquals(3, again.requestCount.get())
        assertEquals(1, second.run().tasks.getValue(done).attempts.size)
        assertEquals(2, second.run().tasks.getValue(hung).attempts.size)
        assertEquals("Resultado integrado", second.run().finalSummary)
    }

    // ---- 5. privacidade --------------------------------------------------------------------------

    @Test
    fun privateConversationAndRunLeaveNoTrace() {
        val agent = FakeAgent()
        val first = open(agent)
        converse(first, "farol de controle")
        val public = first.session().id
        val private = rule.runOnIdle {
            val id = checkNotNull(
                first.sessions.createSession(SIMULATED, "simulado-rapido", "Simulado rápido", isPrivate = true),
            )
            first.sessions.send(id, "$SECRET pergunta")
            id
        }
        rule.waitUntil(WAIT) { first.sessions.sessions.value.first { it.id == private }.messages.lastOrNull()?.state == MessageState.Completed }
        openConversation("$SECRET pergunta")
        send("$SECRET segunda")
        rule.waitUntil(WAIT) { first.sessions.sessions.value.first { it.id == private }.messages.count { it.state == MessageState.Completed } >= 4 }
        rule.onNode(hasSetTextAction()).performTextInput("$SECRET rascunho")

        agent.enqueue(reply("$SECRET um"), reply("$SECRET dois"), reply("$SECRET resultado"), reply(APPROVE))
        rule.onNode(hasContentDescription(str(R.string.conversa_swarm))).performClick()
        tap("swarm_define")
        rule.onNodeWithTag("swarm_goal").performScrollTo().performTextInput("$SECRET objetivo")
        startFromDraft(first, SwarmMode.Parallel, "$SECRET objetivo")
        waitDone(first)
        reopen(first)
        openFromList("$SECRET objetivo")
        tap("swarm_insert")
        rule.waitUntil(WAIT) { SECRET in first.editor.state.value.draft.text }

        val second = restart(FakeAgent())
        rule.waitUntil(WAIT) { second.swarm.loaded.value }
        waitStored("farol de controle")
        assertEquals(listOf(public), second.sessions.sessions.value.map { it.id })
        assertTrue(second.swarm.runs.value.isEmpty())
        assertEquals("", second.editor.state.value.draft.text)
        // Dá tempo a qualquer gravação atrasada antes de procurar.
        Thread.sleep(1_500)
        assertEquals(emptyList<String>(), filesWith(SECRET))
        assertTrue(filesWith("farol de controle").isNotEmpty())
    }

    // ---- 6. isolamento ---------------------------------------------------------------------------

    @Test
    fun projectADoesNotReachProjectB() {
        val agent = FakeAgent()
        val app = open(agent)
        val atlas = createProject(app, "Atlas")
        linkSources(atlas)
        converse(app, "tulipa do atlas")
        val boreal = createProject(app, "Boreal")

        area(R.string.area_projetos)
        press(str(R.string.sources_open))
        waitText(str(R.string.sources_empty))
        listOf("Briefing da busca", "README.md", "atlas/mobile").forEach {
            assertTrue(it, rule.onAllNodes(hasText(it, substring = true)).fetchSemanticsNodes().isEmpty())
        }
        assertTrue(app.sources.state.value.sources.none { it.projectId == boreal.id })

        area(R.string.area_agentes)
        press(str(R.string.agents_new_conversation))
        waitText(str(R.string.conversa_send))
        val sent = agent.receivedRequests.size
        send("pedido do boreal")
        rule.waitUntil(WAIT) { agent.receivedRequests.size > sent }
        val request = agent.receivedRequests.last()
        assertEquals(boreal.id, app.sessions.sessions.value.first { it.id == request.sessionId }.projectId)
        assertEquals(listOf("pedido do boreal"), request.history.map { it.text })
        val everything = request.system.orEmpty() + request.history.joinToString { it.text }
        listOf("tulipa", "Briefing", "README", "atlas").forEach { assertFalse(it, everything.contains(it, ignoreCase = true)) }
        assertTrue(rule.onAllNodes(hasText("tulipa", substring = true)).fetchSemanticsNodes().isEmpty())
    }

    // ---- apoio -----------------------------------------------------------------------------------

    private fun build(adapter: AgentAdapter, authorizer: DriveAuthorizer): AppGraph {
        val created = AppGraph(context, listOf(adapter), driveAuthorizer = { authorizer })
        runBlocking { created.agents.awaitRestored() }
        rule.waitUntil(WAIT) { created.swarm.loaded.value && created.sessions.historyStatus.value != HistoryStatus.Loading }
        return created
    }

    private fun open(adapter: AgentAdapter): AppGraph {
        val created = build(adapter, Authorizer(granted = true))
        graph = created
        rule.setContent {
            PromptLensTheme {
                val link = linking
                if (link == null) {
                    graph?.let { current -> key(current) { LensApp(current, pendingRoute = null, onRouteConsumed = {}) } }
                } else {
                    DetailFrame(title = str(R.string.area_projetos), onBack = {}, onOpenSettings = {}) {
                        ProjectSourcesContent(link.sources, link.gitHub, link.project, link.project.id, onOpenSource = {})
                    }
                }
            }
        }
        return created
    }

    /** Segunda inicialização: tela e grafo novos sobre os mesmos arquivos. */
    private fun restart(adapter: AgentAdapter, authorizer: DriveAuthorizer = Authorizer(granted = true)): AppGraph {
        rule.runOnIdle { graph = null }
        rule.waitForIdle()
        val created = build(adapter, authorizer)
        rule.runOnIdle { graph = created }
        return created
    }

    private fun createProject(app: AppGraph, name: String): ProjectRef {
        area(R.string.area_projetos)
        press(str(R.string.project_create))
        rule.onNode(hasSetTextAction()).performTextInput(name)
        press(str(R.string.project_create_confirm))
        rule.waitUntil(WAIT) { app.projects.state.value.activeProject?.name == name }
        return checkNotNull(app.projects.state.value.activeProject)
    }

    /** Vincula um documento do Drive e um arquivo do GitHub pela tela, como em SourcesFlowTest. */
    private fun linkSources(project: ProjectRef) {
        val dir = File(context.noBackupFilesDir, "sources")
        val url = server.url("/").toString().trimEnd('/')
        val repository = GitHubRepository(
            accountStore = GitHubAccountStore(KeystoreGitHubTokenStorage(context)),
            api = OkHttpGitHubApiClient(apiBaseUrl = url, oauthBaseUrl = url),
            cache = GitHubProjectCache(File(context.cacheDir, "github")),
        )
        val access = GitHubAccess({ repository }, KeystoreGitHubSourceAccounts(context.noBackupFilesDir)) { GitHubSourceClient(it, baseUrl = url) }
        val sources = ProjectSources(
            scope = scope,
            store = SourceStore(File(dir, "sources.json")),
            cache = SourceCache(File(dir, "cache"), KeystoreSourceCipher()),
            accounts = KeystoreDriveAccounts(context.noBackupFilesDir),
            authorizer = Authorizer(granted = true),
            driveClient = { token -> DriveClient(token, baseUrl = server.url("/drive/v3").toString()) },
            github = access,
        )
        rule.runOnIdle { linking = Linking(project, sources, GitHubLinker(scope, access, sources)) }

        press(str(R.string.drive_connect))
        waitText("Briefing da busca")
        press(base.resources.getQuantityString(R.plurals.drive_link, 1, 1))
        rule.waitUntil(WAIT) { sources.state.value.sources.any { it.projectId == project.id && it.kind == SourceKind.Drive } }

        press(str(R.string.gh_connect))
        waitText(str(R.string.gh_fail_not_configured))
        rule.onNode(hasSetTextAction()).performScrollTo().performTextInput("t-equipe")
        press(str(R.string.gh_token_use))
        press("atlas/mobile")
        waitText("main · c1c1c1c")
        press(str(R.string.gh_choose_files))
        press("README.md")
        press(str(R.string.gh_link, project.name))
        rule.waitUntil(WAIT) { sources.state.value.sources.any { it.projectId == project.id && it.kind == SourceKind.GitHub } }
        rule.runOnIdle { linking = null }
        rule.waitForIdle()
    }

    private fun answer(path: String): MockResponse {
        val repo = """{"id":42,"full_name":"atlas/mobile","name":"x","owner":{"login":"atlas"},"default_branch":"main","private":true,"language":"Kotlin","permissions":{"pull":true}}"""
        val body = when {
            path.endsWith("/about") -> """{"user":{"permissionId":"p1","displayName":"Trabalho","emailAddress":"teste@example.com"}}"""
            path.endsWith("/briefing") ->
                """{"id":"x","name":"Briefing da busca","mimeType":"${DriveClient.MIME_GOOGLE_DOC}","version":"12","capabilities":{"canDownload":true}}"""
            path == "/user" -> """{"id":7,"login":"equipe-atlas"}"""
            path == "/user/repos" -> "[$repo]"
            path == "/repositories/42" -> repo
            path == "/repositories/42/branches" -> """[{"name":"main"}]"""
            path == "/repositories/42/git/ref/heads/main" -> """{"object":{"sha":"$COMMIT"}}"""
            path == "/repositories/42/git/trees/$COMMIT" -> """{"tree":[{"path":"README.md","mode":"100644","type":"blob","sha":"$BLOB","size":40}]}"""
            path == "/repositories/42/git/blobs/$BLOB" -> "# Atlas\n\nA busca preserva os filtros."
            else -> return MockResponse().setResponseCode(404)
        }
        return MockResponse().setBody(body)
    }

    /** Uma conversa pública com uma resposta, já gravada no aparelho. */
    private fun converse(app: AppGraph, text: String) {
        rule.runOnIdle {
            val project = app.projects.state.value.activeProject
            val id = checkNotNull(
                app.sessions.createSession(SIMULATED, "simulado-rapido", "Simulado rápido", project?.id, project?.name),
            )
            app.sessions.send(id, text)
        }
        waitReply(app)
        waitStored(text)
    }

    private fun waitReply(app: AppGraph) = rule.waitUntil(WAIT) { app.session().let { it.activeRequestId == null && it.messages.lastOrNull()?.state == MessageState.Completed } }

    private fun AppGraph.session(): ChatSession = sessions.sessions.value.single()

    private fun AppGraph.run(): SwarmRun = swarm.runs.value.values.single()

    private fun waitDone(app: AppGraph) = rule.waitUntil(WAIT) {
        app.swarm.runs.value.values.singleOrNull()?.status.let { it != null && it != SwarmTaskStatus.Running }
    }

    private fun startSwarm(app: AppGraph, mode: SwarmMode, goal: String) {
        val empty = SwarmPlan(
            id = app.swarm.newId(),
            version = 1,
            mode = mode,
            goal = goal,
            budget = SwarmBudget(1, 2, 2),
            tasks = emptyList(),
        )
        val seat = SwarmSeat(SIMULATED, "simulado-rapido", "Simulado", "Simulado rápido")
        val plan = crewPlan(empty, mode, seat, app.swarm::newId) { role, number -> "${role.wireName} $number" }
        val result = runBlocking(Dispatchers.Main) {
            app.swarm.setDraft(SwarmDraft(plan))
            app.swarm.start()
        }
        assertTrue("$result", result is SwarmHub.Result.Started)
    }

    /** Inicia o plano em montagem (contexto, projeto e privacidade incluídos) com a equipe do modo. */
    private fun startFromDraft(app: AppGraph, mode: SwarmMode, goal: String) {
        val draft = checkNotNull(app.swarm.draft.value)
        val seat = SwarmSeat(SIMULATED, "simulado-rapido", "Simulado", "Simulado rápido")
        val base = draft.plan.copy(goal = goal, budget = SwarmBudget(1, 2, 2))
        val plan = crewPlan(base, mode, seat, app.swarm::newId) { role, number -> "${role.wireName} $number" }
        val result = runBlocking(Dispatchers.Main) {
            app.swarm.setDraft(draft.copy(plan = plan))
            app.swarm.editDraft { it.copy(consented = it.transfers()) }
            app.swarm.start()
        }
        assertTrue("$result", result is SwarmHub.Result.Started)
    }

    /** Interface nova sobre o mesmo aplicativo, para sair do Criador e abrir a execução pela lista. */
    private fun reopen(app: AppGraph) {
        rule.runOnIdle { graph = null }
        rule.runOnIdle { graph = app }
    }

    /** Arquivos do contexto isolado, inclusive as preferências, que contêm [text]. */
    private fun filesWith(text: String): List<String> {
        val wanted = String(text.toByteArray(Charsets.UTF_8), Charsets.ISO_8859_1)
        val prefs = File(base.dataDir, "shared_prefs").listFiles().orEmpty().filter { it.name.startsWith(PREFS) }
        return (context.root.walkTopDown().filter { it.isFile }.toList() + prefs)
            .filter { file -> runCatching { wanted in file.readText(Charsets.ISO_8859_1) }.getOrDefault(false) }
            .map { it.name }
    }

    private fun waitStored(text: String) = rule.waitUntil(WAIT) { filesWith(text).isNotEmpty() }

    private fun reply(text: String) = FakeAgent.Script.success(text, chunks = 1, delayMs = 10)

    private fun str(id: Int, vararg args: Any): String = base.getString(id, *args)

    private fun waitText(text: String) = rule.waitUntil(WAIT) { rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }

    private fun waitTag(tag: String) = rule.waitUntil(WAIT) { rule.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty() }

    private fun waitQuestion(app: AppGraph, id: String) = rule.waitUntil(WAIT) { app.sessions.sessions.value.firstOrNull()?.let { it.activeRequestId == null && it.interview?.currentId == id } == true }

    /** Toca no primeiro item clicável com o texto, rolando até ele quando a tela rola. */
    private fun press(text: String) {
        val match = hasText(text) and hasClickAction()
        rule.waitUntil(WAIT) { rule.onAllNodes(match).fetchSemanticsNodes().isNotEmpty() }
        val node = rule.onAllNodes(match).onFirst()
        // Diálogos e campos fixos não têm rolagem.
        runCatching { node.performScrollTo() }
        node.performClick()
        rule.waitForIdle()
    }

    private fun tap(tag: String) {
        waitTag(tag)
        rule.onNodeWithTag(tag).performScrollTo().performClick()
    }

    private fun send(text: String) {
        rule.waitUntil(WAIT) { rule.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasSetTextAction()).performTextInput(text)
        press(str(R.string.conversa_send))
    }

    /** Item da barra de baixo. */
    private fun area(id: Int) {
        rule.openArea(str(id))
    }

    private fun openConversation(title: String) {
        area(R.string.area_agentes)
        press(title)
        waitText("[Simulado]")
    }

    private fun openFromList(goal: String) {
        area(R.string.area_agentes)
        press(str(R.string.agents_filter_swarms))
        press(goal)
        waitTag("swarm_run")
    }

    /** Arquivos e preferências só do teste; o app instalado não é tocado. */
    private class Isolated(base: Context) : ContextWrapper(base) {
        val root = File(base.cacheDir, "journey-flow-test")

        override fun getApplicationContext(): Context = this
        override fun getFilesDir(): File = File(root, "files").apply { mkdirs() }
        override fun getNoBackupFilesDir(): File = File(root, "no_backup").apply { mkdirs() }
        override fun getCacheDir(): File = File(root, "cache").apply { mkdirs() }

        override fun getSharedPreferences(name: String, mode: Int): SharedPreferences = super.getSharedPreferences(PREFS + name, mode)

        fun clear() {
            File(baseContext.dataDir, "shared_prefs").listFiles().orEmpty()
                .filter { it.name.startsWith(PREFS) }
                .forEach { baseContext.deleteSharedPreferences(it.name.removeSuffix(".xml")) }
            root.deleteRecursively()
        }
    }

    private companion object {
        const val WAIT = 15_000L
        const val PREFS = "teste_jornada_"
        const val GOAL = "Organizar a triagem de casos da equipe"
        const val OBJECTION = "Falta dizer quem recebe o aviso."
        const val APPROVE = """{"verdict":"approve","summary":"Cobre o pedido."}"""
        const val SECRET = "girassol violeta"
        val SIMULATED = AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID)
        val COMMIT = "c1".repeat(20)
        val BLOB = "b1".repeat(20)
    }
}
