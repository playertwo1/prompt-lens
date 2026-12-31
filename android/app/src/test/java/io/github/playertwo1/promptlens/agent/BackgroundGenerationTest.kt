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
        assertTrue(generation.busy("a"))
        assertNull(generation.consume("a"))

        gate.complete("pronto")
        advanceUntilIdle()

        assertFalse(generation.busy("a"))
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
        assertFalse(generation.busy("a"))
        assertEquals("erro", generation.consume("a"))
    }

    @Test
    fun cancelStopsTheWorkAndPublishesNothing() = runTest {
        val generation = generation()
        val gate = CompletableDeferred<String>()
        var finished = false
        generation.start("a") { gate.await().also { finished = true } }
        advanceUntilIdle()

        generation.cancel("a")
        gate.complete("tarde")
        advanceUntilIdle()

        assertFalse(finished)
        assertFalse(generation.busy("a"))
        assertNull(generation.consume("a"))
    }

    @Test
    fun sameRequestIsRefusedAndAnotherOneKeepsBothResults() = runTest {
        val generation = generation()
        val first = CompletableDeferred<String>()
        generation.start("plano-a") { first.await() }
        assertFalse(generation.start("plano-a") { "duplicado" })
        assertTrue(generation.start("plano-b") { "de b" })
        advanceUntilIdle()
        assertTrue("o outro pedido não interrompe este", generation.busy("plano-a"))

        first.complete("de a")
        advanceUntilIdle()
        assertTrue(generation.start("plano-c") { "de c" })
        advanceUntilIdle()

        assertEquals("de a", generation.consume("plano-a"))
        assertEquals("de b", generation.consume("plano-b"))
        assertEquals("de c", generation.consume("plano-c"))
    }

    @Test
    fun partialTextIsVisibleUntilTheResultAndIgnoredAfterCancel() = runTest {
        val generation = generation()
        val gate = CompletableDeferred<String>()
        lateinit var late: (String) -> Unit
        generation.start("a") { publish ->
            late = publish
            publish("come")
            gate.await()
        }
        advanceUntilIdle()
        assertEquals("come", generation.state.value["a"]?.partial)

        generation.cancel("a")
        late("tarde")
        assertTrue(generation.state.value.isEmpty())
    }

    private fun BackgroundGeneration<String>.busy(key: String) = state.value[key]?.busy == true
}
