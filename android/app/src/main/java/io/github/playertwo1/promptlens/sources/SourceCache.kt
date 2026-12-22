package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.flag
import io.github.playertwo1.promptlens.agent.history.long
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.strOrNull
import java.io.File
import java.io.IOException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.security.MessageDigest
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Contrato de cifragem injetado para proteger cópias locais no cache de fontes. */
interface SourceCipher {
    fun seal(plain: ByteArray): ByteArray
    fun open(sealed: ByteArray): ByteArray
}

/** Entrada descriptografada armazenada no [SourceCache]. */
data class CachedSourceEntry(
    val revision: String,
    val content: String,
    val cachedAt: Long,
    val truncated: Boolean = false,
    val warning: String? = null,
) {
    /** Não expõe o conteúdo do documento em logs ou diagnósticos. */
    override fun toString(): String =
        "CachedSourceEntry(revision=$revision, cachedAt=$cachedAt, truncated=$truncated, bytes=${content.toByteArray(Charsets.UTF_8).size})"
}

/**
 * Cache local isolado por `(projeto, conta, itemId, revisão)` com conteúdo cifrado via [SourceCipher].
 *
 * - Usa hashes SHA-256 nos nomes de pasta e arquivo e verifica contenção canônica contra travessia.
 * - Impõe teto por item e teto total com remoção dos registros mais antigos.
 * - Bloqueia leitura de fontes ou contas marcadas como revogadas.
 */
