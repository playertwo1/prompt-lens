package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.core.ModeAdvice
import io.github.playertwo1.promptlens.core.ModeAnswers
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.WorkMode
import io.github.playertwo1.promptlens.core.recommendMode
import java.security.MessageDigest

/** Orçamento declarado pelo usuário para orientar o conselheiro estendido (C5.1). */
enum class BudgetTier(val wireName: String) {
    Tight("tight"),
    Standard("standard"),
    Flexible("flexible"),
}

/** Perfis experimentais de colaboração introduzidos na fase C5 (sempre opt-in). */
enum class CollaborationProfile(val wireName: String, val labelPt: String) {
    InterfaceAgreement("interface_agreement", "Acordo de interface"),
    VersionReconciliation("version_reconciliation", "Reconciliação sobre versão fixa"),
}

/** Estado explícito de avaliação/prova conforme CPC5. Ausência de retorno nunca é aprovação. */
enum class EvaluationStatus(val wireName: String) {
    Observed("observed"),
    NotRun("NOT_RUN"),
}

/** Decisão de promoção de um perfil piloto no gate CPC5. */
enum class PilotDecisionStatus(val wireName: String) {
    OptInPilotNotRun("opt_in_pilot_not_run"),
    Promoted("promoted"),
    Rejected("rejected"),
}

/** Códigos estáveis de justificativa emitidos pelo conselheiro estendido (C5.1). */
enum class CollaborationReason(val wireName: String, private val pt: String, private val en: String) {
    ManualOverridePreserved(
        "manual_override_preserved",
        "Escolha manual preservada; avisos de custo e suporte seguem apenas informativos.",
        "Manual choice preserved; cost and support warnings remain informational only.",
    ),
    TieFavorsSimple(
        "tie_favors_simple",
        "Empate sem ganho comprovado: manter agente único como opção mais simples.",
        "Tie without proven gain: keep single agent as the simpler option.",
    ),
    BudgetConstraintFavorsSimple(
        "budget_constraint_favors_simple",
        "Orçamento apertado: priorizar agente único para evitar contexto repetido e cota extra.",
        "Tight budget: prefer single agent to avoid repeated context and extra quota.",
    ),
    TargetUnsupportedFallback(
        "target_unsupported_fallback",
        "Destino sem suporte de delegação confirmado: recuar para agente único.",
        "Target lacks confirmed delegation support: fall back to single agent.",
    ),
    DeliveryDependencySuggestsInterfaceAgreement(
        "delivery_dependency_suggests_interface_agreement",
        "Há dependência entre entregas: o piloto opt-in de acordo de interface ajuda a congelar o contrato antes de dividir.",
        "Deliveries depend on each other: the opt-in interface-agreement pilot helps freeze the contract before splitting.",
    ),
    DivergentReviewSuggestsVersionReconciliation(
        "divergent_review_suggests_version_reconciliation",
        "Revisão ou investigação sobre versão fixa: o piloto opt-in de reconciliação separa autor e verificador com evidência.",
        "Review or investigation on a fixed version: the opt-in reconciliation pilot separates author and verifier with evidence.",
    ),
    CoordinatorCentralizesTransfer(
        "coordinator_centralizes_transfer",
        "Destino não confirma lista compartilhada para conversa direta: centralizar a transferência no coordenador.",
        "Target does not confirm a shared task list for direct peer chat: centralize transfer in the coordinator.",
    ),
    ;

    fun text(lang: String = "pt"): String = if (lang == "en") en else pt
}

/** Entrada do conselheiro estendido (C5.1), preservando [ModeAnswers] existente. */
data class CollaborationAdviceInput(
    val answers: ModeAnswers,
    val hasDeliveryDependency: Boolean = false,
    val needsDirectPeerChat: Boolean = false,
    val budgetTier: BudgetTier = BudgetTier.Standard,
    val target: SwarmTarget? = null,
    val targetCapability: TargetDelegationCapability? = null,
    val supportsSharedTaskList: Boolean = false,
    val manualOverride: WorkMode? = null,
    val tie: Boolean = false,
)

