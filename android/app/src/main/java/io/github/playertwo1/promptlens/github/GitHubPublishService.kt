package io.github.playertwo1.promptlens.github

import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.sha256Hex
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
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
    private val inlinePayloadLimitBytes: Int = DEFAULT_INLINE_PAYLOAD_LIMIT_BYTES,
    private val maxConcurrentBlobUploads: Int = DEFAULT_MAX_CONCURRENT_BLOB_UPLOADS,
) {
    init {
        require(inlinePayloadLimitBytes > 0) { "inlinePayloadLimitBytes must be positive" }
        require(maxConcurrentBlobUploads > 0) { "maxConcurrentBlobUploads must be positive" }
    }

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
        fileModes: Map<String, String> = emptyMap(),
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

        // 1. Revalidar revisão remota antes de publicar
        val initialToken = requireValidToken(operationEpoch)
        val remoteHeadSha = api.fetchBranchHeadSha(initialToken, proposal.owner, proposal.repo, proposal.baseBranch)
        if (remoteHeadSha != proposal.baseSha) {
            throw GitHubError.Divergence(expectedSha = proposal.baseSha, actualSha = remoteHeadSha)
        }

        // 2. Obter tree SHA do commit base
        val commitTreeToken = requireValidToken(operationEpoch)
        val baseTreeSha = api.getCommitTreeSha(commitTreeToken, proposal.owner, proposal.repo, proposal.baseSha)

        // 3. Criar nova tree atômica com todas as alterações aprovadas (com fallback de blobs para payloads grandes)
        val changes = proposal.changeset.selectedChanges
        val totalPayloadBytes = changes.sumOf { it.newContent.toByteArray(Charsets.UTF_8).size }
        val treeInputs = if (totalPayloadBytes <= inlinePayloadLimitBytes) {
            changes.map { change ->
                GitHubTreeInput(
                    path = change.relativePath,
                    mode = fileModes[change.relativePath] ?: DEFAULT_FILE_MODE,
                    content = change.newContent,
                )
            }
        } else {
            val semaphore = Semaphore(maxConcurrentBlobUploads)
            coroutineScope {
                changes.map { change ->
                    async {
                        semaphore.withPermit {
                            val blobToken = requireValidToken(operationEpoch)
                            val blobSha = api.createBlob(
                                token = blobToken,
                                owner = proposal.owner,
                                repo = proposal.repo,
                                content = change.newContent,
                            )
                            GitHubTreeInput(
                                path = change.relativePath,
                                mode = fileModes[change.relativePath] ?: DEFAULT_FILE_MODE,
                                sha = blobSha,
                            )
                        }
                    }
                }.awaitAll()
            }
        }

        val createTreeToken = requireValidToken(operationEpoch)
        val newTreeSha = api.createTree(
            token = createTreeToken,
            owner = proposal.owner,
            repo = proposal.repo,
            baseTreeSha = baseTreeSha,
            entries = treeInputs,
        )

        // 4. Criar um único commit atômico sobre o commit base
        val createCommitToken = requireValidToken(operationEpoch)
        val newCommitSha = api.createCommit(
            token = createCommitToken,
            owner = proposal.owner,
            repo = proposal.repo,
            message = proposal.commitMessage,
            treeSha = newTreeSha,
            parentSha = proposal.baseSha,
        )

        // 5. Apontar a branch de trabalho diretamente para o novo commit (force = false sempre)
        ensureWorkingBranchAt(operationEpoch, proposal, newCommitSha)

        // 6. Criar PR se solicitado (sem merge automático; consulta PR existente em timeout)
        val pr = if (!createPrTitle.isNullOrBlank()) {
            val targetBase = createPrBaseBranch?.takeIf { it.isNotBlank() } ?: proposal.baseBranch
            createOrReusePullRequest(
                operationEpoch = operationEpoch,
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
            commitSha = newCommitSha,
            pullRequest = pr,
        )
    }

    private fun requireValidToken(operationEpoch: Long): String {
        if (!accountStore.isEpochValid(operationEpoch)) {
            throw GitHubError.AccessRevoked("Operation invalidated because GitHub account disconnected")
        }
        return accountStore.currentToken()
            ?: throw GitHubError.AccessRevoked("No active GitHub token")
    }

    private suspend fun ensureWorkingBranchAt(
        operationEpoch: Long,
        proposal: GitHubCommitProposal,
        targetSha: String,
    ) {
        if (proposal.workingBranch == proposal.baseBranch) {
            updateBranchRefWithTimeoutRecovery(operationEpoch, proposal, targetSha)
            return
        }

        val token = requireValidToken(operationEpoch)
        try {
            api.createBranch(
                token = token,
                owner = proposal.owner,
                repo = proposal.repo,
                branchName = proposal.workingBranch,
                fromSha = targetSha,
            )
        } catch (_: GitHubError.Divergence) {
            updateBranchRefWithTimeoutRecovery(operationEpoch, proposal, targetSha)
        } catch (_: GitHubError.NetworkTimeout) {
            val recoveryToken = requireValidToken(operationEpoch)
            val existingSha = try {
                api.fetchBranchHeadSha(recoveryToken, proposal.owner, proposal.repo, proposal.workingBranch)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            }
            when (existingSha) {
                targetSha -> Unit
                null -> {
                    val retryToken = requireValidToken(operationEpoch)
                    try {
                        api.createBranch(
                            token = retryToken,
                            owner = proposal.owner,
                            repo = proposal.repo,
                            branchName = proposal.workingBranch,
                            fromSha = targetSha,
                        )
                    } catch (_: GitHubError.Divergence) {
                        updateBranchRefWithTimeoutRecovery(operationEpoch, proposal, targetSha)
                    }
                }
                else -> updateBranchRefWithTimeoutRecovery(operationEpoch, proposal, targetSha)
            }
        }
    }

    private suspend fun updateBranchRefWithTimeoutRecovery(
        operationEpoch: Long,
        proposal: GitHubCommitProposal,
        targetSha: String,
    ) {
        val token = requireValidToken(operationEpoch)
        try {
            api.updateBranchRef(
                token = token,
                owner = proposal.owner,
                repo = proposal.repo,
                branchName = proposal.workingBranch,
                sha = targetSha,
                force = false,
            )
        } catch (_: GitHubError.NetworkTimeout) {
            val recoveryToken = requireValidToken(operationEpoch)
            val existingSha = api.fetchBranchHeadSha(
                token = recoveryToken,
                owner = proposal.owner,
                repo = proposal.repo,
                branch = proposal.workingBranch,
            )
            if (existingSha != targetSha) {
                val retryToken = requireValidToken(operationEpoch)
                api.updateBranchRef(
                    token = retryToken,
                    owner = proposal.owner,
                    repo = proposal.repo,
                    branchName = proposal.workingBranch,
                    sha = targetSha,
                    force = false,
                )
            }
        }
    }

    private suspend fun createOrReusePullRequest(
        operationEpoch: Long,
        proposal: GitHubCommitProposal,
        title: String,
        body: String,
        baseBranch: String,
    ): GitHubPullRequest {
        val token = requireValidToken(operationEpoch)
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
            val recoveryToken = requireValidToken(operationEpoch)
            val existing = api.findOpenPullRequest(
                token = recoveryToken,
                owner = proposal.owner,
                repo = proposal.repo,
                headBranch = proposal.workingBranch,
                baseBranch = baseBranch,
            )
            if (existing != null) {
                existing
            } else {
                val retryToken = requireValidToken(operationEpoch)
                api.createPullRequest(
                    token = retryToken,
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

    companion object {
        const val DEFAULT_FILE_MODE = "100644"
        const val DEFAULT_INLINE_PAYLOAD_LIMIT_BYTES = 512 * 1024
        const val DEFAULT_MAX_CONCURRENT_BLOB_UPLOADS = 4
    }
}
