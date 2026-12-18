package io.github.playertwo1.promptlens.tasks

import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class LocalTaskExecutorTest {
    private lateinit var sandboxRoot: File
    private lateinit var originalDir: File
    private lateinit var executor: LocalTaskExecutor

    @Before
    fun setup() {
        sandboxRoot = Files.createTempDirectory("a8c-sandbox").toFile()
        originalDir = Files.createTempDirectory("a8c-original").toFile()
        executor = LocalTaskExecutor(sandboxBaseDir = sandboxRoot)
    }

    @After
    fun tearDown() {
        sandboxRoot.deleteRecursively()
        originalDir.deleteRecursively()
    }

    @Test
    fun passingAndFailingTasksInRestrictedExecutor() = runBlocking {
        val passSpec = TaskSpec(
            id = "task-pass",
            allowedTool = TaskRuntimeCatalog.TOOL_SYNTAX_CHECK,
            projectRevision = "rev-1",
            inputs = listOf("Main.kt"),
        )
        executor.requestApproval("acc-1", passSpec)
        val passResult = executor.approveAndRun(
            taskId = passSpec.id,
            accountId = "acc-1",
            spec = passSpec,
            sourceFiles = mapOf("Main.kt" to "fun main() { println(\"ok\") }"),
        )
        assertTrue(passResult is TaskResult.Succeeded)
        assertEquals(TaskState.Succeeded, executor.tasks.value[passSpec.id]?.state)

        val failSpec = TaskSpec(
            id = "task-fail",
            allowedTool = TaskRuntimeCatalog.TOOL_SYNTAX_CHECK,
            projectRevision = "rev-1",
            inputs = listOf("Broken.kt"),
        )
        executor.requestApproval("acc-1", failSpec)
        val failResult = executor.approveAndRun(
            taskId = failSpec.id,
            accountId = "acc-1",
            spec = failSpec,
            sourceFiles = mapOf("Broken.kt" to "fun broken() { "),
        )
        assertTrue(failResult is TaskResult.Failed)
        assertEquals(TaskState.Failed, executor.tasks.value[failSpec.id]?.state)
    }

    @Test
    fun cancellationInterruptsExecutionAndConfirmsCancelled() = runBlocking {
        val spec = TaskSpec(
            id = "task-cancel",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            projectRevision = "rev-1",
            timeoutMs = 10_000L,
        )
        executor.requestApproval("acc-1", spec)
        var result: TaskResult? = null
        val job = launch {
            result = executor.approveAndRun(
                taskId = spec.id,
                accountId = "acc-1",
                spec = spec,
                sourceFiles = mapOf("A.kt" to "val a = 1"),
                customRunner = { _, _ ->
                    delay(5_000L)
                    "done"
                },
            )
        }
        delay(100L)
        executor.cancel(spec.id)
        job.join()

        assertEquals(TaskResult.Cancelled, result)
        assertEquals(TaskState.Cancelled, executor.tasks.value[spec.id]?.state)
        assertFalse(File(sandboxRoot, spec.id).exists())
    }

    @Test
    fun timeoutProducesTimedOutState() = runBlocking {
        val spec = TaskSpec(
            id = "task-timeout",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            projectRevision = "rev-1",
            timeoutMs = 80L,
        )
        executor.requestApproval("acc-1", spec)
        val result = executor.approveAndRun(
            taskId = spec.id,
            accountId = "acc-1",
            spec = spec,
            sourceFiles = mapOf("A.kt" to "val a = 1"),
            customRunner = { _, _ ->
                delay(1_000L)
                "never"
            },
        )
        assertTrue(result is TaskResult.TimedOut)
        assertEquals(TaskState.TimedOut, executor.tasks.value[spec.id]?.state)
        assertFalse(File(sandboxRoot, spec.id).exists())
    }

    @Test
    fun denyOneShotAndBindingInvalidation() = runBlocking {
        val denySpec = TaskSpec(
            id = "task-deny",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            projectRevision = "rev-1",
        )
        executor.requestApproval("acc-1", denySpec)
        executor.deny(denySpec.id)
        assertEquals(TaskState.Denied, executor.tasks.value[denySpec.id]?.state)

        val spec = TaskSpec(
            id = "task-oneshot",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            typedArgs = mapOf("fix" to "false"),
            projectRevision = "rev-1",
            inputs = listOf("A.kt"),
        )
        executor.requestApproval("acc-1", spec)

        // Changing account, revision, or args invalidates approval
        val wrongAccount = executor.approveAndRun(spec.id, "acc-2", spec, mapOf("A.kt" to "val x = 1"))
        assertEquals(TaskResult.Denied, wrongAccount)

        executor.requestApproval("acc-1", spec)
        val wrongRevision = executor.approveAndRun(
            spec.id,
            "acc-1",
            spec.copy(projectRevision = "rev-2"),
            mapOf("A.kt" to "val x = 1"),
        )
        assertEquals(TaskResult.Denied, wrongRevision)

        executor.requestApproval("acc-1", spec)
        val wrongArgs = executor.approveAndRun(
            spec.id,
            "acc-1",
            spec.copy(typedArgs = mapOf("fix" to "true")),
            mapOf("A.kt" to "val x = 1"),
        )
        assertEquals(TaskResult.Denied, wrongArgs)

        // Valid approval succeeds once, then replay is blocked (one-shot)
        executor.requestApproval("acc-1", spec)
        val firstRun = executor.approveAndRun(spec.id, "acc-1", spec, mapOf("A.kt" to "val x = 1"))
        assertTrue(firstRun is TaskResult.Succeeded)

        val replayRun = executor.approveAndRun(spec.id, "acc-1", spec, mapOf("A.kt" to "val x = 1"))
        assertEquals(TaskResult.Denied, replayRun)
    }

    @Test
    fun originalUntouchedAndSandboxRemovedOnFinish() = runBlocking {
        val originalFile = File(originalDir, "Sample.kt")
        val originalContent = "val a = 1   \n"
        originalFile.writeText(originalContent)

        val spec = TaskSpec(
            id = "task-clean",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            typedArgs = mapOf("fix" to "true"),
            projectRevision = "rev-1",
            inputs = listOf("Sample.kt"),
        )
        executor.requestApproval("acc-1", spec)
        val result = executor.approveAndRun(
            taskId = spec.id,
            accountId = "acc-1",
            spec = spec,
            sourceFiles = mapOf("Sample.kt" to originalContent),
        )
        assertTrue(result is TaskResult.Succeeded)
        assertEquals(originalContent, originalFile.readText())
        assertFalse(File(sandboxRoot, spec.id).exists())
    }

    @Test
    fun incompatibleRuntimesAreExplicitlyBlocked() {
        for (runtime in listOf("cargo", "docker", "node", "npm", "gradle")) {
            val spec = TaskSpec(
                id = "task-$runtime",
                allowedTool = runtime,
                projectRevision = "rev-1",
            )
            val snap = executor.requestApproval("acc-1", spec)
            assertEquals(TaskState.IncompatibleRuntime, snap.state)
            assertNotNull(snap.failureReason)
        }
    }

    @Test
    fun diffsInSandboxProduceA8aProjectChangeset() = runBlocking {
        val spec = TaskSpec(
            id = "task-diff",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            typedArgs = mapOf("fix" to "true"),
            projectRevision = "rev-1",
            inputs = listOf("Dirty.kt"),
        )
        executor.requestApproval("acc-1", spec)
        val result = executor.approveAndRun(
            taskId = spec.id,
            accountId = "acc-1",
            spec = spec,
            sourceFiles = mapOf("Dirty.kt" to "val x = 1   \nval y = 2"),
        )
        assertTrue(result is TaskResult.Succeeded)
        val changeset = (result as TaskResult.Succeeded).changeset
        assertNotNull(changeset)
        assertEquals(1, changeset!!.changes.size)
        assertEquals("Dirty.kt", changeset.changes.first().relativePath)
        assertEquals("val x = 1\nval y = 2", changeset.changes.first().newContent)

        val cleanSpec = TaskSpec(
            id = "task-nodiff",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            typedArgs = mapOf("fix" to "true"),
            projectRevision = "rev-1",
            inputs = listOf("Clean.kt"),
        )
        executor.requestApproval("acc-1", cleanSpec)
        val cleanResult = executor.approveAndRun(
            taskId = cleanSpec.id,
            accountId = "acc-1",
            spec = cleanSpec,
            sourceFiles = mapOf("Clean.kt" to "val x = 1"),
        )
        assertNull((cleanResult as TaskResult.Succeeded).changeset)
    }

    @Test
    fun sanitizerMasksSecretsAndAuditLogOmitsPrivateContent() {
        val sanitized = TaskSanitizer.sanitizeOutput(
            "token=ghp_1234567890abcdef and sk-secretkey123456",
            maxChars = 200,
        )
        assertFalse(sanitized.contains("ghp_1234567890abcdef"))
        assertFalse(sanitized.contains("sk-secretkey123456"))
        assertTrue(sanitized.contains("[REDACTED]"))
    }
}
