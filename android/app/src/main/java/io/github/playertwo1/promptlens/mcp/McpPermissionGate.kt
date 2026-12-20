package io.github.playertwo1.promptlens.mcp

import io.github.playertwo1.promptlens.agent.autonomy.AutonomyMode
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update

enum class McpPermissionDecision {
    ALLOW_ONCE,
    ALLOW_SESSION,
    DENY,
}

data class McpPermissionKey(
    val serverId: String,
    val toolName: String,
    val projectId: String,
)

data class McpActivityLogEntry(
    val serverId: String,
    val toolName: String,
    val projectId: String,
    val decision: McpPermissionDecision,
    val success: Boolean,
    val durationMs: Long,
    val sanitizedNote: String,
)

/**
 * Portão de permissões MCP e trilha de atividade sanitizada (A4k).
 * - Permissão granular por servidor + ferramenta + projeto.
 * - Integração com barreira de autonomia A4a.
 * - Revogação imediata cancelando chamadas em curso.
 * - Log sanitizado sem tokens ou payloads privados.
 */
class McpPermissionGate(
    private val connectionManager: McpConnectionManager,
) {
    private val grants = mutableMapOf<McpPermissionKey, McpPermissionDecision>()

    private val _activityLog = MutableStateFlow<List<McpActivityLogEntry>>(emptyList())
    val activityLog: StateFlow<List<McpActivityLogEntry>> = _activityLog.asStateFlow()

    @Synchronized
    fun grantPermission(
        serverId: String,
        toolName: String,
        projectId: String,
        decision: McpPermissionDecision,
    ) {
        grants[McpPermissionKey(serverId, toolName, projectId)] = decision
    }

    @Synchronized
    fun checkAndConsume(
        serverId: String,
        toolName: String,
        projectId: String,
        autonomyMode: AutonomyMode,
        isWriteOperation: Boolean,
    ): Boolean {
        val key = McpPermissionKey(serverId, toolName, projectId)
        val decision = grants[key]

        val allowed = when (decision) {
            McpPermissionDecision.DENY -> false
            McpPermissionDecision.ALLOW_ONCE -> {
                grants.remove(key)
                true
            }
            McpPermissionDecision.ALLOW_SESSION -> true
            null -> autonomyMode == AutonomyMode.Advanced && !isWriteOperation
        }

        return allowed
    }

    @Synchronized
    fun revokeServer(serverId: String) {
        grants.keys.removeAll { it.serverId == serverId }
        connectionManager.disconnect(serverId)
    }

    fun recordActivity(
        serverId: String,
        toolName: String,
        projectId: String,
        decision: McpPermissionDecision,
        success: Boolean,
        durationMs: Long,
        note: String = "",
    ) {
        val entry = McpActivityLogEntry(
            serverId = serverId,
            toolName = toolName,
            projectId = projectId,
            decision = decision,
            success = success,
            durationMs = durationMs,
            sanitizedNote = sanitizeNote(note),
        )
        _activityLog.update { it + entry }
    }

    private fun sanitizeNote(raw: String): String {
        return raw
            .replace(Regex("Bearer\\s+[A-Za-z0-9._\\-]+", RegexOption.IGNORE_CASE), "Bearer [REDACTED]")
            .replace(Regex("Mcp-Session-Id\\s*[:=]\\s*[A-Za-z0-9._\\-]+", RegexOption.IGNORE_CASE), "Mcp-Session-Id: [REDACTED]")
            .replace(Regex("(sk-|ghp_|gho_)[A-Za-z0-9_\\-]+"), "[REDACTED_TOKEN]")
    }
}
