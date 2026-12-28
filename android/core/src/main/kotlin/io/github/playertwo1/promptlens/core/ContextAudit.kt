package io.github.playertwo1.promptlens.core

import java.util.Locale

/** Estado de um caminho citado na documentação durante a auditoria somente leitura (S22). */
enum class AuditPathStatus {
    EXISTS,
    REMOVED,
    ACCESS_DENIED,
}

/** Classe de achado da auditoria de documentação e memória (S22). */
enum class AuditFindingKind {
    BROKEN_REFERENCE,
    VERSION_MISMATCH,
    DUPLICATE,
    SUPERSEDED_DECISION,
    ACCESS_GAP,
}

/** Prioridade do achado (menor [rank] = maior prioridade). */
enum class AuditSeverity(val rank: Int) {
    HIGH(1),
    MEDIUM(2),
    LOW(3),
}

/** Grau de confiança do achado reportado. */
enum class AuditConfidence {
    HIGH,
    MEDIUM,
    LOW,
}

/** Documento ou registro de memória submetido à auditoria somente leitura. */
data class AuditedDocument(
    val id: String,
    val path: String,
    val contentHash: String,
    val referencedPaths: List<String> = emptyList(),
    val citedVersion: String? = null,
    val topic: String? = null,
    val statement: String? = null,
    val updatedAtEpochMs: Long = 0L,
    val historical: Boolean = false,
    val supersededById: String? = null,
)

/** Snapshot somente leitura do estado do projeto para resolver caminhos e versões. */
data class AuditEnvironment(
    val currentVersion: String,
    val pathStatuses: Map<String, AuditPathStatus>,
)

/** Achado priorizado e rastreável com proposta de correção sem aplicação automática. */
data class AuditFinding(
    val kind: AuditFindingKind,
    val severity: AuditSeverity,
    val confidence: AuditConfidence,
    val documentIds: List<String>,
    val paths: List<String>,
    val summary: String,
    val impact: String,
    val suggestedFix: String,
)

/** Relatório somente leitura da auditoria (S22 / CPS22). */
data class ContextAuditReport(
    val findings: List<AuditFinding>,
    val preservedHistoricalIds: List<String>,
    val accessGaps: List<AuditFinding>,
    val readOnly: Boolean = true,
)

private fun auditReferences(
    doc: AuditedDocument,
    environment: AuditEnvironment,
    findings: MutableList<AuditFinding>,
    accessGaps: MutableList<AuditFinding>,
) {
    for (ref in doc.referencedPaths) {
        when (environment.pathStatuses[ref] ?: AuditPathStatus.REMOVED) {
            AuditPathStatus.EXISTS -> Unit
            AuditPathStatus.REMOVED -> {
                findings += AuditFinding(
                    kind = AuditFindingKind.BROKEN_REFERENCE,
                    severity = AuditSeverity.HIGH,
                    confidence = AuditConfidence.HIGH,
                    documentIds = listOf(doc.id),
                    paths = listOf(doc.path, ref),
                    summary = "Referência quebrada para arquivo removido: $ref",
                    impact = "Instrução aponta para caminho inexistente e pode induzir erro.",
                    suggestedFix = "Atualizar ou remover a referência a $ref em ${doc.path}.",
                )
            }
            AuditPathStatus.ACCESS_DENIED -> {
                val gap = AuditFinding(
                    kind = AuditFindingKind.ACCESS_GAP,
                    severity = AuditSeverity.MEDIUM,
                    confidence = AuditConfidence.HIGH,
                    documentIds = listOf(doc.id),
                    paths = listOf(doc.path, ref),
                    summary = "Sem permissão para verificar o caminho: $ref",
                    impact = "Não é possível confirmar se $ref está atualizado; não tratar como removido.",
                    suggestedFix = "Conceder acesso de leitura a $ref antes de concluir se a referência quebrou.",
                )
                findings += gap
                accessGaps += gap
            }
        }
    }
}

private fun auditDuplicates(activeDocs: List<AuditedDocument>, findings: MutableList<AuditFinding>) {
    activeDocs
        .filter { it.contentHash.isNotBlank() }
        .groupBy { it.contentHash }
        .values
        .filter { it.size > 1 }
        .forEach { group ->
            val canonical = group.maxBy { it.updatedAtEpochMs }
            findings += AuditFinding(
                kind = AuditFindingKind.DUPLICATE,
                severity = AuditSeverity.LOW,
                confidence = AuditConfidence.HIGH,
                documentIds = group.map { it.id },
                paths = group.map { it.path },
                summary = "Conteúdo duplicado entre ${group.joinToString(", ") { it.path }}",
                impact = "Cópias paralelas tendem a divergir em revisões futuras.",
                suggestedFix = "Manter ${canonical.path} como fonte canônica e referenciá-la nas demais cópias.",
            )
        }
}

