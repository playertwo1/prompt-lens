package io.github.playertwo1.promptlens.project

import android.content.Context
import android.content.SharedPreferences
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File
import java.util.UUID
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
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

internal interface ProjectStateStorage {
    fun load(): ProjectRepositoryState
    fun save(state: ProjectRepositoryState)
}

/**
 * Gerencia o projeto ativo, projetos recentes, permissões persistentes SAF e verificação de acesso na retomada.
 */
class ProjectRepository internal constructor(
    private val scope: CoroutineScope,
    private val ioDispatcher: CoroutineDispatcher,
    private val stateStorage: ProjectStateStorage,
    private val backupStorage: ProjectBackupStorage,
    private val backendFactory: (String) -> ProjectTreeBackend,
    private val takePersistentPermissions: (String) -> Unit,
    private val releasePersistentPermissions: (String) -> Unit,
    private val resolveDisplayName: (String) -> String,
    private val fallbackDisplayName: (String) -> String,
    private val clock: () -> Long = System::currentTimeMillis,
    private val newId: () -> String = { UUID.randomUUID().toString() },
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
        stateStorage = SharedPreferencesProjectStateStorage(
            context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE),
        ),
        backupStorage = backupStorage,
        backendFactory = { uriString -> backendFactory(Uri.parse(uriString)) },
        takePersistentPermissions = { uriString ->
            SafProjectTreeBackend.takePersistentPermissions(
                context.contentResolver,
                Uri.parse(uriString),
            )
        },
        releasePersistentPermissions = { uriString ->
            SafProjectTreeBackend.releasePersistentPermissions(
                context.contentResolver,
                Uri.parse(uriString),
            )
        },
        resolveDisplayName = { uriString ->
            resolveTreeDisplayName(context, Uri.parse(uriString))
        },
        fallbackDisplayName = { uriString ->
            fallbackTreeDisplayName(Uri.parse(uriString))
        },
    )

    private val mutex = Mutex()

    private val _state = MutableStateFlow(stateStorage.load())
    val state: StateFlow<ProjectRepositoryState> = _state.asStateFlow()

    @Volatile
    private var currentStore: ProjectStore? = null

    init {
        _state.value.activeProject?.takeIf { it.hasFolder }?.let { active ->
            currentStore = createStore(active.treeUri)
        }
    }

    fun activeStore(): ProjectStore? = currentStore

    fun openProject(treeUri: Uri, displayName: String? = null) {
        openProjectUri(treeUri.toString(), displayName)
    }

    internal fun openProjectUri(treeUriString: String, displayName: String? = null) {
        enqueue {
            takePersistentPermissions(treeUriString)
            val backend = backendFactory(treeUriString)
            val store = ProjectStore(backend = backend, backupStorage = backupStorage)
            val (accessible, name) = if (backend is RootProbingBackend) {
                val probe = backend.probeRoot()
                val resolvedName = displayName?.takeIf { it.isNotBlank() }
                    ?: probe.displayName?.takeIf { it.isNotBlank() }
                    ?: fallbackDisplayName(treeUriString)
                probe.accessible to resolvedName
            } else {
                val resolvedName = displayName?.takeIf { it.isNotBlank() }
                    ?: resolveDisplayName(treeUriString)
                store.isAccessible() to resolvedName
            }
            val now = clock()
            val ref = ProjectRef(
                id = treeUriString,
                name = name,
                treeUri = treeUriString,
                lastAccessedAt = now,
                accessible = accessible,
            )
            currentStore = if (accessible) store else null
            _state.update { prev ->
                val updatedRecents = withRecent(ref, prev.recentProjects)
                prev.copy(
                    activeProject = ref,
                    recentProjects = updatedRecents,
                    accessRevokedWarning = if (accessible) null else "Acesso à pasta $name indisponível.",
                )
            }
            persistState()
        }
    }

    /** Cria e ativa um projeto só com nome, sem pasta no aparelho. */
    fun createProject(name: String) {
        val trimmed = name.trim().take(MAX_NAME_CHARS)
        if (trimmed.isEmpty()) return
        enqueue {
            val ref = ProjectRef(id = LOCAL_PREFIX + newId(), name = trimmed, treeUri = "", lastAccessedAt = clock())
            currentStore = null
            _state.update { prev ->
                prev.copy(activeProject = ref, recentProjects = withRecent(ref, prev.recentProjects), accessRevokedWarning = null)
            }
            persistState()
        }
    }

    /** O limite de recentes só descarta pastas: um projeto só com nome não teria como voltar. */
    private fun withRecent(ref: ProjectRef, recents: List<ProjectRef>): List<ProjectRef> {
        val all = listOf(ref) + recents.filterNot { it.id == ref.id }
        val folders = all.filter { it.hasFolder }.take(MAX_RECENTS)
        return all.filter { !it.hasFolder || it in folders }
    }

    fun selectRecentProject(projectId: String) {
        enqueue {
            val target = _state.value.recentProjects.firstOrNull { it.id == projectId } ?: return@enqueue
            val store = if (target.hasFolder) createStore(target.treeUri) else null
            val accessible = store?.isAccessible() ?: true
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
    }

    fun clearActiveProject() {
        enqueue {
            currentStore = null
            _state.update { it.copy(activeProject = null, accessRevokedWarning = null) }
            persistState()
        }
    }

    fun forgetProject(projectId: String) {
        enqueue {
            val target = _state.value.recentProjects.firstOrNull { it.id == projectId }
                ?: _state.value.activeProject?.takeIf { it.id == projectId }
            if (target != null && target.hasFolder) {
                releasePersistentPermissions(target.treeUri)
            }
            if (_state.value.activeProject?.id == projectId) {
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
    }

    fun verifyAccessOnResume() {
        enqueue {
            val active = _state.value.activeProject?.takeIf { it.hasFolder } ?: return@enqueue
            val store = currentStore?.takeIf { it.projectId == active.id }
                ?: createStore(active.treeUri)
            val accessible = store.isAccessible()
            if (!accessible) {
                currentStore = null
                _state.update { prev ->
                    if (prev.activeProject?.id != active.id) return@update prev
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
                    if (prev.activeProject?.id != active.id) return@update prev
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
    }

    private fun enqueue(block: suspend () -> Unit) {
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            mutex.withLock {
                withContext(ioDispatcher) {
                    block()
                }
            }
        }
    }

    private fun createStore(uriString: String): ProjectStore =
        ProjectStore(backend = backendFactory(uriString), backupStorage = backupStorage)

    private fun persistState() {
        stateStorage.save(_state.value)
    }

    private class SharedPreferencesProjectStateStorage(
        private val prefs: SharedPreferences,
    ) : ProjectStateStorage {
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
    }

    companion object {
        private const val PREFS_NAME = "promptlens_projects"
        private const val KEY_ACTIVE_ID = "active_project_id"
        private const val KEY_RECENTS = "recent_projects"
        private const val MAX_RECENTS = 8
        private const val MAX_NAME_CHARS = 60
        private const val LOCAL_PREFIX = "local:"

        private fun resolveTreeDisplayName(context: Context, treeUri: Uri): String {
            return try {
                val docId = DocumentsContract.getTreeDocumentId(treeUri)
                val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                context.contentResolver.query(
                    docUri,
                    arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
                    null,
                    null,
                    null,
                )?.use { cursor ->
                    if (cursor.moveToFirst()) cursor.getString(0) else null
                } ?: docId.substringAfterLast(':').ifBlank { "Projeto" }
            } catch (_: Exception) {
                treeUri.lastPathSegment?.substringAfterLast(':')?.ifBlank { "Projeto" } ?: "Projeto"
            }
        }

        private fun fallbackTreeDisplayName(treeUri: Uri): String {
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
