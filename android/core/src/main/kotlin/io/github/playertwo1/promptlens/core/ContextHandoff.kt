package io.github.playertwo1.promptlens.core

/** Estado de envio/despacho herdado de S9 para evitar repetição em retomadas (S21). */
enum class DispatchStatus {
    NOT_SENT,
    UNCERTAIN,
    SENT,
}

/** Registro de despacho associado a uma ação do pacote de retomada. */
data class DispatchRecord(
    val actionId: String,
    val description: String,
    val status: DispatchStatus,
)

/** Prova citada no pacote de retomada com revisão e caminho opcional. */
data class HandoffProof(
    val id: String,
    val description: String,
    val revision: String,
    val path: String? = null,
)

/** Conclusão registrada no pacote que depende de uma revisão e de um conjunto de provas. */
data class HandoffConclusion(
    val id: String,
    val statement: String,
    val requiredRevision: String,
    val requiredProofIds: Set<String> = emptySet(),
)

/** Pacote mínimo portátil para transferência entre sessões sem histórico (S21.1). */
data class HandoffPackage(
    val goal: String,
    val stopPoint: String,
    val limits: List<String>,
    val decisions: List<String>,
    val revision: String,
    val paths: List<String>,
    val proofs: List<HandoffProof>,
    val conclusions: List<HandoffConclusion> = emptyList(),
    val pendingItems: List<String> = emptyList(),
    val blockers: List<String> = emptyList(),
    val nextAuthorizedAction: String,
    val nextActionId: String? = null,
    val dispatches: List<DispatchRecord> = emptyList(),
    val omittedSensitiveLabels: List<String> = emptyList(),
)

/** Resultado da exportação segura de um pacote de retomada com redação de segredos (S21.2). */
data class HandoffExportResult(
    val sanitizedPackage: HandoffPackage,
    val redactedCount: Int,
    val omittedLabels: List<String>,
)

/** Estado atual observado no workspace ao abrir o pacote em uma sessão limpa. */
data class HandoffWorkspaceState(
    val currentRevision: String,
    val existingPaths: Set<String>,
    val availableProofIds: Set<String>,
)

/** Validade de uma conclusão após reconferência de revisão e provas. */
enum class ConclusionValidity {
    VALID,
    NEEDS_VERIFICATION,
}

/** Conclusão reconferida na retomada com os motivos de invalidação, quando houver. */
data class VerifiedConclusion(
    val conclusion: HandoffConclusion,
    val validity: ConclusionValidity,
    val reasons: List<String>,
)

/** Decisão de autorização para executar um despacho sem duplicar envios (S9 + S21). */
data class DispatchGuardDecision(
    val actionId: String,
    val allowed: Boolean,
    val reason: String,
)

/** Estado reconstituído ao retomar trabalho a partir de um pacote mínimo (S21 / CPS21). */
data class HandoffResumeResult(
    val goal: String,
    val stopPoint: String,
    val limits: List<String>,
    val decisions: List<String>,
    val pendingItems: List<String>,
    val blockers: List<String>,
    val nextAuthorizedAction: String,
    val revisionMatches: Boolean,
    val missingPaths: List<String>,
    val missingProofIds: List<String>,
    val conclusions: List<VerifiedConclusion>,
    val blockedDispatches: List<DispatchGuardDecision>,
    val canExecuteNextAction: Boolean,
)

private class HandoffRedactor {
    var totalCount = 0
        private set
    private val labels = linkedSetOf<String>()

    fun redact(text: String): String {
        val report = redactSecretsDetailed(text)
        totalCount += report.count
        report.entries.forEach { labels += it.label }
        return report.text
    }

    fun omittedLabels(): List<String> = labels.toList()
}

/**
 * Redige dados sensíveis de todos os campos textuais do pacote antes de exportar,
 * registrando os rótulos omitidos sem nunca preservar o valor bruto do segredo.
 */
