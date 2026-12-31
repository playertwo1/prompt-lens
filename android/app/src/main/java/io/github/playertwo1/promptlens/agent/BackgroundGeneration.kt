package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * Uma geração por vez no escopo do processo, para sobreviver à tela. O resultado fica só em memória e é
 * entregue uma vez por [consume], mesmo que a tela tenha sido recriada ou reaberta depois.
 *
 * [key] identifica o pedido. Outro pedido com chave diferente substitui o anterior; o resultado dele nunca
 * é aplicado no lugar do novo. [failure] transforma um erro inesperado em resultado, para ele também chegar.
 */
class BackgroundGeneration<T : Any>(
    private val scope: CoroutineScope,
    private val failure: (Exception) -> T,
) {
    data class State<T>(val key: String? = null, val busy: Boolean = false, val result: T? = null)

    private val lock = Any()
    private var job: Job? = null
    private val _state = MutableStateFlow(State<T>())
    val state: StateFlow<State<T>> = _state.asStateFlow()

    /** Falso se o mesmo pedido já está em andamento. */
    fun start(key: String, block: suspend () -> T): Boolean = synchronized(lock) {
        if (_state.value.busy && _state.value.key == key) return false
        job?.cancel()
        _state.value = State(key, busy = true)
        val next = scope.launch(start = CoroutineStart.LAZY) {
            val result = try {
                block()
            } catch (cancelled: CancellationException) {
                // Cancelamento deste pedido propaga; um timeout interno vira resultado.
                ensureActive()
                failure(cancelled)
            } catch (@Suppress("TooGenericExceptionCaught") error: Exception) {
                failure(error)
            }
            val self = coroutineContext[Job]
            synchronized(lock) {
                if (job === self) _state.value = State(key, result = result)
            }
        }
        job = next
        next.start()
        true
    }

    /** Interrompe e descarta o pedido atual, inclusive um resultado ainda não entregue. */
    fun cancel() {
        synchronized(lock) {
            job?.cancel()
            job = null
            _state.value = State()
        }
    }

    /** Entrega o resultado de [key] uma única vez; null se não há um pronto para esse pedido. */
    fun consume(key: String): T? = synchronized(lock) {
        val current = _state.value
        if (current.key != key) return null
        val result = current.result ?: return null
        _state.value = State()
        result
    }
}
