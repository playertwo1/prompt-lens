package io.github.playertwo1.promptlens.ui.agent

import androidx.activity.ComponentActivity
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.PromptLensApp
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.simulatedAgent
import io.github.playertwo1.promptlens.ui.theme.PromptLensTheme
import io.github.playertwo1.promptlens.ui.theme.ThemeMode
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * Confirmação de envio ao Agente (P1.8). O envio vai para o destino que a tela mostrou, mesmo que a escolha
 * salva mude depois; uma falha aparece como aviso e não deixa conversa vazia para trás.
 */
@RunWith(AndroidJUnit4::class)
class SendToAgentConfirmTest {

    @get:Rule
    val rule = createAndroidComposeRule<ComponentActivity>()

    private val graph get() = (rule.activity.application as PromptLensApp).graph
    private val simulated = AccountRef("simulado", FakeAgent.ACCOUNT_ID)
    private val destination = "Simulado · Simulado padrão"

    private fun str(id: Int): String = rule.activity.getString(id)

    @Before
    fun setUp() {
        val agent = simulatedAgent()
        agent.clearScripts()
        graph.sessions.sessions.value.forEach { graph.sessions.deleteSession(it.id) }
        graph.agentPreferences.paused.value.forEach { graph.agentPreferences.setPaused(it, paused = false) }
        runBlocking { agent.connect { } }
        graph.agents.setConversationChoice(FunctionChoice(simulated, "simulado-padrao"))
    }

    @After
    fun tearDown() {
        graph.agentPreferences.paused.value.forEach { graph.agentPreferences.setPaused(it, paused = false) }
        graph.sessions.sessions.value.forEach { graph.sessions.deleteSession(it.id) }
    }

    private fun showDialog(onSent: (String) -> Unit) {
        rule.setContent {
            PromptLensTheme(mode = ThemeMode.System) {
                SendToAgentConfirm(
                    useCases = graph.agents,
                    text = "texto de teste",
                    onCancel = {},
                    onSent = onSent,
                )
            }
        }
        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(destination).fetchSemanticsNodes().isNotEmpty()
        }
    }

    @Test
    fun sendGoesToTheDestinationShownEvenIfTheSavedChoiceChangesAfter() {
        var sentSession: String? = null
        showDialog { sentSession = it }

        // A escolha salva muda depois de a tela mostrar o destino: o envio não pode resolver de novo.
        graph.agents.setConversationChoice(FunctionChoice(simulated, "simulado-rapido"))
        rule.onNode(hasText(str(R.string.send_dialog_confirm)) and hasClickAction()).performClick()

        rule.waitUntil(timeoutMillis = 5_000) { sentSession != null }
        val session = graph.sessions.sessions.value.first { it.id == sentSession }
        assertEquals("simulado-padrao", session.modelId)
        assertEquals(simulated, session.account)
    }

    @Test
    fun failedSendShowsANoticeAndLeavesNoEmptyConversation() {
        var sentSession: String? = null
        showDialog { sentSession = it }
        val before = graph.sessions.sessions.value.size

        // Conta pausada depois de a tela ser aberta: o envio é recusado na hora.
        graph.agentPreferences.setPaused(simulated, paused = true)
        rule.onNode(hasText(str(R.string.send_dialog_confirm)) and hasClickAction()).performClick()

        rule.waitUntil(timeoutMillis = 5_000) {
            rule.onAllNodesWithText(str(R.string.contas_new_conversation_failed)).fetchSemanticsNodes().isNotEmpty()
        }
        assertTrue(sentSession == null)
        assertEquals(before, graph.sessions.sessions.value.size)
    }
}
