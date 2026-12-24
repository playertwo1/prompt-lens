package io.github.playertwo1.promptlens.github

/**
 * Conta GitHub autenticada, completamente separada das contas de provedores de IA.
 */
data class GitHubAccount(
    val login: String,
    val name: String? = null,
    val avatarUrl: String? = null,
    val scopes: List<String> = emptyList(),
    val authMethod: GitHubAuthMethod = GitHubAuthMethod.PERSONAL_ACCESS_TOKEN,
    /** Identificador estável: o login pode mudar. */
    val id: Long? = null,
)

enum class GitHubAuthMethod {
    OAUTH_DEVICE_FLOW,
    PERSONAL_ACCESS_TOKEN,
}

data class GitHubDeviceCodePrompt(
    val deviceCode: String,
    val userCode: String,
    val verificationUri: String,
    val expiresInSeconds: Int,
    val intervalSeconds: Int,
) {
    override fun toString(): String =
        "GitHubDeviceCodePrompt(deviceCode=***, userCode=$userCode, verificationUri=$verificationUri, " +
            "expiresInSeconds=$expiresInSeconds, intervalSeconds=$intervalSeconds)"
}

sealed class DeviceTokenPollResult {
    data class Authorized(val accessToken: String) : DeviceTokenPollResult() {
        override fun toString(): String = "Authorized(accessToken=***)"
    }

    data object Pending : DeviceTokenPollResult()
    data class SlowDown(val newIntervalSeconds: Int? = null) : DeviceTokenPollResult()
    data object Expired : DeviceTokenPollResult()
    data object Denied : DeviceTokenPollResult()
}

enum class GitHubDeviceFlowError {
    EXPIRED,
    DENIED,
}

data class GitHubRepoSummary(
    val id: Long,
    val owner: String,
    val name: String,
    val fullName: String,
    val defaultBranch: String,
    val isPrivate: Boolean,
    val permissions: List<String> = emptyList(),
)

data class GitHubBranch(
    val name: String,
    val headSha: String,
    val isProtected: Boolean = false,
)

data class GitHubTreeEntry(
    val path: String,
    val type: String, // "blob" or "tree"
    val sha: String,
    val size: Long = 0L,
    val mode: String = "100644",
)

data class GitHubTreeInput(
    val path: String,
    val mode: String = "100644",
    val type: String = "blob",
    val content: String? = null,
    val sha: String? = null,
)

data class GitHubProjectContext(
    val accountLogin: String,
    val owner: String,
    val repo: String,
    val defaultBranch: String,
    val branch: String,
    val headSha: String,
    val cachedFiles: Map<String, String> = emptyMap(),
) {
    val fullName: String get() = "$owner/$repo"
    val shortSha: String get() = headSha.take(7)

    fun originLabel(): String = "$fullName · $branch · $shortSha"
}

data class GitHubPullRequest(
    val number: Int,
    val title: String,
    val body: String,
    val headBranch: String,
    val baseBranch: String,
    val htmlUrl: String,
    val state: String,
)

sealed class GitHubError(override val message: String) : Exception(message) {
    data class AccessRevoked(val detail: String) : GitHubError("GitHub access revoked or unauthorized: $detail")
    data class RateLimited(val retryAfterSeconds: Long?) : GitHubError("GitHub API rate limit exceeded")
    data class ProtectedBranch(val branch: String) : GitHubError("Branch '$branch' is protected")
    data class Divergence(val expectedSha: String, val actualSha: String?) :
        GitHubError("Remote branch diverged (expected $expectedSha, actual ${actualSha ?: "unknown"})")
    data class PolicyViolation(val detail: String) : GitHubError(detail)
    data class NetworkTimeout(val detail: String) : GitHubError("Network timeout or connection error: $detail")
    data class ApiFailure(val statusCode: Int, val detail: String) :
        GitHubError("GitHub API error ($statusCode): $detail")
    class DeviceFlowExpired : GitHubError("GitHub device authorization code expired. Please sign in again.")
    class DeviceFlowDenied : GitHubError("GitHub authorization was denied. Please try again.")

