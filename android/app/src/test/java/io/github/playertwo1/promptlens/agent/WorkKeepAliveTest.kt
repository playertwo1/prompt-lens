package io.github.playertwo1.promptlens.agent

import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class WorkKeepAliveTest {

    private class Recorder : WorkKeepAlive {
        val calls = mutableListOf<String>()
        override fun start() {
            calls += "start"
        }
        override fun stop() {
            calls += "stop"
        }
    }

    @Test
    fun startsOnceAndStopsOnlyAfterTheLastOperation() = runTest {
        val first = MutableStateFlow(false)
        val second = MutableStateFlow(false)
        val recorder = Recorder()
        keepAliveWhileBusy(backgroundScope, listOf(first, second), recorder)
        runCurrent()
        assertEquals("ocioso ao abrir não envia parada", emptyList<String>(), recorder.calls)

        first.value = true
        runCurrent()
        second.value = true
        runCurrent()
        first.value = false
        runCurrent()
        assertEquals(listOf("start"), recorder.calls)

        second.value = false
        runCurrent()
        assertEquals(listOf("start", "stop"), recorder.calls)
    }

    @Test
    fun rapidTogglesEndInTheLatestState() = runTest {
        val busy = MutableStateFlow(false)
        val recorder = Recorder()
        keepAliveWhileBusy(backgroundScope, listOf(busy), recorder)
        runCurrent()

        repeat(50) {
            busy.value = true
            busy.value = false
        }
        busy.value = true
        runCurrent()
        assertEquals("start", recorder.calls.last())

        busy.value = false
        runCurrent()
        assertEquals("stop", recorder.calls.last())
        assertEquals("nunca dois iguais em seguida", 0, recorder.calls.zipWithNext().count { (a, b) -> a == b })
    }

    @Test
    fun cancellingImproveStopsTheKeepAlive() = runTest {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText = awaitCancellation()
        }
        val session = EditorSession(
            scope = backgroundScope,
            improver = improver,
            payloadDispatcher = StandardTestDispatcher(testScheduler),
        )
        val recorder = Recorder()
        keepAliveWhileBusy(backgroundScope, listOf(session.state.map { it.operation is ImproveState.Running }), recorder)
        session.updateText("um pedido")
        session.improve()
        advanceUntilIdle()
        runCurrent()
        assertEquals(listOf("start"), recorder.calls)

        session.cancel()
        runCurrent()
        assertEquals(listOf("start", "stop"), recorder.calls)
    }
}
