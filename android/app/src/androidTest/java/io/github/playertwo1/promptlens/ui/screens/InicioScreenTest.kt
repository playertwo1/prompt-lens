package io.github.playertwo1.promptlens.ui.screens

import androidx.activity.ComponentActivity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isNotEnabled
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveFailedException
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.NoProviderException
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.simulatedAgent
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class InicioScreenTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph
    private val simulated = AccountRef("simulado", FakeAgent.ACCOUNT_ID)
    private lateinit var testScope: CoroutineScope

    private fun str(id: Int): String = rule.activity.getString(id)
    private fun str(id: Int, vararg args: Any): String = rule.activity.getString(id, *args)

    @Before
    fun setUp() {
        testScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    }

    @After
    fun tearDown() {
        testScope.cancel()
        graph.agentPreferences.paused.value.forEach { graph.agentPreferences.setPaused(it, paused = false) }
        graph.sessions.sessions.value.forEach { graph.sessions.deleteSession(it.id) }
    }

    @Test
    fun runningStateRendersSingleContextStrip() {
        val gate = CompletableDeferred<Unit>()
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Provider("Codex")
            override suspend fun improve(payload: PreparedPayload): ImprovedText {
                gate.await()
                return ImprovedText("melhorado", source)
            }
        }
        val session = EditorSession(scope = testScope, improver = improver)
        session.updateText("corrigir bug na busca")
        session.improve()

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                InicioScreen(
                    session = session,
                    expanded = false,
                    onOpenSettings = {},
                    onOpenContext = {},
                    onOpenModes = {},
                    onOpenResult = {},
                    onOpenAccounts = {},
                )
            }
        }

        val level = session.state.value.draft.level
        rule.onNode(hasText(str(R.string.running_title))).assertIsDisplayed()
        rule.onAllNodes(hasText(str(R.string.context_level_summary, level))).assertCountEquals(1)
        rule.onAllNodes(hasText(str(R.string.context_no_project))).assertCountEquals(1)
        gate.complete(Unit)
    }

    @Test
    fun firstAccessRowsEnablesSelectProjectAndInvokesOnOpenProjects() {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Provider("")
            override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText("ok", source)
        }
        val session = EditorSession(scope = testScope, improver = improver)
        var projectsOpened = false

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                InicioScreen(
                    session = session,
                    expanded = false,
                    onOpenSettings = {},
                    onOpenContext = {},
                    onOpenModes = {},
                    onOpenResult = {},
                    onOpenAccounts = {},
                    onOpenProjects = { projectsOpened = true },
                )
            }
        }

        val selectProject = rule.onNode(hasText(str(R.string.start_select_project)) and hasClickAction())
        selectProject.performScrollTo().assertIsDisplayed()
        selectProject.assertIsEnabled()
        selectProject.performClick()

        assertTrue(projectsOpened)
    }

    @Test
    fun connectedAccountDisplaysProviderLabelAndDisabledImproveButtonReactively() {
        val sourceFlow = MutableStateFlow<ResultSource>(ResultSource.Provider("Codex"))
        val improver = object : PromptImprover {
            override val source: ResultSource get() = sourceFlow.value
            override val sourceFlow: Flow<ResultSource> = sourceFlow
            override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText("ok", source)
        }
        val session = EditorSession(scope = testScope, improver = improver)

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                InicioScreen(
                    session = session,
                    expanded = false,
                    onOpenSettings = {},
                    onOpenContext = {},
                    onOpenModes = {},
                    onOpenResult = {},
                    onOpenAccounts = {},
                )
            }
        }

        rule.onNode(hasText("Codex")).assertIsDisplayed()
        rule.onAllNodesWithText(str(R.string.account_none)).assertCountEquals(0)
        rule.onNode(hasText(str(R.string.action_improve)) and hasClickAction()).assertIsNotEnabled()
        rule.onAllNodesWithText(str(R.string.action_connect_account)).assertCountEquals(0)

        // Desconectar a conta atualiza o rodapé e o CTA imediatamente sem digitar.
        sourceFlow.value = ResultSource.Provider("")
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(R.string.account_none)).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.action_connect_account)) and hasClickAction()).assertIsEnabled()
    }

    @Test
    fun expandedResultPaneEnablesSendToAgentAndInvokesCallback() {
        val agent = simulatedAgent()
        agent.clearScripts()
        runBlocking { agent.connect { } }
        graph.agents.setConversationChoice(FunctionChoice(simulated, "simulado-padrao"))

        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText("Prompt melhorado para envio.", source)
        }
        val session = EditorSession(scope = testScope, improver = improver)
        session.updateText("melhorar este pedido")
        session.improve()

        var sentSessionId: String? = null
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                InicioScreen(
                    session = session,
                    expanded = true,
                    onOpenSettings = {},
                    onOpenContext = {},
                    onOpenModes = {},
                    onOpenResult = {},
                    onOpenAccounts = {},
                    agents = graph.agents,
                    onSentToAgent = { sentSessionId = it },
                )
            }
        }

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(R.string.result_title)).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onAllNodesWithText(str(R.string.send_to_agent_unavailable)).assertCountEquals(0)

        val sendButton = rule.onNode(hasText(str(R.string.action_send_to_agent)) and hasClickAction())
        sendButton.assertIsEnabled()
        sendButton.performClick()

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(R.string.send_dialog_confirm)).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.send_dialog_confirm)) and hasClickAction()).performClick()

        rule.waitUntil(timeoutMillis = 5_000) { sentSessionId != null }
        assertNotNull(sentSessionId)
        assertEquals(
            1,
            graph.sessions.sessions.value.count { it.id == sentSessionId },
        )
    }

    @Test
    fun nonBlankDraftRendersNoDisabledPlaceholdersAndKeepsActiveControlsInteractive() {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Provider("Codex")
            override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText("ok", source)
        }
        val session = EditorSession(scope = testScope, improver = improver)
        session.updateText("refatorar módulo de autenticação")
        var modesOpened = false
        var accountsOpened = false

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                InicioScreen(
                    session = session,
                    expanded = false,
                    onOpenSettings = {},
                    onOpenContext = {},
                    onOpenModes = { modesOpened = true },
                    onOpenResult = {},
                    onOpenAccounts = { accountsOpened = true },
                )
            }
        }

        // No disabled placeholder controls should render anywhere in the screen.
        rule.onAllNodes(isNotEnabled()).assertCountEquals(0)

        // Active attachment, account, modes, and Improve controls remain interactive.
        rule.onNode(hasContentDescription(str(R.string.action_add_attachment_cd)) and hasClickAction())
            .assertIsDisplayed()
            .assertIsEnabled()
        rule.onNode(hasText("Codex") and hasClickAction())
            .assertIsDisplayed()
            .assertIsEnabled()
            .performClick()
        assertTrue(accountsOpened)

        rule.onNode(hasContentDescription(str(R.string.action_modes)) and hasClickAction())
            .assertIsDisplayed()
            .assertIsEnabled()
            .performClick()
        assertTrue(modesOpened)

        rule.onNode(hasText(str(R.string.action_improve)) and hasClickAction())
            .performScrollTo()
            .assertIsDisplayed()
            .assertIsEnabled()
    }

    @Test
    fun failedImprovementShowsContextualRecoveryActionsAndConnectAccountWithDraft() {
        var failNext = true
        val gate = CompletableDeferred<Unit>()
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Provider("Codex")
            override suspend fun improve(payload: PreparedPayload): ImprovedText {
                if (failNext) {
                    failNext = false
                    throw ImproveFailedException(FailureReason.Offline)
                }
                gate.await()
                return ImprovedText("ok", source)
            }
        }
        val session = EditorSession(scope = testScope, improver = improver)
        session.updateText("rascunho preservado")
        session.improve()

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                InicioScreen(
                    session = session,
                    expanded = false,
                    onOpenSettings = {},
                    onOpenContext = {},
                    onOpenModes = {},
                    onOpenResult = {},
                    onOpenAccounts = {},
                )
            }
        }

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(R.string.action_try_again)).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.action_try_again)) and hasClickAction()).performClick()
        rule.waitUntil(timeoutMillis = 5_000) { session.state.value.operation is ImproveState.Running }
        assertEquals("rascunho preservado", session.state.value.draft.text)
        gate.complete(Unit)
    }

    @Test
    fun switchingModesAfterAFailureKeepsTheDialStill() {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Provider("Codex")
            override suspend fun improve(payload: PreparedPayload): ImprovedText = throw ImproveFailedException(FailureReason.Offline)
        }
        assertDialStaysStill(improver, R.string.action_try_again)
    }

    @Test
    fun switchingModesWithAReadyResultKeepsTheDialStill() {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Provider("Codex")
            override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText("ok", source)
        }
        assertDialStaysStill(improver, R.string.result_ready_title)
    }

    /** Troca de modo seis vezes com o bloco [banner] na tela e depois muda o texto, o que solta o espaço dele. */
    private fun assertDialStaysStill(improver: PromptImprover, banner: Int) {
        val session = EditorSession(scope = testScope, improver = improver)
        session.updateText("rascunho preservado")
        session.improve()

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                InicioScreen(
                    session = session,
                    expanded = false,
                    onOpenSettings = {},
                    onOpenContext = {},
                    onOpenModes = {},
                    onOpenResult = {},
                    onOpenAccounts = {},
                )
            }
        }
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(banner)).fetchSemanticsNodes().isNotEmpty()
        }

        val before = dialTop()
        repeat(6) { turn ->
            val mode = session.state.value.draft.mode
            // Ação semântica: a seta pode estar abaixo da dobra, e um toque rolaria a tela.
            rule.onNodeWithContentDescription(str(R.string.dial_next_cd)).performSemanticsAction(SemanticsActions.OnClick)
            rule.waitForIdle()
            assertNotEquals(mode, session.state.value.draft.mode)
            assertEquals("troca ${turn + 1}", before, dialTop(), 0.5f)
        }
        rule.onAllNodesWithText(str(banner)).assertCountEquals(0)

        session.updateText("outro rascunho")
        rule.waitForIdle()
        assertTrue(dialTop() < before - 1f)
    }

    private fun dialTop(): Float = rule.onNodeWithTag("mode_dial").getUnclippedBoundsInRoot().top.value

    @Test
    fun noProviderFailureShowsOpenAccountsRecoveryAndConnectAccountWithText() {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Provider("")
            override suspend fun improve(payload: PreparedPayload): ImprovedText = throw NoProviderException()
        }
        val session = EditorSession(scope = testScope, improver = improver)
        session.updateText("texto digitado sem conta")
        session.improve()
        var accountsOpened = false

        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                InicioScreen(
                    session = session,
                    expanded = false,
                    onOpenSettings = {},
                    onOpenContext = {},
                    onOpenModes = {},
                    onOpenResult = {},
                    onOpenAccounts = { accountsOpened = true },
                )
            }
        }

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(R.string.action_open_accounts)).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.action_connect_account)) and hasClickAction()).performScrollTo().assertIsDisplayed()
        rule.onNode(hasText(str(R.string.action_open_accounts)) and hasClickAction()).performScrollTo().performClick()
        assertTrue(accountsOpened)
        assertEquals("texto digitado sem conta", session.state.value.draft.text)
    }
}
