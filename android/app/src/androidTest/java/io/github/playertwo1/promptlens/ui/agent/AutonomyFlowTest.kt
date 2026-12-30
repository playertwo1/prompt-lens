package io.github.playertwo1.promptlens.ui.agent

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.assertContentDescriptionContains
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.MainActivity
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.SimulatedEffects
import io.github.playertwo1.promptlens.agent.autonomy.ActionKind
import io.github.playertwo1.promptlens.agent.autonomy.ActionPresentation
import io.github.playertwo1.promptlens.agent.autonomy.ActionRequest
import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import io.github.playertwo1.promptlens.agent.autonomy.EffectState
import io.github.playertwo1.promptlens.clickWhenSettled
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.overlay.OverlayPrefs
import io.github.playertwo1.promptlens.overlay.OverlayTab
import io.github.playertwo1.promptlens.overlay.OverlayWindowController
import io.github.playertwo1.promptlens.resetSimulatedAgentState
import io.github.playertwo1.promptlens.simulatedAgent
import io.github.playertwo1.promptlens.simulatedRequests
import io.github.playertwo1.promptlens.ui.overlay.OverlayScreen
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

private val ACCOUNT = AccountRef("simulado", FakeAgent.ACCOUNT_ID)

/** Base comum: processo limpo, simulado conectado, padrões de autonomia apagados. */
private fun resetAutonomyState() {
    resetSimulatedAgentState()
    simulatedAgent().clearScripts()
    val graph = (InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as PromptLensApp).graph
    graph.autonomyDefaults.forgetAccount(ACCOUNT)
    (graph.effectExecutor as SimulatedEffects).clear()
}

private val PRESENTATION = ActionPresentation(
    title = "Ampliar acesso",
    target = "atlas/docs",
    detail = "+ leitura de atlas/docs",
    consequence = "O agente passa a ler essa pasta. [Simulado]",
)

private fun expandScope(sessionId: String, target: String = "atlas/docs") = ActionRequest(
    sessionId = sessionId,
    account = ACCOUNT,
    projectId = "atlas",
    kind = ActionKind.ExpandScope,
    target = target,
    targetRevision = "r1",
    requestedByUser = true,
    arguments = "ler $target",
    presentation = PRESENTATION,
    available = true,
)

