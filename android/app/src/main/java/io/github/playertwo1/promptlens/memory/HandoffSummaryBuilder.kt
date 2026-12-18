package io.github.playertwo1.promptlens.memory

data class HandoffPackage(
    val sourceConversationId: String,
    val sourceProvider: String,
    val targetProvider: String,
    val objective: String,
    val decisions: List<String>,
    val relevantFiles: List<String>,
    val pendingTasks: List<String>,
    val sanitized: Boolean = true,
)

data class HandoffPreview(
    val handoffPackage: HandoffPackage,
    val excludedUnapprovedAttachments: List<String>,
    val confirmed: Boolean = false,
)

data class HandoffResult(
    val sent: Boolean,
    val handoffPackage: HandoffPackage?,
    val sourcePreserved: Boolean = true,
    val reason: String? = null,
)

class HandoffSummaryBuilder {
    fun buildPreview(
        sourceConversationId: String,
        sourceProvider: String,
        targetProvider: String,
        objective: String,
        decisions: List<String> = emptyList(),
        relevantFiles: List<String> = emptyList(),
        pendingTasks: List<String> = emptyList(),
        unapprovedAttachments: List<String> = emptyList(),
    ): HandoffPreview {
        val approvedSet = unapprovedAttachments.toSet()
        val filteredFiles = relevantFiles
            .filterNot { it in approvedSet }
            .map { SecretSanitizer.sanitize(it) }

        val pkg = HandoffPackage(
            sourceConversationId = sourceConversationId,
            sourceProvider = sourceProvider,
            targetProvider = targetProvider,
            objective = SecretSanitizer.sanitize(objective),
            decisions = decisions.map { SecretSanitizer.sanitize(it) },
            relevantFiles = filteredFiles,
            pendingTasks = pendingTasks.map { SecretSanitizer.sanitize(it) },
            sanitized = true,
        )

        return HandoffPreview(
            handoffPackage = pkg,
            excludedUnapprovedAttachments = unapprovedAttachments,
            confirmed = false,
        )
    }

    fun dispatch(
        preview: HandoffPreview,
        confirmed: Boolean,
        onSend: (HandoffPackage) -> Unit,
    ): HandoffResult {
        if (!confirmed) {
            return HandoffResult(
                sent = false,
                handoffPackage = null,
                sourcePreserved = true,
                reason = "confirmation_required",
            )
        }
        onSend(preview.handoffPackage)
        return HandoffResult(
            sent = true,
            handoffPackage = preview.handoffPackage,
            sourcePreserved = true,
        )
    }
}
