package io.github.playertwo1.promptlens.agent

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Armazena leituras de cota oficial e medições locais por conta.
 * - Agrupa leituras simultâneas para a mesma conta (sem emitir prompts pagos).
 * - Preserva o último valor conhecido com horário e marca como desatualizado se a atualização falhar.
 * - Propaga leituras com [QuotaWindow.sharedScope] entre contas da mesma organização/cota.
 * - Mantém medições locais separadas das cotas oficiais.
 */
class QuotaStore(
    private val clockMs: () -> Long = { System.currentTimeMillis() },
    private val staleAfterMs: Long = DEFAULT_STALE_AFTER_MS,
) {
    private val mutex = Mutex()
    private val inFlight = mutableMapOf<AccountRef, CompletableDeferred<AccountQuotaSnapshot?>>()

    private val _snapshots = MutableStateFlow<Map<AccountRef, AccountQuotaSnapshot>>(emptyMap())
    val snapshots: StateFlow<Map<AccountRef, AccountQuotaSnapshot>> = _snapshots.asStateFlow()

    private val _retryAfterUntilMs = MutableStateFlow<Map<AccountRef, Long>>(emptyMap())
    val retryAfterUntilMs: StateFlow<Map<AccountRef, Long>> = _retryAfterUntilMs.asStateFlow()

    fun snapshotFor(ref: AccountRef): AccountQuotaSnapshot? {
        val snap = _snapshots.value[ref] ?: return null
        val isTimeStale = (clockMs() - snap.fetchedAtEpochMs) > staleAfterMs
        return if (isTimeStale && !snap.isStale) snap.copy(isStale = true) else snap
    }

    fun isRetryAfterActive(ref: AccountRef): Boolean {
        val until = _retryAfterUntilMs.value[ref] ?: return false
        return clockMs() < until
    }

    fun retryAfterRemainingSec(ref: AccountRef): Long? {
        val until = _retryAfterUntilMs.value[ref] ?: return null
        val diff = until - clockMs()
        return if (diff > 0) (diff + 999) / 1000 else null
    }

    fun recordRateLimit(ref: AccountRef, retryAfterSec: Long?) {
        val waitSec = (retryAfterSec ?: DEFAULT_RETRY_AFTER_SEC).coerceAtLeast(1L)
        _retryAfterUntilMs.value = _retryAfterUntilMs.value + (ref to (clockMs() + waitSec * 1000L))
    }

    fun clearRateLimit(ref: AccountRef) {
        _retryAfterUntilMs.value = _retryAfterUntilMs.value - ref
    }

    /** Atualiza ou insere uma leitura conhecida (por exemplo, vinda de um adaptador ou teste). */
    fun putSnapshot(snapshot: AccountQuotaSnapshot) {
        val current = _snapshots.value.toMutableMap()
        val existing = current[snapshot.ref]
        val merged = snapshot.copy(
            localUsageCount = existing?.localUsageCount ?: snapshot.localUsageCount,
            localTokensEstimate = existing?.localTokensEstimate ?: snapshot.localTokensEstimate,
        )
        current[snapshot.ref] = merged

        // Compartilha janelas com sharedScope entre contas que já possuem leitura ou mesma organização
        val sharedWindows = merged.windows.filter { !it.sharedScope.isNullOrBlank() }
        if (sharedWindows.isNotEmpty()) {
            for ((otherRef, otherSnap) in current.toMap()) {
                if (otherRef == snapshot.ref) continue
                val sameOrg = snapshot.ref.organizationId != null &&
                    snapshot.ref.organizationId == otherRef.organizationId &&
                    snapshot.ref.providerId == otherRef.providerId
                val hasMatchingScope = otherSnap.windows.any { ow ->
                    sharedWindows.any { sw -> sw.sharedScope == ow.sharedScope }
                }
                if (sameOrg || hasMatchingScope) {
                    val updatedWindows = otherSnap.windows.map { ow ->
                        sharedWindows.firstOrNull { it.sharedScope == ow.sharedScope } ?: ow
                    }
                    current[otherRef] = otherSnap.copy(
                        windows = updatedWindows,
                        fetchedAtEpochMs = merged.fetchedAtEpochMs,
                        isStale = merged.isStale,
                    )
                }
            }
        }
        _snapshots.value = current
    }

    /** Registra uso local sem converter tokens locais em porcentagem oficial. */
    fun recordLocalUsage(ref: AccountRef, tokensEstimate: Long = 0L) {
        val current = _snapshots.value.toMutableMap()
        val existing = current[ref]
        if (existing != null) {
            current[ref] = existing.copy(
                localUsageCount = existing.localUsageCount + 1,
                localTokensEstimate = existing.localTokensEstimate + tokensEstimate.coerceAtLeast(0L),
            )
        } else {
            current[ref] = AccountQuotaSnapshot(
                ref = ref,
                windows = emptyList(),
                source = QuotaReadingSource.LocalEstimate,
                fetchedAtEpochMs = clockMs(),
                isStale = false,
                localUsageCount = 1,
                localTokensEstimate = tokensEstimate.coerceAtLeast(0L),
            )
        }
        _snapshots.value = current
    }

    /**
     * Consulta o adaptador sob demanda, agrupando chamadas simultâneas para a mesma conta.
     * Se falhar, conserva o último valor conhecido com [AccountQuotaSnapshot.isStale] = true.
     */
    suspend fun refresh(ref: AccountRef, adapter: AgentAdapter): AccountQuotaSnapshot? {
        val deferred: CompletableDeferred<AccountQuotaSnapshot?>
        var isOwner = false
        mutex.withLock {
            val active = inFlight[ref]
            if (active != null) {
                deferred = active
            } else {
                deferred = CompletableDeferred()
                inFlight[ref] = deferred
                isOwner = true
            }
        }
        if (!isOwner) return deferred.await()

        return try {
            val result = adapter.fetchQuota(ref)
            when (result) {
                is QuotaFetchResult.Available -> {
                    putSnapshot(result.snapshot)
                    val stored = _snapshots.value[ref]
                    deferred.complete(stored)
                    stored
                }
                QuotaFetchResult.Unavailable -> {
                    val prev = _snapshots.value[ref]
                    if (prev != null) {
                        val marked = prev.copy(isStale = true, error = "Indisponível")
                        _snapshots.value = _snapshots.value + (ref to marked)
                        deferred.complete(marked)
                        marked
                    } else {
                        deferred.complete(null)
                        null
                    }
                }
                is QuotaFetchResult.Failed -> {
                    val prev = _snapshots.value[ref]
                    if (prev != null) {
                        val marked = prev.copy(isStale = true, error = result.reason)
                        _snapshots.value = _snapshots.value + (ref to marked)
                        deferred.complete(marked)
                        marked
                    } else {
                        deferred.complete(null)
                        null
                    }
                }
            }
        } catch (t: Throwable) {
            val prev = _snapshots.value[ref]
            if (prev != null) {
                val marked = prev.copy(isStale = true, error = t.message ?: "Falha na atualização")
                _snapshots.value = _snapshots.value + (ref to marked)
            }
            deferred.complete(_snapshots.value[ref])
            _snapshots.value[ref]
        } finally {
            mutex.withLock {
                inFlight.remove(ref)
            }
        }
    }

    fun forgetAccount(ref: AccountRef) {
        _snapshots.value = _snapshots.value - ref
        _retryAfterUntilMs.value = _retryAfterUntilMs.value - ref
    }

    companion object {
        const val DEFAULT_STALE_AFTER_MS = 5 * 60 * 1000L
        const val DEFAULT_RETRY_AFTER_SEC = 60L
    }
}
