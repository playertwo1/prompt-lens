package io.github.playertwo1.promptlens.agent.autonomy

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertSame
import org.junit.Test
import java.util.concurrent.Callable
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.cancellation.CancellationException

/** Toda a verificação usa o executor SIMULADO: nenhuma ferramenta real existe nesta versão. */
class EffectBarrierTest {
    private fun background(block: () -> Unit): Thread = Thread(block).also {
        it.isDaemon = true
        it.start()
    }

    private fun Thread.finish() {
        join(10_000)
        assertFalse(isAlive, "a thread de teste devia ter terminado")
    }

    private fun EffectBarrier.idOf(kind: ActionKind): String = state.value.effects.first { it.kind == kind }.id

    private fun EffectBarrier.stateOf(id: String): EffectState = state.value.effects.first { it.id == id }.state

    private fun EffectBarrier.fingerprintOf(id: String): String = state.value.effects.first { it.id == id }.fingerprint

    /** Submete sem esperar: o efeito só roda quando o agendador do teste avança. */
    private fun EffectBarrier.submitNow(kind: ActionKind, target: String = "alvo-${kind.name}", requested: Boolean = true): String = assertNotNull(submit(request(kind, target = target, requested = requested)))

    /** Espera a fila assentar (sem Na fila, Em execução ou Cancelando) numa barreira que roda em threads reais. */
    private fun EffectBarrier.awaitQuiet() = runBlocking {
        withTimeout(20_000) {
            state.first { s -> s.effects.none { it.state == EffectState.Queued || it.state == EffectState.Running || it.state == EffectState.Cancelling } }
        }
    }

    // ---- roteiro CPA4a ----------------------------------------------------------------------

