package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.github.GitHubApiClient

/**
 * Importador de skills via GitHub (A4g).
 * Trata todo conteúdo remoto como dado não confiável, exige prévia antes de instalar/atualizar
 * e detecta conflitos com edições locais sem sobrescrever silenciosamente.
 */
class SkillGitHubImporter(
    private val gitHubApiClient: GitHubApiClient,
    private val skillStore: SkillStore,
) {
    suspend fun previewFromGitHub(
        token: String,
        owner: String,
        repo: String,
        ref: String,
        path: String,
    ): SkillImportPreview {
        validateRelativePath(path)
        val sha = if (SHA_HEX_REGEX.matches(ref)) {
            ref
        } else {
            gitHubApiClient.fetchBranchHeadSha(token, owner, repo, ref)
        }
        val content = gitHubApiClient.fetchFileContent(token, owner, repo, path, sha)
        if (content.isBlank()) {
            throw SkillValidationException("Arquivo remoto vazio em $owner/$repo/$path.")
        }
        if (content.toByteArray(Charsets.UTF_8).size > SkillStore.MAX_MARKDOWN_BYTES) {
            throw SkillValidationException("Arquivo remoto excede o limite de ${SkillStore.MAX_MARKDOWN_BYTES} bytes.")
        }

        val name = extractNameFromMarkdown(content, path)
        val tags = extractTagsFromMarkdown(content)
        val scripts = SkillStore.detectEmbeddedScripts(content)
        val origin = GitHubSkillOrigin(
            owner = owner.trim(),
            repo = repo.trim(),
            ref = ref.trim(),
            path = path.trim(),
            sha = sha,
        )

        val existingByOrigin = skillStore.listAll().firstOrNull {
            it.githubOrigin?.owner == origin.owner &&
                it.githubOrigin.repo == origin.repo &&
                it.githubOrigin.path == origin.path
        }
        val existingByName = existingByOrigin ?: skillStore.listAll().firstOrNull {
            it.name.equals(name, ignoreCase = true)
        }

        val isUpdate = existingByOrigin != null
        val hasLocalConflict = (existingByOrigin?.hasLocalEdits == true) ||
            (existingByOrigin == null && existingByName != null)

        return SkillImportPreview(
            name = name,
            markdownContent = content,
            tags = tags,
            githubOrigin = origin,
            detectedScripts = scripts,
            existingSkillId = existingByName?.id,
            installedSha = existingByOrigin?.githubOrigin?.sha,
            isUpdate = isUpdate,
            hasLocalConflict = hasLocalConflict,
        )
    }

    fun confirmInstall(
        preview: SkillImportPreview,
        overwriteLocalEdits: Boolean = false,
        scope: SkillScope = SkillScope.GLOBAL,
        projectId: String? = null,
    ): SkillRecord {
        if (preview.hasLocalConflict && !overwriteLocalEdits) {
            throw SkillConflictException(
                "Conflito detectado para '${preview.name}': existem edições locais ou skill homônima. Confirme a sobrescrita.",
            )
        }

        val existingId = preview.existingSkillId
        return if (existingId != null && preview.isUpdate) {
            skillStore.update(
                id = existingId,
                name = preview.name,
                markdownContent = preview.markdownContent,
                tags = preview.tags,
                markLocalEdit = false,
                githubOrigin = preview.githubOrigin,
            )
        } else {
            skillStore.create(
                name = preview.name,
                markdownContent = preview.markdownContent,
                scope = scope,
                projectId = projectId,
                tags = preview.tags,
                origin = SkillOrigin.GITHUB,
                githubOrigin = preview.githubOrigin,
            )
        }
    }

    private fun validateRelativePath(path: String) {
        val trimmed = path.trim()
        if (trimmed.isEmpty() || trimmed.startsWith("/") || trimmed.contains("..") || trimmed.contains("\\")) {
            throw SkillValidationException("Caminho de skill inválido ou fora da raiz: '$path'.")
        }
    }

    private fun extractNameFromMarkdown(content: String, fallbackPath: String): String {
        val heading = content.lineSequence()
            .map { it.trim() }
            .firstOrNull { it.startsWith("# ") }
            ?.removePrefix("# ")
            ?.trim()
        if (!heading.isNullOrEmpty()) return heading.take(SkillStore.MAX_NAME_LENGTH)
        return fallbackPath.substringAfterLast('/').substringBeforeLast('.').ifBlank { "imported-skill" }
    }

    private fun extractTagsFromMarkdown(content: String): List<String> {
        val tagsLine = content.lineSequence()
            .map { it.trim() }
            .firstOrNull { it.startsWith("tags:", ignoreCase = true) }
            ?: return emptyList()
        return tagsLine.substringAfter(':')
            .split(',')
            .map { it.trim().trim('[', ']', '"', '\'') }
            .filter { it.isNotEmpty() }
            .distinct()
    }

    companion object {
        private val SHA_HEX_REGEX = Regex("^[0-9a-fA-F]{40}$")
    }
}
