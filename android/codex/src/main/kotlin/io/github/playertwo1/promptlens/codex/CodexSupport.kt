package io.github.playertwo1.promptlens.codex

import java.io.ByteArrayOutputStream
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.longOrNull
import okhttp3.ResponseBody

internal val CodexJson: Json = Json { ignoreUnknownKeys = true }

internal fun protocol(message: String): Nothing = throw CodexException(CodexError.Protocol(message))

internal object Crypto {
    private val random = SecureRandom()
    private val encoder = Base64.getUrlEncoder().withoutPadding()

    fun randomBase64Url(bytes: Int): String {
        val buffer = ByteArray(bytes)
        random.nextBytes(buffer)
        return encoder.encodeToString(buffer)
    }

    fun base64Url(bytes: ByteArray): String = encoder.encodeToString(bytes)

    fun sha256(text: String): ByteArray = MessageDigest.getInstance("SHA-256").digest(text.toByteArray(Charsets.UTF_8))

    fun sha256Hex(text: String): String = sha256(text).joinToString("") { "%02x".format(it) }

    /** Compara em tempo constante para valores de tamanho conhecido (state, nonce). */
    fun equalsConstantTime(a: String, b: String): Boolean =
        MessageDigest.isEqual(a.toByteArray(Charsets.UTF_8), b.toByteArray(Charsets.UTF_8))
}

internal fun JsonObject.str(key: String): String? =
    (this[key] as? JsonPrimitive)?.takeIf { it.isString }?.content

internal fun JsonObject.long(key: String): Long? = (this[key] as? JsonPrimitive)?.longOrNull

internal fun JsonObject.obj(key: String): JsonObject? = this[key] as? JsonObject

internal fun parseJsonObject(text: String): JsonObject {
    val element: JsonElement = try {
        CodexJson.parseToJsonElement(text)
    } catch (e: IllegalArgumentException) {
        protocol("resposta JSON inválida")
    }
    return element as? JsonObject ?: protocol("resposta JSON inválida")
}

/** Lê o corpo até [max] bytes; acima disso é erro de protocolo. Nunca registra o conteúdo. */
internal fun ResponseBody?.readLimited(max: Long): ByteArray {
    val source = this?.source() ?: return ByteArray(0)
    source.request(max + 1)
    if (source.buffer.size > max) protocol("corpo acima do limite")
    return source.readByteArray()
}

/** Extrai só o código (`error` string ou `error.code`) do corpo de erro. O texto do servidor é descartado. */
internal fun errorCodeOf(body: ByteArray): String? {
    val text = body.toString(Charsets.UTF_8)
    val root = try {
        CodexJson.parseToJsonElement(text) as? JsonObject
    } catch (e: IllegalArgumentException) {
        null
    } ?: return null
    val error = root["error"]
    return when (error) {
        is JsonObject -> error.str("code")
        is JsonPrimitive -> if (error.isString) error.content else null
        else -> null
    }
}

/** Parser de linha/evento SSE sobre bytes. CR, LF e CRLF são aceitos; UTF-8 só é decodificado por linha completa. */
internal class SseParser(
    private val maxLineBytes: Int = CodexContract.MAX_SSE_LINE_BYTES,
    private val maxEventBytes: Int = CodexContract.MAX_SSE_EVENT_BYTES,
) {
    internal data class Event(val event: String?, val data: String)

    private val line = ByteArrayOutputStream()
    private var skipLf = false
    private var eventName: String? = null
    private val data = StringBuilder()
    private var hasData = false
    private val ready = mutableListOf<Event>()

    fun feed(bytes: ByteArray, offset: Int, length: Int) {
        for (i in offset until offset + length) {
            val b = bytes[i].toInt()
            if (skipLf) {
                skipLf = false
                if (b == '\n'.code) continue
            }
            when (b) {
                '\n'.code -> endLine()
                '\r'.code -> {
                    endLine()
                    skipLf = true
                }
                else -> {
                    if (line.size() >= maxLineBytes) protocol("linha SSE acima do limite")
                    line.write(b)
                }
            }
        }
    }

    fun drain(): List<Event> {
        val out = ready.toList()
        ready.clear()
        return out
    }

    private fun endLine() {
        val text = String(line.toByteArray(), Charsets.UTF_8)
        line.reset()
        processLine(text)
    }

    private fun processLine(text: String) {
        if (text.isEmpty()) {
            dispatch()
            return
        }
        if (text.startsWith(":")) return
        val colon = text.indexOf(':')
        val field = if (colon < 0) text else text.substring(0, colon)
        var value = if (colon < 0) "" else text.substring(colon + 1)
        if (value.startsWith(" ")) value = value.substring(1)
        when (field) {
            "data" -> {
                if (hasData) data.append('\n')
                data.append(value)
                hasData = true
                if (data.length > maxEventBytes) protocol("evento SSE acima do limite")
            }
            "event" -> eventName = value
        }
    }

    private fun dispatch() {
        if (hasData) ready.add(Event(eventName, data.toString()))
        data.setLength(0)
        hasData = false
        eventName = null
    }
}
