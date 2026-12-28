package io.github.playertwo1.promptlens.core

import java.util.Locale

/**
 * Escopo de validade de um item de conhecimento (S20). Quanto maior [priority], mais específico.
 * `TEMPORARY` tem precedência 0 para não sobrescrever regras permanentes (alinhado ao Rust).
 */
enum class KnowledgeScope(val priority: Int, val permanent: Boolean) {
    GLOBAL(priority = 1, permanent = true),
    PROJECT(priority = 2, permanent = true),
    FEATURE(priority = 3, permanent = true),
    RUN(priority = 4, permanent = false),
    TEMPORARY(priority = 0, permanent = false),
}

/** Item classificado por origem, data, projeto, validade e reutilização (S20.1). */
data class KnowledgeItem(
    val id: String,
    val topic: String,
    val content: String,
    val scope: KnowledgeScope,
    val origin: String,
    val createdAtEpochMs: Long,
    val projectId: String? = null,
    val featureId: String? = null,
    val runId: String? = null,
    val expiresAtEpochMs: Long? = null,
    val reusable: Boolean = scope.permanent,
    val active: Boolean = true,
) {
    /** Verdadeiro se o item possui prazo de retenção e já expirou em [nowEpochMs]. */
    fun isExpiredAt(nowEpochMs: Long): Boolean = expiresAtEpochMs != null && nowEpochMs >= expiresAtEpochMs
}

/** Consulta de contexto aplicável a um projeto, funcionalidade, execução e instante. */
data class ValidityQuery(
    val projectId: String,
    val featureId: String? = null,
    val runId: String? = null,
    val nowEpochMs: Long,
)

/** Divergência entre itens aplicáveis ao mesmo tópico, resolvida pelo escopo (S20.2). */
data class KnowledgeScopeConflict(
    val topic: String,
    val winnerId: String,
    val winnerScope: KnowledgeScope,
    val overriddenIds: List<String>,
    val sessionOnlyOverride: Boolean,
)

/** Prévia recalculada de validade do conhecimento sem promover ordens de sessão (S20 / CPS20). */
data class KnowledgeValidityPreview(
    val effectiveItems: List<KnowledgeItem>,
    val resolvedByTopic: Map<String, KnowledgeItem>,
    val conflicts: List<KnowledgeScopeConflict>,
    val expiredIds: List<String>,
    val inactiveIds: List<String>,
    val isolatedOutIds: List<String>,
)

/** Repositório imutável em memória para revisar, desativar e remover registros (S20.3). */
data class KnowledgeStore(
    val items: List<KnowledgeItem> = emptyList(),
) {
    /** Adiciona ou substitui um item preservando seu escopo original. */
    fun upsert(item: KnowledgeItem): KnowledgeStore = copy(
        items = items.filterNot { it.id == item.id } + item,
    )

    /** Desativa um item sem removê-lo; sua influência sai imediatamente da próxima prévia. */
    fun deactivate(itemId: String): KnowledgeStore = copy(
        items = items.map { if (it.id == itemId) it.copy(active = false) else it },
    )

    /** Reativa um item previamente desativado. */
    fun activate(itemId: String): KnowledgeStore = copy(
        items = items.map { if (it.id == itemId) it.copy(active = true) else it },
    )

    /** Remove definitivamente um item do repositório. */
    fun remove(itemId: String): KnowledgeStore = copy(
        items = items.filterNot { it.id == itemId },
    )

    /** Recalcula a prévia de conhecimento válido para [query]. */
    fun preview(query: ValidityQuery): KnowledgeValidityPreview = evaluateKnowledgeValidity(items, query)
}

private fun matchesScope(item: KnowledgeItem, query: ValidityQuery): Boolean = when (item.scope) {
    KnowledgeScope.GLOBAL -> true
    KnowledgeScope.PROJECT -> item.projectId == query.projectId
    KnowledgeScope.FEATURE ->
        item.projectId == query.projectId &&
            (item.featureId == null || item.featureId == query.featureId)
    KnowledgeScope.RUN ->
        item.projectId == query.projectId &&
            (item.runId == null || item.runId == query.runId)
    KnowledgeScope.TEMPORARY ->
        item.projectId == query.projectId &&
            (item.runId == null || item.runId == query.runId)
}

/**
 * Avalia quais itens valem para [query], mantendo isolamento estrito entre projetos,
 * descartando itens expirados ou desativados e resolvendo conflitos pelo escopo mais específico
 * sem promover ordens de execução/temporárias a regras permanentes.
 */
fun evaluateKnowledgeValidity(
    items: List<KnowledgeItem>,
    query: ValidityQuery,
): KnowledgeValidityPreview {
    val effective = mutableListOf<KnowledgeItem>()
    val expiredIds = mutableListOf<String>()
    val inactiveIds = mutableListOf<String>()
    val isolatedOutIds = mutableListOf<String>()

    for (item in items) {
        when {
            !item.active -> inactiveIds += item.id
            item.isExpiredAt(query.nowEpochMs) -> expiredIds += item.id
            !matchesScope(item, query) -> isolatedOutIds += item.id
            else -> effective += item
        }
    }

    val resolvedByTopic = linkedMapOf<String, KnowledgeItem>()
    val conflicts = mutableListOf<KnowledgeScopeConflict>()

    val grouped = effective.groupBy { it.topic.trim().lowercase(Locale.ROOT) }
    for ((_, group) in grouped) {
        val ordered = group.sortedWith(
            compareByDescending<KnowledgeItem> { it.scope.priority }
                .thenByDescending { it.createdAtEpochMs }
                .thenBy { it.id },
        )
        val winner = ordered.first()
        val displayTopic = winner.topic.trim()
        resolvedByTopic[displayTopic] = winner

        val distinctContents = ordered.map { it.content.trim() }.distinct()
        if (ordered.size > 1 && distinctContents.size > 1) {
            conflicts += KnowledgeScopeConflict(
                topic = displayTopic,
                winnerId = winner.id,
                winnerScope = winner.scope,
                overriddenIds = ordered.drop(1).map { it.id },
                sessionOnlyOverride = !winner.scope.permanent,
            )
        }
    }

    return KnowledgeValidityPreview(
        effectiveItems = effective,
        resolvedByTopic = resolvedByTopic,
        conflicts = conflicts,
        expiredIds = expiredIds,
        inactiveIds = inactiveIds,
        isolatedOutIds = isolatedOutIds,
    )
}
