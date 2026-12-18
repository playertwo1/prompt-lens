package io.github.playertwo1.promptlens.overlay

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Geometria pura do balão: encaixe, fração, limites, rotação, recortes e toque x arrasto. */
class OverlayGeometryTest {
    private val screen = Area(0, 0, 1080, 2400)
    private val lens = 168
    private val margin = 36

    @Test
    fun usableAreaRemovesBarsAndCutout() {
        val usable = OverlayGeometry.usableArea(screen, SafeInsets(left = 90, top = 80, right = 0, bottom = 120))
        assertEquals(Area(90, 80, 1080, 2280), usable)
    }

    @Test
    fun usableAreaNeverNegative() {
        val usable = OverlayGeometry.usableArea(Area(0, 0, 100, 100), SafeInsets(left = 300, top = 300))
        assertTrue(usable.width >= 0 && usable.height >= 0)
    }

    @Test
    fun rightAnchorSitsAtRightEdgeWithMargin() {
        val usable = screen
        val (x, _) = OverlayGeometry.lensPosition(LensAnchor(LensSide.Right, 0.5f), usable, lens, margin)
        assertEquals(1080 - lens - margin, x)
    }

    @Test
    fun leftAnchorSitsAtLeftEdgeWithMargin() {
        val (x, _) = OverlayGeometry.lensPosition(LensAnchor(LensSide.Left, 0.5f), screen, lens, margin)
        assertEquals(margin, x)
    }

    @Test
    fun fractionZeroIsTopAndOneIsBottom() {
        assertEquals(0, OverlayGeometry.yForFraction(0f, screen, lens))
        assertEquals(2400 - lens, OverlayGeometry.yForFraction(1f, screen, lens))
    }

    @Test
    fun fractionOutOfRangeIsClamped() {
        assertEquals(0, OverlayGeometry.yForFraction(-3f, screen, lens))
        assertEquals(2400 - lens, OverlayGeometry.yForFraction(7f, screen, lens))
    }

    @Test
    fun fractionRoundTripForSeveralValues() {
        for (f in listOf(0f, 0.1f, 0.35f, 0.5f, 0.9f, 1f)) {
            val y = OverlayGeometry.yForFraction(f, screen, lens)
            assertEquals(f, OverlayGeometry.fractionFor(y, screen, lens), 0.01f)
        }
    }

    @Test
    fun fractionIsZeroWhenUsableAreaIsNotTallerThanLens() {
        assertEquals(0f, OverlayGeometry.fractionFor(50, Area(0, 0, 400, 100), lens), 0f)
    }

    @Test
    fun sideFollowsCenterOfLens() {
        assertEquals(LensSide.Left, OverlayGeometry.sideFor(x = 10, lensPx = lens, usable = screen))
        assertEquals(LensSide.Right, OverlayGeometry.sideFor(x = 900, lensPx = lens, usable = screen))
    }

    @Test
    fun clampKeepsLensInsideUsableArea() {
        val (x, y) = OverlayGeometry.clampPosition(x = -500, y = 99999, usable = screen, lensPx = lens)
        assertEquals(0, x)
        assertEquals(2400 - lens, y)
    }

    @Test
    fun releasedNearLeftEdgeSnapsLeftAndKeepsFraction() {
        val anchor = OverlayGeometry.anchorFor(x = 40, y = 1200 - lens / 2, usable = screen, lensPx = lens)
        assertEquals(LensSide.Left, anchor.side)
        assertEquals(0.5f, anchor.fraction, 0.01f)
    }

    @Test
    fun releasedNearRightEdgeSnapsRight() {
        val anchor = OverlayGeometry.anchorFor(x = 880, y = 0, usable = screen, lensPx = lens)
        assertEquals(LensSide.Right, anchor.side)
        assertEquals(0f, anchor.fraction, 0f)
    }

    @Test
    fun touchSlopSeparatesTapFromDrag() {
        val slop = 16f
        assertFalse(OverlayGeometry.isDrag(0f, 0f, slop))
        assertFalse(OverlayGeometry.isDrag(16f, 0f, slop))
        assertTrue(OverlayGeometry.isDrag(17f, 0f, slop))
        assertTrue(OverlayGeometry.isDrag(12f, 12f, slop))
    }

    @Test
    fun panelWidthIsCappedAndFitsUsableArea() {
        assertEquals(420, OverlayGeometry.panelWidthPx(Area(0, 0, 1080, 2400), maxWidthPx = 420, marginPx = 0))
        assertEquals(300, OverlayGeometry.panelWidthPx(Area(0, 0, 300, 800), maxWidthPx = 420, marginPx = 0))
        assertEquals(0, OverlayGeometry.panelWidthPx(Area(0, 0, 10, 800), maxWidthPx = 420, marginPx = 36))
    }

    @Test
    fun rotationKeepsFractionAndStaysInsideNewArea() {
        val anchor = LensAnchor(LensSide.Right, 1f)
        val landscape = OverlayGeometry.usableArea(Area(0, 0, 2400, 1080), SafeInsets(left = 90, right = 90))
        val (x, y) = OverlayGeometry.lensPosition(anchor, landscape, lens, margin)
        assertTrue(x >= landscape.left && x + lens <= landscape.right)
        assertTrue(y >= landscape.top && y + lens <= landscape.bottom)
        assertEquals(1f, OverlayGeometry.fractionFor(y, landscape, lens), 0.01f)
    }

    @Test
    fun cutoutOnLeftPushesLeftLensInsideVisibleArea() {
        val usable = OverlayGeometry.usableArea(Area(0, 0, 2400, 1080), SafeInsets(left = 120))
        val (x, _) = OverlayGeometry.lensPosition(LensAnchor(LensSide.Left, 0.5f), usable, lens, margin)
        assertEquals(120 + margin, x)
    }

    @Test
    fun moveActionsChangeSideOrStepFractionWithinBounds() {
        val start = LensAnchor(LensSide.Right, 0.5f)
        assertEquals(LensSide.Left, OverlayGeometry.moveAnchor(start, MoveDirection.Left).side)
        assertEquals(LensSide.Right, OverlayGeometry.moveAnchor(start, MoveDirection.Right).side)
        assertEquals(0.4f, OverlayGeometry.moveAnchor(start, MoveDirection.Up).fraction, 0.001f)
        assertEquals(0.6f, OverlayGeometry.moveAnchor(start, MoveDirection.Down).fraction, 0.001f)
        assertEquals(0f, OverlayGeometry.moveAnchor(LensAnchor(LensSide.Left, 0.05f), MoveDirection.Up).fraction, 0f)
        assertEquals(1f, OverlayGeometry.moveAnchor(LensAnchor(LensSide.Left, 0.97f), MoveDirection.Down).fraction, 0f)
    }
}
