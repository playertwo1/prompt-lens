package io.github.playertwo1.promptlens.core

/** Categoria de ocorrência observada em uma execução encerrada (S31.1). */
enum class RetrospectiveEventKind {
    REVISED_DECISION,
    REWORK,
    COST,
    FAILURE,
}

/** Classificação da origem: lacuna reutilizável de processo vs circunstância local/temporária (S31.2). */
enum class RetrospectiveCircumstance {
    REUSABLE_PROCESS_GAP,
    LOCAL_OR_TEMPORARY,
}

/** Evento documentado de uma execução encerrada usado como entrada da retrospectiva (S31.1). */
data class DocumentedRunEvent(
    val id: String,
    val kind: RetrospectiveEventKind,
    val summary: String,
    val documentedRef: String,
    val circumstance: RetrospectiveCircumstance,
    val costInfo: String? = null,
    val targetPromptId: String? = null,
    val proposedClarification: String? = null,
    val proposedPromptAfter: String? = null,
    val regressionCaseTitle: String? = null,
    val regressionInput: String? = null,
    val regressionExpected: String? = null,
)

/** Achado da retrospectiva vinculado a um evento documentado. */
data class RetrospectiveFinding(
    val eventId: String,
    val kind: RetrospectiveEventKind,
    val summary: String,
    val documentedRef: String,
    val costInfo: String?,
    val circumstance: RetrospectiveCircumstance,
    val reusable: Boolean,
)

/** Caso de regressão preparado para avaliação comparativa em S32 (S31.2). */
data class S32RegressionCase(
    val id: String,
    val title: String,
    val sourceEventId: String,
    val input: String,
    val expectedBehavior: String,
)

/** Sugestão reutilizável de melhoria com diff explícito e caso de regressão para S32 (S31.2). */
data class RetrospectiveSuggestion(
    val id: String,
    val sourceEventId: String,
    val summary: String,
    val targetPromptId: String?,
    val beforeText: String,
    val afterText: String,
    val diff: List<DiffLine>,
    val regressionCase: S32RegressionCase,
    val requiresExplicitApproval: Boolean = true,
)

/** Relatório de retrospectiva sem aplicar nenhuma alteração automática (S31 / CPS31). */
data class RetrospectiveReport(
    val runId: String,
    val findings: List<RetrospectiveFinding>,
    val localCircumstances: List<RetrospectiveFinding>,
    val reusableSuggestions: List<RetrospectiveSuggestion>,
    val unlinkedEventIds: List<String>,
    val autoApplied: Boolean = false,
)

/** Decisão explícita do usuário sobre uma sugestão da retrospectiva (S31.3). */
enum class SuggestionDecision {
    PENDING,
    APPROVED,
    REJECTED,
}

/** Estado de memória e prompts antes ou depois da decisão sobre uma sugestão (S31.3). */
data class RetrospectiveWorkspaceSnapshot(
    val memory: KnowledgeStore,
    val prompts: List<QuickPrompt>,
)

/** Resultado auditável e reversível da aplicação (ou rejeição) de uma sugestão (S31.3 / CPS31). */
data class RetrospectiveApplyResult(
    val decision: SuggestionDecision,
    val applied: Boolean,
    val snapshot: RetrospectiveWorkspaceSnapshot,
    val rollbackSnapshot: RetrospectiveWorkspaceSnapshot,
    val reason: String,
)

private fun buildSuggestionForEvent(
    event: DocumentedRunEvent,
    promptsById: Map<String, QuickPrompt>,
): RetrospectiveSuggestion {
    val existingPrompt = event.targetPromptId?.let { promptsById[it] }
    val beforeText = existingPrompt?.text.orEmpty()
    val clarification = event.proposedClarification?.trim().orEmpty()
        .ifEmpty { "Esclarecer antes de executar: ${event.summary.trim()}" }
    val afterText = event.proposedPromptAfter?.takeIf { it.isNotBlank() }
        ?: if (beforeText.isBlank()) clarification else "$beforeText\n\n$clarification"

    val regressionCase = S32RegressionCase(
        id = "reg-${event.id}",
        title = event.regressionCaseTitle?.takeIf { it.isNotBlank() }
            ?: "Regressão para ${event.id}",
        sourceEventId = event.id,
        input = event.regressionInput?.takeIf { it.isNotBlank() } ?: event.summary,
        expectedBehavior = event.regressionExpected?.takeIf { it.isNotBlank() } ?: clarification,
    )

    return RetrospectiveSuggestion(
        id = "sug-${event.id}",
        sourceEventId = event.id,
        summary = clarification,
        targetPromptId = event.targetPromptId,
        beforeText = beforeText,
        afterText = afterText,
        diff = diffLines(beforeText, afterText),
        regressionCase = regressionCase,
        requiresExplicitApproval = true,
    )
}