/** Recomendação estendida (C5.1). Mantém estratégia separada da capacidade do destino. */
data class CollaborationAdvice(
    val baseAdvice: ModeAdvice,
    val recommendedMode: WorkMode,
    val manualOverrideApplied: Boolean,
    val recommendedProfile: CollaborationProfile?,
    val profileOptIn: Boolean,
    val pilotStatus: PilotDecisionStatus,
    val useSharedTaskList: Boolean,
    val targetSupport: TargetSupportStatus,
    val reasons: List<CollaborationReason>,
    val warnings: List<String>,
    val alternativePreserved: WorkMode = WorkMode.SingleAgent,
    val strategyIndependentOfTarget: Boolean = true,
)

/** Conselheiro estendido C5.1 que delega para [recommendMode] sem alterar `android/core/`. */
object SwarmCollaborationAdvisor {
    fun recommend(input: CollaborationAdviceInput): CollaborationAdvice {
        val base = recommendMode(input.answers)
        val capability = input.targetCapability ?: input.target?.let(::defaultTargetCapability)
        val targetSupport = capability?.status ?: TargetSupportStatus.Unknown
        val delegationSupported = capability?.supportsDelegation ?: true

        val reasons = mutableListOf<CollaborationReason>()
        val warnings = base.warnings.map { it.text("pt") }.toMutableList()

        val (selectedMode, manualApplied) = selectMode(
            input = input,
            base = base,
            capability = capability,
            delegationSupported = delegationSupported,
            reasons = reasons,
            warnings = warnings,
        )
        val pilotProfile = selectPilotProfile(input, selectedMode, reasons)

        val useSharedList = input.needsDirectPeerChat &&
            input.supportsSharedTaskList &&
            (capability?.supportsDelegation == true)
        if (input.needsDirectPeerChat && !useSharedList) {
            reasons += CollaborationReason.CoordinatorCentralizesTransfer
        }

        return CollaborationAdvice(
            baseAdvice = base,
            recommendedMode = selectedMode,
            manualOverrideApplied = manualApplied,
            recommendedProfile = pilotProfile,
            profileOptIn = true,
            pilotStatus = PilotDecisionStatus.OptInPilotNotRun,
            useSharedTaskList = useSharedList,
            targetSupport = targetSupport,
            reasons = reasons.distinct(),
            warnings = warnings.distinct(),
        )
    }

    private fun selectMode(
        input: CollaborationAdviceInput,
        base: ModeAdvice,
        capability: TargetDelegationCapability?,
        delegationSupported: Boolean,
        reasons: MutableList<CollaborationReason>,
        warnings: MutableList<String>,
    ): Pair<WorkMode, Boolean> {
        val override = input.manualOverride
        return when {
            override != null -> {
                reasons += CollaborationReason.ManualOverridePreserved
                appendManualOverrideWarnings(override, input.budgetTier, delegationSupported, warnings)
                override to true
            }
            input.tie -> {
                reasons += CollaborationReason.TieFavorsSimple
                WorkMode.SingleAgent to false
            }
            isTightBudgetDowngrade(input.budgetTier, base.mode) -> {
                reasons += CollaborationReason.BudgetConstraintFavorsSimple
                warnings += "Recomendação reduzida para agente único devido ao orçamento apertado."
                WorkMode.SingleAgent to false
            }
            capability != null && !capability.supportsDelegation && base.mode != WorkMode.SingleAgent -> {
                reasons += CollaborationReason.TargetUnsupportedFallback
                warnings += "Destino `${input.target?.wireName ?: "desconhecido"}` sem delegação suportada: alternativa individual preservada."
                WorkMode.SingleAgent to false
            }
            else -> base.mode to false
        }
    }

    private fun appendManualOverrideWarnings(
        override: WorkMode,
        budgetTier: BudgetTier,
        delegationSupported: Boolean,
        warnings: MutableList<String>,
    ) {
        if (override == WorkMode.SingleAgent) return
        if (!delegationSupported) {
            warnings += "Escolha manual usa `${override.wireName}`, mas o destino não confirma suporte a delegação."
        }
        if (budgetTier == BudgetTier.Tight) {
            warnings += "Escolha manual com orçamento apertado pode consumir mais cota do que agente único."
        }
    }

