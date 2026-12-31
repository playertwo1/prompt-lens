package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.agent.BackgroundGeneration
import io.github.playertwo1.promptlens.editor.FailureReason
import io.github.playertwo1.promptlens.swarm.SwarmEnhanceResult
import io.github.playertwo1.promptlens.swarm.SwarmHub
import io.github.playertwo1.promptlens.swarm.SwarmRunStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

@OptIn(ExperimentalCoroutinesApi::class)
class SwarmPlansTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val failed = SwarmEnhanceResult.Failed(FailureReason.Unexpected)

    private class Setup(val hub: SwarmHub, val generation: BackgroundGeneration<SwarmEnhanceResult>) {
        val plans = SwarmPlans(hub, generation)

        fun open(id: String, goal: String) {
            plans.open("origem-$id", newStandaloneDraft(id, null, null))
            hub.ensurePromptDraft(id) { swarmPromptDraftFrom(hub.draft.value!!, defaultTemplateFor(hub.draft.value!!.plan.mode)).copy(goal = goal) }
        }
    }

    private fun TestScope.setup() = Setup(
        SwarmHub(scope = this, store = SwarmRunStore(folder.newFolder())),
        BackgroundGeneration(this) { failed },
    )

    @Test
    fun aReplacedPlanWithAnUnseenResultComesBackWhole() = runTest {
        val s = setup()
        s.open("a", "objetivo a")
        val form = SwarmDynamicState(kind = SwarmModeKind.Auto, adjustment = "mais curto")
        s.plans.keepForm("a", form)
        s.generation.start("a") { failed }
        advanceUntilIdle()

        s.open("b", "objetivo b")
        assertNull("as opções são de cada plano", s.plans.formOf("b"))
        assertEquals(listOf("a"), s.plans.parked.value.map { it.draft.plan.id })

        assertTrue(s.plans.resume("a"))
        assertEquals("a", s.hub.draft.value?.plan?.id)
        assertEquals("objetivo a", s.hub.promptDraft.value?.second?.goal)
        assertEquals(form, s.plans.formOf("a"))
        assertTrue(s.plans.isOpen("origem-a"))
        assertNotNull(s.generation.consume("a"))
        assertTrue("b não tinha geração", s.plans.parked.value.isEmpty())
        assertFalse(s.plans.resume("b"))
    }

    @Test
    fun resumingParksARunningPlanAndClearForgetsAll() = runTest {
        val s = setup()
        val gate = CompletableDeferred<SwarmEnhanceResult>()
        s.open("a", "a")
        s.generation.start("a") { failed }
        s.open("b", "b")
        s.generation.start("b") { gate.await() }
        advanceUntilIdle()

        s.plans.resume("a")
        assertEquals(listOf("b"), s.plans.parked.value.map { it.draft.plan.id })

        s.plans.clear()
        assertTrue(s.plans.parked.value.isEmpty())
        s.generation.cancelAll()
    }
}