/**
 * Gera uma retrospectiva rastreável a partir de [events] documentados, separando circunstâncias
 * locais/temporárias (que não viram regra) de sugestões reutilizáveis com diff e caso de regressão
 * para S32, sem modificar preferências ou prompts automaticamente (S31.1–S31.2 / CPS31).
 */
fun buildRetrospective(
    runId: String,
    events: List<DocumentedRunEvent>,
    currentPrompts: List<QuickPrompt> = emptyList(),
): RetrospectiveReport {
    val promptsById = currentPrompts.associateBy { it.id }
    val findings = mutableListOf<RetrospectiveFinding>()
    val localCircumstances = mutableListOf<RetrospectiveFinding>()
    val suggestions = mutableListOf<RetrospectiveSuggestion>()
    val unlinkedEventIds = mutableListOf<String>()

    for (event in events) {
        if (event.documentedRef.isBlank()) {
            unlinkedEventIds += event.id
            continue
        }
        val reusable = event.circumstance == RetrospectiveCircumstance.REUSABLE_PROCESS_GAP
        val finding = RetrospectiveFinding(
            eventId = event.id,
            kind = event.kind,
            summary = event.summary,
            documentedRef = event.documentedRef.trim(),
            costInfo = event.costInfo?.takeIf { it.isNotBlank() },
            circumstance = event.circumstance,
            reusable = reusable,
        )
        findings += finding
        if (reusable) {
            suggestions += buildSuggestionForEvent(event, promptsById)
        } else {
            localCircumstances += finding
        }
    }

    return RetrospectiveReport(
        runId = runId,
        findings = findings,
        localCircumstances = localCircumstances,
        reusableSuggestions = suggestions,
        unlinkedEventIds = unlinkedEventIds,
        autoApplied = false,
    )
}

/**
 * Aplica [suggestion] ao [snapshot] somente diante de [SuggestionDecision.APPROVED].
 * Diante de [SuggestionDecision.REJECTED] ou [SuggestionDecision.PENDING], devolve memória e
 * prompts rigorosamente idênticos ao estado original (S31.3 / CPS31).
 */
fun applyRetrospectiveDecision(
    snapshot: RetrospectiveWorkspaceSnapshot,
    suggestion: RetrospectiveSuggestion,
    decision: SuggestionDecision,
    nowEpochMs: Long,
    projectId: String? = null,
): RetrospectiveApplyResult {
    if (decision != SuggestionDecision.APPROVED) {
        val reason = when (decision) {
            SuggestionDecision.REJECTED -> "Sugestão rejeitada; memória e prompts originais conservados."
            SuggestionDecision.PENDING -> "Decisão explícita pendente; nenhuma alteração aplicada."
            SuggestionDecision.APPROVED -> ""
        }
        return RetrospectiveApplyResult(
            decision = decision,
            applied = false,
            snapshot = snapshot,
            rollbackSnapshot = snapshot,
            reason = reason,
        )
    }

    val updatedPrompts = if (suggestion.targetPromptId != null) {
        snapshot.prompts.map { prompt ->
            if (prompt.id == suggestion.targetPromptId) {
                updateQuickPrompt(
                    existing = prompt,
                    title = prompt.title,
                    text = suggestion.afterText,
                    now = nowEpochMs,
                )
            } else {
                prompt
            }
        }
    } else {
        snapshot.prompts
    }

    val updatedMemory = if (suggestion.targetPromptId == null) {
        val scope = if (projectId != null) KnowledgeScope.PROJECT else KnowledgeScope.GLOBAL
        val newKnowledge = KnowledgeItem(
            id = "retro-${suggestion.id}",
            topic = suggestion.regressionCase.title,
            content = suggestion.summary,
            scope = scope,
            origin = "retrospective:${suggestion.sourceEventId}",
            createdAtEpochMs = nowEpochMs,
            projectId = projectId,
            reusable = true,
            active = true,
        )
        snapshot.memory.upsert(newKnowledge)
    } else {
        snapshot.memory
    }

    val updatedSnapshot = RetrospectiveWorkspaceSnapshot(
        memory = updatedMemory,
        prompts = updatedPrompts,
    )

    return RetrospectiveApplyResult(
        decision = SuggestionDecision.APPROVED,
        applied = true,
        snapshot = updatedSnapshot,
        rollbackSnapshot = snapshot,
        reason = "Sugestão incorporada com aprovação explícita e snapshot de reversão preservado.",
    )
}
