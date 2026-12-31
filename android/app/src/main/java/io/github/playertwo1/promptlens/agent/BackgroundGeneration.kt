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
 * Gerações no escopo do processo, para sobreviver à tela. O resultado fica só em memória e é entregue uma
 * vez por [consume], mesmo que a tela tenha sido recriada ou reaberta depois.
 *
 * A chave identifica quem pediu. Cada uma tem a própria geração: começar outra não interrompe a anterior nem
 * apaga um resultado ainda não visto. [failure] transforma um erro inesperado em resultado, para ele também chegar.
 */
class BackgroundGeneration<T : Any>(
    private val scope: CoroutineScope,
    private val failure: (Exception) -> T,
) {
    /** Em andamento enquanto [result] é nulo; [partial] é o texto bruto recebido até agora. */
    data class State<T>(val partial: String = "", val result: T? = null) {
        val busy: Boolean get() = result == null
    }

    private val lock = Any()
    private val jobs = mutableMapOf<String, Job>()
    private val _state = MutableStateFlow<Map<String, State<T>>>(emptyMap())
    val state: StateFlow<Map<String, State<T>>> = _state.asStateFlow()

    /** Falso se o mesmo pedido já está em andamento. [block] publica o texto parcial pela função que recebe. */
    fun start(key: String, block: suspend ((String) -> Unit) -> T): Boolean = synchronized(lock) {
        if (_state.value[key]?.busy == true) return false
        val next = scope.launch(start = CoroutineStart.LAZY) {
            val self = coroutineContext[Job]
            val result = try {
                block { text -> publish(key, self, State(partial = text)) }
            } catch (cancelled: CancellationException) {
                // Cancelamento deste pedido propaga; um timeout interno vira resultado.
                ensureActive()
                failure(cancelled)
            } catch (@Suppress("TooGenericExceptionCaught") error: Exception) {
                failure(error)
            }
            publish(key, self, State(result = result))
        }
        jobs[key] = next
        _state.value += key to State()
        next.start()
        true
    }

    /** Só a geração atual da chave escreve: uma cancelada que ainda termina é ignorada. */
    private fun publish(key: String, from: Job?, next: State<T>) = synchronized(lock) {
        if (jobs[key] === from) _state.value += key to next
    }

    /** Interrompe e descarta o pedido de [key], inclusive um resultado ainda não entregue. */
    fun cancel(key: String): Unit = synchronized(lock) {
        jobs.remove(key)?.cancel()
        _state.value -= key
    }

    fun cancelAll(): Unit = synchronized(lock) {
        jobs.values.forEach { it.cancel() }
        jobs.clear()
        _state.value = emptyMap()
    }

    /** Entrega o resultado de [key] uma única vez; null se não há um pronto para esse pedido. */
    fun consume(key: String): T? = synchronized(lock) {
        val result = _state.value[key]?.result ?: return null
        jobs.remove(key)
        _state.value -= key
        result
    }
}
