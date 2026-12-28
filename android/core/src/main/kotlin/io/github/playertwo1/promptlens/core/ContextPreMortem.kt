package io.github.playertwo1.promptlens.core

import java.util.Locale

/** Origem do risco no pré-mortem (S27.2). */
enum class RiskDomain {
    USAGE,
    INTEGRATION,
    MAINTENANCE,
}

/** Impacto qualitativo sem inventar probabilidades numéricas (S27.3). */
enum class RiskImpact(val rank: Int) {
    CRITICAL(1),
    HIGH(2),
    MEDIUM(3),
    LOW(4),
}

/** Plausibilidade qualitativa sem inventar probabilidades numéricas (S27.3). */
enum class RiskPlausibility(val rank: Int) {
    HIGH(1),
    MEDIUM(2),
    LOW(3),
}

/** Separação entre fato comprovado e hipótese (S27.2). */
enum class EpistemicStatus {
    FACT,
    HYPOTHESIS,
}

/** Decisão sobre avanço do plano após o pré-mortem. */
enum class PreMortemDecision {
    PROCEED,
    ADJUST,
    STOP,
}

/** Dependência externa declarada no plano (S27.1). */
data class PlanDependency(
    val id: String,
    val name: String,
    val kind: String,
)

/** Defeito já observado: encaminhado para investigação (S14), não corrigido no pré-mortem. */
data class ObservedDefect(
    val id: String,
    val summary: String,
    val evidence: String,
    val routedToSlice: String = "S14",
)

/** Risco acionável com sinal precoce, teste de verificação, prevenção e recuperação. */
data class PreMortemRisk(
    val id: String,
    val title: String,
    val domain: RiskDomain,
    val impact: RiskImpact,
    val plausibility: RiskPlausibility,
    val status: EpistemicStatus,
    val earlySignal: String,
    val verificationTest: String,
    val prevention: String,
    val recovery: String,
    val requiredDependencyId: String? = null,
)

/** Plano submetido ao pré-mortem antes da execução. */
data class PreMortemPlan(
    val id: String,
    val goal: String,
    val successCriteria: List<String>,
    val dependencies: List<PlanDependency> = emptyList(),
    val customRisks: List<PreMortemRisk> = emptyList(),
    val observedDefects: List<ObservedDefect> = emptyList(),
)

/** Parecer do pré-mortem ordenado por impacto e plausibilidade (S27 / CPS27). */
data class PreMortemReport(
    val planId: String,
    val successCriteria: List<String>,
    val activeDependencyIds: Set<String>,
    val risks: List<PreMortemRisk>,
    val removedDependencyRiskIds: List<String>,
    val routedObservedDefects: List<ObservedDefect>,
    val decision: PreMortemDecision,
    val hasInventedProbabilities: Boolean = false,
    val planExecuted: Boolean = false,
)

/** Hipótese concorrente para diagnóstico com observação discriminante (S14/R9 -> S27). */
data class HypothesisCandidate(
    val id: String,
    val description: String,
    val predictedObservation: String,
)

/** Resultado da comparação entre hipóteses usando observação discriminante. */
data class HypothesisComparison(
    val discriminatingObservation: String,
    val expectedByHypothesis: Map<String, String>,
    val observedResult: String?,
    val supportedHypothesisIds: List<String>,
    val refutedHypothesisIds: List<String>,
    val requiresObservationBeforeFix: Boolean,
)

private fun isNetworkDependency(dep: PlanDependency): Boolean {
    val id = dep.id.trim().lowercase(Locale.ROOT)
    val kind = dep.kind.trim().lowercase(Locale.ROOT)
    return kind == "network" || kind == "rede" || id == "network" || id == "rede"
}

