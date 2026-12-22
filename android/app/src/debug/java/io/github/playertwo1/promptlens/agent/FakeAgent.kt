package io.github.playertwo1.promptlens.agent

import java.io.IOException
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.flow

/**
 * Adaptador simulado, só para debug e testes. Nenhuma rede, nenhum token. Cada envio consome o próximo
 * roteiro da fila (ou o de sucesso). Toda resposta começa com "[Simulado]" para não passar por real.
 */
class FakeAgent : AgentAdapter {
    override val providerId: String = ProviderRegistry.SIMULATED_PROVIDER_ID
    override val displayName: String = "Simulado"

    private val account = AgentAccount(
        ref = AccountRef(providerId, ACCOUNT_ID),
        displayName = "Simulado",
        detail = "Conta de teste. Nenhuma resposta sai do aparelho.",
        capabilities = setOf(
            Capability.Login,
            Capability.Improve,
            Capability.Conversation,
            Capability.AttachText,
            Capability.Cancel,
        ),
        status = AccountStatus.Ready,
    )

    private val _accounts = MutableStateFlow(listOf(account))
    override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()

    private val queue = ArrayDeque<Script>()
    private val lock = Any()

    /** Quantos envios chegaram ao adaptador (inclui Melhorar). Os testes conferem duplicatas por aqui. */
    val requestCount = AtomicInteger(0)

    /** Identificadores dos pedidos recebidos, em ordem. */
    val receivedRequests: MutableList<AgentRequest> = java.util.Collections.synchronizedList(mutableListOf())

    fun enqueue(vararg scripts: Script) = synchronized(lock) { queue.addAll(scripts) }

    fun clearScripts() = synchronized(lock) { queue.clear() }

    /** Muda o status da conta sem desconectá-la (usado para simular reautenticação). */
    fun setStatus(status: AccountStatus) {
        _accounts.value = _accounts.value.map { if (it.ref == account.ref) it.copy(status = status) else it }
    }

    override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult {
        // Simulado: não abre navegador. Conectar só restaura a conta de teste.
        _accounts.value = listOf(account)
        return ConnectResult.Connected(account)
    }

    override suspend fun disconnect(ref: AccountRef): DisconnectResult {
        if (_accounts.value.none { it.ref == ref }) return DisconnectResult.NotConnected
        _accounts.value = _accounts.value.filterNot { it.ref == ref }
        return DisconnectResult.Disconnected
    }

    override suspend fun models(ref: AccountRef): List<AgentModel> = MODELS