    private fun isTightBudgetDowngrade(budgetTier: BudgetTier, mode: WorkMode): Boolean = budgetTier == BudgetTier.Tight && mode != WorkMode.SingleAgent && mode != WorkMode.Subagent

    private fun selectPilotProfile(
        input: CollaborationAdviceInput,
        selectedMode: WorkMode,
        reasons: MutableList<CollaborationReason>,
    ): CollaborationProfile? {
        if (input.tie || input.budgetTier == BudgetTier.Tight) return null
        return when {
            input.hasDeliveryDependency &&
                (selectedMode == WorkMode.SwarmParallelImpl || selectedMode == WorkMode.Teamwork) -> {
                reasons += CollaborationReason.DeliveryDependencySuggestsInterfaceAgreement
                CollaborationProfile.InterfaceAgreement
            }
            selectedMode == WorkMode.SwarmInvestigation || selectedMode == WorkMode.Boost -> {
                reasons += CollaborationReason.DivergentReviewSuggestsVersionReconciliation
                CollaborationProfile.VersionReconciliation
            }
            else -> null
        }
    }
}

// ---------------------------------------------------------------------------
// C5.2 — Piloto 1: Acordo de interface
// ---------------------------------------------------------------------------

/** Exemplo de entrada/saída congelado antes de dividir a implementação entre pares. */
data class InterfaceContractExample(
    val name: String,
    val version: Int,
    val requiredFields: List<String>,
    val validInputSample: String,
    val expectedValidOutput: String,
    val invalidInputSample: String,
    val expectedInvalidOutput: String,
    val frozen: Boolean,
) {
    /** Assinatura determinística usada para detectar mutação silenciosa do contrato. */
    fun digest(): String {
        val canonical = buildString {
            append(name.trim()).append('|')
            append(version).append('|')
            append(requiredFields.map { it.trim() }.sorted().joinToString(",")).append('|')
            append(validInputSample.trim()).append('|')
            append(expectedValidOutput.trim()).append('|')
            append(invalidInputSample.trim()).append('|')
            append(expectedInvalidOutput.trim())
        }
        val bytes = MessageDigest.getInstance("SHA-256").digest(canonical.toByteArray(Charsets.UTF_8))
        return bytes.take(8).joinToString("") { "%02x".format(it) }
    }
}

/** Incompatibilidade detectada ao comparar uma revisão candidata com o contrato congelado. */
sealed interface ContractBreakingChange {
    val summary: String

    data class FieldRemoved(val field: String) : ContractBreakingChange {
        override val summary: String = "Campo obrigatório removido do contrato: `$field`."
    }

    data class VersionRegressedOrUnchanged(val baselineVersion: Int, val candidateVersion: Int) : ContractBreakingChange {
        override val summary: String =
            "Contrato alterado sem avanço de versão (base v$baselineVersion, candidata v$candidateVersion)."
    }

    data class SampleCleared(val sampleName: String) : ContractBreakingChange {
        override val summary: String = "Exemplo obrigatório esvaziado: `$sampleName`."
    }

    data class SilentSampleMutation(val baselineDigest: String, val candidateDigest: String) : ContractBreakingChange {
        override val summary: String =
            "Exemplos de entrada/saída alterados na mesma versão (base `$baselineDigest`, candidata `$candidateDigest`)."
    }
}

/** Configuração do piloto 1 (líder + exatamente 2 pares + verificador identificado). */
data class InterfaceAgreementSpec(
    val planId: String,
    val goal: String,
    val mode: SwarmMode,
    val leaderId: String,
    val peerIds: List<String>,
    val verifierId: String,
    val contract: InterfaceContractExample,
    val target: SwarmTarget,
    val targetCapability: TargetDelegationCapability = defaultTargetCapability(target),
    val supportsSharedTaskList: Boolean = false,
    val seat: SwarmSeat,
)

/** Resultado da validação do piloto de acordo de interface. */
data class InterfaceAgreementResult(
    val valid: Boolean,
    val issues: List<String>,
    val useSharedTaskList: Boolean,
    val coordinationMode: String,
    val plan: SwarmPlan?,
    val contractDigest: String,
)

