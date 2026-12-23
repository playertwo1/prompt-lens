package io.github.playertwo1.promptlens

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.agent.SendOutcome
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Fluxo de conversa com o adaptador simulado (debug). Cada teste começa com o processo limpo de conversas,
 * o simulado conectado e sem roteiros pendentes.
 */
@RunWith(AndroidJUnit4::class)
class AgentFlowTest {

    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph

    private fun str(id: Int): String = rule.activity.getString(id)

    private fun tab(label: Int) = rule.onNode(hasText(str(label)) and hasClickAction())

    private fun currentSession() = graph.sessions.sessions.value.firstOrNull()

    private fun lastAssistantState(): MessageState? =
        currentSession()?.messages?.lastOrNull { it.role == AgentRole.Assistant }?.state

    @Before
    fun resetAgentState() {
        val agent = simulatedAgent()
        agent.clearScripts()
        graph.sessions.sessions.value.forEach { graph.sessions.deleteSession(it.id) }
        graph.agentPreferences.paused.value.forEach { graph.agentPreferences.setPaused(it, paused = false) }
        runBlocking { agent.connect { } }
    }

    /** Abre uma conversa nova pelo botão da área Agentes. */
    private fun openNewConversation() {
        tab(R.string.area_agentes).performClick()
        rule.onNode(hasText(str(R.string.agents_new_conversation)) and hasClickAction()).performClick()
        rule.waitUntil(timeoutMillis = 5_000) { currentSession() != null }
        rule.onNode(hasSetTextAction()).assertIsDisplayed()
    }

    private fun typeAndSend(text: String) {
        rule.onNode(hasSetTextAction()).performTextInput(text)
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodes(hasText(str(R.string.conversa_send)) and hasClickAction()).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText(str(R.string.conversa_send)) and hasClickAction()).clickWhenSettled()
    }

    @Test
    fun twoTurnConversationSendsTheHistoryAndShowsBothAnswers() {
        simulatedAgent().enqueue(
            FakeAgent.Script.success("[Simulado] Primeira resposta.", chunks = 2, delayMs = 5),
            FakeAgent.Script.success("[Simulado] Segunda resposta.", chunks = 2, delayMs = 5),
        )
        openNewConversation()

        typeAndSend("primeira pergunta")
        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Completed }
        rule.onNode(hasText("[Simulado] Primeira resposta.")).assertIsDisplayed()

        typeAndSend("segunda pergunta")
        rule.waitUntil(timeoutMillis = 10_000) {
            currentSession()?.messages?.size == 4 && lastAssistantState() == MessageState.Completed
        }
        rule.onNode(hasText("[Simulado] Segunda resposta.")).assertIsDisplayed()

        val history = simulatedAgent().receivedRequests.last().history.map { it.text }
        assertEquals(listOf("primeira pergunta", "[Simulado] Primeira resposta.", "segunda pergunta"), history)
        val messages = currentSession()!!.messages.map { it.role to it.text }
        assertEquals(
            listOf(
                AgentRole.User to "primeira pergunta",
                AgentRole.Assistant to "[Simulado] Primeira resposta.",
                AgentRole.User to "segunda pergunta",
                AgentRole.Assistant to "[Simulado] Segunda resposta.",
            ),
            messages,
        )
    }

    @Test
    fun doubleTapCreatesOneRequestAndTheStaleSecondTapIsRefused() {
        simulatedAgent().enqueue(FakeAgent.Script.hang(partial = "[Simulado] em andamento"))
        openNewConversation()
        val before = simulatedRequests()

        typeAndSend("uma vez")
        rule.waitUntil(timeoutMillis = 5_000) { simulatedRequests() > before }
        // Um segundo toque que chegue com o envio antigo ainda na tela: a sessão recusa.
        val sessionId = currentSession()!!.id
        assertEquals(SendOutcome.Busy, graph.sessions.send(sessionId, "uma vez"))
        rule.waitForIdle()

        assertEquals(1, simulatedRequests() - before)
        graph.sessions.cancel(sessionId)
        rule.waitUntil(timeoutMillis = 5_000) { lastAssistantState() is MessageState.Cancelled }
    }

    @Test
    fun leavingAndReturningDuringStreamingKeepsOrderAndFinishesTheAnswer() {
        simulatedAgent().enqueue(
            // Janela de transmissão de ~3 s: com 40 ms por trecho ela podia acabar antes da espera abaixo
            // começar a observar o estado Streaming, em emulador carregado.
            FakeAgent.Script.success("[Simulado] Transmissão completa e ordenada.", chunks = 12, delayMs = 250),
        )
        openNewConversation()
        typeAndSend("transmitir")
        rule.waitUntil(timeoutMillis = 5_000) { lastAssistantState() == MessageState.Streaming }

        // Sair da área e voltar durante a transmissão: a sessão é do processo, não da tela.
        tab(R.string.area_inicio).performClick()
        tab(R.string.area_agentes).performClick()

        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Completed }
        rule.onNode(hasText("[Simulado] Transmissão completa e ordenada.")).assertIsDisplayed()
        val messages = currentSession()!!.messages
        assertEquals(listOf(AgentRole.User, AgentRole.Assistant), messages.map { it.role })
        assertEquals("transmitir", messages.first().text)
    }

    @Test
    fun theKeyboardSendKeySendsTheMessage() {
        simulatedAgent().enqueue(FakeAgent.Script.success("[Simulado] Pelo teclado.", chunks = 1, delayMs = 5))
        openNewConversation()
        rule.onNode(hasSetTextAction()).performTextInput("enviada pelo teclado")
        rule.onNode(hasSetTextAction()).performImeAction()
        rule.waitUntil(timeoutMillis = 10_000) { lastAssistantState() == MessageState.Completed }
        assertEquals(2, currentSession()!!.messages.size)
    }

    @Test
    fun disconnectingTheAccountRemovesItAndKeepsTheConversationOnIt() {
        simulatedAgent().enqueue(FakeAgent.Script.hang(partial = "[Simulado] antes de desconectar"))
        openNewConversation()
        typeAndSend("vai ser desconectada")
        rule.waitUntil(timeoutMillis = 5_000) { lastAssistantState() == MessageState.Streaming }
        val session = currentSession()!!
        val accountRef = session.account

        tab(R.string.area_configuracoes_short).performClick()
        rule.onNode(hasText(str(R.string.settings_accounts)) and hasClickAction()).performClick()
        rule.onNode(hasText(str(R.string.contas_disconnect)) and hasClickAction()).performClick()
        rule.onNode(hasText(str(R.string.contas_confirm_disconnect)) and hasClickAction()).performClick()

        rule.waitUntil(timeoutMillis = 5_000) { simulatedAgent().accounts.value.isEmpty() }
        rule.waitUntil(timeoutMillis = 5_000) { lastAssistantState() is MessageState.Cancelled }
        // Codex e o provedor de teste mostram Conectar: basta um botão visível para voltar a conectar.
        rule.onAllNodes(hasText(str(R.string.contas_connect))).onFirst().assertIsDisplayed()

        // A conversa continua na mesma conta: nada migra, e o envio é recusado.
        val after = graph.sessions.sessions.value.first { it.id == session.id }
        assertEquals(accountRef, after.account)
        assertTrue(after.activeRequestId == null)
        assertEquals(SendOutcome.AccountUnavailable, graph.sessions.send(session.id, "outra conta?"))
    }
}
