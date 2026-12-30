package io.github.playertwo1.promptlens.ui.editor

import io.github.playertwo1.promptlens.ui.components.IRIS_BLADES
import io.github.playertwo1.promptlens.ui.components.IrisMark
import io.github.playertwo1.promptlens.ui.components.bladeIsDone
import io.github.playertwo1.promptlens.ui.components.lights
import org.junit.Assert.assertEquals
import org.junit.Test

class ClarifyIrisTest {

    private fun lit(parts: Int, done: Set<Int>) = (0 until IRIS_BLADES).filter { bladeIsDone(it, parts, done) }

    @Test
    fun blankAnswersDoNotCount() {
        assertEquals(setOf(0, 2), answeredSteps(listOf("tela de login", "  ", "a API")))
    }

    @Test
    fun eachAnswerLightsItsOwnShareOfTheIris() {
        assertEquals(emptyList<Int>(), lit(3, emptySet()))
        assertEquals(listOf(2, 3), lit(3, setOf(1)))
        assertEquals(listOf(3, 4, 5), lit(2, setOf(1)))
        (1..3).forEach { parts -> assertEquals(IRIS_BLADES, lit(parts, (0 until parts).toSet()).size) }
        assertEquals(emptyList<Int>(), lit(0, setOf(0)))
    }

    @Test
    fun marksLightMoreBladesAsMoreIsUsed() {
        val counts = IrisMark.entries.map { mark -> (0 until IRIS_BLADES).count(mark::lights) }
        assertEquals(listOf(0, 1, 3, 6), counts)
    }
}
