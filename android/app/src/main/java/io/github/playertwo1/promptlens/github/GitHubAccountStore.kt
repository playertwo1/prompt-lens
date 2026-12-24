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
        return tokenStorage.loadToken((_state.value.account ?: return null).vaultKey)
    }

    /** Token de uma conta conectada antes, ativa ou não. [key] é o [vaultKey] dela. */
    fun tokenFor(key: String): String? = tokenStorage.loadToken(key)

    /** Apaga o token de uma conta. As outras seguem conectadas. */
    fun forget(key: String) {
        if (_state.value.account?.vaultKey == key) {
            endPending { GitHubAccountState(operationEpoch = it) }
            tokenStorage.clearAccount()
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
        tokenStorage.saveToken(account.vaultKey, token)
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
     * Desconecta a conta ativa, limpa o token dela e invalida todas as operações pendentes.
     * Os tokens das outras contas, ligadas a fontes de projetos, ficam.
     */
    fun disconnect() {
        _state.value.account?.let { tokenStorage.clearToken(it.vaultKey) }
        tokenStorage.clearAccount()

        endPending { GitHubAccountState(operationEpoch = it) }
    }

    fun isOperationEpochCurrent(epoch: Long): Boolean = epoch == epochCounter.get()

    fun isEpochValid(epoch: Long): Boolean = epoch == epochCounter.get() && _state.value.isConnected

    private companion object {
        fun restoreInitialState(tokenStorage: GitHubTokenStorage): GitHubAccountState {
            val savedAccount = tokenStorage.loadAccount() ?: return GitHubAccountState()
            val token = tokenStorage.loadToken(savedAccount.vaultKey)
            return if (!token.isNullOrBlank()) {
                GitHubAccountState(account = savedAccount)
            } else {
                tokenStorage.clearAccount()
                GitHubAccountState()
            }
        }
    }
}

/** Chave do token no cofre. O login pode mudar de dono; o id não. */
val GitHubAccount.vaultKey: String get() = id?.let(::gitHubVaultKey) ?: login

fun gitHubVaultKey(id: Any): String = "id:$id"
