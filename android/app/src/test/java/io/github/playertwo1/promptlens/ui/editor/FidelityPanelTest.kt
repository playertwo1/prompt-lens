package io.github.playertwo1.promptlens.ui.editor

import io.github.playertwo1.promptlens.core.FidelityReport
import io.github.playertwo1.promptlens.core.Finding
import io.github.playertwo1.promptlens.core.FindingKind
import io.github.playertwo1.promptlens.editor.ImproveResult
import io.github.playertwo1.promptlens.editor.ResultSource
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FidelityPanelTest {
    private val report = FidelityReport(
        missing = listOf(Finding(FindingKind.Path, "a/b.kt")),
        added = listOf(Finding(FindingKind.Url, "https://exemplo.test")),
    )

    private fun result(fidelity: FidelityReport?) = ImproveResult("d", 1, "texto", ResultSource.Synthetic, fidelity = fidelity)

    @Test
    fun showsFindingsWheneverReportIsNonEmpty() {
        assertEquals(report, visibleFidelity(result(report)))
        assertNull(visibleFidelity(result(FidelityReport(emptyList(), emptyList()))))
        assertNull(visibleFidelity(result(null)))
    }

    @Test
    fun mergeCorrectionPreservesManualNotesAndReplacesPreviousCorrection() {
        val intro = "Ajuste o prompt:"
        val first = "$intro\n\nR:\n- a/b.kt"
        val updated = "$intro\n\nR:\n- c/d.kt"

        assertEquals(first, mergeCorrectionIntoRefinement("", first, intro))
        assertEquals("Mais curto\n\n$first", mergeCorrectionIntoRefinement("Mais curto", first, intro))
        assertEquals(updated, mergeCorrectionIntoRefinement(first, updated, intro))
    }

    @Test
    fun correctionListsWhatToRestoreAndRemove() {
        assertEquals(
            "I\n\nR:\n- a/b.kt\n\nX:\n- https://exemplo.test",
            correctionText(report, "I", "R:", "X:"),
        )
        assertEquals("I\n\nR:\n- a/b.kt", correctionText(report.copy(added = emptyList()), "I", "R:", "X:"))
    }
}
