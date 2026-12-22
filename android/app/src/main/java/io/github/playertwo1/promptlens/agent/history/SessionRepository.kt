package io.github.playertwo1.promptlens.agent.history

import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession

/** Situação do histórico em disco. Fora de [Ready] e [WriteFailed] nada é gravado. */
sealed interface HistoryStatus {
    data object Loading : HistoryStatus
    data object Ready : HistoryStatus

    /** O arquivo anterior não abriu. Foi guardado com outro nome e um histórico novo começou. */
    data object Quarantined : HistoryStatus

    /** Histórico gravado por uma versão mais nova: fica intacto e as conversas valem só nesta sessão. */
    data object NewerVersion : HistoryStatus

    /** O arquivo não abriu nem pôde ser separado: fica intacto e nada é gravado. */
    data object Unreadable : HistoryStatus

    /** A última gravação falhou, por exemplo por falta de espaço. O que está na tela não foi perdido. */
    data object WriteFailed : HistoryStatus
}

/**
 * Armazenamento transacional das conversas. As chamadas bloqueiam: só [SessionHistory] as faz, uma por vez e
 * fora da thread principal. Falha de gravação lança exceção e deixa os dados anteriores intactos.
 */
interface SessionRepository {
    /** Abre e migra. Depois disso [HistoryStatus.Ready] ou [HistoryStatus.Quarantined] permitem gravar. */
    fun open(): HistoryStatus

    /** Todas as sessões, sem mensagens. */
    fun index(): List<ChatSession>

    fun messages(sessionId: String): List<ChatMessage>

    /** Grava metadados e as mensagens de [changed] (posição na conversa e conteúdo) em uma transação. */
    fun save(session: ChatSession, changed: List<IndexedValue<ChatMessage>>)

    fun delete(sessionId: String)

    /** Remove conversas paradas desde antes de [cutoff]. Favoritas ficam. */
    fun deleteOlderThan(cutoff: Long)

    /** Ids das conversas cujo título ou texto contém [query], sem diferenciar maiúsculas e acentos. */
    fun search(query: String): Set<String>
}
