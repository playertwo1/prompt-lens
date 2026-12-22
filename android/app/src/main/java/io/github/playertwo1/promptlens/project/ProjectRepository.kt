package io.github.playertwo1.promptlens.project

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

data class ProjectRepositoryState(
    val activeProject: ProjectRef? = null,
    val recentProjects: List<ProjectRef> = emptyList(),
    val accessRevokedWarning: String? = null,
)

internal interface ProjectStatePersistence {
    fun load(): ProjectRepositoryState
    fun save(state: ProjectRepositoryState)
}

private class SharedPreferencesProjectPersistence(
    context: Context,
) : ProjectStatePersistence {
    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    override fun load(): ProjectRepositoryState {
        val activeId = prefs.getString(KEY_ACTIVE_ID, null)
        val recentsJson = prefs.getString(KEY_RECENTS, null)
        val recents = if (recentsJson.isNullOrBlank()) {
            emptyList()
        } else {
            try {
                val arr = JSONArray(recentsJson)
                buildList {
                    for (i in 0 until arr.length()) {
                        val obj = arr.getJSONObject(i)
                        add(
                            ProjectRef(
                                id = obj.getString("id"),
                                name = obj.getString("name"),
                                treeUri = obj.getString("treeUri"),
                                lastAccessedAt = obj.getLong("lastAccessedAt"),
                                accessible = true,
                            ),
                        )
                    }
                }
            } catch (_: Exception) {
                emptyList()
            }
        }
        val active = recents.firstOrNull { it.id == activeId }
        return ProjectRepositoryState(activeProject = active, recentProjects = recents)
    }

    override fun save(state: ProjectRepositoryState) {
        val arr = JSONArray()
        for (p in state.recentProjects) {
            arr.put(
                JSONObject().apply {
                    put("id", p.id)
                    put("name", p.name)
                    put("treeUri", p.treeUri)
                    put("lastAccessedAt", p.lastAccessedAt)
                },
            )
        }
        prefs.edit()
            .putString(KEY_ACTIVE_ID, state.activeProject?.id)
            .putString(KEY_RECENTS, arr.toString())
            .apply()
    }

    private companion object {
        const val PREFS_NAME = "promptlens_projects"
        const val KEY_ACTIVE_ID = "active_project_id"
        const val KEY_RECENTS = "recent_projects"
    }
}

/**
 * Gerencia o projeto ativo, projetos recentes, permissões persistentes SAF e verificação de acesso na retomada.
 */
