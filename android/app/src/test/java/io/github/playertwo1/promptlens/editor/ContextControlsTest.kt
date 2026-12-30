package io.github.playertwo1.promptlens.editor

import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.core.TokenEncoding
import io.github.playertwo1.promptlens.ui.editor.encodingLabelRes
import io.github.playertwo1.promptlens.ui.editor.parseCustomTokenBudget
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ContextControlsTest {

    private val noopImprover = object : PromptImprover {
        override val source: ResultSource = ResultSource.Synthetic
        override suspend fun improve(payload: PreparedPayload): ImprovedText = ImprovedText(payload.request, source)
        override suspend fun runFreshReader(candidate: String): String = candidate
    }

    @Test
    fun setCustomTokenBudgetUpdatesStateAndRejectsNonPositiveValues() = runTest {
        val budgetFlow = MutableStateFlow<Int?>(null)
        val session = EditorSession(
            scope = this,
            improver = noopImprover,
            payloadDispatcher = StandardTestDispatcher(testScheduler),
            payloadBuilder = PayloadBuilder(customTokenBudget = { budgetFlow.value }),
            customTokenBudgetFlow = budgetFlow,
            onCustomTokenBudgetChange = { budgetFlow.value = it },
        )

        assertNull(session.customTokenBudget.value)

        session.setCustomTokenBudget(16_000)
        assertEquals(16_000, session.customTokenBudget.value)
        val ready = session.buildPreview() as PayloadResult.Ready
        assertEquals(16_000, ready.payload.budgetTokens)

        session.setCustomTokenBudget(0)
        assertNull(session.customTokenBudget.value)

        session.setCustomTokenBudget(-4_000)
        assertNull(session.customTokenBudget.value)

        session.setCustomTokenBudget(8_000)
        assertEquals(8_000, session.customTokenBudget.value)
        session.setCustomTokenBudget(null)
        assertNull(session.customTokenBudget.value)
    }

    @Test
    fun encodingLabelResMapsEachEncodingToModelGuidedStringResource() {
        assertEquals(R.string.context_encoding_o200k_label, encodingLabelRes(TokenEncoding.O200kBase))
        assertEquals(R.string.context_encoding_cl100k_label, encodingLabelRes(TokenEncoding.Cl100kBase))
        assertEquals("o200k_base", TokenEncoding.O200kBase.wireName)
        assertEquals("cl100k_base", TokenEncoding.Cl100kBase.wireName)
    }

    @Test
    fun parseCustomTokenBudgetRejectsBlankZeroNegativeAndInvalidText() {
        assertEquals(4_000, parseCustomTokenBudget("4000"))
        assertEquals(16_000, parseCustomTokenBudget(" 16000 "))
        assertNull(parseCustomTokenBudget("0"))
        assertNull(parseCustomTokenBudget("-100"))
        assertNull(parseCustomTokenBudget(""))
        assertNull(parseCustomTokenBudget("   "))
        assertNull(parseCustomTokenBudget("abc"))
    }
}
