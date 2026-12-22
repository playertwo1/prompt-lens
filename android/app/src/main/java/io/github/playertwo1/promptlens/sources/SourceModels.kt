package io.github.playertwo1.promptlens.sources

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.history.Decoded
import io.github.playertwo1.promptlens.agent.history.SessionCodec
import io.github.playertwo1.promptlens.agent.history.long
import io.github.playertwo1.promptlens.agent.history.str
import io.github.playertwo1.promptlens.agent.history.strOrNull
import io.github.playertwo1.promptlens.agent.history.versioned
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Versão do contrato JSON de fonte vinculada, compartilhado com o desktop por docs/qa/evolucao-v1/fixtures. */
const val SOURCE_SCHEMA_VERSION = 1

/** Tipo de origem remota vinculada a um projeto. */
enum class SourceKind(val wire: String) {
    GitHub("github"),
    Drive("drive"),
    ;

    companion object {
        fun fromWire(value: String): SourceKind? = entries.firstOrNull { it.wire == value }
    }
}

/** Referência persistida de uma fonte vinculada a um projeto, sem tokens nem conteúdo. */
data class SourceRef(
    val id: String,
    val projectId: String,
    val kind: SourceKind,
    val account: AccountRef,
    val itemId: String,
    val name: String,
    val path: String? = null,
    val revision: String,
    val mimeType: String,
    val linkedAt: Long,
    val readAt: Long? = null,
    /** Repositório de origem, como aparece hoje para a pessoa. O vínculo usa [itemId], que não muda. */
    val container: String? = null,
    /** Branch em que a revisão foi escolhida. */
    val branch: String? = null,
)

/**
 * Estado tipado da leitura ou verificação de uma fonte externa.
 * Conteúdo vazio bem-sucedido usa [Ok] e nunca se confunde com erro.
 */
sealed interface SourceState {
    data object Ok : SourceState
    data class Offline(val copiaDe: Long? = null) : SourceState
    data object Revoked : SourceState
    data object Removed : SourceState
    data object NoAccess : SourceState
    data object Unsupported : SourceState
    data object TooLarge : SourceState
    data class RateLimited(val retryAfterSec: Long? = null) : SourceState
    data object ReauthRequired : SourceState
    data class Failed(val code: Int? = null, val reason: String? = null) : SourceState
}

/** Codec JSON versionado de [SourceRef]. Aceita campos extras e não interpreta versões futuras. */
object SourceCodec {
    fun encodeObject(source: SourceRef): JsonObject = buildJsonObject {
        put("schema", SOURCE_SCHEMA_VERSION)
        put("id", source.id)
        put("projectId", source.projectId)
        put("kind", source.kind.wire)
        put("account", SessionCodec.encodeAccount(source.account))
        put("itemId", source.itemId)
        put("name", source.name)
        if (source.path != null) put("path", source.path) else put("path", JsonNull)
        put("revision", source.revision)
        put("mimeType", source.mimeType)
        put("linkedAt", source.linkedAt)
        if (source.readAt != null) put("readAt", source.readAt) else put("readAt", JsonNull)
        source.container?.let { put("container", it) }
        source.branch?.let { put("branch", it) }
    }

    fun encode(source: SourceRef): String = encodeObject(source).toString()

    fun decode(text: String): Decoded<SourceRef> {
        val root = SessionCodec.parse(text) ?: return Decoded.Invalid
        return decode(root)
    }

    fun decode(root: JsonObject): Decoded<SourceRef> = versioned(root, SOURCE_SCHEMA_VERSION) { obj ->
        val kind = SourceKind.fromWire(obj.str("kind"))
            ?: throw IllegalArgumentException("tipo de fonte desconhecido")
        val path = when (val rawPath = obj["path"]) {
            null, JsonNull -> null
            is JsonPrimitive -> {
                require(rawPath.isString) { "campo path não é texto" }
                obj.strOrNull("path")
            }
            else -> throw IllegalArgumentException("campo path inválido")
        }
        val readAt = when (obj["readAt"]) {
            null, JsonNull -> null
            else -> obj.long("readAt")
        }
        SourceRef(
            id = obj.str("id"),
            projectId = obj.str("projectId"),
            kind = kind,
            account = SessionCodec.decodeAccount(obj.getValue("account") as JsonObject),
            itemId = obj.str("itemId"),
            name = obj.str("name"),
            path = path,
            revision = obj.str("revision"),
            mimeType = obj.str("mimeType"),
            linkedAt = obj.long("linkedAt"),
            readAt = readAt,
            container = obj.strOrNull("container"),
            branch = obj.strOrNull("branch"),
        )
    }
}
