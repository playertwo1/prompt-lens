package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.versioned
import java.io.File
import java.io.IOException
import java.nio.file.AtomicMoveNotSupportedException
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.map
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Estado de carregamento do arquivo de vínculos de fontes. */
sealed interface SourceStoreLoadState {
    data object Ready : SourceStoreLoadState
    data class FutureSchema(val version: Int) : SourceStoreLoadState
    data class RecoveredFromCorrupt(val backupFile: File) : SourceStoreLoadState

    /** Arquivo ilegível que não pôde ser preservado: nada é gravado por cima dele. */
    data object Unreadable : SourceStoreLoadState
}

/** Instantâneo reativo do [SourceStore]. */
data class SourceStoreState(
    val sources: List<SourceRef> = emptyList(),
    val loadState: SourceStoreLoadState = SourceStoreLoadState.Ready,
) {
    val isReadOnly: Boolean get() = loadState is SourceStoreLoadState.FutureSchema || loadState is SourceStoreLoadState.Unreadable
}

/** Lançada ao tentar gravar quando o arquivo pertence a uma versão futura do esquema. */
class SourceStoreReadOnlyException(val schemaVersion: Int?) :
    IllegalStateException("Arquivo de fontes somente leitura (versão ${schemaVersion ?: "ilegível"}).")

/**
 * Persistência versionada dos vínculos de fontes por projeto.
 *
 * - Gravação atômica via arquivo temporário e troca.
 * - Arquivo ilegível é preservado com sufixo `.ilegivel.N`, nunca apagado.
 * - Versão futura mantém o arquivo intacto em modo somente leitura.
 * - Nenhum token é gravado no arquivo.
 */
