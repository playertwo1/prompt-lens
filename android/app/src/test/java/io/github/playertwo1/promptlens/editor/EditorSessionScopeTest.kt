package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.core.ScopeMode
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime

@OptIn(ExperimentalCoroutinesApi::class)
class EditorSessionScopeTest {

    private class ScriptedImprover : PromptImprover {
        override val source: ResultSource = ResultSource.Synthetic
        val calls = mutableListOf<PreparedPayload>()
        var gate = CompletableDeferred<Unit>()

        override suspend fun improve(payload: PreparedPayload): ImprovedText {
            calls += payload
            gate.await()
            return ImprovedText("resultado para: ${payload.request}", source)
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
    fun scopeApplyAndUndoRestoresExactOriginalWithZeroCalls() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        val original = "troque a cor sem alterar o layout\r\n"
        session.updateText(original)

        session.applyScope(ScopeMode.ESSENCIAL, "pt")
        advanceUntilIdle()

        val applied = session.state.value.draft.text
        assertTrue(applied.startsWith(original))
        assertTrue(applied.contains("Escopo: Essencial"))
        assertTrue(applied.contains("\"sem alterar o layout\""))
        assertTrue(improver.calls.isEmpty())

        session.undo()
        assertEquals(original, session.state.value.draft.text)
        assertNull(session.state.value.undo)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun scopeReapplyAndRestoreOriginalKeepExactTextWithZeroCalls() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        val original = "Primeiro rode os testes. Depois corrija o erro; não publique."
        session.updateText(original)

        session.applyScope(ScopeMode.ESSENCIAL, "pt")
        session.applyScope(ScopeMode.LIVRE, "pt")
        val updated = session.state.value.draft.text
        assertTrue(updated.contains("Escopo: Exploração livre"))
        assertEquals(1, updated.split("\n\nEscopo: ").size - 1)

        session.applyScope(null, "pt")
        assertEquals(original, session.state.value.draft.text)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun scopeContinueDoesNotModifyDraftOrCreateUndoWithZeroCalls() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        session.updateText("continue")
        val rev = session.state.value.draft.revision

        for (mode in ScopeMode.entries) {
            session.applyScope(mode, "pt")
        }
        advanceUntilIdle()

        assertEquals("continue", session.state.value.draft.text)
        assertEquals(rev, session.state.value.draft.revision)
        assertNull(session.state.value.undo)
        assertTrue(improver.calls.isEmpty())
    }

    @Test
    fun scopeRestoreWhenUnappliedLeavesOriginalExactWithZeroCalls() = runTest {
        val improver = ScriptedImprover()
        val session = session(improver)
        val original = "corrija a busca sem mexer no banco"
        session.updateText(original)
        val rev = session.state.value.draft.revision

        session.applyScope(null, "pt")
        advanceUntilIdle()

        assertEquals(original, session.state.value.draft.text)
        assertEquals(rev, session.state.value.draft.revision)
        assertNull(session.state.value.undo)
        assertTrue(improver.calls.isEmpty())
    }
}
