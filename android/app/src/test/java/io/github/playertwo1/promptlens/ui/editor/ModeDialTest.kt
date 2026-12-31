package io.github.playertwo1.promptlens.ui.editor

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

class ModeDialTest {

    @Test
    fun everyModeLandsUnderThePointerByTheShortestWay() {
        listOf(-400f, -45f, 0f, 44f, 725f).forEach { from ->
            repeat(4) { index ->
                val angle = dialAngle(from, index, 4)
                assertEquals(index, dialIndex(dialStop(angle), 4))
                assertTrue("de $from para $angle", abs(angle - from) <= 2 * 45f + 22.5f)
            }
        }
    }

    @Test
    fun neighboursWrapAround() {
        assertEquals(3, dialIndex(-1, 4))
        assertEquals(0, dialIndex(4, 4))
    }

    @Test
    fun angleDeltaCrossesTheSeam() {
        assertEquals(20f, angleDelta(170f, -170f), 0.001f)
        assertEquals(-20f, angleDelta(-170f, 170f), 0.001f)
    }
}
