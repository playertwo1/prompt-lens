package io.github.playertwo1.promptlens.editor

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime

@OptIn(ExperimentalCoroutinesApi::class)
class EditorSessionFreshReaderTest {

    private class ScriptedImprover : PromptImprover {
        override val source: ResultSource = ResultSource.Synthetic
        var gate = CompletableDeferred<Unit>()
        var freshReaderGate: CompletableDeferred<Unit>? = null
        var freshReaderResponse: String = "resposta do leitor novo"

        override suspend fun improve(payload: PreparedPayload): ImprovedText {
            gate.await()
            return ImprovedText("resultado para: ${payload.request}", source)
        }

        override suspend fun runFreshReader(candidate: String): String {
            freshReaderGate?.await()
            return freshReaderResponse
        }
    }

    private fun TestScope.session(improver: PromptImprover): EditorSession {
        var n = 0
        return EditorSession(
            scope = this,
            improver = improver,
            newId = { "id-${++n}" },
            payloadDispatcher = StandardTestDispatcher(testScheduler),
            payloadBuilder = PayloadBuilder(variables = { phoneVariables(LocalDateTime.of(2026, 12, 16, 10, 0)) }),
        )
    }

    @Test
    fun freshReaderCancelledByEditDismissAcceptImproveAndInvalidate() = runTest {
        val actions: List<Pair<String, (EditorSession) -> Unit>> = listOf(
            "editResult" to { s -> s.editResult("edited result") },
            "dismissResult" to { s -> s.dismissResult() },
            "acceptResult" to { s -> s.acceptResult() },
            "improve" to { s ->
                s.updateText("outro pedido")
                s.improve()
            },
            "invalidate" to { s -> s.updateText("texto alterado invalida resultado") },
        )
        for ((name, trigger) in actions) {
            val improver = ScriptedImprover()
            val session = session(improver)
            session.updateText("corrigir busca")
            session.improve()
            improver.gate.complete(Unit)
            advanceUntilIdle()

            val gate = CompletableDeferred<Unit>()
            improver.freshReaderGate = gate
            improver.freshReaderResponse = "stale-$name"
            session.runFreshReader()
            assertTrue("$name should start busy", session.state.value.freshReader.busy)

            trigger(session)
            assertEquals("$name should clear freshReader", FreshReaderState(), session.state.value.freshReader)

            gate.complete(Unit)
            advanceUntilIdle()
            assertEquals(
                "$name stale completion must not overwrite state",
                FreshReaderState(),
                session.state.value.freshReader,
            )
        }
    }

    @Test
    fun freshReaderStaleCompletionWithMismatchedRequestIdCannotOverwriteNewerRun() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("corrigir busca")
        session.improve()
        improver.gate.complete(Unit)
        advanceUntilIdle()

        val gate1 = CompletableDeferred<Unit>()
        improver.freshReaderGate = gate1
        improver.freshReaderResponse = "stale-1"
        session.runFreshReader()
        assertTrue(session.state.value.freshReader.busy)

        session.cancelFreshReader()

        val gate2 = CompletableDeferred<Unit>()
        improver.freshReaderGate = gate2
        improver.freshReaderResponse = "fresh-2"
        session.runFreshReader()
        assertTrue(session.state.value.freshReader.busy)

        // Complete the cancelled first run before the second run finishes.
        gate1.complete(Unit)
        runCurrent()
        assertTrue(session.state.value.freshReader.busy)
        assertEquals(null, session.state.value.freshReader.output)

        gate2.complete(Unit)
        advanceUntilIdle()
        assertEquals("fresh-2", session.state.value.freshReader.output)
        assertEquals(false, session.state.value.freshReader.busy)
    }
}
