package io.github.playertwo1.promptlens.agent.catalog

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentAdapter
import kotlinx.coroutines.flow.StateFlow

/**
 * Contrato comum para provedores com catálogo dinâmico de modelos (ex.: Anthropic API, Gemini API).
 * Permite que a tela de catálogo e a lista de Contas operem sem conhecer o provedor concreto.
 */
interface CatalogCapableAdapter : AgentAdapter {
    /** Estado do catálogo da conta, para a tela mostrar carregando, vazio, sem rede ou vencido. */
    fun catalogState(ref: AccountRef): StateFlow<CatalogState>

    /** Atualização manual pedida pelo usuário. */
    suspend fun refreshModels(ref: AccountRef): CatalogState
}
