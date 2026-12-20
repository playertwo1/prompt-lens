package io.github.playertwo1.promptlens

import android.content.Intent
import android.text.InputType
import io.github.playertwo1.promptlens.ime.ImeReplacementController
import io.github.playertwo1.promptlens.integration.ProcessTextCoordinator
import io.github.playertwo1.promptlens.integration.ProcessTextOutcome
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class Marco4IntegrationTest {

    // --- A2a: ACTION_PROCESS_TEXT ---

    @Test
    fun a2a_processText_editableAllowsReplaceOnlyAfterConfirmation() {
        val req = ProcessTextCoordinator.parseIntent(
            action = Intent.ACTION_PROCESS_TEXT,
            mimeType = "text/plain",
            text = "revisar",
            readOnlyExtra = false,
        )
        assertNotNull(req)
        assertFalse(req!!.readOnly)

        val unconfirmed = ProcessTextCoordinator.confirmReplace(req, "revisar melhorado", confirmedByUser = false)
        assertEquals(ProcessTextOutcome.Cancelled, unconfirmed)

        val confirmed = ProcessTextCoordinator.confirmReplace(req, "revisar melhorado", confirmedByUser = true)
        assertEquals(ProcessTextOutcome.Replace("revisar melhorado"), confirmed)
    }

    @Test
    fun a2a_processText_readOnlyAndMissingExtraBlockReplace() {
        val explicitReadOnly = ProcessTextCoordinator.parseIntent(
            action = Intent.ACTION_PROCESS_TEXT,
            mimeType = "text/plain",
            text = "somente leitura",
            readOnlyExtra = true,
        )
        assertNotNull(explicitReadOnly)
        assertTrue(explicitReadOnly!!.readOnly)
        assertEquals(
            ProcessTextOutcome.Cancelled,
            ProcessTextCoordinator.confirmReplace(explicitReadOnly, "novo", confirmedByUser = true),
        )

        val missingExtra = ProcessTextCoordinator.parseIntent(
            action = Intent.ACTION_PROCESS_TEXT,
            mimeType = "text/plain",
            text = "sem extra",
            readOnlyExtra = null,
        )
        assertNotNull(missingExtra)
        assertTrue(missingExtra!!.readOnly)
    }

    // --- A2b: PromptLensImeService / ImeReplacementController ---

    @Test
    fun a2b_ime_blocksPasswordFields() {
        val controller = ImeReplacementController()
        controller.onStartInput(1L, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
        assertTrue(controller.isFieldBlocked())
        assertFalse(controller.preparePreview(1L, "segredo", "melhorado"))

        controller.onStartInput(2L, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD)
        assertTrue(controller.isFieldBlocked())
        assertFalse(controller.preparePreview(2L, "segredo", "melhorado"))
    }

    @Test
    fun a2b_ime_commitsOnlyAfterConfirmationAndUndoRestoresOriginal() {
        val controller = ImeReplacementController()
        controller.onStartInput(10L, InputType.TYPE_CLASS_TEXT)
        assertFalse(controller.isFieldBlocked())
        assertTrue(controller.preparePreview(10L, "texto original", "texto melhorado"))

        var committedText: String? = null
        val rejected = controller.confirmReplacement(10L, confirmedByUser = false) {
            committedText = it
            true
        }
        assertTrue(rejected is ImeReplacementController.CommitResult.Rejected)
        assertNull(committedText)

        val committed = controller.confirmReplacement(10L, confirmedByUser = true) {
            committedText = it
            true
        }
        assertEquals(ImeReplacementController.CommitResult.Committed("texto melhorado"), committed)
        assertEquals("texto melhorado", committedText)

        val undone = controller.undoReplacement(10L) {
            committedText = it
            true
        }
        assertEquals(ImeReplacementController.CommitResult.Committed("texto original"), undone)
        assertEquals("texto original", committedText)
    }
}
