package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import kotlinx.serialization.json.JsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** S17 (CPS17): validação prévia de rotinas, fixtures, plano piloto e compatibilidade de planos sem rotina. */
class SwarmRoutineTest {
    private val account = AccountRef("simulado", "conta-a", null)
    private val seat = SwarmSeat(account, "m1", "Conta A", "Modelo 1")

    private fun fixtureRoot(): JsonObject {
        val candidates = listOf(
            File("../docs/qa/spec-kit/fixtures/rotinas.json"),
            File("docs/qa/spec-kit/fixtures/rotinas.json"),
            File("../../docs/qa/spec-kit/fixtures/rotinas.json"),
        )
        val file = candidates.firstOrNull { it.isFile }
            ?: error("Fixture rotinas.json não encontrada em ${File(".").absolutePath}")
        return requireNotNull(SessionCodec.parse(file.readText()))
    }

    private fun decodeSpecFromFixture(key: String): Pair<RoutineSpec, Map<String, RoutineSpec>> {
        val node = fixtureRoot().getValue(key) as JsonObject
        return if ("root" in node) {
            val root = RoutineCodec.decodeSpec(node.getValue("root") as JsonObject)
            val subs = (node["subroutines"] as? JsonObject).orEmpty().mapValues { (_, v) ->
                RoutineCodec.decodeSpec(v as JsonObject)
            }
            root to subs
        } else {
            RoutineCodec.decodeSpec(node) to emptyMap()
        }
    }

    private fun basePlan(maxConcurrency: Int = 2, context: List<SwarmContext> = emptyList()) = SwarmPlan(
        id = "plano-rotina",
        version = 1,
        mode = SwarmMode.Parallel,
        goal = "Validar entrega S17",
        criteria = listOf("Sem vazamento de conversa"),
        budget = SwarmBudget(maxCalls = 4, maxConcurrency = maxConcurrency, maxIterations = 1),
        tasks = emptyList(),
        context = context,
    )

    @Test
    fun cps17ValidacoesFalhamParaTodasAsFixturesInvalidas() {
        val cases = listOf(
            "cycle_ab" to { e: RoutineValidationError -> e is RoutineValidationError.RoutineCycle },
            "wrong_type" to { e: RoutineValidationError -> e is RoutineValidationError.TypeMismatch },
            "missing_ref" to { e: RoutineValidationError -> e is RoutineValidationError.MissingInputReference },
            "depth_exceeded" to { e: RoutineValidationError -> e is RoutineValidationError.MaxDepthExceeded },
            "budget_insufficient" to { e: RoutineValidationError -> e is RoutineValidationError.BudgetExceeded },
            "unknown_skill" to { e: RoutineValidationError -> e is RoutineValidationError.UnknownSkill },
            "missing_required_input" to { e: RoutineValidationError -> e is RoutineValidationError.MissingRequiredInput },
        )

        for ((fixtureKey, predicate) in cases) {
            val (spec, subs) = decodeSpecFromFixture(fixtureKey)
            val plan = routinePlan(basePlan(), spec, seat, subroutines = subs)
            val errors = validatePlan(plan)
            assertTrue(
                "Caso $fixtureKey deveria falhar na validação, mas deu: $errors",
                errors.any { it is PlanValidationError.RoutineInvalid && predicate(it.error) },
            )
        }
    }

    @Test
    fun rotinaPilotoGeraPlanoValidoECodecPreservaPlanosSemRotina() {
        val pilot = pilotRoutine()
        val plan = routinePlan(basePlan(), pilot, seat)
        assertTrue("Plano piloto deve ser válido: ${validatePlan(plan)}", validatePlan(plan).isEmpty())
        assertEquals(listOf("esclarecer", "planejar", "revisar"), plan.tasks.map { it.id.substringAfterLast('/') })

        val roundTripped = (SwarmCodec.decodePlan(SwarmCodec.encodePlan(plan)) as Decoded.Ok).value
        assertEquals(plan, roundTripped)

        // Plano legado sem rotina continua decodificando normalmente.
        val legacyPlan = basePlan().copy(
            tasks = listOf(SwarmTaskSpec("A", "Tarefa A", SwarmRole.Worker, "", account, "m1")),
        )
        val decodedLegacy = (SwarmCodec.decodePlan(SwarmCodec.encodePlan(legacyPlan)) as Decoded.Ok).value
        assertNull(decodedLegacy.routine)
        assertEquals(legacyPlan, decodedLegacy)
    }
}