private fun auditTopicConflicts(activeDocs: List<AuditedDocument>, findings: MutableList<AuditFinding>) {
    val byId = activeDocs.associateBy { it.id }
    val reportedPairs = mutableSetOf<Set<String>>()

    for (doc in activeDocs) {
        val newerId = doc.supersededById ?: continue
        val newer = byId[newerId]
        val pair = setOf(doc.id, newerId)
        if (reportedPairs.add(pair)) {
            findings += AuditFinding(
                kind = AuditFindingKind.SUPERSEDED_DECISION,
                severity = AuditSeverity.MEDIUM,
                confidence = AuditConfidence.HIGH,
                documentIds = listOfNotNull(doc.id, newer?.id ?: newerId),
                paths = listOfNotNull(doc.path, newer?.path),
                summary = "Decisão em ${doc.path} foi superada por ${newer?.path ?: newerId}",
                impact = "Manter duas regras vigentes gera ambiguidade sobre qual decisão prevalece.",
                suggestedFix = "Marcar ${doc.path} como documento histórico apontando para ${newer?.path ?: newerId}.",
            )
        }
    }

    activeDocs
        .filter { !it.topic.isNullOrBlank() && !it.statement.isNullOrBlank() }
        .groupBy { it.topic!!.trim().lowercase(Locale.ROOT) }
        .values
        .filter { group -> group.map { it.statement!!.trim() }.distinct().size > 1 }
        .forEach { group ->
            val ordered = group.sortedBy { it.updatedAtEpochMs }
            val older = ordered.first()
            val newer = ordered.last()
            val pair = setOf(older.id, newer.id)
            if (reportedPairs.add(pair)) {
                findings += AuditFinding(
                    kind = AuditFindingKind.SUPERSEDED_DECISION,
                    severity = AuditSeverity.MEDIUM,
                    confidence = AuditConfidence.MEDIUM,
                    documentIds = listOf(older.id, newer.id),
                    paths = listOf(older.path, newer.path),
                    summary = "Conflito no tópico '${newer.topic}': ${older.path} diverge de ${newer.path}",
                    impact = "Instruções concorrentes no mesmo assunto podem levar a implementações opostas.",
                    suggestedFix = "Revisar ${older.path} frente a ${newer.path} e arquivar a versão antiga como histórica.",
                )
            }
        }
}

/**
 * Executa auditoria somente leitura sobre [documents] contra [environment]:
 * aponta referências quebradas, versões divergentes, duplicatas e decisões superadas,
 * preserva documentos identificados como históricos e distingue falta de acesso de arquivo removido.
 */
fun auditDocumentation(
    documents: List<AuditedDocument>,
    environment: AuditEnvironment,
): ContextAuditReport {
    val historicalIds = documents.filter { it.historical }.map { it.id }
    val activeDocs = documents.filterNot { it.historical }

    val findings = mutableListOf<AuditFinding>()
    val accessGaps = mutableListOf<AuditFinding>()

    for (doc in activeDocs) {
        auditReferences(doc, environment, findings, accessGaps)
        val cited = doc.citedVersion
        if (cited != null && cited != environment.currentVersion) {
            findings += AuditFinding(
                kind = AuditFindingKind.VERSION_MISMATCH,
                severity = AuditSeverity.MEDIUM,
                confidence = AuditConfidence.HIGH,
                documentIds = listOf(doc.id),
                paths = listOf(doc.path),
                summary = "Versão divergente em ${doc.path}: citada=$cited, atual=${environment.currentVersion}",
                impact = "Documento pode descrever contrato ou comportamento desatualizado.",
                suggestedFix = "Reconferir ${doc.path} na versão ${environment.currentVersion} e atualizar a citação.",
            )
        }
    }

    auditDuplicates(activeDocs, findings)
    auditTopicConflicts(activeDocs, findings)

    val sortedFindings = findings.sortedWith(
        compareBy<AuditFinding> { it.severity.rank }.thenBy { it.kind.ordinal },
    )
    return ContextAuditReport(
        findings = sortedFindings,
        preservedHistoricalIds = historicalIds,
        accessGaps = accessGaps,
        readOnly = true,
    )
}
