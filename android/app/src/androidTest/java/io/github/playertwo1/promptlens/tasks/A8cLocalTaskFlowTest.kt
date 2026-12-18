package io.github.playertwo1.promptlens.tasks

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class A8cLocalTaskFlowTest {
    private lateinit var sandboxRoot: File
    private lateinit var originalDir: File
    private lateinit var executor: LocalTaskExecutor

    @Before
    fun setup() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        sandboxRoot = File(context.cacheDir, "task_sandbox_test")
        originalDir = File(context.cacheDir, "task_original_test").apply { mkdirs() }
        executor = LocalTaskExecutor(sandboxBaseDir = sandboxRoot)
    }

    @After
    fun tearDown() {
        sandboxRoot.deleteRecursively()
        originalDir.deleteRecursively()
    }

    @Test
    fun deviceExecutionPassFailCancelTimeoutDenyAndOriginalIntact() = runBlocking {
        val originalFile = File(originalDir, "Main.kt")
        val originalContent = "fun main() { }\n"
        originalFile.writeText(originalContent)

        // 1. Passing task
        val passSpec = TaskSpec(
            id = "dev-pass",
            allowedTool = TaskRuntimeCatalog.TOOL_SYNTAX_CHECK,
            projectRevision = "rev-1",
            inputs = listOf("Main.kt"),
        )
        executor.requestApproval("acc-1", passSpec)
        val passResult = executor.approveAndRun(
            taskId = passSpec.id,
            accountId = "acc-1",
            spec = passSpec,
            sourceFiles = mapOf("Main.kt" to originalContent),
        )
        assertTrue(passResult is TaskResult.Succeeded)
        assertEquals(originalContent, originalFile.readText())
        assertFalse(File(sandboxRoot, passSpec.id).exists())

        // 2. Failing task
        val failSpec = TaskSpec(
            id = "dev-fail",
            allowedTool = TaskRuntimeCatalog.TOOL_SYNTAX_CHECK,
            projectRevision = "rev-1",
            inputs = listOf("Broken.kt"),
        )
        executor.requestApproval("acc-1", failSpec)
        val failResult = executor.approveAndRun(
            taskId = failSpec.id,
            accountId = "acc-1",
            spec = failSpec,
            sourceFiles = mapOf("Broken.kt" to "fun broken() {"),
        )
        assertTrue(failResult is TaskResult.Failed)

        // 3. Cancellation
        val cancelSpec = TaskSpec(
            id = "dev-cancel",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            projectRevision = "rev-1",
            timeoutMs = 10_000L,
        )
        executor.requestApproval("acc-1", cancelSpec)
        var cancelResult: TaskResult? = null
        val job = launch {
            cancelResult = executor.approveAndRun(
                taskId = cancelSpec.id,
                accountId = "acc-1",
                spec = cancelSpec,
                sourceFiles = mapOf("Main.kt" to originalContent),
                customRunner = { _, _ ->
                    delay(5_000L)
                    "done"
                },
            )
        }
        delay(100L)
        executor.cancel(cancelSpec.id)
        job.join()
        assertEquals(TaskResult.Cancelled, cancelResult)

        // 4. Timeout
        val timeoutSpec = TaskSpec(
            id = "dev-timeout",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            projectRevision = "rev-1",
            timeoutMs = 80L,
        )
        executor.requestApproval("acc-1", timeoutSpec)
        val timeoutResult = executor.approveAndRun(
            taskId = timeoutSpec.id,
            accountId = "acc-1",
            spec = timeoutSpec,
            sourceFiles = mapOf("Main.kt" to originalContent),
            customRunner = { _, _ ->
                delay(1_000L)
                "never"
            },
        )
        assertTrue(timeoutResult is TaskResult.TimedOut)

        // 5. Denied action
        val denySpec = TaskSpec(
            id = "dev-deny",
            allowedTool = TaskRuntimeCatalog.TOOL_FORMAT_CHECK,
            projectRevision = "rev-1",
        )
        executor.requestApproval("acc-1", denySpec)
        executor.deny(denySpec.id)
        assertEquals(TaskState.Denied, executor.tasks.value[denySpec.id]?.state)
    }
}
