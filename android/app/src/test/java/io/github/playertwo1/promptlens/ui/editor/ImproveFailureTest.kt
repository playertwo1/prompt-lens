package io.github.playertwo1.promptlens.ui.editor

import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.ui.components.BladeSlip
import io.github.playertwo1.promptlens.ui.components.IRIS_BLADES
import io.github.playertwo1.promptlens.ui.components.bladeSlip
import org.junit.Assert.assertEquals
import org.junit.Test

class ImproveFailureTest {
    @Test
    fun onlyFailuresKnownToStopBeforeSendingSaySendingStopped() {
        val notSent = FailureReason.entries.filter { improveFailureTitle(it) == R.string.failure_title_not_sent }
        assertEquals(
            setOf(
                FailureReason.RedactionFailed,
                FailureReason.SourceBlocked,
                FailureReason.SourceUnconfirmed,
                FailureReason.OriginsChanged,
            ),
            notSent.toSet(),
        )
    }

    @Test
    fun theDetailKeepsTheFullMessageUnlessTheTitleAlreadySaysIt() {
        val shortened = FailureReason.entries.filter { improveFailureDetail(it) != improveFailureMessage(it) }
        assertEquals(setOf(FailureReason.Offline, FailureReason.UsageLimit), shortened.toSet())
    }

    @Test
    fun theIrisStartsWholeAndLosesTwoBlades() {
        val still = BladeSlip(0f, 0f, 0f)
        assertEquals(0, (0 until IRIS_BLADES).count { bladeSlip(it, 0f).let { slip -> slip.x != 0f || slip.y != 0f || slip.degrees != 0f } })
        assertEquals(2, (0 until IRIS_BLADES).count { bladeSlip(it, 1f) != still })
    }
}
