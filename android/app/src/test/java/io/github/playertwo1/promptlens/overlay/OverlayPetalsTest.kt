package io.github.playertwo1.promptlens.overlay

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class OverlayPetalsTest {
    private val usable = Area(0, 80, 1080, 2300)
    private val lens = 154
    private val petal = 209
    private val reach = 286

    @Test
    fun holdingOpensThePetalsAndATapOnlyClosesThem() {
        val open = OverlayPanelState().openPetals()
        assertTrue(open.petals)
        assertEquals(OverlayPanelState(), open.onLensTap())
        assertEquals(BackAction.PassThrough, open.backAction())
    }

    @Test
    fun petalsNeverStayWithThePanelOrWhileHidden() {
        val open = OverlayPanelState().openPetals()
        assertFalse(open.expand().petals)
        assertTrue(open.expand().expanded)
        assertFalse(open.collapse().petals)
        assertFalse(open.withHiddenByApp(true).petals)
        assertFalse(open.withHiddenByPicker(true).petals)
        val expanded = OverlayPanelState(expanded = true)
        assertEquals(expanded, expanded.openPetals())
        val hidden = OverlayPanelState(hiddenByApp = true)
        assertEquals(hidden, hidden.openPetals())
    }

    @Test
    fun theLensStaysInPlaceAndThePetalsFitInsideTheScreen() {
        for (side in LensSide.entries) {
            for (fraction in listOf(0f, 0.35f, 1f)) {
                val (x, y) = OverlayGeometry.lensPosition(LensAnchor(side, fraction), usable, lens, 33)
                val window = PetalGeometry.window(x, y, side, usable, lens, petal, reach)
                assertEquals(x, window.x + window.lensX)
                assertEquals(y, window.y + window.lensY)
                assertTrue(window.x >= usable.left && window.x + window.width <= usable.right)
                assertTrue(window.y >= usable.top && window.y + window.height <= usable.bottom)
            }
        }
    }

    @Test
    fun petalsOpenTowardsTheCenterWithoutOverlapping() {
        val left = OverlayPetal.entries.map { PetalGeometry.offset(it.ordinal, LensSide.Left, reach.toFloat(), 1f) }
        val right = OverlayPetal.entries.map { PetalGeometry.offset(it.ordinal, LensSide.Right, reach.toFloat(), 1f) }
        assertTrue(left.all { it.first > 0 })
        assertEquals(left.map { -it.first to it.second }, right)
        left.zipWithNext { (ax, ay), (bx, by) -> assertTrue(Math.hypot((ax - bx).toDouble(), (ay - by).toDouble()) > petal) }
    }
}