object InterfaceAgreementPilot {
    fun buildAndValidate(spec: InterfaceAgreementSpec): InterfaceAgreementResult {
        val issues = mutableListOf<String>()
        validateParticipants(spec, issues)
        validateContract(spec.contract, issues)

        val useSharedTaskList = spec.supportsSharedTaskList && spec.targetCapability.supportsDelegation
        val coordinationMode = if (useSharedTaskList) {
            "shared_task_list"
        } else {
            "coordinator_centralized"
        }

        val plan = if (issues.isEmpty()) buildPlan(spec, coordinationMode) else null

        return InterfaceAgreementResult(
            valid = issues.isEmpty(),
            issues = issues,
            useSharedTaskList = useSharedTaskList,
            coordinationMode = coordinationMode,
            plan = plan,
            contractDigest = spec.contract.digest(),
        )
    }

    private fun validateParticipants(spec: InterfaceAgreementSpec, issues: MutableList<String>) {
        if (spec.mode != SwarmMode.Parallel && spec.mode != SwarmMode.Teamwork) {
            issues += "Piloto de acordo de interface deve usar modo `parallel` ou `teamwork`."
        }
        if (spec.leaderId.isBlank()) issues += "Líder obrigatório não informado."
        if (spec.peerIds.size != 2 || spec.peerIds.any { it.isBlank() }) {
            issues += "O piloto exige exatamente dois pares identificados."
        }
        if (spec.verifierId.isBlank()) issues += "Verificador obrigatório não informado."

        val allIds = listOf(spec.leaderId) + spec.peerIds + spec.verifierId
        if (allIds.filter { it.isNotBlank() }.toSet().size != allIds.size) {
            issues += "Líder, pares e verificador precisam ter identificadores distintos."
        }
    }

    private fun validateContract(contract: InterfaceContractExample, issues: MutableList<String>) {
        if (!contract.frozen) {
            issues += "Contrato de interface deve ser congelado antes de dividir a implementação."
        }
        if (contract.version < 1) {
            issues += "Versão do contrato de interface deve ser >= 1."
        }
        if (contract.requiredFields.isEmpty()) {
            issues += "Contrato precisa declarar ao menos um campo obrigatório."
        }
        if (contract.validInputSample.isBlank() || contract.expectedValidOutput.isBlank()) {
            issues += "Contrato congelado precisa de exemplo de entrada e saída válida."
        }
        if (contract.invalidInputSample.isBlank() || contract.expectedInvalidOutput.isBlank()) {
            issues += "Contrato congelado precisa de exemplo de entrada e saída inválida."
        }
    }

    private fun buildPlan(spec: InterfaceAgreementSpec, coordinationMode: String): SwarmPlan {
        val peerTasks = spec.peerIds.mapIndexed { idx, peerId ->
            SwarmTaskSpec(
                id = peerId,
                title = "Par ${idx + 1}",
                role = if (spec.mode == SwarmMode.Parallel) SwarmRole.Worker else SwarmRole.Executor,
                instructions = "Seguir contrato congelado `${spec.contract.name}` v${spec.contract.version} (digest=${spec.contract.digest()}).",
                account = spec.seat.account,
                modelId = spec.seat.modelId,
                dependsOn = if (spec.mode == SwarmMode.Teamwork && idx > 0) listOf(spec.peerIds[idx - 1]) else emptyList(),
                accountName = spec.seat.accountName,
                modelName = spec.seat.modelName,
            )
        }
        val leaderTask = SwarmTaskSpec(
            id = spec.leaderId,
            title = "Líder",
            role = SwarmRole.Integrator,
            instructions = "Consolidar resultados dos dois pares e registrar bloqueios ($coordinationMode).",
            account = spec.seat.account,
            modelId = spec.seat.modelId,
            dependsOn = spec.peerIds,
            accountName = spec.seat.accountName,
            modelName = spec.seat.modelName,
        )
        val verifierTask = SwarmTaskSpec(
            id = spec.verifierId,
            title = "Verificador",
            role = SwarmRole.Verifier,
            instructions = "Confrontar entrada válida e inválida contra contrato `${spec.contract.name}` v${spec.contract.version}.",
            account = spec.seat.account,
            modelId = spec.seat.modelId,
            dependsOn = listOf(spec.leaderId),
            accountName = spec.seat.accountName,
            modelName = spec.seat.modelName,
        )
        return SwarmPlan(
            id = spec.planId,
            version = spec.contract.version,
            mode = spec.mode,
            goal = spec.goal,
            criteria = listOf(
                "Contrato congelado: ${spec.contract.name} v${spec.contract.version}",
                "Campos obrigatórios: ${spec.contract.requiredFields.joinToString(", ")}",
                "Coordenação: $coordinationMode",
            ),
            budget = SwarmBudget(maxCalls = 4, maxConcurrency = 2, maxIterations = 1),
            tasks = peerTasks + leaderTask + verifierTask,
        )
    }

