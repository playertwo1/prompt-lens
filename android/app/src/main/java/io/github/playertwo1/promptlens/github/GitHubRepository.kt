package io.github.playertwo1.promptlens.github

import io.github.playertwo1.promptlens.agent.LoginFlow
import io.github.playertwo1.promptlens.project.ProjectChangeset
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableJob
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
    private val oauthClientIdStore: GitHubOAuthClientIdStore = InMemoryGitHubOAuthClientIdStore(),
) {
    init {
        require(maxConcurrentFetches > 0) { "maxConcurrentFetches must be positive" }
    }

    private val _customOAuthClientId = MutableStateFlow(
        normalizeOAuthClientId(oauthClientIdStore.load()).takeIf(::isValidOAuthClientId).orEmpty(),
    )
    val customOAuthClientId: StateFlow<String> = _customOAuthClientId.asStateFlow()

    val effectiveOAuthClientId: String
        get() = resolveOAuthClientId(_customOAuthClientId.value, oauthClientId)

    val isDeviceFlowConfigured: Boolean get() = effectiveOAuthClientId.isNotEmpty()

    /**
     * Salva um Client ID OAuth personalizado para o Device Flow.
     * Valor vazio limpa a configuração personalizada e volta ao BuildConfig.
     * Retorna falso se contiver espaços internos.
     */
    fun saveCustomOAuthClientId(rawClientId: String): Boolean {
        val normalized = normalizeOAuthClientId(rawClientId)
        if (normalized.isEmpty()) {
            clearCustomOAuthClientId()
            return true
        }
        if (!isValidOAuthClientId(normalized)) return false
        oauthClientIdStore.save(normalized)
        _customOAuthClientId.value = normalized
        return true
    }

    fun clearCustomOAuthClientId() {
        oauthClientIdStore.clear()
        _customOAuthClientId.value = ""
    }

    private val _workspace = MutableStateFlow(GitHubWorkspaceState())
    val workspace: StateFlow<GitHubWorkspaceState> = _workspace.asStateFlow()

    suspend fun connectWithPersonalToken(token: String): GitHubAccount {
        val trimmed = token.trim()
        require(trimmed.isNotEmpty()) { "Token cannot be empty" }
        val epoch = accountStore.currentEpoch()
        return runWithPendingJob(
            epoch = epoch,
            beforeStart = {
                accountStore.setConnecting(true, expectedEpoch = epoch)
                true
            },
            onError = { e ->
                accountStore.setError(
                    sanitizeErrorMessage(e.message, "Failed to connect GitHub account", trimmed),
                    expectedEpoch = epoch,
                )
            },
        ) {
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
    }

    suspend fun startDeviceFlow(clientId: String = oauthClientId): GitHubDeviceCodePrompt {
        val trimmedClientId = (if (clientId == oauthClientId) effectiveOAuthClientId else clientId).trim()
        if (trimmedClientId.isEmpty()) {
            throw GitHubError.PolicyViolation("GitHub OAuth client ID is not configured")
        }
        val epoch = accountStore.currentEpoch()
        return runWithPendingJob(
            epoch = epoch,
            beforeStart = {
                accountStore.setConnecting(true, expectedEpoch = epoch)
                true
            },
            onError = { e ->
                accountStore.setError(
                    sanitizeErrorMessage(e.message, "Failed to start device flow"),
                    expectedEpoch = epoch,
                )
            },
        ) {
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
    }

    suspend fun awaitDeviceFlowAuthorization(
        prompt: GitHubDeviceCodePrompt,
        clientId: String = oauthClientId,
    ): GitHubAccount {
        val trimmedClientId = (if (clientId == oauthClientId) effectiveOAuthClientId else clientId).trim()
        if (trimmedClientId.isEmpty()) {
            throw GitHubError.PolicyViolation("GitHub OAuth client ID is not configured")
        }
        val epoch = accountStore.currentEpoch()
        val deadlineMillis = nowMillis() + prompt.expiresInSeconds.coerceAtLeast(1) * 1000L
        var intervalSeconds = prompt.intervalSeconds.coerceAtLeast(1)

        return runWithPendingJob(
            epoch = epoch,
            onError = { e ->
                if (e !is GitHubError.DeviceFlowExpired && e !is GitHubError.DeviceFlowDenied) {
                    accountStore.setDeviceCodePrompt(null, expectedEpoch = epoch)
                    accountStore.setError(
                        sanitizeErrorMessage(
                            e.message,
                            "Failed to complete GitHub sign-in",
                            prompt.deviceCode,
                        ),
                        expectedEpoch = epoch,
                    )
                }
            },
        ) {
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
                        return@runWithPendingJob user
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
    }

    suspend fun signInWithDeviceFlow(
        clientId: String = oauthClientId,
        onPromptReady: (GitHubDeviceCodePrompt) -> Unit = {},
    ): GitHubAccount {
        val resolvedClientId = if (clientId == oauthClientId) effectiveOAuthClientId else clientId
        val prompt = startDeviceFlow(resolvedClientId)
        onPromptReady(prompt)
        return awaitDeviceFlowAuthorization(prompt, resolvedClientId)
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
        return runWithPendingJob(
            epoch = epoch,
            beforeStart = {
                accountStore.runIfEpochValid(epoch) {
                    accountStore.setRefreshingRepos(true, expectedEpoch = epoch)
                }
            },
            onStaleStart = { CancellationException("GitHub repository refresh cancelled") },
            onCancel = {
                accountStore.runIfEpochValid(epoch) {
                    accountStore.setRefreshingRepos(false, expectedEpoch = epoch)
                }
            },
            onError = { e ->
                accountStore.runIfEpochValid(epoch) {
                    accountStore.setError(
                        sanitizeErrorMessage(e.message, "Failed to load GitHub repositories", token),
                        expectedEpoch = epoch,
                    )
                }
            },
        ) {
            val repos = api.fetchRepositories(token)
            val applied = accountStore.runIfEpochValid(epoch) {
                accountStore.updateAuthorizedRepos(repos, expectedEpoch = epoch)
            }
            if (!applied) {
                throw CancellationException("GitHub repository refresh cancelled")
            }
            repos
        }
    }

    suspend fun selectRepository(repo: GitHubRepoSummary) {
        val epoch = accountStore.currentEpoch()
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        val defaultBr = runWorkspaceOperation(
            epoch = epoch,
            onStart = { it.copy(selectedRepo = repo, isLoading = true, lastError = null) },
            onStaleStart = { CancellationException("GitHub repository selection cancelled") },
        ) {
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
    }

    suspend fun loadBranchTree(repo: GitHubRepoSummary, branch: GitHubBranch) {
        val epoch = accountStore.currentEpoch()
        val token = accountStore.currentToken() ?: throw GitHubError.AccessRevoked("Not connected")
        val login = accountStore.state.value.account?.login
            ?: throw GitHubError.AccessRevoked("Not connected")
        runWorkspaceOperation(
            epoch = epoch,
            onStart = { it.copy(selectedBranch = branch, isLoading = true, lastError = null) },
            onStaleStart = { CancellationException("GitHub branch tree load cancelled") },
        ) {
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
        return runWorkspaceOperation(
            epoch = epoch,
            onStaleStart = { GitHubError.AccessRevoked("GitHub account disconnected") },
        ) {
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
        // Preserva a proposta local em qualquer falha (A8b.5)
        return runWorkspaceOperation(
            epoch = epoch,
            onStaleStart = { GitHubError.AccessRevoked("Operation invalidated because GitHub account disconnected") },
        ) {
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
    }

    private suspend fun <T> runWithPendingJob(
        epoch: Long,
        beforeStart: () -> Boolean = { true },
        onStaleStart: () -> Throwable = { CancellationException("GitHub operation cancelled") },
        onCancel: ((CancellationException) -> Unit)? = null,
        onError: ((Exception) -> Unit)? = null,
        block: suspend () -> T,
    ): T {
        val opJob = Job(currentCoroutineContext()[Job])
        accountStore.registerPendingJob(opJob, expectedEpoch = epoch)
        if (!beforeStart()) {
            accountStore.unregisterPendingJob(opJob)
            opJob.complete()
            throw onStaleStart()
        }
        return executeRegisteredPendingJob(opJob, onCancel, onError, block)
    }

    private suspend fun <T> executeRegisteredPendingJob(
        opJob: CompletableJob,
        onCancel: ((CancellationException) -> Unit)?,
        onError: ((Exception) -> Unit)?,
        block: suspend () -> T,
    ): T = try {
        withContext(opJob) { block() }
    } catch (e: CancellationException) {
        onCancel?.invoke(e)
        throw e
    } catch (e: Exception) {
        onError?.invoke(e)
        throw e
    } finally {
        accountStore.unregisterPendingJob(opJob)
        opJob.complete()
    }

    private suspend fun <T> runWorkspaceOperation(
        epoch: Long,
        onStart: (GitHubWorkspaceState) -> GitHubWorkspaceState = { it.copy(isLoading = true, lastError = null) },
        onStaleStart: () -> Throwable,
        block: suspend () -> T,
    ): T = runWithPendingJob(
        epoch = epoch,
        beforeStart = {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update(onStart)
            }
        },
        onStaleStart = onStaleStart,
        onCancel = {
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false) }
            }
        },
        onError = { e ->
            accountStore.runIfEpochValid(epoch) {
                _workspace.update { it.copy(isLoading = false, lastError = e.message) }
            }
        },
        block = block,
    )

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
