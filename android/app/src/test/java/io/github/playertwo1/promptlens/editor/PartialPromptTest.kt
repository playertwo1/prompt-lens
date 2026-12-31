package io.github.playertwo1.promptlens.editor

import org.junit.Assert.assertEquals
import org.junit.Test

class PartialPromptTest {
    @Test
    fun hidesTheHeadersAndShowsOnlyThePrompt() {
        assertEquals("", PromptEnvelopeSupport.partialPrompt(""))
        assertEquals("", PromptEnvelopeSupport.partialPrompt("MODELOS: boost\nMOTIVO: o prompt pede"))
        assertEquals("", PromptEnvelopeSupport.partialPrompt("SKILLS: a\nPROMPT:"))
        assertEquals("/swarm Corrija", PromptEnvelopeSupport.partialPrompt("SKILLS: a\nPROMPT:\n/swarm Corrija"))
        assertEquals("Texto", PromptEnvelopeSupport.partialPrompt("**PROMPT:**\nTexto"))
    }
}
