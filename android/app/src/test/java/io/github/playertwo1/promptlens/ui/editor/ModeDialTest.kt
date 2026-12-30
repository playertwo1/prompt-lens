package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.ui.geometry.Offset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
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
    fun onlyTangentialGesturesTurnTheRing() {
        val right = Offset(100f, 0f)
        assertTrue(isTurning(right, Offset(0f, 20f)))
        assertFalse(isTurning(right, Offset(20f, 0f)))
        // No topo do anel, arrastar para cima ou para baixo rola a tela.
        assertFalse(isTurning(Offset(0f, -100f), Offset(3f, 20f)))
    }

    @Test
    fun angleDeltaCrossesTheSeam() {
        assertEquals(20f, angleDelta(170f, -170f), 0.001f)
        assertEquals(-20f, angleDelta(-170f, 170f), 0.001f)
    }
}
