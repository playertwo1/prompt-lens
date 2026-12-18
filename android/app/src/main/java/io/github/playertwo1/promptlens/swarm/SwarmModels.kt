package io.github.playertwo1.promptlens.swarm

enum class SwarmSpecialty {
    ARCHITECT,
    IMPLEMENTER,
    TESTER,
    REVIEWER,
    AUDITOR,
}

enum class SwarmSliceState {
    PLANNED,
    READY,
    AWAITING_AUTHORIZATION,
    RUNNING,
    PAUSED,
    BLOCKED,
    COMPLETED,
    FAILED,
    CANCELLED,
    UNCERTAIN,
}

enum class EvidenceStatus {
    PASS,
    FAIL,
    BLOCKED,
    NOT_RUN,
}

data class SwarmSlice(
    val id: String,
    val title: String,
    val specialty: SwarmSpecialty,
    val dependencies: Set<String> = emptySet(),
    val writePaths: Set<String> = emptySet(),
    val expectedOutputs: Set<String> = emptySet(),
    val budgetLimit: Double? = null,
    val maxAttempts: Int = 2,
    val state: SwarmSliceState = SwarmSliceState.PLANNED,
    val attemptCount: Int = 0,
    val assignedModel: String? = null,
    val lastEvent: String = "",
    val waitReason: String? = null,
)

data class SwarmPlan(
    val id: String,
    val goal: String,
    val projectId: String,
    val baseRevision: String,
    val acceptanceCriteria: List<String> = emptyList(),
    val slices: List<SwarmSlice>,
    val isPrivateMode: Boolean = false,
)

data class SwarmDeliveryContract(
    val sliceId: String,
    val baseRevision: String,
    val proposedChanges: Map<String, String> = emptyMap(),
    val executedCommands: List<String> = emptyList(),
    val commandResults: List<String> = emptyList(),
    val affectedFiles: Set<String> = proposedChanges.keys,
    val limitations: List<String> = emptyList(),
    val nextSteps: List<String> = emptyList(),
    val evidenceStatus: EvidenceStatus = EvidenceStatus.NOT_RUN,
)

sealed interface SwarmPlanValidationResult {
    data class Valid(val topologicalOrder: List<String>) : SwarmPlanValidationResult
    data class Invalid(val errors: List<String>) : SwarmPlanValidationResult
}

object SwarmPlanValidator {

    fun validate(plan: SwarmPlan): SwarmPlanValidationResult {
        val errors = mutableListOf<String>()
        if (plan.slices.isEmpty()) {
            return SwarmPlanValidationResult.Invalid(listOf("Plano sem fatias definidas"))
        }

        val sliceMap = mutableMapOf<String, SwarmSlice>()
        for (slice in plan.slices) {
            if (slice.id.isBlank()) {
                errors += "Fatia com ID vazio"
                continue
            }
            if (sliceMap.containsKey(slice.id)) {
                errors += "ID duplicado de fatia: ${slice.id}"
            } else {
                sliceMap[slice.id] = slice
            }
            if (slice.specialty in setOf(SwarmSpecialty.IMPLEMENTER, SwarmSpecialty.TESTER) &&
                slice.writePaths.isEmpty()
            ) {
                errors += "Fatia ${slice.id} (${slice.specialty}) sem escopo de escrita"
            }
        }

        for (slice in plan.slices) {
            for (dep in slice.dependencies) {
                if (!sliceMap.containsKey(dep)) {
                    errors += "Fatia ${slice.id} referencia dependência ausente: $dep"
                }
                if (dep == slice.id) {
                    errors += "Fatia ${slice.id} depende de si mesma"
                }
            }
        }

        if (errors.isNotEmpty()) {
            return SwarmPlanValidationResult.Invalid(errors)
        }

        // Kahn's algorithm for cycle detection
        val inDegree = mutableMapOf<String, Int>()
        val dependents = mutableMapOf<String, MutableList<String>>()
        for (slice in plan.slices) {
            inDegree[slice.id] = slice.dependencies.size
            for (dep in slice.dependencies) {
                dependents.getOrPut(dep) { mutableListOf() }.add(slice.id)
            }
        }

        val queue = ArrayDeque<String>()
        inDegree.filterValues { it == 0 }.keys.forEach { queue.add(it) }

        val order = mutableListOf<String>()
        while (queue.isNotEmpty()) {
            val current = queue.removeFirst()
            order.add(current)
            for (next in dependents[current].orEmpty()) {
                val updated = (inDegree[next] ?: 0) - 1
                inDegree[next] = updated
                if (updated == 0) {
                    queue.add(next)
                }
            }
        }

        if (order.size != plan.slices.size) {
            val cyclic = inDegree.filterValues { it > 0 }.keys.sorted()
            return SwarmPlanValidationResult.Invalid(
                listOf("Ciclo de dependência detectado envolvendo: ${cyclic.joinToString(", ")}"),
            )
        }

        return SwarmPlanValidationResult.Valid(order)
    }
}
