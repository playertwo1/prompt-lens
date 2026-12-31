package io.github.playertwo1.promptlens.editor

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class EditorSessionPartialTest {
    @Test
    fun partialTextShowsWhileRunningAndNeverLeaksToAnotherOperation() = runTest {
        val publishers = mutableListOf<(String) -> Unit>()
        val gate = CompletableDeferred<Unit>()
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText = error("usa a versão com texto parcial")
            override suspend fun improve(payload: PreparedPayload, onPartial: (String) -> Unit): ImprovedText {
                publishers += onPartial
                gate.await()
                return ImprovedText("final", source)
            }
        }
        val session = EditorSession(scope = this, improver = improver, payloadDispatcher = StandardTestDispatcher(testScheduler))
        session.updateText("pedido")
        session.improve()
        advanceUntilIdle()
        publishers[0]("primeiro")
        assertEquals("primeiro", session.partial.value)

        session.cancel()
        assertEquals("", session.partial.value)
        session.improve()
        advanceUntilIdle()
        publishers[0]("atrasado")
        assertEquals("", session.partial.value)
        publishers[1]("segundo")
        assertEquals("segundo", session.partial.value)

        gate.complete(Unit)
        advanceUntilIdle()
        assertEquals("", session.partial.value)
        assertEquals("final", (session.state.value.operation as ImproveState.Done).result.text)
    }
}
