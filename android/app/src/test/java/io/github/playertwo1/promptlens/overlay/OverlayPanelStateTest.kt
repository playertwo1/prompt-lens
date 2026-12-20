package io.github.playertwo1.promptlens.overlay

import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Máquina de estado do painel: toque, abas, teclado, ocultação e a ordem de Voltar. */
class OverlayPanelStateTest {

    @Test
    fun startsCollapsedOnImproveTab() {
        val s = OverlayPanelState()
        assertFalse(s.expanded)
        assertEquals(OverlayTab.Improve, s.tab)
    }

    @Test
    fun tapExpandsOnlyWhenCollapsedAndVisible() {
        val collapsed = OverlayPanelState()
        assertTrue(collapsed.onLensTap().expanded)
        val expanded = collapsed.onLensTap()
        assertEquals(expanded, expanded.onLensTap())
        val hidden = OverlayPanelState(hiddenByApp = true)
        assertFalse(hidden.onLensTap().expanded)
    }

    @Test
    fun collapseAlsoClosesKeyboardAndKeepsTab() {
        val s = OverlayPanelState(expanded = true, tab = OverlayTab.Agent, imeVisible = true)
        val c = s.collapse()
        assertFalse(c.expanded)
        assertFalse(c.imeVisible)
        assertEquals(OverlayTab.Agent, c.tab)
    }

    @Test
    fun selectTabKeepsExpandedState() {
        val s = OverlayPanelState(expanded = true).selectTab(OverlayTab.Agent)
        assertTrue(s.expanded)
        assertEquals(OverlayTab.Agent, s.tab)
    }

    @Test
    fun hidingByAppCollapsesAndShowingDoesNotExpand() {
        val expanded = OverlayPanelState(expanded = true, imeVisible = true)
        val hidden = expanded.withHiddenByApp(true)
        assertTrue(hidden.hiddenByApp)
        assertFalse(hidden.expanded)
        assertFalse(hidden.imeVisible)
        val shown = hidden.withHiddenByApp(false)
        assertFalse(shown.hiddenByApp)
        assertFalse(shown.expanded)
    }

    @Test
    fun hidingByPickerPreservesExpandedAndTabAndDoesNotMixWithAppVisible() {
        val expanded = OverlayPanelState(expanded = true, tab = OverlayTab.Agent, imeVisible = true)
        val hiddenByPicker = expanded.withHiddenByPicker(true)
        assertTrue(hiddenByPicker.hiddenByPicker)
        assertFalse(hiddenByPicker.hiddenByApp)
        assertTrue(hiddenByPicker.expanded)
        assertEquals(OverlayTab.Agent, hiddenByPicker.tab)

        // Fechar appVisible não apaga hiddenByPicker, e vice-versa.
        val appShownThenHidden = hiddenByPicker.withHiddenByApp(true).withHiddenByApp(false)
        assertTrue(appShownThenHidden.hiddenByPicker)

        val restored = hiddenByPicker.withHiddenByPicker(false)
        assertFalse(restored.hiddenByPicker)
        assertTrue(restored.expanded)
        assertEquals(OverlayTab.Agent, restored.tab)
    }

    @Test
    fun backIsPassThroughWhenCollapsed() {
        assertEquals(BackAction.PassThrough, OverlayPanelState().backAction())
    }

    @Test
    fun backCollapsesWhenExpandedWithoutKeyboard() {
        assertEquals(BackAction.Collapse, OverlayPanelState(expanded = true).backAction())
    }

    @Test
    fun backClosesKeyboardBeforeCollapsing() {
        val s = OverlayPanelState(expanded = true, imeVisible = true)
        assertEquals(BackAction.HideKeyboard, s.backAction())
        val afterKeyboard = s.withIme(false)
        assertEquals(BackAction.Collapse, afterKeyboard.backAction())
    }

    @Test
    fun imeFlagIsIdempotent() {
        val s = OverlayPanelState(expanded = true)
        assertEquals(s, s.withIme(false))
    }

    @Test
    fun improveStateMapsToOverlayActivity() {
        assertEquals(OverlayActivity.Idle, ImproveState.Idle.toOverlayActivity())
        assertEquals(OverlayActivity.Running, ImproveState.Running("op").toOverlayActivity())
        assertEquals(OverlayActivity.Failed, ImproveState.Failed(FailureReason.Unexpected).toOverlayActivity())
    }
}
