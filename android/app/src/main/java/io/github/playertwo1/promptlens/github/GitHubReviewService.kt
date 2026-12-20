package io.github.playertwo1.promptlens.github

/**
 * Serviço de revisão de PRs, conflitos e auditoria antes do merge (A8e).
 * - Nunca faz merge automático.
 * - Bloqueia merge se houver conflitos, checks obrigatórios falhando/pendentes ou divergência de headSha.
 * - Exige confirmação explícita vinculada ao headSha exato do PR.
 */
class GitHubReviewService(
    private val api: GitHubApiClient,
    private val multiAccountStore: GitHubMultiAccountStore,
) {
    suspend fun getPullRequestDetail(
        login: String,
        owner: String,
        repo: String,
        prNumber: Int,
    ): GitHubPullRequestDetail {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        return api.getPullRequestDetail(token, owner, repo, prNumber)
    }

    suspend fun listPullRequestFiles(
        login: String,
        owner: String,
        repo: String,
        prNumber: Int,
    ): List<GitHubPullRequestFile> {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        return api.listPullRequestFiles(token, owner, repo, prNumber)
    }

    suspend fun listPullRequestComments(
        login: String,
        owner: String,
        repo: String,
        prNumber: Int,
    ): List<GitHubPullRequestComment> {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        return api.listPullRequestComments(token, owner, repo, prNumber)
    }

    suspend fun submitReview(
        login: String,
        owner: String,
        repo: String,
        prNumber: Int,
        headSha: String,
        event: GitHubReviewEvent,
        body: String,
        confirmation: ExplicitConfirmation,
    ) {
        if (!confirmation.confirmed) {
            throw GitHubError.PolicyViolation("Explicit confirmation is required before submitting PR review")
        }
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        val sanitizedBody = GitHubCentralService.sanitizeExternalText(body).trim()
        api.submitPullRequestReview(token, owner, repo, prNumber, headSha, event, sanitizedBody)
    }

    suspend fun mergePullRequest(
        login: String,
        owner: String,
        repo: String,
        prNumber: Int,
        expectedHeadSha: String,
        mergeMethod: GitHubMergeMethod = GitHubMergeMethod.SQUASH,
        confirmation: ExplicitConfirmation,
    ): GitHubMergeResult {
        if (!confirmation.confirmed || confirmation.boundSha != expectedHeadSha) {
            throw GitHubError.PolicyViolation(
                "Explicit confirmation bound to exact headSha '$expectedHeadSha' is required before merging",
            )
        }
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")

        // Reconsulta estado remoto antes do merge
        val detail = api.getPullRequestDetail(token, owner, repo, prNumber)
        if (detail.headSha != expectedHeadSha) {
            throw GitHubError.Divergence(expectedHeadSha, detail.headSha)
        }
        if (detail.draft) {
            throw GitHubError.PolicyViolation("Cannot merge a draft pull request")
        }
        if (detail.mergeable == false || detail.mergeableState == "dirty") {
            throw GitHubError.PolicyViolation("Cannot merge pull request #$prNumber: merge conflicts detected")
        }

        val checkSuites = api.listCheckSuites(token, owner, repo, expectedHeadSha)
        val failingOrPending = checkSuites.filter { suite ->
            suite.status != "completed" ||
                (suite.conclusion != "success" && suite.conclusion != "neutral" && suite.conclusion != "skipped")
        }
        if (failingOrPending.isNotEmpty()) {
            val names = failingOrPending.joinToString(", ") { "${it.appName}(${it.conclusion ?: it.status})" }
            throw GitHubError.PolicyViolation("Cannot merge pull request #$prNumber: checks not passing [$names]")
        }

        return api.mergePullRequest(token, owner, repo, prNumber, expectedHeadSha, mergeMethod)
    }
}