class SourceCache(
    private val baseDir: File,
    private val cipher: SourceCipher,
    private val maxItemBytes: Long = DEFAULT_MAX_ITEM_BYTES,
    private val maxTotalBytes: Long = DEFAULT_MAX_TOTAL_BYTES,
) {
    private val lock = Any()
    private val revokedAccounts = mutableSetOf<String>()
    private val revokedSources = mutableSetOf<String>()

    init {
        require(maxItemBytes > 0L) { "maxItemBytes deve ser positivo" }
        require(maxTotalBytes >= maxItemBytes) { "maxTotalBytes deve ser maior ou igual a maxItemBytes" }
    }

    /** Grava cópia cifrada para a revisão da fonte. Retorna false se exceder o teto ou se estiver revogada. */
    fun put(source: SourceRef, entry: CachedSourceEntry): Boolean {
        synchronized(lock) {
            if (isRevoked(source)) return false
            val plain = encodeEntry(entry).toByteArray(Charsets.UTF_8)
            if (plain.size.toLong() > maxItemBytes) return false
            val sealed = cipher.seal(plain)
            if (sealed.size.toLong() > maxTotalBytes) return false

            val target = entryFile(source.account, source.projectId, source.cacheItem, entry.revision)
            val parent = target.parentFile
            if (parent != null && !(parent.isDirectory || parent.mkdirs() || parent.isDirectory)) {
                throw IOException("Não foi possível criar pasta de cache de fontes.")
            }

            evictToFit(sealed.size.toLong(), excluding = target)
            writeAtomically(target, sealed)
            return true
        }
    }

    /** Lê a cópia cifrada da revisão exata. Retorna null se não existir, estiver corrompida ou revogada. */
    fun get(source: SourceRef, revision: String = source.revision): CachedSourceEntry? {
        synchronized(lock) {
            if (isRevoked(source)) return null
            val target = entryFile(source.account, source.projectId, source.cacheItem, revision)
            return readEntryFile(target)
        }
    }

    /** Lê a cópia mais recente disponível para a fonte (qualquer revisão), bloqueando se revogada. */
    fun getLatest(source: SourceRef): CachedSourceEntry? {
        synchronized(lock) {
            if (isRevoked(source)) return null
            val dir = itemDir(source.account, source.projectId, source.cacheItem)
            if (!dir.isDirectory) return null
            val files = dir.listFiles()?.filter { it.isFile && it.name.endsWith(FILE_SUFFIX) }.orEmpty()
            return files.mapNotNull { readEntryFile(it) }.maxByOrNull { it.cachedAt }
        }
    }

    /** Verifica se uma fonte ou sua conta foi marcada como revogada. */
    fun isRevoked(source: SourceRef): Boolean = synchronized(lock) {
        accountKey(source.account) in revokedAccounts || sourceKey(source) in revokedSources
    }

    /** Marca uma fonte como revogada e remove imediatamente suas cópias em disco. */
    fun markRevoked(source: SourceRef) {
        synchronized(lock) {
            revokedSources.add(sourceKey(source))
            purgeLocked(source)
        }
    }

    /** Marca uma conta como revogada e remove imediatamente todas as suas cópias em disco. */
    fun markAccountRevoked(account: AccountRef) {
        synchronized(lock) {
            revokedAccounts.add(accountKey(account))
            purgeAccountLocked(account)
        }
    }

    /** Limpa o bloqueio de revogação após nova autorização explícita. */
    fun clearRevoked(source: SourceRef) {
        synchronized(lock) {
            revokedSources.remove(sourceKey(source))
            revokedAccounts.remove(accountKey(source.account))
        }
    }

    /** Remove todas as revisões em cache de uma fonte específica. */
    fun purge(source: SourceRef) {
        synchronized(lock) {
            purgeLocked(source)
        }
    }

    /** Remove todas as cópias em cache pertencentes a uma conta. */
    fun purgeAccount(account: AccountRef) {
        synchronized(lock) {
            purgeAccountLocked(account)
        }
    }

    /** Tamanho total em bytes atualmente ocupado no cache. */
    fun totalBytes(): Long = synchronized(lock) {
        allCacheFiles().sumOf { it.length() }
    }

    /** Resolve e valida que o arquivo de entrada permanece estritamente dentro de [baseDir]. */
    internal fun entryFile(account: AccountRef, projectId: String, itemId: String, revision: String): File {
        val dir = itemDir(account, projectId, itemId)
        val fileName = "${sha256(revision)}$FILE_SUFFIX"
        return resolveContained(dir, fileName)
    }

    /** Valida um caminho relativo arbitrário contra travessia de diretórios dentro de [baseDir]. */
    internal fun resolveSafeRelative(relativePath: String): File {
        require(relativePath.isNotBlank() && !relativePath.contains('\u0000')) {
            "Caminho inválido no cache."
        }
        return resolveContained(baseDir, relativePath)
    }

    private fun itemDir(account: AccountRef, projectId: String, itemId: String): File {
        val accountDir = resolveContained(baseDir, sha256(accountKey(account)))
        val projectDir = resolveContained(accountDir, sha256(projectId))
        return resolveContained(projectDir, sha256(itemId))
    }

    private fun resolveContained(parent: File, child: String): File {
        val rootCanonical = baseDir.canonicalFile
        val candidate = File(parent, child).canonicalFile
        val prefix = rootCanonical.path + File.separator
        require(candidate.path.startsWith(prefix)) {
            "Travessia de diretório bloqueada no cache de fontes."
        }
        return candidate
    }

    private fun purgeLocked(source: SourceRef) {
        val dir = itemDir(source.account, source.projectId, source.cacheItem)
        if (dir.exists()) {
            dir.deleteRecursively()
        }
    }

    private fun purgeAccountLocked(account: AccountRef) {
        val dir = resolveContained(baseDir, sha256(accountKey(account)))
        if (dir.exists()) {
            dir.deleteRecursively()
        }
    }

    private fun readEntryFile(file: File): CachedSourceEntry? {
        if (!file.isFile) return null
        return try {
            val sealed = file.readBytes()
            val plain = cipher.open(sealed).toString(Charsets.UTF_8)
            decodeEntry(plain)
        } catch (_: Throwable) {
            null
        }
    }

    private fun evictToFit(incomingBytes: Long, excluding: File) {
        val existing = allCacheFiles()
            .filter { it.canonicalPath != excluding.canonicalPath }
            .sortedBy { it.lastModified() }
        var total = existing.sumOf { it.length() }
        for (candidate in existing) {
            if (total + incomingBytes <= maxTotalBytes) break
            val size = candidate.length()
            if (candidate.delete()) {
                total -= size
            }
        }
    }

    private fun allCacheFiles(): List<File> {
        if (!baseDir.exists()) return emptyList()
        return baseDir.walkTopDown()
            .filter { it.isFile && it.name.endsWith(FILE_SUFFIX) }
            .toList()
    }

    private fun writeAtomically(target: File, data: ByteArray) {
        val parent = target.parentFile
        val tmp = File.createTempFile("src-", ".tmp", parent)
        try {
            tmp.writeBytes(data)
            try {
                Files.move(
                    tmp.toPath(),
                    target.toPath(),
                    StandardCopyOption.REPLACE_EXISTING,
                    StandardCopyOption.ATOMIC_MOVE,
                )
            } catch (_: AtomicMoveNotSupportedException) {
                Files.move(tmp.toPath(), target.toPath(), StandardCopyOption.REPLACE_EXISTING)
            }
        } catch (error: Throwable) {
            tmp.delete()
            throw error
        }
    }

    private fun encodeEntry(entry: CachedSourceEntry): String = buildJsonObject {
        put("revision", entry.revision)
        put("content", entry.content)
        put("cachedAt", entry.cachedAt)
        put("truncated", entry.truncated)
        if (entry.warning != null) put("warning", entry.warning) else put("warning", JsonNull)
    }.toString()

    private fun decodeEntry(text: String): CachedSourceEntry? {
        val obj = SessionCodec.parse(text) ?: return null
        return try {
            CachedSourceEntry(
                revision = obj.str("revision"),
                content = obj.str("content"),
                cachedAt = obj.long("cachedAt"),
                truncated = obj.flag("truncated"),
                warning = obj.strOrNull("warning"),
            )
        } catch (_: RuntimeException) {
            null
        }
    }

    private fun accountKey(account: AccountRef): String =
        "${account.providerId}\u0000${account.accountId}\u0000${account.organizationId.orEmpty()}"

    private fun sourceKey(source: SourceRef): String =
        "${accountKey(source.account)}\u0000${source.projectId}\u0000${source.cacheItem}"

    /** No GitHub o item é o repositório: o caminho separa os arquivos dele. */
    private val SourceRef.cacheItem: String get() = if (path == null) itemId else "$itemId\u0000$path"

    private fun sha256(value: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(value.toByteArray(Charsets.UTF_8))
        return buildString(digest.size * 2) {
            for (byte in digest) {
                append(HEX[(byte.toInt() ushr 4) and 0x0F])
                append(HEX[byte.toInt() and 0x0F])
            }
        }
    }

    companion object {
        const val DEFAULT_MAX_ITEM_BYTES = 512L * 1024L
        const val DEFAULT_MAX_TOTAL_BYTES = 16L * 1024L * 1024L
        private const val FILE_SUFFIX = ".enc"
        private val HEX = "0123456789abcdef".toCharArray()
    }
}
