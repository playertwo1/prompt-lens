package io.github.playertwo1.promptlens.agent.codex

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentMessage
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.ModelsUnavailableException
import io.github.playertwo1.promptlens.agent.oauth.OAuthAuthStrategy
import io.github.playertwo1.promptlens.agent.oauth.OAuthFallbackCoordinator
import io.github.playertwo1.promptlens.agent.oauth.OAuthStrategyLogger
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexClient
import io.github.playertwo1.promptlens.codex.CodexClock
import io.github.playertwo1.promptlens.codex.CodexEndpoints
import io.github.playertwo1.promptlens.codex.CodexError
import io.github.playertwo1.promptlens.codex.CodexEvent
import io.github.playertwo1.promptlens.codex.CodexException
import io.github.playertwo1.promptlens.codex.CodexItem
import io.github.playertwo1.promptlens.codex.CodexLogin
import io.github.playertwo1.promptlens.codex.CodexRequest
import io.github.playertwo1.promptlens.codex.CodexVault
import io.github.playertwo1.promptlens.codex.SignInResult
import io.github.playertwo1.promptlens.codex.SignOutResult
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.transformWhile
import kotlinx.coroutines.flow.update
import okhttp3.OkHttpClient

/**
 * Adaptador do Codex (Sign in with ChatGPT). Traduz o protocolo do módulo `:codex` para o contrato do app.
 * Nenhum token, URL de login, e-mail ou texto de usuário sai daqui por log, exceção ou toString.
 * Conversa sem ferramentas: uma chamada de ferramenta vira falha.
 */
