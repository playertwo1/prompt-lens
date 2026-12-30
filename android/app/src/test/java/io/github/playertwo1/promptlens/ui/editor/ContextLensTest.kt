package io.github.playertwo1.promptlens.ui.editor

import io.github.playertwo1.promptlens.editor.MAX_CONTEXT_LEVEL
import io.github.playertwo1.promptlens.editor.MIN_CONTEXT_LEVEL
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ContextLensTest {
    @Test
    fun everyLevelOpensTheLensMoreThanThePreviousOne() {
        val holes = (MIN_CONTEXT_LEVEL..MAX_CONTEXT_LEVEL).map(::levelHole)
        assertEquals(0f, holes.first(), 0f)
        assertTrue(holes.zipWithNext().all { (a, b) -> b > a })
        assertTrue(holes.last() < 1f)
    }

    @Test
    fun longNamesAreShortenedAndTheListIsLimited() {
        val names = lensNames(List(20) { "um-nome-de-arquivo-bem-comprido-$it.kt" })
        assertEquals(7, names.size)
        assertTrue(names.all { it.length <= 18 && it.endsWith("…") })
        assertEquals(listOf("notas.md"), lensNames(listOf("notas.md")))
    }
}
