package io.github.playertwo1.promptlens

import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.playertwo1.promptlens.editor.AttachOutcome
import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import java.util.UUID

/**
 * Recriação da Activity com anexo grande. Antes, o SavedState levava o texto do anexo (até 4 MiB) e
 * estourava a transação do Binder. Agora o anexo fica só na sessão do processo.
 */
@RunWith(AndroidJUnit4::class)
class DraftRecreateTest {
    private val graph get() = (InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as PromptLensApp).graph

    @Before
    fun startFromEmptyDraft() {
        clearDraft()
    }

    @After
    fun clearAfter() {
        clearDraft()
    }

    @Test
    fun recreateWithOneMebibyteAttachmentKeepsDraftAndAttachmentWithoutCrash() {
        graph.editor.updateText("rascunho")
        val attachmentText = "a".repeat(ONE_MIB)
        val outcome = graph.editor.addAttachment(
            Attachment(UUID.randomUUID().toString(), "grande.txt", AttachmentKind.File, attachmentText),
        )
        assertEquals(AttachOutcome.Added, outcome)

        val scenario = ActivityScenario.launch(MainActivity::class.java)
        scenario.recreate()
        scenario.recreate()
        scenario.close()

        val snapshot = graph.editor.snapshot()
        assertEquals("rascunho", snapshot.text)
        assertEquals(1, snapshot.attachments.size)
        assertEquals(ONE_MIB, snapshot.attachments.single().text.length)
    }

    private fun clearDraft() {
        graph.editor.snapshot().attachments.forEach { graph.editor.removeAttachment(it.id) }
        graph.editor.updateText("")
    }

    private companion object {
        const val ONE_MIB = 1024 * 1024
    }
}
