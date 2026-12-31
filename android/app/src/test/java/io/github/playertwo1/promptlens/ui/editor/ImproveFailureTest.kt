package io.github.playertwo1.promptlens.ui.editor

import io.github.playertwo1.promptlens.R
import io.github.playertwo1.promptlens.editor.EditorSession
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.editor.ImproveFailedException
import io.github.playertwo1.promptlens.editor.ImproveState
import io.github.playertwo1.promptlens.editor.ImprovedText
import io.github.playertwo1.promptlens.editor.PreparedPayload
import io.github.playertwo1.promptlens.editor.PromptImprover
import io.github.playertwo1.promptlens.editor.ResultSource
import io.github.playertwo1.promptlens.ui.components.BladeSlip
import io.github.playertwo1.promptlens.ui.components.IRIS_BLADES
import io.github.playertwo1.promptlens.ui.components.bladeSlip
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ImproveFailureTest {
    @Test
    fun onlyFailuresKnownToStopBeforeSendingSaySendingStopped() {
        val notSent = FailureReason.entries.filter { improveFailureTitle(it) == R.string.failure_title_not_sent }
        assertEquals(
            setOf(
                FailureReason.RedactionFailed,
                FailureReason.SourceBlocked,
                FailureReason.SourceUnconfirmed,
                FailureReason.OriginsChanged,
            ),
            notSent.toSet(),
        )
    }

    @Test
    fun accountFailuresUseAccountTitle() {
        val accountTitled = FailureReason.entries.filter { improveFailureTitle(it) == R.string.failure_title_account }
        assertEquals(
            setOf(
                FailureReason.ReauthRequired,
                FailureReason.ChosenUnavailable,
                FailureReason.ModelRemoved,
                FailureReason.Forbidden,
            ),
            accountTitled.toSet(),
        )
    }

    @Test
    fun everyFailureReasonMapsToExpectedRecoveryPlan() {
        val expected = mapOf(
            FailureReason.NoProvider to ImproveRecoveryPlan(ImproveRecoveryAction.OpenAccounts),
            FailureReason.ReauthRequired to ImproveRecoveryPlan(ImproveRecoveryAction.OpenAccounts),
            FailureReason.ChosenUnavailable to ImproveRecoveryPlan(ImproveRecoveryAction.OpenAccounts),
            FailureReason.ModelRemoved to ImproveRecoveryPlan(ImproveRecoveryAction.OpenAccounts),
            FailureReason.Forbidden to ImproveRecoveryPlan(ImproveRecoveryAction.OpenAccounts),
            FailureReason.Refused to ImproveRecoveryPlan(ImproveRecoveryAction.OpenAccounts),
            FailureReason.Offline to ImproveRecoveryPlan(ImproveRecoveryAction.Retry),
            FailureReason.ServiceUnavailable to ImproveRecoveryPlan(ImproveRecoveryAction.Retry),
            FailureReason.Unexpected to ImproveRecoveryPlan(ImproveRecoveryAction.Retry),
            FailureReason.SourceUnconfirmed to ImproveRecoveryPlan(
                primary = ImproveRecoveryAction.Retry,
                secondary = ImproveRecoveryAction.OpenContext,
            ),
            FailureReason.UsageLimit to ImproveRecoveryPlan(
                primary = ImproveRecoveryAction.Retry,
                secondary = ImproveRecoveryAction.OpenAccounts,
            ),
            FailureReason.SourceBlocked to ImproveRecoveryPlan(ImproveRecoveryAction.OpenContext),
            FailureReason.OriginsChanged to ImproveRecoveryPlan(ImproveRecoveryAction.OpenContext),
            FailureReason.RequestTooLarge to ImproveRecoveryPlan(ImproveRecoveryAction.OpenContext),
            FailureReason.SkillUnavailable to ImproveRecoveryPlan(ImproveRecoveryAction.OpenModes),
            FailureReason.SwarmUnavailable to ImproveRecoveryPlan(ImproveRecoveryAction.OpenModes),
            FailureReason.OutputLimit to ImproveRecoveryPlan(ImproveRecoveryAction.Dismiss),
            FailureReason.RedactionFailed to ImproveRecoveryPlan(ImproveRecoveryAction.Dismiss),
        )

        assertEquals(FailureReason.entries.toSet(), expected.keys)
        expected.forEach { (reason, plan) ->
            assertEquals("Unexpected recovery plan for $reason", plan, improveRecoveryPlan(reason))
            assertEquals("Unexpected primary action for $reason", plan.primary, improveRecoveryAction(reason))
        }
    }

    @Test
    fun dismissFailureResetsFailedToIdleWithoutMutatingDraft() = runTest {
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText = throw ImproveFailedException(FailureReason.UsageLimit)
        }
        val session = EditorSession(
            scope = this,
            improver = improver,
            payloadDispatcher = StandardTestDispatcher(testScheduler),
        )
        session.updateText("rascunho preservado")
        val revisionBefore = session.state.value.draft.revision

        session.improve()
        advanceUntilIdle()
        assertEquals(ImproveState.Failed(FailureReason.UsageLimit), session.state.value.operation)

        session.dismissFailure()

        assertEquals(ImproveState.Idle, session.state.value.operation)
        assertEquals("rascunho preservado", session.state.value.draft.text)
        assertEquals(revisionBefore, session.state.value.draft.revision)
    }

    @Test
    fun dismissFailureIsNoOpWhenNotFailed() = runTest {
        val gate = CompletableDeferred<Unit>()
        val improver = object : PromptImprover {
            override val source: ResultSource = ResultSource.Synthetic
            override suspend fun improve(payload: PreparedPayload): ImprovedText {
                gate.await()
                return ImprovedText("resultado", source)
            }
        }
        val session = EditorSession(
            scope = this,
            improver = improver,
            payloadDispatcher = StandardTestDispatcher(testScheduler),
        )
        session.updateText("rascunho")
        val revisionBefore = session.state.value.draft.revision

        session.dismissFailure()
        assertEquals(ImproveState.Idle, session.state.value.operation)
        assertEquals(revisionBefore, session.state.value.draft.revision)

        session.improve()
        assertTrue(session.state.value.operation is ImproveState.Running)
        session.dismissFailure()
        assertTrue(session.state.value.operation is ImproveState.Running)

        gate.complete(Unit)
        advanceUntilIdle()
        assertTrue(session.state.value.operation is ImproveState.Done)
        session.dismissFailure()
        assertTrue(session.state.value.operation is ImproveState.Done)
    }

    @Test
    fun theDetailKeepsTheFullMessageUnlessTheTitleAlreadySaysIt() {
        val shortened = FailureReason.entries.filter { improveFailureDetail(it) != improveFailureMessage(it) }
        assertEquals(setOf(FailureReason.Offline, FailureReason.UsageLimit), shortened.toSet())
    }

    @Test
    fun theIrisStartsWholeAndLosesTwoBlades() {
        val still = BladeSlip(0f, 0f, 0f)
        assertEquals(0, (0 until IRIS_BLADES).count { bladeSlip(it, 0f).let { slip -> slip.x != 0f || slip.y != 0f || slip.degrees != 0f } })
        assertEquals(2, (0 until IRIS_BLADES).count { bladeSlip(it, 1f) != still })
    }
}
