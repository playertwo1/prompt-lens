package io.github.playertwo1.promptlens.skills

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.FakeAgent
import io.github.playertwo1.promptlens.agent.FakeAgent.Script
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.SendOutcome
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.library.LibraryFile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancel
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SkillLongTextTest {
    private val ref = AccountRef(ProviderRegistry.SIMULATED_PROVIDER_ID, FakeAgent.ACCOUNT_ID)

    private class MemorySkillFile : LibraryFile {
        var bytes: ByteArray? = null
        override fun read() = bytes
        override fun write(bytes: ByteArray) {
            this.bytes = bytes
        }
        override fun quarantine() = true
    }

    @Test
    fun importingSkillsOver32KbAnd64KbRemainsCompatibleWithoutTooLargeBlock() = runTest {
        val catalog = SkillCatalog(MemorySkillFile()).apply { load() }

        val skill45Kb = buildString {
            appendLine("---")
            appendLine("name: Guia Extenso 45K")
            appendLine("description: Skill longa de revisão")
            appendLine("---")
            appendLine("# Guia Extenso")
            appendLine("Regra inicial obrigatória: nunca remova testes existentes.")
            repeat(800) { i ->
                appendLine("Parágrafo de detalhe $i com contexto adicional para validar importação longa.")
            }
            appendLine("Critério final: entregue saída em Markdown.")
        }
        assertTrue("Expected > 32 KB, was ${skill45Kb.length}", skill45Kb.length > 32_000)

        val preview45 = (catalog.preview(skill45Kb, "guia-45k.md") as SkillImportResult.Preview).preview
        assertTrue(preview45.skill.compatible)
        assertFalse(SkillBlock.TooLarge in preview45.skill.blocks)
        assertTrue(preview45.skill.instructions.contains("Regra inicial obrigatória"))
        assertTrue(preview45.skill.instructions.contains("Critério final"))
        assertTrue(catalog.install(preview45))
        assertNotNull(catalog.usable(preview45.skill.ref))

        val skill80Kb = buildString {
            appendLine("---")
            appendLine("name: Guia Extenso 80K")
            appendLine("---")
            appendLine("# Guia 80K")
            repeat(1500) { i ->
                appendLine("Seção detalhada $i com conteúdo técnico de referência para o modelo.")
            }
            appendLine("Encerramento: validar critérios de aceite.")
        }
        assertTrue("Expected > 64 KB, was ${skill80Kb.length}", skill80Kb.length > 64_000)

        val preview80 = (catalog.preview(skill80Kb, "guia-80k.md") as SkillImportResult.Preview).preview
        assertTrue(preview80.skill.compatible)
        assertFalse(SkillBlock.TooLarge in preview80.skill.blocks)
        assertTrue(preview80.skill.instructions.length > 64_000)
    }

    @Test
    fun condenserPreservesKeySectionsAndEnforcesBudget() {
        val longDoc = buildString {
            appendLine("# Objetivo Principal")
            appendLine("Refatorar sincronização offline sem perda de dados.")
            repeat(400) { i ->
                appendLine("Detalhe intermediário $i: explicação longa sem prioridade alta.")
            }
            appendLine()
            appendLine("# Restrições")
            appendLine("- Nunca alterar contrato público da API")
            appendLine("- Sempre validar migração de banco")
            repeat(400) { i ->
                appendLine("Observação repetitiva $i para ocupar espaço acima da janela.")
            }
            appendLine()
            appendLine("# Critério de Aceite")
            appendLine("Todos os testes unitários devem passar com sucesso.")
        }
        val budget = 10_000
        val condensed = SkillTextCondenser.condenseForBudget(longDoc, budget)
        assertTrue("Expected length <= $budget, was ${condensed.length}", condensed.length <= budget)
        assertTrue(condensed.contains("# Objetivo Principal"))
        assertTrue(condensed.contains("Refatorar sincronização offline"))
        assertTrue(condensed.contains("# Restrições"))
        assertTrue(condensed.contains("Nunca alterar contrato público"))
        assertTrue(condensed.contains("# Critério de Aceite"))
        assertTrue(condensed.contains("condensado"))

        val chunks = SkillTextCondenser.splitIntoChunks(longDoc, chunkChars = 5_000)
        assertTrue(chunks.size > 1)
        assertTrue(chunks.all { it.length <= 5_000 })
    }

    @Test
    fun skillSessionHandlesShortAndVeryLongGoalsAndOutputsStructuredMarkdown() = runTest {
        val scope = CoroutineScope(StandardTestDispatcher(testScheduler) + Job())
        val agent = FakeAgent().apply { clearScripts() }
        val catalog = SkillCatalog(MemorySkillFile(), ioDispatcher = StandardTestDispatcher(testScheduler)).apply { load() }
        val store = SessionStore(
            scope = scope,
            adapters = listOf(agent),
            skills = SkillRuntime(catalog, { it }) { "m" },
        )
        val skills = SkillSessions(store, catalog)

        // 1. Texto curto -> saída Markdown estruturada
        val shortSessionId = store.createSession(ref, "simulado-padrao", "Simulado")!!
        agent.enqueue(Script.success("Implementar cache local com TTL de 5 minutos e testes unitários."))
        val shortOutcome = skills.start(shortSessionId, BuiltInSkills.PLAN, "Adicionar cache local", "Planejar")
        advanceUntilIdle()
        assertTrue("Expected Started, got $shortOutcome", shortOutcome is SendOutcome.Started)
        val shortSession = store.sessions.value.first { it.id == shortSessionId }
        val shortMd = skills.proposalMarkdown(shortSession, "Pontos em aberto", "Plano de cache")!!
        assertTrue(shortMd.startsWith("# "))
        assertTrue(shortMd.contains("cache local"))

        // 2. Texto muito longo (> 120 KB) -> condensado sem erro TooLarge e preservando pontos-chave
        val hugeGoal = buildString {
            appendLine("# Objetivo do Projeto")
            appendLine("Construir pipeline resiliente de exportação Markdown.")
            repeat(2500) { i ->
                appendLine("Requisito detalhado $i com informações de contexto e métricas operacionais.")
            }
            appendLine()
            appendLine("# Critério Final")
            appendLine("- Obrigatório gerar arquivo .md válido com índice e critérios de aceite.")
        }
        assertTrue("Expected > 120 KB, was ${hugeGoal.length}", hugeGoal.length > 120_000)

        val longSessionId = store.createSession(ref, "simulado-padrao", "Simulado")!!
        agent.enqueue(
            Script.success(
                """
                # Plano de Exportação Markdown
                ## Objetivo
                Construir pipeline resiliente de exportação Markdown.
                ## Entregas
                1. Condensação por blocos para textos longos.
                2. Exportação em arquivo .md estruturado.
                """.trimIndent(),
            ),
        )
        val longOutcome = skills.start(longSessionId, BuiltInSkills.PLAN, hugeGoal, "Planejar")
        advanceUntilIdle()
        assertTrue("Expected Started for >120KB goal, got $longOutcome", longOutcome is SendOutcome.Started)

        val sentSystem = agent.receivedRequests.last().system.orEmpty()
        assertTrue(sentSystem.contains("Construir pipeline resiliente"))
        assertTrue(sentSystem.contains("# Critério Final"))
        assertTrue(sentSystem.length <= SkillTextCondenser.SAFE_SKILL_INSTRUCTIONS_CHARS + SkillTextCondenser.SAFE_MODEL_CHARS + 5_000)

        val longSession = store.sessions.value.first { it.id == longSessionId }
        val longMd = skills.proposalMarkdown(longSession, "Pontos em aberto", "Plano")!!
        assertTrue(longMd.contains("# Plano de Exportação Markdown"))
        assertTrue(longMd.contains("## Entregas"))

        scope.cancel()
    }
}