    /** Detecta alterações incompatíveis entre o contrato congelado e uma versão candidata. */
    fun detectIncompatibleContractChange(
        baseline: InterfaceContractExample,
        candidate: InterfaceContractExample,
    ): List<ContractBreakingChange> {
        val changes = mutableListOf<ContractBreakingChange>()
        val candidateFields = candidate.requiredFields.map { it.trim() }.toSet()
        for (field in baseline.requiredFields.map { it.trim() }) {
            if (field !in candidateFields) {
                changes += ContractBreakingChange.FieldRemoved(field)
            }
        }
        if (candidate.validInputSample.isBlank()) changes += ContractBreakingChange.SampleCleared("validInputSample")
        if (candidate.expectedValidOutput.isBlank()) changes += ContractBreakingChange.SampleCleared("expectedValidOutput")
        if (candidate.invalidInputSample.isBlank()) changes += ContractBreakingChange.SampleCleared("invalidInputSample")
        if (candidate.expectedInvalidOutput.isBlank()) changes += ContractBreakingChange.SampleCleared("expectedInvalidOutput")

        val baseDigest = baseline.digest()
        val candDigest = candidate.digest()
        if (baseDigest != candDigest) {
            if (candidate.version <= baseline.version) {
                changes += ContractBreakingChange.VersionRegressedOrUnchanged(baseline.version, candidate.version)
                changes += ContractBreakingChange.SilentSampleMutation(baseDigest, candDigest)
            }
        }
        return changes
    }
}

// ---------------------------------------------------------------------------
// C5.3 — Piloto 2: Reconciliação sobre versão fixa
// ---------------------------------------------------------------------------

/** Classificação explícita de uma objeção na reconciliação por evidência (C5.3). */
enum class ObjectionClassification(val wireName: String) {
    Confirmed("confirmed"),
    Refuted("refuted"),
    Inconclusive("inconclusive"),
    NotRun("NOT_RUN"),
}

/** Estado consolidado da rodada de reconciliação sobre versão fixa. */
enum class ReconciliationStatus(val wireName: String) {
    Reconciled("reconciled"),
    Reopened("reopened"),
    NeedsEvidence("needs_evidence"),
    NotRun("NOT_RUN"),
}

/** Objeção vinculada a critério, evidência e versão fixa do artefato. */
data class ReconciliationObjection(
    val id: String,
    val authorTaskId: String,
    val verifierTaskId: String,
    val artifactId: String,
    val artifactVersion: Int,
    val criterion: String,
    val evidence: String,
    val affectedConclusionIds: List<String>,
    val classification: ObjectionClassification,
)

/** Registro de ausência de retorno de um verificador — sempre `NOT_RUN`, nunca aprovação. */
data class MissingVerifierReturn(
    val verifierTaskId: String,
    val status: EvaluationStatus = EvaluationStatus.NotRun,
    val note: String = "Ausência de retorno do verificador marcada como NOT_RUN (nunca como aprovação).",
)

/** Resultado da reconciliação sobre versão fixa preservando o escopo de R12. */
data class ReconciliationResult(
    val artifactId: String,
    val artifactVersion: Int,
    val status: ReconciliationStatus,
    val missingReturns: List<MissingVerifierReturn>,
    val rejectedObjectionIssues: List<String>,
    val reopenedConclusionIds: Set<String>,
    val preservedConclusionIds: Set<String>,
    val r12GenericReviewScopeExpanded: Boolean = false,
    val r12ScopeNote: String =
        "Escopo de R12 preservado: não expande o estilo genérico Revisão (revertido após 3 a 11 com 4 empates).",
)