class ProjectRepository internal constructor(
    private val scope: CoroutineScope,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val backupStorage: ProjectBackupStorage,
    private val backendFactory: (String) -> ProjectTreeBackend,
    private val persistence: ProjectStatePersistence,
    private val takePersistentPermissions: (String) -> Unit,
    private val releasePersistentPermissions: (String) -> Unit,
    private val fallbackDisplayName: (String) -> String,
    private val clock: () -> Long = System::currentTimeMillis,
) {
    constructor(
        context: Context,
        scope: CoroutineScope,
        ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
        backupStorage: ProjectBackupStorage = FileProjectBackupStorage(
            File(context.filesDir, "project_backups"),
        ),
        backendFactory: (Uri) -> ProjectTreeBackend = { uri ->
            SafProjectTreeBackend(context.contentResolver, uri)
        },
    ) : this(
        scope = scope,
        ioDispatcher = ioDispatcher,
        backupStorage = backupStorage,
        backendFactory = { uriString -> backendFactory(Uri.parse(uriString)) },
        persistence = SharedPreferencesProjectPersistence(context),
        takePersistentPermissions = { uriString ->
            SafProjectTreeBackend.takePersistentPermissions(context.contentResolver, Uri.parse(uriString))
        },
        releasePersistentPermissions = { uriString ->
            SafProjectTreeBackend.releasePersistentPermissions(context.contentResolver, Uri.parse(uriString))
        },
        fallbackDisplayName = { uriString -> defaultFallbackTreeDisplayName(Uri.parse(uriString)) },
    )

    private val operations = Mutex()

    private val _state = MutableStateFlow(persistence.load())
    val state: StateFlow<ProjectRepositoryState> = _state.asStateFlow()

    @Volatile
    private var currentStore: ProjectStore? = null

    init {
        _state.value.activeProject?.let { active ->
            currentStore = createStore(active.treeUri)
        }
    }

    fun activeStore(): ProjectStore? = currentStore

    fun openProject(treeUri: Uri, displayName: String? = null): Job =
        openProjectUri(treeUri.toString(), displayName)

    internal fun openProjectUri(treeUri: String, displayName: String? = null): Job = enqueueOperation {
        takePersistentPermissions(treeUri)
        val backend = backendFactory(treeUri)
        val store = ProjectStore(backend = backend, backupStorage = backupStorage)
        val probe = probeBackendRoot(backend, store)
        val name = displayName?.takeIf { it.isNotBlank() }
            ?: probe.displayName?.takeIf { it.isNotBlank() }
            ?: fallbackDisplayName(treeUri)
        val now = clock()
        val id = treeUri
        val ref = ProjectRef(
            id = id,
            name = name,
            treeUri = id,
            lastAccessedAt = now,
            accessible = probe.accessible,
        )
        currentStore = if (probe.accessible) store else null
        _state.update { prev ->
            val updatedRecents = (listOf(ref) + prev.recentProjects.filterNot { it.id == id })
                .take(MAX_RECENTS)
            prev.copy(
                activeProject = ref,
                recentProjects = updatedRecents,
                accessRevokedWarning = if (probe.accessible) null else "Acesso à pasta $name indisponível.",
            )
        }
        persistState()
    }

    fun selectRecentProject(projectId: String): Job = enqueueOperation {
        val target = _state.value.recentProjects.firstOrNull { it.id == projectId } ?: return@enqueueOperation
        val store = createStore(target.treeUri)
        val accessible = store.isAccessible()
        val updated = target.copy(
            lastAccessedAt = clock(),
            accessible = accessible,
        )
        currentStore = if (accessible) store else null
        _state.update { prev ->
            val updatedRecents = listOf(updated) + prev.recentProjects.filterNot { it.id == projectId }
            prev.copy(
                activeProject = updated,
                recentProjects = updatedRecents,
                accessRevokedWarning = if (accessible) null else "Permissão da pasta ${updated.name} foi revogada.",
            )
        }
        persistState()
    }

    fun clearActiveProject(): Job = enqueueOperation {
        currentStore = null
        _state.update { it.copy(activeProject = null, accessRevokedWarning = null) }
        persistState()
    }

    fun forgetProject(projectId: String): Job = enqueueOperation {
        val snapshot = _state.value
        val target = snapshot.recentProjects.firstOrNull { it.id == projectId }
            ?: snapshot.activeProject?.takeIf { it.id == projectId }
        if (target != null) {
            releasePersistentPermissions(target.treeUri)
        }
        if (snapshot.activeProject?.id == projectId) {
            currentStore = null
        }
        _state.update { prev ->
            prev.copy(
                activeProject = prev.activeProject?.takeUnless { it.id == projectId },
                recentProjects = prev.recentProjects.filterNot { it.id == projectId },
                accessRevokedWarning = null,
            )
        }
        persistState()
    }

    fun verifyAccessOnResume(): Job = enqueueOperation {
        val active = _state.value.activeProject ?: return@enqueueOperation
        val store = currentStore?.takeIf { it.projectId == active.id }
            ?: createStore(active.treeUri)
        val accessible = store.isAccessible()
        if (_state.value.activeProject?.id != active.id) return@enqueueOperation
        if (!accessible) {
            currentStore = null
            _state.update { prev ->
                prev.copy(
                    activeProject = active.copy(accessible = false),
                    recentProjects = prev.recentProjects.map {
                        if (it.id == active.id) it.copy(accessible = false) else it
                    },
                    accessRevokedWarning = "Acesso à pasta ${active.name} foi revogado.",
                )
            }
        } else if (!active.accessible || _state.value.accessRevokedWarning != null) {
            currentStore = store
            _state.update { prev ->
                prev.copy(
                    activeProject = active.copy(accessible = true),
                    recentProjects = prev.recentProjects.map {
                        if (it.id == active.id) it.copy(accessible = true) else it
                    },
                    accessRevokedWarning = null,
                )
            }
        }
    }

    private fun enqueueOperation(block: () -> Unit): Job =
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            operations.withLock {
                withContext(ioDispatcher) {
                    block()
                }
            }
        }

    private fun createStore(treeUri: String): ProjectStore =
        ProjectStore(backend = backendFactory(treeUri), backupStorage = backupStorage)

    private fun probeBackendRoot(backend: ProjectTreeBackend, store: ProjectStore): RootProbeResult =
        when (backend) {
            is RootProbingBackend -> backend.probeRoot()
            else -> RootProbeResult(accessible = store.isAccessible(), displayName = null)
        }

    private fun persistState() {
        persistence.save(_state.value)
    }

    companion object {
        private const val MAX_RECENTS = 8

        internal fun defaultFallbackTreeDisplayName(treeUri: Uri): String {
            return try {
                val docId = DocumentsContract.getTreeDocumentId(treeUri)
                docId.substringAfterLast(':').ifBlank { "Projeto" }
            } catch (_: Exception) {
                try {
                    treeUri.lastPathSegment?.substringAfterLast(':')?.ifBlank { "Projeto" } ?: "Projeto"
                } catch (_: Exception) {
                    "Projeto"
                }
            }
        }
    }
}
