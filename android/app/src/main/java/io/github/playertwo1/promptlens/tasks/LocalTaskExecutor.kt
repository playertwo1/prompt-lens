package io.github.playertwo1.promptlens.tasks

import io.github.playertwo1.promptlens.project.FileChange
import io.github.playertwo1.promptlens.project.ProjectChangeset
import io.github.playertwo1.promptlens.project.sha256Hex
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout

/**
 * Executor local restrito e reproduzível para tarefas compatíveis com Android (A8c.1 - A8c.5).
 * Executa apenas ferramentas em Kotlin puro in-process sobre cópia descartável em [sandboxBaseDir],
 * sem tokens, sem rede e sem shell irrestrito.
 */
private class TaskTimeoutException : Exception()

class LocalTaskExecutor(
    private val sandboxBaseDir: File,
    private val dispatcher: CoroutineDispatcher = Dispatchers.Default,
) {
    private val _tasks = MutableStateFlow<Map<String, TaskExecutionSnapshot>>(emptyMap())
    val tasks: StateFlow<Map<String, TaskExecutionSnapshot>> = _tasks.asStateFlow()

    private val _auditLog = MutableStateFlow<List<TaskAuditEntry>>(emptyList())
    val auditLog: StateFlow<List<TaskAuditEntry>> = _auditLog.asStateFlow()

    private val consumedApprovals = ConcurrentHashMap.newKeySet<String>()
    private val activeJobs = ConcurrentHashMap<String, Job>()

    fun requestApproval(accountId: String, spec: TaskSpec): TaskExecutionSnapshot {
        val runtime = TaskRuntimeCatalog.resolve(spec.allowedTool)
        if (runtime == null || runtime.status == TaskRuntimeStatus.INCOMPATIBLE) {
            val reason = runtime?.limitationReason
                ?: "Ferramenta '${spec.allowedTool}' não está no catálogo de runtimes compatíveis com Android."
            val audit = TaskAuditEntry(
                taskId = spec.id,
                tool = spec.allowedTool,
                durationMs = 0L,
                result = TaskState.IncompatibleRuntime,
                failureReason = reason,
            )
            val snapshot = TaskExecutionSnapshot(
                spec = spec,
                state = TaskState.IncompatibleRuntime,
                progress = 1f,
                sanitizedOutput = TaskSanitizer.sanitizeOutput(reason, spec.maxOutputChars),
                auditEntry = audit,
                failureReason = reason,
            )
            _tasks.update { it + (spec.id to snapshot) }
            _auditLog.update { it + audit }
            return snapshot
        }

        val bindingHash = spec.approvalBindingHash(accountId)
        val snapshot = TaskExecutionSnapshot(
            spec = spec,
            state = TaskState.AwaitingApproval,
            progress = 0f,
            approvalBindingHash = bindingHash,
        )
        _tasks.update { it + (spec.id to snapshot) }
        return snapshot
    }

    fun deny(taskId: String) {
        val current = _tasks.value[taskId] ?: return
        if (current.state.isTerminal) return
        val audit = TaskAuditEntry(
            taskId = taskId,
            tool = current.spec.allowedTool,
            durationMs = 0L,
            result = TaskState.Denied,
            failureReason = "Ação recusada pelo usuário.",
        )
        _tasks.update {
            it + (
                taskId to current.copy(
                    state = TaskState.Denied,
                    progress = 1f,
                    auditEntry = audit,
                    failureReason = "Ação recusada pelo usuário.",
                )
            )
        }
        _auditLog.update { it + audit }
    }

    fun cancel(taskId: String) {
        val current = _tasks.value[taskId] ?: return
        if (current.state.isTerminal) return
        _tasks.update { it + (taskId to current.copy(state = TaskState.Cancelling)) }
        activeJobs[taskId]?.cancel()
    }

    fun markInterrupted(taskId: String, reason: String = "Execução interrompida inesperadamente.") {
        val current = _tasks.value[taskId] ?: return
        if (current.state.isTerminal) return
        val audit = TaskAuditEntry(
            taskId = taskId,
            tool = current.spec.allowedTool,
            durationMs = 0L,
            result = TaskState.Interrupted,
            failureReason = reason,
        )
        _tasks.update {
            it + (
                taskId to current.copy(
                    state = TaskState.Interrupted,
                    progress = 1f,
                    auditEntry = audit,
                    failureReason = reason,
                )
            )
        }
        _auditLog.update { it + audit }
    }

    suspend fun approveAndRun(
        taskId: String,
        accountId: String,
        spec: TaskSpec,
        sourceFiles: Map<String, String>,
        projectId: String = "local",
        sessionId: String = "task-session",
        customRunner: (suspend (File, TaskSpec) -> String)? = null,
    ): TaskResult {
        val current = _tasks.value[taskId]
        val expectedHash = spec.approvalBindingHash(accountId)

        if (current == null ||
            current.approvalBindingHash != expectedHash ||
            !consumedApprovals.add(expectedHash)
        ) {
            val reason = "Aprovação inválida, expirada ou já utilizada (one-shot)."
            val audit = TaskAuditEntry(
                taskId = taskId,
                tool = spec.allowedTool,
                durationMs = 0L,
                result = TaskState.Denied,
                failureReason = reason,
            )
            _tasks.update {
                it + (
                    taskId to (current ?: TaskExecutionSnapshot(spec = spec, state = TaskState.Denied)).copy(
                        state = TaskState.Denied,
                        progress = 1f,
                        auditEntry = audit,
                        failureReason = reason,
                    )
                )
            }
            _auditLog.update { it + audit }
            return TaskResult.Denied
        }

        val startMs = System.currentTimeMillis()
        val sandboxDir = File(sandboxBaseDir, spec.id)

        _tasks.update {
            it + (taskId to current.copy(state = TaskState.Running, progress = 0.1f))
        }

        return try {
            withContext(dispatcher) {
                coroutineScope {
                    val job = launch {
                        // Tracked for explicit cancellation
                    }
                    job.cancel()
                    activeJobs[taskId] = coroutineContext[Job]!!

                    prepareSandbox(sandboxDir, sourceFiles)
                    _tasks.update {
                        val snap = it[taskId] ?: current
                        it + (taskId to snap.copy(progress = 0.35f))
                    }

                    val rawOutput = kotlinx.coroutines.withTimeoutOrNull(spec.timeoutMs) {
                        ensureActive()
                        if (customRunner != null) {
                            customRunner(sandboxDir, spec)
                        } else {
                            runBuiltInTool(sandboxDir, spec)
                        }
                    } ?: throw TaskTimeoutException()

                    val changeset = computeChangeset(
                        taskId = taskId,
                        projectId = projectId,
                        sessionId = sessionId,
                        sourceFiles = sourceFiles,
                        sandboxDir = sandboxDir,
                    )

                    val durationMs = System.currentTimeMillis() - startMs
                    val sanitized = TaskSanitizer.sanitizeOutput(rawOutput, spec.maxOutputChars)
                    val audit = TaskAuditEntry(
                        taskId = taskId,
                        tool = spec.allowedTool,
                        durationMs = durationMs,
                        result = TaskState.Succeeded,
                    )
                    _tasks.update {
                        val snap = it[taskId] ?: current
                        it + (
                            taskId to snap.copy(
                                state = TaskState.Succeeded,
                                progress = 1f,
                                sanitizedOutput = sanitized,
                                auditEntry = audit,
                                proposedChangeset = changeset,
                            )
                        )
                    }
                    _auditLog.update { it + audit }
                    TaskResult.Succeeded(output = sanitized, changeset = changeset)
                }
            }
        } catch (_: TaskTimeoutException) {
            val durationMs = System.currentTimeMillis() - startMs
            val msg = "Tempo limite excedido (${spec.timeoutMs} ms)."
            val audit = TaskAuditEntry(
                taskId = taskId,
                tool = spec.allowedTool,
                durationMs = durationMs,
                result = TaskState.TimedOut,
                failureReason = msg,
            )
            _tasks.update {
                val snap = it[taskId] ?: current
                it + (
                    taskId to snap.copy(
                        state = TaskState.TimedOut,
                        progress = 1f,
                        sanitizedOutput = msg,
                        auditEntry = audit,
                        failureReason = msg,
                    )
                )
            }
            _auditLog.update { it + audit }
            TaskResult.TimedOut(msg)
        } catch (_: CancellationException) {
            val durationMs = System.currentTimeMillis() - startMs
            val msg = "Execução cancelada pelo usuário."
            val audit = TaskAuditEntry(
                taskId = taskId,
                tool = spec.allowedTool,
                durationMs = durationMs,
                result = TaskState.Cancelled,
                failureReason = msg,
            )
            _tasks.update {
                val snap = it[taskId] ?: current
                it + (
                    taskId to snap.copy(
                        state = TaskState.Cancelled,
                        progress = 1f,
                        sanitizedOutput = msg,
                        auditEntry = audit,
                        failureReason = msg,
                    )
                )
            }
            _auditLog.update { it + audit }
            TaskResult.Cancelled
        } catch (ex: TaskToolFailureException) {
            val durationMs = System.currentTimeMillis() - startMs
            val sanitized = TaskSanitizer.sanitizeOutput(ex.output, spec.maxOutputChars)
            val audit = TaskAuditEntry(
                taskId = taskId,
                tool = spec.allowedTool,
                durationMs = durationMs,
                result = TaskState.Failed,
                failureReason = ex.reason,
            )
            _tasks.update {
                val snap = it[taskId] ?: current
                it + (
                    taskId to snap.copy(
                        state = TaskState.Failed,
                        progress = 1f,
                        sanitizedOutput = sanitized,
                        auditEntry = audit,
                        failureReason = ex.reason,
                    )
                )
            }
            _auditLog.update { it + audit }
            TaskResult.Failed(reason = ex.reason, output = sanitized)
        } catch (ex: Throwable) {
            val durationMs = System.currentTimeMillis() - startMs
            val reason = ex.message ?: "Erro inesperado durante execução."
            val audit = TaskAuditEntry(
                taskId = taskId,
                tool = spec.allowedTool,
                durationMs = durationMs,
                result = TaskState.Interrupted,
                failureReason = reason,
            )
            _tasks.update {
                val snap = it[taskId] ?: current
                it + (
                    taskId to snap.copy(
                        state = TaskState.Interrupted,
                        progress = 1f,
                        auditEntry = audit,
                        failureReason = reason,
                    )
                )
            }
            _auditLog.update { it + audit }
            TaskResult.Interrupted(reason)
        } finally {
            activeJobs.remove(taskId)
            sandboxDir.deleteRecursively()
        }
    }

    private fun prepareSandbox(sandboxDir: File, sourceFiles: Map<String, String>) {
        if (sandboxDir.exists()) {
            sandboxDir.deleteRecursively()
        }
        sandboxDir.mkdirs()
        for ((relativePath, content) in sourceFiles) {
            validateRelativePath(relativePath)
            val target = File(sandboxDir, relativePath)
            target.parentFile?.mkdirs()
            target.writeText(content)
        }
    }

    private fun validateRelativePath(relativePath: String) {
        require(relativePath.isNotBlank()) { "Caminho relativo vazio." }
        require(!relativePath.startsWith("/") && !relativePath.startsWith("\\")) {
            "Caminho absoluto não permitido no sandbox: $relativePath"
        }
        require(!relativePath.split('/', '\\').contains("..")) {
            "Path traversal não permitido no sandbox: $relativePath"
        }
    }

    private suspend fun runBuiltInTool(sandboxDir: File, spec: TaskSpec): String {
        val targetPaths = if (spec.inputs.isNotEmpty()) {
            spec.inputs
        } else {
            sandboxDir.walkTopDown()
                .filter { it.isFile }
                .map { it.relativeTo(sandboxDir).path.replace('\\', '/') }
                .toList()
        }

        return when (spec.allowedTool) {
            TaskRuntimeCatalog.TOOL_FORMAT_CHECK -> runFormatCheck(sandboxDir, targetPaths, spec.typedArgs)
            TaskRuntimeCatalog.TOOL_SYNTAX_CHECK -> runSyntaxCheck(sandboxDir, targetPaths)
            TaskRuntimeCatalog.TOOL_ASSERTION_CHECK -> runAssertionCheck(sandboxDir, targetPaths, spec.typedArgs)
            else -> throw TaskToolFailureException("Ferramenta não suportada: ${spec.allowedTool}", "")
        }
    }

    private fun runFormatCheck(
        sandboxDir: File,
        paths: List<String>,
        typedArgs: Map<String, String>,
    ): String {
        val fix = typedArgs["fix"]?.toBooleanStrictOrNull() ?: false
        val issues = mutableListOf<String>()
        for (path in paths) {
            validateRelativePath(path)
            val file = File(sandboxDir, path)
            if (!file.exists()) continue
            val original = file.readText()
            val lines = original.lines()
            val hasTrailingSpaces = lines.any { it.endsWith(" ") || it.endsWith("\t") }
            if (hasTrailingSpaces) {
                if (fix) {
                    val fixed = lines.joinToString("\n") { it.trimEnd(' ', '\t') }
                    file.writeText(fixed)
                    issues.add("$path: espaços finais removidos")
                } else {
                    issues.add("$path: contém espaços em branco no final da linha")
                }
            }
        }
        if (!fix && issues.isNotEmpty()) {
            throw TaskToolFailureException(
                reason = "Falha na verificação de formato (${issues.size} arquivo(s)).",
                output = issues.joinToString("\n"),
            )
        }
        return if (issues.isEmpty()) {
            "Formato OK (${paths.size} arquivo(s) verificado(s))."
        } else {
            "Formato corrigido na cópia descartável:\n" + issues.joinToString("\n")
        }
    }

    private fun runSyntaxCheck(sandboxDir: File, paths: List<String>): String {
        val errors = mutableListOf<String>()
        for (path in paths) {
            validateRelativePath(path)
            val file = File(sandboxDir, path)
            if (!file.exists()) continue
            val content = file.readText()
            var braces = 0
            var parens = 0
            for (ch in content) {
                when (ch) {
                    '{' -> braces++
                    '}' -> braces--
                    '(' -> parens++
                    ')' -> parens--
                }
                if (braces < 0 || parens < 0) break
            }
            if (braces != 0 || parens != 0) {
                errors.add("$path: delimitadores desbalanceados (chaves=$braces, parênteses=$parens)")
            }
        }
        if (errors.isNotEmpty()) {
            throw TaskToolFailureException(
                reason = "Erro de sintaxe em ${errors.size} arquivo(s).",
                output = errors.joinToString("\n"),
            )
        }
        return "Sintaxe OK (${paths.size} arquivo(s) verificado(s))."
    }

    private fun runAssertionCheck(
        sandboxDir: File,
        paths: List<String>,
        typedArgs: Map<String, String>,
    ): String {
        val expectedText = typedArgs["contains"]
        val failures = mutableListOf<String>()
        for (path in paths) {
            validateRelativePath(path)
            val file = File(sandboxDir, path)
            if (!file.exists()) {
                failures.add("$path: arquivo ausente")
                continue
            }
            val content = file.readText()
            if (expectedText != null && !content.contains(expectedText)) {
                failures.add("$path: asserção falhou (não contém '$expectedText')")
            }
        }
        if (failures.isNotEmpty()) {
            throw TaskToolFailureException(
                reason = "Asserções falharam (${failures.size}).",
                output = failures.joinToString("\n"),
            )
        }
        return "Asserções OK (${paths.size} arquivo(s) verificado(s))."
    }

    private fun computeChangeset(
        taskId: String,
        projectId: String,
        sessionId: String,
        sourceFiles: Map<String, String>,
        sandboxDir: File,
    ): ProjectChangeset? {
        val changes = mutableListOf<FileChange>()
        for ((relativePath, originalContent) in sourceFiles) {
            val sandboxFile = File(sandboxDir, relativePath)
            if (!sandboxFile.exists()) continue
            val newContent = sandboxFile.readText()
            if (newContent != originalContent) {
                changes.add(
                    FileChange(
                        relativePath = relativePath,
                        originalContent = originalContent,
                        originalHash = sha256Hex(originalContent),
                        newContent = newContent,
                        rationale = "Diferença produzida pela tarefa local $taskId",
                    ),
                )
            }
        }
        if (changes.isEmpty()) return null
        return ProjectChangeset(
            id = "task-changeset-$taskId",
            projectId = projectId,
            sessionId = sessionId,
            changes = changes,
        )
    }

    private class TaskToolFailureException(
        val reason: String,
        val output: String,
    ) : Exception(reason)
}
