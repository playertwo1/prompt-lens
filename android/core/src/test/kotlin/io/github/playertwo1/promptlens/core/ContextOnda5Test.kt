package io.github.playertwo1.promptlens.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ContextOnda5Test {
    private fun sampleRoutine(): RoutineDraft = RoutineDraft(
        id = "rot-pesquisa-plano-revisao",
        title = "Fluxo de pesquisa, plano e revisão",
        fixedRules = listOf(
            "Não disparar agentes automaticamente",
            "Manter evidências rastreáveis",
        ),
        parameters = listOf(
            RoutineParameter(name = "escopo_tarefa", description = "Recorte desta execução", defaultValue = "Onda 5"),
        ),
        initialInputs = setOf("objetivo"),
        steps = listOf(
            RoutineStep(
                id = "pesquisar",
                name = "Pesquisar",
                owner = "pesquisadora",
                inputs = listOf("objetivo", "escopo_tarefa"),
                outputs = listOf("mapa_fontes"),
                checks = listOf("Todas as fontes possuem caminho e revisão"),
            ),
            RoutineStep(
                id = "planejar",
                name = "Planejar",
                owner = "arquiteta",
                inputs = listOf("mapa_fontes"),
                outputs = listOf("plano_fatiado"),
                checks = listOf("Cada fatia tem critério de aceite"),
            ),
            RoutineStep(
                id = "revisar",
                name = "Revisar",
                owner = "revisora",
                inputs = listOf("plano_fatiado"),
                outputs = listOf("parecer_revisao"),
                checks = listOf("Sem lacunas sem verificação"),
            ),
        ),
    )

    @Test
    fun cps23ConverteMoveRevisaoAntesDoPlanoApontaEntradaAusenteEReabrePreservandoTudo() {
        val extracted = extractRoutineDraft(
            id = "rot-nl",
            title = "Pesquisar para revisar",
            processDescription = "pesquisar → planejar → revisar",
            fixedRules = listOf("Somente texto"),
            parameters = listOf(RoutineParameter("branch", defaultValue = "feat/contexto-s19-s32")),
        )
        assertEquals(listOf("pesquisar", "planejar", "revisar"), extracted.steps.map { it.id })
        assertTrue(validateRoutine(extracted).valid)

        val routine = sampleRoutine()
        assertTrue(validateRoutine(routine).valid)

        val moved = moveRoutineStep(routine, stepId = "revisar", toIndex = 1)
        assertEquals(listOf("pesquisar", "revisar", "planejar"), moved.steps.map { it.id })

        val movedValidation = validateRoutine(moved)
        assertFalse(movedValidation.valid)
        assertTrue(("revisar" to "plano_fatiado") in movedValidation.outOfOrderInputs)
        assertTrue(movedValidation.issues.any { it.kind == RoutineIssueKind.OUT_OF_ORDER_INPUT && it.field == "plano_fatiado" })

        val restored = reorderRoutineSteps(moved, listOf("pesquisar", "planejar", "revisar"))
        assertTrue(validateRoutine(restored).valid)
        assertEquals(routine, restored)

        val serialized = serializeRoutine(restored)
        val reopened = deserializeRoutine(serialized)
        assertEquals(restored, reopened)
        assertEquals(listOf("pesquisadora", "arquiteta", "revisora"), reopened.steps.map { it.owner })
        assertEquals(routine.fixedRules, reopened.fixedRules)
        assertEquals(routine.parameters, reopened.parameters)
    }

    @Test
    fun cps23DetectaCiclosECamposSemProdutor() {
        val withCycleAndMissing = RoutineDraft(
            id = "rot-invalida",
            title = "Rotina com ciclo e campo órfão",
            steps = listOf(
                RoutineStep(
                    id = "etapa-a",
                    name = "Etapa A",
                    owner = "dev-a",
                    inputs = listOf("saida_b", "campo_orfao"),
                    outputs = listOf("saida_a"),
                ),
                RoutineStep(
                    id = "etapa-b",
                    name = "Etapa B",
                    owner = "dev-b",
                    inputs = listOf("saida_a"),
                    outputs = listOf("saida_b"),
                ),
            ),
        )

        val validation = validateRoutine(withCycleAndMissing)
        assertFalse(validation.valid)
        assertEquals(listOf("campo_orfao"), validation.missingProducerFields)
        assertTrue(validation.cycles.isNotEmpty())
        assertTrue(validation.issues.any { it.kind == RoutineIssueKind.CYCLE })
        assertTrue(validation.issues.any { it.kind == RoutineIssueKind.MISSING_PRODUCER && it.field == "campo_orfao" })
    }

    @Test
    fun cps23GeraInstrucoesIndividualEEnxameSemDispararAgentesECancelarNaoSalva() {
        val routine = sampleRoutine()

        val individual = renderRoutineInstructions(
            draft = routine,
            destination = RoutineDestination.INDIVIDUAL,
            runParameterValues = mapOf("escopo_tarefa" to "S23"),
        )
        val swarm = renderRoutineInstructions(
            draft = routine,
            destination = RoutineDestination.SWARM,
            runParameterValues = mapOf("escopo_tarefa" to "S23"),
        )

        assertFalse(individual.agentsDispatched)
        assertFalse(swarm.agentsDispatched)
        assertTrue(individual.text.contains("Regras fixas"))
        assertTrue(individual.text.contains("escopo_tarefa: S23"))
        assertTrue(individual.text.contains("Etapas em ordem"))
        assertTrue(swarm.text.contains("Fatias por responsável"))
        assertTrue(swarm.text.contains("[pesquisadora]"))

        val session = RoutineEditSession(saved = null, working = routine)
        val cancelled = session.moveStep("revisar", 0).cancel()
        assertTrue(cancelled.cancelled)
        assertNull(cancelled.saved)

        val (savedSession, saveValidation) = session.save()
        assertTrue(saveValidation.valid)
        assertEquals(routine, savedSession.saved)

        val modifiedAndCancelled = savedSession.moveStep("revisar", 0).cancel()
        assertEquals(routine, modifiedAndCancelled.saved)
        assertEquals(routine, modifiedAndCancelled.working)
    }

    @Test
    fun cps31SeparaInstrucaoAmbiguaDeIndisponibilidadeTemporariaERejeicaoConservaOriginais() {
        val originalPrompt = QuickPrompt(
            id = "prompt-plano",
            title = "Planejar entrega",
            text = "Monte o plano da entrega atual.",
            folderId = CONTEXT_QUALITY_FOLDER_ID,
            updatedAt = 100L,
        )
        val originalMemory = KnowledgeStore(
            items = listOf(
                KnowledgeItem(
                    id = "mem-1",
                    topic = "Estilo de revisão",
                    content = "Sempre citar arquivo e linha",
                    scope = KnowledgeScope.PROJECT,
                    origin = "user",
                    createdAtEpochMs = 100L,
                    projectId = "prompt-lens",
                ),
            ),
        )
        val snapshot = RetrospectiveWorkspaceSnapshot(
            memory = originalMemory,
            prompts = listOf(originalPrompt),
        )

        val events = listOf(
            DocumentedRunEvent(
                id = "ev-ambiguo",
                kind = RetrospectiveEventKind.REWORK,
                summary = "Instrução ambígua sobre incluir ou não migração de dados",
                documentedRef = "docs/qa/exec-42.md#L12",
                circumstance = RetrospectiveCircumstance.REUSABLE_PROCESS_GAP,
                costInfo = "18k tokens extras",
                targetPromptId = "prompt-plano",
                proposedClarification = "Antes de planejar, confirme se há migração de dados no escopo.",
                regressionCaseTitle = "Pedido sem escopo de migração",
                regressionInput = "Planeje a mudança de armazenamento",
                regressionExpected = "Solicitar confirmação explícita sobre migração antes de detalhar passos",
            ),
            DocumentedRunEvent(
                id = "ev-outage",
                kind = RetrospectiveEventKind.FAILURE,
                summary = "Indisponibilidade temporária da API externa por 3 minutos",
                documentedRef = "docs/qa/exec-42.md#L48",
                circumstance = RetrospectiveCircumstance.LOCAL_OR_TEMPORARY,
                costInfo = "1 tentativa repetida",
            ),
        )

        val report = buildRetrospective("run-42", events, snapshot.prompts)
        assertFalse(report.autoApplied)
        assertTrue(report.unlinkedEventIds.isEmpty())
        assertEquals(2, report.findings.size)
        assertEquals(listOf("ev-outage"), report.localCircumstances.map { it.eventId })
        assertEquals(1, report.reusableSuggestions.size)

        val suggestion = report.reusableSuggestions.first()
        assertEquals("ev-ambiguo", suggestion.sourceEventId)
        assertTrue(suggestion.requiresExplicitApproval)
        assertTrue(suggestion.diff.any { it.kind == DiffLineKind.ADDED })
        assertEquals("reg-ev-ambiguo", suggestion.regressionCase.id)

        val pending = applyRetrospectiveDecision(snapshot, suggestion, SuggestionDecision.PENDING, 200L, "prompt-lens")
        assertFalse(pending.applied)
        assertEquals(snapshot, pending.snapshot)

        val rejected = applyRetrospectiveDecision(snapshot, suggestion, SuggestionDecision.REJECTED, 200L, "prompt-lens")
        assertFalse(rejected.applied)
        assertEquals(originalMemory, rejected.snapshot.memory)
        assertEquals(listOf(originalPrompt), rejected.snapshot.prompts)

        val approved = applyRetrospectiveDecision(snapshot, suggestion, SuggestionDecision.APPROVED, 300L, "prompt-lens")
        assertTrue(approved.applied)
        assertEquals(snapshot, approved.rollbackSnapshot)
        assertTrue(approved.snapshot.prompts.first().text.contains("migração de dados"))
        assertEquals(1, approved.snapshot.prompts.first().revisions.size)
        assertEquals(originalMemory, approved.snapshot.memory)
    }

    @Test
    fun cps31SugestaoSemTargetPromptIdAtualizaMemoriaEPreservaPrompts() {
        val originalPrompt = QuickPrompt(
            id = "prompt-plano",
            title = "Planejar entrega",
            text = "Monte o plano da entrega atual.",
            folderId = CONTEXT_QUALITY_FOLDER_ID,
            updatedAt = 100L,
        )
        val originalMemory = KnowledgeStore(
            items = listOf(
                KnowledgeItem(
                    id = "mem-1",
                    topic = "Estilo de revisão",
                    content = "Sempre citar arquivo e linha",
                    scope = KnowledgeScope.PROJECT,
                    origin = "user",
                    createdAtEpochMs = 100L,
                    projectId = "prompt-lens",
                ),
            ),
        )
        val snapshot = RetrospectiveWorkspaceSnapshot(
            memory = originalMemory,
            prompts = listOf(originalPrompt),
        )
        val events = listOf(
            DocumentedRunEvent(
                id = "ev-proc",
                kind = RetrospectiveEventKind.REWORK,
                summary = "Checklist sem etapa de rollback",
                documentedRef = "docs/qa/exec-44.md#L7",
                circumstance = RetrospectiveCircumstance.REUSABLE_PROCESS_GAP,
                targetPromptId = null,
                proposedClarification = "Sempre documentar plano de rollback antes de publicar.",
            ),
        )
        val suggestion = buildRetrospective("run-44", events, snapshot.prompts).reusableSuggestions.single()
        val approved = applyRetrospectiveDecision(snapshot, suggestion, SuggestionDecision.APPROVED, 300L, "prompt-lens")
        assertTrue(approved.applied)
        assertEquals(listOf(originalPrompt), approved.snapshot.prompts)
        assertEquals(2, approved.snapshot.memory.items.size)
        assertTrue(approved.snapshot.memory.items.any { it.id == "retro-sug-ev-proc" })
    }

    @Test
    fun cps31IgnoraEventoSemReferenciaDocumentadaParaSugestaoReutilizavel() {
        val events = listOf(
            DocumentedRunEvent(
                id = "ev-sem-ref",
                kind = RetrospectiveEventKind.REVISED_DECISION,
                summary = "Decisão mudada sem registro",
                documentedRef = "   ",
                circumstance = RetrospectiveCircumstance.REUSABLE_PROCESS_GAP,
            ),
        )
        val report = buildRetrospective("run-43", events)
        assertEquals(listOf("ev-sem-ref"), report.unlinkedEventIds)
        assertTrue(report.findings.isEmpty())
        assertTrue(report.reusableSuggestions.isEmpty())
    }
}
