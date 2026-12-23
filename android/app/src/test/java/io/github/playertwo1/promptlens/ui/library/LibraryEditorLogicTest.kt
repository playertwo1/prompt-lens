package io.github.playertwo1.promptlens.ui.library

import io.github.playertwo1.promptlens.core.DeliveryMode
import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.MAX_QUICK_TITLE_CHARS
import io.github.playertwo1.promptlens.core.QuickLibrary
import io.github.playertwo1.promptlens.core.QuickPrompt
import io.github.playertwo1.promptlens.core.Variables
import io.github.playertwo1.promptlens.core.runQuick
import io.github.playertwo1.promptlens.library.LibraryState
import io.github.playertwo1.promptlens.navigation.LensRoutes
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryEditorLogicTest {

    private fun samplePrompt(
        id: String = "p1",
        title: String = "Revisar diff",
        text: String = "Revise {{workspace}}",
        pinSlot: Int? = 7,
    ) = QuickPrompt(
        id = id,
        title = title,
        text = text,
        pinSlot = pinSlot,
        deliveryMode = DeliveryMode.INSERT,
    )

    @Test
    fun existingPromptWaitsUntilLibraryLoadsThenHydratesSlotAndData() {
        val unloaded = LibraryState(loaded = false)
        assertEquals(
            PromptEditorLoadState.Loading,
            resolvePromptEditorLoadState(unloaded, promptId = "p1", initialSlot = null),
        )

        val prompt = samplePrompt(id = "p1", pinSlot = 7)
        val loaded = LibraryState(loaded = true, quick = QuickLibrary(prompts = listOf(prompt)))
        assertEquals(
            PromptEditorLoadState.Ready(existing = prompt, initialSlot = 7),
            resolvePromptEditorLoadState(loaded, promptId = "p1", initialSlot = 2),
        )
    }

    @Test
    fun missingExistingPromptAfterLoadResolvesToMissing() {
        val loadedEmpty = LibraryState(loaded = true)
        assertEquals(
            PromptEditorLoadState.Missing,
            resolvePromptEditorLoadState(loadedEmpty, promptId = "deleted-id", initialSlot = null),
        )
    }

    @Test
    fun newPromptIsImmediatelyReadyAndRespectsInitialSlot() {
        val unloaded = LibraryState(loaded = false)
        assertEquals(
            PromptEditorLoadState.Ready(existing = null, initialSlot = 5),
            resolvePromptEditorLoadState(unloaded, promptId = LensRoutes.NEW_PROMPT_ID, initialSlot = 5),
        )
        assertEquals(
            PromptEditorLoadState.Ready(existing = null, initialSlot = 0),
            resolvePromptEditorLoadState(unloaded, promptId = LensRoutes.NEW_PROMPT_ID, initialSlot = null),
        )
    }

    @Test
    fun unicodeCharCountMatchesCodePointsForSurrogatePairs() {
        // Each 😀 is 2 UTF-16 code units but 1 Unicode code point.
        val emojis80 = "\uD83D\uDE00".repeat(MAX_QUICK_TITLE_CHARS)
        assertEquals(160, emojis80.length)
        assertEquals(MAX_QUICK_TITLE_CHARS, unicodeCharCount(emojis80))

        val valid = validatePromptDraft(title = emojis80, text = "ok")
        assertFalse(valid.titleTooLong)
        assertTrue(valid.canSave)

        val emojis81 = emojis80 + "\uD83D\uDE00"
        val invalid = validatePromptDraft(title = emojis81, text = "ok")
        assertEquals(MAX_QUICK_TITLE_CHARS + 1, invalid.titleCount)
        assertTrue(invalid.titleTooLong)
        assertFalse(invalid.canSave)
    }

    @Test
    fun lengthBoundariesValidateTitleAndTextIndependently() {
        val exactTitle = "a".repeat(MAX_QUICK_TITLE_CHARS)
        val exactText = "b".repeat(MAX_QUICK_TEXT_CHARS)
        val atLimit = validatePromptDraft(exactTitle, exactText)
        assertFalse(atLimit.titleTooLong)
        assertFalse(atLimit.textTooLong)
        assertTrue(atLimit.canSave)

        val overTitle = validatePromptDraft(exactTitle + "x", exactText)
        assertTrue(overTitle.titleTooLong)
        assertFalse(overTitle.textTooLong)
        assertFalse(overTitle.canSave)

        val overText = validatePromptDraft(exactTitle, exactText + "x")
        assertFalse(overText.titleTooLong)
        assertTrue(overText.textTooLong)
        assertFalse(overText.canSave)

        val overBoth = validatePromptDraft(exactTitle + "x", exactText + "x")
        assertTrue(overBoth.titleTooLong)
        assertTrue(overBoth.textTooLong)
        assertFalse(overBoth.canSave)

        val blankTitle = validatePromptDraft("   ", "valid text")
        assertFalse(blankTitle.canSave)
        val blankText = validatePromptDraft("valid title", "   ")
        assertFalse(blankText.canSave)
    }

    @Test
    fun buildLiveQuickPromptExpandsEditedDraftInsteadOfPersistedText() {
        val persisted = samplePrompt(text = "Persisted {{date}}")
        val live = buildLiveQuickPrompt(persisted, "Edited draft on {{date}}")
        val vars = Variables(date = "2026-12-22")

        val expanded = runQuick(live, vars)
        assertEquals("Edited draft on 2026-12-22", expanded.text)
        assertEquals(persisted.deliveryMode, expanded.mode)
    }

    @Test
    fun slotGridCoversAllEightSlotsInTwoRowsOfFour() {
        assertEquals(2, PROMPT_SLOT_GRID_ROWS.size)
        assertEquals(listOf(1, 2, 3, 4), PROMPT_SLOT_GRID_ROWS[0])
        assertEquals(listOf(5, 6, 7, 8), PROMPT_SLOT_GRID_ROWS[1])
    }
}
