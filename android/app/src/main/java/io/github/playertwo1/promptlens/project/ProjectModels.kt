package io.github.playertwo1.promptlens.project

import java.security.MessageDigest

/**
 * Representa um projeto aberto via SAF (Storage Access Framework) ou backend de teste.
 */
data class ProjectRef(
    val id: String,
    val name: String,
    val treeUri: String,
    val lastAccessedAt: Long,
    val accessible: Boolean = true,
) {
    /** Falso num projeto criado só com nome, que reúne conversas e fontes remotas. */
    val hasFolder: Boolean get() = treeUri.isNotEmpty()
}

/**
 * Entrada (arquivo ou pasta) dentro da árvore do projeto.
 */
data class ProjectEntry(
    val relativePath: String,
    val name: String,
    val isDirectory: Boolean,
    val sizeBytes: Long,
    val isWritable: Boolean,
)

/**
 * Resultado de leitura de arquivo com conteúdo e hash SHA-256 para detecção de conflito.
 */
data class ProjectFileContent(
    val relativePath: String,
    val content: String,
    val sha256: String,
    val isWritable: Boolean,
)

/**
 * Resultado de busca textual no projeto.
 */
data class ProjectSearchMatch(
    val relativePath: String,
    val lineNumber: Int,
    val linePreview: String,
)

data class ProjectSearchResult(
    val matches: List<ProjectSearchMatch>,
    val scannedFiles: Int,
    val scannedBytes: Long,
    val truncatedByLimit: Boolean,
    val cancelled: Boolean,
)

/**
 * Trecho de arquivo aprovado pelo usuário para envio ao agente (A8a.3).
 */
data class ApprovedSnippet(
    val relativePath: String,
    val content: String,
    val sha256: String,
    val approved: Boolean = true,
)

/**
 * Alteração proposta para um arquivo dentro de um changeset (A8a.3 / A8a.4).
 */
data class FileChange(
    val relativePath: String,
    val originalContent: String,
    val originalHash: String,
    val newContent: String,
    val rationale: String,
    val selected: Boolean = true,
    val rejected: Boolean = false,
) {
    val newHash: String get() = sha256Hex(newContent)
}

/**
 * Conjunto de alterações proposto para o projeto, com vínculo de aprovação.
 */
data class ProjectChangeset(
    val id: String,
    val projectId: String,
    val sessionId: String,
    val changes: List<FileChange>,
) {
    val selectedChanges: List<FileChange>
        get() = changes.filter { it.selected && !it.rejected }

    /**
     * Hash determinístico vinculando projeto + sessão + conteúdo exato das alterações selecionadas.
     * Qualquer mudança no projeto, sessão ou conteúdo invalida a aprovação anterior.
     */
    fun approvalBindingHash(): String {
        val payload = buildString {
            append(projectId).append('|').append(sessionId)
            for (change in selectedChanges.sortedBy { it.relativePath }) {
                append('|').append(change.relativePath)
                    .append(':').append(change.originalHash)
                    .append("->").append(change.newHash)
            }
        }
        return sha256Hex(payload)
    }
}

/**
 * Registro de backup recuperável salvo no armazenamento interno antes de sobrescrever (A8a.5).
 */
data class FileBackupRecord(
    val backupId: String,
    val projectId: String,
    val relativePath: String,
    val originalContent: String,
    val originalHash: String,
    val writtenHash: String,
    val createdAt: Long,
)

sealed interface ApplyChangesResult {
    data class Success(
        val appliedFiles: List<String>,
        val backups: List<FileBackupRecord>,
    ) : ApplyChangesResult

    data class PartialFailure(
        val appliedFiles: List<String>,
        val failedFiles: Map<String, String>,
        val conflictedFiles: List<String>,
        val backups: List<FileBackupRecord>,
    ) : ApplyChangesResult

    data class AccessRevoked(val reason: String) : ApplyChangesResult
}

sealed interface RestoreBackupResult {
    data class Restored(val relativePath: String) : RestoreBackupResult
    data class LaterWorkDetected(
        val relativePath: String,
        val backup: FileBackupRecord,
    ) : RestoreBackupResult
    data class Failed(val relativePath: String, val reason: String) : RestoreBackupResult
    data class AccessRevoked(val reason: String) : RestoreBackupResult
}

class ProjectAccessRevokedException(message: String, cause: Throwable? = null) :
    SecurityException(message, cause)

class ProjectReadOnlyException(message: String) : IllegalStateException(message)

class ProjectPathTraversalException(message: String) : IllegalArgumentException(message)

fun sha256Hex(text: String): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(text.toByteArray(Charsets.UTF_8))
    return digest.joinToString("") { "%02x".format(it) }
}
