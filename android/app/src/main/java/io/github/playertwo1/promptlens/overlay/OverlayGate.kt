package io.github.playertwo1.promptlens.overlay

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Indica se o MainActivity está visível (iniciada e em primeiro plano, inclusive em tela dividida ou com
 * diálogo de permissão por cima). Enquanto estiver, o balão fica oculto para não haver dois editores
 * ativos. Atualizado por MainActivity em onStart e onStop.
 */
object OverlayGate {
    data class ActivePicker(
        val taskId: Int,
        val sessionId: String,
        val deleteIfEmptyOnCancel: Boolean,
        val importInFlight: Boolean = false,
    )

    private val visible = MutableStateFlow(false)
    val appVisible: StateFlow<Boolean> = visible.asStateFlow()

    private val picker = MutableStateFlow(false)

    /** Verdadeiro enquanto o seletor de documentos do balão está aberto. Independente de [appVisible]. */
    val pickerVisible: StateFlow<Boolean> = picker.asStateFlow()

    private val activePickerLock = Any()
    private var activePickerState: ActivePicker? = null

    fun setAppVisible(value: Boolean) {
        visible.value = value
    }

    fun setPickerVisible(value: Boolean) {
        picker.value = value
        if (!value) {
            synchronized(activePickerLock) { activePickerState = null }
        }
    }

    fun markPickerOpened(taskId: Int, sessionId: String, deleteIfEmptyOnCancel: Boolean) {
        synchronized(activePickerLock) {
            activePickerState = ActivePicker(
                taskId = taskId,
                sessionId = sessionId,
                deleteIfEmptyOnCancel = deleteIfEmptyOnCancel,
                importInFlight = false,
            )
        }
        picker.value = true
    }

    fun markPickerImportStarted(taskId: Int) {
        synchronized(activePickerLock) {
            val current = activePickerState
            if (current != null && current.taskId == taskId) {
                activePickerState = current.copy(importInFlight = true)
            }
        }
    }

    fun currentActivePicker(): ActivePicker? = synchronized(activePickerLock) { activePickerState }
}
