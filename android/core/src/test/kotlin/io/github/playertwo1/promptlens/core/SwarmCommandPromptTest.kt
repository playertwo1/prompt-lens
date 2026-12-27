package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmCommandPromptTest {
    @Test
    fun splitLeadCommandRecognizesBuiltInSwarmCommandsEvenWhenListReadTrue() {
        for (cmd in listOf("/swarm", "/boost", "/teamwork")) {
            val parsed = splitLeadCommand("$cmd corrigir bugs", emptyList(), listRead = true)
            assertNotNull("expected $cmd to be recognized", parsed)
            assertEquals(cmd, parsed?.command)
            assertEquals("corrigir bugs", parsed?.rest)
        }
        val upper = splitLeadCommand("/SWARM revisar modulos", emptyList(), listRead = true)
        assertEquals("/SWARM", upper?.command)
        assertEquals("revisar modulos", upper?.rest)
    }

    @Test
    fun unknownCommandRemainsNullWhenListReadTrue() {
        assertNull(splitLeadCommand("/desconhecido algo", emptyList(), listRead = true))
        assertNull(splitLeadCommand("/foo:bar algo", emptyList(), listRead = true))
    }

    @Test
    fun swarmCommandGuidanceMatchesRustByteForByte() {
        assertEquals(
            "This prompt targets `/swarm` multi-agent coordination. Preserve the swarm workflow, named worker ownership (no concurrent edits on the same file), shared board or workspace isolation, and `@verifier` step. Never execute the described task or simulate agents—return only the ready-to-use prompt.",
            swarmCommandGuidance("/swarm"),
        )
        assertEquals(
            "This prompt targets `/boost` iterative deep-reasoning pipeline. Preserve the boost workflow: initial investigation/implementation, challenge/refinement rounds trying to break the prior attempt, and independent verification by the orchestrator. Never execute the described task or simulate agents—return only the ready-to-use prompt.",
            swarmCommandGuidance("/boost"),
        )
        assertEquals(
            "This prompt targets `/teamwork` multi-milestone coordination. Preserve the teamwork path, roles and adversarial gates (Sentinel, Project Orchestrator, Explorers, Workers, Critic, Challenger, Auditor, Success Auditor), and what-not-how scope. Never execute the described task or simulate agents—return only the ready-to-use prompt.",
            swarmCommandGuidance("/teamwork"),
        )
        assertEquals(swarmCommandGuidance("/swarm"), swarmCommandGuidance("  /SWARM  "))
    }

    @Test
    fun buildSystemPromptIncludesPromptOnlyGuidanceForSwarmCommands() {
        for (cmd in listOf("/swarm", "/boost", "/teamwork")) {
            val system = buildSystemPrompt(
                SystemPromptInput(
                    activeCommand = cmd,
                    requestForLang = "Organize the work",
                    language = "en",
                ),
            )
            assertTrue("missing command $cmd", system.contains(cmd))
            assertTrue("missing prompt-only instruction for $cmd", system.contains("Never execute the described task or simulate agents—return only the ready-to-use prompt."))
        }
    }

    @Test
    fun nonSwarmCommandHasNoSwarmGuidance() {
        assertNull(swarmCommandGuidance(null))
        assertNull(swarmCommandGuidance("/commit"))
    }
}
