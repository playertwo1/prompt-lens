package io.github.playertwo1.promptlens.ui.library

import io.github.playertwo1.promptlens.core.QuickPrompt
import org.junit.Assert.assertEquals
import org.junit.Test

class PromptDeckTest {
    private fun prompt(id: String, slot: Int?, updatedAt: Long) = QuickPrompt(id = id, title = id, text = id, pinSlot = slot, updatedAt = updatedAt)

    @Test
    fun slotsComeFirstAndThenTheLatestEdited() {
        val prompts = listOf(prompt("velho", null, 1), prompt("slot2", 2, 1), prompt("novo", null, 9), prompt("slot1", 1, 1))
        assertEquals(listOf("slot1", "slot2", "novo", "velho"), deckPrompts(prompts).map { it.id })
    }

    @Test
    fun deckWrapsAroundInBothDirections() {
        assertEquals(0f, deckDepth(index = 2, position = 6f, count = 4), 0.001f)
        // Avançando, a da frente sai de lado e a seguinte sobe.
        assertEquals(-0.25f, deckDepth(index = 0, position = 0.25f, count = 4), 0.001f)
        assertEquals(0.75f, deckDepth(index = 1, position = 0.25f, count = 4), 0.001f)
        // Voltando, a última entra pelo lado.
        assertEquals(-0.75f, deckDepth(index = 3, position = -0.25f, count = 4), 0.001f)
        assertEquals(0f, deckDepth(index = 0, position = 0f, count = 1), 0.001f)
    }

    @Test
    fun aShortSlowDragReturnsAndAClearOneAdvancesOnlyOneCard() {
        assertEquals(3, deckTarget(start = 3, position = 3.2f, velocity = 0f))
        assertEquals(4, deckTarget(start = 3, position = 3.2f, velocity = 3f))
        assertEquals(4, deckTarget(start = 3, position = 3.9f, velocity = 0f))
        assertEquals(2, deckTarget(start = 3, position = 2.5f, velocity = 0f))
        // Um gesto de volta desiste da passagem.
        assertEquals(3, deckTarget(start = 3, position = 3.2f, velocity = -3f))
    }
}
