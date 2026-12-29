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
    private var selectJob: Job? = null
    private var publishJob: Job? = null
    private var refreshReposJob: Job? = null

    val accountState: StateFlow<GitHubAccountState> get() = repository.accountStore.state
    val workspaceState: StateFlow<GitHubWorkspaceState> get() = repository.workspace
    val customOAuthClientId: StateFlow<String> get() = repository.customOAuthClientId
    val isDeviceFlowConfigured: Boolean get() = repository.isDeviceFlowConfigured

    fun saveCustomOAuthClientId(clientId: String): Boolean = repository.saveCustomOAuthClientId(clientId)

    fun clearCustomOAuthClientId() = repository.clearCustomOAuthClientId()

    init {
        val state = accountState.value
        if (state.isConnected && state.authorizedRepos.isEmpty()) {
            refreshRepositories()
        }
    }

    fun startDeviceFlow() {
        synchronized(lock) {
            if (authJob?.isActive == true) return
            lateinit var launched: Job
            launched = scope.launch {
                try {
                    repository.signInWithDeviceFlow()
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    // Estado de erro já publicado em accountState.
                } finally {
                    synchronized(lock) {
                        if (authJob === launched) authJob = null
                    }
                }
            }
            authJob = launched
        }
    }

    fun connectWithPersonalToken(token: String) {
        if (token.isBlank()) return
        synchronized(lock) {
            if (authJob?.isActive == true) return
            lateinit var launched: Job
            launched = scope.launch {
                try {
                    repository.connectWithPersonalToken(token)
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    // Estado de erro já publicado em accountState.
                } finally {
                    synchronized(lock) {
                        if (authJob === launched) authJob = null
                    }
                }
            }
            authJob = launched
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
            selectJob?.cancel()
            selectJob = null
            publishJob?.cancel()
            publishJob = null
            refreshReposJob?.cancel()
            refreshReposJob = null
        }
        repository.disconnect()
    }

    fun refreshRepositories() {
        synchronized(lock) {
            if (!accountState.value.isConnected) return
            if (refreshReposJob?.isActive == true) return
            lateinit var launched: Job
            launched = scope.launch {
                try {
                    repository.refreshRepositories()
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    // Estado de erro já publicado em accountState.
                } finally {
                    synchronized(lock) {
                        if (refreshReposJob === launched) refreshReposJob = null
                    }
                }
            }
            refreshReposJob = launched
        }
    }

    fun selectRepository(repo: GitHubRepoSummary) {
        synchronized(lock) {
            selectJob?.cancel()
            lateinit var launched: Job
            launched = scope.launch {
                try {
                    repository.selectRepository(repo)
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                    // Estado de erro já publicado em workspaceState.
                } finally {
                    synchronized(lock) {
                        if (selectJob === launched) selectJob = null
                    }
                }
            }
            selectJob = launched
        }
    }

    fun approveAndPublishProposal(
        approvedPushHash: String,
        createPrTitle: String? = null,
        createPrBody: String? = null,
        createPrBaseBranch: String? = null,
    ) {
        synchronized(lock) {
            if (publishJob?.isActive == true) return
            lateinit var launched: Job
            launched = scope.launch {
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
                } finally {
                    synchronized(lock) {
                        if (publishJob === launched) publishJob = null
                    }
                }
            }
            publishJob = launched
        }
    }

    fun cancelProposal() {
        repository.cancelProposal()
    }
}