/** Conversa em tela cheia: modo trocado durante a resposta, rascunho preservado, padrão do projeto, cartão. */
@RunWith(AndroidJUnit4::class)
class AutonomyConversationTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph

    private fun str(id: Int): String = rule.activity.getString(id)

    private fun tab(label: Int) = rule.onNode(hasText(str(label)) and hasClickAction())

    private fun open(project: String? = null, name: String? = null): String {
        val model = FakeAgent.MODELS.first()
        val id = graph.sessions.createSession(ACCOUNT, model.id, model.name, project, name) ?: error("simulado indisponível")
        tab(R.string.area_agentes).performClick()
        rule.waitUntil(timeoutMillis = 5_000) { graph.sessions.sessions.value.any { it.id == id } }
        // A linha da conversa vem antes do botão "Nova conversa" (mesmo texto): a primeira é a linha.
        rule.onAllNodes(hasText(str(R.string.agents_untitled), substring = true) and hasClickAction()).onFirst().performClick()
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodesWithTag(TAG_CHIP).fetchSemanticsNodes().isNotEmpty() }
        return id
    }

    private fun session(id: String) = graph.sessions.sessions.value.first { it.id == id }

    private fun click(tag: String) {
        val node = rule.onNodeWithTag(tag)
        runCatching { node.performScrollTo() }
        node.performClick()
    }

    private fun switchTo(mode: AutonomyMode) {
        click(TAG_CHIP)
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodesWithTag(TAG_PANEL).fetchSemanticsNodes().isNotEmpty() }
        click(TAG_OPTION_PREFIX + mode.storageKey)
        click(TAG_USE_SESSION)
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodesWithTag(TAG_PANEL).fetchSemanticsNodes().isEmpty() }
    }

    @Before
    fun reset() {
        resetAutonomyState()
        graph.editor.updateText("")
    }

    @Test
    fun chipShowsTheModeNameAndSwitchingDuringTheAnswerLosesNothing() {
        simulatedAgent().enqueue(FakeAgent.Script.success("[Simulado] Transmissão completa e ordenada.", chunks = 24, delayMs = 250))
        val id = open()
        val requestsBefore = simulatedRequests()
        rule.onNodeWithTag(TAG_CHIP).assertContentDescriptionContains(str(R.string.autonomy_mode_supervised), substring = true)

        rule.onNode(hasSetTextAction()).performTextInput("transmitir")
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(str(R.string.conversa_send)) and hasClickAction()).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
        rule.waitUntil(timeoutMillis = 5_000) {
            session(id).messages.lastOrNull { it.role == AgentRole.Assistant }?.state == MessageState.Streaming
        }
        val before = session(id)

        switchTo(AutonomyMode.Advanced)

        val during = session(id)
        assertEquals(AutonomyMode.Advanced, during.autonomy)
        assertEquals(before.activeRequestId, during.activeRequestId)
        assertEquals(before.messages.map { it.id }, during.messages.map { it.id })
        rule.onNodeWithTag(TAG_CHIP).assertContentDescriptionContains(str(R.string.autonomy_mode_advanced), substring = true)
        rule.waitUntil(timeoutMillis = 15_000) {
            session(id).messages.lastOrNull { it.role == AgentRole.Assistant }?.state == MessageState.Completed
        }
        val after = session(id)
        assertEquals("[Simulado] Transmissão completa e ordenada.", after.messages.last().text)
        assertEquals("transmitir", after.messages.first().text)
        rule.onNode(hasText("[Simulado] Transmissão completa e ordenada.")).assertIsDisplayed()
        assertEquals(1, simulatedRequests() - requestsBefore)
    }

    @Test
    fun switchingTheModeKeepsTheDraft() {
        open()
        rule.onNode(hasSetTextAction()).performTextInput("rascunho que não pode sumir")

        switchTo(AutonomyMode.Moderate)

        rule.onNode(hasSetTextAction()).assertTextContains("rascunho que não pode sumir")
        rule.onNodeWithTag(TAG_CHIP).assertContentDescriptionContains(str(R.string.autonomy_mode_moderate), substring = true)
    }

    @Test
    fun panelExplainsTheThreeLevelsTheChangeAndTheMissingProject() {
        val id = open()
        click(TAG_CHIP)
        rule.onNodeWithTag(TAG_PANEL).assertIsDisplayed()
        AutonomyMode.entries.forEach { rule.onNodeWithTag(TAG_OPTION_PREFIX + it.storageKey).assertIsDisplayed() }
        rule.onNode(hasText(str(R.string.autonomy_always_confirm))).assertIsDisplayed()
        rule.onNodeWithTag(TAG_NO_TOOLS).assertIsDisplayed()
        assertEquals(0, rule.onAllNodesWithTag(TAG_CHANGE).fetchSemanticsNodes().size)

        click(TAG_OPTION_PREFIX + AutonomyMode.Advanced.storageKey)
        rule.onNodeWithTag(TAG_CHANGE).assertIsDisplayed()
        rule.onNode(hasText(str(R.string.autonomy_change_sup_to_adv))).assertIsDisplayed()

        // Sem projeto o padrão não é oferecido como ativo e a tela diz que ele exige um projeto.
        rule.onNode(hasText(str(R.string.autonomy_default_needs_project), substring = true)).performScrollTo().assertIsDisplayed()
        assertEquals(AutonomyMode.Supervised, session(id).autonomy, "escolher não aplica até tocar em Usar nesta sessão")
    }

    @Test
    fun newSessionStartsFromTheProjectDefaultAndNotFromAnOpenSessionsMode() {
        graph.autonomyDefaults.setDefault(ACCOUNT, "atlas", AutonomyMode.Moderate)
        val first = open("atlas", "Atlas")
        rule.onNodeWithTag(TAG_CHIP).assertContentDescriptionContains(str(R.string.autonomy_mode_moderate), substring = true)

        switchTo(AutonomyMode.Supervised)
        assertEquals(AutonomyMode.Supervised, session(first).autonomy)
        assertEquals(AutonomyMode.Moderate, graph.autonomyDefaults.defaultFor(ACCOUNT, "atlas"), "trocar a sessão não muda o padrão")

        // Salvar o padrão separado de "Usar nesta sessão": a sessão aberta não muda.
        click(TAG_CHIP)
        click(TAG_OPTION_PREFIX + AutonomyMode.Advanced.storageKey)
        click(TAG_DEFAULT_ROW)
        rule.onNodeWithTag(TAG_DEFAULT_SAVED).performScrollTo().assertIsDisplayed()
        assertEquals(AutonomyMode.Advanced, graph.autonomyDefaults.defaultFor(ACCOUNT, "atlas"))
        assertEquals(AutonomyMode.Supervised, session(first).autonomy)

        val model = FakeAgent.MODELS.first()
        val second = graph.sessions.createSession(ACCOUNT, model.id, model.name, "atlas", "Atlas")!!
        assertEquals(AutonomyMode.Advanced, session(second).autonomy, "sessão nova volta ao padrão do projeto")
        val other = graph.sessions.createSession(ACCOUNT, model.id, model.name)!!
        assertEquals(AutonomyMode.Supervised, session(other).autonomy)
    }

    @Test
    fun approvalCardExistsOnlyWithARealPendingRequestAndApprovesOnceWithTwoTaps() {
        val id = open("atlas", "Atlas")
        assertEquals(0, rule.onAllNodesWithTag(TAG_APPROVAL_CARD).fetchSemanticsNodes().size)

        val effect = graph.sessions.submitEffect(id, expandScope(id))!!
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodesWithTag(TAG_APPROVAL_CARD).fetchSemanticsNodes().isNotEmpty() }
        rule.onNode(hasText(PRESENTATION.detail)).assertIsDisplayed()
        val executor = graph.effectExecutor as SimulatedEffects
        assertEquals(0, executor.executedIds.size)

        // Dois toques no mesmo quadro: a segunda resposta chega com o cartão ainda na tela.
        val tap = rule.onNodeWithTag(TAG_APPROVE).fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
        rule.runOnUiThread {
            tap()
            tap()
        }
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodesWithTag(TAG_APPROVAL_CARD).fetchSemanticsNodes().isEmpty() }
        rule.waitUntil(timeoutMillis = 5_000) { executor.executedIds == listOf(effect) }
        assertEquals(EffectState.Succeeded, graph.sessions.barrierState(id)!!.effects.single().state)
    }

    @Test
    fun touchApprovesOnlyWhenTheButtonIsHeld() {
        val id = open("atlas", "Atlas")
        val effect = graph.sessions.submitEffect(id, expandScope(id))!!
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodesWithTag(TAG_APPROVAL_CARD).fetchSemanticsNodes().isNotEmpty() }
        val executor = graph.effectExecutor as SimulatedEffects

        rule.onNodeWithTag(TAG_APPROVE).performTouchInput { click() }
        rule.waitForIdle()
        rule.onNodeWithTag(TAG_APPROVAL_CARD).assertExists()
        assertEquals(0, executor.executedIds.size)

        rule.onNodeWithTag(TAG_APPROVE).performTouchInput { longClick(durationMillis = 1_500) }
        rule.waitUntil(timeoutMillis = 5_000) { executor.executedIds == listOf(effect) }
    }

    @Test
    fun rejectingThroughTheCardSendsNothingAndNeverComesBack() {
        val id = open("atlas", "Atlas")
        val effect = graph.sessions.submitEffect(id, expandScope(id))!!
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodesWithTag(TAG_APPROVAL_CARD).fetchSemanticsNodes().isNotEmpty() }
        val fingerprint = graph.sessions.session(id).approval!!.fingerprint

        click(TAG_REJECT)
        rule.waitUntil(timeoutMillis = 5_000) { rule.onAllNodesWithTag(TAG_APPROVAL_CARD).fetchSemanticsNodes().isEmpty() }
        graph.sessions.setAutonomy(id, AutonomyMode.Advanced)
        graph.sessions.approveEffect(id, effect, fingerprint)
        rule.waitForIdle()

        assertEquals(0, (graph.effectExecutor as SimulatedEffects).executedIds.size)
        assertEquals(EffectState.Rejected, graph.sessions.barrierState(id)!!.effects.single().state)
        assertEquals(0, rule.onAllNodesWithTag(TAG_APPROVAL_CARD).fetchSemanticsNodes().size)
    }

    private fun io.github.playertwo1.promptlens.agent.SessionStore.session(id: String) = sessions.value.first { it.id == id }

    private fun assertEquals(expected: Any?, actual: Any?, message: String) = org.junit.Assert.assertEquals(message, expected, actual)
}

