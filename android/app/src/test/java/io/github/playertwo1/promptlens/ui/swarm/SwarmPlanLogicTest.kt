package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.core.MAX_QUICK_TEXT_CHARS
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.TeamworkPath
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.core.WorkspaceIsolation
import io.github.playertwo1.promptlens.core.allSwarmTemplateSpecs
import io.github.playertwo1.promptlens.core.renderSwarmPrompt
import io.github.playertwo1.promptlens.sources.SourceAttachmentId
import io.github.playertwo1.promptlens.swarm.SwarmBudget
import io.github.playertwo1.promptlens.swarm.SwarmContext
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmRunStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.emptyFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.file.Files

class SwarmPlanLogicTest {
    private fun draft() = SwarmDraft(
        SwarmPlan(
            id = "plano",
            version = 1,
            mode = SwarmMode.Parallel,
            goal = "objetivo",
            criteria = listOf("um"),
            budget = SwarmBudget(1, 2, 1),
            tasks = emptyList(),
            context = listOf(SwarmContext("c", "nota", "texto")),
        ),
    )

    @Test
    fun seteTiposOficiaisSemDebateEConversaoDoDraft() {
        val specs = allSwarmTemplateSpecs()
        assertEquals(7, specs.size)
        assertFalse(specs.any { it.id.wireName.contains("debate", ignoreCase = true) })

        val promptDraft = swarmPromptDraftFrom(draft(), SwarmTemplateId.SwarmCrossModel).copy(
            slices = splitPromptLines("modA.kt\nmodB.kt").map { WorkerSlice(owns = it) },
            workspaceIsolation = WorkspaceIsolation.PerWorkerCopy,
            verifierModel = "Claude Opus",
            verification = "rodar testes",
        )
        assertEquals("objetivo", promptDraft.goal)
        assertEquals(listOf("um"), promptDraft.constraints)
        assertEquals(listOf("nota" to "texto"), promptDraft.contextNotes)

        val rendered = renderSwarmPrompt(promptDraft, lang = "pt-BR")
        assertTrue(rendered.startsWith("/swarm objetivo"))
        assertTrue(rendered.contains("modA.kt"))
        assertTrue(rendered.contains("Claude Opus"))
        assertTrue(rendered.contains("Cópias de trabalho isoladas"))
        assertTrue(rendered.contains("nota"))
    }

    @Test
    fun mapeamentoDeModoEValidacaoDoQuickSave() {
        assertEquals(SwarmTemplateId.SwarmParallelImpl, defaultTemplateFor(SwarmMode.Parallel))
        assertEquals(SwarmTemplateId.Boost, defaultTemplateFor(SwarmMode.Boost))
        assertEquals(SwarmTemplateId.Teamwork, defaultTemplateFor(SwarmMode.Teamwork))
        assertEquals(SwarmTemplateId.SwarmInvestigation, defaultTemplateFor(SwarmMode.Debate))

        var called = false
        val tooLong = evaluateQuickSaveStatus(MAX_QUICK_TEXT_CHARS + 1) {
            called = true
            true
        }
        assertEquals(SwarmPromptSaveStatus.TooLong, tooLong)
        assertFalse(called)

        assertEquals(SwarmPromptSaveStatus.Saved, evaluateQuickSaveStatus(100) { true })
        assertEquals(SwarmPromptSaveStatus.Failed, evaluateQuickSaveStatus(100) { false })

        val teamworkPrompt = renderSwarmPrompt(
            swarmPromptDraftFrom(draft(), SwarmTemplateId.Teamwork).copy(
                teamworkPath = TeamworkPath.IterativeCoding,
                teamworkDone = "Testes verdes",
            ),
            lang = "pt-BR",
        )
        assertTrue(teamworkPrompt.startsWith("/teamwork objetivo"))
        assertTrue(teamworkPrompt.contains("keep it small"))
        assertTrue(teamworkPrompt.contains("Testes verdes"))
    }

