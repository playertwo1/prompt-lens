package io.github.playertwo1.promptlens.project

import android.content.ContentResolver
import android.database.CharArrayBuffer
import android.database.ContentObserver
import android.database.Cursor
import android.database.DataSetObserver
import android.net.Uri
import android.os.Bundle
import android.provider.DocumentsContract
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ProjectRepositoryTest {

    private class TrackingDispatcher(
        private val delegate: CoroutineDispatcher,
    ) : CoroutineDispatcher() {
        var dispatchCount: Int = 0
            private set
        private val onDispatcher = ThreadLocal.withInitial { false }

        val isCurrentThreadOnDispatcher: Boolean
            get() = onDispatcher.get() == true

        override fun dispatch(context: CoroutineContext, block: Runnable) {
            dispatchCount++
            delegate.dispatch(context) {
                val previous = onDispatcher.get()
                onDispatcher.set(true)
                try {
                    block.run()
                } finally {
                    onDispatcher.set(previous)
                }
            }
        }
    }

    private class InMemoryProjectPersistence(
        var current: ProjectRepositoryState = ProjectRepositoryState(),
    ) : ProjectStatePersistence {
        var saveCount: Int = 0
            private set

        override fun load(): ProjectRepositoryState = current

        override fun save(state: ProjectRepositoryState) {
            saveCount++
            current = state
        }
    }

    private class FakeProbingBackend(
        override val projectId: String,
        var accessible: Boolean = true,
        var probedDisplayName: String? = null,
        private val onProbe: () -> Unit = {},
        private val onAccessibleCheck: () -> Unit = {},
    ) : ProjectTreeBackend, RootProbingBackend {
        var probeCount: Int = 0
            private set
        var isTreeAccessibleCount: Int = 0
            private set

        override val isTreeAccessible: Boolean
            get() {
                isTreeAccessibleCount++
                onAccessibleCheck()
                return accessible
            }

        override fun probeRoot(): RootProbeResult {
            probeCount++
            onProbe()
            return RootProbeResult(accessible = accessible, displayName = probedDisplayName)
        }

        override fun list(relativePath: String): List<ProjectEntry> = emptyList()
        override fun readBytes(relativePath: String, maxBytes: Int): ByteArray = ByteArray(0)
        override fun isWritable(relativePath: String): Boolean = true
        override fun createFolder(parentRelativePath: String, name: String): ProjectEntry =
            throw UnsupportedOperationException()
        override fun createFile(parentRelativePath: String, name: String, content: ByteArray): ProjectEntry =
            throw UnsupportedOperationException()
        override fun writeFile(relativePath: String, content: ByteArray) =
            throw UnsupportedOperationException()
    }

    private class PlainCustomBackend(
        override val projectId: String,
        var accessible: Boolean = true,
    ) : ProjectTreeBackend {
        var isTreeAccessibleCount: Int = 0
            private set

        override val isTreeAccessible: Boolean
            get() {
                isTreeAccessibleCount++
                return accessible
            }

        override fun list(relativePath: String): List<ProjectEntry> = emptyList()
        override fun readBytes(relativePath: String, maxBytes: Int): ByteArray = ByteArray(0)
        override fun isWritable(relativePath: String): Boolean = true
        override fun createFolder(parentRelativePath: String, name: String): ProjectEntry =
            throw UnsupportedOperationException()
        override fun createFile(parentRelativePath: String, name: String, content: ByteArray): ProjectEntry =
            throw UnsupportedOperationException()
        override fun writeFile(relativePath: String, content: ByteArray) =
            throw UnsupportedOperationException()
    }

    private class SingleRowCursor(
        private val columns: Array<String>,
        private val row: Array<String?>?,
    ) : Cursor {
        private var pos = -1
        var closed: Boolean = false
            private set

        override fun getCount(): Int = if (row == null) 0 else 1
        override fun getPosition(): Int = pos
        override fun move(offset: Int): Boolean = moveToPosition(pos + offset)
        override fun moveToPosition(position: Int): Boolean {
            if (row == null || position != 0) return false
            pos = 0
            return true
        }
        override fun moveToFirst(): Boolean = moveToPosition(0)
        override fun moveToLast(): Boolean = moveToPosition(0)
        override fun moveToNext(): Boolean = moveToPosition(pos + 1)
        override fun moveToPrevious(): Boolean = false
        override fun isFirst(): Boolean = pos == 0
        override fun isLast(): Boolean = pos == 0
        override fun isBeforeFirst(): Boolean = pos < 0
        override fun isAfterLast(): Boolean = pos >= count
        override fun getColumnIndex(columnName: String?): Int = columns.indexOf(columnName)
        override fun getColumnIndexOrThrow(columnName: String?): Int {
            val idx = getColumnIndex(columnName)
            if (idx < 0) throw IllegalArgumentException("Missing column: $columnName")
            return idx
        }
        override fun getColumnName(columnIndex: Int): String = columns[columnIndex]
        override fun getColumnNames(): Array<String> = columns
        override fun getColumnCount(): Int = columns.size
        override fun getBlob(columnIndex: Int): ByteArray = throw UnsupportedOperationException()
        override fun getString(columnIndex: Int): String? = row?.get(columnIndex)
        override fun copyStringToBuffer(columnIndex: Int, buffer: CharArrayBuffer?) {}
        override fun getShort(columnIndex: Int): Short = 0
        override fun getInt(columnIndex: Int): Int = 0
        override fun getLong(columnIndex: Int): Long = 0L
        override fun getFloat(columnIndex: Int): Float = 0f
        override fun getDouble(columnIndex: Int): Double = 0.0
        override fun getType(columnIndex: Int): Int = if (isNull(columnIndex)) Cursor.FIELD_TYPE_NULL else Cursor.FIELD_TYPE_STRING
        override fun isNull(columnIndex: Int): Boolean = row?.get(columnIndex) == null
        @Deprecated("Deprecated in Java")
        override fun deactivate() {}
        @Deprecated("Deprecated in Java")
        override fun requery(): Boolean = false
        override fun close() { closed = true }
        override fun isClosed(): Boolean = closed
        override fun registerContentObserver(observer: ContentObserver?) {}
        override fun unregisterContentObserver(observer: ContentObserver?) {}
        override fun registerDataSetObserver(observer: DataSetObserver?) {}
        override fun unregisterDataSetObserver(observer: DataSetObserver?) {}
        override fun setNotificationUri(cr: ContentResolver?, uri: Uri?) {}
        override fun getNotificationUri(): Uri? = null
        override fun getWantsAllOnMoveCalls(): Boolean = false
        override fun setExtras(extras: Bundle?) {}
        override fun getExtras(): Bundle = Bundle.EMPTY
        override fun respond(extras: Bundle?): Bundle = Bundle.EMPTY
    }

    private fun TestScope.createRepo(
        ioDispatcher: CoroutineDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler)),
        persistence: InMemoryProjectPersistence = InMemoryProjectPersistence(),
        backends: MutableMap<String, ProjectTreeBackend> = linkedMapOf(),
        onTakePermissions: (String) -> Unit = {},
        onReleasePermissions: (String) -> Unit = {},
        fallbackName: (String) -> String = { uri ->
            uri.substringAfterLast(':').ifBlank { "Projeto" }
        },
        clock: () -> Long = { 1000L },
    ): ProjectRepository = ProjectRepository(
        scope = this,
        ioDispatcher = ioDispatcher,
        backupStorage = InMemoryProjectBackupStorage(),
        backendFactory = { uri ->
            backends.getOrPut(uri) {
                FakeProbingBackend(projectId = uri, accessible = true)
            }
        },
        persistence = persistence,
        takePersistentPermissions = onTakePermissions,
        releasePersistentPermissions = onReleasePermissions,
        fallbackDisplayName = fallbackName,
        clock = clock,
    )

    @Test
    fun `openProject returns immediately and offloads SAF IPC and persistence to ioDispatcher with single root query`() = runTest {
        val ioDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler))
        val persistence = InMemoryProjectPersistence()
        val ioFlags = CopyOnWriteArrayList<Boolean>()
        val uri = "content://tree/primary:Projetos/Atlas"
        val backend = FakeProbingBackend(
            projectId = uri,
            accessible = true,
            probedDisplayName = "Atlas",
            onProbe = { ioFlags.add(ioDispatcher.isCurrentThreadOnDispatcher) },
        )
        val backends = mutableMapOf<String, ProjectTreeBackend>(uri to backend)
        var takePermissionCalls = 0

        val repo = createRepo(
            ioDispatcher = ioDispatcher,
            persistence = persistence,
            backends = backends,
            onTakePermissions = {
                takePermissionCalls++
                ioFlags.add(ioDispatcher.isCurrentThreadOnDispatcher)
            },
        )

        repo.openProjectUri(uri)

        // Caller returns immediately before IO work runs.
        assertEquals(0, takePermissionCalls)
        assertEquals(0, backend.probeCount)
        assertEquals(0, persistence.saveCount)
        assertNull(repo.state.value.activeProject)

        advanceUntilIdle()

        assertEquals(1, takePermissionCalls)
        assertEquals(1, backend.probeCount)
        assertEquals(0, backend.isTreeAccessibleCount)
        assertEquals(1, persistence.saveCount)
        assertTrue(ioFlags.all { it })
        assertTrue(ioDispatcher.dispatchCount >= 1)

        val active = repo.state.value.activeProject
        assertNotNull(active)
        assertEquals("Atlas", active?.name)
        assertTrue(active?.accessible == true)
        assertNotNull(repo.activeStore())
    }

    @Test
    fun `openProject keeps displayName override and docId or Projeto fallbacks`() = runTest {
        val ioDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler))
        val uriExplicit = "content://tree/primary:raw-a"
        val uriFallbackDocId = "content://tree/primary:MeuRepo"
        val uriFallbackDefault = "content://tree/primary:"

        val backends = mutableMapOf<String, ProjectTreeBackend>(
            uriExplicit to FakeProbingBackend(uriExplicit, accessible = true, probedDisplayName = "IgnoredName"),
            uriFallbackDocId to FakeProbingBackend(uriFallbackDocId, accessible = true, probedDisplayName = "   "),
            uriFallbackDefault to FakeProbingBackend(uriFallbackDefault, accessible = false, probedDisplayName = null),
        )
        val repo = createRepo(ioDispatcher = ioDispatcher, backends = backends)

        repo.openProjectUri(uriExplicit, displayName = "NomeExplicito")
        advanceUntilIdle()
        assertEquals("NomeExplicito", repo.state.value.activeProject?.name)

        repo.openProjectUri(uriFallbackDocId)
        advanceUntilIdle()
        assertEquals("MeuRepo", repo.state.value.activeProject?.name)

        repo.openProjectUri(uriFallbackDefault)
        advanceUntilIdle()
        assertEquals("Projeto", repo.state.value.activeProject?.name)
        assertFalse(repo.state.value.activeProject!!.accessible)
        assertEquals("Acesso à pasta Projeto indisponível.", repo.state.value.accessRevokedWarning)
        assertNull(repo.activeStore())
    }

    @Test
    fun `custom ProjectTreeBackend fake falls back cleanly to store isAccessible and displayName`() = runTest {
        val ioDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler))
        val uri = "content://tree/primary:Custom"
        val customBackend = PlainCustomBackend(projectId = uri, accessible = true)
        val repo = createRepo(
            ioDispatcher = ioDispatcher,
            backends = mutableMapOf(uri to customBackend),
        )

        repo.openProjectUri(uri, displayName = "CustomProj")
        advanceUntilIdle()

        assertEquals(1, customBackend.isTreeAccessibleCount)
        assertEquals("CustomProj", repo.state.value.activeProject?.name)
        assertTrue(repo.state.value.activeProject?.accessible == true)
        assertNotNull(repo.activeStore())
    }

    @Test
    fun `serialized ordering prevents cleared state resurrection and skips stale verifyAccessOnResume`() = runTest {
        val ioDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler))
        val uriA = "content://tree/primary:Alpha"
        val events = mutableListOf<String>()
        val backendA = FakeProbingBackend(
            projectId = uriA,
            accessible = true,
            probedDisplayName = "Alpha",
            onProbe = { events.add("probe:A") },
            onAccessibleCheck = { events.add("check:A") },
        )
        val repo = createRepo(
            ioDispatcher = ioDispatcher,
            backends = mutableMapOf(uriA to backendA),
        )

        // Rapid sequence: open A -> clear active -> ON_RESUME fires immediately after.
        repo.openProjectUri(uriA)
        repo.clearActiveProject()
        repo.verifyAccessOnResume()

        advanceUntilIdle()

        assertEquals(listOf("probe:A"), events)
        assertNull(repo.state.value.activeProject)
        assertNull(repo.activeStore())
        assertNull(repo.state.value.accessRevokedWarning)
        assertEquals(0, backendA.isTreeAccessibleCount)
    }

    @Test
    fun `verifyAccessOnResume checks newly switched project instead of stale previous project`() = runTest {
        val ioDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler))
        val uriA = "content://tree/primary:Alpha"
        val uriB = "content://tree/primary:Beta"
        val backendA = FakeProbingBackend(uriA, accessible = false, probedDisplayName = "Alpha")
        val backendB = FakeProbingBackend(uriB, accessible = true, probedDisplayName = "Beta")
        val repo = createRepo(
            ioDispatcher = ioDispatcher,
            backends = mutableMapOf(
                uriA to backendA,
                uriB to backendB,
            ),
        )

        repo.openProjectUri(uriA)
        advanceUntilIdle()
        assertEquals("Alpha", repo.state.value.activeProject?.name)

        // Rapidly switch to B and trigger ON_RESUME.
        repo.openProjectUri(uriB)
        repo.verifyAccessOnResume()
        advanceUntilIdle()

        assertEquals("Beta", repo.state.value.activeProject?.name)
        assertTrue(repo.state.value.activeProject?.accessible == true)
        assertNull(repo.state.value.accessRevokedWarning)
        assertEquals(0, backendA.isTreeAccessibleCount)
        assertEquals(1, backendB.isTreeAccessibleCount)
    }

    @Test
    fun `forgetProject releases permissions off main thread and prevents selectRecentProject resurrection`() = runTest {
        val ioDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler))
        val uriA = "content://tree/primary:Alpha"
        val released = mutableListOf<String>()
        var releasedOnIo = false
        val repo = createRepo(
            ioDispatcher = ioDispatcher,
            backends = mutableMapOf(
                uriA to FakeProbingBackend(uriA, accessible = true, probedDisplayName = "Alpha"),
            ),
            onReleasePermissions = { uri ->
                releasedOnIo = ioDispatcher.isCurrentThreadOnDispatcher
                released.add(uri)
            },
        )

        repo.openProjectUri(uriA)
        advanceUntilIdle()

        repo.forgetProject(uriA)
        repo.selectRecentProject(uriA)
        assertTrue(released.isEmpty())

        advanceUntilIdle()

        assertTrue(releasedOnIo)
        assertEquals(listOf(uriA), released)
        assertNull(repo.state.value.activeProject)
        assertTrue(repo.state.value.recentProjects.isEmpty())
        assertNull(repo.activeStore())
    }

    @Test
    fun `verifyAccessOnResume marks revocation and restores access when permission returns`() = runTest {
        val ioDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler))
        val uriA = "content://tree/primary:Alpha"
        val backendA = FakeProbingBackend(uriA, accessible = true, probedDisplayName = "Alpha")
        val repo = createRepo(
            ioDispatcher = ioDispatcher,
            backends = mutableMapOf(uriA to backendA),
        )

        repo.openProjectUri(uriA)
        advanceUntilIdle()

        backendA.accessible = false
        repo.verifyAccessOnResume()
        advanceUntilIdle()
        assertFalse(repo.state.value.activeProject!!.accessible)
        assertEquals("Acesso à pasta Alpha foi revogado.", repo.state.value.accessRevokedWarning)
        assertNull(repo.activeStore())

        backendA.accessible = true
        repo.verifyAccessOnResume()
        advanceUntilIdle()
        assertTrue(repo.state.value.activeProject!!.accessible)
        assertNull(repo.state.value.accessRevokedWarning)
        assertNotNull(repo.activeStore())
    }

    @Test
    fun `selectRecentProject handles revoked access and MAX_RECENTS cap is preserved`() = runTest {
        val ioDispatcher = TrackingDispatcher(StandardTestDispatcher(testScheduler))
        var now = 100L
        val backends = linkedMapOf<String, ProjectTreeBackend>()
        val repo = createRepo(
            ioDispatcher = ioDispatcher,
            backends = backends,
            clock = { ++now },
        )

        for (i in 1..9) {
            val uri = "content://tree/primary:P$i"
            backends[uri] = FakeProbingBackend(uri, accessible = true, probedDisplayName = "P$i")
            repo.openProjectUri(uri)
        }
        advanceUntilIdle()

        assertEquals(8, repo.state.value.recentProjects.size)
        assertEquals("P9", repo.state.value.activeProject?.name)
        assertFalse(repo.state.value.recentProjects.any { it.name == "P1" })

        val p2Id = "content://tree/primary:P2"
        (backends[p2Id] as FakeProbingBackend).accessible = false
        repo.selectRecentProject(p2Id)
        advanceUntilIdle()

        assertEquals(p2Id, repo.state.value.activeProject?.id)
        assertFalse(repo.state.value.activeProject!!.accessible)
        assertEquals("Permissão da pasta P2 foi revogada.", repo.state.value.accessRevokedWarning)
        assertNull(repo.activeStore())
    }

    @Test
    fun `SafProjectTreeBackend probeRoot short-circuits without permission and merges columns into single query`() {
        var queries = 0
        val denied = SafProjectTreeBackend.probeRoot(
            hasReadPermission = { false },
            queryRoot = {
                queries++
                null
            },
        )
        assertEquals(RootProbeResult(accessible = false, displayName = null), denied)
        assertEquals(0, queries)

        var capturedProjection: Array<String>? = null
        val cursor = SingleRowCursor(
            columns = arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            ),
            row = arrayOf("primary:Atlas", "Atlas"),
        )
        val ok = SafProjectTreeBackend.probeRoot(
            hasReadPermission = { true },
            queryRoot = { projection ->
                queries++
                capturedProjection = projection
                cursor
            },
        )
        assertEquals(1, queries)
        assertArrayEquals(
            arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            ),
            capturedProjection,
        )
        assertEquals(RootProbeResult(accessible = true, displayName = "Atlas"), ok)
        assertTrue(cursor.closed)

        val blankNameCursor = SingleRowCursor(
            columns = arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            ),
            row = arrayOf("primary:Atlas", "   "),
        )
        val blankName = SafProjectTreeBackend.probeRoot(
            hasReadPermission = { true },
            queryRoot = { blankNameCursor },
        )
        assertEquals(RootProbeResult(accessible = true, displayName = null), blankName)
        assertTrue(blankNameCursor.closed)

        val emptyCursor = SingleRowCursor(
            columns = arrayOf(DocumentsContract.Document.COLUMN_DOCUMENT_ID),
            row = null,
        )
        val empty = SafProjectTreeBackend.probeRoot(
            hasReadPermission = { true },
            queryRoot = { emptyCursor },
        )
        assertEquals(RootProbeResult(accessible = false, displayName = null), empty)
        assertTrue(emptyCursor.closed)

        val secError = SafProjectTreeBackend.probeRoot(
            hasReadPermission = { true },
            queryRoot = { throw SecurityException("revoked") },
        )
        assertEquals(RootProbeResult(accessible = false, displayName = null), secError)
    }
}
