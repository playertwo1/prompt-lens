package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.runtime.saveable.SaverScope
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.swarm.SwarmEnhanceOutput
import io.github.playertwo1.promptlens.swarm.SwarmEnhanceResult
import io.github.playertwo1.promptlens.swarm.SwarmSelectionMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmDynamicStateTest {
    private val scope = SaverScope { true }

    private fun success(templates: List<SwarmTemplateId>?) = SwarmEnhanceResult.Success(
        SwarmEnhanceOutput("/swarm X", templates, "motivo", listOf("a", "b"), ResultSource.Synthetic),
    )

    @Test
    fun failureNeverCreatesAResultAndKeepsThePreviousOne() {
        val state = SwarmDynamicState()
        state.apply(SwarmEnhanceResult.Failed(FailureReason.NoProvider))
        assertEquals(FailureReason.NoProvider, state.failure)
        assertNull(state.generated)
        assertEquals("", state.markdown)

        state.apply(success(emptyList()))
        assertNull(state.failure)
        state.apply(SwarmEnhanceResult.Failed(FailureReason.Offline))
        assertEquals(FailureReason.Offline, state.failure)
        assertEquals("/swarm X", state.markdown)
    }

    @Test
    fun selectionFollowsModeAndEmptyCombinedCannotGenerate() {
        val state = SwarmDynamicState()
        assertEquals(SwarmSelectionMode.Manual(SwarmTemplateId.Boost), state.selection(SwarmTemplateId.Boost))
        assertTrue(state.canGenerate("pedido"))
        assertFalse(state.canGenerate(" "))
        state.kind = SwarmModeKind.Combined
        assertFalse(state.canGenerate("pedido"))
        state.combined = state.combined.toggled(SwarmTemplateId.Teamwork)
        assertTrue(state.canGenerate("pedido"))
        assertEquals(SwarmSelectionMode.Combined(listOf(SwarmTemplateId.Teamwork)), state.selection(SwarmTemplateId.Boost))
        state.generating = true
        assertFalse(state.canGenerate("pedido"))
    }

    @Test
    fun saverRestoresResultAndSkipsPrivateContent() {
        listOf(null, emptyList(), listOf(SwarmTemplateId.Boost, SwarmTemplateId.Subagents)).forEach { templates ->
            val state = SwarmDynamicState(kind = SwarmModeKind.Combined, combined = listOf(SwarmTemplateId.Boost), adjustment = "ajuste")
            state.apply(success(templates))
            val saver = SwarmDynamicState.saver(isPrivate = false)
            val restored = checkNotNull(saver.restore(checkNotNull(with(saver) { scope.save(state) })))
            assertEquals(state.generated, restored.generated)
            assertEquals(state.kind, restored.kind)
            assertEquals(state.combined, restored.combined)
            assertEquals("ajuste", restored.adjustment)
            assertEquals("/swarm X", restored.markdown)
            assertNull(with(SwarmDynamicState.saver(isPrivate = true)) { scope.save(state) })
        }
    }
}