    private fun newHub(dir: java.io.File): SwarmHub = SwarmHub(
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined),
        store = SwarmRunStore(dir),
        send = { emptyFlow() },
        isUsable = { true },
        redact = { it },
        io = Dispatchers.Unconfined,
    )

    @Test
    fun anexoDeUmMiBFicaEmMemoriaNoHubSemGravarEmDisco() {
        val dir = Files.createTempDirectory("swarm-1mib").toFile()
        try {
            val hub = newHub(dir)
            val bigBody = "A".repeat(1_048_576)
            val bigDraft = SwarmDraft(
                SwarmPlan(
                    id = "plano-1mib",
                    version = 1,
                    mode = SwarmMode.Parallel,
                    goal = "Analisar log grande",
                    criteria = emptyList(),
                    budget = SwarmBudget(1, 2, 1),
                    tasks = emptyList(),
                    context = listOf(SwarmContext("c1", "log.txt", bigBody)),
                ),
            )
            hub.setDraft(bigDraft)
            val initial = { swarmPromptDraftFrom(bigDraft, defaultTemplateFor(bigDraft.plan.mode)) }
            val created = hub.ensurePromptDraft(bigDraft.plan.id, initial)
            assertEquals(1_048_576, created.contextNotes.single().second.length)

            hub.editPromptDraft(bigDraft.plan.id, initial) {
                it.copy(template = SwarmTemplateId.SwarmInvestigation, slices = listOf(WorkerSlice(owns = "hipotese-1")))
            }
            val stored = hub.promptDraft.value
            assertEquals("plano-1mib", stored?.first)
            assertEquals(SwarmTemplateId.SwarmInvestigation, stored?.second?.template)
            assertEquals(1_048_576, stored?.second?.contextNotes?.single()?.second?.length)
            assertTrue(dir.listFiles().orEmpty().isEmpty())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun rascunhoPrivadoFicaApenasEmMemoriaELimpaAoDescartar() {
        val dir = Files.createTempDirectory("swarm-priv").toFile()
        try {
            val hub = newHub(dir)
            val privDraft = SwarmDraft(
                plan = SwarmPlan(
                    id = "plano-privado",
                    version = 1,
                    mode = SwarmMode.Boost,
                    goal = "Segredo corporativo confidencial",
                    criteria = listOf("Não vazar"),
                    budget = SwarmBudget(1, 2, 1),
                    tasks = emptyList(),
                    context = listOf(SwarmContext("c1", "privado", "conteúdo sensível")),
                ),
                isPrivate = true,
            )
            hub.setDraft(privDraft)
            val initial = { swarmPromptDraftFrom(privDraft, defaultTemplateFor(privDraft.plan.mode)) }
            hub.editPromptDraft(privDraft.plan.id, initial) { it.copy(verification = "checar tudo") }

            assertEquals("plano-privado", hub.promptDraft.value?.first)
            assertEquals("checar tudo", hub.promptDraft.value?.second?.verification)
            assertTrue(dir.listFiles().orEmpty().isEmpty())

            hub.setDraft(null)
            assertEquals(null, hub.promptDraft.value)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun sairEVoltarNaMesmaOrigemMantemEdicoesENovaOrigemReinicia() {
        val dir = Files.createTempDirectory("swarm-return").toFile()
        try {
            val hub = newHub(dir)
            val originA = draft()
            hub.setDraft(originA)
            val initialA = { swarmPromptDraftFrom(originA, defaultTemplateFor(originA.plan.mode)) }
            hub.ensurePromptDraft(originA.plan.id, initialA)
            hub.editPromptDraft(originA.plan.id, initialA) {
                it.copy(
                    template = SwarmTemplateId.Teamwork,
                    teamworkPath = TeamworkPath.IterativeCoding,
                    goal = "Objetivo editado pelo usuário",
                    slices = listOf(WorkerSlice(owns = "passo-1")),
                )
            }

            // Sair e voltar à mesma origem mantém o mesmo plan.id e reaproveita o que foi digitado.
            hub.setDraft(originA)
            val resumed = hub.ensurePromptDraft(originA.plan.id, initialA)
            assertEquals(SwarmTemplateId.Teamwork, resumed.template)
            assertEquals(TeamworkPath.IterativeCoding, resumed.teamworkPath)
            assertEquals("Objetivo editado pelo usuário", resumed.goal)
            assertEquals(listOf("passo-1"), resumed.slices.map { it.owns })

            // Abrir de outra origem (novo plan.id) descarta o rascunho anterior.
            val originB = originA.copy(plan = originA.plan.copy(id = "plano-outro", goal = "Outro objetivo"))
            hub.setDraft(originB)
            assertEquals(null, hub.promptDraft.value)
            val fresh = hub.ensurePromptDraft(originB.plan.id) {
                swarmPromptDraftFrom(originB, defaultTemplateFor(originB.plan.mode))
            }
            assertEquals("Outro objetivo", fresh.goal)
            assertEquals(SwarmTemplateId.SwarmParallelImpl, fresh.template)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun retirarFonteLimpaNotasDoPromptDraftMantendoEdicoes() {
        val dir = Files.createTempDirectory("swarm-drop-source").toFile()
        try {
            val hub = newHub(dir)
            val remoteId = SourceAttachmentId("fonte-drive", staleAccepted = false, nonce = "doc-1").encode()
            val sourceDraft = SwarmDraft(
                SwarmPlan(
                    id = "plano-fonte",
                    version = 1,
                    mode = SwarmMode.Parallel,
                    goal = "Objetivo original",
                    criteria = listOf("Sem regressão"),
                    budget = SwarmBudget(1, 2, 1),
                    tasks = emptyList(),
                    context = listOf(
                        SwarmContext(remoteId, "spec.md", "texto secreto do drive"),
                        SwarmContext("local-1", "spec.md", "texto local permitido"),
                    ),
                ),
            )
            hub.setDraft(sourceDraft)
            val initial = { swarmPromptDraftFrom(sourceDraft, defaultTemplateFor(sourceDraft.plan.mode)) }
            hub.ensurePromptDraft(sourceDraft.plan.id, initial)
            hub.editPromptDraft(sourceDraft.plan.id, initial) {
                it.copy(
                    template = SwarmTemplateId.SwarmCrossModel,
                    goal = "Objetivo editado",
                    slices = listOf(WorkerSlice(owns = "modulo-a")),
                )
            }

            val before = renderSwarmPrompt(checkNotNull(hub.promptDraft.value).second, "pt-BR")
            assertTrue(before.contains("texto secreto do drive"))
            assertTrue(before.contains("texto local permitido"))

            hub.dropSources(setOf("fonte-drive"))

            val afterDraft = checkNotNull(hub.promptDraft.value).second
            assertEquals(SwarmTemplateId.SwarmCrossModel, afterDraft.template)
            assertEquals("Objetivo editado", afterDraft.goal)
            assertEquals(listOf("modulo-a"), afterDraft.slices.map { it.owns })
            assertEquals(listOf("spec.md" to "texto local permitido"), afterDraft.contextNotes)

            val after = renderSwarmPrompt(afterDraft, "pt-BR")
            assertFalse(after.contains("texto secreto do drive"))
            assertTrue(after.contains("texto local permitido"))
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun acoesSecundariasEmpilhamEmTelaEstreitaOuFonteGrande() {
        assertTrue(shouldStackSecondaryActions(availableWidthDp = 320f, fontScale = 1.0f))
        assertTrue(shouldStackSecondaryActions(availableWidthDp = 360f, fontScale = 1.3f))
        assertTrue(shouldStackSecondaryActions(availableWidthDp = 600f, fontScale = 1.3f))
        assertTrue(shouldStackSecondaryActions(availableWidthDp = 600f, fontScale = 2.0f))
        assertFalse(shouldStackSecondaryActions(availableWidthDp = 480f, fontScale = 1.0f))
        assertFalse(shouldStackSecondaryActions(availableWidthDp = 440f, fontScale = 1.29f))
    }

    @Test
    fun sanitizeSingleLineInputRemoveQuebrasSemAlterarTextoLimpo() {
        assertEquals("Claude Opus", sanitizeSingleLineInput("Claude Opus"))
        assertEquals("linha um linha dois", sanitizeSingleLineInput("linha um\nlinha dois"))
        assertEquals("linha um linha dois", sanitizeSingleLineInput("linha um\r\nlinha dois"))
        assertEquals("a b c", sanitizeSingleLineInput("a\r\n\r\nb\rc"))
        assertEquals("research", sanitizeSingleLineInput("research"))
    }

    @Test
    fun promptLangTagReconheceInglesEPortugues() {
        assertEquals("en", promptLangTag(java.util.Locale.ENGLISH))
        assertEquals("en", promptLangTag(java.util.Locale.US))
        assertEquals("pt-BR", promptLangTag(java.util.Locale.forLanguageTag("pt-BR")))
        assertEquals("pt-BR", promptLangTag(java.util.Locale.FRENCH))
    }
}
