package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class BackgroundGenerationTest {

    private fun TestScope.generation() = BackgroundGeneration<String>(this) { "erro" }

    @Test
    fun finishesWithoutACollectorAndDeliversExactlyOnce() = runTest {
        val generation = generation()
        val gate = CompletableDeferred<String>()
        assertTrue(generation.start("a") { gate.await() })
        advanceUntilIdle()
        assertTrue(generation.state.value.busy)
        assertNull(generation.consume("a"))

        gate.complete("pronto")
        advanceUntilIdle()

        assertFalse(generation.state.value.busy)
        assertNull("outro pedido não recebe o resultado", generation.consume("b"))
        assertEquals("pronto", generation.consume("a"))
        assertNull(generation.consume("a"))
    }

    @Test
    fun errorsAreDeliveredIncludingAnInnerTimeout() = runTest {
        val generation = generation()
        generation.start("a") { error("falhou") }
        advanceUntilIdle()
        assertEquals("erro", generation.consume("a"))

        generation.start("a") { withTimeout(1) { CompletableDeferred<String>().await() } }
        advanceUntilIdle()
        assertFalse(generation.state.value.busy)
        assertEquals("erro", generation.consume("a"))
    }

    @Test
    fun cancelStopsTheWorkAndPublishesNothing() = runTest {
        val generation = generation()
        val gate = CompletableDeferred<String>()
        var finished = false
        generation.start("a") { gate.await().also { finished = true } }
        advanceUntilIdle()

        generation.cancel()
        gate.complete("tarde")
        advanceUntilIdle()

        assertFalse(finished)
        assertFalse(generation.state.value.busy)
        assertNull(generation.consume("a"))
    }

    @Test
    fun sameRequestIsRefusedAndAnotherOneReplacesIt() = runTest {
        val generation = generation()
        val first = CompletableDeferred<String>()
        val second = CompletableDeferred<String>()
        generation.start("plano-a") { first.await() }
        assertFalse(generation.start("plano-a") { "duplicado" })
        assertTrue(generation.start("plano-b") { second.await() })

        first.complete("de a")
        second.complete("de b")
        advanceUntilIdle()

        assertNull(generation.consume("plano-a"))
        assertEquals("de b", generation.consume("plano-b"))
    }
}
