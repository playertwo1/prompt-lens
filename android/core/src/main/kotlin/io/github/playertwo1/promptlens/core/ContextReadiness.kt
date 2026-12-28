package io.github.playertwo1.promptlens.core

/** Classificação de prontidão em ordem estrita de gravidade (S30.2 / CPS30). */
enum class ReadinessStatus(val severityRank: Int) {
    BLOCKED(1),
    INSUFFICIENT_EVIDENCE(2),
    READY_WITH_CAVEATS(3),
    READY(4),
}

/** Estado da prova vinculada a um requisito da entrega (S30.1). */
enum class RequirementProofState {
    PASSED,
    FAILED,
    MISSING,
}

/** Vínculo entre requisito, mudança, prova, documentação e compatibilidade. */
data class RequirementTrace(
    val requirementId: String,
    val changeRef: String,
    val proofState: RequirementProofState,
    val required: Boolean = true,
    val documentationUpdated: Boolean = true,
    val compatibilityVerified: Boolean = true,
    val detail: String = "",
)

/** Ressalva registrada na revisão da entrega. */
data class ReadinessCaveat(
    val id: String,
    val summary: String,
    val optional: Boolean = true,
)

/** Dados de entrada para montar o plano de reversão sem executá-lo (S30.3). */
data class RollbackPlanInput(
    val restorePoint: String?,
    val dataToPreserve: List<String> = emptyList(),
    val authorizedAction: String? = null,
    val postReturnCheck: String? = null,
)

/** Roteiro de reversão conferível com sinalização explícita quando desconhecida. */
data class RollbackPlanReport(
    val known: Boolean,
    val restorePoint: String?,
    val dataToPreserve: List<String>,
    val authorizedAction: String?,
    val postReturnCheck: String?,
    val unknowns: List<String>,
    val executed: Boolean = false,
)

/** Entrada completa da avaliação de prontidão de uma entrega. */
data class DeliveryReadinessInput(
    val deliveryId: String,
    val requirements: List<RequirementTrace>,
    val caveats: List<ReadinessCaveat> = emptyList(),
    val rollbackPlan: RollbackPlanInput? = null,
)

/** Parecer de prontidão e recuperação sem nenhuma ação externa (S30 / CPS30). */
data class DeliveryReadinessReport(
    val deliveryId: String,
    val status: ReadinessStatus,
    val blockers: List<String>,
    val missingEvidence: List<String>,
    val optionalCaveats: List<String>,
    val rollback: RollbackPlanReport,
    val externalActionsExecuted: List<String> = emptyList(),
    val readOnly: Boolean = true,
)

/**
 * Monta o plano de reversão a partir de [input] sem executar nada.
 * Quando o ponto de restauração (ou ação/verificação) não é informado, sinaliza `known = false`.
 */
fun buildRollbackPlan(input: RollbackPlanInput?): RollbackPlanReport {
    if (input == null || input.restorePoint.isNullOrBlank()) {
        return RollbackPlanReport(
            known = false,
            restorePoint = null,
            dataToPreserve = input?.dataToPreserve.orEmpty(),
            authorizedAction = input?.authorizedAction?.takeIf { it.isNotBlank() },
            postReturnCheck = input?.postReturnCheck?.takeIf { it.isNotBlank() },
            unknowns = listOf("Ponto de restauração desconhecido; não inventar passos de reversão"),
            executed = false,
        )
    }

    val unknowns = buildList {
        if (input.authorizedAction.isNullOrBlank()) {
            add("Ação autorizada de retorno não informada")
        }
        if (input.postReturnCheck.isNullOrBlank()) {
            add("Verificação pós-retorno não informada")
        }
    }

    return RollbackPlanReport(
        known = unknowns.isEmpty(),
        restorePoint = input.restorePoint.trim(),
        dataToPreserve = input.dataToPreserve,
        authorizedAction = input.authorizedAction?.trim()?.takeIf { it.isNotEmpty() },
        postReturnCheck = input.postReturnCheck?.trim()?.takeIf { it.isNotEmpty() },
        unknowns = unknowns,
        executed = false,
    )
}

/**
 * Avalia prontidão de [input] distinguindo `BLOCKED`, `INSUFFICIENT_EVIDENCE`,
 * `READY_WITH_CAVEATS` e `READY` nessa ordem, com zero ação externa.
 */
fun assessDeliveryReadiness(input: DeliveryReadinessInput): DeliveryReadinessReport {
    val blockers = mutableListOf<String>()
    val missingEvidence = mutableListOf<String>()
    val optionalCaveats = mutableListOf<String>()

    if (input.requirements.isEmpty()) {
        missingEvidence += "Nenhum requisito rastreado na entrega"
    }

    for (req in input.requirements) {
        when (req.proofState) {
            RequirementProofState.FAILED -> blockers += "Falha impeditiva em ${req.requirementId} (${req.changeRef})"
            RequirementProofState.MISSING -> {
                if (req.required) {
                    missingEvidence += "Prova obrigatória ausente para ${req.requirementId} (${req.changeRef})"
                } else {
                    optionalCaveats += "Prova opcional ausente para ${req.requirementId}"
                }
            }
            RequirementProofState.PASSED -> Unit
        }
        if (!req.compatibilityVerified) {
            missingEvidence += "Compatibilidade ainda não verificada em ${req.requirementId}"
        }
        if (req.required && !req.documentationUpdated) {
            missingEvidence += "Documentação pendente para ${req.requirementId}"
        }
    }

    for (caveat in input.caveats) {
        if (caveat.optional) {
            optionalCaveats += caveat.summary
        } else {
            blockers += "Ressalva bloqueante (${caveat.id}): ${caveat.summary}"
        }
    }

    val status = when {
        blockers.isNotEmpty() -> ReadinessStatus.BLOCKED
        missingEvidence.isNotEmpty() -> ReadinessStatus.INSUFFICIENT_EVIDENCE
        optionalCaveats.isNotEmpty() -> ReadinessStatus.READY_WITH_CAVEATS
        else -> ReadinessStatus.READY
    }

    return DeliveryReadinessReport(
        deliveryId = input.deliveryId,
        status = status,
        blockers = blockers,
        missingEvidence = missingEvidence,
        optionalCaveats = optionalCaveats,
        rollback = buildRollbackPlan(input.rollbackPlan),
        externalActionsExecuted = emptyList(),
        readOnly = true,
    )
}
