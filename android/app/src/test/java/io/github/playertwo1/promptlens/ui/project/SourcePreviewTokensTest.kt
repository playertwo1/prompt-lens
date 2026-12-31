package io.github.playertwo1.promptlens.ui.project

import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.editor.estimateTokens
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference

class SourcePreviewTokensTest {
    @Test
    fun estimateSourcePreviewTokensRunsOffCallerThreadAndMatchesSyncCount() = runBlocking {
        val callerThread = Thread.currentThread().name
        val workerThread = AtomicReference<String>()
        val executor = Executors.newSingleThreadExecutor { runnable ->
            Thread(
                {
                    workerThread.set(Thread.currentThread().name)
                    runnable.run()
                },
                "source-preview-bpe-worker",
            )
        }
        val dispatcher = executor.asCoroutineDispatcher()
        try {
            val sample = "fun main() { println(\"hello world\") }\n".repeat(40)
            val asyncCount = estimateSourcePreviewTokens(sample, TokenEncoding.O200kBase, dispatcher)
            assertEquals("source-preview-bpe-worker", workerThread.get())
            assertNotEquals(callerThread, workerThread.get())
            assertEquals(estimateTokens(sample, TokenEncoding.O200kBase), asyncCount)
        } finally {
            dispatcher.close()
        }
    }

    @Test
    fun isSourceOverBudgetStaysFalseWhileTokensAreNull() {
        assertFalse(isSourceOverBudget(tokens = null, destinationIsEditor = true, budget = 100))
        assertFalse(isSourceOverBudget(tokens = 50, destinationIsEditor = true, budget = 100))
        assertTrue(isSourceOverBudget(tokens = 101, destinationIsEditor = true, budget = 100))
        assertFalse(isSourceOverBudget(tokens = 500, destinationIsEditor = false, budget = 100))
    }
}
