package io.github.playertwo1.promptlens.skills

import java.util.UUID
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

/**
 * Repositório local de skills (A4f).
 * Garante validação de tamanho/formato, isolamento por projeto e zero execução de scripts embutidos.
 */
class SkillStore {
    private val _skills = MutableStateFlow<List<SkillRecord>>(emptyList())
    val skills: StateFlow<List<SkillRecord>> = _skills.asStateFlow()

    fun create(
        name: String,
        markdownContent: String,
        scope: SkillScope = SkillScope.GLOBAL,
        projectId: String? = null,
        tags: List<String> = emptyList(),
        enabled: Boolean = true,
        origin: SkillOrigin = SkillOrigin.LOCAL,
        githubOrigin: GitHubSkillOrigin? = null,
        id: String = UUID.randomUUID().toString(),
    ): SkillRecord {
        validateInputs(name, markdownContent, scope, projectId)
        val scripts = detectEmbeddedScripts(markdownContent)
        val compatibility = if (scripts.isEmpty()) SkillCompatibility.COMPATIBLE else SkillCompatibility.PARTIAL
        val record = SkillRecord(
            id = id,
            name = name.trim(),
            version = 1,
            scope = scope,
            projectId = if (scope == SkillScope.PROJECT) projectId?.trim() else null,
            markdownContent = markdownContent,
            tags = tags.map { it.trim() }.filter { it.isNotEmpty() }.distinct(),
            enabled = enabled,
            origin = origin,
            githubOrigin = githubOrigin,
            hasLocalEdits = false,
            compatibility = compatibility,
            detectedScripts = scripts,
        )
        _skills.update { current ->
            if (current.any { it.id == record.id }) {
                throw SkillValidationException("Skill com id '${record.id}' já existe.")
            }
            current + record
        }
        return record
    }

    fun get(id: String): SkillRecord? = _skills.value.firstOrNull { it.id == id }

    fun update(
        id: String,
        name: String? = null,
        markdownContent: String? = null,
        tags: List<String>? = null,
        markLocalEdit: Boolean = true,
        githubOrigin: GitHubSkillOrigin? = null,
    ): SkillRecord {
        val existing = get(id) ?: throw SkillValidationException("Skill '$id' não encontrada.")
        val newName = name ?: existing.name
        val newContent = markdownContent ?: existing.markdownContent
        validateInputs(newName, newContent, existing.scope, existing.projectId)
        val scripts = detectEmbeddedScripts(newContent)
        val compatibility = if (scripts.isEmpty()) SkillCompatibility.COMPATIBLE else SkillCompatibility.PARTIAL
        val updated = existing.copy(
            name = newName.trim(),
            version = existing.version + 1,
            markdownContent = newContent,
            tags = tags?.map { it.trim() }?.filter { it.isNotEmpty() }?.distinct() ?: existing.tags,
            hasLocalEdits = markLocalEdit,
            githubOrigin = githubOrigin ?: existing.githubOrigin,
            compatibility = compatibility,
            detectedScripts = scripts,
        )
        _skills.update { list -> list.map { if (it.id == id) updated else it } }
        return updated
    }

    fun setEnabled(id: String, enabled: Boolean): SkillRecord {
        val existing = get(id) ?: throw SkillValidationException("Skill '$id' não encontrada.")
        val updated = existing.copy(enabled = enabled)
        _skills.update { list -> list.map { if (it.id == id) updated else it } }
        return updated
    }

    fun delete(id: String): Boolean {
        var removed = false
        _skills.update { list ->
            val filtered = list.filterNot {
                if (it.id == id) {
                    removed = true
                    true
                } else {
                    false
                }
            }
            filtered
        }
        return removed
    }

    fun listAll(): List<SkillRecord> = _skills.value

    fun listForProject(projectId: String, onlyEnabled: Boolean = false): List<SkillRecord> {
        val normalized = projectId.trim()
        return _skills.value.filter { skill ->
            val scopeMatches = skill.scope == SkillScope.GLOBAL ||
                (skill.scope == SkillScope.PROJECT && skill.projectId == normalized)
            scopeMatches && (!onlyEnabled || skill.enabled)
        }
    }

    private fun validateInputs(
        name: String,
        markdownContent: String,
        scope: SkillScope,
        projectId: String?,
    ) {
        val trimmedName = name.trim()
        if (trimmedName.isEmpty()) {
            throw SkillValidationException("Nome da skill não pode ser vazio.")
        }
        if (trimmedName.length > MAX_NAME_LENGTH) {
            throw SkillValidationException("Nome da skill excede $MAX_NAME_LENGTH caracteres.")
        }
        if (markdownContent.isBlank()) {
            throw SkillValidationException("Conteúdo Markdown da skill não pode ser vazio.")
        }
        if (markdownContent.toByteArray(Charsets.UTF_8).size > MAX_MARKDOWN_BYTES) {
            throw SkillValidationException("Conteúdo da skill excede o limite de $MAX_MARKDOWN_BYTES bytes.")
        }
        if (scope == SkillScope.PROJECT && projectId.isNullOrBlank()) {
            throw SkillValidationException("Skills de escopo PROJECT exigem projectId.")
        }
        if (scope == SkillScope.GLOBAL && !projectId.isNullOrBlank()) {
            throw SkillValidationException("Skills de escopo GLOBAL não devem ter projectId.")
        }
    }

    companion object {
        const val MAX_NAME_LENGTH = 100
        const val MAX_MARKDOWN_BYTES = 128 * 1024

        private val SCRIPT_FENCE_REGEX = Regex("```(?:bash|sh|zsh|powershell|pwsh|python|py)\\b", RegexOption.IGNORE_CASE)

        fun detectEmbeddedScripts(markdown: String): List<String> {
            val found = mutableListOf<String>()
            SCRIPT_FENCE_REGEX.findAll(markdown).forEach { match ->
                found.add(match.value.removePrefix("```").trim())
            }
            if (markdown.lineSequence().any { it.trimStart().startsWith("#!/") }) {
                found.add("shebang")
            }
            return found.distinct()
        }
    }
}
