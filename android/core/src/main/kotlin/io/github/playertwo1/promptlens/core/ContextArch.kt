package io.github.playertwo1.promptlens.core

import java.util.Locale

/** Decisão de encaminhamento da revisão arquitetural (S25). */
enum class ArchDecision {
    KEEP,
    ADJUST,
    DEFER,
}

/** Componente existente verificável no mapa de arquitetura. */
data class ArchComponent(
    val id: String,
    val name: String,
    val path: String,
    val revision: String,
    val domain: String,
    val capabilities: Set<String>,
    val contracts: List<String> = emptyList(),
    val callers: List<String> = emptyList(),
)

/** Perfil comparativo entre solução atual e proposta (S25.2). */
data class ArchComparison(
    val coupling: String,
    val compatibility: String,
    val maintenanceCost: String,
    val performance: String,
    val migration: String,
    val rollback: String,
)

/** Risco levantado na proposta com consequência, teste de confirmação e decisão (S25.3). */
data class ArchRisk(
    val title: String,
    val consequence: String,
    val confirmationTest: String,
    val decision: ArchDecision,
)

/** Proposta técnica submetida à avaliação sem refatoração. */
data class ArchProposal(
    val id: String,
    val name: String,
    val domain: String,
    val requiredCapabilities: Set<String>,
    val migrationDescription: String,
    val currentProfile: ArchComparison,
    val proposedProfile: ArchComparison,
    val risks: List<ArchRisk> = emptyList(),
    val uncertainties: List<String> = emptyList(),
)

/** Componente já existente compatível que evita migração desnecessária. */
data class ReusableComponentMatch(
    val componentId: String,
    val componentName: String,
    val path: String,
    val revision: String,
    val coveredCapabilities: Set<String>,
    val avoidableMigration: String,
)

/** Explicação objetiva do limite de reuso quando requisito é incompatível. */
data class ReuseLimitExplanation(
    val componentId: String,
    val componentName: String,
    val path: String,
    val missingCapabilities: Set<String>,
    val reason: String,
)

/** Rastreio de dependências, contratos e chamadores com caminho verificável (S25.1). */
data class ArchDependencyTrace(
    val componentId: String,
    val path: String,
    val revision: String,
    val contracts: List<String>,
    val callers: List<String>,
)

/** Parecer técnico somente leitura da revisão de arquitetura (S25 / CPS25). */
data class ArchReviewReport(
    val proposalId: String,
    val proposalName: String,
    val decision: ArchDecision,
    val reusableMatches: List<ReusableComponentMatch>,
    val avoidableMigrations: List<String>,
    val reuseLimits: List<ReuseLimitExplanation>,
    val dependencyTraces: List<ArchDependencyTrace>,
    val currentProfile: ArchComparison,
    val proposedProfile: ArchComparison,
    val risks: List<ArchRisk>,
    val uncertainties: List<String>,
    val readOnly: Boolean = true,
    val refactorStarted: Boolean = false,
)

private fun normalizeCapability(raw: String): String = raw.trim().lowercase(Locale.ROOT)

/**
 * Avalia [proposal] frente a [existingComponents] em modo somente leitura (sem iniciar refatoração):
 * - identifica componentes reutilizáveis e migração evitável quando todos os requisitos são compatíveis;
 * - explica o limite do reuso quando há requisito incompatível;
 * - preserva rastreio de contratos/chamadores, comparação atual vs proposta, riscos e incertezas.
 */
fun reviewArchitectureProposal(
    existingComponents: List<ArchComponent>,
    proposal: ArchProposal,
): ArchReviewReport {
    val required = proposal.requiredCapabilities.map(::normalizeCapability).filter { it.isNotEmpty() }.toSet()
    val domainComponents = existingComponents.filter {
        it.domain.trim().equals(proposal.domain.trim(), ignoreCase = true)
    }

    val reusableMatches = mutableListOf<ReusableComponentMatch>()
    val reuseLimits = mutableListOf<ReuseLimitExplanation>()
    val dependencyTraces = domainComponents.map { component ->
        ArchDependencyTrace(
            componentId = component.id,
            path = component.path,
            revision = component.revision,
            contracts = component.contracts,
            callers = component.callers,
        )
    }

    for (component in domainComponents) {
        val provided = component.capabilities.map(::normalizeCapability).toSet()
        val missing = required - provided
        if (missing.isEmpty()) {
            reusableMatches += ReusableComponentMatch(
                componentId = component.id,
                componentName = component.name,
                path = component.path,
                revision = component.revision,
                coveredCapabilities = required,
                avoidableMigration = proposal.migrationDescription,
            )
        } else {
            val missingSorted = missing.sorted().joinToString(", ")
            reuseLimits += ReuseLimitExplanation(
                componentId = component.id,
                componentName = component.name,
                path = component.path,
                missingCapabilities = missing,
                reason = "${component.name} (${component.path}) não cobre os requisitos incompatíveis: $missingSorted",
            )
        }
    }

    val avoidableMigrations = reusableMatches.map { it.avoidableMigration }.distinct().filter { it.isNotBlank() }
    val decision = when {
        reusableMatches.isNotEmpty() -> ArchDecision.KEEP
        proposal.risks.any { it.decision == ArchDecision.DEFER } -> ArchDecision.DEFER
        else -> ArchDecision.ADJUST
    }

    return ArchReviewReport(
        proposalId = proposal.id,
        proposalName = proposal.name,
        decision = decision,
        reusableMatches = reusableMatches,
        avoidableMigrations = avoidableMigrations,
        reuseLimits = reuseLimits,
        dependencyTraces = dependencyTraces,
        currentProfile = proposal.currentProfile,
        proposedProfile = proposal.proposedProfile,
        risks = proposal.risks,
        uncertainties = proposal.uncertainties,
        readOnly = true,
        refactorStarted = false,
    )
}
