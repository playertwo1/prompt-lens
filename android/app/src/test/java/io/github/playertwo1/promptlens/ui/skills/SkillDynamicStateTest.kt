package io.github.playertwo1.promptlens.ui.skills

import androidx.compose.runtime.saveable.SaverScope
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.skills.SkillEnhanceOutput
import io.github.playertwo1.promptlens.skills.SkillProvenance
import io.github.playertwo1.promptlens.ui.swarm.shouldStackSecondaryActions
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SkillDynamicStateTest {
    private val scope = SaverScope { true }

    @Test
    fun saverRoundTripsOutputRationaleWarningsAndAppliedSkills() {
        val output = SkillGeneratedOutput.from(
            SkillEnhanceOutput(
                markdown = "## Prompt\nBody",
                appliedSkillIds = listOf("review", "plan"),
                rationale = "Combines review checklist with phased implementation steps.",
                warnings = listOf("First warning", "Multi-line\nwarning"),
                maskedSecrets = 1,
                source = ResultSource.Synthetic,
                provenance = SkillProvenance.InstructionsIncluded,
                hasSelectionHeader = true,
            ),
        )
        val saver = SkillGeneratedOutput.saver()
        val saved = checkNotNull(with(saver) { scope.save(output) })
        val restored = checkNotNull(saver.restore(saved))

        assertEquals(output, restored)
    }

    @Test
    fun saverRestoresLegacyThreeFieldPayloadSafely() {
        val saver = SkillGeneratedOutput.saver()
        val legacy = listOf(listOf("planejar"), "Motivo legado", listOf("Aviso"))
        val restored = checkNotNull(saver.restore(legacy))

        assertEquals(listOf("planejar"), restored.appliedSkillIds)
        assertEquals("Motivo legado", restored.rationale)
        assertEquals(listOf("Aviso"), restored.warnings)
        assertNull(restored.provenance)
        assertFalse(restored.hasSelectionHeader)
    }

    @Test
    fun saverPreservesNullWhenNoOutputWasGenerated() {
        val saver = SkillGeneratedOutput.saver()
        val saved = checkNotNull(with(saver) { scope.save(null) })

        assertNull(saver.restore(saved))
    }

    @Test
    fun secondaryActionsStackAt360dpAndLargeFontScale() {
        assertTrue(shouldStackSecondaryActions(availableWidthDp = 360f, fontScale = 1.3f))
        assertTrue(shouldStackSecondaryActions(availableWidthDp = 360f, fontScale = 1.0f))
        assertFalse(shouldStackSecondaryActions(availableWidthDp = 480f, fontScale = 1.0f))
    }
}
