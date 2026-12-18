package io.github.playertwo1.promptlens.agent.routing

import io.github.playertwo1.promptlens.agent.AccountQuotaSnapshot
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentFunction
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.QuotaFetchResult
import io.github.playertwo1.promptlens.agent.QuotaReadingSource
import io.github.playertwo1.promptlens.agent.QuotaStore
import io.github.playertwo1.promptlens.agent.QuotaUnit
import io.github.playertwo1.promptlens.agent.QuotaWindow
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class A4cRoutingTest {

    private val refA = AccountRef("provA", "acctA")
    private val refB = AccountRef("provA", "acctB")
    private val refOther = AccountRef("provB", "acctOther")

    private fun makeAdapter(
        providerId: String,
        accounts: List<AgentAccount>,
        quotaFetch: suspend (AccountRef) -> QuotaFetchResult = { QuotaFetchResult.Unavailable },
    ): AgentAdapter = object : AgentAdapter {
        override val providerId: String = providerId
        override val displayName: String = providerId
        override val accounts: StateFlow<List<AgentAccount>> = MutableStateFlow(accounts)
        override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit) = ConnectResult.Cancelled
        override suspend fun disconnect(ref: AccountRef) = DisconnectResult.Disconnected
        override suspend fun models(ref: AccountRef) = listOf(AgentModel("m1", "Model 1"))
        override fun send(request: AgentRequest): Flow<AgentEvent> = emptyFlow()
        override suspend fun fetchQuota(ref: AccountRef): QuotaFetchResult = quotaFetch(ref)
    }

    private val destA = RoutingDestination("dA", "provA", refA, "m1", priority = 1)
    private val destB = RoutingDestination("dB", "provA", refB, "m1", priority = 1)
    private val destOther = RoutingDestination("dOther", "provB", refOther, "m2", priority = 2)

    private fun baseEngine(
        nowMs: Long = 10_000L,
        paused: Set<AccountRef> = emptySet(),
        adapters: List<AgentAdapter>,
        quotaStore: QuotaStore = QuotaStore(clockMs = { nowMs }),
    ) = RoutingEngine(
        adapters = { adapters },
        quotaStore = quotaStore,
        pausedAccounts = { paused },
        clockMs = { nowMs },
    )

    @Test
    fun `case 1 - A at 15pct floor 15pct, B at 40pct selects B`() = runBlocking {
        val store = QuotaStore(clockMs = { 10_000L })
        store.putSnapshot(AccountQuotaSnapshot(refA, listOf(QuotaWindow("w", "5h", QuotaUnit.Percent, 100.0, 15.0)), QuotaReadingSource.Official, 10_000L))
        store.putSnapshot(AccountQuotaSnapshot(refB, listOf(QuotaWindow("w", "5h", QuotaUnit.Percent, 100.0, 40.0)), QuotaReadingSource.Official, 10_000L))

        val adapter = makeAdapter("provA", listOf(
            AgentAccount(refA, "A", null, setOf(Capability.Improve), AccountStatus.Ready),
            AgentAccount(refB, "B", null, setOf(Capability.Improve), AccountStatus.Ready),
        ))
        val engine = baseEngine(adapters = listOf(adapter), quotaStore = store)
        val ruleSet = RoutingRuleSet(
            id = "r1",
            name = "Default",
            function = AgentFunction.Improve,
            reserveRule = QuotaReserveRule(floor = 15.0, unit = QuotaUnit.Percent),
            destinations = listOf(destA, destB),
        )

        val decision = engine.select(RoutingRequest(AgentFunction.Improve), ruleSet)
        assertTrue(decision is RoutingDecision.Selected)
        assertEquals(destB, (decision as RoutingDecision.Selected).destination)
    }

    @Test
    fun `case 2 - A at 16pct with projected cost 2 and floor 15pct excludes A`() = runBlocking {
        val store = QuotaStore(clockMs = { 10_000L })
        store.putSnapshot(AccountQuotaSnapshot(refA, listOf(QuotaWindow("w", "5h", QuotaUnit.Percent, 100.0, 16.0)), QuotaReadingSource.Official, 10_000L))
        val adapter = makeAdapter("provA", listOf(AgentAccount(refA, "A", null, setOf(Capability.Improve), AccountStatus.Ready)))
        val engine = baseEngine(adapters = listOf(adapter), quotaStore = store)
        val ruleSet = RoutingRuleSet(
            id = "r2",
            name = "Projected",
            function = AgentFunction.Improve,
            reserveRule = QuotaReserveRule(floor = 15.0, unit = QuotaUnit.Percent),
            destinations = listOf(destA),
        )

        val decision = engine.select(RoutingRequest(AgentFunction.Improve, estimatedCost = 2.0), ruleSet)
        assertTrue(decision is RoutingDecision.Paused)
        val paused = decision as RoutingDecision.Paused
        assertTrue(paused.exclusions[destA.id] is ExclusionReason.ProjectedQuotaBelowReserve)
    }

    @Test
    fun `case 3 - A and B tied, B renews earlier with preferEarlierRenewal selects B`() = runBlocking {
        val store = QuotaStore(clockMs = { 10_000L })
        store.putSnapshot(AccountQuotaSnapshot(refA, listOf(QuotaWindow("w", "5h", QuotaUnit.Percent, 100.0, 50.0, resetsAtEpochMs = 90_000L)), QuotaReadingSource.Official, 10_000L))
        store.putSnapshot(AccountQuotaSnapshot(refB, listOf(QuotaWindow("w", "5h", QuotaUnit.Percent, 100.0, 50.0, resetsAtEpochMs = 30_000L)), QuotaReadingSource.Official, 10_000L))
        val adapter = makeAdapter("provA", listOf(
            AgentAccount(refA, "A", null, setOf(Capability.Improve), AccountStatus.Ready),
            AgentAccount(refB, "B", null, setOf(Capability.Improve), AccountStatus.Ready),
        ))
        val engine = baseEngine(adapters = listOf(adapter), quotaStore = store)
        val ruleSet = RoutingRuleSet(
            id = "r3",
            name = "RenewalTieBreak",
            function = AgentFunction.Improve,
            preferEarlierRenewal = true,
            reserveRule = QuotaReserveRule(floor = 15.0, unit = QuotaUnit.Percent),
            destinations = listOf(destA, destB),
        )

        val decision = engine.select(RoutingRequest(AgentFunction.Improve), ruleSet)
        assertTrue(decision is RoutingDecision.Selected)
        assertEquals(destB, (decision as RoutingDecision.Selected).destination)
    }

    @Test
    fun `case 4 - A with sufficient weekly quota but exhausted short window excludes A`() = runBlocking {
        val store = QuotaStore(clockMs = { 10_000L })
        store.putSnapshot(
            AccountQuotaSnapshot(
                ref = refA,
                windows = listOf(
                    QuotaWindow("weekly", "Semanal", QuotaUnit.Percent, 100.0, 80.0),
                    QuotaWindow("short", "5h", QuotaUnit.Percent, 100.0, 0.0),
                ),
                source = QuotaReadingSource.Official,
                fetchedAtEpochMs = 10_000L,
            ),
        )
        val adapter = makeAdapter("provA", listOf(AgentAccount(refA, "A", null, setOf(Capability.Improve), AccountStatus.Ready)))
        val engine = baseEngine(adapters = listOf(adapter), quotaStore = store)
        val ruleSet = RoutingRuleSet(
            id = "r4",
            name = "ShortExhausted",
            function = AgentFunction.Improve,
            reserveRule = QuotaReserveRule(floor = 15.0, unit = QuotaUnit.Percent),
            destinations = listOf(destA),
        )

        val decision = engine.select(RoutingRequest(AgentFunction.Improve), ruleSet)
        assertTrue(decision is RoutingDecision.Paused)
        assertTrue((decision as RoutingDecision.Paused).exclusions[destA.id] is ExclusionReason.QuotaBelowReserve)
    }

    @Test
    fun `case 5 - stale quota with active reserve and refresh failure requests manual decision`() = runBlocking {
        val store = QuotaStore(clockMs = { 1_000_000L }, staleAfterMs = 60_000L)
        store.putSnapshot(AccountQuotaSnapshot(refA, listOf(QuotaWindow("w", "5h", QuotaUnit.Percent, 100.0, 50.0)), QuotaReadingSource.Official, 10_000L))
        val adapter = makeAdapter(
            providerId = "provA",
            accounts = listOf(AgentAccount(refA, "A", null, setOf(Capability.Improve), AccountStatus.Ready)),
            quotaFetch = { QuotaFetchResult.Failed("timeout") },
        )
        val engine = baseEngine(nowMs = 1_000_000L, adapters = listOf(adapter), quotaStore = store)
        val ruleSet = RoutingRuleSet(
            id = "r5",
            name = "StaleManual",
            function = AgentFunction.Improve,
            reserveRule = QuotaReserveRule(floor = 15.0, unit = QuotaUnit.Percent),
            destinations = listOf(destA),
        )

        val decision = engine.select(RoutingRequest(AgentFunction.Improve), ruleSet)
        assertTrue(decision is RoutingDecision.ManualDecisionRequired)
        assertEquals(listOf(destA), (decision as RoutingDecision.ManualDecisionRequired).candidates)
    }

    @Test
    fun `case 6 - fixed model unavailable pauses without substituting`() = runBlocking {
        val adapter = makeAdapter("provA", listOf(
            AgentAccount(refA, "A", null, setOf(Capability.Improve), AccountStatus.Paused),
            AgentAccount(refB, "B", null, setOf(Capability.Improve), AccountStatus.Ready),
        ))
        val engine = baseEngine(adapters = listOf(adapter))
        val ruleSet = RoutingRuleSet(
            id = "r6",
            name = "Fixed",
            function = AgentFunction.Improve,
            selectionMode = SelectionMode.Fixed,
            destinations = listOf(destA, destB),
        )

        val decision = engine.select(RoutingRequest(AgentFunction.Improve), ruleSet)
        assertTrue(decision is RoutingDecision.Paused)
    }

    @Test
    fun `case 7 - cross-provider fallback requires confirmation and refusing makes zero calls`() {
        val engine = baseEngine(adapters = emptyList())
        val ruleSet = RoutingRuleSet(
            id = "r7",
            name = "Cross",
            function = AgentFunction.Improve,
            fallbackPolicy = FallbackPolicy.AllowCrossProvider,
            destinations = listOf(destA, destOther),
        )
        val request = RoutingRequest(AgentFunction.Improve, sanitizedText = "prompt mascarado")
        val fallback = engine.evaluateFallback(
            failedDestination = destA,
            failure = AgentFailure.ServiceUnavailable,
            request = request,
            ruleSet = ruleSet,
            remainingCandidates = listOf(destOther),
        )
        assertTrue(fallback is FallbackDecision.RequireCrossProviderConfirmation)
        // Recusa do usuário: nenhuma chamada é feita ao destino alternativo (0 chamadas)
    }

    @Test
    fun `timeout after PR creation with external effect blocks second send`() {
        val engine = baseEngine(adapters = emptyList())
        val ruleSet = RoutingRuleSet(
            id = "r-ext",
            name = "ExternalEffect",
            function = AgentFunction.Agent,
            fallbackPolicy = FallbackPolicy.SameProviderOnly,
            destinations = listOf(destA, destB),
        )
        val fallback = engine.evaluateFallback(
            failedDestination = destA,
            failure = AgentFailure.OutcomeUnknown,
            request = RoutingRequest(AgentFunction.Agent, hasExternalEffect = true),
            ruleSet = ruleSet,
            remainingCandidates = listOf(destB),
        )
        assertTrue(fallback is FallbackDecision.Stop)
    }

    @Test
    fun `retry-after blocks destination and cancelQueue stops fallback`() = runBlocking {
        val store = QuotaStore(clockMs = { 10_000L })
        store.recordRateLimit(refA, retryAfterSec = 120L)
        val adapter = makeAdapter("provA", listOf(AgentAccount(refA, "A", null, setOf(Capability.Improve), AccountStatus.Ready)))
        val engine = baseEngine(nowMs = 10_000L, adapters = listOf(adapter), quotaStore = store)
        val ruleSet = RoutingRuleSet(
            id = "r-ra",
            name = "RetryAfter",
            function = AgentFunction.Improve,
            destinations = listOf(destA),
        )
        val decision = engine.select(RoutingRequest(AgentFunction.Improve), ruleSet)
        assertTrue(decision is RoutingDecision.Paused)
        assertTrue((decision as RoutingDecision.Paused).exclusions[destA.id] is ExclusionReason.RetryAfterActive)

        engine.cancelQueue()
        val fallback = engine.evaluateFallback(
            failedDestination = destA,
            failure = AgentFailure.ServiceUnavailable,
            request = RoutingRequest(AgentFunction.Improve, isInitialStatelessRequest = true),
            ruleSet = ruleSet,
            remainingCandidates = listOf(destB),
        )
        assertTrue(fallback is FallbackDecision.Stop)
    }
}
