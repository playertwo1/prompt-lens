package io.github.playertwo1.promptlens.editor

import java.io.ByteArrayOutputStream
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import java.net.URI
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import java.util.Locale
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

/** Teto real por arquivo, contado em bytes lidos (não no tamanho declarado). */
const val MAX_ATTACHMENT_BYTES: Int = 1 * 1024 * 1024

/** Teto somado de todos os anexos de um rascunho. */
const val MAX_TOTAL_ATTACHMENT_BYTES: Long = 4L * 1024 * 1024

/** Nome de fallback quando o provedor não informa um nome utilizável. */
const val FALLBACK_FILE_NAME = "arquivo"

private const val MAX_NAME_CHARS = 80
private const val READ_CHUNK_BYTES = 8 * 1024

/** Acesso ao conteúdo de um URI. A implementação Android usa o ContentResolver; testes usam uma fake. */
interface AttachmentSource {
    /** Abre o fluxo. Pode lançar SecurityException (permissão) ou FileNotFoundException. */
    fun open(uri: String): InputStream

    /** Nome informado pelo provedor, se houver. */
    fun displayName(uri: String): String?
}

enum class RejectReason { UnsupportedUri, OwnContent, TooLarge, Binary, PermissionDenied, NotFound, ReadFailed }

sealed interface ReadOutcome {
    data class Ok(val name: String, val text: String) : ReadOutcome
    data class Rejected(val reason: RejectReason) : ReadOutcome
}

/**
 * Lê um anexo de um URI não confiável. Só aceita scheme `content` de outro app; recusa `file`, URIs do
 * próprio aplicativo, binário (NUL ou UTF-8 inválido) e conteúdo acima de [maxBytes]. A leitura é em
 * fluxo, em [dispatcher], e cancela entre blocos.
 */
class AttachmentReader(
    private val source: AttachmentSource,
    private val ownPackage: String = OWN_PACKAGE,
    private val maxBytes: Int = MAX_ATTACHMENT_BYTES,
    private val dispatcher: CoroutineDispatcher = Dispatchers.IO,
) {
    suspend fun read(uri: String): ReadOutcome {
        val parsed = parseUri(uri) ?: return ReadOutcome.Rejected(RejectReason.UnsupportedUri)
        if (parsed.scheme != "content") return ReadOutcome.Rejected(RejectReason.UnsupportedUri)
        val authority = parsed.host?.lowercase(Locale.ROOT) ?: return ReadOutcome.Rejected(RejectReason.UnsupportedUri)
        if (authority == ownPackage || authority.startsWith("$ownPackage.")) {
            return ReadOutcome.Rejected(RejectReason.OwnContent)
        }
        return withContext(dispatcher) {
            try {
                val name = sanitizeFileName(source.displayName(uri) ?: nameFromUri(parsed))
                val bytes = source.open(uri).use { readCapped(it) }
                val text = decodeText(bytes) ?: return@withContext ReadOutcome.Rejected(RejectReason.Binary)
                ReadOutcome.Ok(name, text)
            } catch (capped: CappedReadException) {
                ReadOutcome.Rejected(RejectReason.TooLarge)
            } catch (denied: SecurityException) {
                ReadOutcome.Rejected(RejectReason.PermissionDenied)
            } catch (missing: FileNotFoundException) {
                ReadOutcome.Rejected(RejectReason.NotFound)
            } catch (failed: IOException) {
                ReadOutcome.Rejected(RejectReason.ReadFailed)
            }
        }
    }

    /** Lê no máximo [maxBytes] bytes reais. Ao passar do teto, para na hora. */
    private suspend fun readCapped(input: InputStream): ByteArray {
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(READ_CHUNK_BYTES)
        var total = 0L
        while (true) {
            coroutineContext.ensureActive()
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > maxBytes) throw CappedReadException()
            out.write(buffer, 0, read)
        }
        return out.toByteArray()
    }

    private class CappedReadException : IOException()

    private companion object {
        const val OWN_PACKAGE = "io.github.playertwo1.promptlens"
    }
}

/** Texto UTF-8 sem NUL, ou null se for binário. Remove BOM inicial. */
internal fun decodeText(bytes: ByteArray): String? {
    if (bytes.any { it == 0.toByte() }) return null
    val decoder = Charsets.UTF_8.newDecoder()
        .onMalformedInput(CodingErrorAction.REPORT)
        .onUnmappableCharacter(CodingErrorAction.REPORT)
    return try {
        decoder.decode(ByteBuffer.wrap(bytes)).toString().removePrefix("\uFEFF")
    } catch (invalid: CharacterCodingException) {
        null
    }
}

/**
 * Nome seguro para exibir: só o último segmento, sem controles nem caracteres de direção, aparado e
 * limitado. Vazio vira [FALLBACK_FILE_NAME].
 */
fun sanitizeFileName(raw: String?): String {
    val base = raw.orEmpty().substringAfterLast('/').substringAfterLast('\\')
    val cleaned = buildString {
        base.codePoints().forEach { cp ->
            val type = Character.getType(cp)
            val hidden = type == Character.CONTROL.toInt() || type == Character.FORMAT.toInt()
            if (!hidden) appendCodePoint(cp)
        }
    }.trim().trimStart('.').trim()
    val limited = if (cleaned.codePointCount(0, cleaned.length) > MAX_NAME_CHARS) {
        cleaned.substring(0, cleaned.offsetByCodePoints(0, MAX_NAME_CHARS))
    } else {
        cleaned
    }
    return limited.ifEmpty { FALLBACK_FILE_NAME }
}

private fun parseUri(uri: String): URI? = try {
    URI(uri)
} catch (invalid: java.net.URISyntaxException) {
    null
}

private fun nameFromUri(uri: URI): String = uri.path.orEmpty().substringAfterLast('/')
