package io.github.playertwo1.promptlens.github

import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

data class MultiAccountSnapshot(
    val accounts: Map<String, GitHubAccountState> = emptyMap(),
    val activeLogin: String? = null,
) {
    val activeAccount: GitHubAccountState? get() = activeLogin?.let { accounts[it] }
}

/**
 * Gerenciador de múltiplas contas GitHub isoladas (A8d).
 * Cada conta possui seu próprio token no storage, lista de repositórios e fila de jobs.
 * Desconectar uma conta cancela apenas os jobs dela sem afetar as demais.
 */
class GitHubMultiAccountStore(
    private val tokenStorage: GitHubTokenStorage,
) {
    private val _snapshot = MutableStateFlow(MultiAccountSnapshot())
    val snapshot: StateFlow<MultiAccountSnapshot> = _snapshot.asStateFlow()

    private val epochs = ConcurrentHashMap<String, AtomicLong>()
    private val pendingJobs = ConcurrentHashMap<String, MutableList<Job>>()

    fun addOrUpdateAccount(
        account: GitHubAccount,
        token: String,
        repos: List<GitHubRepoSummary> = emptyList(),
        makeActive: Boolean = true,
    ) {
        tokenStorage.saveToken(account.login, token)
        val epoch = epochs.computeIfAbsent(account.login) { AtomicLong(0L) }.get()
        val state = GitHubAccountState(
            account = account,
            authorizedRepos = repos,
            isConnecting = false,
            operationEpoch = epoch,
        )
        _snapshot.update { current ->
            val updated = current.accounts.toMutableMap()
            updated[account.login] = state
            current.copy(
                accounts = updated,
                activeLogin = if (makeActive || current.activeLogin == null) account.login else current.activeLogin,
            )
        }
    }

    fun switchActiveAccount(login: String) {
        val current = _snapshot.value
        require(current.accounts.containsKey(login)) { "Account '$login' is not connected" }
        _snapshot.update { it.copy(activeLogin = login) }
    }

    fun tokenFor(login: String): String? {
        if (!_snapshot.value.accounts.containsKey(login)) return null
        return tokenStorage.loadToken(login)
    }

    fun activeToken(): String? = _snapshot.value.activeLogin?.let { tokenFor(it) }

    fun registerJob(login: String, job: Job) {
        val list = pendingJobs.computeIfAbsent(login) { mutableListOf() }
        synchronized(list) {
            list.removeAll { !it.isActive }
            list.add(job)
        }
    }

    fun disconnectAccount(login: String) {
        tokenStorage.clearToken(login)
        epochs.computeIfAbsent(login) { AtomicLong(0L) }.incrementAndGet()
        pendingJobs.remove(login)?.let { list ->
            synchronized(list) {
                list.forEach { it.cancel() }
                list.clear()
            }
        }
        _snapshot.update { current ->
            val updated = current.accounts.toMutableMap()
            updated.remove(login)
            val nextActive = if (current.activeLogin == login) updated.keys.firstOrNull() else current.activeLogin
            current.copy(accounts = updated, activeLogin = nextActive)
        }
    }
}

/**
 * Serviço da Central GitHub (A8d): busca de repositórios, issues e branches com proteção.
 */
class GitHubCentralService(
    private val api: GitHubApiClient,
    private val multiAccountStore: GitHubMultiAccountStore,
) {
    fun searchRepositories(login: String, filter: GitHubRepoFilter): List<GitHubRepoSummary> {
        val repos = multiAccountStore.snapshot.value.accounts[login]?.authorizedRepos.orEmpty()
        val q = filter.query.trim().lowercase()
        return repos.filter { repo ->
            val matchesQuery = q.isEmpty() ||
                repo.fullName.lowercase().contains(q) ||
                repo.name.lowercase().contains(q)
            val matchesOwner = filter.owner.isNullOrBlank() ||
                repo.owner.equals(filter.owner, ignoreCase = true)
            val matchesPrivacy = filter.isPrivate == null || repo.isPrivate == filter.isPrivate
            matchesQuery && matchesOwner && matchesPrivacy
        }
    }

    suspend fun listIssues(
        login: String,
        owner: String,
        repo: String,
        state: String = "open",
    ): List<GitHubIssue> {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        return api.listIssues(token, owner, repo, state)
    }

    suspend fun createIssue(
        login: String,
        owner: String,
        repo: String,
        title: String,
        body: String,
        labels: List<String> = emptyList(),
        confirmation: ExplicitConfirmation,
    ): GitHubIssue {
        if (!confirmation.confirmed) {
            throw GitHubError.PolicyViolation("Explicit confirmation is required before creating an issue")
        }
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        val sanitizedTitle = sanitizeExternalText(title).trim()
        val sanitizedBody = sanitizeExternalText(body).trim()
        require(sanitizedTitle.isNotEmpty()) { "Issue title cannot be empty" }
        return api.createIssue(token, owner, repo, sanitizedTitle, sanitizedBody, labels)
    }

    suspend fun createBranch(
        login: String,
        owner: String,
        repo: String,
        newBranchName: String,
        verifiedHeadSha: String,
    ): GitHubBranch {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        val cleanName = newBranchName.trim()
        require(cleanName.isNotEmpty()) { "Branch name cannot be empty" }
        require(verifiedHeadSha.isNotBlank()) { "Verified base SHA is required" }
        api.createBranch(token, owner, repo, cleanName, verifiedHeadSha)
        return GitHubBranch(name = cleanName, headSha = verifiedHeadSha, isProtected = false)
    }

    suspend fun deleteBranch(
        login: String,
        owner: String,
        repo: String,
        branchName: String,
        defaultBranch: String,
        isProtected: Boolean,
        confirmation: ExplicitConfirmation,
    ) {
        if (branchName == defaultBranch) {
            throw GitHubError.ProtectedBranch(branchName)
        }
        if (isProtected) {
            throw GitHubError.ProtectedBranch(branchName)
        }
        if (!confirmation.confirmed) {
            throw GitHubError.PolicyViolation("Explicit confirmation is required before deleting branch '$branchName'")
        }
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        api.deleteBranch(token, owner, repo, branchName)
    }

    companion object {
        private val SECRET_PATTERNS = listOf(
            Regex("""gh[pousr]_[A-Za-z0-9_]{20,}"""),
            Regex("""github_pat_[A-Za-z0-9_]{20,}"""),
            Regex("""Bearer\s+[A-Za-z0-9._\-]{16,}""", RegexOption.IGNORE_CASE),
            Regex("""AKIA[0-9A-Z]{16}"""),
        )

        fun sanitizeExternalText(input: String): String {
            var result = input
            for (pattern in SECRET_PATTERNS) {
                result = result.replace(pattern, "[REDACTED]")
            }
            return result
        }
    }
}
