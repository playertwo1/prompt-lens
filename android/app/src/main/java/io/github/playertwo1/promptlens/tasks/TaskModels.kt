package io.github.playertwo1.promptlens.tasks

import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.sha256Hex

enum class TaskRuntimeStatus {
    COMPATIBLE,
    INCOMPATIBLE,
}

data class TaskRuntimeInfo(
    val id: String,
    val displayName: String,
    val status: TaskRuntimeStatus,
    val version: String,
    val limitsDescription: String,
    val limitationReason: String? = null,
)

object TaskRuntimeCatalog {
    const val TOOL_FORMAT_CHECK = "format_check"
    const val TOOL_SYNTAX_CHECK = "syntax_check"
    const val TOOL_ASSERTION_CHECK = "assertion_check"

    private val runtimes: Map<String, TaskRuntimeInfo> = listOf(
        TaskRuntimeInfo(
            id = TOOL_FORMAT_CHECK,
            displayName = "Verificador de Formato (Kotlin)",
            status = TaskRuntimeStatus.COMPATIBLE,
            version = "1.0-inprocess",
            limitsDescription = "In-process, cópia descartável, sem rede, sem shell.",
        ),
        TaskRuntimeInfo(
            id = TOOL_SYNTAX_CHECK,
            displayName = "Verificador de Sintaxe (Kotlin)",
            status = TaskRuntimeStatus.COMPATIBLE,
            version = "1.0-inprocess",
            limitsDescription = "In-process, cópia descartável, sem rede, sem shell.",
        ),
        TaskRuntimeInfo(
            id = TOOL_ASSERTION_CHECK,
            displayName = "Verificador de Asserções (Kotlin)",
            status = TaskRuntimeStatus.COMPATIBLE,
            version = "1.0-inprocess",
            limitsDescription = "In-process, cópia descartável, sem rede, sem shell.",
        ),
        TaskRuntimeInfo(
            id = "cargo",
            displayName = "Cargo / Rust",
            status = TaskRuntimeStatus.INCOMPATIBLE,
            version = "host-only",
            limitsDescription = "Requer toolchain nativa e compilação de host.",
            limitationReason = "Runtime 'cargo' não é compatível com execução isolada no Android (sem toolchain nativa ou sandbox de processos).",
        ),
        TaskRuntimeInfo(
            id = "docker",
            displayName = "Docker",
            status = TaskRuntimeStatus.INCOMPATIBLE,
            version = "host-only",
            limitsDescription = "Requer daemon Linux e namespaces privilegiados.",
            limitationReason = "Runtime 'docker' não é compatível com Android (sem daemon ou suporte a containers).",
        ),
        TaskRuntimeInfo(
            id = "node",
            displayName = "Node.js",
            status = TaskRuntimeStatus.INCOMPATIBLE,
            version = "host-only",
            limitsDescription = "Requer binário nativo Node.js.",
            limitationReason = "Runtime 'node' não é compatível com execução isolada no Android.",
        ),
        TaskRuntimeInfo(
            id = "npm",
            displayName = "npm",
            status = TaskRuntimeStatus.INCOMPATIBLE,
            version = "host-only",
            limitsDescription = "Requer Node.js e acesso irrestrito a rede/processos.",
            limitationReason = "Runtime 'npm' não é compatível com execução isolada no Android.",
        ),
        TaskRuntimeInfo(
            id = "gradle",
            displayName = "Gradle Host",
            status = TaskRuntimeStatus.INCOMPATIBLE,
            version = "host-only",
            limitsDescription = "Requer JVM completa de desktop e daemon.",
            limitationReason = "Runtime 'gradle' host não é compatível com execução isolada dentro do app Android.",
        ),
    ).associateBy { it.id }

    fun resolve(toolId: String): TaskRuntimeInfo? = runtimes[toolId.trim().lowercase()]

    fun listAll(): List<TaskRuntimeInfo> = runtimes.values.toList()

    fun isCompatible(toolId: String): Boolean =
        resolve(toolId)?.status == TaskRuntimeStatus.COMPATIBLE
}

/**
 * Especificação tipada de tarefa local isolada (A8c.2).
 * Nunca repassa texto livre do modelo para shell irrestrito.
 */
data class TaskSpec(
    val id: String,
    val allowedTool: String,
    val typedArgs: Map<String, String> = emptyMap(),
    val projectRevision: String,
    val inputs: List<String> = emptyList(),
    val timeoutMs: Long = 5_000L,
    val maxMemoryBytes: Long = 16L * 1024L * 1024L,
    val maxOutputChars: Int = 4_000,
) {
    fun approvalBindingHash(accountId: String): String {
        val sortedArgs = typedArgs.entries.sortedBy { it.key }.joinToString("&") { "${it.key}=${it.value}" }
        val sortedInputs = inputs.sorted().joinToString(",")
        return sha256Hex("$id|$accountId|$allowedTool|$projectRevision|$sortedArgs|$sortedInputs")
    }
}

enum class TaskState {
    AwaitingApproval,
    Running,
    Cancelling,
    Succeeded,
    Failed,
    Cancelled,
    Denied,
    IncompatibleRuntime,
    TimedOut,
    Interrupted,
    ;

    val isTerminal: Boolean
        get() = this != AwaitingApproval && this != Running && this != Cancelling
}

sealed interface TaskResult {
    data class Succeeded(
        val output: String,
        val changeset: ProjectChangeset? = null,
    ) : TaskResult

    data class Failed(
        val reason: String,
        val output: String,
    ) : TaskResult

    data object Cancelled : TaskResult

    data class TimedOut(val output: String) : TaskResult

    data class IncompatibleRuntime(
        val runtimeId: String,
        val reason: String,
    ) : TaskResult

    data object Denied : TaskResult

    data class Interrupted(val reason: String) : TaskResult
}

data class TaskAuditEntry(
    val taskId: String,
    val tool: String,
    val durationMs: Long,
    val result: TaskState,
    val failureReason: String? = null,
    val timestampMs: Long = System.currentTimeMillis(),
)

data class TaskExecutionSnapshot(
    val spec: TaskSpec,
    val state: TaskState,
    val progress: Float = 0f,
    val sanitizedOutput: String = "",
    val auditEntry: TaskAuditEntry? = null,
    val proposedChangeset: ProjectChangeset? = null,
    val approvalBindingHash: String? = null,
    val failureReason: String? = null,
)
