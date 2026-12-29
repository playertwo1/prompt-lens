package io.github.playertwo1.promptlens.core

import java.util.Locale

/** Tipo de fonte indexada no mapa de contexto por tarefa (S19). */
enum class ContextSourceKind {
    RULE,
    DECISION,
    CODE,
    TEST,
    ROADMAP,
    EVIDENCE,
}

/** Disponibilidade de leitura de uma fonte no mapa (sem mover arquivos nem exigir acesso integral). */
enum class SourceAccess {
    ACCESSIBLE,
    PERMISSION_DENIED,
    MISSING,
}

/** Fonte lógica indexada com caminho, revisão, acesso e dependências. */
data class ContextSource(
    val id: String,
    val path: String,
    val kind: ContextSourceKind,
    val revision: String,
    val access: SourceAccess = SourceAccess.ACCESSIBLE,
    val tags: Set<String> = emptySet(),
    val dependencies: Set<String> = emptySet(),
    val topic: String? = null,
    val claim: String? = null,
    val contentSizeBytes: Int = 0,
    val cachedContent: String? = null,
)

/** Mapa lógico editável de fontes de um projeto (S19). */
data class ContextMap(
    val sources: List<ContextSource> = emptyList(),
    val pinnedIds: Set<String> = emptySet(),
    val excludedIds: Set<String> = emptySet(),
) {
    /** Adiciona ou substitui uma fonte pelo seu id. */
    fun upsert(source: ContextSource): ContextMap {
        val next = sources.filterNot { it.id == source.id } + source
        return copy(sources = next)
    }

    /** Remove uma fonte do mapa e limpa eventuais marcações manuais dela. */
    fun remove(sourceId: String): ContextMap = copy(
        sources = sources.filterNot { it.id == sourceId },
        pinnedIds = pinnedIds - sourceId,
        excludedIds = excludedIds - sourceId,
    )

    /** Atualiza o estado de acesso de uma fonte sem alterar os demais metadados. */
    fun updateAccess(sourceId: String, access: SourceAccess): ContextMap = copy(
        sources = sources.map { if (it.id == sourceId) it.copy(access = access) else it },
    )

    /** Força a inclusão manual de uma fonte na seleção. */
    fun pin(sourceId: String): ContextMap = copy(
        pinnedIds = pinnedIds + sourceId,
        excludedIds = excludedIds - sourceId,
    )

    /** Exclui manualmente uma fonte da seleção. */
    fun exclude(sourceId: String): ContextMap = copy(
        pinnedIds = pinnedIds - sourceId,
        excludedIds = excludedIds + sourceId,
    )

    /** Remove inclusão ou exclusão manual de uma fonte. */
    fun clearOverride(sourceId: String): ContextMap = copy(
        pinnedIds = pinnedIds - sourceId,
        excludedIds = excludedIds - sourceId,
    )
}

/** Pedido de seleção de contexto para uma tarefa específica. */
data class TaskContextQuery(
    val task: String,
    val keywords: Set<String> = emptySet(),
    val includeDependencies: Boolean = true,
)

/** Fonte incluída na seleção com explicação da inclusão e sem expor cache bloqueado. */
data class SelectedContextSource(
    val id: String,
    val path: String,
    val kind: ContextSourceKind,
    val revision: String,
    val reason: String,
    val content: String?,
    val sizeBytes: Int,
)

/** Fonte deixada de fora da seleção com justificativa. */
data class ExcludedContextSource(
    val id: String,
    val path: String,
    val reason: String,
)

/** Lacuna de acesso para fonte necessária à tarefa (nunca expõe conteúdo em cache). */
data class ContextAccessGap(
    val sourceId: String,
    val path: String,
    val access: SourceAccess,
    val reason: String,
)

/** Conflito detectado entre duas ou mais fontes sobre o mesmo assunto. */
data class ContextSourceConflict(
    val topic: String,
    val sourceIds: List<String>,
    val paths: List<String>,
    val claims: List<String>,
)

/** Comparação de tamanho entre a seleção por tarefa e o contexto integral indexado. */
data class ContextSizeMetrics(
    val selectedBytes: Int,
    val fullContextBytes: Int,
    val savedBytes: Int,
    val reductionPercent: Int,
)

/** Resultado completo da seleção de contexto para uma tarefa (S19 / CPS19). */
data class ContextSelection(
    val included: List<SelectedContextSource>,
    val excluded: List<ExcludedContextSource>,
    val gaps: List<ContextAccessGap>,
    val conflicts: List<ContextSourceConflict>,
    val sizeMetrics: ContextSizeMetrics,
)

private val TOKEN_SPLIT = Regex("[^\\p{L}\\p{Nd}]+")

private fun normalizeTokens(text: String): Set<String> = TOKEN_SPLIT.split(text.lowercase(Locale.ROOT))
    .filter { it.length >= 3 }
    .toSet()