object VersionReconciliationPilot {
    fun reconcile(
        artifactId: String,
        artifactVersion: Int,
        authorTaskId: String,
        verifierTaskIds: List<String>,
        returnedVerifierIds: Set<String>,
        objections: List<ReconciliationObjection>,
        allConclusionIds: Set<String>,
    ): ReconciliationResult {
        val issues = mutableListOf<String>()
        validateParticipants(authorTaskId, verifierTaskIds, issues)

        val missingReturns = verifierTaskIds
            .filter { it !in returnedVerifierIds }
            .map { MissingVerifierReturn(verifierTaskId = it) }

        val reopened = linkedSetOf<String>()
        for (obj in objections) {
            val issue = validateObjection(obj, artifactId, artifactVersion, authorTaskId)
            if (issue != null) {
                issues += issue
            } else if (shouldReopen(obj.classification)) {
                obj.affectedConclusionIds
                    .filter { it in allConclusionIds }
                    .forEach { reopened += it }
            }
        }

        val preserved = allConclusionIds - reopened
        val status = resolveStatus(missingReturns, issues, reopened)

        return ReconciliationResult(
            artifactId = artifactId,
            artifactVersion = artifactVersion,
            status = status,
            missingReturns = missingReturns,
            rejectedObjectionIssues = issues,
            reopenedConclusionIds = reopened,
            preservedConclusionIds = preserved,
        )
    }

    private fun validateParticipants(
        authorTaskId: String,
        verifierTaskIds: List<String>,
        issues: MutableList<String>,
    ) {
        if (authorTaskId.isBlank()) issues += "Autor não identificado."
        if (verifierTaskIds.isEmpty()) issues += "É necessário ao menos um verificador separado do autor."
        verifierTaskIds
            .filter { it == authorTaskId }
            .forEach { issues += "Autor `$authorTaskId` não pode atuar como próprio verificador." }
    }

    private fun validateObjection(
        obj: ReconciliationObjection,
        artifactId: String,
        artifactVersion: Int,
        authorTaskId: String,
    ): String? = when {
        obj.verifierTaskId == authorTaskId || obj.verifierTaskId == obj.authorTaskId ->
            "Objeção `${obj.id}` viola separação autor/verificador."
        obj.criterion.isBlank() ->
            "Objeção `${obj.id}` sem critério explícito."
        obj.evidence.isBlank() ->
            "Objeção `${obj.id}` sem evidência anexada."
        obj.artifactId != artifactId || obj.artifactVersion != artifactVersion ->
            "Objeção `${obj.id}` aponta para `${obj.artifactId}` v${obj.artifactVersion}, mas a rodada é de `$artifactId` v$artifactVersion."
        else -> null
    }

    private fun shouldReopen(classification: ObjectionClassification): Boolean = classification == ObjectionClassification.Confirmed ||
        classification == ObjectionClassification.Inconclusive

    private fun resolveStatus(
        missingReturns: List<MissingVerifierReturn>,
        issues: List<String>,
        reopened: Set<String>,
    ): ReconciliationStatus = when {
        missingReturns.isNotEmpty() -> ReconciliationStatus.NotRun
        issues.isNotEmpty() -> ReconciliationStatus.NeedsEvidence
        reopened.isNotEmpty() -> ReconciliationStatus.Reopened
        else -> ReconciliationStatus.Reconciled
    }
}

// ---------------------------------------------------------------------------
// C5.4, C5.5 & C5.6 — Comparação local, matriz de destinos e decisão CPC5
// ---------------------------------------------------------------------------

/** Registro estrutural de um perfil avaliado sobre o mesmo pedido e versão (C5.4). */
data class PilotComparisonEntry(
    val profileId: String,
    val requestId: String,
    val planVersion: Int,
    val taskCount: Int,
    val estimatedCalls: Int,
    val repeatedContextUnits: Int,
    val coverageCount: Int,
    val criticalFailures: Int,
    val conflictsDetected: Int,
    val attempts: Int,
    val blindTextEvaluation: EvaluationStatus = EvaluationStatus.NotRun,
    val destinationExecution: EvaluationStatus = EvaluationStatus.NotRun,
    val observedDurationMs: Long? = null,
    val observedCostUsd: Double? = null,
) {
    val durationStatus: EvaluationStatus
        get() = if (observedDurationMs != null) EvaluationStatus.Observed else EvaluationStatus.NotRun

    val costStatus: EvaluationStatus
        get() = if (observedCostUsd != null) EvaluationStatus.Observed else EvaluationStatus.NotRun
}

