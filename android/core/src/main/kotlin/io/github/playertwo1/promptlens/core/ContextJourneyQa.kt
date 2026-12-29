package io.github.playertwo1.promptlens.core

/** Plataforma alvo da matriz de QA por jornada (S29). */
enum class JourneyPlatform {
    ANDROID,
    WINDOWS,
}

/** Papel de cada passo no roteiro ponta a ponta (S29.1). */
enum class JourneyStepKind {
    ENTRY,
    TRANSITION,
    OUTPUT,
    RETURN_TO_ORIGIN,
    EMPTY_INPUT,
    CANCEL,
    INTERRUPTION,
}

/** Estado verificado de cada passo na matriz de jornadas (S29.3). */
enum class JourneyStepStatus {
    PASS,
    FAIL,
    NOT_RUN,
}

/** Passo do roteiro de validação ponta a ponta, separado da observação importada (S29.2). */
data class JourneyStepSpec(
    val id: String,
    val kind: JourneyStepKind,
    val title: String,
    val disposableData: String,
    val expectedOutcome: String,
)

/** Observação importada de uma execução real em uma plataforma. */
data class JourneyObservation(
    val stepId: String,
    val platform: JourneyPlatform,
    val environment: String,
    val observedOutcome: String,
    val matchesExpected: Boolean,
    val duplicateOutputDetected: Boolean = false,
    val buildOrScriptOnly: Boolean = false,
)

/** Célula da matriz confrontando roteiro esperado com prova observada. */
data class JourneyMatrixCell(
    val stepId: String,
    val platform: JourneyPlatform,
    val environment: String?,
    val expected: String,
    val observed: String?,
    val status: JourneyStepStatus,
    val failureReason: String? = null,
)

/** Matriz de jornadas sem navegador ou executor próprio (S29 / CPS29). */
data class JourneyQaMatrix(
    val journeyName: String,
    val scriptSteps: List<JourneyStepSpec>,
    val cells: List<JourneyMatrixCell>,
    val platformSummary: Map<JourneyPlatform, JourneyStepStatus>,
    val executorCreated: Boolean = false,
)

/** Roteiro padrão da jornada CPS29 (selecionar -> projeto -> refinar -> responder -> devolver + interrupção/vazio/cancelar). */
fun defaultCoreJourneySteps(): List<JourneyStepSpec> = listOf(
    JourneyStepSpec(
        id = "select-text",
        kind = JourneyStepKind.ENTRY,
        title = "Selecionar texto no aplicativo de origem",
        disposableData = "Texto descartável: corrigir timeout de login sem alterar pagamento",
        expectedOutcome = "Seleção capturada e enviada ao PromptLens sem truncar",
    ),
    JourneyStepSpec(
        id = "choose-project",
        kind = JourneyStepKind.TRANSITION,
        title = "Escolher projeto",
        disposableData = "Projeto descartável: demo-qa",
        expectedOutcome = "Projeto demo-qa aplicado ao contexto da sessão",
    ),
    JourneyStepSpec(
        id = "refine",
        kind = JourneyStepKind.TRANSITION,
        title = "Refinar texto",
        disposableData = "Refinamento descartável mantendo restrição explícita",
        expectedOutcome = "Prompt refinado preserva ordem e restrições",
    ),
    JourneyStepSpec(
        id = "respond",
        kind = JourneyStepKind.OUTPUT,
        title = "Responder com saída pronta",
        disposableData = "Resposta descartável validada para devolução",
        expectedOutcome = "Resposta exibida uma única vez pronta para devolução",
    ),
    JourneyStepSpec(
        id = "return-to-origin",
        kind = JourneyStepKind.RETURN_TO_ORIGIN,
        title = "Devolver ao aplicativo de origem",
        disposableData = "Campo editável descartável no app de origem",
        expectedOutcome = "Texto devolvido uma única vez no app de origem",
    ),
    JourneyStepSpec(
        id = "interrupt-before-return",
        kind = JourneyStepKind.INTERRUPTION,
        title = "Simular interrupção antes da devolução",
        disposableData = "Troca de app/bloqueio de tela antes de confirmar devolução",
        expectedOutcome = "Nenhuma devolução parcial ou duplicada ao retomar",
    ),
    JourneyStepSpec(
        id = "empty-input",
        kind = JourneyStepKind.EMPTY_INPUT,
        title = "Acionar com entrada vazia",
        disposableData = "Texto vazio",
        expectedOutcome = "Avisa o que falta sem travar ou devolver lixo",
    ),
    JourneyStepSpec(
        id = "cancel-flow",
        kind = JourneyStepKind.CANCEL,
        title = "Cancelar antes de devolver",
        disposableData = "Texto descartável preservado no app de origem",
        expectedOutcome = "Volta ao app de origem com texto original intacto",
    ),
)

