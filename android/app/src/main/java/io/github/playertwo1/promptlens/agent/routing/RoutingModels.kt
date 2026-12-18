package io.github.playertwo1.promptlens.agent.routing

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentFunction
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.QuotaUnit

enum class TaskCategory {
    TextRevision,
    MultiFileAnalysis,
    General,
    AgentAction,
}

enum class SelectionMode {
    Automatic,
    Fixed,
}

enum class FallbackPolicy {
    Disabled,
    SameProviderOnly,
    AllowCrossProvider,
}

data class QuotaReserveRule(
    val floor: Double = 15.0,
    val unit: QuotaUnit = QuotaUnit.Percent,
)

data class RoutingDestination(
    val id: String,
    val providerId: String,
    val account: AccountRef,
    val modelId: String,
    val effort: String? = null,
    val enabled: Boolean = true,
    val priority: Int = 0,
    val allowedFunctions: Set<AgentFunction> = setOf(AgentFunction.Improve, AgentFunction.Agent),
    val taskCategories: Set<TaskCategory> = TaskCategory.entries.toSet(),
    val supportsImages: Boolean = true,
) {
    fun abbreviatedLabel(): String = "${providerId}/${account.accountId.take(8)}·$modelId"
}

data class RoutingRuleSet(
    val id: String,
    val name: String,
    val version: Int = 1,
    val function: AgentFunction,
    val projectId: String? = null,
    val selectionMode: SelectionMode = SelectionMode.Automatic,
    val preferEarlierRenewal: Boolean = false,
    val fallbackPolicy: FallbackPolicy = FallbackPolicy.SameProviderOnly,
    val reserveRule: QuotaReserveRule? = null,
    val destinations: List<RoutingDestination> = emptyList(),
    val enabled: Boolean = true,
)

sealed interface ExclusionReason {
    data object Disabled : ExclusionReason
    data object FunctionNotAllowed : ExclusionReason
    data object TaskCategoryMismatch : ExclusionReason
    data class MissingCapability(val capability: Capability) : ExclusionReason
    data object AccountPaused : ExclusionReason
    data object ReauthRequired : ExclusionReason
    data class AccountUnavailable(val reason: String) : ExclusionReason
    data object ModelRemoved : ExclusionReason
    data class RetryAfterActive(val remainingSec: Long) : ExclusionReason
    data class QuotaBelowReserve(val windowLabel: String, val remaining: Double, val floor: Double) : ExclusionReason
    data class ProjectedQuotaBelowReserve(
        val windowLabel: String,
        val remaining: Double,
        val projectedCost: Double,
        val floor: Double,
    ) : ExclusionReason
    data object QuotaUnknownWithReserve : ExclusionReason
}

data class CrossProviderPreview(
    val accountDisplay: String,
    val modelId: String,
    val effort: String?,
    val knownCostOrUnknown: String,
    val sanitizedText: String,
    val attachmentNames: List<String>,
)

sealed interface RoutingDecision {
    data class Selected(
        val destination: RoutingDestination,
        val ruleVersion: Int,
        val reason: String,
        val uncertaintyWarning: String? = null,
        val candidatesInOrder: List<RoutingDestination> = emptyList(),
        val exclusions: Map<String, ExclusionReason> = emptyMap(),
    ) : RoutingDecision

    data class Paused(
        val reason: String,
        val exclusions: Map<String, ExclusionReason> = emptyMap(),
        val nextKnownRenewalMs: Long? = null,
    ) : RoutingDecision

    data class ManualDecisionRequired(
        val reason: String,
        val candidates: List<RoutingDestination>,
        val exclusions: Map<String, ExclusionReason> = emptyMap(),
    ) : RoutingDecision

    data class CrossProviderConfirmationRequired(
        val currentProviderId: String,
        val alternative: RoutingDestination,
        val preview: CrossProviderPreview,
        val exclusions: Map<String, ExclusionReason> = emptyMap(),
    ) : RoutingDecision
}

/** Log sanitizado de tentativas: sem credenciais, tokens ou texto de prompt. */
data class RoutingAttemptLog(
    val timestampEpochMs: Long,
    val reason: String,
    val abbreviatedDestination: String,
    val result: String,
)
