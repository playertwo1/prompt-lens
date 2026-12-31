package io.github.playertwo1.promptlens.overlay

import androidx.activity.OnBackPressedDispatcher
import androidx.activity.OnBackPressedDispatcherOwner
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner

/**
 * Donos de lifecycle, saved state, ViewModelStore e Voltar para o ComposeView da janela.
 * Um Service não tem Activity: estes objetos são criados aqui e destruídos junto com a janela.
 */
class OverlayComposeOwner internal constructor(
    registryFactory: (LifecycleOwner) -> LifecycleRegistry,
) : LifecycleOwner,
    SavedStateRegistryOwner,
    ViewModelStoreOwner,
    OnBackPressedDispatcherOwner {
    constructor() : this(::LifecycleRegistry)

    private val lifecycleRegistry = registryFactory(this)
    private val savedStateController = SavedStateRegistryController.create(this)
    private val store = ViewModelStore()
    override val onBackPressedDispatcher = OnBackPressedDispatcher { }

    private var destroyed = false

    init {
        savedStateController.performAttach()
        savedStateController.performRestore(null)
        lifecycleRegistry.currentState = Lifecycle.State.CREATED
    }

    override val lifecycle: Lifecycle get() = lifecycleRegistry
    override val savedStateRegistry: SavedStateRegistry get() = savedStateController.savedStateRegistry
    override val viewModelStore: ViewModelStore get() = store

    /** Ativa a composição (RESUMED). Idempotente; ignorado após [destroy]. */
    fun resume() {
        if (destroyed) return
        lifecycleRegistry.currentState = Lifecycle.State.RESUMED
    }

    /** Pausa a composição para STARTED sem subir a partir de CREATED. Idempotente. */
    fun pause() {
        if (destroyed) return
        if (lifecycleRegistry.currentState.isAtLeast(Lifecycle.State.RESUMED)) {
            lifecycleRegistry.currentState = Lifecycle.State.STARTED
        }
    }

    /** Para a composição (CREATED), cancelando coletas e relógio de quadros sem destruir o estado. Idempotente. */
    fun stop() {
        if (destroyed) return
        if (lifecycleRegistry.currentState.isAtLeast(Lifecycle.State.STARTED)) {
            lifecycleRegistry.currentState = Lifecycle.State.CREATED
        }
    }

    /** Destrói: encerra observadores a partir do estado atual e limpa o ViewModelStore. Idempotente. */
    fun destroy() {
        if (destroyed) return
        destroyed = true
        lifecycleRegistry.currentState = Lifecycle.State.DESTROYED
        store.clear()
    }
}
