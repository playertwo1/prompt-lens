package io.github.playertwo1.promptlens.swarm

import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class Marco8SwarmAndA9Test {

    @Test
    fun `A8h rejects cyclic dependency graph`() {
        val cyclicPlan = SwarmPlan(
            id = "plan-cycle",
            goal = "Detectar ciclo",
            projectId = "proj-1",
            baseRevision = "rev-1",
            slices = listOf(
                SwarmSlice(
                    id = "s1",
                    title = "Fatia 1",
                    specialty = SwarmSpecialty.IMPLEMENTER,
                    dependencies = setOf("s2"),
                    writePaths = setOf("src/A.kt"),
                ),
                SwarmSlice(
                    id = "s2",
                    title = "Fatia 2",
                    specialty = SwarmSpecialty.TESTER,
                    dependencies = setOf("s1"),
                    writePaths = setOf("test/ATest.kt"),
                ),
            ),
        )

        val result = SwarmPlanValidator.validate(cyclicPlan)
        assertTrue(result is SwarmPlanValidationResult.Invalid)
        val errors = (result as SwarmPlanValidationResult.Invalid).errors
        assertTrue(errors.any { it.contains("Ciclo", ignoreCase = true) })
    }

    @Test
    fun `A8i executes disjoint slices in parallel and respects quota`() = runTest {
        var remainingQuota = 2
        val quotaGate = object : SwarmQuotaGate {
            override fun tryReserve(slice: SwarmSlice): Boolean {
                if (remainingQuota <= 0) return false
                remainingQuota--
                return true
            }

            override fun release(sliceId: String, consumed: Boolean) = Unit
        }

        val plan = SwarmPlan(
            id = "plan-parallel",
            goal = "Execução paralela com cota",
            projectId = "proj-1",
            baseRevision = "rev-1",
            slices = listOf(
                SwarmSlice(
                    id = "impl",
                    title = "Implementação",
                    specialty = SwarmSpecialty.IMPLEMENTER,
                    writePaths = setOf("src/Feature.kt"),
                ),
                SwarmSlice(
                    id = "tests",
                    title = "Testes",
                    specialty = SwarmSpecialty.TESTER,
                    writePaths = setOf("test/FeatureTest.kt"),
                ),
                SwarmSlice(
                    id = "extra",
                    title = "Sem cota",
                    specialty = SwarmSpecialty.REVIEWER,
                    writePaths = setOf("docs/Review.md"),
                ),
            ),
        )

        val scheduler = SwarmScheduler(maxConcurrency = 2, quotaGate = quotaGate)
        val validation = scheduler.loadPlan(plan)
        assertTrue(validation is SwarmPlanValidationResult.Valid)

        val deliveries = scheduler.runAll { slice, attemptId ->
            SwarmExecutionResult(
                sliceId = slice.id,
                attemptId = attemptId,
                success = true,
                delivery = SwarmDeliveryContract(
                    sliceId = slice.id,
                    baseRevision = plan.baseRevision,
                    proposedChanges = mapOf(slice.writePaths.first() to "// ${slice.id}"),
                    evidenceStatus = EvidenceStatus.PASS,
                ),
            )
        }

        assertEquals(2, deliveries.size)
        val extraSlice = scheduler.slices.value.first { it.id == "extra" }
        assertEquals(SwarmSliceState.PAUSED, extraSlice.state)
        assertEquals("Cota insuficiente", extraSlice.waitReason)
    }

    @Test
    fun `A8j rejects out of scope writes and requires independent audit approval`() = runTest {
        val plan = SwarmPlan(
            id = "plan-audit",
            goal = "Integração e auditoria",
            projectId = "proj-1",
            baseRevision = "rev-1",
            slices = listOf(
                SwarmSlice(
                    id = "impl",
                    title = "Implementação",
                    specialty = SwarmSpecialty.IMPLEMENTER,
                    writePaths = setOf("src/Allowed.kt"),
                ),
            ),
        )

        val integrator = SwarmIntegrator()
        val outOfScopeDelivery = SwarmDeliveryContract(
            sliceId = "impl",
            baseRevision = "rev-1",
            proposedChanges = mapOf("src/Forbidden.kt" to "hack"),
        )

        val rejectedScope = integrator.integrate(
            baseFiles = mapOf("src/Allowed.kt" to "old"),
            deliveries = listOf(outOfScopeDelivery),
            plan = plan,
        ) { _, _ -> AuditReport(AuditVerdict.APPROVED) }
        assertTrue(rejectedScope is SwarmMergeResult.RejectedOutOfScope)

        val validDelivery = SwarmDeliveryContract(
            sliceId = "impl",
            baseRevision = "rev-1",
            proposedChanges = mapOf("src/Allowed.kt" to "new"),
            evidenceStatus = EvidenceStatus.PASS,
        )

        val rejectedAudit = integrator.integrate(
            baseFiles = mapOf("src/Allowed.kt" to "old"),
            deliveries = listOf(validDelivery),
            plan = plan,
        ) { _, _ ->
            AuditReport(
                verdict = AuditVerdict.CHANGES_REQUESTED,
                findings = listOf(
                    AuditFinding(
                        filePath = "src/Allowed.kt",
                        lineRange = "1-1",
                        impact = "Alto",
                        acceptanceCriterion = "A8j.4",
                        description = "Falta validação",
                    ),
                ),
            )
        }
        assertTrue(rejectedAudit is SwarmMergeResult.AuditRejected)

        val merged = integrator.integrate(
            baseFiles = mapOf("src/Allowed.kt" to "old"),
            deliveries = listOf(validDelivery),
            plan = plan,
        ) { _, _ -> AuditReport(AuditVerdict.APPROVED) }
        assertTrue(merged is SwarmMergeResult.Merged)
        assertEquals("new", (merged as SwarmMergeResult.Merged).mergedFiles["src/Allowed.kt"])
    }

    @Test
    fun `A8k and A9 cancelAll stops pending slices immediately`() = runTest {
        val plan = SwarmPlan(
            id = "plan-cancel",
            goal = "Cancelamento pelo painel",
            projectId = "proj-1",
            baseRevision = "rev-1",
            slices = listOf(
                SwarmSlice(
                    id = "s1",
                    title = "Fatia longa",
                    specialty = SwarmSpecialty.IMPLEMENTER,
                    writePaths = setOf("src/Long.kt"),
                ),
                SwarmSlice(
                    id = "s2",
                    title = "Fatia dependente",
                    specialty = SwarmSpecialty.TESTER,
                    dependencies = setOf("s1"),
                    writePaths = setOf("test/LongTest.kt"),
                ),
            ),
        )

        val scheduler = SwarmScheduler(maxConcurrency = 1)
        val coordinator = SwarmControlCoordinator(scheduler)
        assertTrue(coordinator.loadPlan(plan) is SwarmPlanValidationResult.Valid)

        val job = launch {
            scheduler.runAll { slice, attemptId ->
                delay(5_000)
                SwarmExecutionResult(sliceId = slice.id, attemptId = attemptId, success = true)
            }
        }

        delay(50)
        coordinator.cancelAll()
        job.join()

        assertTrue(coordinator.state.value.isCancelled)
        assertTrue(
            coordinator.state.value.slices.all { it.state == SwarmSliceState.CANCELLED },
        )
    }
}