    override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
        requestCount.incrementAndGet()
        receivedRequests += request
        val script = synchronized(lock) { queue.removeFirstOrNull() } ?: Script.success(SimulatedSkills.reply(request) ?: echoOf(request))
        for (step in script.steps) {
            when (step) {
                is Step.Emit -> emit(step.event)
                is Step.Wait -> delay(step.millis)
                Step.Hang -> awaitCancellation()
                is Step.Throw -> throw step.error
                is Step.Mutate -> step.action(this@FakeAgent)
            }
        }
    }

    /** Resposta padrão: eco da última mensagem do usuário, rotulada como simulada. */
    private fun echoOf(request: AgentRequest): String {
        val last = request.history.lastOrNull { it.role == AgentRole.User }?.text.orEmpty()
        val firstLine = last.lineSequence().firstOrNull { it.isNotBlank() }.orEmpty().trim().take(160)
        return "[Simulado] $firstLine"
    }

    sealed interface Step {
        data class Emit(val event: AgentEvent) : Step
        data class Wait(val millis: Long) : Step
        data object Hang : Step
        data class Throw(val error: Throwable) : Step
        data class Mutate(val action: (FakeAgent) -> Unit) : Step
    }

    /** Roteiro de um envio. */
    class Script(val steps: List<Step>) {
        companion object {
            /** Sucesso: Started, deltas em [chunks] pedaços com [delayMs] entre eles, Completed com o texto inteiro. */
            fun success(text: String = "[Simulado] Resposta de teste.", chunks: Int = 4, delayMs: Long = 40L): Script {
                val size = ((text.length + chunks - 1) / chunks).coerceAtLeast(1)
                val pieces = text.chunked(size)
                val steps = mutableListOf<Step>(Step.Emit(AgentEvent.Started))
                pieces.forEach { piece ->
                    steps += Step.Wait(delayMs)
                    steps += Step.Emit(AgentEvent.Delta(piece))
                }
                steps += Step.Emit(AgentEvent.Completed(text))
                return Script(steps)
            }

            /** Duplicata: Started e Completed chegam duas vezes. O consumidor aplica só a primeira. */
            fun duplicate(text: String = "[Simulado] Resposta duplicada."): Script = Script(
                listOf(
                    Step.Emit(AgentEvent.Started),
                    Step.Emit(AgentEvent.Started),
                    Step.Emit(AgentEvent.Delta(text)),
                    Step.Emit(AgentEvent.Completed(text)),
                    Step.Emit(AgentEvent.Completed(text)),
                ),
            )

            /** Atraso: a primeira resposta chega só depois de [millis]. */
            fun delayed(millis: Long, text: String = "[Simulado] Resposta atrasada."): Script = Script(
                listOf(Step.Emit(AgentEvent.Started), Step.Wait(millis), Step.Emit(AgentEvent.Delta(text)), Step.Emit(AgentEvent.Completed(text))),
            )

            /** Erro parcial: trecho recebido e depois falha do serviço. O trecho fica visível como Falhou. */
            fun partialError(partial: String = "[Simulado] Trecho parcial"): Script = Script(
                listOf(Step.Emit(AgentEvent.Started), Step.Emit(AgentEvent.Delta(partial)), Step.Emit(AgentEvent.Failed(AgentFailure.ServiceUnavailable))),
            )

            /** Limite de uso: falha com janela de espera. */
            fun usageLimit(retryAfterSec: Long = 120L): Script = Script(
                listOf(Step.Emit(AgentEvent.Started), Step.Emit(AgentEvent.Failed(AgentFailure.UsageLimit(retryAfterSec, null)))),
            )

            /** Rede perdida depois do envio: o consumidor não sabe se o provedor respondeu, então fica Incerta. */
            fun networkLost(partial: String = "[Simulado] Trecho"): Script = Script(
                listOf(
                    Step.Emit(AgentEvent.Started),
                    Step.Emit(AgentEvent.Delta(partial)),
                    Step.Wait(10L),
                    Step.Throw(IOException("rede perdida (simulada)")),
                ),
            )

            /** Resposta de falha de desconhecido vinda do próprio adaptador (OutcomeUnknown). */
            fun outcomeUnknown(): Script = Script(
                listOf(Step.Emit(AgentEvent.Started), Step.Emit(AgentEvent.Failed(AgentFailure.OutcomeUnknown))),
            )

            /** Reautenticação: a conta passa a ReauthRequired e o envio falha. */
            fun reauth(): Script = Script(
                listOf(
                    Step.Mutate { it.setStatus(AccountStatus.ReauthRequired) },
                    Step.Emit(AgentEvent.Failed(AgentFailure.ReauthRequired)),
                ),
            )

            /** Sem resposta até ser cancelado ou desconectado. */
            fun hang(partial: String? = null): Script = Script(
                buildList {
                    add(Step.Emit(AgentEvent.Started))
                    if (partial != null) add(Step.Emit(AgentEvent.Delta(partial)))
                    add(Step.Hang)
                },
            )
        }
    }

    companion object {
        const val ACCOUNT_ID = "simulado-teste"

        val MODELS: List<AgentModel> = listOf(
            AgentModel("simulado-rapido", "Simulado rápido"),
            AgentModel("simulado-padrao", "Simulado padrão"),
        )
    }
}
