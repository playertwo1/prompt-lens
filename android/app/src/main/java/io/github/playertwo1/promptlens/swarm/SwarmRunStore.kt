package io.github.playertwo1.promptlens.swarm

import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.writeFileAtomically
import java.io.File
import java.io.IOException
import java.security.MessageDigest

/** Execuções do enxame em disco, um arquivo por execução. Chamado fora da main thread. */
open class SwarmRunStore(private val dir: File) {
    private val variantsStore = RoutineVariantStore(File(dir, "variants/routine-variants.json"))

    open fun loadVariantsResult(): VariantLoadResult = variantsStore.loadResult()

    fun loadVariants(): List<RoutineVariant> = variantsStore.load()

    open fun saveVariants(variants: List<RoutineVariant>): Boolean = variantsStore.save(variants)

    /**
     * Execuções legíveis (congeladas para formato estático somente leitura) e quantas não puderam ser lidas.
     * Arquivos legados com estados ativos ou sem marcação `archived` são migrados no disco de forma idempotente;
     * arquivo ilegível ou de versão nova fica intacto.
     */
    fun load(): Pair<List<SwarmRun>, Int> {
        val decoded = dir.listFiles { file -> file.name.endsWith(SUFFIX) }.orEmpty().map { file ->
            try {
                val root = SessionCodec.parse(file.readText()) ?: return@map null
                val ok = SwarmCodec.decodeRunWithMigrationFlag(root) as? Decoded.Ok ?: return@map null
                val (frozen, migrated) = ok.value
                if (migrated) {
                    save(frozen)
                }
                frozen
            } catch (unreadable: IOException) {
                null
            }
        }
        return decoded.filterNotNull() to decoded.count { it == null }
    }

    fun save(run: SwarmRun): Boolean = try {
        writeFileAtomically(file(run.id), SwarmCodec.encodeRun(run).toByteArray(Charsets.UTF_8))
        true
    } catch (failure: IOException) {
        false
    }

    fun delete(id: String) {
        val target = file(id)
        target.delete()
        // Sobra de gravação interrompida também guarda o conteúdo.
        val legacyTmp = "${target.name}.tmp"
        val uniquePrefix = "${target.name}."
        dir.listFiles { file ->
            file.name == legacyTmp || (file.name.startsWith(uniquePrefix) && file.name.endsWith(".tmp"))
        }.orEmpty().forEach { it.delete() }
    }

    private fun file(id: String): File {
        val digest = MessageDigest.getInstance("SHA-256").digest(id.toByteArray(Charsets.UTF_8))
        return File(dir, digest.take(16).joinToString("") { "%02x".format(it) } + SUFFIX)
    }

    private companion object {
        const val SUFFIX = ".json"
    }
}
