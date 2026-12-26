package io.github.playertwo1.promptlens.github

import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.project.ProjectChangeset
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.withContext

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
    val oauthClientId: String = "",
    private val nowMillis: () -> Long = { System.currentTimeMillis() },
    private val delayMillis: suspend (Long) -> Unit = { delay(it) },
) {
    init {
        require(maxConcurrentFetches > 0) { "maxConcurrentFetches must be positive" }
    }

    val isDeviceFlowConfigured: Boolean get() = oauthClientId.isNotBlank()
    private val _workspace = MutableStateFlow(GitHubWorkspaceState())
    val workspace: StateFlow<GitHubWorkspaceState> = _workspace.asStateFlow()

    suspend fun connectWithPersonalToken(token: String): GitHubAccount {
        val trimmed = token.trim()
        require(trimmed.isNotEmpty()) { "Token cannot be empty" }
        val epoch = accountStore.currentEpoch()
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        accountStore.setConnecting(true, expectedEpoch = epoch)
        return try {
            withContext(opJob) {
                val user = api.fetchUser(trimmed).copy(authMethod = GitHubAuthMethod.PERSONAL_ACCESS_TOKEN)
                if (!accountStore.isOperationEpochCurrent(epoch)) {
                    throw CancellationException("GitHub personal token sign-in cancelled")
                }
                val repos = api.fetchRepositories(trimmed)
                if (!accountStore.setConnected(user, trimmed, repos, expectedEpoch = epoch)) {
                    throw CancellationException("GitHub personal token sign-in cancelled")
                }
                user
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            accountStore.setError(
                sanitizeErrorMessage(e.message, "Failed to connect GitHub account", trimmed),
                expectedEpoch = epoch,
            )
            throw e
        } finally {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
        }
    }

    suspend fun startDeviceFlow(clientId: String = oauthClientId): GitHubDeviceCodePrompt {
        val trimmedClientId = clientId.trim()
        if (trimmedClientId.isEmpty()) {
            throw GitHubError.PolicyViolation("GitHub OAuth client ID is not configured")
        }
        val epoch = accountStore.currentEpoch()
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        accountStore.setConnecting(true, expectedEpoch = epoch)
        return try {
            withContext(opJob) {
                val prompt = api.requestDeviceCode(trimmedClientId, GitHubAccountState.DEFAULT_REQUIRED_SCOPES)
                if (!accountStore.isOperationEpochCurrent(epoch)) {
                    throw CancellationException("GitHub device flow cancelled")
                }
                if (!LoginFlow.isAllowedLoginUrl(prompt.verificationUri)) {
                    throw GitHubError.PolicyViolation("GitHub verification URL must use HTTPS")
                }
                if (!accountStore.setDeviceCodePrompt(prompt, expectedEpoch = epoch)) {
                    throw CancellationException("GitHub device flow cancelled")
                }
                prompt
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            accountStore.setError(
                sanitizeErrorMessage(e.message, "Failed to start device flow"),
                expectedEpoch = epoch,
            )
            throw e
        } finally {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
        }
    }

    suspend fun pollDeviceFlowOnce(
        clientId: String = oauthClientId,
        deviceCode: String,
    ): GitHubAccount? {
        val trimmedClientId = clientId.trim()
        if (trimmedClientId.isEmpty()) {
            throw GitHubError.PolicyViolation("GitHub OAuth client ID is not configured")
        }
        val epoch = accountStore.currentEpoch()
        return when (val result = api.pollDeviceAccessToken(trimmedClientId, deviceCode)) {
            is DeviceTokenPollResult.Authorized -> {
                if (!accountStore.isOperationEpochCurrent(epoch)) {
                    throw CancellationException("GitHub device flow cancelled")
                }
                val token = result.accessToken
                val user = api.fetchUser(token).copy(authMethod = GitHubAuthMethod.OAUTH_DEVICE_FLOW)
                val repos = api.fetchRepositories(token)
                if (!accountStore.setConnected(user, token, repos, expectedEpoch = epoch)) {
                    throw CancellationException("GitHub device flow cancelled")
                }
                user
            }
            DeviceTokenPollResult.Pending, is DeviceTokenPollResult.SlowDown -> null
            DeviceTokenPollResult.Expired -> {
                val err = GitHubError.DeviceFlowExpired()
                accountStore.setDeviceFlowError(GitHubDeviceFlowError.EXPIRED, err.message, expectedEpoch = epoch)
                throw err
            }
            DeviceTokenPollResult.Denied -> {
                val err = GitHubError.DeviceFlowDenied()
                accountStore.setDeviceFlowError(GitHubDeviceFlowError.DENIED, err.message, expectedEpoch = epoch)
                throw err
            }
        }
    }

    suspend fun awaitDeviceFlowAuthorization(
        prompt: GitHubDeviceCodePrompt,
        clientId: String = oauthClientId,
    ): GitHubAccount {
        val trimmedClientId = clientId.trim()
        if (trimmedClientId.isEmpty()) {
            throw GitHubError.PolicyViolation("GitHub OAuth client ID is not configured")
        }
        val epoch = accountStore.currentEpoch()
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        val deadlineMillis = nowMillis() + prompt.expiresInSeconds.coerceAtLeast(1) * 1000L
        var intervalSeconds = prompt.intervalSeconds.coerceAtLeast(1)

        return try {
            withContext(opJob) {
                while (true) {
                    currentCoroutineContext().ensureActive()
                    if (!accountStore.isOperationEpochCurrent(epoch)) {
                        throw CancellationException("GitHub device flow cancelled")
                    }
                    if (nowMillis() >= deadlineMillis) {
                        val err = GitHubError.DeviceFlowExpired()
                        accountStore.setDeviceFlowError(
                            GitHubDeviceFlowError.EXPIRED,
                            err.message,
                            expectedEpoch = epoch,
                        )
                        throw err
                    }

                    delayMillis(intervalSeconds * 1000L)

                    currentCoroutineContext().ensureActive()
                    if (!accountStore.isOperationEpochCurrent(epoch)) {
                        throw CancellationException("GitHub device flow cancelled")
                    }
                    if (nowMillis() >= deadlineMillis) {
                        val err = GitHubError.DeviceFlowExpired()
                        accountStore.setDeviceFlowError(
                            GitHubDeviceFlowError.EXPIRED,
                            err.message,
                            expectedEpoch = epoch,
                        )
                        throw err
                    }

                    val result = try {
                        api.pollDeviceAccessToken(trimmedClientId, prompt.deviceCode)
                    } catch (e: GitHubError) {
                        // O Android corta a rede do app enquanto a pessoa está no navegador: tenta até o código expirar.
                        if (!e.isConnectionFailure) throw e
                        continue
                    }
                    when (result) {
                        is DeviceTokenPollResult.Authorized -> {
                            val token = result.accessToken
                            if (!accountStore.isOperationEpochCurrent(epoch)) {
                                throw CancellationException("GitHub device flow cancelled")
                            }
                            val user = try {
                                api.fetchUser(token).copy(authMethod = GitHubAuthMethod.OAUTH_DEVICE_FLOW)
                            } catch (e: CancellationException) {
                                throw e
                            } catch (e: Exception) {
                                accountStore.setDeviceCodePrompt(null, expectedEpoch = epoch)
                                accountStore.setError(
                                    sanitizeErrorMessage(
                                        e.message,
                                        "Failed to finish GitHub sign-in",
                                        prompt.deviceCode,
                                        token,
                                    ),
                                    expectedEpoch = epoch,
                                )
                                throw e
                            }
                            val repos = try {
                                api.fetchRepositories(token)
                            } catch (e: CancellationException) {
                                throw e
                            } catch (e: Exception) {
                                accountStore.setDeviceCodePrompt(null, expectedEpoch = epoch)
                                accountStore.setError(
                                    sanitizeErrorMessage(
                                        e.message,
                                        "Failed to load GitHub repositories",
                                        prompt.deviceCode,
                                        token,
                                    ),
                                    expectedEpoch = epoch,
                                )
                                throw e
                            }
                            if (!accountStore.setConnected(user, token, repos, expectedEpoch = epoch)) {
                                throw CancellationException("GitHub device flow cancelled")
                            }
                            return@withContext user
                        }
                        DeviceTokenPollResult.Pending -> Unit
                        is DeviceTokenPollResult.SlowDown -> {
                            val minNext = intervalSeconds + SLOW_DOWN_INCREMENT_SECONDS
                            intervalSeconds = maxOf(minNext, result.newIntervalSeconds ?: 0)
                        }
                        DeviceTokenPollResult.Expired -> {
                            val err = GitHubError.DeviceFlowExpired()
                            accountStore.setDeviceFlowError(
                                GitHubDeviceFlowError.EXPIRED,
                                err.message,
                                expectedEpoch = epoch,
                            )
                            throw err
                        }
                        DeviceTokenPollResult.Denied -> {
                            val err = GitHubError.DeviceFlowDenied()
                            accountStore.setDeviceFlowError(
                                GitHubDeviceFlowError.DENIED,
                                err.message,
                                expectedEpoch = epoch,
                            )
                            throw err
                        }
                    }
                }
                error("Unreachable")
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: GitHubError.DeviceFlowExpired) {
            throw e
        } catch (e: GitHubError.DeviceFlowDenied) {
            throw e
        } catch (e: Exception) {
            accountStore.setDeviceCodePrompt(null, expectedEpoch = epoch)
            accountStore.setError(
                sanitizeErrorMessage(
                    e.message,
                    "Failed to complete GitHub sign-in",
                    prompt.deviceCode,
                ),
                expectedEpoch = epoch,
            )
            throw e
        } finally {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
        }
    }

    suspend fun signInWithDeviceFlow(
        clientId: String = oauthClientId,
        onPromptReady: (GitHubDeviceCodePrompt) -> Unit = {},
    ): GitHubAccount {
        val prompt = startDeviceFlow(clientId)
        onPromptReady(prompt)
        return awaitDeviceFlowAuthorization(prompt, clientId)
    }

    fun cancelDeviceFlow() = accountStore.cancelPending()

    fun disconnect() {
        accountStore.disconnect {
            _workspace.value = GitHubWorkspaceState()
        }
    }

    suspend fun refreshRepositories(): List<GitHubRepoSummary> {
        val epoch = accountStore.currentEpoch()
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        if (!accountStore.runIfEpochValid(epoch) {
                accountStore.setRefreshingRepos(true, expectedEpoch = epoch)
            }
        ) {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
            throw CancellationException("GitHub repository refresh cancelled")
        }
        return try {
            withContext(opJob) {
                val repos = api.fetchRepositories(token)
                val applied = accountStore.runIfEpochValid(epoch) {
                    accountStore.updateAuthorizedRepos(repos, expectedEpoch = epoch)
                }
                if (!applied) {
                    throw CancellationException("GitHub repository refresh cancelled")
                }
                repos
            }
        } catch (e: CancellationException) {
            accountStore.runIfEpochValid(epoch) {
                accountStore.setRefreshingRepos(false, expectedEpoch = epoch)
            }
            throw e
        } catch (e: Exception) {
            accountStore.runIfEpochValid(epoch) {
                accountStore.setError(
                    sanitizeErrorMessage(e.message, "Failed to load GitHub repositories", token),
                    expectedEpoch = epoch,
                )
            }
            throw e
        } finally {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
        }
    }

    suspend fun selectRepository(repo: GitHubRepoSummary) {
        val epoch = accountStore.currentEpoch()
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        if (!accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(selectedRepo = repo, isLoading = true, lastError = null) }
            }
        ) {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
            throw CancellationException("GitHub repository selection cancelled")
        }
        try {
            val defaultBr = withContext(opJob) {
                val branches = api.fetchBranches(token, repo.owner, repo.name)
                val selected = branches.firstOrNull { it.name == repo.defaultBranch } ?: branches.firstOrNull()
                val applied = accountStore.runIfEpochValid(epoch) {
                    _workspace.update {
                        it.copy(
                            branches = branches,
                            selectedBranch = selected,
                            treeEntries = emptyList(),
                            activeContext = null,
                            pendingProposal = null,
                            publishResult = null,
                            isLoading = false,
                        )
                    }
                }
                if (!applied) {
                    throw CancellationException("GitHub repository selection cancelled")
                }
                selected
            }
            if (defaultBr != null && accountStore.isEpochValid(epoch)) {
                loadBranchTree(repo, defaultBr)
            }
        } catch (e: CancellationException) {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false) }
            }
            throw e
        } catch (e: Exception) {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            }
            throw e
        } finally {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
        }
    }

    suspend fun loadBranchTree(repo: GitHubRepoSummary, branch: GitHubBranch) {
        val epoch = accountStore.currentEpoch()
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        val login = accountStore.state.value.account?.login
            ?: throw GitHubError.AccessRevoked("Not connected")
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        if (!accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(selectedBranch = branch, isLoading = true, lastError = null) }
            }
        ) {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
            throw CancellationException("GitHub branch tree load cancelled")
        }
        try {
            withContext(opJob) {
                val entries = api.fetchTree(token, repo.owner, repo.name, branch.headSha)
                val context = GitHubProjectContext(
                    accountLogin = login,
                    owner = repo.owner,
                    repo = repo.name,
                    defaultBranch = repo.defaultBranch,
                    branch = branch.name,
                    headSha = branch.headSha,
                )
                val applied = accountStore.runIfEpochValid(epoch) {
                    _workspace.update {
                        it.copy(
                            treeEntries = entries,
                            activeContext = context,
                            isLoading = false,
                        )
                    }
                }
                if (!applied) {
                    throw CancellationException("GitHub branch tree load cancelled")
                }
            }
        } catch (e: CancellationException) {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false) }
            }
            throw e
        } catch (e: Exception) {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            }
            throw e
        } finally {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
        }
    }

    /**
     * Baixa apenas os arquivos solicitados para o cache isolado (`filesDir/github_cache/<account>/<owner>_<repo>`).
     */
    suspend fun fetchSelectiveFiles(paths: List<String>): GitHubProjectContext {
        val epoch = accountStore.currentEpoch()
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        val ctx = _workspace.value.activeContext
            ?: throw GitHubError.PolicyViolation("No active GitHub repository context")
        val uniquePaths = paths.distinct()
        if (uniquePaths.isEmpty()) {
            return ctx
        }
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        if (!accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = true, lastError = null) }
            }
        ) {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
            throw GitHubError.AccessRevoked("GitHub account disconnected")
        }
        return try {
            withContext(opJob) {
                val semaphore = Semaphore(maxConcurrentFetches)
                val fetched = coroutineScope {
                    uniquePaths.map { path ->
                        semaphore.acquire()
                        try {
                            async(ioDispatcher) {
                                val content = api.fetchFileContent(token, ctx.owner, ctx.repo, path, ctx.headSha)
                                val written = accountStore.runIfEpochValid(epoch) {
                                    cache.writeFile(ctx.accountLogin, ctx.owner, ctx.repo, path, content)
                                }
                                if (!written) {
                                    throw GitHubError.AccessRevoked("GitHub account disconnected")
                                }
                                path to content
                            }.also { deferred ->
                                deferred.invokeOnCompletion { semaphore.release() }
                            }
                        } catch (e: Throwable) {
                            semaphore.release()
                            throw e
                        }
                    }.awaitAll()
                }
                val downloaded = ctx.cachedFiles.toMutableMap()
                for ((path, content) in fetched) {
                    downloaded[path] = content
                }
                val updated = ctx.copy(cachedFiles = downloaded)
                val applied = accountStore.runIfEpochValid(epoch) {
                    _workspace.update { it.copy(activeContext = updated, isLoading = false) }
                }
                if (!applied) {
                    throw GitHubError.AccessRevoked("GitHub account disconnected")
                }
                updated
            }
        } catch (e: CancellationException) {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false) }
            }
            throw e
        } catch (e: Exception) {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            }
            throw e
        } finally {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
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
        val fileModes = _workspace.value.treeEntries
            .filter { it.type == "blob" }
            .associate { it.path to it.mode }
        val epoch = accountStore.currentEpoch()
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        if (!accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = true, lastError = null) }
            }
        ) {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
            throw GitHubError.AccessRevoked("Operation invalidated because GitHub account disconnected")
        }
        return try {
            withContext(opJob) {
                val result = publishService.publishProposal(
                    proposal = proposal,
                    approvedPushHash = approvedPushHash,
                    operationEpoch = epoch,
                    force = false,
                    createPrTitle = createPrTitle,
                    createPrBody = createPrBody,
                    createPrBaseBranch = createPrBaseBranch,
                    fileModes = fileModes,
                )
                val applied = accountStore.runIfEpochValid(epoch) {
                    _workspace.update {
                        it.copy(
                            publishResult = result,
                            pendingProposal = null,
                            isLoading = false,
                        )
                    }
                }
                if (!applied) {
                    throw GitHubError.AccessRevoked("Operation invalidated because GitHub account disconnected")
                }
                result
            }
        } catch (e: CancellationException) {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false) }
            }
            throw e
        } catch (e: Exception) {
            // Preserva a proposta local em qualquer falha (A8b.5)
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            }
            throw e
        } finally {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
        }
    }

    private fun sanitizeErrorMessage(
        raw: String?,
        fallback: String,
        vararg secrets: String,
    ): String {
        var sanitized = raw?.takeIf { it.isNotBlank() } ?: fallback
        for (secret in secrets) {
            if (secret.isNotEmpty()) {
                sanitized = sanitized.replace(secret, "***")
            }
        }
        return sanitized
    }

    companion object {
        const val DEFAULT_MAX_CONCURRENT_FETCHES = 4
        const val SLOW_DOWN_INCREMENT_SECONDS = 5
    }
}
