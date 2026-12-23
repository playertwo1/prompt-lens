package io.github.playertwo1.promptlens.github

import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.sha256Hex
import java.util.UUID

/**
 * Proposta local de commit para o GitHub (A8b.3), reutilizando [ProjectChangeset] de A8a.
 * Separar [editApprovalHash] de [pushApprovalBindingHash] garante que aprovar a edição
 * não aprova automaticamente o envio ao remoto.
 */
data class GitHubCommitProposal(
    val id: String = UUID.randomUUID().toString(),
    val accountLogin: String,
    val owner: String,
    val repo: String,
    val defaultBranch: String,
    val baseBranch: String,
    val baseSha: String,
    val workingBranch: String,
    val commitMessage: String,
    val changeset: ProjectChangeset,
    val editApprovalHash: String = changeset.approvalBindingHash(),
    val pushApprovalBindingHash: String = computePushApprovalHash(
        accountLogin = accountLogin,
        owner = owner,
        repo = repo,
        workingBranch = workingBranch,
        baseSha = baseSha,
        commitMessage = commitMessage,
        editApprovalHash = editApprovalHash,
    ),
) {
    companion object {
        fun computePushApprovalHash(
            accountLogin: String,
            owner: String,
            repo: String,
            workingBranch: String,
            baseSha: String,
            commitMessage: String,
            editApprovalHash: String,
        ): String = sha256Hex(
            listOf(
                accountLogin,
                owner,
                repo,
                workingBranch,
                baseSha,
                commitMessage,
                editApprovalHash,
            ).joinToString("|"),
        )
    }
}

data class GitHubPublishResult(
    val workingBranch: String,
    val commitSha: String,
    val pullRequest: GitHubPullRequest? = null,
)

/**
 * Serviço de publicação GitHub (A8b.4 / A8b.5).
 * - Proíbe force-push (force = false sempre) e escrita direta na branch padrão.
 * - Revalida o SHA remoto antes de publicar.
 * - Em timeout/perda de rede, consulta o estado remoto antes de repetir para evitar commit/PR duplicado.
 * - Nunca faz merge automático.
 */
