package io.github.playertwo1.promptlens.agent.history

import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.MessageState
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * Fila de gravação entre o SessionStore e o disco. Uma gravação por vez; a transmissão é consolidada a cada
 * [debounceMs] e só as mensagens que mudaram são regravadas. Sessão privada nunca chega aqui.
 */
class SessionHistory(
    private val repository: SessionRepository,
    private val scope: CoroutineScope,
    private val mask: (String) -> String,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val debounceMs: Long = 750L,
    private val clock: () -> Long = { System.currentTimeMillis() },
) {
    private val diskLock = Mutex()
    private val queueLock = Any()
    private val pending = LinkedHashMap<String, ChatSession>()
    private val deleted = HashSet<String>()
    private val pendingDeletes = LinkedHashSet<String>()
    private var delayed: Job? = null

    /** Mensagens já gravadas de cada sessão, para regravar só o que mudou. Protegido por [diskLock]. */
    private val saved = HashMap<String, List<ChatMessage>>()

    private val _status = MutableStateFlow<HistoryStatus>(HistoryStatus.Loading)
    val status: StateFlow<HistoryStatus> = _status.asStateFlow()

    private val writable: Boolean
        get() = when (_status.value) {
            HistoryStatus.Ready, HistoryStatus.Quarantined, HistoryStatus.WriteFailed -> true
            HistoryStatus.Loading, HistoryStatus.NewerVersion, HistoryStatus.Unreadable -> false
        }

    /** Abre o banco, aplica a retenção ([retentionDays] 0 = sem prazo) e devolve as conversas sem mensagens. */
    suspend fun open(retentionDays: Int): List<ChatSession> = onDisk {
        val opened = repository.open()
        if (opened == HistoryStatus.NewerVersion || opened == HistoryStatus.Unreadable) {
            _status.value = opened
            return@onDisk emptyList()
        }
        // Sem espaço para apagar as antigas, as conversas continuam legíveis e a tela avisa.
        val retained = retentionDays <= 0 || runCatching { repository.deleteOlderThan(cutoff(retentionDays)) }.isSuccess
        val index = repository.index()
        _status.value = if (retained) opened else HistoryStatus.WriteFailed
        index
    } ?: emptyList<ChatSession>().also { _status.value = HistoryStatus.Unreadable }

    suspend fun messages(sessionId: String): List<ChatMessage>? = onDisk {
        repository.messages(sessionId).also { saved[sessionId] = it }
    }

    suspend fun search(query: String): Set<String> =
        if (!writable || query.isBlank()) emptySet() else onDisk { repository.search(query) }.orEmpty()

    /** Agenda a gravação. [now] = estado final de um pedido ou mudança do usuário: não espera a janela. */
    fun mark(session: ChatSession, now: Boolean) {
        synchronized(queueLock) {
            if (session.id in deleted) return
            pending[session.id] = session
            if (now) {
                delayed?.cancel()
                delayed = null
                scope.launch { drain() }
            } else if (delayed == null) {
                delayed = scope.launch {
                    delay(debounceMs)
                    synchronized(queueLock) { delayed = null }
                    drain()
                }
            }
        }
    }

    /**
     * Grava tudo o que está pendente. Falso quando a gravação falhou: quem envia não deve seguir para a rede.
     * Com o histórico indisponível por versão ou leitura, a conversa segue só em memória e a tela já avisa.
     */
    suspend fun drain(): Boolean {
        _status.first { it != HistoryStatus.Loading }
        if (_status.value == HistoryStatus.NewerVersion || _status.value == HistoryStatus.Unreadable) return true
        return onDisk {
            while (true) {
                val id = synchronized(queueLock) { pendingDeletes.firstOrNull() } ?: break
                repository.delete(id)
                saved.remove(id)
                synchronized(queueLock) { pendingDeletes.remove(id) }
            }
            while (true) {
                val next = synchronized(queueLock) {
                    val id = pending.keys.firstOrNull()
                    if (id == null) null else pending.remove(id)
                } ?: break
                try {
                    write(next)
                } catch (failure: Exception) {
                    // Volta para a fila, sem atropelar uma versão mais nova da mesma sessão.
                    synchronized(queueLock) { if (next.id !in deleted) pending.putIfAbsent(next.id, next) }
                    throw failure
                }
            }
            if (_status.value == HistoryStatus.WriteFailed) _status.value = HistoryStatus.Ready
            true
        } ?: false.also { _status.value = HistoryStatus.WriteFailed }
    }

    private fun write(session: ChatSession) {
        val before = saved[session.id].orEmpty()
        val changed = session.messages.withIndex().filter { (i, m) -> before.getOrNull(i) != m }.map { (i, m) ->
            // O texto do usuário já chega mascarado; o da IA pode repetir um segredo e passa pela mesma redação.
            IndexedValue(i, if (m.role == AgentRole.Assistant) m.copy(text = mask(settledText(m))) else m)
        }
        repository.save(session, changed)
        saved[session.id] = session.messages
    }

    /** Resposta incompleta pode parar no meio de um segredo, que a redação não reconhece: a última palavra fica fora. */
    private fun settledText(message: ChatMessage): String =
        if (message.state == MessageState.Completed) message.text else message.text.dropLastWhile { !it.isWhitespace() }

    /** Apaga a conversa. Se o disco recusar, a exclusão fica na fila e a tela avisa. Uma resposta atrasada não a recria. */
    fun delete(sessionId: String) {
        synchronized(queueLock) {
            deleted += sessionId
            pending.remove(sessionId)
            pendingDeletes += sessionId
        }
        scope.launch { drain() }
    }

    fun cutoff(retentionDays: Int): Long = clock() - retentionDays * DAY_MS

    private suspend fun <T> onDisk(block: () -> T): T? = diskLock.withLock {
        withContext(dispatcher) {
            try {
                block()
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Exception) {
                null
            }
        }
    }

    private companion object {
        const val DAY_MS = 86_400_000L
    }
}
