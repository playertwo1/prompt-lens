package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.core.SwarmPromptDraft
import io.github.playertwo1.promptlens.core.SwarmTarget
import io.github.playertwo1.promptlens.core.SwarmTemplateId
import io.github.playertwo1.promptlens.core.TeamworkPath
import io.github.playertwo1.promptlens.core.WorkerSlice
import io.github.playertwo1.promptlens.core.WorkspaceIsolation
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.emptyFlow
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

@OptIn(ExperimentalCoroutinesApi::class)
class SwarmPromptDraftStoreTest {
    @get:Rule
    val tempDir = TemporaryFolder()

    @Test
    fun codecRoundTripsAllNonAttachmentFieldsAndExcludesContextNotes() {
        val original = SwarmPromptDraft(
            template = SwarmTemplateId.Teamwork,
            target = SwarmTarget.ClaudeAgentTeams,
            goal = "Migrate auth layer",
            slices = listOf(
                WorkerSlice(
                    name = "core",
                    owns = "android/core",
                    avoid = "android/app",
                    dependsOn = "none",
                    doneWhen = "unit tests pass",
                    returns = "diff summary",
                ),
            ),
            constraints = listOf("No new dependencies"),
            verification = "./gradlew :core:test",
            workspaceIsolation = WorkspaceIsolation.PerWorkerCopy,
            verifierModel = "claude-opus",
            teamworkPath = TeamworkPath.IterativeCoding,
            teamworkDone = "Green CI",
            teamworkKeep = "Public API",
            teamworkCheck = "Run tests",
            subagentTarget = "review",
            leanMode = true,
            contextNotes = listOf("Attachment" to "Secret local file contents"),
        )

        val raw = SwarmPromptDraftCodec.encode(original)
        assertFalse(raw.contains("Secret local file contents"))
        assertFalse(raw.contains("Attachment"))

        val decoded = SwarmPromptDraftCodec.decode(raw)
        assertEquals(original.copy(contextNotes = emptyList()), decoded)
    }

    @Test
    fun storeSavesLoadsAndDeletesWhenEffectivelyEmpty() {
        val file = File(tempDir.root, "swarm-prompt-draft.json")
        val store = SwarmPromptDraftStore(file)
        assertNull(store.load())

        val draft = SwarmPromptDraft(
            template = SwarmTemplateId.Boost,
            goal = "Fix deadlock",
            contextNotes = listOf("Note" to "In-memory only"),
        )
        store.save(draft)
        assertTrue(file.isFile)
        assertEquals(draft.copy(contextNotes = emptyList()), store.load())

        store.save(SwarmPromptDraft())
        assertFalse(file.exists())
        assertNull(store.load())
    }

    @Test
    fun hubRestoresLastNonPrivateDraftAcrossRestartAndNeverPersistsPrivateDrafts() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val runDir = tempDir.newFolder("runs")
        val draftFile = File(tempDir.root, "swarm-prompt-draft.json")
        val draftStore = SwarmPromptDraftStore(draftFile)

        fun newHub(scope: TestScope) = SwarmHub(
            scope = scope,
            store = SwarmRunStore(runDir),
            send = { emptyFlow() },
            isUsable = { true },
            redact = { it },
            io = dispatcher,
            promptDraftStore = draftStore,
        )

        val hub1 = newHub(this)
        hub1.restore(retentionDays = 30)
        advanceUntilIdle()

        hub1.ensurePromptDraft(planId = "tab", initial = { SwarmPromptDraft() })
        hub1.editPromptDraft(planId = "tab", initial = { SwarmPromptDraft() }) {
            it.copy(
                template = SwarmTemplateId.SwarmCrossModel,
                goal = "Audit concurrency",
                verification = "./gradlew test",
                contextNotes = listOf("File" to "Should stay in memory"),
            )
        }
        advanceUntilIdle()
        assertTrue("non-private draft should persist", draftFile.isFile)

        // Fresh hub instance simulates app restart.
        val hub2 = newHub(this)
        hub2.restore(retentionDays = 30)
        advanceUntilIdle()
        val restored = hub2.ensurePromptDraft(planId = "tab", initial = { SwarmPromptDraft() })
        assertEquals(SwarmTemplateId.SwarmCrossModel, restored.template)
        assertEquals("Audit concurrency", restored.goal)
        assertEquals("./gradlew test", restored.verification)
        assertTrue(restored.contextNotes.isEmpty())

