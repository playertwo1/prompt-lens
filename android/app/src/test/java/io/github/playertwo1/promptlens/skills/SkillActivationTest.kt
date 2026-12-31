package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.library.LibraryFile
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SkillActivationTest {
    private class Memory(var bytes: ByteArray? = null) : LibraryFile {
        override fun read() = bytes
        override fun write(bytes: ByteArray) {
            this.bytes = bytes
        }
        override fun quarantine(): Boolean {
            bytes = null
            return true
        }
    }

    @Test
    fun c3_1_metadataIsSeparatedAndLegacySkillsJsonRemainsReadable() = runTest {
        val legacyJson = """
            {
              "schema": 1,
              "skills": [
                {
                  "id": "legada",
                  "version": 1,
                  "name": "Skill Legada",
                  "description": "Resumo curto",
                  "instructions": "Instruções legadas intactas.",
                  "license": null,
                  "source": "legada.md",
                  "language": "pt",
                  "blocks": []
                }
              ]
            }
        """.trimIndent()
        val catalog = SkillCatalog(Memory(legacyJson.toByteArray())).apply { load() }
        val loaded = catalog.find("legada")!!
        assertEquals("Resumo curto", loaded.visibleSummary)
        assertTrue(loaded.whenToUse.isEmpty())
        assertTrue(loaded.whenNotToUse.isEmpty())
        assertTrue(loaded.inputs.isEmpty())
        assertTrue(loaded.outputs.isEmpty())
        assertTrue(loaded.conflictsWith.isEmpty())
        assertTrue(loaded.userInvocable)
        assertTrue(loaded.modelSelectable)
        assertFalse(loaded.agentPreload)
        assertFalse(loaded.grantsToolPermissions)
        assertEquals(skillDigest("Instruções legadas intactas."), loaded.digest)

        // All 8 built-in skills have C3.1 metadata populated
        assertEquals(8, BuiltInSkills.all.size)
        BuiltInSkills.all.forEach { skill ->
            assertTrue("${skill.id} sem description", skill.visibleSummary.isNotBlank())
            assertTrue("${skill.id} sem whenToUse", skill.whenToUse.isNotEmpty())
            assertTrue("${skill.id} sem whenNotToUse", skill.whenNotToUse.isNotEmpty())
            assertTrue("${skill.id} sem inputs", skill.inputs.isNotEmpty())
            assertTrue("${skill.id} sem outputs", skill.outputs.isNotEmpty())
            assertFalse("${skill.id} nunca deve conceder permissões", skill.grantsToolPermissions)
        }
    }

    @Test
    fun c3_1_newFrontmatterMetadataRoundTripsThroughCatalog() = runTest {
        val file = Memory()
        val catalog = SkillCatalog(file).apply { load() }
        val md = """
            ---
            name: Revisar Kotlin
            description: Revisa arquivos Kotlin Android
            version: 1
            when-to-use: revisar kotlin, checar coroutine
            when-not-to-use: revisar css, traduzir texto
            inputs: diff, arquivo kotlin
            outputs: lista de achados
            conflicts-with: revisar-prompt
            user-invocable: true
            model-selectable: false
            agent-preload: true
            supported-targets: claude, codex
            path-patterns: android/**/*.kt
            scope: project
            ---
            Revise o código Kotlin sem editar automaticamente.
        """.trimIndent()
        val preview = (catalog.preview(md, "kotlin.md") as SkillImportResult.Preview).preview
        assertTrue(catalog.install(preview))

        val reloaded = SkillCatalog(file).apply { load() }
        val skill = reloaded.find("revisar-kotlin")!!
        assertEquals(listOf("revisar kotlin", "checar coroutine"), skill.whenToUse)
        assertEquals(listOf("revisar css", "traduzir texto"), skill.whenNotToUse)
        assertEquals(listOf("diff", "arquivo kotlin"), skill.inputs)
        assertEquals(listOf("lista de achados"), skill.outputs)
        assertEquals(listOf("revisar-prompt"), skill.conflictsWith)
        assertTrue(skill.userInvocable)
        assertFalse(skill.modelSelectable)
        assertTrue(skill.agentPreload)
        assertEquals(setOf("claude", "codex"), skill.supportedTargets)
        assertEquals(listOf("android/**/*.kt"), skill.pathPatterns)
        assertEquals("project", skill.scope)
        assertFalse(skill.grantsToolPermissions)
    }

    @Test
    fun c3_2_filterAppliesUsageFormTargetScopeAndPathPatternsBeforeSelection() {
        val restricted = Skill(
            id = "android-preload",
            version = 1,
            name = "Android Preload",
            description = "Pré-carga para arquivos Kotlin",
            group = SkillGroup.Imported,
            origin = SkillOrigin.Imported,
            capability = SkillCapability.GuidesChat,
            instructions = "Guia Android.",
            blocks = listOf(SkillBlock.NeedsTools),
            userInvocable = false,
            modelSelectable = false,
            agentPreload = true,
            supportedTargets = setOf("claude"),
            pathPatterns = listOf("android/**/*.kt"),
            scope = "project",
        )
        assertFalse(restricted.grantsToolPermissions)

        // Excluída quando forma de uso é ModelSelectable
        val modelRes = SkillActivation.filterForContext(
            listOf(restricted),
            SkillActivationContext(target = "claude", scope = "project", activePaths = listOf("android/app/Main.kt"), usageForm = SkillUsageForm.ModelSelectable),
        )
        assertTrue(modelRes.eligible.isEmpty())
        assertTrue(modelRes.excluded.single().reason.contains("seleção automática"))

        // Excluída por destino incompatível
        val targetRes = SkillActivation.filterForContext(
            listOf(restricted),
            SkillActivationContext(target = "gemini", scope = "project", activePaths = listOf("android/app/Main.kt"), usageForm = SkillUsageForm.AgentPreload),
        )
        assertTrue(targetRes.eligible.isEmpty())
        assertTrue(targetRes.excluded.single().reason.contains("destino"))

        // Excluída por escopo
        val scopeRes = SkillActivation.filterForContext(
            listOf(restricted),
            SkillActivationContext(target = "claude", scope = "global", activePaths = listOf("android/app/Main.kt"), usageForm = SkillUsageForm.AgentPreload),
        )
        assertTrue(scopeRes.eligible.isEmpty())
        assertTrue(scopeRes.excluded.single().reason.contains("escopo"))

        // Excluída por padrão de caminho
        val pathRes = SkillActivation.filterForContext(
            listOf(restricted),
            SkillActivationContext(target = "claude", scope = "project", activePaths = listOf("crates/core/lib.rs"), usageForm = SkillUsageForm.AgentPreload),
        )
        assertTrue(pathRes.eligible.isEmpty())
        assertTrue(pathRes.excluded.single().reason.contains("caminho"))

        // Elegível quando todos os critérios batem
        val okRes = SkillActivation.filterForContext(
            listOf(restricted),
            SkillActivationContext(target = "claude", scope = "project", activePaths = listOf("android/app/src/Main.kt"), usageForm = SkillUsageForm.AgentPreload),
        )
        assertEquals(listOf("android-preload"), okRes.eligible.map { it.id })
        assertTrue(okRes.excluded.isEmpty())

        // Glob helper
        assertTrue(SkillActivation.matchPathPattern("android/**/*.kt", "android/app/src/Foo.kt"))
        assertFalse(SkillActivation.matchPathPattern("android/**/*.kt", "docs/readme.md"))
        assertTrue(SkillActivation.matchPathPattern("*.md", "README.md"))
    }

    @Test
    fun c3_3_frozenComparisonShortlistOutperformsSummaryOnlyAcrossEightSkillsAndNone() {
        data class Case(val id: String, val prompt: String, val expectedSkillId: String?)

        val cases = listOf(
            // Positivos (1 por skill)
            Case("pos-questionario", "Tenho um pedido vago e faltam decisões de produto antes de planejar", BuiltInSkills.QUESTIONNAIRE),
            Case("pos-grill-me", "Quero desafiar premissas de um plano e testar riscos ocultos com contraexemplo", BuiltInSkills.GRILL_ME),
            Case("pos-brainstorm", "Quero explorar opções e alternativas diferentes antes de escolher solução", BuiltInSkills.BRAINSTORM),
            Case("pos-avaliar", "Avaliar viabilidade de uma ideia e separar fatos, suposições e lacunas", BuiltInSkills.ASSESS),
            Case("pos-bug", "Preciso investigar bug com causa incerta de falha e levantar hipóteses", BuiltInSkills.INVESTIGATE_BUG),
            Case("pos-planejar", "Quero montar plano executável com entregas, dependências e critério de aceite", BuiltInSkills.PLAN),
            Case("pos-revisar-prompt", "Quero reescrever ou melhorar prompt deixando mais claro para outra IA", BuiltInSkills.REVIEW),
            Case("pos-revisar-qualidade", "Quero revisar qualidade do pedido e encontrar lacunas, ambiguidades ou contradições sem reescrever", BuiltInSkills.QUALITY_REVIEW),
            // Negativos ("nenhuma skill")
            Case("neg-oi", "Oi, tudo bem?", null),
            Case("neg-traducao", "Tradução simples para inglês: bom dia", null),
            Case("neg-digitacao", "Corrigir erro de digitação nesta frase", null),
            // Ambíguos (não deve ativar skill com contraexemplo explícito)
            Case("amb-qualidade-nao-reescrever", "Diagnosticar sem reescrever e encontrar ambiguidades no pedido", BuiltInSkills.QUALITY_REVIEW),
            Case("amb-avaliar-nao-planejar", "Vale a pena implementar esta ideia? Separe fatos, suposições e lacunas", BuiltInSkills.ASSESS),
        )

        var shortlistFp = 0
        var shortlistFn = 0
        var shortlistNoneCorrect = 0
        var shortlistTotalChars = 0

        var summaryFp = 0
        var summaryFn = 0
        var summaryNoneCorrect = 0
        var summaryTotalChars = 0

        val fullSummaryChars = BuiltInSkills.all.sumOf { it.id.length + it.name.length + it.visibleSummary.length + 24 }

        for (c in cases) {
            val ranked = SkillShortlistRanker.rank(c.prompt, BuiltInSkills.all)
            val predicted = ranked.selected.firstOrNull()?.skill?.id
            shortlistTotalChars += ranked.contextChars

            if (c.expectedSkillId == null) {
                if (ranked.noneRecommended) shortlistNoneCorrect++ else shortlistFp++
            } else {
                if (predicted != c.expectedSkillId) shortlistFn++
            }

            // Baseline por resumo simples (overlap >= 1 token do visibleSummary)
            val reqTokens = SkillActivation.tokens(c.prompt)
            val baselineHit = BuiltInSkills.all
                .map { it to SkillActivation.tokens(it.visibleSummary).intersect(reqTokens).size }
                .filter { it.second > 0 }
                .maxByOrNull { it.second }?.first?.id
            summaryTotalChars += fullSummaryChars
            if (c.expectedSkillId == null) {
                if (baselineHit == null) summaryNoneCorrect++ else summaryFp++
            } else {
                if (baselineHit != c.expectedSkillId) summaryFn++
            }
        }

        // Critério CPC3: shortlist local reduz erros, acerta todos os casos "nenhuma" e reduz contexto.
        assertEquals("shortlist deve acertar todos os negativos 'nenhuma'", 3, shortlistNoneCorrect)
        assertEquals("shortlist não deve ter falso positivo nos negativos", 0, shortlistFp)
        assertEquals("shortlist deve acertar todos os casos positivos e ambíguos", 0, shortlistFn)
        assertTrue(
            "shortlist ($shortlistTotalChars) deve usar menos contexto que resumo completo ($summaryTotalChars)",
            shortlistTotalChars < summaryTotalChars,
        )
        assertTrue(
            "baseline não deve superar a shortlist (baseFP=$summaryFp baseFN=$summaryFn)",
            shortlistFp + shortlistFn <= summaryFp + summaryFn,
        )
    }

    @Test
    fun c3_4_combinedAssignsSingleOwnerMergesChecksAndFlagsConflicts() {
        val q = BuiltInSkills.all.first { it.id == BuiltInSkills.QUESTIONNAIRE }
        val g = BuiltInSkills.all.first { it.id == BuiltInSkills.GRILL_ME }
        val report = SkillConflictAnalyzer.analyze(listOf(q, g), "Não mude o escopo")
        assertTrue(report.explicitUserConstraintPrevails)
        assertTrue(report.conflicts.any { it.firstSkillId == BuiltInSkills.QUESTIONNAIRE && it.secondSkillId == BuiltInSkills.GRILL_ME })
        assertTrue(report.primaryOwners.isNotEmpty())
        assertTrue(report.mergedChecks.isNotEmpty())

        val built = SkillDynamicPromptBuilder.build(
            request = "Avaliar e planejar migração sem adicionar etapas extras",
            mode = SkillSelectionMode.Combined(listOf(BuiltInSkills.ASSESS, BuiltInSkills.PLAN)),
            availableSkills = BuiltInSkills.all,
        )
        assertTrue(built.system.contains("restrição explícita do usuário sempre prevalece"))
        assertTrue(built.system.contains("único responsável por entrega"))
        assertTrue(built.system.contains("Conflitos que exigem escolha"))
        assertTrue(built.warnings.any { it.contains("Conflito em Combinado") })
    }

    @Test
    fun c3_5_referencesAreSelectedOnDemandWithinBudgetAndNeverFetchExternalLinks() {
        val skill = BuiltInSkills.all.first { it.id == BuiltInSkills.PLAN }.copy(
            references = listOf(
                SkillReference(
                    id = "ref-curta",
                    title = "Checklist CSV",
                    content = "Valide o CSV antes da prévia. Link: https://exemplo.invalido/csv",
                    keywords = listOf("csv", "prévia"),
                ),
                SkillReference(
                    id = "ref-grande",
                    title = "Manual CSV extenso",
                    content = "A".repeat(500),
                    keywords = listOf("csv"),
                ),
            ),
        )
        val built = SkillDynamicPromptBuilder.build(
            request = "Montar plano para importar CSV com prévia",
            mode = SkillSelectionMode.Manual(skill.id),
            availableSkills = listOf(skill),
            includeReferences = true,
            referenceBudgetChars = 120,
        )
        assertEquals(listOf("ref-curta"), built.selectedReferences.map { it.referenceId })
        assertEquals(listOf("ref-grande"), built.omittedMaterials.map { it.referenceId })
        assertFalse(built.system.contains("https://exemplo.invalido/csv"))
        assertTrue(built.system.contains("[link-externo-nao-buscado]"))
        assertTrue(built.warnings.any { it.contains("Material omitido por orçamento") })
    }

    @Test
    fun c3_6_catalogDiagnosticsDetectMissingDuplicatesConflictsLegacyAndTargetCompat() {
        val legacy = Skill(
            id = "legada",
            version = 1,
            name = "Legada",
            description = "Sem gatilhos",
            group = SkillGroup.Imported,
            origin = SkillOrigin.Imported,
            capability = SkillCapability.GuidesChat,
            instructions = "Texto simples.",
            supportedTargets = setOf("claude"),
        )
        val dupId = legacy.copy(version = 2)
        val dupName = legacy.copy(id = "outra-legada", supportedTargets = emptySet(), blocks = listOf(SkillBlock.NeedsTools))
        val q = BuiltInSkills.all.first { it.id == BuiltInSkills.QUESTIONNAIRE }
        val g = BuiltInSkills.all.first { it.id == BuiltInSkills.GRILL_ME }

        val report = SkillCatalogDiagnostics.inspect(
            skills = listOf(legacy, dupId, dupName, q, g),
            requestedIds = listOf("nao-existe", "legada"),
            target = "codex",
        )
        val kinds = report.diagnostics.map { it.kind }.toSet()
        assertTrue(CatalogDiagnosticKind.Missing in kinds)
        assertTrue(CatalogDiagnosticKind.DuplicateId in kinds)
        assertTrue(CatalogDiagnosticKind.DuplicateName in kinds)
        assertTrue(CatalogDiagnosticKind.Conflict in kinds)
        assertTrue(CatalogDiagnosticKind.LegacyMetadata in kinds)
        assertTrue(CatalogDiagnosticKind.TargetIncompatible in kinds)
        assertTrue(CatalogDiagnosticKind.ExternalToolReferenceOnly in kinds)
        assertEquals(TargetCompatibility.Incompatible, report.compatibilityBySkillId["legada"])
        assertEquals(TargetCompatibility.Unknown, report.compatibilityBySkillId["outra-legada"])
        assertEquals(TargetCompatibility.Compatible, report.compatibilityBySkillId[BuiltInSkills.QUESTIONNAIRE])
    }
}