class GitHubPublishService(
    private val api: GitHubApiClient,
    private val accountStore: GitHubAccountStore,
) {
    fun prepareProposal(
        context: GitHubProjectContext,
        changeset: ProjectChangeset,
        workingBranch: String,
        commitMessage: String,
    ): GitHubCommitProposal {
        val trimmedBranch = workingBranch.trim()
        if (trimmedBranch.isBlank()) {
            throw GitHubError.PolicyViolation("Working branch cannot be blank")
        }
        if (trimmedBranch == context.defaultBranch) {
            throw GitHubError.PolicyViolation(
                "Direct write to default branch '${context.defaultBranch}' is forbidden",
            )
        }
        if (changeset.selectedChanges.isEmpty()) {
            throw GitHubError.PolicyViolation("No approved file changes selected")
        }
        return GitHubCommitProposal(
            accountLogin = context.accountLogin,
            owner = context.owner,
            repo = context.repo,
            defaultBranch = context.defaultBranch,
            baseBranch = context.branch,
            baseSha = context.headSha,
            workingBranch = trimmedBranch,
            commitMessage = commitMessage.trim().ifBlank { "PromptLens: apply approved changes" },
            changeset = changeset,
        )
    }

    suspend fun publishProposal(
        proposal: GitHubCommitProposal,
        approvedPushHash: String,
        operationEpoch: Long,
        force: Boolean = false,
        createPrTitle: String? = null,
        createPrBody: String? = null,
        createPrBaseBranch: String? = null,
    ): GitHubPublishResult {
        if (force) {
            throw GitHubError.PolicyViolation("Force push is strictly forbidden (force must be false)")
        }
        if (proposal.workingBranch == proposal.defaultBranch) {
            throw GitHubError.PolicyViolation(
                "Direct write to default branch '${proposal.defaultBranch}' is forbidden",
            )
        }
        if (!accountStore.isEpochValid(operationEpoch)) {
            throw GitHubError.AccessRevoked("Operation invalidated because GitHub account disconnected")
        }
        if (approvedPushHash != proposal.pushApprovalBindingHash) {
            throw GitHubError.PolicyViolation("Push approval hash mismatch")
        }

        val token = accountStore.currentToken()
            ?: throw GitHubError.AccessRevoked("No active GitHub token")

        // 1. Revalidar revisão remota antes de publicar
        val remoteHeadSha = api.fetchBranchHeadSha(token, proposal.owner, proposal.repo, proposal.baseBranch)
        if (remoteHeadSha != proposal.baseSha) {
            throw GitHubError.Divergence(expectedSha = proposal.baseSha, actualSha = remoteHeadSha)
        }

        // 2. Criar branch de trabalho (com consulta remota em caso de timeout)
        ensureWorkingBranch(token, proposal)

        // 3. Enviar somente as alterações aprovadas
        var expectedParentSha = proposal.baseSha
        var lastCommitSha = ""
        for (change in proposal.changeset.selectedChanges) {
            val existingSha = api.getFileSha(
                token = token,
                owner = proposal.owner,
                repo = proposal.repo,
                path = change.relativePath,
                ref = proposal.workingBranch,
            )
            lastCommitSha = commitWithTimeoutRecovery(
                token = token,
                proposal = proposal,
                path = change.relativePath,
                content = change.newContent,
                existingSha = existingSha,
                expectedParentSha = expectedParentSha,
            )
            expectedParentSha = lastCommitSha
        }

        // 4. Criar PR se solicitado (sem merge automático; consulta PR existente em timeout)
        val pr = if (!createPrTitle.isNullOrBlank()) {
            val targetBase = createPrBaseBranch?.takeIf { it.isNotBlank() } ?: proposal.baseBranch
            createOrReusePullRequest(
                token = token,
                proposal = proposal,
                title = createPrTitle.trim(),
                body = createPrBody.orEmpty(),
                baseBranch = targetBase,
            )
        } else {
            null
        }

        return GitHubPublishResult(
            workingBranch = proposal.workingBranch,
            commitSha = lastCommitSha,
            pullRequest = pr,
        )
    }

    private suspend fun ensureWorkingBranch(token: String, proposal: GitHubCommitProposal) {
        try {
            api.createBranch(
                token = token,
                owner = proposal.owner,
                repo = proposal.repo,
                branchName = proposal.workingBranch,
                fromSha = proposal.baseSha,
            )
        } catch (e: GitHubError.NetworkTimeout) {
            val existingSha = runCatching {
                api.fetchBranchHeadSha(token, proposal.owner, proposal.repo, proposal.workingBranch)
            }.getOrNull()
            if (existingSha == null) {
                api.createBranch(
                    token = token,
                    owner = proposal.owner,
                    repo = proposal.repo,
                    branchName = proposal.workingBranch,
                    fromSha = proposal.baseSha,
                )
            }
        }
    }

    private suspend fun commitWithTimeoutRecovery(
        token: String,
        proposal: GitHubCommitProposal,
        path: String,
        content: String,
        existingSha: String?,
        expectedParentSha: String,
    ): String {
        return try {
            api.commitFile(
                token = token,
                owner = proposal.owner,
                repo = proposal.repo,
                branch = proposal.workingBranch,
                path = path,
                content = content,
                message = proposal.commitMessage,
                existingFileSha = existingSha,
            )
        } catch (e: GitHubError.NetworkTimeout) {
            val remoteHead = runCatching {
                api.fetchBranchHeadSha(token, proposal.owner, proposal.repo, proposal.workingBranch)
            }.getOrNull()
            if (remoteHead != null && remoteHead != expectedParentSha) {
                remoteHead
            } else {
                api.commitFile(
                    token = token,
                    owner = proposal.owner,
                    repo = proposal.repo,
                    branch = proposal.workingBranch,
                    path = path,
                    content = content,
                    message = proposal.commitMessage,
                    existingFileSha = existingSha,
                )
            }
        }
    }

    private suspend fun createOrReusePullRequest(
        token: String,
        proposal: GitHubCommitProposal,
        title: String,
        body: String,
        baseBranch: String,
    ): GitHubPullRequest {
        return try {
            api.createPullRequest(
                token = token,
                owner = proposal.owner,
                repo = proposal.repo,
                title = title,
                body = body,
                headBranch = proposal.workingBranch,
                baseBranch = baseBranch,
            )
        } catch (e: GitHubError.NetworkTimeout) {
            val existing = api.findOpenPullRequest(
                token = token,
                owner = proposal.owner,
                repo = proposal.repo,
                headBranch = proposal.workingBranch,
                baseBranch = baseBranch,
            )
            existing ?: api.createPullRequest(
                token = token,
                owner = proposal.owner,
                repo = proposal.repo,
                title = title,
                body = body,
                headBranch = proposal.workingBranch,
                baseBranch = baseBranch,
            )
        }
    }
}
