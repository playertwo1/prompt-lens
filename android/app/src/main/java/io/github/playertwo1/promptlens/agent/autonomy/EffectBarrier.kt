package io.github.playertwo1.promptlens.agent.autonomy

import io.github.playertwo1.promptlens.agent.AccountRef
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** Estado de um efeito dentro da barreira. Os terminais nunca saem do estado em que estão. */
enum class EffectState {
    /** Aceito, ainda sem decisão final; roda quando a política atual permitir e nada mais estiver em execução. */
    Queued,

    /** Pausado até o usuário aprovar ou recusar. */
    AwaitingApproval,

    /** Enviado e ainda sem resultado. */
    Running,

    /** Cancelamento pedido a uma operação já enviada; o executor confirma depois. */
    Cancelling,
    Succeeded,
    Failed,
    Cancelled,

    /** Recusada pelo usuário. Continua cancelada para sempre. */
    Rejected,
    Blocked,

    /** Aprovação perdida: a revisão do alvo mudou antes do efeito. Nada aconteceu. */
    Invalidated,

    /** Enviada, resultado desconhecido. Nunca repetida sozinha. */
    Uncertain,

    /** Pedido ou aprovação pendente quando o processo parou. Não é restaurado como aprovação. */
    Interrupted,
    ;

    val isTerminal: Boolean
        get() = this != Queued && this != AwaitingApproval && this != Running && this != Cancelling
}

sealed interface EffectResult {
    data object Succeeded : EffectResult
    data class Failed(val reason: String) : EffectResult

    /** O executor confirma que o efeito não aconteceu. */
    data object Cancelled : EffectResult

    /** Enviado, resultado não confirmado. */
    data object Unknown : EffectResult

    /** A revisão do alvo não é mais a esperada. O executor não agiu; o efeito vira Invalidado. */
    data object Stale : EffectResult
}

/**
 * Quem de fato produz o efeito. A barreira é a única que o chama, no máximo uma vez por efeito, numa corrotina
 * com dispatcher próprio e sempre fora de qualquer lock.
 *
 * Contrato de [execute]:
 * - A revisão esperada é `request.identity.targetRevision`. O executor confere essa revisão contra a atual do
 *   alvo e age numa única operação atômica (comparar e trocar): não há intervalo entre conferir e efeito.
 * - Se o alvo mudou, o executor NÃO age e devolve [EffectResult.Stale]; a barreira marca o efeito Invalidado.
 * - Recebe exatamente a [ActionRequest] aprovada (argumentos e apresentação incluídos).
 * - Exceção ou cancelamento da corrotina equivale a [EffectResult.Unknown] (Incerto). Nunca é repetido.
 *
 * [cancel] pede cancelamento de uma operação já enviada. Só é chamado se [supportsCancel] for verdadeiro. Não
 * deve lançar; se lançar, o resultado continua sendo o que [execute] devolver.
 */
interface EffectExecutor {
    suspend fun execute(effectId: String, request: ActionRequest): EffectResult

    val supportsCancel: Boolean get() = false

    suspend fun cancel(effectId: String) = Unit
}

/**
 * Texto do cartão de aprovação. Nunca entra em snapshot, log nem toString. Para aprovar é preciso título,
 * alvo, detalhe e consequência não vazios.
 */
data class ActionPresentation(val title: String, val target: String, val detail: String, val consequence: String) {
    fun isComplete(): Boolean = listOf(title, target, detail, consequence).all { it.isNotBlank() }

    internal fun contentDigest(): String = digest(title, target, detail, consequence)

    override fun toString(): String = "ActionPresentation(conteúdo oculto)"
}

/**
 * Visão de um efeito para a interface. [presentation] e [argumentsHash] ficam fora do toString.
 * [cancellable] é verdadeiro só para um efeito em execução cujo executor sabe cancelar.
 */
data class EffectView(
    val id: String,
    val kind: ActionKind,
    val state: EffectState,
    val blockReason: BlockReason?,
    val fingerprint: String,
    val argumentsHash: String,
    val presentation: ActionPresentation?,
    /** Versão da política com que o efeito foi decidido pela última vez. */
    val policyVersion: Long,
    val cancellable: Boolean = false,
) {
    override fun toString(): String =
        "EffectView(id=$id, kind=$kind, state=$state, blockReason=$blockReason, policyVersion=$policyVersion)"
}

data class BarrierState(val mode: AutonomyMode, val policyVersion: Long, val effects: List<EffectView>) {
    /** Primeiro pedido que espera o usuário, já com apresentação. O cartão de aprovação só existe quando isto não é nulo. */
    val pendingApproval: EffectView?
        get() = effects.firstOrNull { it.state == EffectState.AwaitingApproval && it.presentation != null }

