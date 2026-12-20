package io.github.playertwo1.promptlens.swarm

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

data class SwarmPanelState(
    val planId: String = "",
    val goal: String = "",
    val slices: List<SwarmSlice> = emptyList(),
    val isPaused: Boolean = false,
    val isCancelled: Boolean = false,
    val activeCount: Int = 0,
    val completedCount: Int = 0,
    val needsAttentionCount: Int = 0,
)

class SwarmControlCoordinator(
    private val scheduler: SwarmScheduler,
) {
    private val _state = MutableStateFlow(SwarmPanelState())
    val state: StateFlow<SwarmPanelState> = _state.asStateFlow()

    fun loadPlan(plan: SwarmPlan): SwarmPlanValidationResult {
        val result = scheduler.loadPlan(plan)
        if (result is SwarmPlanValidationResult.Valid) {
            _state.value = SwarmPanelState(
                planId = plan.id,
                goal = plan.goal,
                slices = scheduler.slices.value,
                isPaused = false,
                isCancelled = false,
            )
            syncFromScheduler()
        }
        return result
    }

    fun syncFromScheduler() {
        val currentSlices = scheduler.slices.value
        _state.value = _state.value.copy(
            slices = currentSlices,
            activeCount = currentSlices.count { it.state == SwarmSliceState.RUNNING },
            completedCount = currentSlices.count { it.state == SwarmSliceState.COMPLETED },
            needsAttentionCount = currentSlices.count {
                it.state == SwarmSliceState.AWAITING_AUTHORIZATION ||
                    it.state == SwarmSliceState.FAILED ||
                    it.state == SwarmSliceState.UNCERTAIN
            },
        )
    }

    fun pause() {
        scheduler.pause()
        _state.value = _state.value.copy(isPaused = true)
        syncFromScheduler()
    }

    fun resume() {
        scheduler.resume()
        _state.value = _state.value.copy(isPaused = false)
        syncFromScheduler()
    }

    fun cancelSlice(sliceId: String) {
        scheduler.cancelSlice(sliceId)
        syncFromScheduler()
    }

    fun cancelAll() {
        scheduler.cancelAll()
        _state.value = _state.value.copy(isCancelled = true, isPaused = false)
        syncFromScheduler()
    }
}
