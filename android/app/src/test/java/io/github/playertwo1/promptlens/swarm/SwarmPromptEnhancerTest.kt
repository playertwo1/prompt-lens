package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.core.renderSwarmPrompt
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveFailedException
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.NoProviderException
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmPromptEnhancerTest {
    private class FakeImprover(
        private val respond: (PreparedPayload) -> ImprovedText,
    ) : PromptImprover {
        val captured = mutableListOf<PreparedPayload>()
        override val source: ResultSource = ResultSource.Provider("FakeAI")
        override suspend fun improve(payload: PreparedPayload): ImprovedText {
            captured += payload
            return respond(payload)
        }
    }

    @Test
    fun distinctInputsProduceDistinctAiContextualizedPromptsAndRedactSecrets() = runTest {
        val improver = FakeImprover { payload ->
            val user = payload.user
            val text = when {
                "Room" in user -> """
                    /swarm Migrar tabela de notas do Room v4 para v5 preservando histórico offline.

                    ## Divisão de trabalho
                    - `@migration`: cria Migration(4, 5) com fallback proibido e testes instrumentados.
                    - `@dao`: adapta NoteDao para expor `syncedAt` sem quebrar queries existentes.
                    - `@verifier`: valida upgrade com banco v4 preenchido e confere zero perda de dados.
                """.trimIndent()
                "latência" in user -> """
                    /swarm Investigar pico de latência p99 no endpoint de busca sem alterar arquivos.

                    ## Hipóteses em paralelo (somente leitura)
                    - Índice full-text ausente após reindexação noturna.
                    - Pool de conexões saturado por consultas sem paginação.
                """.trimIndent()
                else -> error("Unexpected payload: $user")
            }
            ImprovedText(text, ResultSource.Provider("FakeAI"))
        }

        val enhancer = SwarmPromptEnhancer(
            improver = improver,
            redact = { it.replace("sk-secret-123", "[OCULTO]") },
        )

        val migrationDraft = SwarmPromptDraft(
            template = SwarmTemplateId.SwarmParallelImpl,
            target = SwarmTarget.Antigravity,
            goal = "Migrar banco Room v4 para v5 com chave sk-secret-123",
            slices = listOf(
                WorkerSlice(name = "migration", owns = "data/Migration4To5.kt", avoid = "ui/**"),
                WorkerSlice(name = "dao", owns = "data/NoteDao.kt"),
            ),
            constraints = listOf("Sem destructive migration"),
            verification = "./gradlew testDebugUnitTest",
        )

        val investigationDraft = SwarmPromptDraft(
            template = SwarmTemplateId.SwarmInvestigation,
            target = SwarmTarget.Antigravity,
            goal = "Investigar latência p99 alta na busca de prompts",
            slices = listOf(
                WorkerSlice(owns = "Índice full-text"),
                WorkerSlice(owns = "Pool de conexões"),
            ),
        )

        val migrationResult = enhancer.enhance(migrationDraft, lang = "pt-BR")
        val investigationResult = enhancer.enhance(investigationDraft, lang = "pt-BR")

        assertTrue(migrationResult is SwarmEnhanceResult.Enhanced)
        assertTrue(investigationResult is SwarmEnhanceResult.Enhanced)
        assertEquals(2, improver.captured.size)

        // Verifica que o prompt enviado à IA adaptou instruções ao modo e ocultou segredos.
        val firstPayload = improver.captured[0]
        assertTrue(firstPayload.system.contains("NÃO copie moldes genéricos"))
        assertTrue(firstPayload.system.contains("implementação paralela"))
        assertFalse(firstPayload.user.contains("sk-secret-123"))
        assertTrue(firstPayload.user.contains("[OCULTO]"))
        assertTrue(firstPayload.user.contains("data/Migration4To5.kt"))

        val secondPayload = improver.captured[1]
        assertTrue(secondPayload.system.contains("SOMENTE LEITURA"))
        assertTrue(secondPayload.user.contains("Índice full-text"))

        // Resultados são distintos e contextualizados ao domínio de cada entrada.
        assertNotEquals(migrationResult.textValue, investigationResult.textValue)
        assertTrue(migrationResult.textValue.contains("Migration(4, 5)"))
        assertTrue(investigationResult.textValue.contains("latência p99"))
        assertTrue(investigationResult.textValue.contains("somente leitura"))
    }

    @Test
    fun fallsBackSafelyToDeterministicTemplateWhenNoProviderOrFailure() = runTest {
        val draft = SwarmPromptDraft(
            template = SwarmTemplateId.Boost,
            goal = "Eliminar deadlock na fila de sincronização",
        )
        val expectedFallback = renderSwarmPrompt(draft, "pt-BR")

        val noProviderEnhancer = SwarmPromptEnhancer(improver = null)
        val noProviderResult = noProviderEnhancer.enhance(draft, "pt-BR")
        assertTrue(noProviderResult is SwarmEnhanceResult.Fallback)
        assertEquals(SwarmFallbackReason.NoProvider, (noProviderResult as SwarmEnhanceResult.Fallback).reason)
        assertEquals(expectedFallback, noProviderResult.text)

        val throwingNoProvider = SwarmPromptEnhancer(
            improver = FakeImprover { throw NoProviderException() },
        )
        val thrownNoProviderResult = throwingNoProvider.enhance(draft, "pt-BR")
        assertEquals(SwarmFallbackReason.NoProvider, (thrownNoProviderResult as SwarmEnhanceResult.Fallback).reason)
        assertEquals(expectedFallback, thrownNoProviderResult.text)

        val failingEnhancer = SwarmPromptEnhancer(
            improver = FakeImprover { throw ImproveFailedException(FailureReason.Offline) },
        )
        val failedResult = failingEnhancer.enhance(draft, "pt-BR")
        assertEquals(SwarmFallbackReason.Failed, (failedResult as SwarmEnhanceResult.Fallback).reason)
        assertEquals(expectedFallback, failedResult.text)
    }
}
