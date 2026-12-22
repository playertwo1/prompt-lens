package io.github.playertwo1.promptlens.project

import java.util.concurrent.CopyOnWriteArrayList
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ProjectRepositoryTest {

    private class MemoryStateStorage(
        private var current: ProjectRepositoryState = ProjectRepositoryState(),
    ) : ProjectStateStorage {
        val savedStates = CopyOnWriteArrayList<ProjectRepositoryState>()
        val saveThreads = CopyOnWriteArrayList<String>()

        override fun load(): ProjectRepositoryState = current

        override fun save(state: ProjectRepositoryState) {
            current = state
            savedStates.add(state)
            saveThreads.add(Thread.currentThread().name)
        }
    }

    private class RecordingDispatcher(
        private val delegate: CoroutineDispatcher,
    ) : CoroutineDispatcher() {
        var dispatchCount: Int = 0
            private set

        override fun dispatch(context: CoroutineContext, block: Runnable) {
            dispatchCount++
            delegate.dispatch(context, block)
        }
    }

    private open class FakeBackend(
        override val projectId: String,
        var accessible: Boolean = true,
        private val onAccessibilityCheck: (String) -> Unit = {},
    ) : ProjectTreeBackend {
        var accessibilityChecks: Int = 0
            private set

        override val isTreeAccessible: Boolean
            get() {
                accessibilityChecks++
                onAccessibilityCheck(projectId)
                return accessible
            }

        override fun list(relativePath: String): List<ProjectEntry> = emptyList()
        override fun readBytes(relativePath: String, maxBytes: Int): ByteArray = ByteArray(0)
        override fun isWritable(relativePath: String): Boolean = true
        override fun createFolder(parentRelativePath: String, name: String): ProjectEntry =
            ProjectEntry(name, name, true, 0L, true)
        override fun createFile(parentRelativePath: String, name: String, content: ByteArray): ProjectEntry =
            ProjectEntry(name, name, false, content.size.toLong(), true)
        override fun writeFile(relativePath: String, content: ByteArray) = Unit
    }

    private class FakeRootProbingBackend(
        projectId: String,
        accessible: Boolean = true,
        var probedDisplayName: String? = null,
        private val onProbe: (String) -> Unit = {},
        onAccessibilityCheck: (String) -> Unit = {},
    ) : FakeBackend(projectId, accessible, onAccessibilityCheck), RootProbingBackend {
        var probeCalls: Int = 0
            private set

        override fun probeRoot(): RootProbeResult {
            probeCalls++
            onProbe(projectId)
            return RootProbeResult(accessible = accessible, displayName = probedDisplayName)
        }
    }

    private fun TestScope.newRepository(
        ioDispatcher: CoroutineDispatcher = StandardTestDispatcher(testScheduler),
        storage: ProjectStateStorage = MemoryStateStorage(),
        backendFactory: (String) -> ProjectTreeBackend,
        takePermissions: (String) -> Unit = {},
        releasePermissions: (String) -> Unit = {},
        resolveDisplayName: (String) -> String = { it.substringAfterLast(':').ifBlank { "Projeto" } },
        fallbackDisplayName: (String) -> String = { it.substringAfterLast(':').ifBlank { "Projeto" } },
        clock: () -> Long = { 1_000L },
    ): ProjectRepository = ProjectRepository(
        scope = this,
        ioDispatcher = ioDispatcher,
        stateStorage = storage,
        backupStorage = InMemoryProjectBackupStorage(),
        backendFactory = backendFactory,
        takePersistentPermissions = takePermissions,
        releasePersistentPermissions = releasePermissions,
        resolveDisplayName = resolveDisplayName,
        fallbackDisplayName = fallbackDisplayName,
        clock = clock,
    )

    @Test
    fun `openProject offloads SAF IPC and persistence to ioDispatcher and returns immediately`() = runTest {
        val io = RecordingDispatcher(StandardTestDispatcher(testScheduler))
        val storage = MemoryStateStorage()
        val permissionsTaken = mutableListOf<String>()
        val backend = FakeRootProbingBackend(
            projectId = "content://provider/tree/primary:MeuProjeto",
            accessible = true,
            probedDisplayName = "MeuProjeto",
        )
        val repo = newRepository(
            ioDispatcher = io,
            storage = storage,
            backendFactory = { backend },
            takePermissions = { permissionsTaken.add(it) },
        )

        repo.openProjectUri("content://provider/tree/primary:MeuProjeto")

        // Caller thread returns immediately before any SAF IPC or persistence executes.
        assertTrue(permissionsTaken.isEmpty())
        assertEquals(0, backend.probeCalls)
        assertEquals(0, storage.savedStates.size)
        assertNull(repo.state.value.activeProject)
        assertEquals(1, io.dispatchCount)

        advanceUntilIdle()

        assertEquals(listOf("content://provider/tree/primary:MeuProjeto"), permissionsTaken)
        assertEquals(1, backend.probeCalls)
        assertEquals(0, backend.accessibilityChecks)
        assertEquals("MeuProjeto", repo.state.value.activeProject?.name)
        assertTrue(repo.state.value.activeProject?.accessible == true)
        assertNotNull(repo.activeStore())
        assertEquals(1, storage.savedStates.size)
    }

    @Test
    fun `openProject merges root query into single probeRoot call with fallbacks`() = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val resolveCalls = mutableListOf<String>()
        val backends = mapOf(
            "content://p/tree/primary:Alpha" to FakeRootProbingBackend(
                projectId = "content://p/tree/primary:Alpha",
                accessible = true,
                probedDisplayName = "Alpha Probed",
            ),
            "content://p/tree/primary:Beta" to FakeRootProbingBackend(
                projectId = "content://p/tree/primary:Beta",
                accessible = true,
                probedDisplayName = "   ",
            ),
            "content://p/tree/primary:Gamma" to FakeRootProbingBackend(
                projectId = "content://p/tree/primary:Gamma",
                accessible = false,
                probedDisplayName = null,
            ),
        )
        val repo = newRepository(
            ioDispatcher = io,
            backendFactory = { uri -> backends.getValue(uri) },
            resolveDisplayName = { uri ->
                resolveCalls.add(uri)
                "ShouldNotBeCalled"
            },
            fallbackDisplayName = { uri -> uri.substringAfterLast(':').ifBlank { "Projeto" } },
        )

        repo.openProjectUri("content://p/tree/primary:Alpha")
        advanceUntilIdle()
        assertEquals("Alpha Probed", repo.state.value.activeProject?.name)
        assertEquals(1, backends.getValue("content://p/tree/primary:Alpha").probeCalls)
        assertEquals(0, backends.getValue("content://p/tree/primary:Alpha").accessibilityChecks)

        // Blank probed displayName falls back to docId/Projeto without a second root query.
        repo.openProjectUri("content://p/tree/primary:Beta")
        advanceUntilIdle()
        assertEquals("Beta", repo.state.value.activeProject?.name)
        assertEquals(1, backends.getValue("content://p/tree/primary:Beta").probeCalls)
        assertEquals(0, backends.getValue("content://p/tree/primary:Beta").accessibilityChecks)

        // Explicit displayName wins and inaccessible folder sets warning and null activeStore.
        repo.openProjectUri("content://p/tree/primary:Gamma", displayName = "CustomGamma")
        advanceUntilIdle()
        assertEquals("CustomGamma", repo.state.value.activeProject?.name)
        assertFalse(repo.state.value.activeProject?.accessible == true)
        assertEquals("Acesso à pasta CustomGamma indisponível.", repo.state.value.accessRevokedWarning)
        assertNull(repo.activeStore())
        assertEquals(1, backends.getValue("content://p/tree/primary:Gamma").probeCalls)
        assertTrue(resolveCalls.isEmpty())
    }

    @Test
    fun `openProject falls back cleanly for custom non-SAF ProjectTreeBackend`() = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val customBackend = FakeBackend(projectId = "fake://custom", accessible = true)
        val repo = newRepository(
            ioDispatcher = io,
            backendFactory = { customBackend },
            resolveDisplayName = { "ResolvedCustom" },
        )

        repo.openProjectUri("fake://custom")
        advanceUntilIdle()

        assertEquals(1, customBackend.accessibilityChecks)
        assertEquals("ResolvedCustom", repo.state.value.activeProject?.name)
        assertNotNull(repo.activeStore())
    }

    @Test
    fun `rapid open then clear then resume runs in order and skips stale resume check`() = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val events = mutableListOf<String>()
        val backend = FakeRootProbingBackend(
            projectId = "content://p/tree/primary:One",
            accessible = true,
            probedDisplayName = "One",
            onProbe = { events.add("probe:$it") },
            onAccessibilityCheck = { events.add("check:$it") },
        )
        val repo = newRepository(
            ioDispatcher = io,
            backendFactory = { backend },
            takePermissions = { events.add("take:$it") },
        )

        repo.openProjectUri("content://p/tree/primary:One")
        repo.clearActiveProject()
        repo.verifyAccessOnResume()
        advanceUntilIdle()

        assertNull(repo.state.value.activeProject)
        assertNull(repo.activeStore())
        assertEquals(0, backend.accessibilityChecks)
        assertEquals(
            listOf("take:content://p/tree/primary:One", "probe:content://p/tree/primary:One"),
            events,
        )
    }

    @Test
    fun `rapid open A then open B then resume checks only project B`() = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val events = mutableListOf<String>()
        val backendA = FakeRootProbingBackend(
            projectId = "uri:A",
            accessible = true,
            probedDisplayName = "ProjA",
            onProbe = { events.add("probe:A") },
            onAccessibilityCheck = { events.add("check:A") },
        )
        val backendB = FakeRootProbingBackend(
            projectId = "uri:B",
            accessible = true,
            probedDisplayName = "ProjB",
            onProbe = { events.add("probe:B") },
            onAccessibilityCheck = { events.add("check:B") },
        )
        val repo = newRepository(
            ioDispatcher = io,
            backendFactory = { if (it == "uri:A") backendA else backendB },
        )

        repo.openProjectUri("uri:A")
        repo.openProjectUri("uri:B")
        repo.verifyAccessOnResume()
        advanceUntilIdle()

        assertEquals("uri:B", repo.state.value.activeProject?.id)
        assertEquals(0, backendA.accessibilityChecks)
        assertEquals(1, backendB.accessibilityChecks)
        assertEquals(listOf("probe:A", "probe:B", "check:B"), events)
    }

    @Test
    fun `forgetProject followed by selectRecentProject does not resurrect forgotten project`() = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val released = mutableListOf<String>()
        val backend = FakeRootProbingBackend(
            projectId = "uri:A",
            accessible = true,
            probedDisplayName = "ProjA",
        )
        val repo = newRepository(
            ioDispatcher = io,
            backendFactory = { backend },
            releasePermissions = { released.add(it) },
        )

        repo.openProjectUri("uri:A")
        repo.forgetProject("uri:A")
        repo.selectRecentProject("uri:A")
        advanceUntilIdle()

        assertEquals(listOf("uri:A"), released)
        assertNull(repo.state.value.activeProject)
        assertTrue(repo.state.value.recentProjects.isEmpty())
        assertNull(repo.activeStore())
    }

    @Test
    fun `verifyAccessOnResume updates warning on revoke and clears on restore`() = runTest {
        val io = StandardTestDispatcher(testScheduler)
        val backend = FakeRootProbingBackend(
            projectId = "uri:A",
            accessible = true,
            probedDisplayName = "Atlas",
        )
        val repo = newRepository(
            ioDispatcher = io,
            backendFactory = { backend },
        )

        repo.openProjectUri("uri:A")
        advanceUntilIdle()
        assertNotNull(repo.activeStore())

        backend.accessible = false
        repo.verifyAccessOnResume()
        advanceUntilIdle()

        assertNull(repo.activeStore())
        assertFalse(repo.state.value.activeProject?.accessible == true)
        assertEquals("Acesso à pasta Atlas foi revogado.", repo.state.value.accessRevokedWarning)

        backend.accessible = true
        repo.verifyAccessOnResume()
        advanceUntilIdle()

        assertNotNull(repo.activeStore())
        assertTrue(repo.state.value.activeProject?.accessible == true)
        assertNull(repo.state.value.accessRevokedWarning)
    }

    @Test
    fun `recent projects stay capped at 8`() = runTest {
        val io = StandardTestDispatcher(testScheduler)
        var now = 0L
        val repo = newRepository(
            ioDispatcher = io,
            backendFactory = { uri ->
                FakeRootProbingBackend(projectId = uri, accessible = true, probedDisplayName = uri)
            },
            clock = { ++now },
        )

        for (i in 1..10) {
            repo.openProjectUri("uri:$i")
        }
        advanceUntilIdle()

        assertEquals(8, repo.state.value.recentProjects.size)
        assertEquals("uri:10", repo.state.value.recentProjects.first().id)
        assertEquals("uri:3", repo.state.value.recentProjects.last().id)
    }
}
