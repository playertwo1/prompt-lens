package io.github.playertwo1.promptlens.ui.agent

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.FunctionChoice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FunctionChoiceSelectionTest {

    private val codex = AccountRef(providerId = "codex", accountId = "acc-1")
    private val claude = AccountRef(providerId = "claude", accountId = "acc-2")

    @Test
    fun tappingAlreadySelectedAccountPreservesSavedModel() {
        val current = FunctionChoice(account = codex, modelId = "gpt-5.4")

        assertNull(selectAccountChoice(current, codex))
    }

    @Test
    fun tappingDifferentAccountSwitchesAccountAndClearsModel() {
        val current = FunctionChoice(account = codex, modelId = "gpt-5.4")

        assertEquals(
            FunctionChoice(account = claude, modelId = null),
            selectAccountChoice(current, claude),
        )
    }

    @Test
    fun tappingAccountWhenNoneSelectedSelectsItWithNullModel() {
        val current = FunctionChoice(account = null, modelId = null)

        assertEquals(
            FunctionChoice(account = codex, modelId = null),
            selectAccountChoice(current, codex),
        )
    }
}
