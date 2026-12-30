package io.github.playertwo1.promptlens.ui.screens

import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsPartsTest {
    @Test
    fun aLongerPeriodOpensTheIrisMore() {
        val holes = listOf(30, 90, 365, 0).map(::retentionHole)
        assertTrue(holes.zipWithNext().all { (a, b) -> b > a })
    }
}
