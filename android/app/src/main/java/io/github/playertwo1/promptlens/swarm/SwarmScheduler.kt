package io.github.playertwo1.promptlens.swarm

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import java.util.UUID

interface SwarmQuotaGate {
    fun tryReserve(slice: SwarmSlice): Boolean
    fun release(sliceId: String, consumed: Boolean)
}

class UnlimitedSwarmQuotaGate : SwarmQuotaGate {
    override fun tryReserve(slice: SwarmSlice): Boolean = true
    override fun release(sliceId: String, consumed: Boolean) = Unit
}

data class SwarmExecutionResult(
    val sliceId: String,
    val attemptId: String,
    val success: Boolean,
    val uncertain: Boolean = false,
    val externalEffectsCommitted: Boolean = false,
    val error: String? = null,
    val delivery: SwarmDeliveryContract? = null,
)

class SwarmScheduler(
    private val maxConcurrency: Int = 2,
    private val quotaGate: SwarmQuotaGate = UnlimitedSwarmQuotaGate(),
) {
    private val mutex = Mutex()
    private val _slices = MutableStateFlow<List<SwarmSlice>>(emptyList())
    val slices: StateFlow<List<SwarmSlice>> = _slices.asStateFlow()

    private val completedExternalEffects = mutableSetOf<String>()
    private val processedEventIds = mutableSetOf<String>()
    private val activeJobs = mutableMapOf<String, Job>()

    @Volatile
    private var paused = false

    @Volatile
    private var cancelled = false

    fun loadPlan(plan: SwarmPlan): SwarmPlanValidationResult {
        val validation = SwarmPlanValidator.validate(plan)
        if (validation is SwarmPlanValidationResult.Valid) {
            paused = false
            cancelled = false
            _slices.value = plan.slices.map {
                if (it.dependencies.isEmpty()) it.copy(state = SwarmSliceState.READY) else it
            }
        }
        return validation
    }

    fun pause() {
        paused = true
        _slices.value = _slices.value.map { slice ->
            if (slice.state == SwarmSliceState.READY || slice.state == SwarmSliceState.PLANNED) {
                slice.copy(state = SwarmSliceState.PAUSED, waitReason = "Pausado pelo usuário")
            } else {
                slice
            }
        }
    }

    fun resume() {
        if (cancelled) return
        paused = false
        _slices.value = _slices.value.map { slice ->
            if (slice.state == SwarmSliceState.PAUSED) {
                slice.copy(state = SwarmSliceState.READY, waitReason = null)
            } else {
                slice
            }
        }
    }

    fun cancelSlice(sliceId: String) {
        activeJobs[sliceId]?.cancel()
        val current = _slices.value.toMutableList()
        val toCancel = mutableSetOf(sliceId)
        var changed = true
        while (changed) {
            changed = false
            for (slice in current) {
                if (slice.id !in toCancel && slice.dependencies.any { it in toCancel }) {
                    toCancel += slice.id
                    changed = true
                }
            }
        }
        _slices.value = current.map { slice ->
            if (slice.id in toCancel && slice.state != SwarmSliceState.COMPLETED) {
                slice.copy(state = SwarmSliceState.CANCELLED, lastEvent = "Cancelado")
            } else {
                slice
            }
        }
    }

    fun cancelAll() {
        cancelled = true
        activeJobs.values.forEach { it.cancel() }
        activeJobs.clear()
        _slices.value = _slices.value.map { slice ->
            if (slice.state != SwarmSliceState.COMPLETED) {
                slice.copy(state = SwarmSliceState.CANCELLED, lastEvent = "Enxame cancelado")
            } else {
                slice
            }
        }
    }

    fun hasRecordedExternalEffect(sliceId: String): Boolean = sliceId in completedExternalEffects

    suspend fun recordEventOnce(eventId: String, action: suspend () -> Unit): Boolean {
        val shouldRun = mutex.withLock {
            processedEventIds.add(eventId)
        }
        if (shouldRun) {
            action()
        }
        return shouldRun
    }

    suspend fun runAll(
        executor: suspend (slice: SwarmSlice, attemptId: String) -> SwarmExecutionResult,
    ): List<SwarmDeliveryContract> = coroutineScope {
        val deliveries = mutableListOf<SwarmDeliveryContract>()

        while (!cancelled) {
            if (paused) break

            val batch = mutex.withLock { selectNextBatch() }
            if (batch.isEmpty()) {
                val anyRunning = _slices.value.any { it.state == SwarmSliceState.RUNNING }
                if (!anyRunning) break
                break
            }

            val results = batch.map { slice ->
                async {
                    val attemptId = "${slice.id}#${slice.attemptCount + 1}-${UUID.randomUUID().toString().take(8)}"
                    mutex.withLock {
                        activeJobs[slice.id] = coroutineContext[Job]!!
                    }
                    try {
                        if (hasRecordedExternalEffect(slice.id)) {
                            SwarmExecutionResult(
                                sliceId = slice.id,
                                attemptId = attemptId,
                                success = true,
                                externalEffectsCommitted = true,
                            )
                        } else {
                            executor(slice, attemptId)
                        }
                    } catch (_: CancellationException) {
                        SwarmExecutionResult(
                            sliceId = slice.id,
                            attemptId = attemptId,
                            success = false,
                            error = "Cancelado",
                        )
                    } finally {
                        mutex.withLock {
                            activeJobs.remove(slice.id)
                        }
                    }
                }
            }.awaitAll()

            mutex.withLock {
                for (result in results) {
                    applyResult(result, deliveries)
                }
                promoteReadySlices()
            }
        }

        deliveries
    }

    private fun selectNextBatch(): List<SwarmSlice> {
        val current = _slices.value
        val completedIds = current.filter { it.state == SwarmSliceState.COMPLETED }.map { it.id }.toSet()
        val runningSlices = current.filter { it.state == SwarmSliceState.RUNNING }
        val activeWritePaths = runningSlices.flatMap { it.writePaths }.toMutableSet()
        val availableSlots = (maxConcurrency - runningSlices.size).coerceAtLeast(0)
        if (availableSlots == 0) return emptyList()

        val selected = mutableListOf<SwarmSlice>()
        val updated = current.toMutableList()

        for (index in updated.indices) {
            if (selected.size >= availableSlots) break
            val slice = updated[index]
            val isRunnableState = slice.state == SwarmSliceState.READY || slice.state == SwarmSliceState.PLANNED
            if (!isRunnableState) continue
            if (!completedIds.containsAll(slice.dependencies)) continue

            val overlapsActive = slice.writePaths.any { it in activeWritePaths }
            if (overlapsActive) {
                updated[index] = slice.copy(waitReason = "Aguardando escrita disjunta")
                continue
            }

            if (!quotaGate.tryReserve(slice)) {
                updated[index] = slice.copy(
                    state = SwarmSliceState.PAUSED,
                    waitReason = "Cota insuficiente",
                )
                continue
            }

            activeWritePaths.addAll(slice.writePaths)
            val runningSlice = slice.copy(
                state = SwarmSliceState.RUNNING,
                attemptCount = slice.attemptCount + 1,
                lastEvent = "Em execução",
                waitReason = null,
            )
            updated[index] = runningSlice
            selected.add(runningSlice)
        }

        _slices.value = updated
        return selected
    }

    private fun applyResult(
        result: SwarmExecutionResult,
        deliveries: MutableList<SwarmDeliveryContract>,
    ) {
        quotaGate.release(result.sliceId, consumed = result.success || result.externalEffectsCommitted)
        if (result.externalEffectsCommitted) {
            completedExternalEffects.add(result.sliceId)
        }

        val current = _slices.value.toMutableList()
        val idx = current.indexOfFirst { it.id == result.sliceId }
        if (idx >= 0) {
            val slice = current[idx]
            val nextState = when {
                cancelled || slice.state == SwarmSliceState.CANCELLED -> SwarmSliceState.CANCELLED
                result.uncertain -> SwarmSliceState.UNCERTAIN
                result.success -> SwarmSliceState.COMPLETED
                else -> SwarmSliceState.FAILED
            }
            current[idx] = slice.copy(
                state = nextState,
                lastEvent = result.error ?: if (result.success) "Concluída" else "Falhou",
            )
            if (result.success && result.delivery != null) {
                deliveries.add(result.delivery)
            }
            if (nextState == SwarmSliceState.FAILED) {
                blockDescendants(current, slice.id)
            }
        }
        _slices.value = current
    }

    private fun blockDescendants(slices: MutableList<SwarmSlice>, failedId: String) {
        val blocked = mutableSetOf(failedId)
        var changed = true
        while (changed) {
            changed = false
            for (i in slices.indices) {
                val s = slices[i]
                if (s.id !in blocked && s.dependencies.any { it in blocked }) {
                    blocked += s.id
                    slices[i] = s.copy(
                        state = SwarmSliceState.BLOCKED,
                        waitReason = "Dependência falhou: $failedId",
                    )
                    changed = true
                }
            }
        }
    }

    private fun promoteReadySlices() {
        val current = _slices.value
        val completedIds = current.filter { it.state == SwarmSliceState.COMPLETED }.map { it.id }.toSet()
        _slices.value = current.map { slice ->
            if (slice.state == SwarmSliceState.PLANNED && completedIds.containsAll(slice.dependencies)) {
                slice.copy(state = SwarmSliceState.READY)
            } else {
                slice
            }
        }
    }
}
