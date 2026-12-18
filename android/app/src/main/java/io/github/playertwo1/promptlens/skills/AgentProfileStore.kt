package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import java.util.UUID
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

data class AgentProfile(
    val id: String,
    val name: String,
    val preferredModel: String,
    val preferredEffort: String = "medium",
    val activeSkillIds: List<String> = emptyList(),
    val defaultAutonomy: AutonomyMode = AutonomyMode.Supervised,
    val maxAllowedAutonomy: AutonomyMode = AutonomyMode.Advanced,
    val commands: List<String> = emptyList(),
    val readOnly: Boolean = false,
)

/**
 * Gerenciador de perfis personalizados de agente (A4h).
 * Combina modelo/esforço, skills ativas, autonomia padrão e comandos `/` do balão,
 * respeitando o teto de autonomia da política A4a.
 */
class AgentProfileStore {
    private val _profiles = MutableStateFlow<List<AgentProfile>>(emptyList())
    val profiles: StateFlow<List<AgentProfile>> = _profiles.asStateFlow()

    fun create(
        name: String,
        preferredModel: String,
        preferredEffort: String = "medium",
        activeSkillIds: List<String> = emptyList(),
        defaultAutonomy: AutonomyMode = AutonomyMode.Supervised,
        maxAllowedAutonomy: AutonomyMode = AutonomyMode.Advanced,
        commands: List<String> = emptyList(),
        readOnly: Boolean = false,
        id: String = UUID.randomUUID().toString(),
    ): AgentProfile {
        if (name.isBlank()) throw SkillValidationException("Nome do perfil não pode ser vazio.")
        if (preferredModel.isBlank()) throw SkillValidationException("Modelo preferido não pode ser vazio.")
        val normalizedCommands = commands.map { it.trim() }.filter { it.isNotEmpty() }.distinct()
        normalizedCommands.forEach { cmd ->
            if (!cmd.startsWith("/") || cmd.length < 2 || cmd.contains(' ')) {
                throw SkillValidationException("Comando inválido: '$cmd'. Deve iniciar com '/' sem espaços.")
            }
        }
        val clampedDefault = clampAutonomy(defaultAutonomy, maxAllowedAutonomy)
        val profile = AgentProfile(
            id = id,
            name = name.trim(),
            preferredModel = preferredModel.trim(),
            preferredEffort = preferredEffort.trim(),
            activeSkillIds = activeSkillIds.distinct(),
            defaultAutonomy = clampedDefault,
            maxAllowedAutonomy = maxAllowedAutonomy,
            commands = normalizedCommands,
            readOnly = readOnly,
        )
        _profiles.update { it + profile }
        return profile
    }

    fun get(id: String): AgentProfile? = _profiles.value.firstOrNull { it.id == id }

    fun listAll(): List<AgentProfile> = _profiles.value

    fun findByCommand(command: String): AgentProfile? {
        val trimmed = command.trim()
        if (!trimmed.startsWith("/")) return null
        return _profiles.value.firstOrNull { profile ->
            profile.commands.any { it.equals(trimmed, ignoreCase = true) }
        }
    }

    fun effectiveAutonomy(profile: AgentProfile, sessionAutonomy: AutonomyMode): AutonomyMode {
        val cappedByPolicy = clampAutonomy(profile.defaultAutonomy, profile.maxAllowedAutonomy)
        return clampAutonomy(cappedByPolicy, sessionAutonomy)
    }

    fun canWrite(profile: AgentProfile, sessionAutonomy: AutonomyMode): Boolean {
        if (profile.readOnly) return false
        return effectiveAutonomy(profile, sessionAutonomy) != AutonomyMode.Supervised
    }

    fun delete(id: String): Boolean {
        var removed = false
        _profiles.update { list ->
            list.filterNot {
                if (it.id == id) {
                    removed = true
                    true
                } else {
                    false
                }
            }
        }
        return removed
    }

    private fun clampAutonomy(requested: AutonomyMode, ceiling: AutonomyMode): AutonomyMode {
        return if (requested.ordinal <= ceiling.ordinal) requested else ceiling
    }
}
