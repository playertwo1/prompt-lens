package io.github.playertwo1.promptlens.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test

class LensIrisTest {

    @Test
    fun bladesReachTheRimAndShareTheHole() {
        listOf(0f, 20f, 62f, 100f).forEach { hole ->
            val blades = irisBlades(radius = 100f, hole = hole, rotation = 20f)
            assertEquals(IRIS_BLADES, blades.size)
            blades.forEachIndexed { index, blade ->
                assertEquals(hole, blade.inner.getDistance(), 0.01f)
                assertEquals(100f, blade.outer.getDistance(), 0.01f)
                val next = blades[(index + 1) % IRIS_BLADES]
                assertEquals(next.inner, blade.innerNext)
                assertEquals(next.outer, blade.outerNext)
            }
        }
    }

    @Test
    fun holeNeverPassesTheRim() {
        irisBlades(radius = 50f, hole = 80f, rotation = 0f).forEach { assertEquals(50f, it.inner.getDistance(), 0.01f) }
    }
}
