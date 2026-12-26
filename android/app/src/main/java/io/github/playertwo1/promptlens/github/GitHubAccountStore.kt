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

    private val stateLock = Any()
    private val epochCounter = AtomicLong(0L)
    private val pendingJobs = mutableListOf<Job>()

    fun currentEpoch(): Long = epochCounter.get()

    fun currentToken(): String? = synchronized(stateLock) {
        tokenStorage.loadToken((_state.value.account ?: return null).vaultKey)
    }

    /** Token de uma conta conectada antes, ativa ou não. [key] é o [vaultKey] dela. */
    fun tokenFor(key: String): String? = synchronized(stateLock) {
        tokenStorage.loadToken(key)
    }

    /** Apaga o token de uma conta. As outras seguem conectadas. */
    fun forget(key: String) {
        synchronized(stateLock) {
            if (_state.value.account?.vaultKey == key) {
                val epoch = epochCounter.incrementAndGet()
                cancelPendingJobsLocked()
                tokenStorage.clearAccount()
                _state.value = GitHubAccountState(operationEpoch = epoch)
            }
            tokenStorage.clearToken(key)
        }
    }

    /** Desiste do login em andamento e ignora a resposta tardia dele, sem tocar nas contas conectadas. */
    fun cancelPending() {
        synchronized(stateLock) {
            val epoch = epochCounter.incrementAndGet()
            cancelPendingJobsLocked()
            _state.value = _state.value.copy(
                deviceCodePrompt = null,
                deviceFlowError = null,
                isConnecting = false,
                lastError = null,
                operationEpoch = epoch,
            )
        }
    }

    private fun cancelPendingJobsLocked() {
        pendingJobs.forEach { it.cancel() }
        pendingJobs.clear()
    }

    fun registerPendingJob(job: Job, expectedEpoch: Long? = null): Boolean = synchronized(stateLock) {
        if (expectedEpoch != null && expectedEpoch != epochCounter.get()) {
            job.cancel()
            return false
        }
        pendingJobs.removeAll { !it.isActive }
        pendingJobs.add(job)
        true
    }

    fun unregisterPendingJob(job: Job) {
        synchronized(stateLock) {
            pendingJobs.remove(job)
        }
    }

    internal fun pendingJobCount(): Int = synchronized(stateLock) { pendingJobs.size }

    fun setConnecting(connecting: Boolean, expectedEpoch: Long? = null): Boolean = synchronized(stateLock) {
        if (expectedEpoch != null && expectedEpoch != epochCounter.get()) return false
        _state.update { it.copy(isConnecting = connecting, lastError = null, deviceFlowError = null) }
        true
    }

    fun setDeviceCodePrompt(prompt: GitHubDeviceCodePrompt?, expectedEpoch: Long? = null): Boolean = synchronized(stateLock) {
        if (expectedEpoch != null && expectedEpoch != epochCounter.get()) return false
        _state.update { it.copy(deviceCodePrompt = prompt) }
        true
    }

    fun setRefreshingRepos(refreshing: Boolean, expectedEpoch: Long? = null): Boolean = synchronized(stateLock) {
        if (expectedEpoch != null && expectedEpoch != epochCounter.get()) return false
        _state.update {
            it.copy(
                isRefreshingRepos = refreshing,
                lastError = if (refreshing) null else it.lastError,
            )
        }
        true
    }

    fun setConnected(
        account: GitHubAccount,
        token: String,
        repos: List<GitHubRepoSummary> = emptyList(),
        expectedEpoch: Long? = null,
    ): Boolean = synchronized(stateLock) {
        if (expectedEpoch != null && expectedEpoch != epochCounter.get()) return false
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
        true
    }

    fun updateAuthorizedRepos(
        repos: List<GitHubRepoSummary>,
        expectedEpoch: Long? = null,
    ): Boolean = synchronized(stateLock) {
        if (expectedEpoch != null && expectedEpoch != epochCounter.get()) return false
        _state.update { it.copy(authorizedRepos = repos, isRefreshingRepos = false, lastError = null) }
        true
    }

    fun setError(message: String?, expectedEpoch: Long? = null): Boolean = synchronized(stateLock) {
        if (expectedEpoch != null && expectedEpoch != epochCounter.get()) return false
        _state.update {
            it.copy(
                isConnecting = false,
                isRefreshingRepos = false,
                lastError = message,
                deviceFlowError = null,
            )
        }
        true
    }

    fun setDeviceFlowError(
        error: GitHubDeviceFlowError,
        message: String,
        expectedEpoch: Long? = null,
    ): Boolean = synchronized(stateLock) {
        if (expectedEpoch != null && expectedEpoch != epochCounter.get()) return false
        _state.update {
            it.copy(
                deviceCodePrompt = null,
                deviceFlowError = error,
                isConnecting = false,
                isRefreshingRepos = false,
                lastError = message,
            )
        }
        true
    }

    /**
     * Desconecta a conta ativa, limpa o token dela e invalida todas as operações pendentes.
     * Os tokens das outras contas, ligadas a fontes de projetos, ficam.
     */
    fun disconnect(onDisconnected: () -> Unit = {}) {
        synchronized(stateLock) {
            val epoch = epochCounter.incrementAndGet()
            cancelPendingJobsLocked()
            _state.value.account?.let { tokenStorage.clearToken(it.vaultKey) }
            tokenStorage.clearAccount()
            _state.value = GitHubAccountState(operationEpoch = epoch)
            onDisconnected()
        }
    }

    fun isOperationEpochCurrent(epoch: Long): Boolean = synchronized(stateLock) {
        epoch == epochCounter.get()
    }

    fun isEpochValid(epoch: Long): Boolean = synchronized(stateLock) {
        epoch == epochCounter.get() && _state.value.isConnected
    }

    fun runIfEpochValid(epoch: Long, block: () -> Unit): Boolean = synchronized(stateLock) {
        if (epoch != epochCounter.get() || !_state.value.isConnected) return false
        block()
        true
    }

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
