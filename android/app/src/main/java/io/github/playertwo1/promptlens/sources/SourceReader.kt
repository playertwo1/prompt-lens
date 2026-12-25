package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import java.io.IOException
import java.security.GeneralSecurityException

/** Resultado da leitura verificável de uma fonte vinculada. */
data class SourceReadResult(
    val state: SourceState,
    val source: SourceRef,
    val content: String? = null,
    val truncated: Boolean = false,
    val warning: String? = null,
    val fromCache: Boolean = false,
    val revisionChanged: Boolean = false,
    val stale: Boolean = false,
    val discarded: Boolean = false,
) {
    /** Não expõe o conteúdo do documento em logs ou diagnósticos. */
    override fun toString(): String =
        "SourceReadResult(state=$state, sourceId=${source.id}, revision=${source.revision}, " +
            "fromCache=$fromCache, revisionChanged=$revisionChanged, stale=$stale, discarded=$discarded)"
}

/**
 * Orquestra leitura verificável de fontes com cache cifrado, detecção de mudança de revisão,
 * modo offline com escolha explícita (`allowStale`) e descarte por troca de conta (`epoch`).
 */
class SourceReader(
    /** Leitor da origem do vínculo, ou nulo quando o tipo não é atendido. */
    private val remote: (SourceRef) -> RemoteReader?,
    private val cache: SourceCache,
    private val store: SourceStore? = null,
    private val currentEpoch: (AccountRef) -> Long = { 0L },
    private val nowMs: () -> Long = { System.currentTimeMillis() },
) {
    private val commitLock = Any()

    /** Encerrar acesso ou vínculo e gravar uma leitura nunca se intercalam. */
    fun <T> exclusive(block: () -> T): T = synchronized(commitLock, block)

    /**
     * Lê a fonte comparando a revisão remota antes de reutilizar o cache.
     *
     * - Fonte revogada nunca entrega bytes.
     * - Sem rede, devolve [SourceState.Offline] com a data da cópia local (`copiaDe`) e só entrega o
     *   conteúdo quando `allowStale = true`.
     * - Se `currentEpoch()` mudar durante a operação, a resposta tardia é descartada sem gravar cache.
     */
    suspend fun read(source: SourceRef, allowStale: Boolean = false): SourceReadResult {
        if (cache.isRevoked(source)) {
            return SourceReadResult(state = SourceState.Revoked, source = source, content = null)
        }
        val reader = remote(source)
            ?: return SourceReadResult(state = SourceState.Unsupported, source = source, content = null)

        val startEpoch = currentEpoch(source.account)
        val metadataResult = reader.item(source)
        if (isEpochStale(source, startEpoch)) {
            return discarded(source)
        }

        return when (metadataResult) {
            is RemoteResult.Failure -> handleRemoteFailure(source, metadataResult.state, startEpoch, allowStale)
            is RemoteResult.Ok -> readWithMetadata(reader, source, metadataResult.value, startEpoch, allowStale)
        }
    }

    /** Confirma na origem que a fonte ainda pode ser usada, sem baixar o conteúdo. */
    suspend fun check(source: SourceRef): SourceState {
        if (cache.isRevoked(source)) return SourceState.Revoked
        val reader = remote(source) ?: return SourceState.Unsupported
        val startEpoch = currentEpoch(source.account)
        val state = when (val result = reader.item(source)) {
            is RemoteResult.Failure -> result.state
            is RemoteResult.Ok -> when {
                result.value.trashed -> SourceState.Removed
                !result.value.canDownload -> SourceState.NoAccess
                else -> SourceState.Ok
            }
        }
        // A conta pode ter saído enquanto a origem respondia.
        return exclusive {
            if (cache.isRevoked(source)) return@exclusive SourceState.Revoked
            if (isEpochStale(source, startEpoch)) return@exclusive SourceState.Failed(reason = EPOCH_CHANGED)
            block(source, state, startEpoch)
            state
        }
    }

    /** Revoga acesso a uma fonte específica e remove suas cópias locais. */
    fun revoke(source: SourceRef) {
        cache.markRevoked(source)
    }

    /** Revoga acesso a uma conta inteira e remove todas as suas cópias locais. */
    fun revokeAccount(account: AccountRef) {
        cache.markAccountRevoked(account)
    }

    private suspend fun readWithMetadata(
        reader: RemoteReader,
        source: SourceRef,
        meta: RemoteItem,
        startEpoch: Long,
        allowStale: Boolean,
    ): SourceReadResult {
        if (meta.trashed) {
            block(source, SourceState.Removed, startEpoch)
            return SourceReadResult(state = SourceState.Removed, source = source, content = null)
        }
        if (!meta.canDownload) {
            block(source, SourceState.NoAccess, startEpoch)
            return SourceReadResult(state = SourceState.NoAccess, source = source, content = null)
        }

        val remoteRevision = meta.effectiveRevision.ifBlank { source.revision }
        // Origem sem revisão: não há como provar que a cópia é a atual, então baixa de novo.
        val sameRevision = meta.effectiveRevision.isNotBlank() && meta.effectiveRevision == source.revision
        if (sameRevision) {
            val cached = cache.get(source, remoteRevision)
            if (cached != null) {
                if (isEpochStale(source, startEpoch)) return discarded(source)
                val updated = source.copy(readAt = nowMs(), container = meta.container ?: source.container)
                if (updated.container != source.container && !keepCopy(source, updated, cached, startEpoch)) return discarded(source)
                return SourceReadResult(
                    state = SourceState.Ok,
                    source = updated,
                    content = cached.content,
                    truncated = cached.truncated,
                    warning = cached.warning,
                    fromCache = true,
                    revisionChanged = false,
                )
            }
        }

        val effectiveMime = meta.mimeType.ifBlank { source.mimeType }
        val textResult = reader.text(source, meta)
        if (isEpochStale(source, startEpoch)) {
            return discarded(source)
        }

        return when (textResult) {
            is RemoteResult.Failure -> handleRemoteFailure(source, textResult.state, startEpoch, allowStale)
            is RemoteResult.Ok -> {
                if (cache.isRevoked(source)) {
                    return SourceReadResult(state = SourceState.Revoked, source = source, content = null)
                }
                val readTime = nowMs()
                val updatedSource = source.copy(
                    name = meta.name.ifBlank { source.name },
                    mimeType = effectiveMime,
                    revision = remoteRevision,
                    readAt = readTime,
                    container = meta.container ?: source.container,
                )
                val entry = CachedSourceEntry(
                    revision = updatedSource.revision,
                    content = textResult.value.text,
                    cachedAt = readTime,
                    truncated = textResult.value.truncated,
                    warning = textResult.value.warning,
                )
                if (!keepCopy(source, updatedSource, entry, startEpoch)) return discarded(source)
                SourceReadResult(
                    state = SourceState.Ok,
                    source = updatedSource,
                    content = textResult.value.text,
                    truncated = textResult.value.truncated,
                    warning = textResult.value.warning,
                    fromCache = false,
                    revisionChanged = !sameRevision,
                )
            }
        }
    }

    private fun handleRemoteFailure(
        source: SourceRef,
        failure: SourceState,
        startEpoch: Long,
        allowStale: Boolean,
    ): SourceReadResult {
        if (failure is SourceState.Offline) {
            // No GitHub a revisão é escolha da pessoa: a cópia de outra não a substitui.
            val cached = if (source.kind == SourceKind.GitHub) cache.get(source) else cache.getLatest(source)
            return if (cached != null) {
                SourceReadResult(
                    state = SourceState.Offline(copiaDe = cached.cachedAt),
                    source = source.copy(revision = cached.revision),
                    content = if (allowStale) cached.content else null,
                    truncated = if (allowStale) cached.truncated else false,
                    warning = if (allowStale) cached.warning else null,
                    fromCache = allowStale,
                    stale = allowStale,
                )
            } else {
                SourceReadResult(state = SourceState.Offline(copiaDe = null), source = source, content = null)
            }
        }
        block(source, failure, startEpoch)
        return SourceReadResult(state = failure, source = source, content = null)
    }

    /**
     * Guarda a leitura. Falso quando o acesso, o vínculo ou a revisão mudou enquanto a origem respondia, e então
     * nada é gravado. A cópia é só conveniência: disco cheio ou cofre fora do ar não derrubam a leitura.
     */
    private fun keepCopy(read: SourceRef, updated: SourceRef, entry: CachedSourceEntry, startEpoch: Long): Boolean = exclusive {
        if (isEpochStale(read, startEpoch) || cache.isRevoked(read)) return@exclusive false
        val links = store?.takeUnless { it.isReadOnly }
        val linked = links?.listFor(read.projectId)?.firstOrNull { it.id == read.id }
        if (links != null && linked?.revision != read.revision && linked?.revision != updated.revision) return@exclusive false
        try {
            cache.put(updated, entry)
            links?.replace(updated.projectId, updated.id, updated)
        } catch (_: IOException) {
            // Sem cópia: a próxima leitura baixa de novo.
        } catch (_: GeneralSecurityException) {
            // Idem.
        }
        true
    }

    /** Sem acesso confirmado pela origem, a cópia não pode mais ser usada, nem depois sem rede. */
    private fun block(source: SourceRef, state: SourceState, startEpoch: Long) {
        exclusive {
            if (isEpochStale(source, startEpoch) || cache.isRevoked(source)) return@exclusive
            when (state) {
                SourceState.Revoked, SourceState.ReauthRequired -> cache.markRevoked(source)
                SourceState.NoAccess, SourceState.Removed -> cache.purge(source)
                else -> Unit
            }
        }
    }

    private fun isEpochStale(source: SourceRef, startEpoch: Long): Boolean = currentEpoch(source.account) != startEpoch

    private fun discarded(source: SourceRef): SourceReadResult =
        SourceReadResult(
            state = SourceState.Failed(reason = EPOCH_CHANGED),
            source = source,
            content = null,
            discarded = true,
        )

    internal companion object {
        const val EPOCH_CHANGED = "account_epoch_changed"
    }
}
