package io.github.playertwo1.promptlens.agent

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ModelsResultTest {
    @Test
    fun onlyAConfirmedListRetiresAModel() {
        val loaded = ModelsResult.Loaded(listOf(AgentModel("novo", "Novo")))
        assertTrue(loaded.confirmsRetired("antigo"))
        assertFalse(loaded.confirmsRetired("novo"))
        assertFalse(ModelsResult.Loaded(emptyList()).confirmsRetired("antigo"))
        assertFalse(ModelsResult.Failed(AgentFailure.Offline).confirmsRetired("antigo"))
        assertFalse(ModelsResult.Failed(AgentFailure.ReauthRequired).confirmsRetired("antigo"))
    }
}
