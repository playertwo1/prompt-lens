package io.github.playertwo1.promptlens.project

import java.io.File
import org.json.JSONObject

/**
 * Armazena cópias recuperáveis no armazenamento interno do app (`filesDir/project_backups`).
 */
class FileProjectBackupStorage(
    private val rootDir: File,
) : ProjectBackupStorage {

    override fun saveBackup(record: FileBackupRecord) {
        if (!rootDir.exists()) rootDir.mkdirs()
        val file = File(rootDir, "${record.backupId}.json")
        val json = JSONObject().apply {
            put("backupId", record.backupId)
            put("projectId", record.projectId)
            put("relativePath", record.relativePath)
            put("originalContent", record.originalContent)
            put("originalHash", record.originalHash)
            put("writtenHash", record.writtenHash)
            put("createdAt", record.createdAt)
        }
        file.writeText(json.toString(), Charsets.UTF_8)
    }

    override fun listBackups(projectId: String): List<FileBackupRecord> {
        if (!rootDir.exists()) return emptyList()
        return rootDir.listFiles()
            ?.filter { it.isFile && it.extension == "json" }
            ?.mapNotNull { readRecord(it) }
            ?.filter { it.projectId == projectId }
            ?.sortedByDescending { it.createdAt }
            ?: emptyList()
    }

    override fun getBackup(backupId: String): FileBackupRecord? {
        val file = File(rootDir, "$backupId.json")
        if (!file.exists()) return null
        return readRecord(file)
    }

    private fun readRecord(file: File): FileBackupRecord? = try {
        val obj = JSONObject(file.readText(Charsets.UTF_8))
        FileBackupRecord(
            backupId = obj.getString("backupId"),
            projectId = obj.getString("projectId"),
            relativePath = obj.getString("relativePath"),
            originalContent = obj.getString("originalContent"),
            originalHash = obj.getString("originalHash"),
            writtenHash = obj.getString("writtenHash"),
            createdAt = obj.getLong("createdAt"),
        )
    } catch (_: Exception) {
        null
    }
}