class SourceStore(
    private val file: File,
) {
    private val lock = Any()
    private val _state = MutableStateFlow(loadInitial())

    val state: StateFlow<SourceStoreState> = _state.asStateFlow()

    val isReadOnly: Boolean get() = _state.value.isReadOnly

    /** Lista apenas os vínculos do projeto informado; projeto A nunca enxerga vínculo de B. */
    fun listFor(projectId: String): List<SourceRef> =
        _state.value.sources.filter { it.projectId == projectId }

    /** Observa os vínculos de um projeto específico. */
    fun observeFor(projectId: String): Flow<List<SourceRef>> =
        state.map { snapshot -> snapshot.sources.filter { it.projectId == projectId } }

    /** Vincula ou atualiza uma fonte no seu projeto. */
    fun link(source: SourceRef) {
        synchronized(lock) {
            ensureWritable()
            val current = _state.value.sources
            val updated = current.filterNot { it.projectId == source.projectId && it.id == source.id } + source
            persist(updated)
            _state.value = _state.value.copy(sources = updated)
        }
    }

    /** Remove um vínculo de um projeto sem tocar em originais remotos. */
    fun unlink(projectId: String, sourceId: String): Boolean {
        synchronized(lock) {
            ensureWritable()
            val current = _state.value.sources
            val updated = current.filterNot { it.projectId == projectId && it.id == sourceId }
            if (updated.size == current.size) return false
            persist(updated)
            _state.value = _state.value.copy(sources = updated)
            return true
        }
    }

    /**
     * Substitui um vínculo existente de um projeto por outro de forma atômica. Com [expectedRevision], só troca
     * se o vínculo ainda estiver nela: uma leitura ou comparação antiga não desfaz uma escolha mais nova.
     */
    fun replace(projectId: String, oldSourceId: String, replacement: SourceRef, expectedRevision: String? = null): Boolean {
        require(replacement.projectId == projectId) {
            "Fonte substituta deve pertencer ao mesmo projeto."
        }
        synchronized(lock) {
            ensureWritable()
            val current = _state.value.sources
            val index = current.indexOfFirst { it.projectId == projectId && it.id == oldSourceId }
            if (index < 0) return false
            if (expectedRevision != null && current[index].revision != expectedRevision) return false
            val updated = current.toMutableList()
            updated[index] = replacement
            val deduplicated = updated.filterIndexed { i, item ->
                i == index || !(item.projectId == projectId && item.id == replacement.id)
            }
            persist(deduplicated)
            _state.value = _state.value.copy(sources = deduplicated)
            return true
        }
    }

    private fun ensureWritable() {
        val loadState = _state.value.loadState
        if (loadState is SourceStoreLoadState.FutureSchema) {
            throw SourceStoreReadOnlyException(loadState.version)
        }
        if (loadState is SourceStoreLoadState.Unreadable) throw SourceStoreReadOnlyException(null)
    }

    private fun loadInitial(): SourceStoreState {
        if (!file.exists()) {
            return SourceStoreState(emptyList(), SourceStoreLoadState.Ready)
        }
        val text = try {
            file.readText(Charsets.UTF_8)
        } catch (_: IOException) {
            // Pode ser uma falha passageira: o arquivo fica onde está e nada é gravado por cima dele.
            return SourceStoreState(loadState = SourceStoreLoadState.Unreadable)
        }
        val root = SessionCodec.parse(text)
        if (root == null) {
            return quarantined()
        }
        return when (val decoded = decodeStore(root)) {
            is Decoded.Ok -> SourceStoreState(decoded.value, SourceStoreLoadState.Ready)
            is Decoded.Future -> SourceStoreState(emptyList(), SourceStoreLoadState.FutureSchema(decoded.version))
            Decoded.Invalid -> {
                quarantined()
            }
        }
    }

    private fun quarantined(): SourceStoreState = SourceStoreState(
        loadState = try {
            SourceStoreLoadState.RecoveredFromCorrupt(quarantineCorruptFile())
        } catch (_: IOException) {
            SourceStoreLoadState.Unreadable
        },
    )

    private fun decodeStore(root: JsonObject): Decoded<List<SourceRef>> {
        var futureItemVersion: Int? = null
        val envelope = versioned(root, SOURCE_SCHEMA_VERSION) { obj ->
            val items = obj["sources"] as? JsonArray
                ?: throw IllegalArgumentException("campo sources ausente")
            buildList {
                for (element in items) {
                    val itemObj = element as? JsonObject
                        ?: throw IllegalArgumentException("item de fonte inválido")
                    when (val decoded = SourceCodec.decode(itemObj)) {
                        is Decoded.Ok -> add(decoded.value)
                        is Decoded.Future -> {
                            futureItemVersion = maxOf(futureItemVersion ?: 0, decoded.version)
                        }
                        Decoded.Invalid -> throw IllegalArgumentException("fonte inválida no arquivo")
                    }
                }
            }
        }
        if (futureItemVersion != null) {
            return Decoded.Future(futureItemVersion!!)
        }
        return envelope
    }

    private fun persist(sources: List<SourceRef>) {
        val parent = file.absoluteFile.parentFile
        if (parent != null && !(parent.isDirectory || parent.mkdirs() || parent.isDirectory)) {
            throw IOException("Não foi possível criar pasta de fontes: ${parent.path}")
        }
        val payload = buildJsonObject {
            put("schema", SOURCE_SCHEMA_VERSION)
            put(
                "sources",
                buildJsonArray {
                    sources.forEach { add(SourceCodec.encodeObject(it)) }
                },
            )
        }.toString()

        val tempFile = File.createTempFile("${file.name}.", ".tmp", parent)
        try {
            tempFile.writeText(payload, Charsets.UTF_8)
            moveAtomically(tempFile, file)
        } catch (error: Throwable) {
            tempFile.delete()
            throw error
        }
    }

    private fun quarantineCorruptFile(): File {
        val parent = file.absoluteFile.parentFile
        var index = 1
        var backup: File
        do {
            backup = File(parent, "${file.name}.ilegivel.$index")
            index++
        } while (backup.exists())

        try {
            moveAtomically(file, backup)
        } catch (_: IOException) {
            if (!file.renameTo(backup)) {
                throw IOException("Não foi possível preservar arquivo ilegível: ${file.name}")
            }
        }
        return backup
    }

    private fun moveAtomically(source: File, target: File) {
        try {
            Files.move(
                source.toPath(),
                target.toPath(),
                StandardCopyOption.REPLACE_EXISTING,
                StandardCopyOption.ATOMIC_MOVE,
            )
        } catch (_: AtomicMoveNotSupportedException) {
            Files.move(
                source.toPath(),
                target.toPath(),
                StandardCopyOption.REPLACE_EXISTING,
            )
        }
    }
}
