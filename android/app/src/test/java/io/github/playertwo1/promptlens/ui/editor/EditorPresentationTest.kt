package io.github.playertwo1.promptlens.ui.editor

import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveResult
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ResultSource
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class EditorPresentationTest {

    @Test
    fun syntheticSourceMapsToSimulatedAndImproveOnBlankDraft() {
        val presentation = mapEditorAccountPresentation(
            source = ResultSource.Synthetic,
            connectFirst = true,
            isDraftBlank = true,
        )

        assertEquals(EditorAccountLabel.Simulated, presentation.label)
        assertTrue(presentation.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, presentation.primaryAction)
    }

    @Test
    fun realProviderSourceMapsToProviderNameAndImproveOnBlankDraft() {
        val codex = mapEditorAccountPresentation(
            source = ResultSource.Provider("Codex"),
            connectFirst = true,
            isDraftBlank = true,
        )
        assertEquals(EditorAccountLabel.Provider("Codex"), codex.label)
        assertTrue(codex.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, codex.primaryAction)

        val claude = mapEditorAccountPresentation(
            source = ResultSource.Provider("  Claude  "),
            connectFirst = true,
            isDraftBlank = true,
        )
        assertEquals(EditorAccountLabel.Provider("Claude"), claude.label)
        assertTrue(claude.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, claude.primaryAction)
    }

    @Test
    fun blankProviderSourceMapsToNoneAndConnectAccountOnlyWhenConnectFirstAndDraftBlank() {
        val emptyOnHomeBlank = mapEditorAccountPresentation(
            source = ResultSource.Provider(""),
            connectFirst = true,
            isDraftBlank = true,
        )
        assertEquals(EditorAccountLabel.None, emptyOnHomeBlank.label)
        assertFalse(emptyOnHomeBlank.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.ConnectAccount, emptyOnHomeBlank.primaryAction)

        val whitespaceOnHomeBlank = mapEditorAccountPresentation(
            source = ResultSource.Provider("   "),
            connectFirst = true,
            isDraftBlank = true,
        )
        assertEquals(EditorAccountLabel.None, whitespaceOnHomeBlank.label)
        assertFalse(whitespaceOnHomeBlank.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.ConnectAccount, whitespaceOnHomeBlank.primaryAction)

        val noAccountWithText = mapEditorAccountPresentation(
            source = ResultSource.Provider(""),
            connectFirst = true,
            isDraftBlank = false,
        )
        assertEquals(EditorAccountLabel.None, noAccountWithText.label)
        assertFalse(noAccountWithText.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, noAccountWithText.primaryAction)

        val noAccountInOverlay = mapEditorAccountPresentation(
            source = ResultSource.Provider(""),
            connectFirst = false,
            isDraftBlank = true,
        )
        assertEquals(EditorAccountLabel.None, noAccountInOverlay.label)
        assertFalse(noAccountInOverlay.hasConnectedAccount)
        assertEquals(EditorPrimaryAction.Improve, noAccountInOverlay.primaryAction)
    }

    @Test
    fun canImproveDraftDisablesWhileRunningOrInvalid() {
        assertTrue(canImproveDraft("corrigir busca", hasMissingVariables = false, operation = ImproveState.Idle))
        assertTrue(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Failed(FailureReason.Offline),
            ),
        )
        assertTrue(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Done(
                    ImproveResult("id", 1L, "resultado", ResultSource.Synthetic, sensitive = false),
                ),
            ),
        )
        assertFalse(
            canImproveDraft(
                "corrigir busca",
                hasMissingVariables = false,
                operation = ImproveState.Running("op-1"),
            ),
        )
        assertFalse(canImproveDraft("   ", hasMissingVariables = false, operation = ImproveState.Idle))
        assertFalse(canImproveDraft("corrigir {{var}}", hasMissingVariables = true, operation = ImproveState.Idle))
    }
}
