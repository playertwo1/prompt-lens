package io.github.playertwo1.promptlens.github

import java.security.MessageDigest

/**
 * Serviço de Releases, changelog local e verificação de artefatos (A8g).
 * - Cria releases em modo draft = true por padrão.
 * - Exige confirmação explícita antes de criar/publicar release.
 * - Verifica integridade SHA-256 de artefatos baixados.
 */
class GitHubReleaseService(
    private val api: GitHubApiClient,
    private val multiAccountStore: GitHubMultiAccountStore,
) {
    suspend fun listReleases(login: String, owner: String, repo: String): List<GitHubRelease> {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        return api.listReleases(token, owner, repo)
    }

    suspend fun listTags(login: String, owner: String, repo: String): List<GitHubTag> {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        return api.listTags(token, owner, repo)
    }

    fun generateLocalChangelog(
        previousTag: String?,
        targetRef: String,
        commits: List<GitHubCommitSummary>,
        pullRequests: List<GitHubPullRequest> = emptyList(),
    ): GitHubChangelogDraft {
        val sb = StringBuilder()
        sb.appendLine("## Changelog ($targetRef)")
        if (!previousTag.isNullOrBlank()) {
            sb.appendLine("Comparando desde `$previousTag` até `$targetRef`.")
        }
        sb.appendLine()
        if (pullRequests.isNotEmpty()) {
            sb.appendLine("### Pull Requests")
            for (pr in pullRequests) {
                sb.appendLine("- #${pr.number} ${pr.title} (${pr.htmlUrl})")
            }
            sb.appendLine()
        }
        if (commits.isNotEmpty()) {
            sb.appendLine("### Commits")
            for (commit in commits) {
                val firstLine = commit.message.lineSequence().firstOrNull().orEmpty()
                sb.appendLine("- `${commit.sha.take(7)}` $firstLine")
            }
        }
        return GitHubChangelogDraft(
            previousTag = previousTag,
            targetRef = targetRef,
            markdown = sb.toString().trim(),
            commitCount = commits.size,
            pullRequestNumbers = pullRequests.map { it.number },
        )
    }

    suspend fun createRelease(
        login: String,
        owner: String,
        repo: String,
        tagName: String,
        targetCommitish: String,
        name: String,
        body: String,
        draft: Boolean = true,
        prerelease: Boolean = false,
        confirmation: ExplicitConfirmation,
    ): GitHubRelease {
        if (!confirmation.confirmed) {
            throw GitHubError.PolicyViolation("Explicit confirmation is required before creating release '$tagName'")
        }
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")

        val existingTag = api.listTags(token, owner, repo).firstOrNull { it.name == tagName }
        if (existingTag != null && existingTag.commitSha != targetCommitish) {
            throw GitHubError.Divergence(targetCommitish, existingTag.commitSha)
        }

        val sanitizedBody = GitHubCentralService.sanitizeExternalText(body).trim()
        return api.createRelease(
            token = token,
            owner = owner,
            repo = repo,
            tagName = tagName,
            targetCommitish = targetCommitish,
            name = name,
            body = sanitizedBody,
            draft = draft,
            prerelease = prerelease,
        )
    }

    suspend fun downloadAndVerifyArtifact(
        login: String,
        url: String,
        expectedSha256: String,
    ): ByteArray {
        val token = multiAccountStore.tokenFor(login)
            ?: throw GitHubError.AccessRevoked("Account '$login' is not connected")
        val bytes = api.downloadBytes(token, url)
        val actual = sha256Hex(bytes)
        if (!actual.equals(expectedSha256.trim(), ignoreCase = true)) {
            throw GitHubError.PolicyViolation(
                "Artifact SHA-256 mismatch: expected $expectedSha256, got $actual",
            )
        }
        return bytes
    }

    companion object {
        fun sha256Hex(bytes: ByteArray): String {
            val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
            return digest.joinToString("") { "%02x".format(it) }
        }
    }
}
