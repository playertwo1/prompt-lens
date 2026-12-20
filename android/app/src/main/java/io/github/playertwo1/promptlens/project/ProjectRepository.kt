package io.github.playertwo1.promptlens.project

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import org.json.JSONArray
import org.json.JSONObject

data class ProjectRepositoryState(
    val activeProject: ProjectRef? = null,
    val recentProjects: List<ProjectRef> = emptyList(),
    val accessRevokedWarning: String? = null,
)

/**
 * Gerencia o projeto ativo, projetos recentes, permissões persistentes SAF e verificação de acesso na retomada.
 */
class ProjectRepository(
    private val context: Context,
    private val backupStorage: ProjectBackupStorage = FileProjectBackupStorage(
        File(context.filesDir, "project_backups"),
    ),
    private val backendFactory: (Uri) -> ProjectTreeBackend = { uri ->
        SafProjectTreeBackend(context.contentResolver, uri)
    },
) {
    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    private val _state = MutableStateFlow(loadInitialState())
    val state: StateFlow<ProjectRepositoryState> = _state.asStateFlow()

    private var currentStore: ProjectStore? = null

    init {
        _state.value.activeProject?.let { active ->
            currentStore = createStore(Uri.parse(active.treeUri))
        }
    }

    fun activeStore(): ProjectStore? = currentStore

    fun openProject(treeUri: Uri, displayName: String? = null): ProjectRef {
        SafProjectTreeBackend.takePersistentPermissions(context.contentResolver, treeUri)
        val name = displayName?.takeIf { it.isNotBlank() } ?: resolveTreeDisplayName(treeUri)
        val now = System.currentTimeMillis()
        val id = treeUri.toString()
        val store = createStore(treeUri)
        val accessible = store.isAccessible()
        val ref = ProjectRef(
            id = id,
            name = name,
            treeUri = id,
            lastAccessedAt = now,
            accessible = accessible,
        )
        currentStore = if (accessible) store else null
        _state.update { prev ->
            val updatedRecents = (listOf(ref) + prev.recentProjects.filterNot { it.id == id })
                .take(MAX_RECENTS)
            prev.copy(
                activeProject = ref,
                recentProjects = updatedRecents,
                accessRevokedWarning = if (accessible) null else "Acesso à pasta $name indisponível.",
            )
        }
        persistState()
        return ref
    }

    fun selectRecentProject(projectId: String): ProjectRef? {
        val target = _state.value.recentProjects.firstOrNull { it.id == projectId } ?: return null
        val uri = Uri.parse(target.treeUri)
        val store = createStore(uri)
        val accessible = store.isAccessible()
        val updated = target.copy(
            lastAccessedAt = System.currentTimeMillis(),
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
        return updated
    }

    fun clearActiveProject() {
        currentStore = null
        _state.update { it.copy(activeProject = null, accessRevokedWarning = null) }
        persistState()
    }

    fun forgetProject(projectId: String) {
        val target = _state.value.recentProjects.firstOrNull { it.id == projectId }
            ?: _state.value.activeProject?.takeIf { it.id == projectId }
        if (target != null) {
            SafProjectTreeBackend.releasePersistentPermissions(
                context.contentResolver,
                Uri.parse(target.treeUri),
            )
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

    fun verifyAccessOnResume() {
        val active = _state.value.activeProject ?: return
        val store = currentStore ?: createStore(Uri.parse(active.treeUri))
        val accessible = store.isAccessible()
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

    private fun createStore(uri: Uri): ProjectStore =
        ProjectStore(backend = backendFactory(uri), backupStorage = backupStorage)

    private fun resolveTreeDisplayName(treeUri: Uri): String {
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

    private fun loadInitialState(): ProjectRepositoryState {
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

    private fun persistState() {
        val current = _state.value
        val arr = JSONArray()
        for (p in current.recentProjects) {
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
            .putString(KEY_ACTIVE_ID, current.activeProject?.id)
            .putString(KEY_RECENTS, arr.toString())
            .apply()
    }

    companion object {
        private const val PREFS_NAME = "promptlens_projects"
        private const val KEY_ACTIVE_ID = "active_project_id"
        private const val KEY_RECENTS = "recent_projects"
        private const val MAX_RECENTS = 8
    }
}