private fun matchesTask(source: ContextSource, terms: Set<String>): Boolean {
    if (terms.isEmpty()) return false
    val sourceTerms = buildSet {
        source.tags.forEach { addAll(normalizeTokens(it)) }
        addAll(normalizeTokens(source.path))
        addAll(normalizeTokens(source.id))
        source.topic?.let { addAll(normalizeTokens(it)) }
    }
    return terms.any { term -> sourceTerms.any { it == term || it.contains(term) } }
}

private fun expandDependencies(
    seedReasons: MutableMap<String, String>,
    byId: Map<String, ContextSource>,
    excludedIds: Set<String>,
) {
    val queue = ArrayDeque(seedReasons.keys.toList())
    while (queue.isNotEmpty()) {
        val currentId = queue.removeFirst()
        val source = byId[currentId] ?: continue
        for (depId in source.dependencies) {
            if (depId in excludedIds || depId in seedReasons || depId !in byId) continue
            seedReasons[depId] = "Dependência de ${source.path}"
            queue.addLast(depId)
        }
    }
}

private fun detectConflicts(sources: List<ContextSource>): List<ContextSourceConflict> = sources
    .filter { !it.topic.isNullOrBlank() && !it.claim.isNullOrBlank() }
    .groupBy { it.topic!!.trim().lowercase(Locale.ROOT) }
    .values
    .mapNotNull { group ->
        val distinctClaims = group.map { it.claim!!.trim() }.distinct()
        if (distinctClaims.size <= 1) {
            null
        } else {
            ContextSourceConflict(
                topic = group.first().topic!!.trim(),
                sourceIds = group.map { it.id },
                paths = group.map { it.path },
                claims = distinctClaims,
            )
        }
    }

/**
 * Seleciona o menor conjunto de fontes do [map] que sustenta [query], seguindo dependências,
 * explicando inclusões/exclusões, sinalizando conflitos e registrando lacunas de acesso sem
 * nunca expor `cachedContent` de fontes sem permissão ou ausentes.
 */
fun selectContextForTask(map: ContextMap, query: TaskContextQuery): ContextSelection {
    val byId = map.sources.associateBy { it.id }
    val terms = query.keywords
        .flatMap { normalizeTokens(it) }
        .toSet()
        .ifEmpty { normalizeTokens(query.task) }

    val candidateReasons = linkedMapOf<String, String>()
    for (source in map.sources) {
        if (source.id in map.excludedIds) continue
        when {
            source.id in map.pinnedIds -> candidateReasons[source.id] = "Inclusão manual no mapa"
            matchesTask(source, terms) -> candidateReasons[source.id] = "Correspondência direta com a tarefa"
        }
    }
    if (query.includeDependencies) {
        expandDependencies(candidateReasons, byId, map.excludedIds)
    }

    val included = mutableListOf<SelectedContextSource>()
    val excluded = mutableListOf<ExcludedContextSource>()
    val gaps = mutableListOf<ContextAccessGap>()
    val accessibleIncludedSources = mutableListOf<ContextSource>()

    for (source in map.sources) {
        val reason = candidateReasons[source.id]
        if (reason == null) {
            val excludeReason = if (source.id in map.excludedIds) {
                "Excluída manualmente no mapa"
            } else {
                "Sem relação com a tarefa"
            }
            excluded += ExcludedContextSource(source.id, source.path, excludeReason)
        } else if (source.access == SourceAccess.ACCESSIBLE) {
            accessibleIncludedSources += source
            included += SelectedContextSource(
                id = source.id,
                path = source.path,
                kind = source.kind,
                revision = source.revision,
                reason = reason,
                content = source.cachedContent,
                sizeBytes = source.contentSizeBytes,
            )
        } else {
            val accessLabel = when (source.access) {
                SourceAccess.PERMISSION_DENIED -> "Sem permissão de leitura"
                SourceAccess.MISSING -> "Fonte ausente"
                SourceAccess.ACCESSIBLE -> ""
            }
            gaps += ContextAccessGap(
                sourceId = source.id,
                path = source.path,
                access = source.access,
                reason = "$accessLabel ($reason)",
            )
        }
    }

    val fullBytes = map.sources.sumOf { maxOf(0, it.contentSizeBytes) }
    val selectedBytes = included.sumOf { maxOf(0, it.sizeBytes) }
    val savedBytes = maxOf(0, fullBytes - selectedBytes)
    val reductionPercent = if (fullBytes <= 0) 0 else (savedBytes * 100) / fullBytes

    return ContextSelection(
        included = included,
        excluded = excluded,
        gaps = gaps,
        conflicts = detectConflicts(accessibleIncludedSources),
        sizeMetrics = ContextSizeMetrics(
            selectedBytes = selectedBytes,
            fullContextBytes = fullBytes,
            savedBytes = savedBytes,
            reductionPercent = reductionPercent,
        ),
    )
}
