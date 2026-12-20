package io.github.playertwo1.promptlens.agent

import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Restauração das contas guardadas, uma vez por processo. Cada provedor roda à parte: uma exceção ou um
 * travamento de um não impede os outros, e nenhuma exceção sai daqui. Enquanto não termina, a tela de Contas
 * mostra "carregando" em vez de "desconectada", e Melhorar e Conversa esperam (com limite) antes de escolher a conta.
 */
class AccountRestoration(private val adapters: List<AgentAdapter>) {
    private val _done = MutableStateFlow(false)

    /** Verdadeiro depois que todos os provedores terminaram a restauração (com sucesso ou não). */
    val done: StateFlow<Boolean> = _done.asStateFlow()

    suspend fun run() {
        coroutineScope {
            adapters.forEach { adapter ->
                launch {
                    try {
                        adapter.restoreAccounts()
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (failure: Exception) {
                        // Este provedor fica sem contas restauradas; os outros seguem normalmente.
                    }
                }
            }
        }
        _done.value = true
    }

    /** Espera a restauração por no máximo [timeoutMillis]. Depois do limite segue com o que houver, sem travar o envio. */
    suspend fun awaitRestored(timeoutMillis: Long = RESTORE_WAIT_MILLIS) {
        withTimeoutOrNull(timeoutMillis) { done.first { it } }
    }

    companion object {
        const val RESTORE_WAIT_MILLIS = 5_000L
    }
}