private fun defaultNetworkLossRisk(dep: PlanDependency): PreMortemRisk = PreMortemRisk(
    id = "risk-network-loss-${dep.id}",
    title = "Perda de conexão na dependência ${dep.name}",
    domain = RiskDomain.INTEGRATION,
    impact = RiskImpact.HIGH,
    plausibility = RiskPlausibility.HIGH,
    status = EpistemicStatus.HYPOTHESIS,
    earlySignal = "Aumento de timeouts ou erro de rede ao consultar ${dep.name}",
    verificationTest = "Simular queda de conexão durante a chamada a ${dep.name} e verificar erro controlado",
    prevention = "Aplicar timeout curto e validar pré-condições locais antes da chamada de rede",
    recovery = "Preservar entrada do usuário localmente e oferecer nova tentativa segura sem duplicar envio",
    requiredDependencyId = dep.id,
)

/**
 * Executa pré-mortem sobre [plan] sem executá-lo e sem inventar probabilidades:
 * - adiciona cobertura de perda de conexão (sinal, teste e recuperação) quando há dependência de rede;
 * - remove riscos atrelados a dependências retiradas do plano;
 * - ordena riscos por impacto e plausibilidade e encaminha defeitos já observados para S14.
 */
fun runPreMortem(plan: PreMortemPlan): PreMortemReport {
    val activeDepIds = plan.dependencies.map { it.id }.toSet()
    val candidates = plan.customRisks.toMutableList()

    for (dep in plan.dependencies.filter(::isNetworkDependency)) {
        val alreadyCovered = candidates.any { it.requiredDependencyId == dep.id }
        if (!alreadyCovered) {
            candidates += defaultNetworkLossRisk(dep)
        }
    }

    val (activeRisks, droppedRisks) = candidates.partition { risk ->
        risk.requiredDependencyId == null || risk.requiredDependencyId in activeDepIds
    }

    val sortedRisks = activeRisks.sortedWith(
        compareBy<PreMortemRisk> { it.impact.rank }
            .thenBy { it.plausibility.rank }
            .thenBy { it.id },
    )

    val decision = when {
        plan.successCriteria.isEmpty() -> PreMortemDecision.STOP
        sortedRisks.any { it.impact == RiskImpact.CRITICAL } -> PreMortemDecision.STOP
        sortedRisks.any { it.impact == RiskImpact.HIGH } || plan.observedDefects.isNotEmpty() -> PreMortemDecision.ADJUST
        else -> PreMortemDecision.PROCEED
    }

    return PreMortemReport(
        planId = plan.id,
        successCriteria = plan.successCriteria,
        activeDependencyIds = activeDepIds,
        risks = sortedRisks,
        removedDependencyRiskIds = droppedRisks.map { it.id },
        routedObservedDefects = plan.observedDefects,
        decision = decision,
        hasInventedProbabilities = false,
        planExecuted = false,
    )
}

/**
 * Compara hipóteses concorrentes usando uma [discriminatingObservation] antes de sugerir correção.
 * Sem [observedResult], mantém `requiresObservationBeforeFix = true`.
 */
fun compareHypotheses(
    candidates: List<HypothesisCandidate>,
    discriminatingObservation: String,
    observedResult: String? = null,
): HypothesisComparison {
    val expectedMap = candidates.associate { it.id to it.predictedObservation }
    if (observedResult.isNullOrBlank()) {
        return HypothesisComparison(
            discriminatingObservation = discriminatingObservation,
            expectedByHypothesis = expectedMap,
            observedResult = null,
            supportedHypothesisIds = emptyList(),
            refutedHypothesisIds = emptyList(),
            requiresObservationBeforeFix = true,
        )
    }

    val normalizedObserved = observedResult.trim().lowercase(Locale.ROOT)
    val supported = mutableListOf<String>()
    val refuted = mutableListOf<String>()
    for (candidate in candidates) {
        val expected = candidate.predictedObservation.trim().lowercase(Locale.ROOT)
        if (normalizedObserved == expected || normalizedObserved.contains(expected)) {
            supported += candidate.id
        } else {
            refuted += candidate.id
        }
    }

    return HypothesisComparison(
        discriminatingObservation = discriminatingObservation,
        expectedByHypothesis = expectedMap,
        observedResult = observedResult,
        supportedHypothesisIds = supported,
        refutedHypothesisIds = refuted,
        requiresObservationBeforeFix = supported.size != 1,
    )
}