    @Test
    fun cpa4aAdvancedThenSupervisedBeforePushThenRejectAndBackToAdvancedSendsNothing() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Advanced)

        // Avançado, o usuário pediu correção, teste e PR. A correção está em execução.
        executor.holdNext()
        barrier.submitNow(ActionKind.EditReversible)
        executor.awaitEntered()
        barrier.submitNow(ActionKind.RunIsolatedTest)
        barrier.submitNow(ActionKind.Push)
        barrier.submitNow(ActionKind.OpenPullRequest)
        assertEquals(
            listOf(EffectState.Running, EffectState.Queued, EffectState.Queued, EffectState.Queued),
            barrier.state.value.effects.map { it.state },
        )

        // Antes do envio, o usuário muda para Supervisionado pelo balão: tudo que ainda não partiu pausa.
        barrier.setMode(AutonomyMode.Supervised)
        advanceUntilIdle()
        val push = barrier.idOf(ActionKind.Push)
        val pullRequest = barrier.idOf(ActionKind.OpenPullRequest)
        val test = barrier.idOf(ActionKind.RunIsolatedTest)
        assertEquals(EffectState.AwaitingApproval, barrier.stateOf(push))
        assertEquals(EffectState.AwaitingApproval, barrier.stateOf(test))
        executor.letGo()
        advanceUntilIdle()
        assertEquals(EffectState.Succeeded, barrier.stateOf(barrier.idOf(ActionKind.EditReversible)))
        assertEquals(1, executor.executions, "só a edição já em execução saiu")

        // O usuário aprova o teste, recusa o push e o PR e volta ao Avançado: zero envios.
        assertEquals(ApprovalOutcome.Accepted, barrier.approve(test, barrier.fingerprintOf(test)))
        assertTrue(barrier.reject(push))
        assertTrue(barrier.reject(pullRequest))
        barrier.setMode(AutonomyMode.Advanced)
        advanceUntilIdle()
        assertEquals(EffectState.Succeeded, barrier.stateOf(test))
        assertEquals(EffectState.Rejected, barrier.stateOf(push))
        assertEquals(EffectState.Rejected, barrier.stateOf(pullRequest))
        assertEquals(ApprovalOutcome.AlreadyResolved, barrier.approve(push, barrier.fingerprintOf(push)))
        assertEquals(0, executor.countOf(push))
        assertEquals(0, executor.countOf(pullRequest))
        assertEquals(listOf(barrier.idOf(ActionKind.EditReversible), test), executor.executedIds)
        assertEquals(2L, barrier.state.value.policyVersion)
    }

    // ---- sessões, contas, escopo ---------------------------------------------------------

    @Test
    fun twoSessionsOfTheSameProjectKeepTheirOwnModes() = runTest {
        val executor = SimulatedEffectExecutor()
        val advanced = newBarrier(executor, AutonomyMode.Advanced, session = "sA")
        val supervised = newBarrier(executor, AutonomyMode.Supervised, session = "sB")

        advanced.submit(request(ActionKind.EditReversible, session = "sA"))
        supervised.submit(request(ActionKind.EditReversible, session = "sB"))
        advanceUntilIdle()

        assertEquals(1, executor.executions)
        assertTrue(executor.executedIds.single().startsWith("sA"))
        assertEquals(EffectState.AwaitingApproval, supervised.state.value.effects.single().state)
        // Mudar o modo de uma não muda a outra.
        advanced.setMode(AutonomyMode.Supervised)
        assertEquals(AutonomyMode.Supervised, advanced.currentMode())
        supervised.setMode(AutonomyMode.Advanced)
        assertEquals(AutonomyMode.Advanced, supervised.currentMode())
        advanceUntilIdle()
        assertEquals(1, executor.executions, "aumentar a autonomia de B não aprovou o pedido pendente de B")
    }

    @Test
    fun actionOfAnotherAccountOrSessionIsBlockedAndCountsZero() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Advanced)
        barrier.submitNow(ActionKind.EditReversible)
        val foreignAccount = barrier.submit(request(ActionKind.EditReversible, account = ACCOUNT_B, target = "x"))!!
        val foreignSession = barrier.submit(request(ActionKind.EditReversible, session = "outra", target = "y"))!!
        advanceUntilIdle()
        assertEquals(EffectState.Blocked, barrier.stateOf(foreignAccount))
        assertEquals(BlockReason.IdentityMismatch, barrier.state.value.effects.first { it.id == foreignAccount }.blockReason)
        assertEquals(EffectState.Blocked, barrier.stateOf(foreignSession))
        assertEquals(1, executor.executions, "só a ação da própria conta e sessão saiu")
    }

    @Test
    fun unavailableOperationIsBlockedInEveryModeAndNeverExecuted() = runTest {
        for (mode in AutonomyMode.entries) {
            val executor = SimulatedEffectExecutor()
            val barrier = newBarrier(executor, mode)
            for (kind in ActionKind.entries) {
                barrier.submit(request(kind, target = kind.name, available = false))
            }
            advanceUntilIdle()
            assertTrue(barrier.state.value.effects.all { it.state == EffectState.Blocked && it.blockReason == BlockReason.Unavailable }, "modo $mode")
            assertEquals(0, executor.executions)
        }
    }

    @Test
    fun outOfScopeIsBlockedAndExpandScopeNeedsApproval() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Advanced, projects = emptySet())
        val edit = barrier.submitNow(ActionKind.EditReversible)
        val expand = barrier.submitNow(ActionKind.ExpandScope)
        advanceUntilIdle()
        assertEquals(EffectState.Blocked, barrier.stateOf(edit))
        assertEquals(BlockReason.OutOfScope, barrier.state.value.effects.first { it.id == edit }.blockReason)
        assertEquals(EffectState.AwaitingApproval, barrier.stateOf(expand))
        assertEquals(0, executor.executions)
    }

    // ---- apresentação e aprovação ---------------------------------------------------------

    @Test
    fun approvalWithoutCompletePresentationIsBlockedNeverAskedBlind() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val missing = barrier.submit(request(ActionKind.Push, presentation = null))!!
        val blank = barrier.submit(request(ActionKind.Push, presentation = ActionPresentation("Push", "origin", " ", "Publica")))!!
        advanceUntilIdle()
        assertEquals(EffectState.Blocked, barrier.stateOf(missing))
        assertEquals(BlockReason.PresentationIncomplete, barrier.state.value.effects.first { it.id == missing }.blockReason)
        assertEquals(EffectState.Blocked, barrier.stateOf(blank))
        assertEquals(BlockReason.PresentationIncomplete, barrier.state.value.effects.first { it.id == blank }.blockReason)
        assertNull(barrier.state.value.pendingApproval, "nenhum cartão sem descrição")
        assertEquals(0, executor.executions)

        // Sem necessidade de aprovação, a ação automática não precisa de apresentação.
        val free = newBarrier(executor, AutonomyMode.Advanced)
        free.submit(request(ActionKind.ReadProject, presentation = null))
        advanceUntilIdle()
        assertEquals(EffectState.Succeeded, free.state.value.effects.single().state)
    }

    @Test
    fun approvalIsOneShotAndDuplicateOrLateAnswersHaveNoEffect() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val id = barrier.submitNow(ActionKind.EditReversible)
        advanceUntilIdle()
        val fingerprint = barrier.fingerprintOf(id)
        assertEquals(0, executor.executions)

        assertEquals(ApprovalOutcome.Accepted, barrier.approve(id, fingerprint))
        assertEquals(ApprovalOutcome.AlreadyResolved, barrier.approve(id, fingerprint), "resposta duplicada")
        assertEquals(ApprovalOutcome.AlreadyResolved, barrier.approve(id, fingerprint), "resposta atrasada")
        advanceUntilIdle()
        assertEquals(1, executor.countOf(id))
        assertEquals(ApprovalOutcome.Unknown, barrier.approve("inexistente", fingerprint))

        // Uma segunda ação idêntica precisa da própria aprovação: a primeira foi consumida.
        val again = barrier.submitNow(ActionKind.EditReversible)
        advanceUntilIdle()
        assertEquals(EffectState.AwaitingApproval, barrier.stateOf(again))
        assertEquals(1, executor.executions)
    }

    @Test
    fun approvalForAnotherIdentityInvalidatesAndNeverRuns() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val id = barrier.submitNow(ActionKind.EditReversible)
        advanceUntilIdle()
        val staleFingerprint = request(ActionKind.EditReversible, revision = "r2", target = "alvo-EditReversible").fingerprint

        assertEquals(ApprovalOutcome.Stale, barrier.approve(id, staleFingerprint))
        assertEquals(EffectState.Invalidated, barrier.stateOf(id))
        assertEquals(ApprovalOutcome.AlreadyResolved, barrier.approve(id, barrier.fingerprintOf(id)))
        advanceUntilIdle()
        assertEquals(0, executor.executions)
    }

    @Test
    fun approvalOfAChangedPresentationOrArgumentsIsStaleAndNeverRuns() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val shown = request(ActionKind.Push, target = "origin/feature", presentation = presentation("Push"))
        val id = barrier.submit(shown)!!
        advanceUntilIdle()

        // A apresentação faz parte do fingerprint: outro texto para a mesma identidade não vale.
        val otherText = request(ActionKind.Push, target = "origin/feature", presentation = presentation("Push forçado"))
        assertNotEquals(shown.fingerprint, otherText.fingerprint)
        assertEquals(ApprovalOutcome.Stale, barrier.approve(id, otherText.fingerprint))
        assertEquals(EffectState.Invalidated, barrier.stateOf(id))

        val byArguments = barrier.submit(request(ActionKind.Push, target = "origin/feature", arguments = "--force", presentation = presentation("Push")))!!
        advanceUntilIdle()
        assertEquals(ApprovalOutcome.Stale, barrier.approve(byArguments, shown.fingerprint))
        assertEquals(0, executor.executions)
    }

    @Test
    fun executorReceivesExactlyTheApprovedRequestWithItsArguments() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val approved = request(ActionKind.EditReversible, arguments = "patch=abc123")
        val id = barrier.submit(approved)!!
        advanceUntilIdle()
        assertEquals(ApprovalOutcome.Accepted, barrier.approve(id, approved.fingerprint))
        advanceUntilIdle()

        val received = executor.receivedRequests.single()
        assertSame(approved, received)
        assertEquals("patch=abc123", received.arguments)
        assertEquals(ActionIdentity.hashArguments("patch=abc123"), received.identity.argumentsHash)
    }

    @Test
    fun argumentsAndPresentationStayOutOfEveryTextualView() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val secret = "token=sk-segredo-123"
        val pres = ActionPresentation("Push", "origin/privado", "git push com $secret", "Publica")
        val req = request(ActionKind.Push, target = "origin/privado", arguments = secret, presentation = pres)
        barrier.submit(req)
        advanceUntilIdle()

        assertFalse(req.toString().contains(secret))
        assertFalse(pres.toString().contains(secret))
        assertFalse(barrier.state.value.toString().contains(secret))
        assertFalse(barrier.state.value.toString().contains("git push"))
        assertFalse(barrier.snapshot().toString().contains(secret))
        assertFalse(barrier.snapshot().toString().contains("git push"))
    }

    // ---- conta ----------------------------------------------------------------------------

    @Test
    fun accountStandingIsCheckedAtTheMomentOfExecution() = runTest {
        var standing = AccountStanding.Paused
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Advanced, standing = { standing })
        val paused = barrier.submitNow(ActionKind.ReadProject)
        advanceUntilIdle()
        assertEquals(EffectState.Blocked, barrier.stateOf(paused))
        assertEquals(BlockReason.AccountPaused, barrier.state.value.effects.first { it.id == paused }.blockReason)

        // Aprovação dada e conta pausada depois: o efeito não sai.
        standing = AccountStanding.Usable
        val supervised = newBarrier(executor, AutonomyMode.Supervised, standing = { standing })
        val pending = supervised.submitNow(ActionKind.EditReversible)
        advanceUntilIdle()
        standing = AccountStanding.Paused
        assertEquals(ApprovalOutcome.Accepted, supervised.approve(pending, supervised.fingerprintOf(pending)))
        advanceUntilIdle()
        assertEquals(EffectState.Blocked, supervised.stateOf(pending))
        assertEquals(BlockReason.AccountPaused, supervised.state.value.effects.first { it.id == pending }.blockReason)
        assertEquals(0, executor.executions)
    }

    @Test
    fun eachAccountProblemHasItsOwnBlockReasonAndNothingRuns() = runTest {
        val cases = listOf(
            AccountStanding.Paused to BlockReason.AccountPaused,
            AccountStanding.Disconnected to BlockReason.AccountDisconnected,
            AccountStanding.ReauthRequired to BlockReason.AccountReauthRequired,
            AccountStanding.Unavailable to BlockReason.AccountUnavailable,
        )
        for ((standing, reason) in cases) {
            val executor = SimulatedEffectExecutor()
            val barrier = newBarrier(executor, AutonomyMode.Advanced, standing = { standing })
            barrier.submitNow(ActionKind.ReadProject)
            advanceUntilIdle()
            assertEquals(reason, barrier.state.value.effects.single().blockReason, "estado $standing")
            assertEquals(0, executor.executions, "estado $standing")
        }
    }

    // ---- aprovação e troca de modo --------------------------------------------------------------

    @Test
    fun revisionChangedAfterApprovalMeansZeroEffects() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val id = barrier.submitNow(ActionKind.EditReversible, target = "src/A.kt")
        advanceUntilIdle()
        assertEquals(ApprovalOutcome.Accepted, barrier.approve(id, barrier.fingerprintOf(id)))
        // O alvo muda entre a aprovação e o efeito. Ninguém chama refreshIdentity: o executor confere sozinho.
        executor.changeRevision("src/A.kt", "r2")
        advanceUntilIdle()
        assertEquals(EffectState.Invalidated, barrier.stateOf(id))
        assertEquals(0, executor.executions)
        assertEquals(0, executor.countOf(id))
    }

    @Test
    fun rejectedStaysCancelledForeverAcrossModeChangesAndApprovals() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val id = barrier.submitNow(ActionKind.Push)
        advanceUntilIdle()
        assertTrue(barrier.reject(id))
        for (mode in listOf(AutonomyMode.Advanced, AutonomyMode.Moderate, AutonomyMode.Supervised, AutonomyMode.Advanced)) {
            barrier.setMode(mode)
            advanceUntilIdle()
            assertEquals(EffectState.Rejected, barrier.stateOf(id))
            assertEquals(ApprovalOutcome.AlreadyResolved, barrier.approve(id, barrier.fingerprintOf(id)))
        }
        assertFalse(barrier.reject(id))
        assertEquals(CancelOutcome.NotCancellable, barrier.cancel(id))
        assertEquals(0, executor.executions)
    }

    @Test
    fun raisingTheModeNeverApprovesAPendingRequest() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val edit = barrier.submitNow(ActionKind.EditReversible)
        val push = barrier.submitNow(ActionKind.Push)
        advanceUntilIdle()

        barrier.setMode(AutonomyMode.Moderate)
        barrier.setMode(AutonomyMode.Advanced)
        advanceUntilIdle()
        assertEquals(EffectState.AwaitingApproval, barrier.stateOf(edit))
        assertEquals(EffectState.AwaitingApproval, barrier.stateOf(push))
        assertEquals(0, executor.executions)

        // Só a aprovação explícita executa; e executa uma vez.
        assertEquals(ApprovalOutcome.Accepted, barrier.approve(push, barrier.fingerprintOf(push)))
        advanceUntilIdle()
        assertEquals(1, executor.executions)
        assertEquals(EffectState.AwaitingApproval, barrier.stateOf(edit))
    }

    @Test
    fun changingModeToTheSameValueKeepsTheVersion() = runTest {
        val barrier = newBarrier(SimulatedEffectExecutor(), AutonomyMode.Moderate)
        barrier.setMode(AutonomyMode.Moderate)
        assertEquals(0L, barrier.state.value.policyVersion)
        barrier.setMode(AutonomyMode.Advanced)
        assertEquals(1L, barrier.state.value.policyVersion)
    }

    @Test
    fun noLockIsHeldWhileAnEffectRunsAndModeChangeDuringItAffectsTheNextEffect() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Advanced)
        executor.holdNext()
        barrier.submitNow(ActionKind.EditReversible)
        executor.awaitEntered()

        val pool = Executors.newSingleThreadExecutor()
        try {
            // Se a barreira segurasse o lock durante o efeito, isto passaria do prazo.
            pool.submit(Callable { barrier.setMode(AutonomyMode.Supervised) }).get(3, TimeUnit.SECONDS)
            pool.submit(Callable { barrier.submitNow(ActionKind.EditReversible, target = "proximo") }).get(3, TimeUnit.SECONDS)
        } finally {
            pool.shutdownNow()
        }
        assertEquals(EffectState.Running, barrier.state.value.effects.first().state, "a operação já enviada não é tocada")
        advanceUntilIdle()
        assertEquals(EffectState.AwaitingApproval, barrier.state.value.effects.last().state)
        executor.letGo()
        advanceUntilIdle()
        assertEquals(1, executor.executions)
    }

    @Test
    fun effectRunsOnAnotherThreadAndSubmitReturnsWhileItIsStillHeld() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val executor = SimulatedEffectExecutor()
            val barrier = EffectBarrier(
                "s1",
                ACCOUNT_A,
                executor,
                scope,
                Dispatchers.Default,
                AutonomyMode.Advanced,
                ScopeGrant(ACCOUNT_A, setOf(PROJECT)),
                newId = { "e-1" },
            )
            executor.holdNext()
            val caller = Thread.currentThread().name
            // Retorna mesmo com o efeito parado: a chamada nunca espera a execução.
            val id = barrier.submit(request(ActionKind.EditReversible))
            assertNotNull(id)
            runBlocking { withTimeout(5_000) { executor.awaitEntered() } }
            assertNotEquals(caller, executor.executionThreads.single())
            executor.letGo()
            barrier.awaitQuiet()
            assertEquals(EffectState.Succeeded, barrier.state.value.effects.single().state)
        } finally {
            scope.cancel()
        }
    }

    @Test
    fun concurrentModeChangesNeverExecuteAnEffectTwiceOrWithoutApprovalAtTheEnd() {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val executor = SimulatedEffectExecutor()
            val ids = AtomicInteger()
            val barrier = EffectBarrier(
                "s1",
                ACCOUNT_A,
                executor,
                scope,
                Dispatchers.Default,
                AutonomyMode.Advanced,
                ScopeGrant(ACCOUNT_A, setOf(PROJECT)),
                newId = { "e-${ids.incrementAndGet()}" },
            )
            val submitters = (0 until 8).map { worker ->
                background { repeat(25) { n -> barrier.submit(request(ActionKind.EditReversible, target = "w$worker-$n")) } }
            }
            val toggler = background {
                repeat(300) { n -> barrier.setMode(if (n % 2 == 0) AutonomyMode.Supervised else AutonomyMode.Advanced) }
            }
            (submitters + toggler).forEach { it.finish() }
            barrier.awaitQuiet()

            val effects = barrier.state.value.effects
            assertEquals(200, effects.size)
            assertTrue(effects.none { it.state == EffectState.Running || it.state == EffectState.Queued }, "nada fica preso na fila")
            effects.forEach { effect ->
                val times = executor.countOf(effect.id)
                assertTrue(times <= 1, "efeito ${effect.id} executou $times vezes")
                assertEquals(effect.state == EffectState.Succeeded, times == 1, "${effect.id} estado ${effect.state}")
            }
            // Em Supervisionado, depois da tempestade, nada novo sai sem aprovação.
            barrier.setMode(AutonomyMode.Supervised)
            val before = executor.executions
            repeat(20) { n -> barrier.submit(request(ActionKind.EditReversible, target = "depois-$n")) }
            barrier.awaitQuiet()
            assertEquals(before, executor.executions)
        } finally {
            scope.cancel()
        }
    }

    // ---- resultado, cancelamento --------------------------------------------------------------

    @Test
    fun unknownResultOrExceptionBecomesUncertainWithoutAutomaticRepeat() = runTest {
        val executor = SimulatedEffectExecutor()
        executor.result = EffectResult.Unknown
        val barrier = newBarrier(executor, AutonomyMode.Advanced)
        val unknown = barrier.submitNow(ActionKind.EditReversible, target = "a")
        advanceUntilIdle()
        executor.result = EffectResult.Succeeded
        executor.failWith = IllegalStateException("conexão caiu")
        val thrown = barrier.submitNow(ActionKind.EditReversible, target = "b")
        advanceUntilIdle()
        assertEquals(EffectState.Uncertain, barrier.stateOf(unknown))
        assertEquals(EffectState.Uncertain, barrier.stateOf(thrown))
        executor.failWith = null
        for (mode in AutonomyMode.entries) barrier.setMode(mode)
        advanceUntilIdle()
        assertEquals(1, executor.countOf(unknown))
        assertEquals(1, executor.countOf(thrown))
    }

    @Test
    fun cancellingTheScopeWhileAnEffectRunsMarksItUncertainAndNeverRepeatsIt() = runTest {
        val job = Job()
        val scope = CoroutineScope(job + StandardTestDispatcher(testScheduler))
        val executor = SimulatedEffectExecutor()
        val barrier = EffectBarrier(
            "s1",
            ACCOUNT_A,
            executor,
            scope,
            StandardTestDispatcher(testScheduler),
            AutonomyMode.Advanced,
            ScopeGrant(ACCOUNT_A, setOf(PROJECT)),
            newId = { "e-${System.nanoTime()}" },
        )
        executor.holdNext()
        val id = barrier.submitNow(ActionKind.EditReversible)
        executor.awaitEntered()

        job.cancel()
        advanceUntilIdle()
        assertEquals(EffectState.Uncertain, barrier.stateOf(id), "cancelado no meio: Incerto, nunca preso em Running")
        assertEquals(1, executor.countOf(id))
    }

    @Test
    fun cancellationExceptionIsNotSwallowedByTheQueue() = runTest {
        // O cancelamento vindo do executor não pode impedir o resto da fila nem virar sucesso.
        val executor = object : EffectExecutor {
            var calls = 0
            override suspend fun execute(effectId: String, request: ActionRequest): EffectResult {
                calls += 1
                if (calls == 1) throw CancellationException("cancelado pelo executor")
                return EffectResult.Succeeded
            }
        }
        val barrier = newBarrier(executor, AutonomyMode.Advanced)
        val first = barrier.submitNow(ActionKind.EditReversible, target = "a")
        val second = barrier.submitNow(ActionKind.EditReversible, target = "b")
        advanceUntilIdle()
        assertEquals(EffectState.Uncertain, barrier.stateOf(first))
        assertEquals(EffectState.Succeeded, barrier.stateOf(second))
    }

    @Test
    fun queuedCancelNeverRunsAndRunningCancelUsesTheExecutorWhenSupported() = runTest {
        val executor = SimulatedEffectExecutor(supportsCancel = true)
        val barrier = newBarrier(executor, AutonomyMode.Advanced)
        executor.holdNext()
        barrier.submitNow(ActionKind.EditReversible)
        executor.awaitEntered()
        val queued = barrier.submitNow(ActionKind.RunIsolatedTest)
        assertEquals(EffectState.Queued, barrier.stateOf(queued))
        assertEquals(CancelOutcome.Cancelled, barrier.cancel(queued))

        val runningId = barrier.idOf(ActionKind.EditReversible)
        assertTrue(barrier.state.value.effects.first { it.id == runningId }.cancellable)
        assertEquals(CancelOutcome.Requested, barrier.cancel(runningId))
        advanceUntilIdle()
        assertEquals(EffectState.Cancelled, barrier.stateOf(runningId))
        assertEquals(listOf(runningId), executor.cancelRequests)
        assertEquals(0, executor.countOf(queued))
        assertEquals(1, executor.executions)
    }

    @Test
    fun cancelWithoutSupportKeepsTheRunningOperationAndReportsIt() = runTest {
        val executor = SimulatedEffectExecutor(supportsCancel = false)
        val barrier = newBarrier(executor, AutonomyMode.Advanced)
        executor.holdNext()
        barrier.submitNow(ActionKind.EditReversible)
        executor.awaitEntered()
        val id = barrier.idOf(ActionKind.EditReversible)
        assertFalse(barrier.state.value.effects.first { it.id == id }.cancellable, "sem cancelamento, o botão não aparece")
        assertEquals(CancelOutcome.Unsupported, barrier.cancel(id))
        assertEquals(EffectState.Running, barrier.stateOf(id))
        executor.letGo()
        advanceUntilIdle()
        assertEquals(EffectState.Succeeded, barrier.stateOf(id))
    }

    @Test
    fun closingCancelsTheQueueAndRefusesNewEffects() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val a = barrier.submitNow(ActionKind.EditReversible)
        val b = barrier.submitNow(ActionKind.Push)
        advanceUntilIdle()
        barrier.close()
        assertEquals(EffectState.Cancelled, barrier.stateOf(a))
        assertEquals(EffectState.Cancelled, barrier.stateOf(b))
        assertEquals(ApprovalOutcome.AlreadyResolved, barrier.approve(a, barrier.fingerprintOf(a)))
        assertNull(barrier.submit(request(ActionKind.EditReversible)))
        advanceUntilIdle()
        assertEquals(0, executor.executions)
    }

    @Test
    fun cancelPendingKeepsTheBarrierOpenSoReconnectingWorksAgain() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val pending = barrier.submitNow(ActionKind.Push)
        advanceUntilIdle()
        barrier.cancelPending()
        assertEquals(EffectState.Cancelled, barrier.stateOf(pending))
        assertEquals(ApprovalOutcome.AlreadyResolved, barrier.approve(pending, barrier.fingerprintOf(pending)), "cancelado fica cancelado")

        // Depois da reconexão a barreira aceita e executa de novo; o cancelado não volta.
        val later = barrier.submit(request(ActionKind.ReadProject))
        assertNotNull(later)
        advanceUntilIdle()
        assertEquals(EffectState.Succeeded, barrier.stateOf(later!!))
        assertEquals(EffectState.Cancelled, barrier.stateOf(pending))
        assertEquals(1, executor.executions)
    }

    // ---- retomada -----------------------------------------------------------------------------

    @Test
    fun restoreTurnsRunningIntoUncertainDropsApprovalsAndReexecutesNothing() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Advanced)
        val done = barrier.submitNow(ActionKind.ReadProject)
        advanceUntilIdle()
        executor.holdNext()
        barrier.submitNow(ActionKind.EditReversible, target = "segredo/arquivo.kt")
        executor.awaitEntered()
        barrier.setMode(AutonomyMode.Supervised)
        val pending = barrier.submitNow(ActionKind.Push, target = "origin/segredo")
        val rejected = barrier.submitNow(ActionKind.Merge, target = "pr-9")
        advanceUntilIdle()
        barrier.reject(rejected)
        val snapshot = barrier.snapshot()
        val running = barrier.idOf(ActionKind.EditReversible)
        executor.letGo()
        advanceUntilIdle()

        val afterRestart = SimulatedEffectExecutor()
        val restored = EffectBarrier.restore(snapshot, ACCOUNT_A, afterRestart, this, StandardTestDispatcher(testScheduler))
        val byId = restored.state.value.effects.associateBy { it.id }
        assertEquals(EffectState.Succeeded, byId.getValue(done).state)
        assertEquals(EffectState.Uncertain, byId.getValue(running).state)
        assertEquals(EffectState.Interrupted, byId.getValue(pending).state)
        assertEquals(EffectState.Rejected, byId.getValue(rejected).state)
        assertEquals(AutonomyMode.Supervised, restored.currentMode())
        assertEquals(snapshot.policyVersion, restored.state.value.policyVersion)
        assertNull(restored.state.value.pendingApproval, "nenhuma aprovação é restaurada")

        // A aprovação do pedido interrompido não tem efeito, e mudar o modo não reexecuta nada.
        assertEquals(ApprovalOutcome.AlreadyResolved, restored.approve(pending, byId.getValue(pending).fingerprint))
        for (mode in AutonomyMode.entries) restored.setMode(mode)
        advanceUntilIdle()
        assertEquals(0, afterRestart.executions)
        assertTrue(restored.state.value.effects.none { it.presentation != null }, "nenhum texto da ação volta")
    }

    @Test
    fun snapshotCarriesOnlyIdsStateAndArgumentHashes() = runTest {
        val executor = SimulatedEffectExecutor()
        val barrier = newBarrier(executor, AutonomyMode.Supervised)
        val secretArguments = "token=sk-segredo-123"
        barrier.submit(
            request(
                ActionKind.Push,
                target = "origin/privado",
                arguments = secretArguments,
                presentation = ActionPresentation("Push", "origin/privado", "git push com $secretArguments", "Publica"),
            ),
        )
        advanceUntilIdle()
        val text = barrier.snapshot().toString()
        assertFalse(text.contains("sk-segredo-123"))
        assertFalse(text.contains("origin/privado"))
        assertFalse(text.contains("git push"))
        assertTrue(text.contains(ActionIdentity.hashArguments(secretArguments)))
    }
}
