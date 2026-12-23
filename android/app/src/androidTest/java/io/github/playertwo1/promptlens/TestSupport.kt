package io.github.playertwo1.promptlens

import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isPopup
import androidx.compose.ui.test.isSelectable
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.FunctionChoice
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import kotlinx.coroutines.runBlocking

/** Adaptador simulado do processo de teste (debug). Os testes leem os pedidos recebidos por ele. */
fun simulatedAgent(): FakeAgent {
    val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as PromptLensApp
    return app.graph.adapters.filterIsInstance<FakeAgent>().first()
}

/** Quantos envios o simulado recebeu até agora (conversa e melhoria). */
fun simulatedRequests(): Int = simulatedAgent().requestCount.get()

/**
 * Deixa o simulado conectado e escolhido para Melhorar. Sem escolha salva o melhorador não envia nada
 * (NoProviderException), então os testes que medem envios chamam isto antes de agir.
 */
fun selectSimulatedImprover() {
    val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as PromptLensApp
    runBlocking { simulatedAgent().connect { } }
    app.graph.agentPreferences.setImprove(
        FunctionChoice(AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID), "simulado-rapido"),
    )
}

/** Troca de área pela barra ou, com fonte ampliada, pelo menu que a substitui, onde o nome vem inteiro. */
fun ComposeTestRule.openArea(label: String, menuLabel: String = label) {
    val menu = onAllNodes(hasContentDescription(string(R.string.area_menu_cd)) and hasClickAction())
    val inMenu = menu.fetchSemanticsNodes().isNotEmpty()
    if (inMenu) menu.onFirst().performClick()
    onNode(hasText(if (inMenu) menuLabel else label) and (isSelectable() or hasAnyAncestor(isPopup()))).performClick()
    waitForIdle()
}

private fun string(id: Int): String = InstrumentationRegistry.getInstrumentation().targetContext.getString(id)

/** Zera conversas do processo e reconecta o simulado, para testes que leem o estado global. */
fun resetSimulatedAgentState() {
    val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as PromptLensApp
    app.graph.sessions.sessions.value.forEach { app.graph.sessions.deleteSession(it.id) }
    runBlocking { simulatedAgent().connect { } }
}