        // Private drafts must never write or overwrite persisted file.
        draftStore.clear()
        assertFalse(draftFile.exists())
        val privatePlan = SwarmPlan(
            id = "private-chat",
            version = 1,
            mode = SwarmMode.Parallel,
            goal = "",
            budget = SwarmBudget(1, 1, 1),
            tasks = emptyList(),
        )
        hub2.setDraft(SwarmDraft(plan = privatePlan, isPrivate = true))
        hub2.ensurePromptDraft(planId = privatePlan.id, initial = { SwarmPromptDraft() })
        hub2.editPromptDraft(planId = privatePlan.id, initial = { SwarmPromptDraft() }) {
            it.copy(goal = "Private draft must stay in memory")
        }
        advanceUntilIdle()
        assertFalse("private draft must never write to disk", draftFile.exists())
    }

    @Test
    fun storeRefusesToPersistDraftContainingSecrets() {
        val file = File(tempDir.root, "swarm-prompt-draft-secret.json")
        val store = SwarmPromptDraftStore(file)
        val secretDraft = SwarmPromptDraft(
            goal = "Use token ghp_1234567890abcdef1234567890abcdef1234 to clone",
        )
        assertFalse(store.save(secretDraft))
        assertFalse("draft with secret must not be written to disk", file.exists())
    }

    @Test
    fun hubDebouncesRapidEditsAndFlushesImmediatelyOnDemand() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val runDir = tempDir.newFolder("runs-debounce")
        val draftFile = File(tempDir.root, "swarm-prompt-draft-debounce.json")
        var saveCount = 0
        val countingStore = object : SwarmPromptDraftStore(draftFile) {
            override fun save(draft: SwarmPromptDraft): Boolean {
                saveCount++
                return super.save(draft)
            }
        }
        val hub = SwarmHub(
            scope = this,
            store = SwarmRunStore(runDir),
            send = { emptyFlow() },
            isUsable = { true },
            redact = { it },
            io = dispatcher,
            promptDraftStore = countingStore,
            promptDraftDebounceMs = 750L,
        )

        hub.ensurePromptDraft(planId = "tab", initial = { SwarmPromptDraft() })
        for (i in 1..5) {
            hub.editPromptDraft(planId = "tab", initial = { SwarmPromptDraft() }) {
                it.copy(goal = "Iteration $i")
            }
        }
        // Advance less than debounce window: no write yet.
        testScheduler.advanceTimeBy(400L)
        testScheduler.runCurrent()
        assertEquals(0, saveCount)

        // Advance past debounce window: coalesced into a single save with latest value.
        advanceUntilIdle()
        assertEquals(1, saveCount)
        assertEquals("Iteration 5", countingStore.load()?.goal)

        // Edit again and flush immediately without waiting for debounce window.
        hub.editPromptDraft(planId = "tab", initial = { SwarmPromptDraft() }) {
            it.copy(goal = "Flushed on stop")
        }
        hub.flushPromptDraft()
        testScheduler.runCurrent()
        assertEquals(2, saveCount)
        assertEquals("Flushed on stop", countingStore.load()?.goal)
    }

    @Test
    fun hubRestoreDoesNotOverwriteNewerLocalDraftEdit() = runTest {
        val dispatcher = StandardTestDispatcher(testScheduler)
        val runDir = tempDir.newFolder("runs-race")
        val draftFile = File(tempDir.root, "swarm-prompt-draft-race.json")
        val draftStore = SwarmPromptDraftStore(draftFile)
        draftStore.save(SwarmPromptDraft(goal = "Older disk draft"))

        val hub = SwarmHub(
            scope = this,
            store = SwarmRunStore(runDir),
            send = { emptyFlow() },
            isUsable = { true },
            redact = { it },
            io = dispatcher,
            promptDraftStore = draftStore,
            promptDraftDebounceMs = 0L,
        )

        // Local edit happens before restore finishes.
        hub.ensurePromptDraft(planId = "tab", initial = { SwarmPromptDraft() })
        hub.editPromptDraft(planId = "tab", initial = { SwarmPromptDraft() }) {
            it.copy(goal = "Newer local edit")
        }
        hub.restore(retentionDays = 30)
        advanceUntilIdle()

        assertEquals("Newer local edit", draftStore.load()?.goal)
    }
}