    /** Operações enviadas que ainda não terminaram ou cujo resultado é desconhecido. O cartão de operação mostra estas. */
    val operations: List<EffectView>
        get() = effects.filter {
            it.state == EffectState.Running || it.state == EffectState.Cancelling || it.state == EffectState.Uncertain
        }
}

enum class ApprovalOutcome { Accepted, Stale, AlreadyResolved, Unknown }

enum class CancelOutcome { Cancelled, Requested, Unsupported, NotCancellable }

/** Dados de retomada sem conteúdo sensível: identificadores, estado e hash dos argumentos. */
data class EffectSnapshot(
    val id: String,
    val kind: ActionKind,
    val state: EffectState,
    val argumentsHash: String,
    val fingerprint: String,
)

data class BarrierSnapshot(
    val sessionId: String,
    val mode: AutonomyMode,
    val policyVersion: Long,
    val effects: List<EffectSnapshot>,
)

/**
 * Única porta para executar efeito numa sessão. Cada decisão vale no instante da transição para
 * [EffectState.Running], que acontece sob o lock da barreira: não existe intervalo entre conferir e executar.
 *
 * [submit], [approve], [setMode], [reject] e [cancel] retornam sem esperar o efeito. O efeito roda numa corrotina
 * de [scope] com [dispatcher], um por vez por sessão, no máximo uma vez. Cancelar a corrotina (escopo cancelado)
 * deixa o efeito em execução como Incerto e relança o cancelamento; a fila continua se o cancelamento não for
 * do escopo.
 *
 * Regras: reduzir o modo pausa o próximo efeito que passa a exigir confirmação; aumentar nunca aprova um
 * pedido já pendente; recusada fica cancelada; uma aprovação vale uma vez e só para a identidade apresentada;
 * resposta de aprovação atrasada ou repetida não produz efeito; resultado desconhecido vira Incerto, sem
 * repetição; conta pausada, desconectada ou que exige nova autenticação bloqueia o efeito no momento de
 * executar. A gravação em disco da fila é da A4d (pendente): aqui só existe [snapshot] e [restore].
 */
