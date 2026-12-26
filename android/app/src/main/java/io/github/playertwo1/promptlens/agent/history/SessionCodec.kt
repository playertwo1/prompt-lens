package io.github.playertwo1.promptlens.agent.history

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ChatMessage
import io.github.playertwo1.promptlens.agent.ChatSession
import io.github.playertwo1.promptlens.agent.MessageAttachment
import io.github.playertwo1.promptlens.agent.MessageState
import io.github.playertwo1.promptlens.skills.InstructionOriginCodec
import io.github.playertwo1.promptlens.skills.InterviewCodec
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import java.text.Normalizer
import java.util.Locale

/** Versão do contrato JSON de sessão, compartilhado com o desktop por docs/qa/evolucao-v1/fixtures. */
const val SESSION_SCHEMA_VERSION = 1

/** Resultado da leitura de um registro versionado. */
sealed interface Decoded<out T> {
    data class Ok<T>(val value: T) : Decoded<T>
    data class Future(val version: Int) : Decoded<Nothing>
    data object Invalid : Decoded<Nothing>
}

/**
 * Sessão em JSON versionado. Só entra o que serve para continuar: texto mascarado, autoria, ordem, destino e
 * referência dos anexos, skill e decisões. Ficam de fora tokens, conteúdo de anexo, autonomia, aprovações e fila de efeitos.
 */
object SessionCodec {
    private val json = Json { ignoreUnknownKeys = true }

    /** Metadados da sessão, sem as mensagens (gravadas uma a uma). */
    fun encodeMeta(session: ChatSession): String = buildJsonObject {
        put("schema", SESSION_SCHEMA_VERSION)
        put("id", session.id)
        put("title", session.title)
        put("createdAt", session.createdAt)
        put("updatedAt", session.updatedAt)
        put("projectId", session.projectId)
        put("projectName", session.projectName)
        put("account", encodeAccount(session.account))
        put("accountName", session.accountName)
        put("modelId", session.modelId)
        put("modelName", session.modelName)
        put("favorite", session.favorite)
        session.skill?.let { put("skill", InterviewCodec.encodeSkill(it)) }
        if (session.skillOnce) put("skillOnce", true)
        if (session.skillPinned) put("skillPinned", true)
        session.interview?.let { put("interview", InterviewCodec.encode(it)) }
        if (session.origins.isNotEmpty()) put("origins", InstructionOriginCodec.encode(session.origins))
    }.toString()

    fun decodeMeta(text: String): Decoded<ChatSession> {
        val root = parse(text) ?: return Decoded.Invalid
        return versioned(root, SESSION_SCHEMA_VERSION) { decodeMeta(it) }
    }

    /** Contrato inteiro: metadados e, se houver, a lista `messages`. */
    fun decodeFull(root: JsonObject): Decoded<ChatSession> = versioned(root, SESSION_SCHEMA_VERSION) { obj ->
        val messages = (obj["messages"] as? JsonArray).orEmpty()
            .map { it as JsonObject }
            .sortedBy { it.long("seq") }
            .map(::messageFrom)
        decodeMeta(obj).copy(messages = messages, loaded = true)
    }

    private fun decodeMeta(obj: JsonObject): ChatSession {
        val updatedAt = obj.long("updatedAt")
        return ChatSession(
            id = obj.str("id"),
            title = obj.str("title"),
            account = decodeAccount(obj.getValue("account") as JsonObject),
            accountName = obj.str("accountName"),
            modelId = obj.str("modelId"),
            modelName = obj.str("modelName"),
            messages = emptyList(),
            revision = 0L,
            activeRequestId = null,
            updatedAt = updatedAt,
            createdAt = obj.long("createdAt"),
            projectId = obj.strOrNull("projectId"),
            projectName = obj.strOrNull("projectName"),
            favorite = obj.flag("favorite"),
            loaded = false,
            skill = (obj["skill"] as? JsonObject)?.let(InterviewCodec::decodeSkill),
            skillOnce = obj.flag("skillOnce"),
            skillPinned = obj.flag("skillPinned"),
            // Registro de decisões ilegível invalida a conversa inteira: ela fica guardada, sem ser regravada sem ele.
            interview = (obj["interview"] as? JsonObject)?.let { (InterviewCodec.decode(it) as Decoded.Ok).value },
            origins = (obj["origins"] as? JsonArray)?.let(InstructionOriginCodec::decode).orEmpty(),
        )
    }

    fun encodeMessage(message: ChatMessage): String = buildJsonObject {
        put("id", message.id)
        put("role", if (message.role == AgentRole.User) "user" else "assistant")
        put("text", message.text)
        put("state", encodeState(message.state))
        (message.state as? MessageState.Failed)?.let { put("failure", encodeFailure(it.failure)) }
        if (message.state == MessageState.Cancelled(byAccountDisconnect = true)) put("byDisconnect", true)
        put("requestId", message.requestId)
        put("truncated", message.truncated)
        put("createdAt", message.createdAt)
        if (message.attachments.isNotEmpty()) {
            put(
                "attachments",
                buildJsonArray {
                    message.attachments.forEach {
                        add(
                            buildJsonObject {
                                put("name", it.name)
                                put("bytes", it.bytes)
                            },
                        )
                    }
                },
            )
        }
    }.toString()

    fun decodeMessage(text: String): ChatMessage? = try {
        parse(text)?.let(::messageFrom)
    } catch (invalid: RuntimeException) {
        null
    }

