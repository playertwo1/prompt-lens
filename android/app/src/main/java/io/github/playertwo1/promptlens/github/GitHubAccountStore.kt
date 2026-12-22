package io.github.playertwo1.promptlens.github

import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

data class GitHubAccountState(
    val account: GitHubAccount? = null,
    val authorizedRepos: List<GitHubRepoSummary> = emptyList(),
    val requiredScopes: List<String> = DEFAULT_REQUIRED_SCOPES,
    val deviceCodePrompt: GitHubDeviceCodePrompt? = null,
    val deviceFlowError: GitHubDeviceFlowError? = null,
    val isConnecting: Boolean = false,
    val lastError: String? = null,
    val operationEpoch: Long = 0L,
) {
    val isConnected: Boolean get() = account != null

    companion object {
        val DEFAULT_REQUIRED_SCOPES = listOf("repo", "read:user")
    }
}

/**
 * Gerencia a conta GitHub separadamente das contas de provedores de IA.
 * Ao desconectar, remove o token do Keystore e invalida todas as operações pendentes.
 */
class GitHubAccountStore(
    private val tokenStorage: GitHubTokenStorage,
) {
    private val _state = MutableStateFlow(GitHubAccountState())
    val state: StateFlow<GitHubAccountState> = _state.asStateFlow()

    private val epochCounter = AtomicLong(0L)
    private val pendingJobs = mutableListOf<Job>()

    fun currentEpoch(): Long = epochCounter.get()

    fun currentToken(): String? {
        return tokenStorage.loadToken((_state.value.account ?: return null).vaultKey)
    }

    /** Token de uma conta conectada antes, ativa ou não. [key] é o [vaultKey] dela. */
    fun tokenFor(key: String): String? = tokenStorage.loadToken(key)

    /** Apaga o token de uma conta. As outras seguem conectadas. */
    fun forget(key: String) {
        if (_state.value.account?.vaultKey == key) {
            endPending { GitHubAccountState(operationEpoch = it) }
        }
        tokenStorage.clearToken(key)
    }

    /** Desiste do login em andamento e ignora a resposta tardia dele, sem tocar nas contas conectadas. */
    fun cancelPending() = endPending { epoch ->
        _state.value.copy(
            deviceCodePrompt = null,
            deviceFlowError = null,
            isConnecting = false,
            lastError = null,
            operationEpoch = epoch,
        )
    }

    private fun endPending(next: (Long) -> GitHubAccountState) {
        val epoch = epochCounter.incrementAndGet()
        synchronized(pendingJobs) {
            pendingJobs.forEach { it.cancel() }
            pendingJobs.clear()
        }
        _state.value = next(epoch)
    }

    fun registerPendingJob(job: Job) {
        synchronized(pendingJobs) {
            pendingJobs.removeAll { !it.isActive }
            pendingJobs.add(job)
        }
    }

    fun setConnecting(connecting: Boolean) {
        _state.update { it.copy(isConnecting = connecting, lastError = null, deviceFlowError = null) }
    }

    fun setDeviceCodePrompt(prompt: GitHubDeviceCodePrompt?) {
        _state.update { it.copy(deviceCodePrompt = prompt) }
    }

    fun setConnected(
        account: GitHubAccount,
        token: String,
        repos: List<GitHubRepoSummary> = emptyList(),
    ) {
        tokenStorage.saveToken(account.vaultKey, token)
        _state.update {
            it.copy(
                account = account,
                authorizedRepos = repos,
                deviceCodePrompt = null,
                deviceFlowError = null,
                isConnecting = false,
                lastError = null,
            )
        }
    }

    fun updateAuthorizedRepos(repos: List<GitHubRepoSummary>) {
        _state.update { it.copy(authorizedRepos = repos) }
    }

    fun setError(message: String?) {
        _state.update { it.copy(isConnecting = false, lastError = message, deviceFlowError = null) }
    }

    fun setDeviceFlowError(error: GitHubDeviceFlowError, message: String) {
        _state.update {
            it.copy(
                deviceCodePrompt = null,
                deviceFlowError = error,
                isConnecting = false,
                lastError = message,
            )
        }
    }

    /**
     * Desconecta a conta GitHub, limpa o token e invalida todas as operações pendentes.
     */
    fun disconnect() {
        _state.value.account?.let { tokenStorage.clearToken(it.vaultKey) }
        tokenStorage.clearAll()

        endPending { GitHubAccountState(operationEpoch = it) }
    }

    fun isOperationEpochCurrent(epoch: Long): Boolean = epoch == epochCounter.get()

    fun isEpochValid(epoch: Long): Boolean = epoch == epochCounter.get() && _state.value.isConnected
}

/** Chave do token no cofre. O login pode mudar de dono; o id não. */
val GitHubAccount.vaultKey: String get() = id?.let(::gitHubVaultKey) ?: login

fun gitHubVaultKey(id: Any): String = "id:$id"