/** Aba Agente do balão (OverlayScreen hospedado num contêiner de altura livre, como a janela real). */
@RunWith(AndroidJUnit4::class)
class AutonomyOverlayTest {
    @get:Rule
    val composeRule = createComposeRule()

    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
    private val graph get() = (context.applicationContext as PromptLensApp).graph
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private lateinit var controller: OverlayWindowController

    private object NoopImprover : PromptImprover {
        override val source = ResultSource.Synthetic
        override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText("x", source)
    }

    @Before
    fun setUp() {
        resetAutonomyState()
        controller = OverlayWindowController(context.applicationContext, OverlayPrefs(context)) { }
    }

    private fun str(id: Int): String = context.getString(id)

    private fun session(id: String) = graph.sessions.sessions.value.first { it.id == id }

    private fun click(tag: String) {
        val node = composeRule.onNodeWithTag(tag)
        runCatching { node.performScrollTo() }
        node.performClick()
    }

    private fun showAgentTab() {
        composeRule.setContent {
            PromptLensTheme(mode = ThemeMode.Dark) {
                Box(modifier = Modifier.width(360.dp).wrapContentHeight(unbounded = true)) {
                    OverlayScreen(
                        controller = controller,
                        session = EditorSession(scope = scope, improver = NoopImprover, payloadDispatcher = Dispatchers.Default),
                        agents = graph.agents,
                    )
                }
            }
        }
        composeRule.runOnUiThread { controller.onConfigurationChanged() }
        composeRule.waitForIdle()
        composeRule.runOnUiThread { controller.onLensTap() }
        composeRule.waitForIdle()
        composeRule.runOnUiThread { controller.onSelectTab(OverlayTab.Agent) }
        composeRule.waitForIdle()
    }

