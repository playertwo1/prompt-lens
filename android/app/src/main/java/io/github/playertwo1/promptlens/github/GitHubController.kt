package io.github.playertwo1.promptlens.github

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/**
 * Controlador com ciclo de vida do processo para operações do GitHub.
 * Mantém o polling do OAuth Device Flow e publicações ativas mesmo após rotação de tela
 * ou troca para o navegador do sistema.
 */
class GitHubController(
    private val repository: GitHubRepository,
    private val scope: CoroutineScope,
) {
    private val lock = Any()
    private var authJob: Job? = null
    private var refreshReposJob: Job? = null

    val accountState: StateFlow<GitHubAccountState> get() = repository.accountStore.state
    val workspaceState: StateFlow<GitHubWorkspaceState> get() = repository.workspace
    val isDeviceFlowConfigured: Boolean get() = repository.isDeviceFlowConfigured

    init {
        val state = accountState.value
        if (state.isConnected && state.authorizedRepos.isEmpty()) {
            refreshRepositories()
        }
    }

    fun startDeviceFlow() {
        synchronized(lock) {
            if (authJob?.isActive == true) return
            authJob = scope.launch {
                try {
                    repository.signInWithDeviceFlow()
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    // Estado de erro já publicado em accountState.
                }
            }
        }
    }

    fun connectWithPersonalToken(token: String) {
        if (token.isBlank()) return
        synchronized(lock) {
            if (authJob?.isActive == true) return
            authJob = scope.launch {
                try {
                    repository.connectWithPersonalToken(token)
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    // Estado de erro já publicado em accountState.
                }
            }
        }
    }

    fun cancelDeviceFlow() {
        synchronized(lock) {
            authJob?.cancel()
            authJob = null
        }
        repository.cancelDeviceFlow()
    }

    fun disconnect() {
        synchronized(lock) {
            authJob?.cancel()
            authJob = null
            refreshReposJob?.cancel()
            refreshReposJob = null
        }
        repository.disconnect()
    }

    fun refreshRepositories() {
        synchronized(lock) {
            if (!accountState.value.isConnected) return
            if (refreshReposJob?.isActive == true) return
            refreshReposJob = scope.launch {
                try {
                    repository.refreshRepositories()
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    // Estado de erro já publicado em accountState.
                }
            }
        }
    }

    fun selectRepository(repo: GitHubRepoSummary) {
        scope.launch {
            try {
                repository.selectRepository(repo)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Estado de erro já publicado em workspaceState.
            }
        }
    }

    fun approveAndPublishProposal(
        approvedPushHash: String,
        createPrTitle: String? = null,
        createPrBody: String? = null,
        createPrBaseBranch: String? = null,
    ) {
        scope.launch {
            try {
                repository.approveAndPublishProposal(
                    approvedPushHash = approvedPushHash,
                    createPrTitle = createPrTitle,
                    createPrBody = createPrBody,
                    createPrBaseBranch = createPrBaseBranch,
                )
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Estado de erro já publicado em workspaceState.
            }
        }
    }

    fun cancelProposal() {
        repository.cancelProposal()
    }
}
