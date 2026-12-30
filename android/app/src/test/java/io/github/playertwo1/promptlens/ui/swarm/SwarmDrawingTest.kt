package io.github.playertwo1.promptlens.ui.swarm

import androidx.compose.ui.geometry.Offset
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.swarm.SwarmArtifact
import io.github.playertwo1.promptlens.swarm.SwarmBudget
import io.github.playertwo1.promptlens.swarm.SwarmMode
import io.github.playertwo1.promptlens.swarm.SwarmPlan
import io.github.playertwo1.promptlens.swarm.SwarmRole
import io.github.playertwo1.promptlens.swarm.SwarmRun
import io.github.playertwo1.promptlens.swarm.SwarmTaskStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SwarmDrawingTest {
    private val account = AccountRef("simulado", "conta", null)

    private fun run(id: String, status: SwarmTaskStatus, updatedAt: Long, artifacts: List<SwarmArtifact> = emptyList()) = SwarmRun(
        id = id,
        plan = SwarmPlan("p", 1, SwarmMode.Parallel, "objetivo", budget = SwarmBudget(8, 2, 2), tasks = emptyList()),
        status = status,
        tasks = emptyMap(),
        artifacts = artifacts,
        createdAt = 0,
        updatedAt = updatedAt,
    )

    private fun artifact(id: String, version: Int) = SwarmArtifact(id, version, id, SwarmRole.Worker, account, "m", "v$version", createdAt = 0)

    /** Até dez agentes cabem no desenho sem encostar uns nos outros nem na íris, em qualquer ponto do giro. */
    @Test
    fun orbitingAgentsNeverTouch() {
        for (count in 1..10) {
            for (turn in 0..360 step 5) {
                val spots = List(count) { orbitSpot(it, count, turn.toFloat()) }
                spots.forEachIndexed { index, spot ->
                    val reach = spot.getDistance()
                    assertTrue(reach - OrbitNodeRadius.value > OrbitIrisRadius.value)
                    assertTrue(reach + OrbitNodeRadius.value <= OrbitSize.value / 2)
                    spots.drop(index + 1).forEach {
                        assertTrue("$count agentes, giro $turn", (spot - it).getDistance() >= OrbitNodeRadius.value * 2)
                    }
                }
            }
        }
    }

    @Test
    fun everyFormationIsConnectedAndFits() {
        Formation.entries.forEach { formation ->
            assertEquals(FORMATION_NODES, formation.spots.size)
            assertEquals(FORMATION_NODES - 1, formation.roles.size)
            formation.spots.forEach { spot: Offset ->
                assertTrue(kotlin.math.abs(spot.x) + NODE_RADIUS <= FormationReach.x)
                assertTrue(kotlin.math.abs(spot.y) + NODE_RADIUS <= FormationReach.y)
            }
            val reached = mutableSetOf(0)
            repeat(FORMATION_NODES) {
                formation.links.forEach { (a, b) -> if (a in reached || b in reached) reached += setOf(a, b) }
            }
            assertEquals(formation.name, FORMATION_NODES, reached.size)
        }
    }

    @Test
    fun onlyTheLatestOngoingRunIsHighlighted() {
        val old = run("a", SwarmTaskStatus.Running, updatedAt = 1)
        val paused = run("b", SwarmTaskStatus.Interrupted, updatedAt = 2).copy(paused = true)
        val finished = run("c", SwarmTaskStatus.Completed, updatedAt = 3)
        assertEquals("b", ongoingRun(listOf(old, paused, finished))?.id)
        assertNull(ongoingRun(listOf(finished)))
    }

    @Test
    fun versionsAreComparedOnlyWithinTheSameArtifact() {
        val first = artifact("x", 1)
        val second = artifact("x", 2)
        val run = run("r", SwarmTaskStatus.Completed, 0, listOf(second, artifact("y", 1), first))
        assertEquals(listOf(1, 2), artifactVersions(run, "x").map { it.version })
        assertEquals(first, previousVersion(run, second))
        assertNull(previousVersion(run, first))
    }
}
