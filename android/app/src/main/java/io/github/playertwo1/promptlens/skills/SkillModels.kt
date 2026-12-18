package io.github.playertwo1.promptlens.skills

enum class SkillScope {
    GLOBAL,
    PROJECT,
}

enum class SkillOrigin {
    LOCAL,
    GITHUB,
}

enum class SkillCompatibility {
    COMPATIBLE,
    PARTIAL,
    BLOCKED,
}

data class GitHubSkillOrigin(
    val owner: String,
    val repo: String,
    val ref: String,
    val path: String,
    val sha: String,
)

data class SkillRecord(
    val id: String,
    val name: String,
    val version: Int = 1,
    val scope: SkillScope = SkillScope.GLOBAL,
    val projectId: String? = null,
    val markdownContent: String,
    val tags: List<String> = emptyList(),
    val enabled: Boolean = true,
    val origin: SkillOrigin = SkillOrigin.LOCAL,
    val githubOrigin: GitHubSkillOrigin? = null,
    val hasLocalEdits: Boolean = false,
    val compatibility: SkillCompatibility = SkillCompatibility.COMPATIBLE,
    val detectedScripts: List<String> = emptyList(),
    val missingDependencies: List<String> = emptyList(),
)

data class SkillImportPreview(
    val name: String,
    val markdownContent: String,
    val tags: List<String>,
    val githubOrigin: GitHubSkillOrigin,
    val detectedScripts: List<String>,
    val existingSkillId: String? = null,
    val installedSha: String? = null,
    val isUpdate: Boolean = false,
    val hasLocalConflict: Boolean = false,
)

class SkillValidationException(message: String) : IllegalArgumentException(message)

class SkillConflictException(message: String) : IllegalStateException(message)