class EffectBarrier(
    val sessionId: String,
    val account: AccountRef,
    private val executor: EffectExecutor,
    private val scope: CoroutineScope,
    private val dispatcher: CoroutineDispatcher,
    initialMode: AutonomyMode = AutonomyMode.Supervised,
    private val grant: ScopeGrant = ScopeGrant(account, emptySet()),
    /** Situação da conta. Lida sob o lock da barreira: deve ler só estado já publicado (StateFlow), nunca travar. */
    private val standing: () -> AccountStanding = { AccountStanding.Usable },
    private val newId: () -> String = { UUID.randomUUID().toString() },
    initialVersion: Long = 0L,
) {
    private val lock = Any()
    private val entries = ArrayList<Entry>()
    private var mode = initialMode
    private var version = initialVersion
    private var closed = false

    /**
     * Chamado a cada mudança, ainda sob o lock da barreira (as chamadas chegam em ordem). O ouvinte não
     * pode chamar a barreira de volta.
     */
    @Volatile
    var listener: ((BarrierState) -> Unit)? = null

    private val _state = MutableStateFlow(BarrierState(initialMode, initialVersion, emptyList()))
    val state: StateFlow<BarrierState> = _state.asStateFlow()

    /** Aceita um efeito e agenda a fila. Nulo se a barreira já foi fechada (sessão excluída). Não espera o efeito. */
    fun submit(request: ActionRequest): String? {
        val id = synchronized(lock) {
            if (closed) return null
            val entry = Entry(newId(), request.identity.kind, request, request.identity.argumentsHash, request.fingerprint)
            entries += entry
            publishLocked()
            entry.id
        }
        drive()
        return id
    }

    /**
     * Resposta do usuário ao cartão. [fingerprint] é o da ação que o cartão mostrou. Fora de
     * [EffectState.AwaitingApproval] (já decidida, recusada, executada, cancelada) a resposta não tem efeito.
     * Não espera o efeito: o resultado é só do pedido de aprovação.
     */
    fun approve(effectId: String, fingerprint: String): ApprovalOutcome {
        val outcome = synchronized(lock) {
            val entry = entries.firstOrNull { it.id == effectId } ?: return ApprovalOutcome.Unknown
            if (entry.state != EffectState.AwaitingApproval) return ApprovalOutcome.AlreadyResolved
            if (entry.fingerprint != fingerprint) {
                entry.state = EffectState.Invalidated
                publishLocked()
                return ApprovalOutcome.Stale
            }
            entry.approved = true
            entry.state = EffectState.Queued
            publishLocked()
            ApprovalOutcome.Accepted
        }
        drive()
        return outcome
    }

    /** Recusa. Só vale para o que ainda não foi enviado; a recusada nunca volta. */
    fun reject(effectId: String): Boolean = synchronized(lock) {
        val entry = entries.firstOrNull { it.id == effectId } ?: return false
        if (entry.state != EffectState.AwaitingApproval && entry.state != EffectState.Queued) return false
        entry.state = EffectState.Rejected
        entry.approved = false
        publishLocked()
        true
    }

    /**
     * Troca o modo: incrementa a versão e reavalia a fila no mesmo lock. Reduzir pausa o que passou a exigir
     * confirmação; aumentar não aprova nada que já esperava o usuário.
     */
    fun setMode(next: AutonomyMode) {
        synchronized(lock) {
            if (next == mode) return
            mode = next
            version += 1
            classifyLocked()
            publishLocked()
        }
        drive()
    }

    fun currentMode(): AutonomyMode = synchronized(lock) { mode }

    fun cancel(effectId: String): CancelOutcome {
        var callExecutor = false
        val outcome = synchronized(lock) {
            val entry = entries.firstOrNull { it.id == effectId } ?: return CancelOutcome.NotCancellable
            when (entry.state) {
                EffectState.Queued, EffectState.AwaitingApproval -> {
                    entry.state = EffectState.Cancelled
                    entry.approved = false
                    publishLocked()
                    CancelOutcome.Cancelled
                }
                EffectState.Running -> if (!executor.supportsCancel) {
                    CancelOutcome.Unsupported
                } else {
                    entry.state = EffectState.Cancelling
                    publishLocked()
                    callExecutor = true
                    CancelOutcome.Requested
                }
                EffectState.Cancelling -> CancelOutcome.Requested
                else -> CancelOutcome.NotCancellable
            }
        }
        if (callExecutor) requestExecutorCancel(effectId)
        return outcome
    }

    /**
     * Cancela a fila e os pendentes e pede cancelamento do que está em execução, sem fechar a barreira: novos
     * efeitos continuam aceitos, mas cada um passa pela conferência de conta. Usado ao desconectar a conta.
     */
    fun cancelPending() = stopAll(closing = false)

    /** Fecha a barreira de vez: cancela a fila, pede cancelamento do que está em execução e recusa novos efeitos. Usado ao excluir a conversa. */
    fun close() = stopAll(closing = true)

    fun snapshot(): BarrierSnapshot = synchronized(lock) {
        BarrierSnapshot(
            sessionId = sessionId,
            mode = mode,
            policyVersion = version,
            effects = entries.map { EffectSnapshot(it.id, it.kind, it.state, it.argumentsHash, it.fingerprint) },
        )
    }

    // ---- interno --------------------------------------------------------------------------------

    private fun stopAll(closing: Boolean) {
        val toCancel = synchronized(lock) {
            if (closing) closed = true
            entries.forEach { entry ->
                if (entry.state == EffectState.Queued || entry.state == EffectState.AwaitingApproval) {
                    entry.state = EffectState.Cancelled
                    entry.approved = false
                }
            }
            val running = entries.filter { it.state == EffectState.Running && executor.supportsCancel }
            running.forEach { it.state = EffectState.Cancelling }
            publishLocked()
            running.map { it.id }
        }
        toCancel.forEach { requestExecutorCancel(it) }
    }

    private fun requestExecutorCancel(effectId: String) {
        scope.launch(dispatcher) {
            try {
                executor.cancel(effectId)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (failure: Throwable) {
                // Sem efeito aqui: quem decide o resultado é o execute em andamento.
            }
        }
    }

    /** Agenda a fila. Uma corrotina de cada vez na prática: quem já está em Running faz a outra sair sem fazer nada. */
    private fun drive() {
        scope.launch(dispatcher) { runQueue() }
    }

    private suspend fun runQueue() {
        while (true) {
            val started = synchronized(lock) {
                classifyLocked()
                val next = startNextLocked()
                publishLocked()
                next
            } ?: return
            val request = checkNotNull(started.request) { "só pedidos submetidos são executados" }
            val result = try {
                executor.execute(started.id, request)
            } catch (cancelled: CancellationException) {
                // Escopo cancelado no meio do efeito: o resultado é desconhecido. Nada é repetido.
                synchronized(lock) { settleLocked(started, EffectState.Uncertain) }
                drive() // se o cancelamento não era do escopo, a fila segue; se era, esta chamada não roda
                throw cancelled
            } catch (failure: Throwable) {
                EffectResult.Unknown
            }
            synchronized(lock) { settleLocked(started, result.toState()) }
        }
    }

    private fun settleLocked(entry: Entry, state: EffectState) {
        entry.state = state
        publishLocked()
    }

    private fun decisionLocked(entry: Entry): AutonomyDecision {
        val request = entry.request ?: return AutonomyDecision.Block(BlockReason.IdentityIncomplete)
        val identity = request.identity
        if (identity.sessionId != sessionId || identity.account != account) {
            return AutonomyDecision.Block(BlockReason.IdentityMismatch)
        }
        return AutonomyPolicy.decide(mode, request, grant.covers(identity), standing())
    }

    /** Move para "aguardando" ou "bloqueado" tudo o que a política atual não deixa passar sozinho. */
    private fun classifyLocked() {
        for (entry in entries) {
            if (entry.state != EffectState.Queued) continue
            when (val decision = decisionLocked(entry)) {
                AutonomyDecision.Allow -> Unit
                AutonomyDecision.RequireApproval -> if (!entry.approved) {
                    entry.state = EffectState.AwaitingApproval
                    entry.policyVersion = version
                }
                is AutonomyDecision.Block -> block(entry, decision.reason)
            }
        }
    }

    /** Transição atômica para Running, com a decisão da versão atual. Nulo se houver algo em execução. */
    private fun startNextLocked(): Entry? {
        if (entries.any { it.state == EffectState.Running || it.state == EffectState.Cancelling }) return null
        for (entry in entries) {
            if (entry.state != EffectState.Queued) continue
            when (val decision = decisionLocked(entry)) {
                AutonomyDecision.Allow -> return start(entry)
                AutonomyDecision.RequireApproval -> if (entry.approved) {
                    return start(entry)
                } else {
                    entry.state = EffectState.AwaitingApproval
                    entry.policyVersion = version
                }
                is AutonomyDecision.Block -> block(entry, decision.reason)
            }
        }
        return null
    }

    private fun block(entry: Entry, reason: BlockReason) {
        entry.state = EffectState.Blocked
        entry.blockReason = reason
        entry.approved = false
    }

    private fun start(entry: Entry): Entry {
        entry.approved = false // a aprovação é consumida aqui e não vale para outra execução
        entry.state = EffectState.Running
        entry.policyVersion = version
        return entry
    }

    private fun publishLocked() {
        val next = BarrierState(
            mode = mode,
            policyVersion = version,
            effects = entries.map {
                EffectView(
                    id = it.id,
                    kind = it.kind,
                    state = it.state,
                    blockReason = it.blockReason,
                    fingerprint = it.fingerprint,
                    argumentsHash = it.argumentsHash,
                    presentation = it.request?.presentation,
                    policyVersion = it.policyVersion,
                    cancellable = it.state == EffectState.Running && executor.supportsCancel,
                )
            },
        )
        _state.value = next
        listener?.invoke(next)
    }

    private class Entry(
        val id: String,
        val kind: ActionKind,
        /** Nulo só em efeito restaurado de snapshot: esses nunca voltam a ser executados. */
        val request: ActionRequest?,
        val argumentsHash: String,
        val fingerprint: String,
    ) {
        var state: EffectState = EffectState.Queued
        var blockReason: BlockReason? = null
        var approved: Boolean = false
        var policyVersion: Long = 0L
    }

    companion object {
        /**
         * Reconstrói a barreira de um [BarrierSnapshot]. Em execução vira Incerto; pedidos pendentes ou na
         * fila viram Interrompido (aprovações não são restauradas); nada é reexecutado. Os efeitos
         * restaurados não têm pedido nem texto: só servem para mostrar o estado.
         */
        fun restore(
            snapshot: BarrierSnapshot,
            account: AccountRef,
            executor: EffectExecutor,
            scope: CoroutineScope,
            dispatcher: CoroutineDispatcher,
            grant: ScopeGrant = ScopeGrant(account, emptySet()),
            standing: () -> AccountStanding = { AccountStanding.Usable },
            newId: () -> String = { UUID.randomUUID().toString() },
        ): EffectBarrier {
            val barrier = EffectBarrier(
                snapshot.sessionId, account, executor, scope, dispatcher, snapshot.mode, grant, standing, newId, snapshot.policyVersion,
            )
            synchronized(barrier.lock) {
                snapshot.effects.forEach { saved ->
                    val entry = Entry(saved.id, saved.kind, null, saved.argumentsHash, saved.fingerprint)
                    entry.state = when (saved.state) {
                        EffectState.Running, EffectState.Cancelling -> EffectState.Uncertain
                        EffectState.Queued, EffectState.AwaitingApproval -> EffectState.Interrupted
                        else -> saved.state
                    }
                    barrier.entries += entry
                }
                barrier.publishLocked()
            }
            return barrier
        }
    }
}

private fun EffectResult.toState(): EffectState = when (this) {
    EffectResult.Succeeded -> EffectState.Succeeded
    is EffectResult.Failed -> EffectState.Failed
    EffectResult.Cancelled -> EffectState.Cancelled
    EffectResult.Unknown -> EffectState.Uncertain
    EffectResult.Stale -> EffectState.Invalidated
}
