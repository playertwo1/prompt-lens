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
    val isRefreshingRepos: Boolean = false,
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
    private val _state = MutableStateFlow(restoreInitialState(tokenStorage))
    val state: StateFlow<GitHubAccountState> = _state.asStateFlow()

    private val epochCounter = AtomicLong(0L)
    private val pendingJobs = mutableListOf<Job>()

    fun currentEpoch(): Long = epochCounter.get()

    fun currentToken(): String? {
        val login = _state.value.account?.login ?: return null
        return tokenStorage.loadToken(login)
    }

    fun registerPendingJob(job: Job) {
        synchronized(pendingJobs) {
            pendingJobs.removeAll { !it.isActive }
            pendingJobs.add(job)
        }
    }

    fun unregisterPendingJob(job: Job) {
        synchronized(pendingJobs) {
            pendingJobs.remove(job)
        }
    }

    internal fun pendingJobCount(): Int = synchronized(pendingJobs) { pendingJobs.size }

    fun setConnecting(connecting: Boolean) {
        _state.update { it.copy(isConnecting = connecting, lastError = null, deviceFlowError = null) }
    }

    fun setDeviceCodePrompt(prompt: GitHubDeviceCodePrompt?) {
        _state.update { it.copy(deviceCodePrompt = prompt) }
    }

    fun setRefreshingRepos(refreshing: Boolean) {
        _state.update {
            it.copy(
                isRefreshingRepos = refreshing,
                lastError = if (refreshing) null else it.lastError,
            )
        }
    }

    fun setConnected(
        account: GitHubAccount,
        token: String,
        repos: List<GitHubRepoSummary> = emptyList(),
    ) {
        tokenStorage.saveToken(account.login, token)
        tokenStorage.saveAccount(account)
        _state.update {
            it.copy(
                account = account,
                authorizedRepos = repos,
                deviceCodePrompt = null,
                deviceFlowError = null,
                isConnecting = false,
                isRefreshingRepos = false,
                lastError = null,
            )
        }
    }

    fun updateAuthorizedRepos(repos: List<GitHubRepoSummary>) {
        _state.update { it.copy(authorizedRepos = repos, isRefreshingRepos = false, lastError = null) }
    }

    fun setError(message: String?) {
        _state.update {
            it.copy(
                isConnecting = false,
                isRefreshingRepos = false,
                lastError = message,
                deviceFlowError = null,
            )
        }
    }

    fun setDeviceFlowError(error: GitHubDeviceFlowError, message: String) {
        _state.update {
            it.copy(
                deviceCodePrompt = null,
                deviceFlowError = error,
                isConnecting = false,
                isRefreshingRepos = false,
                lastError = message,
            )
        }
    }

    /**
     * Desconecta a conta GitHub, limpa o token e invalida todas as operações pendentes.
     */
    fun disconnect() {
        val currentLogin = _state.value.account?.login
        if (currentLogin != null) {
            tokenStorage.clearToken(currentLogin)
        }
        tokenStorage.clearAccount()
        tokenStorage.clearAll()

        val newEpoch = epochCounter.incrementAndGet()
        synchronized(pendingJobs) {
            pendingJobs.forEach { it.cancel() }
            pendingJobs.clear()
        }

        _state.value = GitHubAccountState(operationEpoch = newEpoch)
    }

    fun isOperationEpochCurrent(epoch: Long): Boolean = epoch == epochCounter.get()

    fun isEpochValid(epoch: Long): Boolean = epoch == epochCounter.get() && _state.value.isConnected

    private companion object {
        fun restoreInitialState(tokenStorage: GitHubTokenStorage): GitHubAccountState {
            val savedAccount = tokenStorage.loadAccount() ?: return GitHubAccountState()
            val token = tokenStorage.loadToken(savedAccount.login)
            return if (!token.isNullOrBlank()) {
                GitHubAccountState(account = savedAccount)
            } else {
                tokenStorage.clearAccount()
                GitHubAccountState()
            }
        }
    }
}