    /** O pedido não teve resposta do GitHub: sem rede (status 0) ou tempo esgotado. */
    val isConnectionFailure: Boolean
        get() = this is NetworkTimeout || (this is ApiFailure && statusCode == 0)
}

/**
 * Confirmação explícita exigida antes de qualquer efeito externo sensível.
 */
data class ExplicitConfirmation(
    val confirmed: Boolean,
    val boundSha: String? = null,
    val reason: String? = null,
)

// --- A8d: Contas, repositórios, issues e branches ---

data class GitHubRepoFilter(
    val query: String = "",
    val owner: String? = null,
    val isPrivate: Boolean? = null,
    val includeArchived: Boolean = false,
)

data class GitHubIssue(
    val number: Int,
    val title: String,
    val body: String,
    val state: String,
    val htmlUrl: String,
    val authorLogin: String,
    val labels: List<String> = emptyList(),
    val assignees: List<String> = emptyList(),
    val isPullRequest: Boolean = false,
)

// --- A8f: Actions, notificações e acompanhamento ---

data class GitHubWorkflowRun(
    val id: Long,
    val name: String,
    val headBranch: String,
    val headSha: String,
    val status: String, // queued, in_progress, completed
    val conclusion: String?, // success, failure, cancelled, skipped, timed_out, null
    val htmlUrl: String,
    val runAttempt: Int = 1,
)

data class GitHubCheckSuite(
    val id: Long,
    val appName: String,
    val headBranch: String?,
    val headSha: String,
    val status: String,
    val conclusion: String?,
)

data class GitHubNotification(
    val id: String,
    val repoFullName: String,
    val subjectTitle: String,
    val subjectType: String,
    val reason: String,
    val unread: Boolean,
    val updatedAt: String,
    val accountLogin: String = "",
)

// --- A8e: Revisão de PRs, conflitos e auditoria antes do merge ---

data class GitHubPullRequestDetail(
    val number: Int,
    val title: String,
    val body: String,
    val headBranch: String,
    val headSha: String,
    val baseBranch: String,
    val baseSha: String,
    val htmlUrl: String,
    val state: String,
    val draft: Boolean = false,
    val mergeable: Boolean? = null,
    val mergeableState: String = "unknown", // clean, dirty, unstable, blocked, unknown
)

data class GitHubPullRequestFile(
    val filename: String,
    val status: String,
    val additions: Int,
    val deletions: Int,
    val patch: String?,
    val isBinary: Boolean = patch == null,
    val isTruncated: Boolean = false,
)

data class GitHubPullRequestComment(
    val id: Long,
    val authorLogin: String,
    val body: String,
    val path: String? = null,
    val line: Int? = null,
    val htmlUrl: String = "",
)

enum class GitHubReviewEvent {
    APPROVE,
    REQUEST_CHANGES,
    COMMENT,
}

enum class GitHubMergeMethod(val apiValue: String) {
    MERGE("merge"),
    SQUASH("squash"),
    REBASE("rebase"),
}

data class GitHubMergeResult(
    val merged: Boolean,
    val sha: String?,
    val message: String,
)

// --- A8g: Releases, changelog e artefatos ---

data class GitHubReleaseAsset(
    val id: Long,
    val name: String,
    val size: Long,
    val downloadUrl: String,
    val contentType: String = "application/octet-stream",
)

data class GitHubRelease(
    val id: Long,
    val tagName: String,
    val targetCommitish: String,
    val name: String,
    val body: String,
    val draft: Boolean,
    val prerelease: Boolean,
    val htmlUrl: String,
    val assets: List<GitHubReleaseAsset> = emptyList(),
)

data class GitHubTag(
    val name: String,
    val commitSha: String,
)

data class GitHubCommitSummary(
    val sha: String,
    val message: String,
    val author: String = "",
)

data class GitHubChangelogDraft(
    val previousTag: String?,
    val targetRef: String,
    val markdown: String,
    val commitCount: Int,
    val pullRequestNumbers: List<Int>,
)
