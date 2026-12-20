package io.github.playertwo1.promptlens.github

/**
 * Serviço de Actions, notificações e acompanhamento (A8f).
 * - Associa execuções e checks estritamente ao SHA consultado.
 * - Sanitiza logs de falha antes de exibir ou enviar para IA.
 * - Nunca aciona re-run ou dispatch sem confirmação explícita.
 */
class GitHubActionsService(
    private val api: GitHubApiClient,
    private val multiAccountStore: GitHubMultiAccountStore,
) {
    suspend fun listWorkflowRunsForSha(
        login: String,
        owner: String,
        repo: String,
        branch: String? = null,
        headSha: String,
    ): List<GitHubWorkflowRun> {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        return api.listWorkflowRuns(token, owner, repo, branch = branch, headSha = headSha)
            .filter { it.headSha == headSha }
    }

    suspend fun listCheckSuites(
        login: String,
        owner: String,
        repo: String,
        ref: String,
    ): List<GitHubCheckSuite> {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        return api.listCheckSuites(token, owner, repo, ref)
    }

    suspend fun fetchSanitizedFailureLog(
        login: String,
        owner: String,
        repo: String,
        jobId: Long,
        maxLines: Int = 120,
    ): String {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        val raw = api.fetchJobLog(token, owner, repo, jobId)
        val lines = raw.lines()
        val tail = if (lines.size > maxLines) lines.takeLast(maxLines) else lines
        return GitHubCentralService.sanitizeExternalText(tail.joinToString("\n"))
    }

    suspend fun listNotifications(
        login: String,
        repoFilter: String? = null,
    ): List<GitHubNotification> {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        val all = api.listNotifications(token).map { it.copy(accountLogin = login) }
        return if (repoFilter.isNullOrBlank()) {
            all
        } else {
            all.filter { it.repoFullName.equals(repoFilter, ignoreCase = true) }
        }
    }

    suspend fun rerunWorkflow(
        login: String,
        owner: String,
        repo: String,
        runId: Long,
        confirmation: ExplicitConfirmation,
    ) {
        if (!confirmation.confirmed) {
            throw GitHubError.PolicyViolation("Explicit confirmation is required before re-running workflow #$runId")
        }
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        api.rerunWorkflow(token, owner, repo, runId)
    }
}