    private fun messageFrom(obj: JsonObject) = ChatMessage(
        id = obj.str("id"),
        role = when (obj.str("role")) {
            "user" -> AgentRole.User
            "assistant" -> AgentRole.Assistant
            else -> throw IllegalArgumentException("autoria desconhecida")
        },
        text = obj.str("text"),
        state = decodeState(obj),
        requestId = obj.strOrNull("requestId"),
        truncated = obj.flag("truncated"),
        attachments = (obj["attachments"] as? JsonArray).orEmpty().map { item ->
            (item as JsonObject).let { MessageAttachment(it.str("name"), it.long("bytes")) }
        },
        createdAt = obj.long("createdAt"),
    )

    /** Rótulo do estado, também usado na coluna de lista. */
    fun encodeState(state: MessageState): String = when (state) {
        MessageState.Sending -> "sending"
        MessageState.Streaming -> "streaming"
        MessageState.Cancelling -> "cancelling"
        MessageState.Completed -> "completed"
        is MessageState.Failed -> "failed"
        is MessageState.Cancelled -> "cancelled"
        MessageState.Uncertain -> "uncertain"
        MessageState.Interrupted -> "interrupted"
    }

    /** Pedido que estava em andamento quando o processo acabou volta como interrompido, nunca como ativo. */
    fun decodeState(label: String?): MessageState? = when (label) {
        "completed" -> MessageState.Completed
        "sending", "streaming", "cancelling", "interrupted" -> MessageState.Interrupted
        "uncertain" -> MessageState.Uncertain
        "cancelled" -> MessageState.Cancelled(byAccountDisconnect = false)
        "failed" -> MessageState.Failed(AgentFailure.Unexpected)
        else -> null
    }

    private fun decodeState(obj: JsonObject): MessageState = when (val base = decodeState(obj.str("state"))) {
        is MessageState.Failed -> MessageState.Failed(decodeFailure(obj.strOrNull("failure")))
        is MessageState.Cancelled -> MessageState.Cancelled(obj.flag("byDisconnect"))
        null -> MessageState.Uncertain
        else -> base
    }

    private fun encodeFailure(failure: AgentFailure): String = when (failure) {
        AgentFailure.ReauthRequired -> "reauth"
        is AgentFailure.Forbidden -> "forbidden"
        is AgentFailure.UsageLimit -> "usage-limit"
        AgentFailure.Offline -> "offline"
        AgentFailure.ServiceUnavailable -> "service"
        AgentFailure.StorageUnavailable -> "storage"
        AgentFailure.ModelUnavailable -> "model"
        AgentFailure.Refused -> "refused"
        AgentFailure.OutputLimit -> "output-limit"
        AgentFailure.RequestTooLarge -> "too-large"
        else -> "unexpected"
    }

    private fun decodeFailure(label: String?): AgentFailure = when (label) {
        "reauth" -> AgentFailure.ReauthRequired
        "forbidden" -> AgentFailure.Forbidden("")
        "usage-limit" -> AgentFailure.UsageLimit(null, null)
        "offline" -> AgentFailure.Offline
        "service" -> AgentFailure.ServiceUnavailable
        "storage" -> AgentFailure.StorageUnavailable
        "model" -> AgentFailure.ModelUnavailable
        "refused" -> AgentFailure.Refused
        "output-limit" -> AgentFailure.OutputLimit
        "too-large" -> AgentFailure.RequestTooLarge
        else -> AgentFailure.Unexpected
    }

    fun encodeAccount(ref: AccountRef): JsonObject = buildJsonObject {
        put("provider", ref.providerId)
        put("account", ref.accountId)
        put("organization", ref.organizationId)
    }

    fun decodeAccount(obj: JsonObject): AccountRef = AccountRef(obj.str("provider"), obj.str("account"), obj.strOrNull("organization"))

    fun parse(text: String): JsonObject? = try {
        json.parseToJsonElement(text) as? JsonObject
    } catch (invalid: Exception) {
        null
    }
}

/** Lê um objeto com `schema`. Versão maior não é interpretada; campo ausente ou de tipo errado invalida. */
internal fun <T> versioned(root: JsonObject, supported: Int, read: (JsonObject) -> T): Decoded<T> {
    val version = (root["schema"] as? JsonPrimitive)?.takeIf { !it.isString }?.longOrNull?.toInt() ?: return Decoded.Invalid
    if (version > supported) return Decoded.Future(version)
    if (version < 1) return Decoded.Invalid
    return try {
        Decoded.Ok(read(root))
    } catch (invalid: RuntimeException) {
        Decoded.Invalid
    }
}

internal fun JsonObject.str(key: String): String = (getValue(key) as JsonPrimitive).also { require(it.isString) { "campo $key não é texto" } }.content

internal fun JsonObject.strOrNull(key: String): String? = (this[key] as? JsonPrimitive)?.contentOrNull

internal fun JsonObject.long(key: String): Long = requireNotNull((getValue(key) as JsonPrimitive).longOrNull) { "campo $key não é número" }

internal fun JsonObject.flag(key: String): Boolean = (this[key] as? JsonPrimitive)?.booleanOrNull ?: false

private val DIACRITICS = Regex("\\p{Mn}+")

/** Texto de busca: minúsculo e sem acento, para "orcamento" achar "Orçamento". */
internal fun foldForSearch(text: String): String = Normalizer.normalize(text, Normalizer.Form.NFD).replace(DIACRITICS, "").lowercase(Locale.ROOT)