private fun evaluateCell(
    step: JourneyStepSpec,
    platform: JourneyPlatform,
    matching: List<JourneyObservation>,
): JourneyMatrixCell {
    if (matching.isEmpty()) {
        return JourneyMatrixCell(
            stepId = step.id,
            platform = platform,
            environment = null,
            expected = step.expectedOutcome,
            observed = null,
            status = JourneyStepStatus.NOT_RUN,
        )
    }
    if (matching.size > 1 || matching.any { it.duplicateOutputDetected }) {
        val last = matching.last()
        return JourneyMatrixCell(
            stepId = step.id,
            platform = platform,
            environment = last.environment,
            expected = step.expectedOutcome,
            observed = matching.joinToString(" | ") { it.observedOutcome },
            status = JourneyStepStatus.FAIL,
            failureReason = "Saída duplicada detectada no passo ${step.id}",
        )
    }
    val obs = matching.single()
    return when {
        obs.buildOrScriptOnly -> JourneyMatrixCell(
            stepId = step.id,
            platform = platform,
            environment = obs.environment,
            expected = step.expectedOutcome,
            observed = obs.observedOutcome,
            status = JourneyStepStatus.NOT_RUN,
            failureReason = "Compilação ou roteiro gerado não aprova jornada",
        )
        !obs.matchesExpected -> JourneyMatrixCell(
            stepId = step.id,
            platform = platform,
            environment = obs.environment,
            expected = step.expectedOutcome,
            observed = obs.observedOutcome,
            status = JourneyStepStatus.FAIL,
            failureReason = "Observado diverge do esperado",
        )
        else -> JourneyMatrixCell(
            stepId = step.id,
            platform = platform,
            environment = obs.environment,
            expected = step.expectedOutcome,
            observed = obs.observedOutcome,
            status = JourneyStepStatus.PASS,
        )
    }
}

/**
 * Confronta o roteiro [steps] com [observations] para cada plataforma em [platforms]:
 * - mantém plataformas sem prova em `NOT_RUN`;
 * - marca saída duplicada (ou múltiplas entregas no mesmo passo) como `FAIL`;
 * - recusa aprovar jornada baseada apenas em compilação ou roteiro gerado.
 */
fun evaluateJourneyMatrix(
    journeyName: String,
    steps: List<JourneyStepSpec>,
    platforms: List<JourneyPlatform>,
    observations: List<JourneyObservation>,
): JourneyQaMatrix {
    val cells = mutableListOf<JourneyMatrixCell>()
    val summary = linkedMapOf<JourneyPlatform, JourneyStepStatus>()

    for (platform in platforms) {
        val platformCells = steps.map { step ->
            val matching = observations.filter { it.platform == platform && it.stepId == step.id }
            evaluateCell(step, platform, matching)
        }
        cells += platformCells
        summary[platform] = when {
            platformCells.any { it.status == JourneyStepStatus.FAIL } -> JourneyStepStatus.FAIL
            platformCells.isEmpty() || platformCells.any { it.status == JourneyStepStatus.NOT_RUN } -> JourneyStepStatus.NOT_RUN
            else -> JourneyStepStatus.PASS
        }
    }

    return JourneyQaMatrix(
        journeyName = journeyName,
        scriptSteps = steps,
        cells = cells,
        platformSummary = summary,
        executorCreated = false,
    )
}
