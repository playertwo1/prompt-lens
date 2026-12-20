package io.github.playertwo1.promptlens.agent.routing

import io.github.playertwo1.promptlens.agent.AccountQuotaSnapshot
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentFunction
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.EffectiveChoice
import io.github.playertwo1.promptlens.agent.QuotaStore
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

data class RoutingRequest(
    val function: AgentFunction,
    val projectId: String? = null,
    val sessionId: String? = null,
    val taskCategory: TaskCategory = TaskCategory.General,
    val requiresImages: Boolean = false,
    val estimatedCost: Double? = null,
    val isInitialStatelessRequest: Boolean = false,
    val hasExternalEffect: Boolean = false,
    val sanitizedText: String = "",
    val attachmentNames: List<String> = emptyList(),
)

sealed interface FallbackDecision {
    data class AutoRetrySameProvider(val nextDestination: RoutingDestination) : FallbackDecision
    data class RequireCrossProviderConfirmation(
        val nextDestination: RoutingDestination,
        val preview: CrossProviderPreview,
    ) : FallbackDecision
    data class Stop(val reason: String) : FallbackDecision
}

class RoutingEngine(
    private val adapters: () -> List<AgentAdapter>,
    private val quotaStore: QuotaStore,
    private val pausedAccounts: () -> Set<AccountRef>,
    private val removedModels: () -> Set<Pair<AccountRef, String>> = { emptySet() },
    private val clockMs: () -> Long = { System.currentTimeMillis() },
) {
    private val _attemptLogs = MutableStateFlow<List<RoutingAttemptLog>>(emptyList())
    val attemptLogs: StateFlow<List<RoutingAttemptLog>> = _attemptLogs.asStateFlow()

    @Volatile
    private var queueCancelled = false

    fun resetQueue() {
        queueCancelled = false
    }

    fun cancelQueue() {
        queueCancelled = true
        recordLog("Fila cancelada pelo usuário", "-", "Cancelado")
    }

    fun isQueueCancelled(): Boolean = queueCancelled

    fun clearLogs() {
        _attemptLogs.value = emptyList()
    }

    private fun recordLog(reason: String, abbreviatedDestination: String, result: String) {
        val entry = RoutingAttemptLog(
            timestampEpochMs = clockMs(),
            reason = reason,
            abbreviatedDestination = abbreviatedDestination,
            result = result,
        )
        _attemptLogs.value = (_attemptLogs.value + entry).takeLast(MAX_LOGS)
    }

    suspend fun select(
        request: RoutingRequest,
        ruleSet: RoutingRuleSet,
        effectiveChoice: EffectiveChoice? = null,
    ): RoutingDecision {
        val exclusions = linkedMapOf<String, ExclusionReason>()
        val activeAdapters = adapters().associateBy { it.providerId }
        val paused = pausedAccounts()
        val removed = removedModels()

        // 1. Seleção fixa ou preferência explícita com modo Fixed nunca substitui sozinha
        val fixedTarget = if (ruleSet.selectionMode == SelectionMode.Fixed) {
            val preferredAccount = effectiveChoice?.choice?.account
            val preferredModel = effectiveChoice?.choice?.modelId
            ruleSet.destinations.firstOrNull { dest ->
                (preferredAccount == null || dest.account == preferredAccount) &&
                    (preferredModel == null || dest.modelId == preferredModel)
            } ?: ruleSet.destinations.firstOrNull()
        } else {
            null
        }

        if (ruleSet.selectionMode == SelectionMode.Fixed) {
            if (fixedTarget == null) {
                recordLog("Seleção fixa sem destino configurado", "-", "Pausado")
                return RoutingDecision.Paused("Nenhum destino fixo configurado.", exclusions)
            }
            val reason = evaluateCandidate(
                dest = fixedTarget,
                request = request,
                ruleSet = ruleSet,
                activeAdapters = activeAdapters,
                paused = paused,
                removed = removed,
            )
            if (reason != null) {
                exclusions[fixedTarget.id] = reason
                val msg = "Destino fixo indisponível: ${describeExclusion(reason)}"
                recordLog(msg, fixedTarget.abbreviatedLabel(), "Pausado")
                return RoutingDecision.Paused(
                    reason = msg,
                    exclusions = exclusions,
                    nextKnownRenewalMs = earliestRenewalMs(fixedTarget.account),
                )
            }
            recordLog("Seleção fixa", fixedTarget.abbreviatedLabel(), "Selecionado")
            return RoutingDecision.Selected(
                destination = fixedTarget,
                ruleVersion = ruleSet.version,
                reason = "Seleção fixa",
                candidatesInOrder = listOf(fixedTarget),
                exclusions = exclusions,
            )
        }

        // 2-4. Filtrar candidatos em modo automático
        val eligible = mutableListOf<IndexedDestination>()
        var hadUnknownWithReserve = false

        ruleSet.destinations.forEachIndexed { index, dest ->
            val reason = evaluateCandidate(
                dest = dest,
                request = request,
                ruleSet = ruleSet,
                activeAdapters = activeAdapters,
                paused = paused,
                removed = removed,
            )
            if (reason != null) {
                exclusions[dest.id] = reason
                if (reason == ExclusionReason.QuotaUnknownWithReserve) {
                    hadUnknownWithReserve = true
                }
            } else {
                eligible.add(IndexedDestination(index, dest))
            }
        }

        if (eligible.isEmpty()) {
            val nextRenewal = ruleSet.destinations
                .mapNotNull { earliestRenewalMs(it.account) }
                .minOrNull()
            if (hadUnknownWithReserve) {
                val manualCandidates = ruleSet.destinations.filter { dest ->
                    exclusions[dest.id] == ExclusionReason.QuotaUnknownWithReserve
                }
                recordLog("Cota desconhecida com reserva ativa", "-", "Decisão manual")
                return RoutingDecision.ManualDecisionRequired(
                    reason = "Saldo desconhecido ou vencido com reserva ativa.",
                    candidates = manualCandidates,
                    exclusions = exclusions,
                )
            }
            recordLog("Nenhum destino elegível", "-", "Pausado")
            return RoutingDecision.Paused(
                reason = "Nenhum destino disponível para esta tarefa.",
                exclusions = exclusions,
                nextKnownRenewalMs = nextRenewal,
            )
        }

        // 5. Ordenar por prioridade explícita, desempate opcional por renovação mais próxima, depois ordem salva
        val comparator = Comparator<IndexedDestination> { a, b ->
            val prioCmp = a.dest.priority.compareTo(b.dest.priority)
            if (prioCmp != 0) return@Comparator prioCmp
            if (ruleSet.preferEarlierRenewal) {
                val renA = earliestRenewalMs(a.dest.account) ?: Long.MAX_VALUE
                val renB = earliestRenewalMs(b.dest.account) ?: Long.MAX_VALUE
                val renCmp = renA.compareTo(renB)
                if (renCmp != 0) return@Comparator renCmp
            }
            a.index.compareTo(b.index)
        }
        val sorted = eligible.sortedWith(comparator).map { it.dest }
        val chosen = sorted.first()

        val uncertainty = if (ruleSet.reserveRule == null && quotaStore.snapshotFor(chosen.account) == null) {
            "Saldo desconhecido; sem reserva configurada."
        } else if (ruleSet.reserveRule != null && request.estimatedCost == null) {
            "Sem previsão de consumo; uma única tarefa pode ultrapassar a reserva."
        } else {
            null
        }

        recordLog("Roteamento automático (v${ruleSet.version})", chosen.abbreviatedLabel(), "Selecionado")
        return RoutingDecision.Selected(
            destination = chosen,
            ruleVersion = ruleSet.version,
            reason = "Prioridade ${chosen.priority}",
            uncertaintyWarning = uncertainty,
            candidatesInOrder = sorted,
            exclusions = exclusions,
        )
    }

    fun evaluateFallback(
        failedDestination: RoutingDestination,
        failure: AgentFailure,
        request: RoutingRequest,
        ruleSet: RoutingRuleSet,
        remainingCandidates: List<RoutingDestination>,
    ): FallbackDecision {
        if (queueCancelled) {
            recordLog("Fila cancelada", failedDestination.abbreviatedLabel(), "Interrompido")
            return FallbackDecision.Stop("Fila de tentativas cancelada.")
        }
        if (request.hasExternalEffect || failure is AgentFailure.OutcomeUnknown) {
            recordLog("Execução incerta ou com efeito externo", failedDestination.abbreviatedLabel(), "Bloqueado")
            return FallbackDecision.Stop("Execução incerta ou com efeito externo; não reenviar automaticamente.")
        }
        if (failure is AgentFailure.UsageLimit) {
            quotaStore.recordRateLimit(failedDestination.account, failure.retryAfterSec)
        }
        if (ruleSet.fallbackPolicy == FallbackPolicy.Disabled) {
            recordLog("Fallback desativado", failedDestination.abbreviatedLabel(), "Parado")
            return FallbackDecision.Stop("Fallback desativado para esta regra.")
        }

        val next = remainingCandidates.firstOrNull { it.id != failedDestination.id }
            ?: run {
                recordLog("Sem destino alternativo", failedDestination.abbreviatedLabel(), "Parado")
                return FallbackDecision.Stop("Nenhum destino alternativo disponível.")
            }

        val sameProvider = next.providerId == failedDestination.providerId
        if (sameProvider) {
            if (request.isInitialStatelessRequest) {
                recordLog("Reenvio automático no mesmo provedor", next.abbreviatedLabel(), "Tentativa")
                return FallbackDecision.AutoRetrySameProvider(next)
            }
            return FallbackDecision.Stop("Reenvio automático permitido apenas para pedido inicial sem histórico nem anexos.")
        }

        if (ruleSet.fallbackPolicy != FallbackPolicy.AllowCrossProvider) {
            recordLog("Troca de provedor não autorizada", next.abbreviatedLabel(), "Bloqueado")
            return FallbackDecision.Stop("Política atual restringe fallback ao mesmo provedor.")
        }

        val preview = CrossProviderPreview(
            accountDisplay = next.account.accountId,
            modelId = next.modelId,
            effort = next.effort,
            knownCostOrUnknown = request.estimatedCost?.let { "~$it" } ?: "Custo desconhecido",
            sanitizedText = request.sanitizedText,
            attachmentNames = request.attachmentNames,
        )
        recordLog("Troca de provedor requer confirmação", next.abbreviatedLabel(), "Aguardando confirmação")
        return FallbackDecision.RequireCrossProviderConfirmation(next, preview)
    }

    private suspend fun evaluateCandidate(
        dest: RoutingDestination,
        request: RoutingRequest,
        ruleSet: RoutingRuleSet,
        activeAdapters: Map<String, AgentAdapter>,
        paused: Set<AccountRef>,
        removed: Set<Pair<AccountRef, String>>,
    ): ExclusionReason? {
        if (!dest.enabled) return ExclusionReason.Disabled
        if (request.function !in dest.allowedFunctions) return ExclusionReason.FunctionNotAllowed
        if (request.taskCategory !in dest.taskCategories) return ExclusionReason.TaskCategoryMismatch
        if (request.requiresImages && !dest.supportsImages) {
            return ExclusionReason.MissingCapability(Capability.AttachText)
        }
        if (dest.account in paused) return ExclusionReason.AccountPaused
        if ((dest.account to dest.modelId) in removed) return ExclusionReason.ModelRemoved

        val adapter = activeAdapters[dest.providerId]
            ?: return ExclusionReason.AccountUnavailable("Provedor indisponível")
        val account = adapter.accounts.value.firstOrNull { it.ref == dest.account }
            ?: return ExclusionReason.AccountUnavailable("Conta desconectada")

        val requiredCap = if (request.function == AgentFunction.Improve) Capability.Improve else Capability.Conversation
        if (requiredCap !in account.capabilities) {
            return ExclusionReason.MissingCapability(requiredCap)
        }

        when (val status = account.status) {
            AccountStatus.Ready -> Unit
            AccountStatus.Paused -> return ExclusionReason.AccountPaused
            AccountStatus.ReauthRequired -> return ExclusionReason.ReauthRequired
            is AccountStatus.Unavailable -> return ExclusionReason.AccountUnavailable(status.reason)
        }

        val retryRemaining = quotaStore.retryAfterRemainingSec(dest.account)
        if (retryRemaining != null) {
            return ExclusionReason.RetryAfterActive(retryRemaining)
        }

        val reserve = ruleSet.reserveRule
        if (reserve != null) {
            var snapshot = quotaStore.snapshotFor(dest.account)
            if (snapshot == null || snapshot.isStale) {
                // Tenta atualizar uma vez
                snapshot = quotaStore.refresh(dest.account, adapter)
            }
            if (snapshot == null || snapshot.isStale || snapshot.windows.isEmpty()) {
                return ExclusionReason.QuotaUnknownWithReserve
            }
            val applicableWindows = snapshot.windows.filter { it.unit == reserve.unit }
            for (window in applicableWindows) {
                val rem = window.remaining ?: return ExclusionReason.QuotaUnknownWithReserve
                if (rem <= reserve.floor) {
                    return ExclusionReason.QuotaBelowReserve(window.label, rem, reserve.floor)
                }
                val projectedCost = request.estimatedCost
                if (projectedCost != null && (rem - projectedCost) <= reserve.floor) {
                    return ExclusionReason.ProjectedQuotaBelowReserve(
                        windowLabel = window.label,
                        remaining = rem,
                        projectedCost = projectedCost,
                        floor = reserve.floor,
                    )
                }
            }
        }
        return null
    }

    private fun earliestRenewalMs(ref: AccountRef): Long? {
        val snap: AccountQuotaSnapshot = quotaStore.snapshotFor(ref) ?: return null
        return snap.windows.mapNotNull { it.resetsAtEpochMs }.minOrNull()
    }

    private fun describeExclusion(reason: ExclusionReason): String = when (reason) {
        ExclusionReason.Disabled -> "destino desativado"
        ExclusionReason.FunctionNotAllowed -> "função não permitida"
        ExclusionReason.TaskCategoryMismatch -> "categoria incompatível"
        is ExclusionReason.MissingCapability -> "sem capacidade ${reason.capability.name}"
        ExclusionReason.AccountPaused -> "conta pausada"
        ExclusionReason.ReauthRequired -> "reautenticação necessária"
        is ExclusionReason.AccountUnavailable -> reason.reason
        ExclusionReason.ModelRemoved -> "modelo removido"
        is ExclusionReason.RetryAfterActive -> "aguardando ${reason.remainingSec}s"
        is ExclusionReason.QuotaBelowReserve -> "saldo ${reason.remaining} no piso (${reason.floor})"
        is ExclusionReason.ProjectedQuotaBelowReserve -> "saldo projetado abaixo do piso"
        ExclusionReason.QuotaUnknownWithReserve -> "saldo desconhecido com reserva ativa"
    }

    private data class IndexedDestination(val index: Int, val dest: RoutingDestination)

    private companion object {
        const val MAX_LOGS = 50
    }
}