fun exportHandoffPackage(pkg: HandoffPackage): HandoffExportResult {
    val redactor = HandoffRedactor()
    val sanitized = pkg.copy(
        goal = redactor.redact(pkg.goal),
        stopPoint = redactor.redact(pkg.stopPoint),
        limits = pkg.limits.map(redactor::redact),
        decisions = pkg.decisions.map(redactor::redact),
        paths = pkg.paths.map(redactor::redact),
        proofs = pkg.proofs.map { proof ->
            proof.copy(
                description = redactor.redact(proof.description),
                path = proof.path?.let(redactor::redact),
            )
        },
        conclusions = pkg.conclusions.map { conclusion ->
            conclusion.copy(statement = redactor.redact(conclusion.statement))
        },
        pendingItems = pkg.pendingItems.map(redactor::redact),
        blockers = pkg.blockers.map(redactor::redact),
        nextAuthorizedAction = redactor.redact(pkg.nextAuthorizedAction),
        dispatches = pkg.dispatches.map { record ->
            record.copy(description = redactor.redact(record.description))
        },
    )
    val omitted = (pkg.omittedSensitiveLabels + redactor.omittedLabels()).distinct()
    return HandoffExportResult(
        sanitizedPackage = sanitized.copy(omittedSensitiveLabels = omitted),
        redactedCount = redactor.totalCount,
        omittedLabels = omitted,
    )
}

/**
 * Verifica se [actionId] pode ser despachada na retomada sem violar a regra de S9/S21:
 * envios já concluídos (`SENT`) ou incertos (`UNCERTAIN`) nunca são repetidos.
 */
fun checkDispatchAllowed(pkg: HandoffPackage, actionId: String): DispatchGuardDecision {
    val existing = pkg.dispatches.firstOrNull { it.actionId == actionId }
    return when (existing?.status) {
        DispatchStatus.SENT -> DispatchGuardDecision(
            actionId = actionId,
            allowed = false,
            reason = "Despacho já concluído; repetição bloqueada.",
        )
        DispatchStatus.UNCERTAIN -> DispatchGuardDecision(
            actionId = actionId,
            allowed = false,
            reason = "Envio anterior ficou incerto; não repetir sem confirmação.",
        )
        DispatchStatus.NOT_SENT, null -> DispatchGuardDecision(
            actionId = actionId,
            allowed = true,
            reason = "Ação autorizada para despacho único.",
        )
    }
}

/**
 * Retoma o trabalho apenas a partir de [pkg] e reconferência contra [state]:
 * valida revisão, caminhos e provas, invalida somente as conclusões cujas dependências
 * divergem e bloqueia despachos duplicados ou incertos.
 */
fun resumeFromHandoff(pkg: HandoffPackage, state: HandoffWorkspaceState): HandoffResumeResult {
    val revisionMatches = pkg.revision == state.currentRevision
    val missingPaths = pkg.paths.filterNot { it in state.existingPaths }
    val declaredProofIds = pkg.proofs.map { it.id }.toSet()
    val missingProofIds = pkg.proofs
        .map { it.id }
        .filterNot { it in state.availableProofIds }

    val verifiedConclusions = pkg.conclusions.map { conclusion ->
        val reasons = mutableListOf<String>()
        if (conclusion.requiredRevision != state.currentRevision) {
            reasons += "Revisão divergente: pacote=${conclusion.requiredRevision}, atual=${state.currentRevision}"
        }
        val absentProofs = conclusion.requiredProofIds.filter {
            it !in declaredProofIds || it !in state.availableProofIds
        }
        if (absentProofs.isNotEmpty()) {
            reasons += "Provas ausentes: ${absentProofs.joinToString(", ")}"
        }
        val validity = if (reasons.isEmpty()) ConclusionValidity.VALID else ConclusionValidity.NEEDS_VERIFICATION
        VerifiedConclusion(conclusion = conclusion, validity = validity, reasons = reasons)
    }

    val blockedDispatches = pkg.dispatches
        .filter { it.status != DispatchStatus.NOT_SENT }
        .map { checkDispatchAllowed(pkg, it.actionId) }

    val nextActionAllowed = pkg.nextAuthorizedAction.isNotBlank() &&
        (pkg.nextActionId == null || checkDispatchAllowed(pkg, pkg.nextActionId).allowed)

    return HandoffResumeResult(
        goal = pkg.goal,
        stopPoint = pkg.stopPoint,
        limits = pkg.limits,
        decisions = pkg.decisions,
        pendingItems = pkg.pendingItems,
        blockers = pkg.blockers,
        nextAuthorizedAction = pkg.nextAuthorizedAction,
        revisionMatches = revisionMatches,
        missingPaths = missingPaths,
        missingProofIds = missingProofIds,
        conclusions = verifiedConclusions,
        blockedDispatches = blockedDispatches,
        canExecuteNextAction = nextActionAllowed,
    )
}
