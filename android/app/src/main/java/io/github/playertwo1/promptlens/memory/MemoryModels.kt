package io.github.playertwo1.promptlens.memory

enum class MemoryScope {
    GLOBAL,
    PROJECT,
}

enum class MemoryItemType {
    SESSION,
    MESSAGE,
    PROMPT,
    RULE,
    DECISION,
    TASK,
    SUMMARY,
    DOCUMENT_REF,
}

enum class RetentionPolicy(val days: Int?) {
    SESSION_ONLY(0),
    DAYS_7(7),
    DAYS_30(30),
    DAYS_90(90),
    MANUAL(null),
}

data class MemoryEntry(
    val id: String,
    val projectId: String = NO_PROJECT,
    val accountId: String? = null,
    val scope: MemoryScope = MemoryScope.PROJECT,
    val type: MemoryItemType = MemoryItemType.MESSAGE,
    val title: String,
    val content: String,
    val pinned: Boolean = false,
    val createdAtMs: Long,
    val updatedAtMs: Long = createdAtMs,
    val expiresAtMs: Long? = null,
    val sourceMessageId: String? = null,
    val revision: Int = 1,
) {
    companion object {
        const val NO_PROJECT = "__no_project__"
    }
}

data class MemorySearchQuery(
    val term: String = "",
    val projectId: String? = null,
    val scope: MemoryScope? = null,
    val type: MemoryItemType? = null,
    val pinnedOnly: Boolean = false,
    val fromMs: Long? = null,
    val toMs: Long? = null,
)

data class CleanupReport(
    val removedCount: Int,
    val preservedPinnedCount: Int,
    val removedIds: List<String>,
    val freedBytesEstimate: Long,
    val previewOnly: Boolean = false,
)
