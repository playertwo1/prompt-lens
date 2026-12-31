package io.github.playertwo1.promptlens.overlay

import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Transições de lifecycle do [OverlayComposeOwner], idempotência e limpeza no [OverlayComposeOwner.destroy]. */
class OverlayComposeOwnerTest {

    @Test
    fun startsCreatedWithRestoredSavedState() {
        val owner = newOwner()
        assertEquals(Lifecycle.State.CREATED, owner.lifecycle.currentState)
        assertTrue(owner.savedStateRegistry.isRestored)
    }

    @Test
    fun resumePauseStopAndResumeAgainDispatchExpectedEvents() {
        val owner = newOwner()
        val events = recordEvents(owner)
        events.clear()

        owner.resume()
        assertEquals(Lifecycle.State.RESUMED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_START, Lifecycle.Event.ON_RESUME), events)

        events.clear()
        owner.pause()
        assertEquals(Lifecycle.State.STARTED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_PAUSE), events)

        events.clear()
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
    fun repeatedTransitionsAreIdempotent() {
        val owner = newOwner()
        val events = recordEvents(owner)
        events.clear()

        owner.stop()
        assertEquals(Lifecycle.State.CREATED, owner.lifecycle.currentState)
        assertTrue(events.isEmpty())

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
    }

    @Test
    fun pauseFromCreatedDoesNotAdvanceToStarted() {
        val owner = newOwner()
        val events = recordEvents(owner)
        events.clear()

        owner.pause()

        assertEquals(Lifecycle.State.CREATED, owner.lifecycle.currentState)
        assertTrue(events.isEmpty())
    }

    @Test
    fun destroyFromCreatedSkipsStartPauseAndStopAndClearsViewModelStore() {
        val owner = newOwner()
        val vm = createViewModel(owner)
        val events = recordEvents(owner)
        events.clear()

        owner.destroy()

        assertEquals(Lifecycle.State.DESTROYED, owner.lifecycle.currentState)
        assertEquals(listOf(Lifecycle.Event.ON_DESTROY), events)
        assertTrue(vm.cleared)
    }

    @Test
    fun destroyFromResumedDispatchesTeardownAndClearsViewModelStore() {
        val owner = newOwner()
        val vm = createViewModel(owner)
        owner.resume()
        val events = recordEvents(owner)
        events.clear()
        assertFalse(vm.cleared)

        owner.destroy()

        assertEquals(Lifecycle.State.DESTROYED, owner.lifecycle.currentState)
        assertEquals(
            listOf(Lifecycle.Event.ON_PAUSE, Lifecycle.Event.ON_STOP, Lifecycle.Event.ON_DESTROY),
            events,
        )
        assertTrue(vm.cleared)
    }

    @Test
    fun postDestroyCallsAreNoOps() {
        val owner = newOwner()
        owner.resume()
        owner.destroy()
        val events = recordEvents(owner)
        events.clear()

        owner.resume()
        owner.pause()
        owner.stop()
        owner.destroy()

        assertEquals(Lifecycle.State.DESTROYED, owner.lifecycle.currentState)
        assertTrue(events.isEmpty())
    }

    private fun newOwner(): OverlayComposeOwner = OverlayComposeOwner(LifecycleRegistry::createUnsafe)

    private fun recordEvents(owner: OverlayComposeOwner): MutableList<Lifecycle.Event> {
        val events = mutableListOf<Lifecycle.Event>()
        owner.lifecycle.addObserver(LifecycleEventObserver { _, event -> events += event })
        return events
    }

    private fun createViewModel(owner: OverlayComposeOwner): RecordingViewModel = ViewModelProvider(
        owner,
        object : ViewModelProvider.Factory {
            @Suppress("UNCHECKED_CAST")
            override fun <T : ViewModel> create(modelClass: Class<T>): T = RecordingViewModel() as T
        },
    )[RecordingViewModel::class.java]

    private class RecordingViewModel : ViewModel() {
        var cleared = false
            private set

        override fun onCleared() {
            cleared = true
        }
    }
}
