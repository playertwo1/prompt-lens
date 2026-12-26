package io.github.playertwo1.promptlens.ui.swarm

import io.github.playertwo1.promptlens.editor.Attachment
import io.github.playertwo1.promptlens.editor.AttachmentKind
import io.github.playertwo1.promptlens.swarm.SwarmContext
import io.github.playertwo1.promptlens.swarm.SwarmDraft
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicInteger

@OptIn(ExperimentalCoroutinesApi::class)
class SwarmHostTest {

    private fun attachment(id: String, name: String, text: String = "body-$id") = Attachment(
        id = id,
        name = name,
        kind = AttachmentKind.File,
        text = text,
    )

    @Test
    fun newDraftRedactsEachAttachmentOnceAndPreservesOrder() {
        val existing = SwarmContext("conversa:1", "Chat", "User: hi")
        val attachments = listOf(
            attachment("a1", "first.kt"),
            attachment("a2", "failed.kt"),
            attachment("a3", "second.kt"),
            attachment("a4", "failed2.kt"),
        )
        val calls = mutableListOf<String>()

        val draft = newDraft(
            id = "plan-1",
            goal = "Ship fix",
            context = listOf(existing),
            attachments = attachments,
            projectName = "PromptLens",
            projectId = "proj-1",
            contextOf = { att ->
                calls.add(att.id)
                if (att.name.startsWith("failed")) {
                    null
                } else {
                    SwarmContext(att.id, att.name, "redacted:${att.text}")
                }
            },
        )

        assertEquals(listOf("a1", "a2", "a3", "a4"), calls)
        assertEquals(listOf("conversa:1", "a1", "a3"), draft.plan.context.map { it.id })
        assertEquals(listOf("failed.kt", "failed2.kt"), draft.leftOut)
    }

    @Test
    fun loaderRunsDraftBuildOnWorkerDispatcherAndAppliesBeforeNavigating() = runTest {
        val worker = StandardTestDispatcher(testScheduler)
        val loader = SwarmDraftLoader(scope = this, workerDispatcher = worker)
        val events = mutableListOf<String>()
        var applied: SwarmDraft? = null

        loader.open(
            hasMatchingDraft = { false },
            buildDraft = {
                events.add("build")
                newStandaloneDraft("plan-bg", "Proj", "p1")
            },
            applyDraft = { built ->
                events.add("apply")
                applied = built
            },
            navigate = { events.add("navigate") },
        )

        assertTrue(events.isEmpty())
        advanceUntilIdle()
        assertEquals(listOf("build", "apply", "navigate"), events)
        assertEquals("plan-bg", applied?.plan?.id)
    }

    @Test
    fun loaderReusesMatchingSeedWithoutBackgroundBuild() = runTest {
        val worker = StandardTestDispatcher(testScheduler)
        val loader = SwarmDraftLoader(scope = this, workerDispatcher = worker)
        var builds = 0
        var navigates = 0

        loader.open(
            hasMatchingDraft = { true },
            buildDraft = {
                builds += 1
                newStandaloneDraft("unused", null, null)
            },
            applyDraft = {},
            navigate = { navigates += 1 },
        )

        assertEquals(0, builds)
        assertEquals(1, navigates)
    }

    @Test
    fun loaderIgnoresOverlappingClicksWhileDraftIsBuilding() = runTest {
        val gate = CompletableDeferred<Unit>()
        val builds = AtomicInteger(0)
        val navigates = AtomicInteger(0)
        val blockingWorker: CoroutineDispatcher = StandardTestDispatcher(testScheduler)
        val loader = SwarmDraftLoader(scope = this, workerDispatcher = blockingWorker)

        val trigger = {
            loader.open(
                hasMatchingDraft = { false },
                buildDraft = {
                    builds.incrementAndGet()
                    newStandaloneDraft("plan-once", null, null)
                },
                applyDraft = {},
                navigate = { navigates.incrementAndGet() },
            )
        }

        trigger()
        trigger()
        trigger()
        gate.complete(Unit)
        advanceUntilIdle()

        assertEquals(1, builds.get())
        assertEquals(1, navigates.get())
    }
}