    @Test
    fun noSessionMeansNoChipAndNoApprovalCard() {
        showAgentTab()
        composeRule.onNodeWithTagMissing(TAG_CHIP)
        composeRule.onNodeWithTagMissing(TAG_APPROVAL_CARD)
    }

    @Test
    fun choosingTheModeInsideThePanelDuringAnAnswerKeepsTextAndDraft() {
        simulatedAgent().enqueue(FakeAgent.Script.success("[Simulado] Resposta do balão completa.", chunks = 24, delayMs = 250))
        val model = FakeAgent.MODELS.first()
        val id = graph.sessions.createSession(ACCOUNT, model.id, model.name, "atlas", "Atlas")!!
        val requestsBefore = simulatedRequests()
        graph.sessions.send(id, "pergunta do balão")
        showAgentTab()
        composeRule.waitUntil(timeoutMillis = 5_000) {
            session(id).messages.lastOrNull { it.role == AgentRole.Assistant }?.state == MessageState.Streaming
        }
        composeRule.onNodeWithTag(TAG_CHIP).assertContentDescriptionContains(str(R.string.autonomy_mode_supervised), substring = true)

        click(TAG_CHIP)
        composeRule.onNodeWithTag(TAG_PANEL).assertIsDisplayed()
        click(TAG_OPTION_PREFIX + AutonomyMode.Advanced.storageKey)
        click(TAG_USE_SESSION)
        composeRule.waitForIdle()

        assertEquals(AutonomyMode.Advanced, session(id).autonomy)
        composeRule.onNodeWithTag(TAG_CHIP).assertContentDescriptionContains(str(R.string.autonomy_mode_advanced), substring = true)
        composeRule.waitUntil(timeoutMillis = 15_000) {
            session(id).messages.lastOrNull { it.role == AgentRole.Assistant }?.state == MessageState.Completed
        }
        assertEquals("[Simulado] Resposta do balão completa.", session(id).messages.last().text)
        assertEquals("pergunta do balão", session(id).messages.first().text)
        assertEquals(1, simulatedRequests() - requestsBefore)

        // Rascunho no balão sobrevive a abrir e escolher o modo de novo.
        composeRule.onNode(hasSetTextAction()).performTextInput("rascunho do balão")
        click(TAG_CHIP)
        click(TAG_OPTION_PREFIX + AutonomyMode.Moderate.storageKey)
        click(TAG_USE_SESSION)
        composeRule.waitForIdle()
        composeRule.onNode(hasSetTextAction()).assertTextContains("rascunho do balão")
        assertEquals(AutonomyMode.Moderate, session(id).autonomy)
    }

