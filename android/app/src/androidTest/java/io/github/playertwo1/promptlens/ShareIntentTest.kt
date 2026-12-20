package io.github.playertwo1.promptlens

import android.content.Intent
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.playertwo1.promptlens.editor.ReceivedChoice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

/** ACTION_SEND de texto: preenche o rascunho ou pede escolha, e nunca chama a melhoria sozinho. */
@RunWith(AndroidJUnit4::class)
class ShareIntentTest {

    private val graph = ApplicationProvider.getApplicationContext<PromptLensApp>().graph

    @Before
    fun clearDraft() {
        graph.editor.resolveReceived(ReceivedChoice.Cancel)
        graph.editor.updateText("")
    }

    private fun shareIntent(text: String): Intent =
        Intent(ApplicationProvider.getApplicationContext(), MainActivity::class.java).apply {
            action = Intent.ACTION_SEND
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, text)
        }

    @Test
    fun sharedTextFillsEmptyDraftWithoutRunningImprover() {
        val before = simulatedRequests()
        ActivityScenario.launch<MainActivity>(shareIntent("texto vindo de outro app")).use {
            assertEquals("texto vindo de outro app", graph.editor.state.value.draft.text)
        }
        assertEquals(before, simulatedRequests())
    }

    @Test
    fun sharedTextWithExistingDraftAsksBeforeReplacing() {
        graph.editor.updateText("rascunho existente")
        ActivityScenario.launch<MainActivity>(shareIntent("texto novo")).use {
            assertNotNull(graph.editor.state.value.received)
            assertEquals("rascunho existente", graph.editor.state.value.draft.text)
        }
    }
}