class CodexAdapter(
    private val vault: CodexVault,
    private val endpoints: CodexEndpoints = CodexEndpoints(),
    http: OkHttpClient = OkHttpClient(),
    clock: CodexClock = CodexClock.SYSTEM,
    internal val oauthCoordinator: OAuthFallbackCoordinator? = null,
    private val authLogger: OAuthStrategyLogger = OAuthStrategyLogger.ANDROID_DEFAULT,
) : AgentAdapter {
    override val providerId: String = PROVIDER_ID
    override val displayName: String = "Codex"

    private val login = CodexLogin(endpoints, vault, http, clock)
    private val client = CodexClient(endpoints, vault, http, clock)

    private val _accounts = MutableStateFlow<List<AgentAccount>>(emptyList())
    override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()

    override suspend fun restoreAccounts() = reload()

    /** Relê o cofre. Conta sem tokens fica pedindo reautenticação. */
    suspend fun reload() {
        val restored = vault.accounts().map { account ->
            val status = if (vault.load(account.id) == null) AccountStatus.ReauthRequired else AccountStatus.Ready
            toAgentAccount(account, status)
        }
        _accounts.value = restored
    }

    override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult {
        if (reauth != null && reauth.providerId != providerId) return ConnectResult.Failed(AgentFailure.Unexpected)
        val coordinator = oauthCoordinator
        val result = if (coordinator != null) {
            coordinator.authenticate(reauth = reauth) {
                loopbackConnect(reauth, openBrowser)
            }
        } else {
            loopbackConnect(reauth, openBrowser).also { result ->
                when (result) {
                    is ConnectResult.Connected -> authLogger.log(providerId, OAuthAuthStrategy.LOOPBACK_FALLBACK, "AUTH_SUCCESS", null)
                    ConnectResult.Cancelled -> authLogger.log(providerId, OAuthAuthStrategy.LOOPBACK_FALLBACK, "AUTH_CANCELLED", null)
                    is ConnectResult.Failed -> authLogger.log(
                        providerId,
                        OAuthAuthStrategy.LOOPBACK_FALLBACK,
                        "AUTH_FAILED",
                        result.failure::class.simpleName,
                    )
                }
            }
        }
        if (result is ConnectResult.Connected) {
            reload()
        }
        return result
    }

    private suspend fun loopbackConnect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult {
        return when (val result = login.signIn(openBrowser = openBrowser, reauthAccountId = reauth?.accountId)) {
            is SignInResult.Success -> ConnectResult.Connected(toAgentAccount(result.account, AccountStatus.Ready))
            SignInResult.Cancelled -> ConnectResult.Cancelled
            SignInResult.TimedOut -> ConnectResult.Failed(AgentFailure.LoginTimedOut)
            is SignInResult.Failed -> ConnectResult.Failed(result.reason.toAgentFailure())
        }
    }

    override suspend fun disconnect(ref: AccountRef): DisconnectResult {
        if (ref.providerId != providerId) return DisconnectResult.NotConnected
        if (vault.accounts().none { it.id == ref.accountId }) return DisconnectResult.NotConnected
        val result = client.forget(ref.accountId)
        reload()
        return when (result) {
            SignOutResult.Revoked -> DisconnectResult.Disconnected
            is SignOutResult.LocalOnly -> DisconnectResult.LocalOnly
        }
    }

    override suspend fun models(ref: AccountRef): List<AgentModel> {
        if (ref.providerId != providerId) throw ModelsUnavailableException(AgentFailure.Unexpected)
        return try {
            client.models(ref.accountId).map { AgentModel(id = it.slug, name = it.displayName) }
        } catch (failure: CodexException) {
            val mapped = failure.error.toAgentFailure()
            if (mapped == AgentFailure.ReauthRequired) markReauthRequired(ref)
            throw ModelsUnavailableException(mapped)
        }
    }

    override fun send(request: AgentRequest): Flow<AgentEvent> {
        if (request.account.providerId != providerId) {
            return kotlinx.coroutines.flow.flowOf(AgentEvent.Failed(AgentFailure.Unexpected))
        }
        return client.respond(request.account.accountId, codexRequest(request))
            .map { event -> translate(request.account, event) }
            .transformWhile { event ->
                emit(event)
                event !is AgentEvent.Completed && event !is AgentEvent.Failed
            }
    }

    private suspend fun translate(ref: AccountRef, event: CodexEvent): AgentEvent = when (event) {
        is CodexEvent.Started -> AgentEvent.Started
        is CodexEvent.TextDelta -> AgentEvent.Delta(event.text)
        // Conversa sem ferramentas: a chamada não é executada e vira falha.
        is CodexEvent.ToolCall -> AgentEvent.Failed(AgentFailure.Unexpected)
        is CodexEvent.Completed -> AgentEvent.Completed(event.text)
        is CodexEvent.Failed -> {
            val failure = event.error.toAgentFailure()
            if (failure == AgentFailure.ReauthRequired) markReauthRequired(ref)
            AgentEvent.Failed(failure)
        }
    }

    private fun codexRequest(request: AgentRequest): CodexRequest = CodexRequest(
        model = request.model,
        instructions = request.system ?: NEUTRAL_INSTRUCTIONS,
        input = request.history.map { message: AgentMessage ->
            when (message.role) {
                AgentRole.User -> CodexItem.UserText(message.text)
                AgentRole.Assistant -> CodexItem.AssistantText(message.text)
            }
        },
        tools = emptyList(),
        reasoningEffort = request.effort,
    )

    private fun markReauthRequired(ref: AccountRef) {
        _accounts.update { list ->
            list.map { if (it.ref == ref) it.copy(status = AccountStatus.ReauthRequired) else it }
        }
    }

    private fun toAgentAccount(account: CodexAccount, status: AccountStatus): AgentAccount = AgentAccount(
        ref = AccountRef(providerId, account.id),
        displayName = account.displayName ?: account.email ?: "Conta ChatGPT",
        detail = account.email?.takeIf { account.displayName != null },
        capabilities = CAPABILITIES,
        status = status,
    )

    companion object {
        const val PROVIDER_ID = "codex"

        /** Só o que o adaptador entrega: sem Tools e sem Resume. */
        val CAPABILITIES: Set<Capability> = setOf(
            Capability.Login,
            Capability.Improve,
            Capability.Conversation,
            Capability.AttachText,
            Capability.Cancel,
        )

        /** Instrução curta e neutra, usada quando a chamada não traz sistema (conversa). */
        const val NEUTRAL_INSTRUCTIONS = "Responda de forma clara e objetiva, em português quando o usuário escrever em português."
    }
}

/** Tradução um a um de [CodexError] para [AgentFailure]. Uso de limite só expõe link https. */
internal fun CodexError.toAgentFailure(): AgentFailure = when (this) {
    CodexError.NotSignedIn -> AgentFailure.ReauthRequired
    CodexError.ReauthRequired -> AgentFailure.ReauthRequired
    is CodexError.PlanUnavailable -> AgentFailure.Forbidden(message)
    is CodexError.UsageLimit -> AgentFailure.UsageLimit(
        retryAfterSec = retryAfterSec,
        url = settingsUrl.takeIf { it.startsWith("https://") },
    )
    CodexError.ServiceUnavailable -> AgentFailure.ServiceUnavailable
    is CodexError.Network -> if (outcomeUnknown) AgentFailure.OutcomeUnknown else AgentFailure.Offline
    is CodexError.Protocol -> AgentFailure.Unexpected
}
