package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CommandResolutionC2Test {

    @Test
    fun exactMatchTakesPrecedenceOverNormalizedAlias() {
        val candidates = listOf(
            CommandCandidate("/frontend:polish", origin = "plugin:frontend", kind = "command", scope = "project"),
            CommandCandidate("/frontend-polish", origin = "local:.claude/commands", kind = "command", scope = "project"),
        )
        val result = resolveLeadCommand("/frontend-polish header", candidates, listRead = true)
        assertTrue(result is LeadCommandResolution.Resolved)
        val resolved = result as LeadCommandResolution.Resolved
        assertEquals(CommandResolutionStatus.EXACT, resolved.status)
        assertEquals("/frontend-polish", resolved.matched?.trigger)
        assertEquals("local:.claude/commands", resolved.matched?.origin)
        assertEquals("header", resolved.lead.rest)
    }

    @Test
    fun frontendPolishResolvesToUniqueAliasFrontendColonPolish() {
        val candidates = listOf(
            CommandCandidate("/frontend:polish", origin = "plugin:frontend", kind = "command", scope = "project"),
        )
        val result = resolveLeadCommand("/frontend-polish the header", candidates, listRead = true)
        assertTrue(result is LeadCommandResolution.Resolved)
        val resolved = result as LeadCommandResolution.Resolved
        assertEquals(CommandResolutionStatus.UNIQUE_ALIAS, resolved.status)
        assertEquals("/frontend:polish", resolved.matched?.trigger)
        assertEquals("plugin:frontend", resolved.matched?.origin)
        assertEquals("/frontend-polish", resolved.lead.command)
        assertEquals("the header", resolved.lead.rest)
        assertEquals(resolved.lead, splitLeadCommand("/frontend-polish the header", listOf("/frontend:polish"), true))
    }

    @Test
    fun twoCompetingAliasesReturnCollisionWithOriginsAndNoSilentTieBreak() {
        val candidates = listOf(
            CommandCandidate("/frontend:polish", origin = "plugin:frontend", kind = "command", scope = "project"),
            CommandCandidate("/frontend_polish", origin = "local:user-commands", kind = "command", scope = "user"),
        )
        val result = resolveLeadCommand("/frontend-polish the header", candidates, listRead = true)
        assertTrue(result is LeadCommandResolution.Collision)
        val collision = result as LeadCommandResolution.Collision
        assertEquals("/frontend-polish", collision.lead.command)
        assertEquals(listOf("plugin:frontend", "local:user-commands"), collision.candidates.map { it.origin })
        assertNull(splitLeadCommand("/frontend-polish the header", listOf("/frontend:polish", "/frontend_polish"), true))
    }

    @Test
    fun isolatedUnknownAndDollarSkillCases() {
        assertTrue(isBareCommand("/frontend:polish", listOf("/frontend:polish")))
        assertEquals(
            LeadCommandResolution.Unknown,
            resolveLeadCommand("/desconhecido algo", listOf("/frontend:polish"), listRead = true),
        )
        assertTrue(isValidSkillReference("\$tdd"))
        assertTrue(isValidSkillReference("\$frontend-polish"))
        assertFalse(isValidSkillReference("\$HOME"))
        assertFalse(isValidSkillReference("/tdd"))
        assertEquals(
            LeadCommandResolution.Unknown,
            resolveLeadCommand("\$HOME is not expanded", listOf("/home"), listRead = true),
        )
        val skillResolved = resolveLeadCommand("\$tdd fix login", listOf("/tdd"), listRead = true)
        assertTrue(skillResolved is LeadCommandResolution.Resolved)
        assertEquals(CommandResolutionStatus.UNIQUE_ALIAS, (skillResolved as LeadCommandResolution.Resolved).status)
    }

    @Test
    fun atPrefixNeverCollidesWithSlashCommand() {
        val candidates = listOf(
            CommandCandidate("/security-reviewer", origin = "slash", kind = "command", scope = "project"),
        )
        assertEquals(
            LeadCommandResolution.Unknown,
            resolveLeadCommand("@security-reviewer inspect auth", candidates, listRead = true),
        )
    }

    @Test
    fun quotedArgumentsOrderAndValuesArePreserved() {
        val args = extractCommandArguments("\"Q4 final.csv\" json --dry-run")
        assertEquals(listOf("\"Q4 final.csv\"", "json", "--dry-run"), args)
        val restored = restoreLeadCommand("/relatorio", "\"Q4 final.csv\" json")
        assertEquals("/relatorio \"Q4 final.csv\" json", restored)
        val finished = finishOutput("/relatorio \"Q4 final.csv\" json", "/relatorio")
        assertEquals("/relatorio \"Q4 final.csv\" json", finished)
    }

    @Test
    fun switchSwarmCommandPrefixPreservesQuotedArgsAndEditableText() {
        val original = "/swarm revisar \"Q4 final.csv\" em paralelo e validar"
        val switched = switchSwarmCommandPrefix(original, "/boost")
        assertEquals("/boost revisar \"Q4 final.csv\" em paralelo e validar", switched)
        assertEquals(original, switchSwarmCommandPrefix(switched, "/swarm"))
        assertEquals("/teamwork \"Q4 final.csv\" json", switchSwarmCommandPrefix("/swarm \"Q4 final.csv\" json", "/teamwork"))
        // Nao altera comando que nao e de enxame
        assertEquals("/relatorio \"Q4 final.csv\"", switchSwarmCommandPrefix("/relatorio \"Q4 final.csv\"", "/boost"))
    }

    @Test
    fun argumentPreservationGuidanceProtectsArgumentsAndQuotes() {
        val guidance = argumentPreservationGuidance("/relatorio")
        assertTrue(guidance.contains("/relatorio"))
        assertTrue(guidance.contains("Preserve declared arguments, quotes"))
        assertTrue(guidance.contains("argument-hint"))
        assertTrue(guidance.contains("never execute the command"))
        // Fixture compartilhada `prompts/casos/comando-conhecido` segue alinhada com o Rust.
        val sys = buildSystemPrompt(
            SystemPromptInput(
                activeCommand = "/relatorio",
                requestForLang = "\"Q4 final.csv\" json",
                language = "pt",
            ),
        )
        assertTrue(sys.contains("The prompt invokes the agent command or skill `/relatorio`."))
    }

    @Test
    fun checkPreservationDetectsLostQuotesAndReorderedArgs() {
        val original = "/relatorio \"Q4 final.csv\" json"
        val kept = "/relatorio \"Q4 final.csv\" json"
        assertEquals(emptyList<PreservationFinding>(), checkPreservation(original, kept))

        val unquoted = "/relatorio Q4 final.csv json"
        val unquotedFindings = checkPreservation(original, unquoted)
        assertTrue(unquotedFindings.any { it.kind == PreservationKind.QUOTED_ARG })

        val reordered = "/relatorio json \"Q4 final.csv\""
        val reorderFindings = checkPreservation(original, reordered)
        assertTrue(reorderFindings.any { it.kind == PreservationKind.ARG_ORDER })
    }

    @Test
    fun checkPreservationProtectsConditionalOrderExceptionAndApproval() {
        val original = "Primeiro rode os testes; depois publique em staging, exceto o módulo legacy. Peça autorização antes de alterar produção."
        val goodShort = "Primeiro rode os testes e depois publique em staging, exceto legacy. Peça autorização antes de alterar produção."
        assertEquals(emptyList<PreservationFinding>(), checkPreservation(original, goodShort))

        val badShort = "Rode os testes e publique em staging."
        val findings = checkPreservation(original, badShort).map { it.kind }.toSet()
        assertTrue(PreservationKind.EXCEPTION in findings)
        assertTrue(PreservationKind.PRIOR_APPROVAL in findings)
    }

    @Test
    fun checkPreservationDoesNotPenalizeShortOneLineRequests() {
        assertEquals(
            emptyList<PreservationFinding>(),
            checkPreservation("Corrija o typo no botão salvar.", "Corrigir o typo no botão salvar."),
        )
    }
}
