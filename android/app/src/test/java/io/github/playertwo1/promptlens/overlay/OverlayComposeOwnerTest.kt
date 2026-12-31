package io.github.playertwo1.promptlens.overlay

import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.LifecycleRegistry
import org.junit.Assert.assertEquals
import org.junit.Test

class OverlayComposeOwnerTest {
    private fun newOwner(): OverlayComposeOwner = OverlayComposeOwner { owner ->
        LifecycleRegistry.createUnsafe(owner)
    }

    @Test
    fun initStartsInCreatedState() {
        val owner = newOwner()
        assertEquals(Lifecycle.State.CREATED, owner.lifecycle.currentState)
    }

    @Test
    fun resumePauseStopAndResumeAgainAreIdempotent() {
        val owner = newOwner()
        val events = mutableListOf<Lifecycle.Event>()
        owner.lifecycle.addObserver(LifecycleEventObserver { _, event -> events += event })
        events.clear()

        owner.resume()
        owner.resume()
        assertEquals(Lifecycle.State.RESUMED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_START, Lifecycle.Event.ON_RESUME), events)

        events.clear()
        owner.pause()
        owner.pause()
        assertEquals(Lifecycle.State.STARTED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_PAUSE), events)

        events.clear()
        owner.stop()
        owner.stop()
        assertEquals(Lifecycle.State.CREATED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_STOP), events)

        events.clear()
        owner.resume()
        assertEquals(Lifecycle.State.RESUMED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_START, Lifecycle.Event.ON_RESUME), events)

        events.clear()
        owner.stop()
        assertEquals(Lifecycle.State.CREATED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_PAUSE, Lifecycle.Event.ON_STOP), events)
    }

    @Test
    fun destroyFromCreatedDoesNotDispatchStartOrResume() {
        val owner = newOwner()
        val events = mutableListOf<Lifecycle.Event>()
        owner.lifecycle.addObserver(LifecycleEventObserver { _, event -> events += event })
        events.clear()

        owner.destroy()
        assertEquals(Lifecycle.State.DESTROYED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_DESTROY), events)
    }

    @Test
    fun postDestroyCallsAreNoOps() {
        val owner = newOwner()
        owner.resume()
        owner.destroy()
        assertEquals(Lifecycle.State.DESTROYED, owner.lifecycle.currentState)

        val events = mutableListOf<Lifecycle.Event>()
        owner.lifecycle.addObserver(LifecycleEventObserver { _, event -> events += event })
        events.clear()

        owner.resume()
        owner.pause()
        owner.stop()
        owner.destroy()
        assertEquals(Lifecycle.State.DESTROYED, owner.lifecycle.currentState)
        assertEquals(emptyList<Lifecycle.Event>(), events)
    }
}
