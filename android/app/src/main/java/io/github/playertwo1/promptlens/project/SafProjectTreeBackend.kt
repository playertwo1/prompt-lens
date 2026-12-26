package io.github.playertwo1.promptlens.project

import android.content.ContentResolver
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.provider.DocumentsContract
import java.io.ByteArrayOutputStream

data class RootProbeResult(
    val accessible: Boolean,
    val displayName: String? = null,
)

internal interface RootProbingBackend {
    fun probeRoot(): RootProbeResult
}

/**
 * Implementação de [ProjectTreeBackend] usando exclusivamente [DocumentsContract] do Android SDK.
 * Resolve caminhos relativos apenas dentro da árvore SAF concedida.
 */
class SafProjectTreeBackend(
    private val contentResolver: ContentResolver,
    private val treeUri: Uri,
    override val projectId: String = treeUri.toString(),
) : ProjectTreeBackend,
    RootProbingBackend {

    private val rootDocumentId: String by lazy {
        DocumentsContract.getTreeDocumentId(treeUri)
    }

    override fun probeRoot(): RootProbeResult = probeRoot(
        hasReadPermission = {
            contentResolver.persistedUriPermissions.any {
                it.uri == treeUri && it.isReadPermission
            }
        },
        queryRoot = { projection ->
            val rootUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, rootDocumentId)
            contentResolver.query(rootUri, projection, null, null, null)
        },
    )

    override val isTreeAccessible: Boolean
        get() = probeRoot().accessible

    override fun list(relativePath: String): List<ProjectEntry> {
        val dirDocId = resolveDocumentId(relativePath)
            ?: throw IllegalArgumentException("Pasta não encontrada: $relativePath")
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, dirDocId)
        val entries = mutableListOf<ProjectEntry>()
        try {
            contentResolver.query(
                childrenUri,
                arrayOf(
                    DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                    DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                    DocumentsContract.Document.COLUMN_MIME_TYPE,
                    DocumentsContract.Document.COLUMN_SIZE,
                    DocumentsContract.Document.COLUMN_FLAGS,
                ),
                null,
                null,
                null,
            )?.use { cursor ->
                val nameIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                val mimeIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
                val sizeIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_SIZE)
                val flagsIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_FLAGS)
                while (cursor.moveToNext()) {
                    val name = cursor.getString(nameIdx) ?: continue
                    val mime = cursor.getString(mimeIdx) ?: ""
                    val isDir = mime == DocumentsContract.Document.MIME_TYPE_DIR
                    val size = if (cursor.isNull(sizeIdx)) 0L else cursor.getLong(sizeIdx)
                    val flags = if (cursor.isNull(flagsIdx)) 0 else cursor.getInt(flagsIdx)
                    val writable = if (isDir) {
                        (flags and DocumentsContract.Document.FLAG_DIR_SUPPORTS_CREATE) != 0
                    } else {
                        (flags and DocumentsContract.Document.FLAG_SUPPORTS_WRITE) != 0
                    }
                    val childPath = if (relativePath.isEmpty()) name else "$relativePath/$name"
                    entries.add(
                        ProjectEntry(
                            relativePath = childPath,
                            name = name,
                            isDirectory = isDir,
                            sizeBytes = size,
                            isWritable = writable,
                        ),
                    )
                }
            }
        } catch (sec: SecurityException) {
            throw ProjectAccessRevokedException("Permissão de leitura revogada.", sec)
        }
        return entries
    }

    override fun readBytes(relativePath: String, maxBytes: Int): ByteArray {
        val docId = resolveDocumentId(relativePath)
            ?: throw IllegalArgumentException("Arquivo não encontrado: $relativePath")
        val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
        return try {
            contentResolver.openInputStream(docUri)?.use { input ->
                val buffer = ByteArray(8192)
                val out = ByteArrayOutputStream()
                var total = 0
                while (total < maxBytes) {
                    val toRead = minOf(buffer.size, maxBytes - total)
                    val read = input.read(buffer, 0, toRead)
                    if (read <= 0) break
                    out.write(buffer, 0, read)
                    total += read
                }
                out.toByteArray()
            } ?: throw IllegalStateException("Não foi possível abrir o arquivo: $relativePath")
        } catch (sec: SecurityException) {
            throw ProjectAccessRevokedException("Permissão de leitura revogada.", sec)
        }
    }

    override fun isWritable(relativePath: String): Boolean {
        val hasWriteGrant = contentResolver.persistedUriPermissions.any {
            it.uri == treeUri && it.isWritePermission
        }
        if (!hasWriteGrant) return false
        val docId = resolveDocumentId(relativePath) ?: return false
        val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
        return try {
            contentResolver.query(
                docUri,
                arrayOf(
                    DocumentsContract.Document.COLUMN_MIME_TYPE,
                    DocumentsContract.Document.COLUMN_FLAGS,
                ),
                null,
                null,
                null,
            )?.use { cursor ->
                if (!cursor.moveToFirst()) return false
                val mime = cursor.getString(0) ?: ""
                val flags = cursor.getInt(1)
                if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                    (flags and DocumentsContract.Document.FLAG_DIR_SUPPORTS_CREATE) != 0
                } else {
                    (flags and DocumentsContract.Document.FLAG_SUPPORTS_WRITE) != 0
                }
            } ?: false
        } catch (sec: SecurityException) {
            throw ProjectAccessRevokedException("Permissão revogada.", sec)
        }
    }

    override fun createFolder(parentRelativePath: String, name: String): ProjectEntry {
        val parentDocId = resolveDocumentId(parentRelativePath)
            ?: throw IllegalArgumentException("Pasta pai não encontrada: $parentRelativePath")
        val parentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, parentDocId)
        return try {
            val createdUri = DocumentsContract.createDocument(
                contentResolver,
                parentUri,
                DocumentsContract.Document.MIME_TYPE_DIR,
                name,
            ) ?: throw IllegalStateException("Falha ao criar pasta: $name")
            val childPath = if (parentRelativePath.isEmpty()) name else "$parentRelativePath/$name"
            ProjectEntry(
                relativePath = childPath,
                name = name,
                isDirectory = true,
                sizeBytes = 0L,
                isWritable = true,
            )
        } catch (sec: SecurityException) {
            throw ProjectAccessRevokedException("Permissão de escrita revogada.", sec)
        }
    }

    override fun createFile(parentRelativePath: String, name: String, content: ByteArray): ProjectEntry {
        val parentDocId = resolveDocumentId(parentRelativePath)
            ?: throw IllegalArgumentException("Pasta pai não encontrada: $parentRelativePath")
        val parentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, parentDocId)
        return try {
            val createdUri = DocumentsContract.createDocument(
                contentResolver,
                parentUri,
                "text/plain",
                name,
            ) ?: throw IllegalStateException("Falha ao criar arquivo: $name")
            if (content.isNotEmpty()) {
                contentResolver.openOutputStream(createdUri, "wt")?.use { it.write(content) }
                    ?: throw IllegalStateException("Falha ao gravar conteúdo inicial em: $name")
            }
            val childPath = if (parentRelativePath.isEmpty()) name else "$parentRelativePath/$name"
            ProjectEntry(
                relativePath = childPath,
                name = name,
                isDirectory = false,
                sizeBytes = content.size.toLong(),
                isWritable = true,
            )
        } catch (sec: SecurityException) {
            throw ProjectAccessRevokedException("Permissão de escrita revogada.", sec)
        }
    }

    override fun writeFile(relativePath: String, content: ByteArray) {
        val docId = resolveDocumentId(relativePath)
            ?: throw IllegalArgumentException("Arquivo não encontrado: $relativePath")
        val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
        try {
            contentResolver.openOutputStream(docUri, "wt")?.use { out ->
                out.write(content)
                out.flush()
            } ?: throw IllegalStateException("Não foi possível abrir fluxo de escrita para: $relativePath")
        } catch (sec: SecurityException) {
            throw ProjectAccessRevokedException("Permissão de escrita revogada.", sec)
        }
    }

    private fun resolveDocumentId(relativePath: String): String? {
        if (relativePath.isEmpty()) return rootDocumentId
        val segments = relativePath.split('/').filter { it.isNotEmpty() }
        var currentDocId = rootDocumentId
        for (segment in segments) {
            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, currentDocId)
            var nextDocId: String? = null
            try {
                contentResolver.query(
                    childrenUri,
                    arrayOf(
                        DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                        DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                    ),
                    null,
                    null,
                    null,
                )?.use { cursor ->
                    while (cursor.moveToNext()) {
                        val id = cursor.getString(0)
                        val name = cursor.getString(1)
                        if (name == segment) {
                            nextDocId = id
                            break
                        }
                    }
                }
            } catch (sec: SecurityException) {
                throw ProjectAccessRevokedException("Permissão de leitura revogada.", sec)
            }
            currentDocId = nextDocId ?: return null
        }
        return currentDocId
    }

    companion object {
        internal val ROOT_PROBE_PROJECTION = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
        )

        internal fun probeRoot(
            hasReadPermission: () -> Boolean,
            queryRoot: (Array<String>) -> Cursor?,
        ): RootProbeResult {
            if (!hasReadPermission()) {
                return RootProbeResult(accessible = false, displayName = null)
            }
            return try {
                queryRoot(ROOT_PROBE_PROJECTION)?.use { cursor ->
                    if (!cursor.moveToFirst()) {
                        RootProbeResult(accessible = false, displayName = null)
                    } else {
                        val nameIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                        val displayName = if (nameIdx >= 0 && !cursor.isNull(nameIdx)) {
                            cursor.getString(nameIdx)?.takeIf { it.isNotBlank() }
                        } else {
                            null
                        }
                        RootProbeResult(accessible = true, displayName = displayName)
                    }
                } ?: RootProbeResult(accessible = false, displayName = null)
            } catch (_: SecurityException) {
                RootProbeResult(accessible = false, displayName = null)
            } catch (_: Exception) {
                RootProbeResult(accessible = false, displayName = null)
            }
        }

        fun takePersistentPermissions(contentResolver: ContentResolver, treeUri: Uri) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            try {
                contentResolver.takePersistableUriPermission(treeUri, flags)
            } catch (_: SecurityException) {
                contentResolver.takePersistableUriPermission(
                    treeUri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }
        }

        fun releasePersistentPermissions(contentResolver: ContentResolver, treeUri: Uri) {
            val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
            try {
                contentResolver.releasePersistableUriPermission(treeUri, flags)
            } catch (_: SecurityException) {
                // Já liberada ou inexistente
            }
        }
    }
}
