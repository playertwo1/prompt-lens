package io.github.playertwo1.promptlens.ui.editor

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.IntSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class DraftLensTest {

    private fun kept(draft: String, result: String) = keptRanges(result, draftWords(draft)).map { result.substring(it) }

    @Test
    fun marksRunsOfDraftWordsIgnoringCase() {
        assertEquals(
            listOf("O app trava", "de aba no meio do envio"),
            kept("o app trava quando troco de aba no meio do envio", "O app trava ao trocar de aba no meio do envio."),
        )
    }

    @Test
    fun shortWordsAloneAreNotMarked() {
        assertTrue(kept("corrija o erro de rede", "O teste de carga").isEmpty())
        assertTrue(kept("", "Qualquer texto").isEmpty())
    }

    @Test
    fun lensStaysOverTheText() {
        val bounds = IntSize(400, 600)
        assertEquals(Offset(40f, 80f), lensCenter(Offset(-50f, -50f), bounds, 80f))
        assertEquals(Offset(360f, 520f), lensCenter(Offset(900f, 900f), bounds, 80f))
        assertEquals(Offset(200f, 50f), lensCenter(Offset(200f, 10f), IntSize(400, 100), 80f))
    }

    @Test
    fun newRangesMarkOnlyWordsMissingFromThePreviousText() {
        val text = "Corrija o envio e registre a causa"
        val ranges = newRanges(text, draftWords("Corrija o envio e a causa"))
        assertEquals(listOf("registre"), ranges.map { text.substring(it) })
        assertEquals(emptyList<IntRange>(), newRanges(text, draftWords(text)))
    }
}
