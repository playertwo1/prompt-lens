package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.ui.editor.encodingDisplayLabelRes
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ContextTokenControlsTest {

    private val dummyImprover = object : PromptImprover {
        override val source: ResultSource = ResultSource.Synthetic

        override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText(payload.request, source)
    }

    @Test
    fun setCustomTokenBudgetNormalizesPositiveZeroNegativeAndNull() {
        val session = EditorSession(
            scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
            improver = dummyImprover,
        )

        assertNull(session.customTokenBudget.value)

        session.setCustomTokenBudget(16_000)
        assertEquals(16_000, session.customTokenBudget.value)

        session.setCustomTokenBudget(0)
        assertNull(session.customTokenBudget.value)

        session.setCustomTokenBudget(4_000)
        assertEquals(4_000, session.customTokenBudget.value)

        session.setCustomTokenBudget(-100)
        assertNull(session.customTokenBudget.value)

        session.setCustomTokenBudget(8_000)
        session.setCustomTokenBudget(null)
        assertNull(session.customTokenBudget.value)
    }

    @Test
    fun encodingDisplayLabelResMapsAllEncodings() {
        assertEquals(R.string.context_encoding_o200k_label, encodingDisplayLabelRes(TokenEncoding.O200kBase))
        assertEquals(R.string.context_encoding_cl100k_label, encodingDisplayLabelRes(TokenEncoding.Cl100kBase))
    }
}
