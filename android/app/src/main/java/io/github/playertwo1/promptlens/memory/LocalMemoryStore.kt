package io.github.playertwo1.promptlens.memory

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.long
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put

class LocalMemoryStore(
    private val storageDir: File? = null,
    private val clock: () -> Long = System::currentTimeMillis,
) {
    private val entries = mutableListOf<MemoryEntry>()
    private val privateEntries = mutableListOf<MemoryEntry>()

    var privateMode: Boolean = false
        set(value) {
            if (field && !value) {
                privateEntries.clear()
            }
            field = value
        }

    var retentionPolicy: RetentionPolicy = RetentionPolicy.DAYS_30

    private val json = Json { ignoreUnknownKeys = true; prettyPrint = false }
    private val storageFile: File?
        get() = storageDir?.let { File(it, "memory_store.json") }

    init {
        loadFromDisk()
    }

    fun save(
        id: String,
        title: String,
        content: String,
        projectId: String = MemoryEntry.NO_PROJECT,
        accountId: String? = null,
        scope: MemoryScope = MemoryScope.PROJECT,
        type: MemoryItemType = MemoryItemType.MESSAGE,
        pinned: Boolean = false,
        sourceMessageId: String? = null,
        expiresAtMs: Long? = null,
    ): MemoryEntry {
        val now = clock()
        val normalizedProjectId = projectId.ifBlank { MemoryEntry.NO_PROJECT }
        val sanitizedTitle = SecretSanitizer.sanitize(title)
        val sanitizedContent = SecretSanitizer.sanitize(content)
        val computedExpiry = expiresAtMs ?: computeExpiry(now, retentionPolicy)

        val entry = MemoryEntry(
            id = id,
            projectId = normalizedProjectId,
            accountId = accountId,
            scope = scope,
            type = type,
            title = sanitizedTitle,
            content = sanitizedContent,
            pinned = if (privateMode) false else pinned,
            createdAtMs = now,
            updatedAtMs = now,
            expiresAtMs = computedExpiry,
            sourceMessageId = sourceMessageId,
        )

        if (privateMode) {
            privateEntries.removeAll { it.id == id }
            privateEntries.add(entry)
            return entry
        }

        entries.removeAll { it.id == id }
        entries.add(entry)
        persistToDisk()
        return entry
    }

    fun endPrivateSession() {
        privateEntries.clear()
        privateMode = false
    }

    fun search(query: MemorySearchQuery): List<MemoryEntry> {
        val source = if (privateMode) privateEntries else entries
        val normalizedTerm = query.term.trim().lowercase()

        return source.filter { entry ->
            val matchesProject = when (query.projectId) {
                null -> true
                else -> entry.projectId == query.projectId
            }
            val matchesScope = query.scope == null || entry.scope == query.scope
            val matchesType = query.type == null || entry.type == query.type
            val matchesPinned = !query.pinnedOnly || entry.pinned
            val matchesFrom = query.fromMs == null || entry.updatedAtMs >= query.fromMs
            val matchesTo = query.toMs == null || entry.updatedAtMs <= query.toMs
            val matchesTerm = normalizedTerm.isEmpty() ||
                entry.title.lowercase().contains(normalizedTerm) ||
                entry.content.lowercase().contains(normalizedTerm)

            matchesProject &&
                matchesScope &&
                matchesType &&
                matchesPinned &&
                matchesFrom &&
                matchesTo &&
                matchesTerm
        }.sortedByDescending { it.updatedAtMs }
    }

    fun setPinned(id: String, pinned: Boolean): Boolean {
        if (privateMode) return false
        val index = entries.indexOfFirst { it.id == id }
        if (index < 0) return false
        entries[index] = entries[index].copy(pinned = pinned, updatedAtMs = clock())
        persistToDisk()
        return true
    }

    fun applyRetention(nowMs: Long = clock()): CleanupReport {
        val expired = entries.filter { it.expiresAtMs != null && it.expiresAtMs <= nowMs }
        val toRemove = expired.filter { !it.pinned }
        val preservedPinned = expired.count { it.pinned }
        val removedIds = toRemove.map { it.id }
        val freedBytes = toRemove.sumOf { (it.title.length + it.content.length).toLong() }

        if (toRemove.isNotEmpty()) {
            entries.removeAll { it.id in removedIds }
            persistToDisk()
        }

        return CleanupReport(
            removedCount = toRemove.size,
            preservedPinnedCount = preservedPinned,
            removedIds = removedIds,
            freedBytesEstimate = freedBytes,
            previewOnly = false,
        )
    }

    fun selectiveCleanup(
        projectId: String? = null,
        olderThanMs: Long? = null,
        includePinned: Boolean = false,
        clearAll: Boolean = false,
        confirmed: Boolean = true,
    ): CleanupReport {
        val candidates = entries.filter { entry ->
            if (clearAll) {
                true
            } else {
                val matchesProject = projectId == null || entry.projectId == projectId
                val matchesAge = olderThanMs == null || entry.updatedAtMs < olderThanMs
                matchesProject && matchesAge
            }
        }

        val toRemove = if (includePinned) candidates else candidates.filter { !it.pinned }
        val preservedPinned = if (includePinned) 0 else candidates.count { it.pinned }
        val removedIds = toRemove.map { it.id }
        val freedBytes = toRemove.sumOf { (it.title.length + it.content.length).toLong() }

        if (confirmed && toRemove.isNotEmpty()) {
            entries.removeAll { it.id in removedIds }
            persistToDisk()
        }

        return CleanupReport(
            removedCount = toRemove.size,
            preservedPinnedCount = preservedPinned,
            removedIds = removedIds,
            freedBytesEstimate = freedBytes,
            previewOnly = !confirmed,
        )
    }

    fun countAll(): Int = if (privateMode) privateEntries.size else entries.size

    private fun computeExpiry(nowMs: Long, policy: RetentionPolicy): Long? {
        val days = policy.days ?: return null
        if (days <= 0) return nowMs
        return nowMs + days.toLong() * MILLIS_PER_DAY
    }

    private fun persistToDisk() {
        val file = storageFile ?: return
        file.parentFile?.mkdirs()
        val array = buildJsonArray {
            entries.forEach { entry ->
                add(
                    buildJsonObject {
                        put("id", entry.id)
                        put("projectId", entry.projectId)
                        entry.accountId?.let { put("accountId", it) }
                        put("scope", entry.scope.name)
                        put("type", entry.type.name)
                        put("title", entry.title)
                        put("content", entry.content)
                        put("pinned", entry.pinned)
                        put("createdAtMs", entry.createdAtMs)
                        put("updatedAtMs", entry.updatedAtMs)
                        entry.expiresAtMs?.let { put("expiresAtMs", it) }
                        entry.sourceMessageId?.let { put("sourceMessageId", it) }
                        put("revision", entry.revision)
                    }
                )
            }
        }
        file.writeText(array.toString())
    }

    private fun loadFromDisk() {
        val file = storageFile ?: return
        if (!file.exists()) return
        val text = file.readText().trim()
        if (text.isEmpty()) return
        val parsed = runCatching { json.parseToJsonElement(text).jsonArray }.getOrNull() ?: return
        entries.clear()
        parsed.forEach { element ->
            val obj = element.jsonObject
            entries.add(parseEntry(obj))
        }
    }

    private fun parseEntry(obj: JsonObject): MemoryEntry {
        return MemoryEntry(
            id = obj.getValue("id").jsonPrimitive.content,
            projectId = obj["projectId"]?.jsonPrimitive?.content ?: MemoryEntry.NO_PROJECT,
            accountId = obj["accountId"]?.jsonPrimitive?.content,
            scope = MemoryScope.valueOf(obj["scope"]?.jsonPrimitive?.content ?: MemoryScope.PROJECT.name),
            type = MemoryItemType.valueOf(obj["type"]?.jsonPrimitive?.content ?: MemoryItemType.MESSAGE.name),
            title = obj.getValue("title").jsonPrimitive.content,
            content = obj.getValue("content").jsonPrimitive.content,
            pinned = obj["pinned"]?.jsonPrimitive?.boolean ?: false,
            createdAtMs = obj.getValue("createdAtMs").jsonPrimitive.long,
            updatedAtMs = obj["updatedAtMs"]?.jsonPrimitive?.long ?: obj.getValue("createdAtMs").jsonPrimitive.long,
            expiresAtMs = obj["expiresAtMs"]?.jsonPrimitive?.longOrNull,
            sourceMessageId = obj["sourceMessageId"]?.jsonPrimitive?.content,
            revision = obj["revision"]?.jsonPrimitive?.int ?: 1,
        )
    }

    companion object {
        private const val MILLIS_PER_DAY = 86_400_000L
    }
}
