package io.github.playertwo1.promptlens.swarm

import java.security.MessageDigest

enum class AuditVerdict {
    APPROVED,
    CHANGES_REQUESTED,
    PENDING,
}

data class AuditFinding(
    val filePath: String,
    val lineRange: String,
    val impact: String,
    val acceptanceCriterion: String,
    val description: String,
)

data class AuditReport(
    val verdict: AuditVerdict,
    val findings: List<AuditFinding> = emptyList(),
    val reproduced: List<String> = emptyList(),
    val declaredOnly: List<String> = emptyList(),
    val candidateHash: String = "",
)

sealed interface SwarmMergeResult {
    data class Merged(
        val candidateId: String,
        val mergedFiles: Map<String, String>,
        val auditReport: AuditReport,
    ) : SwarmMergeResult

    data class RejectedOutOfScope(
        val sliceId: String,
        val unauthorizedPaths: Set<String>,
    ) : SwarmMergeResult

    data class ConflictDetected(
        val conflictingPaths: Set<String>,
        val sliceIds: List<String>,
    ) : SwarmMergeResult

    data class AuditRejected(
        val report: AuditReport,
    ) : SwarmMergeResult
}

class SwarmIntegrator {

    suspend fun integrate(
        baseFiles: Map<String, String>,
        deliveries: List<SwarmDeliveryContract>,
        plan: SwarmPlan,
        auditor: suspend (candidateFiles: Map<String, String>, deliveries: List<SwarmDeliveryContract>) -> AuditReport,
    ): SwarmMergeResult {
        val sliceById = plan.slices.associateBy { it.id }

        // 1. Validate scope for each delivery
        for (delivery in deliveries) {
            val slice = sliceById[delivery.sliceId] ?: continue
            val touched = delivery.affectedFiles + delivery.proposedChanges.keys
            val unauthorized = touched.filterNot { path ->
                slice.writePaths.any { allowed -> path == allowed || path.startsWith("$allowed/") }
            }.toSet()
            if (unauthorized.isNotEmpty()) {
                return SwarmMergeResult.RejectedOutOfScope(
                    sliceId = delivery.sliceId,
                    unauthorizedPaths = unauthorized,
                )
            }
        }

        // 2. Detect conflicts between slices before merging
        val pathOwners = mutableMapOf<String, MutableList<String>>()
        for (delivery in deliveries) {
            for (path in delivery.proposedChanges.keys) {
                pathOwners.getOrPut(path) { mutableListOf() }.add(delivery.sliceId)
            }
        }
        val conflicts = pathOwners.filterValues { it.size > 1 }
        if (conflicts.isNotEmpty()) {
            return SwarmMergeResult.ConflictDetected(
                conflictingPaths = conflicts.keys,
                sliceIds = conflicts.values.flatten().distinct(),
            )
        }

        // 3. Build isolated candidate changeset
        val candidate = baseFiles.toMutableMap()
        for (delivery in deliveries) {
            candidate.putAll(delivery.proposedChanges)
        }
        val candidateHash = sha256Of(candidate)

        // 4. Independent audit gate
        val report = auditor(candidate, deliveries).copy(candidateHash = candidateHash)
        if (report.verdict != AuditVerdict.APPROVED) {
            return SwarmMergeResult.AuditRejected(report)
        }

        return SwarmMergeResult.Merged(
            candidateId = "cand-${candidateHash.take(12)}",
            mergedFiles = candidate,
            auditReport = report,
        )
    }

    private fun sha256Of(files: Map<String, String>): String {
        val digest = MessageDigest.getInstance("SHA-256")
        for (key in files.keys.sorted()) {
            digest.update(key.toByteArray(Charsets.UTF_8))
            digest.update(0)
            digest.update((files[key] ?: "").toByteArray(Charsets.UTF_8))
            digest.update(0)
        }
        return digest.digest().joinToString("") { "%02x".format(it) }
    }
}
