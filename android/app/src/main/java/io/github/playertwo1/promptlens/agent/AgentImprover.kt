package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.core.freshReaderSystem
import io.github.playertwo1.promptlens.core.freshReaderUser
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveFailedException
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.NoProviderException
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.transformWhile
import java.util.UUID

/** Escolha de conta e modelo para Melhorar. Persiste só IDs; a conversa tem a sua própria escolha. */
data class FunctionChoice(
    val account: AccountRef?,
    val modelId: String?,
    val effort: String? = null,
)

/**
 * Melhorador que usa uma conta conectada pelo adaptador. Recebe o [PreparedPayload] já mascarado e
 * montado pelo core; não passa pela sessão de conversa. A conta sai da mesma regra de Conversa
 * ([resolveAccount]): escolha pausada, desconectada ou pedindo reautenticação é recusada, sem troca silenciosa.
 */
class AgentImprover(
    private val adapters: List<AgentAdapter>,
    private val choice: () -> FunctionChoice,
    private val paused: () -> Set<AccountRef> = { emptySet() },
    private val newId: () -> String = { UUID.randomUUID().toString() },
    private val awaitRestored: suspend () -> Unit = {},
    private val choiceFlow: Flow<FunctionChoice> = flow { emit(choice()) },
    private val pausedFlow: Flow<Set<AccountRef>> = flow { emit(paused()) },
    private val nowMs: () -> Long = { System.nanoTime() / NANOS_PER_MS },
) : PromptImprover {
    /**
     * Origem que um envio feito agora usaria: mesma regra de [improve] (resolveAccount). "Simulado" é rotulado
     * na tela; provedor real usa o nome dele. Sem nenhuma conta, não há origem (nome vazio).
     */
    override val source: ResultSource
        get() = resolveSource(choice(), accounts(), paused())

    override val sourceFlow: Flow<ResultSource> = combine(
        if (adapters.isEmpty()) {
            flowOf(emptyList())
        } else {
            combine(adapters.map { it.accounts }) { lists -> lists.flatMap { it } }
        },
        choiceFlow,
        pausedFlow,
    ) { allAccounts, selected, pausedSet ->
        resolveSource(selected, allAccounts, pausedSet)
    }.distinctUntilChanged()

    private fun resolveSource(
        selected: FunctionChoice,
        allAccounts: List<AgentAccount>,
        pausedSet: Set<AccountRef>,
    ): ResultSource = when (val resolved = resolveAccount(selected, allAccounts, pausedSet)) {
        is AccountResolution.Ready -> originOf(resolved.account.ref)
        is AccountResolution.Unavailable -> originOf(resolved.ref)
        AccountResolution.None -> ResultSource.Provider(name = "")
    }

    private fun accounts(): List<AgentAccount> = adapters.flatMap { it.accounts.value }

    private fun originOf(ref: AccountRef): ResultSource = if (ref.providerId == ProviderRegistry.SIMULATED_PROVIDER_ID) {
        ResultSource.Synthetic
    } else {
        ResultSource.Provider(name = adapters.firstOrNull { it.providerId == ref.providerId }?.displayName.orEmpty())
    }

    override suspend fun improve(payload: PreparedPayload): ImprovedText = improve(payload) {}

    override suspend fun improve(payload: PreparedPayload, onPartial: (String) -> Unit): ImprovedText = sendSingleTurn(
        sessionId = IMPROVE_SESSION_ID,
        system = payload.system,
        user = payload.user,
        onPartial = onPartial,
    )

    override suspend fun runFreshReader(candidate: String): String = sendSingleTurn(
        sessionId = FRESH_READER_SESSION_ID,
        system = freshReaderSystem(java.util.Locale.getDefault().toLanguageTag()),
        user = freshReaderUser(candidate),
    ).text

    private suspend fun sendSingleTurn(
        sessionId: String,
        system: String,
        user: String,
        onPartial: (String) -> Unit = {},
    ): ImprovedText {
        awaitRestored()
        val target = resolveTarget()
        val request = AgentRequest(
            requestId = newId(),
            sessionId = sessionId,
            account = target.ref,
            model = target.model,
            system = system,
            history = listOf(AgentMessage(AgentRole.User, user)),
            effort = null,
        )
        val answer = collectAnswer(target.adapter, request, onPartial)
        return ImprovedText(answer, target.origin)
    }

    private suspend fun resolveTarget(): ResolvedTarget {
        val selected = choice()
        val ref = resolveAccountRef(selected)
        // Origem fixada aqui, na conta que este envio usa. Trocar a escolha depois não altera o resultado.
        val origin = originOf(ref)
        val adapter = adapters.firstOrNull { it.providerId == ref.providerId } ?: throw NoProviderException()
        val model = resolveModel(adapter, ref, selected)
        return ResolvedTarget(ref, origin, adapter, model)
    }

    private fun resolveAccountRef(selected: FunctionChoice): AccountRef = when (val resolved = resolveAccount(selected, accounts(), paused())) {
        is AccountResolution.Ready -> resolved.account.ref
        is AccountResolution.Unavailable -> throw ImproveFailedException(
            if (resolved.reason == ChosenUnavailableReason.ReauthRequired) {
                FailureReason.ReauthRequired
            } else {
                FailureReason.ChosenUnavailable
            },
        )
        AccountResolution.None -> throw NoProviderException()
    }

    private suspend fun resolveModel(adapter: AgentAdapter, ref: AccountRef, selected: FunctionChoice): String {
        val models = when (val result = loadModels(adapter, ref)) {
            is ModelsResult.Failed -> throw ImproveFailedException(result.failure.toFailureReason())
            is ModelsResult.Loaded -> result.models
        }
        // Modelo salvo que sumiu do provedor: pede nova escolha, sem substituto silencioso.
        val failure = if (selected.account == ref && selected.modelId != null) {
            models.firstOrNull { it.id == selected.modelId }?.id?.let { return it }
            ImproveFailedException(FailureReason.ModelRemoved)
        } else {
            models.firstOrNull()?.id?.let { return it }
            NoProviderException()
        }
        throw failure
    }

    private suspend fun collectAnswer(adapter: AgentAdapter, request: AgentRequest, onPartial: (String) -> Unit): String {
        var completed: String? = null
        var failure: FailureReason? = null
        val text = StringBuilder()
        var shownAt: Long? = null
        adapter.send(request)
            .transformWhile { event ->
                emit(event)
                event !is AgentEvent.Completed && event !is AgentEvent.Failed && event !is AgentEvent.ApprovalRequired
            }
            .collect { event ->
                when (event) {
                    is AgentEvent.Delta -> {
                        text.append(event.text)
                        // Um texto longo inteiro a cada pedacinho custaria caro à tela; o final chega sempre completo.
                        val now = nowMs()
                        if (shownAt?.let { now - it < PARTIAL_INTERVAL_MS } != true) {
                            shownAt = now
                            onPartial(text.toString())
                        }
                    }
                    is AgentEvent.Completed -> completed = event.text.ifEmpty { text.toString() }
                    is AgentEvent.Failed -> failure = event.failure.toFailureReason()
                    is AgentEvent.ApprovalRequired -> failure = FailureReason.Unexpected
                    AgentEvent.Started -> Unit
                }
            }
        failure?.let { throw ImproveFailedException(it) }
        return completed?.takeIf { it.isNotBlank() } ?: throw ImproveFailedException(FailureReason.Unexpected)
    }

    private data class ResolvedTarget(
        val ref: AccountRef,
        val origin: ResultSource,
        val adapter: AgentAdapter,
        val model: String,
    )

    companion object {
        const val IMPROVE_SESSION_ID = "melhorar"
        const val FRESH_READER_SESSION_ID = "leitor_novo"
        private const val PARTIAL_INTERVAL_MS = 200L
        private const val NANOS_PER_MS = 1_000_000L
    }
}

internal fun AgentFailure.toFailureReason(): FailureReason = when (this) {
    AgentFailure.ReauthRequired -> FailureReason.ReauthRequired
    is AgentFailure.UsageLimit -> FailureReason.UsageLimit
    AgentFailure.Offline -> FailureReason.Offline
    is AgentFailure.Forbidden -> FailureReason.Forbidden
    AgentFailure.ServiceUnavailable -> FailureReason.ServiceUnavailable
    AgentFailure.ModelUnavailable -> FailureReason.ModelRemoved
    AgentFailure.Refused -> FailureReason.Refused
    AgentFailure.OutputLimit -> FailureReason.OutputLimit
    AgentFailure.RequestTooLarge -> FailureReason.RequestTooLarge
    AgentFailure.OutcomeUnknown, AgentFailure.Unexpected, AgentFailure.BrowserUnavailable, AgentFailure.LoginTimedOut,
    AgentFailure.StorageUnavailable,
    ->
        FailureReason.Unexpected
}
