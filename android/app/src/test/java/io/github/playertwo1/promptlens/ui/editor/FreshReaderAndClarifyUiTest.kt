package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.runtime.saveable.SaverScope
import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.ClarifyKind
import io.github.playertwo1.promptlens.core.ClarifyQuestion
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.FreshReaderError
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class FreshReaderAndClarifyUiTest {

    private val saverScope = SaverScope { true }

    @Test
    fun freshReaderErrorMessageMapsEveryVariantToLocalizedResource() {
        assertEquals(R.string.fresh_reader_error_empty, freshReaderErrorMessage(FreshReaderError.EmptyResponse))
        assertEquals(R.string.fresh_reader_error_unexpected, freshReaderErrorMessage(FreshReaderError.Unexpected))
        for (reason in FailureReason.entries) {
            val resId = freshReaderErrorMessage(FreshReaderError.Failed(reason))
            assertNotEquals("Missing resource for $reason", 0, resId)
        }
    }

    @Test
    fun clarifyQuestionsSaverRoundTripsAndSkipsMalformedEntries() {
        val original = listOf(
            ClarifyQuestion(ClarifyKind.ExpectedOrDone, "Qual e o resultado esperado?"),
            ClarifyQuestion(ClarifyKind.Target, "Qual arquivo alterar?"),
        )
        val saved = with(ClarifyQuestionsSaver) { saverScope.save(original) }!!
        val restored = ClarifyQuestionsSaver.restore(saved)
        assertEquals(original, restored)

        val emptySaved = with(ClarifyQuestionsSaver) { saverScope.save(emptyList()) }
        assertEquals(null, emptySaved)
        assertEquals(emptyList<ClarifyQuestion>(), ClarifyQuestionsSaver.restore(emptyList<String>()))

        val malformed = listOf("UNKNOWN_KIND", "ignored", ClarifyKind.ScopeBoundary.name, "Qual escopo?", "TRAILING")
        assertEquals(
            listOf(ClarifyQuestion(ClarifyKind.ScopeBoundary, "Qual escopo?")),
            ClarifyQuestionsSaver.restore(malformed),
        )
    }

    @Test
    fun stringListSaverRoundTripsAnswers() {
        val answers = listOf("reduzir latencia", "", "apenas API")
        val saved = with(StringListSaver) { saverScope.save(answers) }!!
        assertEquals(answers, StringListSaver.restore(saved))
    }
}
