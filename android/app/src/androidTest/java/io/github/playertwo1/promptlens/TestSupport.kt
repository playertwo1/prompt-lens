package io.github.playertwo1.promptlens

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

/** Zera conversas do processo e reconecta o simulado, para testes que leem o estado global. */
fun resetSimulatedAgentState() {
    val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as PromptLensApp
    app.graph.sessions.sessions.value.forEach { app.graph.sessions.deleteSession(it.id) }
    runBlocking { simulatedAgent().connect { } }
}