    @Test
    fun approvalCardInTheBubbleApprovesOnceAndPanelHasNoDialog() {
        val model = FakeAgent.MODELS.first()
        val id = graph.sessions.createSession(ACCOUNT, model.id, model.name, "atlas", "Atlas")!!
        showAgentTab()
        composeRule.onNodeWithTagMissing(TAG_APPROVAL_CARD)

        val effect = graph.sessions.submitEffect(id, expandScope(id))!!
        composeRule.waitUntil(timeoutMillis = 5_000) { composeRule.onAllNodesWithTag(TAG_APPROVAL_CARD).fetchSemanticsNodes().isNotEmpty() }
        val tap = composeRule.onNodeWithTag(TAG_APPROVE).fetchSemanticsNode().config[SemanticsActions.OnClick].action!!
        composeRule.runOnUiThread {
            tap()
            tap()
        }
        composeRule.waitUntil(timeoutMillis = 5_000) { (graph.effectExecutor as SimulatedEffects).executedIds == listOf(effect) }
        assertEquals(listOf(effect), (graph.effectExecutor as SimulatedEffects).executedIds)
        assertNotNull(graph.sessions.barrierState(id))
        assertTrue(session(id).approval == null)
    }

    @Test
    fun panelOpenedInOneConversationDoesNotFollowToAnotherOne() {
        val model = FakeAgent.MODELS.first()
        val first = graph.sessions.createSession(ACCOUNT, model.id, model.name, "atlas", "Atlas")!!
        graph.sessions.createSession(ACCOUNT, model.id, model.name, "atlas", "Atlas")
        showAgentTab()
        click(TAG_CHIP)
        composeRule.onNodeWithTag(TAG_PANEL).assertIsDisplayed()

        graph.sessions.select(first)
        composeRule.waitForIdle()
        composeRule.onNodeWithTagMissing(TAG_PANEL)
        composeRule.onNodeWithTag(TAG_CHIP).assertContentDescriptionContains(str(R.string.autonomy_mode_supervised), substring = true)
    }

    private fun androidx.compose.ui.test.junit4.ComposeContentTestRule.onNodeWithTagMissing(tag: String) {
        assertEquals(0, onAllNodesWithTag(tag).fetchSemanticsNodes().size)
    }
}
