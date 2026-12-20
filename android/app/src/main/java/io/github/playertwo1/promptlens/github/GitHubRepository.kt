package io.github.playertwo1.promptlens.github

import io.github.playertwo1.promptlens.project.ProjectChangeset
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

data class GitHubWorkspaceState(
    val selectedRepo: GitHubRepoSummary? = null,
    val branches: List<GitHubBranch> = emptyList(),
    val selectedBranch: GitHubBranch? = null,
    val treeEntries: List<GitHubTreeEntry> = emptyList(),
    val activeContext: GitHubProjectContext? = null,
    val pendingProposal: GitHubCommitProposal? = null,
    val publishResult: GitHubPublishResult? = null,
    val isLoading: Boolean = false,
    val lastError: String? = null,
)

/**
 * Coordenador principal da fatia A8b (GitHub pelo celular).
 */
class GitHubRepository(
    val accountStore: GitHubAccountStore,
    val api: GitHubApiClient,
    val cache: GitHubProjectCache,
    val publishService: GitHubPublishService = GitHubPublishService(api, accountStore),
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val maxConcurrentFetches: Int = DEFAULT_MAX_CONCURRENT_FETCHES,
) {
    init {
        require(maxConcurrentFetches > 0) { "maxConcurrentFetches must be positive" }
    }
    private val _workspace = MutableStateFlow(GitHubWorkspaceState())
    val workspace: StateFlow<GitHubWorkspaceState> = _workspace.asStateFlow()

    suspend fun connectWithPersonalToken(token: String): GitHubAccount {
        val trimmed = token.trim()
        require(trimmed.isNotEmpty()) { "Token cannot be empty" }
        accountStore.setConnecting(true)
        return try {
            val user = api.fetchUser(trimmed).copy(authMethod = GitHubAuthMethod.PERSONAL_ACCESS_TOKEN)
            val repos = api.fetchRepositories(trimmed)
            accountStore.setConnected(user, trimmed, repos)
            user
        } catch (e: Exception) {
            accountStore.setError(e.message ?: "Failed to connect GitHub account")
            throw e
        }
    }

    suspend fun startDeviceFlow(clientId: String): GitHubDeviceCodePrompt {
        accountStore.setConnecting(true)
        return try {
            val prompt = api.requestDeviceCode(clientId, GitHubAccountState.DEFAULT_REQUIRED_SCOPES)
            accountStore.setDeviceCodePrompt(prompt)
            prompt
        } catch (e: Exception) {
            accountStore.setError(e.message ?: "Failed to start device flow")
            throw e
        }
    }

    suspend fun pollDeviceFlowOnce(clientId: String, deviceCode: String): GitHubAccount? {
        val token = api.pollDeviceAccessToken(clientId, deviceCode) ?: return null
        val user = api.fetchUser(token).copy(authMethod = GitHubAuthMethod.OAUTH_DEVICE_FLOW)
        val repos = api.fetchRepositories(token)
        accountStore.setConnected(user, token, repos)
        return user
    }

    fun disconnect() {
        accountStore.disconnect()
        _workspace.value = GitHubWorkspaceState()
    }

    suspend fun selectRepository(repo: GitHubRepoSummary) {
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        _workspace.update { it.copy(selectedRepo = repo, isLoading = true, lastError = null) }
        try {
            val branches = api.fetchBranches(token, repo.owner, repo.name)
            val defaultBr = branches.firstOrNull { it.name == repo.defaultBranch } ?: branches.firstOrNull()
            _workspace.update {
                it.copy(
                    branches = branches,
                    selectedBranch = defaultBr,
                    treeEntries = emptyList(),
                    activeContext = null,
                    pendingProposal = null,
                    publishResult = null,
                    isLoading = false,
                )
            }
            if (defaultBr != null) {
                loadBranchTree(repo, defaultBr)
            }
        } catch (e: Exception) {
            _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            throw e
        }
    }

    suspend fun loadBranchTree(repo: GitHubRepoSummary, branch: GitHubBranch) {
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        val login = accountStore.state.value.account?.login
            ?: throw GitHubError.AccessRevoked("Not connected")
        _workspace.update { it.copy(selectedBranch = branch, isLoading = true, lastError = null) }
        try {
            val entries = api.fetchTree(token, repo.owner, repo.name, branch.headSha)
            val context = GitHubProjectContext(
                accountLogin = login,
                owner = repo.owner,
                repo = repo.name,
                defaultBranch = repo.defaultBranch,
                branch = branch.name,
                headSha = branch.headSha,
            )
            _workspace.update {
                it.copy(
                    treeEntries = entries,
                    activeContext = context,
                    isLoading = false,
                )
            }
        } catch (e: Exception) {
            _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            throw e
        }
    }

    /**
     * Baixa apenas os arquivos solicitados para o cache isolado (`filesDir/github_cache/<account>/<owner>_<repo>`).
     */
    suspend fun fetchSelectiveFiles(paths: List<String>): GitHubProjectContext {
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        val epoch = accountStore.currentEpoch()
        val ctx = _workspace.value.activeContext
            ?: throw GitHubError.PolicyViolation("No active GitHub repository context")
        val uniquePaths = paths.distinct()
        if (uniquePaths.isEmpty()) {
            return ctx
        }
        _workspace.update { it.copy(isLoading = true, lastError = null) }
        return try {
            val semaphore = Semaphore(maxConcurrentFetches)
            val fetched = coroutineScope {
                uniquePaths.map { path ->
                    async(ioDispatcher) {
                        semaphore.withPermit {
                            val content = api.fetchFileContent(token, ctx.owner, ctx.repo, path, ctx.headSha)
                            if (!accountStore.isEpochValid(epoch)) {
                                throw GitHubError.AccessRevoked("GitHub account disconnected")
                            }
                            cache.writeFile(ctx.accountLogin, ctx.owner, ctx.repo, path, content)
                            path to content
                        }
                    }
                }.awaitAll()
            }
            if (!accountStore.isEpochValid(epoch)) {
                throw GitHubError.AccessRevoked("GitHub account disconnected")
            }
            val downloaded = ctx.cachedFiles.toMutableMap()
            for ((path, content) in fetched) {
                downloaded[path] = content
            }
            val updated = ctx.copy(cachedFiles = downloaded)
            _workspace.update { it.copy(activeContext = updated, isLoading = false) }
            updated
        } catch (e: CancellationException) {
            _workspace.update { it.copy(isLoading = false) }
            throw e
        } catch (e: Exception) {
            if (accountStore.isEpochValid(epoch)) {
                _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            } else {
                _workspace.update { it.copy(isLoading = false) }
            }
            throw e
        }
    }

    fun prepareCommitProposal(
        changeset: ProjectChangeset,
        workingBranch: String,
        commitMessage: String,
    ): GitHubCommitProposal {
        val ctx = _workspace.value.activeContext
            ?: throw GitHubError.PolicyViolation("No active GitHub repository context")
        val proposal = publishService.prepareProposal(ctx, changeset, workingBranch, commitMessage)
        _workspace.update { it.copy(pendingProposal = proposal, publishResult = null, lastError = null) }
        return proposal
    }

    fun cancelProposal() {
        _workspace.update { it.copy(pendingProposal = null, lastError = null) }
    }

    suspend fun approveAndPublishProposal(
        approvedPushHash: String,
        createPrTitle: String? = null,
        createPrBody: String? = null,
        createPrBaseBranch: String? = null,
    ): GitHubPublishResult {
        val proposal = _workspace.value.pendingProposal
            ?: throw GitHubError.PolicyViolation("No pending commit proposal")
        val epoch = accountStore.currentEpoch()
        _workspace.update { it.copy(isLoading = true, lastError = null) }
        return try {
            val result = publishService.publishProposal(
                proposal = proposal,
                approvedPushHash = approvedPushHash,
                operationEpoch = epoch,
                force = false,
                createPrTitle = createPrTitle,
                createPrBody = createPrBody,
                createPrBaseBranch = createPrBaseBranch,
            )
            _workspace.update {
                it.copy(
                    publishResult = result,
                    pendingProposal = null,
                    isLoading = false,
                )
            }
            result
        } catch (e: Exception) {
            // Preserva a proposta local em qualquer falha (A8b.5)
            _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            throw e
        }
    }

    companion object {
        const val DEFAULT_MAX_CONCURRENT_FETCHES = 4
    }
}
