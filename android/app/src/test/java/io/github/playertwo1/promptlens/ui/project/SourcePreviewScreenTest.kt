package io.github.playertwo1.promptlens.ui.project

import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.editor.estimateTokens
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SourcePreviewScreenTest {
    @Test
    fun estimateSourceTokensRunsOffCallerThreadAndMatchesExactBpeCounts() = runBlocking {
        val callerThreadName = Thread.currentThread().name
        val sample = "Previewing a large document excerpt with code: fn main() { println!(\"ok\"); }"

        var workerThreadNameO200k: String? = null
        val o200k = estimateSourceTokens(
            text = sample,
            tokenEncoding = TokenEncoding.O200kBase,
            estimator = { text, encoding ->
                workerThreadNameO200k = Thread.currentThread().name
                estimateTokens(text, encoding)
            },
        )
        assertNotEquals(callerThreadName, workerThreadNameO200k)
        assertEquals(estimateTokens(sample, TokenEncoding.O200kBase), o200k)

        var workerThreadNameCl100k: String? = null
        val cl100k = estimateSourceTokens(
            text = sample,
            tokenEncoding = TokenEncoding.Cl100kBase,
            estimator = { text, encoding ->
                workerThreadNameCl100k = Thread.currentThread().name
                estimateTokens(text, encoding)
            },
        )
        assertNotEquals(callerThreadName, workerThreadNameCl100k)
        assertEquals(estimateTokens(sample, TokenEncoding.Cl100kBase), cl100k)
    }

    @Test
    fun sourceBudgetDisplayShowsPlaceholderAndNeverFlagsOverBudgetWhileNull() {
        val pending = sourceBudgetDisplay(
            tokens = null,
            targetingEditor = true,
            editorBudget = 0,
        )
        assertNull(pending.tokens)
        assertFalse(pending.overBudget)
    }

    @Test
    fun sourceBudgetDisplayUpdatesOverBudgetStateWhenTokensArrive() {
        val withinBudget = sourceBudgetDisplay(
            tokens = 500,
            targetingEditor = true,
            editorBudget = 1_000,
        )
        assertEquals(500, withinBudget.tokens)
        assertFalse(withinBudget.overBudget)

        val overEditorBudget = sourceBudgetDisplay(
            tokens = 1_500,
            targetingEditor = true,
            editorBudget = 1_000,
        )
        assertEquals(1_500, overEditorBudget.tokens)
        assertTrue(overEditorBudget.overBudget)

        val chatDestination = sourceBudgetDisplay(
            tokens = 1_500,
            targetingEditor = false,
            editorBudget = 1_000,
        )
        assertEquals(1_500, chatDestination.tokens)
        assertFalse(chatDestination.overBudget)
    }
}
