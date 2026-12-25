package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.core.ModeGoal
import io.github.playertwo1.promptlens.core.ModeHorizon
import io.github.playertwo1.promptlens.core.ModeNature
import io.github.playertwo1.promptlens.core.ModeSplit
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.WorkMode
import io.github.playertwo1.promptlens.core.WorkerSlice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SwarmRefineLogicTest {
    @Test
    fun goalIsAskedOnlyWhenItChangesTheResult() {
        for (split in ModeSplit.entries) {
            for (nature in ModeNature.entries) {
                for (horizon in ModeHorizon.entries) {
                    val modes = ModeGoal.entries.map { modeAdviceFor(split, nature, horizon, it)!!.mode }.toSet()
                    assertEquals("$split $nature $horizon", modes.size > 1, modeNeedsGoal(split, nature, horizon))
                }
            }
        }
    }

    @Test
    fun adviceWaitsForEveryNeededAnswer() {
        assertNull(modeAdviceFor(null, ModeNature.Hard, ModeHorizon.Hours, null))
        assertNull(modeAdviceFor(ModeSplit.Independent, ModeNature.Broad, ModeHorizon.Hours, null))
        assertEquals(WorkMode.Boost, modeAdviceFor(ModeSplit.Coupled, ModeNature.Hard, ModeHorizon.Hours, null)?.mode)
    }

    @Test
    fun everyModeButSingleAgentHasATemplate() {
        assertNull(templateFor(WorkMode.SingleAgent))
        assertEquals(SwarmTemplateId.Subagents, templateFor(WorkMode.Subagent))
        WorkMode.entries.filter { it != WorkMode.SingleAgent && it != WorkMode.Subagent }.forEach {
            assertEquals(it.wireName, templateFor(it)?.wireName)
        }
    }

    private val a = WorkerSlice(name = "A", owns = "a.kt", avoid = "x")
    private val b = WorkerSlice(name = "B", owns = "b.kt", doneWhen = "y")
    private val c = WorkerSlice(name = "C", owns = "c.kt", returns = "z")
    private val old = listOf(a, b, c)

    @Test
    fun editingOneLineKeepsItsFields() {
        assertEquals(listOf(a, b.copy(owns = "b2.kt"), c), mergeSlices(old, listOf("a.kt", "b2.kt", "c.kt")))
    }

    @Test
    fun insertingAndRemovingInTheMiddle() {
        assertEquals(
            listOf(a, WorkerSlice(owns = "n.kt"), b, c),
            mergeSlices(old, listOf("a.kt", "n.kt", "b.kt", "c.kt")),
        )
        assertEquals(listOf(a, c), mergeSlices(old, listOf("a.kt", "c.kt")))
    }

    @Test
    fun equalLinesTakeOldSlicesInOrder() {
        val first = a.copy(owns = "d")
        val second = b.copy(owns = "d")
        assertEquals(listOf(first, second), mergeSlices(listOf(first, second), listOf("d", "d")))
        assertEquals(listOf(first, second, WorkerSlice(owns = "d")), mergeSlices(listOf(first, second), listOf("d", "d", "d")))
    }

    @Test
    fun reorderingMovesTheFields() {
        assertEquals(listOf(c, a, b), mergeSlices(old, listOf("c.kt", "a.kt", "b.kt")))
    }

    @Test
    fun clearingTheOnlySliceKeepsItsFields() {
        assertEquals(listOf(a.copy(owns = "")), mergeSlices(listOf(a), sliceLines(listOf(a), "")))
        assertEquals(emptyList<String>(), sliceLines(emptyList(), ""))
    }
}
