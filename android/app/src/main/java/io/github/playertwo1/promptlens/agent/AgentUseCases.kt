package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.agent.autonomy.AutonomyDefaults
import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.flowOf

/** Conta e modelo que a conversa usaria agora, ou o motivo de não haver um. */
sealed interface ChatTarget {
    data class Ready(val account: AccountRef, val accountName: String, val model: AgentModel) : ChatTarget

    /** O modelo salvo sumiu do provedor: a tela pede nova escolha em vez de trocar sozinha. */
    data object ModelRemoved : ChatTarget
    data object NoAccount : ChatTarget

    /** A conta escolhida não pode receber pedidos. A escolha continua salva; nada troca em silêncio. */
    data class ChosenUnavailable(
        val account: AccountRef,
        val accountName: String?,
        val reason: ChosenUnavailableReason,
    ) : ChatTarget

    /** A lista de modelos não pôde ser obtida (rede ou provedor). A escolha salva não é apagada. */
    data class ModelsFailed(val failure: AgentFailure) : ChatTarget
}

/** Regras de escolha de destino usadas pela tela de Agentes, pelo envio do resultado e pelo balão. */
class AgentUseCases(
    val store: SessionStore,
    private val prefs: AgentPreferences,
    val adapters: List<AgentAdapter>,
    private val autonomyDefaults: AutonomyDefaults? = null,
    /** Projeto ativo agora (id e nome). Conversas novas nascem nele; trocar de projeto não move conversas. */
    private val activeProject: () -> Pair<String, String>? = { null },
) {
    /** Restauração das contas guardadas. Quem inicia o processo chama [AccountRestoration.run] uma vez. */
    val restoration = AccountRestoration(adapters)

    /** Falso enquanto as contas guardadas ainda estão sendo lidas. */
    val restored: StateFlow<Boolean> = restoration.done

    /** Espera a restauração (com limite) antes de decidir a conta de Conversa ou de Melhorar. */
    suspend fun awaitRestored() = restoration.awaitRestored()

    /** Contas prontas para receber pedidos agora (conectadas, Ready e não pausadas). */
    fun readyAccounts(): Flow<List<AgentAccount>> {
        if (adapters.isEmpty()) return flowOf(emptyList())
        val connected = combine(adapters.map { it.accounts }) { lists -> lists.toList().flatten() }
        return combine(connected, prefs.paused) { accounts, paused ->
            accounts.filter { it.status == AccountStatus.Ready && it.ref !in paused }
        }
    }

    /** Destino de Conversa ou de Melhorar. Com escolha salva, só essa conta; sem escolha, a primeira pronta. */
    suspend fun targetFor(choice: FunctionChoice): ChatTarget {
        awaitRestored()
        val accounts = adapters.flatMap { it.accounts.value }
        val account = when (val resolved = resolveAccount(choice, accounts, prefs.paused.value)) {
            is AccountResolution.Ready -> resolved.account
            is AccountResolution.Unavailable -> return ChatTarget.ChosenUnavailable(resolved.ref, resolved.name, resolved.reason)
            AccountResolution.None -> return ChatTarget.NoAccount
        }
        val adapter = store.adapterFor(account.ref.providerId) ?: return ChatTarget.NoAccount
        val models = when (val result = loadModels(adapter, account.ref)) {
            is ModelsResult.Failed -> return ChatTarget.ModelsFailed(result.failure)
            is ModelsResult.Loaded -> result.models
        }
        val model = if (choice.account == account.ref && choice.modelId != null) {
            models.firstOrNull { it.id == choice.modelId } ?: return ChatTarget.ModelRemoved
        } else {
            models.firstOrNull() ?: return ChatTarget.NoAccount
        }
        return ChatTarget.Ready(account.ref, account.displayName, model)
    }

    /** Cria a conversa no destino padrão de Conversa. Nulo quando não há destino pronto. */
    suspend fun newConversation(isPrivate: Boolean = false): String? {
        val target = targetFor(prefs.conversation.value) as? ChatTarget.Ready ?: return null
        return createIn(target, isPrivate)
    }

    /** Cria a conversa em um destino já resolvido, no projeto ativo. */
    fun createIn(target: ChatTarget.Ready, isPrivate: Boolean = false): String? {
        val project = activeProject()
        return store.createSession(
            account = target.account,
            modelId = target.model.id,
            modelName = target.model.name,
            projectId = project?.first,
            projectName = project?.second,
            isPrivate = isPrivate,
        )
    }

    fun activeProjectName(): String? = activeProject()?.second

    fun activeProjectId(): String? = activeProject()?.first

    fun setConversationChoice(choice: FunctionChoice) = prefs.setConversation(choice)

    fun conversationChoice(): FunctionChoice = prefs.conversation.value

    fun conversationChoiceFlow(): StateFlow<FunctionChoice> = prefs.conversation

    fun improveChoice(): FunctionChoice = prefs.improve.value

    fun improveChoiceFlow(): StateFlow<FunctionChoice> = prefs.improve

    fun setImproveChoice(choice: FunctionChoice) = prefs.setImprove(choice)

    fun swarmChoice(): FunctionChoice = prefs.swarm.value

    fun swarmChoiceFlow(): StateFlow<FunctionChoice> = prefs.swarm

    fun setSwarmChoice(choice: FunctionChoice) = prefs.setSwarm(choice)

    /** Lista de modelos de uma conta, para a tela de Contas. Falha vira estado, não exceção. */
    suspend fun modelsOf(ref: AccountRef): ModelsResult {
        val adapter = store.adapterFor(ref.providerId) ?: return ModelsResult.Failed(AgentFailure.Unexpected)
        return loadModels(adapter, ref)
    }

    suspend fun isModelRetired(ref: AccountRef, modelId: String): Boolean {
        val models = modelsOf(ref)
        // Sem lista nova, vale o que já foi confirmado antes.
        if (models is ModelsResult.Loaded) store.setModelRetired(ref, modelId, models.confirmsRetired(modelId))
        return store.isModelRetired(ref, modelId)
    }

    /** "Usar nesta sessão": troca só o modo desta sessão. */
    fun setSessionAutonomy(sessionId: String, mode: AutonomyMode) = store.setAutonomy(sessionId, mode)

    /**
     * "Usar como padrão no projeto": grava o padrão da conta da sessão para o projeto dela. Falso sem projeto;
     * a sessão atual não muda por isso (o padrão vale só para sessões novas).
     */
    fun saveAutonomyDefault(sessionId: String, mode: AutonomyMode): Boolean {
        val session = store.sessions.value.firstOrNull { it.id == sessionId } ?: return false
        val projectId = session.projectId ?: return false
        val defaults = autonomyDefaults ?: return false
        defaults.setDefault(session.account, projectId, mode)
        return true
    }

    fun hasAdapters(): Boolean = adapters.isNotEmpty()

    fun pausedAccounts(): Flow<Set<AccountRef>> = prefs.paused

    fun setPaused(ref: AccountRef, paused: Boolean) = prefs.setPaused(ref, paused)

    /** Desconecta a conta e limpa as escolhas que apontavam para ela. As outras contas não mudam. */
    suspend fun disconnect(ref: AccountRef): DisconnectResult {
        val result = store.disconnect(ref)
        prefs.forgetAccount(ref)
        autonomyDefaults?.forgetAccount(ref)
        return result
    }
}