/** Decisão de adoção emitida para um perfil conforme critérios CPC5. */
data class PilotComparisonVerdict(
    val profileId: String,
    val decision: PilotDecisionStatus,
    val rationale: String,
)

/** Comparação consolidada entre agente único, delegação simples e pilotos C5. */
data class PilotComparisonReport(
    val requestId: String,
    val planVersion: Int,
    val entries: List<PilotComparisonEntry>,
    val verdicts: List<PilotComparisonVerdict>,
    val promotedAny: Boolean,
)

/** Linha somente-leitura da matriz de destinos versionada (C5.5). */
data class VersionedTargetCapabilityRow(
    val target: SwarmTarget,
    val status: TargetSupportStatus,
    val supportsDelegation: Boolean,
    val sharedTaskListConfirmed: Boolean,
    val source: String,
    val externalExecution: EvaluationStatus = EvaluationStatus.NotRun,
)

object CollaborationEvaluator {
    /**
     * Compara os perfis sobre o mesmo pedido e versão.
     * Regra CPC5: sem execução real observada no destino, nenhum piloto é promovido;
     * empate favorece a opção simples (`single_agent`).
     */
    fun compare(entries: List<PilotComparisonEntry>): PilotComparisonReport {
        require(entries.isNotEmpty()) { "Ao menos uma entrada é necessária para comparação." }
        val requestId = entries.first().requestId
        val planVersion = entries.first().planVersion
        require(entries.all { it.requestId == requestId && it.planVersion == planVersion }) {
            "Todos os perfis devem compartilhar o mesmo pedido e versão."
        }

        val verdicts = entries.map { entry ->
            when {
                entry.profileId == "single_agent" -> PilotComparisonVerdict(
                    profileId = entry.profileId,
                    decision = PilotDecisionStatus.Promoted,
                    rationale = "Referência mais simples preservada para empate ou ausência de prova no destino.",
                )
                entry.destinationExecution != EvaluationStatus.Observed -> PilotComparisonVerdict(
                    profileId = entry.profileId,
                    decision = PilotDecisionStatus.OptInPilotNotRun,
                    rationale = "Sem execução real observada no destino (NOT_RUN); manter como piloto opt-in.",
                )
                entry.criticalFailures > 0 -> PilotComparisonVerdict(
                    profileId = entry.profileId,
                    decision = PilotDecisionStatus.Rejected,
                    rationale = "Falhas críticas observadas na execução; descartar perfil e preservar opção simples.",
                )
                else -> PilotComparisonVerdict(
                    profileId = entry.profileId,
                    decision = PilotDecisionStatus.OptInPilotNotRun,
                    rationale = "Exige confirmação explícita de ganho frente à opção simples e aceite humano.",
                )
            }
        }

        return PilotComparisonReport(
            requestId = requestId,
            planVersion = planVersion,
            entries = entries,
            verdicts = verdicts,
            promotedAny = verdicts.any { it.profileId != "single_agent" && it.decision == PilotDecisionStatus.Promoted },
        )
    }

    /** Matriz versionada de destinos (somente leitura, sem editar configurações externas). */
    fun versionedTargetMatrix(): List<VersionedTargetCapabilityRow> = SwarmTarget.entries.map { target ->
        val cap = defaultTargetCapability(target)
        VersionedTargetCapabilityRow(
            target = target,
            status = cap.status,
            supportsDelegation = cap.supportsDelegation,
            sharedTaskListConfirmed = false,
            source = "SwarmRoleContracts.kt:defaultTargetCapability (versionado)",
            externalExecution = EvaluationStatus.NotRun,
        )
    }
}

/** Atalho para construir uma conta local sintética nos testes/pilotos. */
internal fun syntheticPilotAccount(id: String = "pilot-local"): AccountRef = AccountRef(
    providerId = "synthetic",
    accountId = id,
)
