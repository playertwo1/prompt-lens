package io.github.playertwo1.promptlens.sources

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.URLEncoder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import okhttp3.OkHttpClient
import okhttp3.Response

/** Identidade da conta Google no Drive. O e-mail só serve para renovar o acesso e fica no cofre. */
data class DriveUser(val id: String, val name: String, val email: String) {
    override fun toString(): String = "DriveUser(***)"
}

/**
 * Cliente mínimo da API Google Drive v3 sobre OkHttp.
 *
 * - Valida `fileId` antes de montar a URL.
 * - Usa `supportsAllDrives=true`.
 * - Token, renovação única em 401 e redirecionamento seguem as regras de [RemoteHttp].
 * - Lê texto em fluxo com teto de bytes e corte em fronteira UTF-8.
 * - Nunca registra token nem conteúdo em exceções ou `toString()`.
 */
class DriveClient(
    token: suspend (forceRefresh: Boolean) -> String?,
    client: OkHttpClient = OkHttpClient(),
    private val baseUrl: String = DEFAULT_BASE_URL,
    private val maxBytes: Int = DEFAULT_MAX_BYTES,
) : RemoteReader {
    private val http = RemoteHttp(token, client, mapError = ::mapError)

    private val json = Json { ignoreUnknownKeys = true }

    init {
        require(maxBytes > 0) { "maxBytes deve ser positivo" }
    }

    override suspend fun item(source: SourceRef): RemoteResult<RemoteItem> = metadata(source.itemId)

    override suspend fun text(source: SourceRef, item: RemoteItem): RemoteResult<RemoteText> =
        readText(source.itemId, item.mimeType.ifBlank { source.mimeType })

    /** Conta que concedeu o token. `about.get` aceita `drive.file`, então não é preciso pedir outro escopo. */
    suspend fun user(): RemoteResult<DriveUser> = withContext(Dispatchers.IO) {
        http.get("${baseUrl.trimEnd('/')}/about?fields=user(permissionId,displayName,emailAddress)") { response ->
            val body = readBoundedBytes(response.body?.byteStream(), METADATA_MAX_BYTES).first.toString(Charsets.UTF_8)
            val user = parseJsonObject(body)?.get("user") as? JsonObject
            val id = user?.optStr("permissionId")
            val email = user?.optStr("emailAddress")
            if (id == null || email == null) {
                RemoteResult.Failure(SourceState.Failed(reason = "invalid_json"))
            } else {
                RemoteResult.Ok(DriveUser(id, user.optStr("displayName") ?: email, email))
            }
        }
    }

    /** Busca metadados do arquivo via `files.get`. */
    suspend fun metadata(fileId: String): RemoteResult<RemoteItem> = withContext(Dispatchers.IO) {
        if (!isValidFileId(fileId)) {
            return@withContext RemoteResult.Failure(SourceState.Failed(reason = "invalid_file_id"))
        }
        val fields = URLEncoder.encode(METADATA_FIELDS, "UTF-8")
        val url = "${baseUrl.trimEnd('/')}/files/$fileId?supportsAllDrives=true&fields=$fields"
        http.get(url) { response ->
            val body = readBoundedBytes(response.body?.byteStream(), METADATA_MAX_BYTES).first
                .toString(Charsets.UTF_8)
            val obj = parseJsonObject(body)
                ?: return@get RemoteResult.Failure(SourceState.Failed(reason = "invalid_json"))
            val id = obj.optStr("id") ?: fileId
            val name = obj.optStr("name").orEmpty()
            val mimeType = obj.optStr("mimeType").orEmpty()
            val capabilities = obj["capabilities"] as? JsonObject
            val canDownload = capabilities?.get("canDownload")?.jsonPrimitive?.booleanOrNull ?: true
            RemoteResult.Ok(
                RemoteItem(
                    id = id,
                    name = name,
                    mimeType = mimeType,
                    version = obj.optStr("version"),
                    headRevisionId = obj.optStr("headRevisionId"),
                    modifiedTime = obj.optStr("modifiedTime"),
                    md5Checksum = obj.optStr("md5Checksum"),
                    size = obj["size"]?.jsonPrimitive?.contentOrNull?.toLongOrNull()
                        ?: obj["size"]?.jsonPrimitive?.longOrNull,
                    trashed = obj["trashed"]?.jsonPrimitive?.booleanOrNull ?: false,
                    canDownload = canDownload,
                ),
            )
        }
    }

    /**
     * Lê conteúdo textual do arquivo.
     * - Docs/Slides exportam `text/plain`; Planilhas exportam `text/csv` (apenas primeira aba, com aviso).
     * - Textos comuns baixam via `alt=media`.
     * - Demais tipos retornam [SourceState.Unsupported] sem chamada de rede.
     */
    suspend fun readText(
        fileId: String,
        mimeType: String,
        limitBytes: Int = maxBytes,
    ): RemoteResult<RemoteText> = withContext(Dispatchers.IO) {
        if (!isValidFileId(fileId)) {
            return@withContext RemoteResult.Failure(SourceState.Failed(reason = "invalid_file_id"))
        }
        require(limitBytes > 0) { "limitBytes deve ser positivo" }

        val normalizedMime = mimeType.substringBefore(';').trim().lowercase()
        val (url, warning) = when {
            normalizedMime == MIME_GOOGLE_DOC -> {
                val exportMime = URLEncoder.encode("text/plain", "UTF-8")
                "${baseUrl.trimEnd('/')}/files/$fileId/export?mimeType=$exportMime&supportsAllDrives=true" to null
            }
            normalizedMime == MIME_GOOGLE_SHEET -> {
                val exportMime = URLEncoder.encode("text/csv", "UTF-8")
                "${baseUrl.trimEnd('/')}/files/$fileId/export?mimeType=$exportMime&supportsAllDrives=true" to
                    SHEET_FIRST_TAB_WARNING
            }
            normalizedMime == MIME_GOOGLE_SLIDES -> {
                val exportMime = URLEncoder.encode("text/plain", "UTF-8")
                "${baseUrl.trimEnd('/')}/files/$fileId/export?mimeType=$exportMime&supportsAllDrives=true" to null
            }
            isPlainTextMime(normalizedMime) -> {
                "${baseUrl.trimEnd('/')}/files/$fileId?alt=media&supportsAllDrives=true" to null
            }
            else -> return@withContext RemoteResult.Failure(SourceState.Unsupported)
        }

        http.get(url) { response ->
            val stream = response.body?.byteStream()
            val (bytes, truncated) = readBoundedBytes(stream, limitBytes)
            val text = decodeUtf8Safely(bytes, truncated)
            RemoteResult.Ok(RemoteText(text = text, truncated = truncated, warning = warning))
        }
    }

    private fun mapError(response: Response): SourceState {
        val retryAfter = response.header("Retry-After")?.trim()?.toLongOrNull()
        val errorBody = try {
            readBoundedBytes(response.body?.byteStream(), ERROR_BODY_MAX_BYTES).first.toString(Charsets.UTF_8)
        } catch (_: IOException) {
            ""
        }
        val reasons = extractDriveErrorReasons(errorBody)

        return when (response.code) {
            403 -> when {
                reasons.any { it in RATE_LIMIT_REASONS } -> SourceState.RateLimited(retryAfterSec = retryAfter)
                "exportSizeLimitExceeded" in reasons -> SourceState.TooLarge
                else -> SourceState.NoAccess
            }
            404 -> SourceState.Removed
            413 -> SourceState.TooLarge
            429 -> SourceState.RateLimited(retryAfterSec = retryAfter)
            else -> SourceState.Failed(code = response.code, reason = reasons.firstOrNull())
        }
    }

    private fun extractDriveErrorReasons(body: String): List<String> {
        val root = parseJsonObject(body) ?: return emptyList()
        val errorObj = root["error"] as? JsonObject ?: return emptyList()
        val errors = errorObj["errors"] as? JsonArray ?: return emptyList()
        return errors.mapNotNull { (it as? JsonObject)?.optStr("reason") }
    }

    private fun parseJsonObject(text: String): JsonObject? = try {
        if (text.isBlank()) null else json.parseToJsonElement(text) as? JsonObject
    } catch (_: Exception) {
        null
    }

    private fun JsonObject.optStr(key: String): String? =
        this[key]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() && it != "null" }

    companion object {
        const val DEFAULT_BASE_URL = "https://www.googleapis.com/drive/v3"
        const val DEFAULT_MAX_BYTES = 256 * 1024
        const val MIME_GOOGLE_DOC = "application/vnd.google-apps.document"
        const val MIME_GOOGLE_SHEET = "application/vnd.google-apps.spreadsheet"
        const val MIME_GOOGLE_SLIDES = "application/vnd.google-apps.presentation"
        const val SHEET_FIRST_TAB_WARNING = "Planilha exportada apenas da primeira aba (CSV)."

        private const val METADATA_FIELDS =
            "id,name,mimeType,version,headRevisionId,modifiedTime,md5Checksum,size,trashed,capabilities(canDownload)"
        private const val METADATA_MAX_BYTES = 64 * 1024
        private const val ERROR_BODY_MAX_BYTES = 16 * 1024
        private val FILE_ID_PATTERN = Regex("^[A-Za-z0-9_-]{1,256}$")
        private val RATE_LIMIT_REASONS = setOf(
            "rateLimitExceeded",
            "userRateLimitExceeded",
            "quotaExceeded",
            "sharingRateLimitExceeded",
        )
        private val EXTRA_TEXT_MIMES = setOf(
            "application/json",
            "application/xml",
            "application/javascript",
            "application/ecmascript",
            "application/typescript",
            "application/yaml",
            "application/x-yaml",
            "application/toml",
            "application/sql",
            "application/x-sh",
            "application/xhtml+xml",
        )

        /** Valida formato seguro de `fileId` antes de compor a URL. */
        fun isValidFileId(fileId: String): Boolean = FILE_ID_PATTERN.matches(fileId)

        /** Tipos que o app consegue ler como texto. */
        fun isReadable(mimeType: String): Boolean {
            val mime = mimeType.substringBefore(';').trim().lowercase()
            return mime == MIME_GOOGLE_DOC || mime == MIME_GOOGLE_SHEET || mime == MIME_GOOGLE_SLIDES || isPlainTextMime(mime)
        }

        /** Verifica se o MIME corresponde a texto comum baixável via `alt=media`. */
        fun isPlainTextMime(mimeType: String): Boolean {
            val normalized = mimeType.substringBefore(';').trim().lowercase()
            return normalized.startsWith("text/") ||
                normalized in EXTRA_TEXT_MIMES ||
                normalized.endsWith("+json") ||
                normalized.endsWith("+xml")
        }

        /** Lê no máximo `limitBytes` do fluxo, sinalizando `truncated = true` se houver mais bytes. */
        internal fun readBoundedBytes(stream: InputStream?, limitBytes: Int): Pair<ByteArray, Boolean> {
            if (stream == null) return ByteArray(0) to false
            val out = ByteArrayOutputStream(minOf(limitBytes, 8192))
            val buffer = ByteArray(minOf(4096, limitBytes + 1))
            var total = 0
            var truncated = false
            while (true) {
                val remaining = limitBytes - total
                val toRead = if (remaining > 0) minOf(buffer.size, remaining) else 1
                val read = stream.read(buffer, 0, toRead)
                if (read <= 0) break
                if (total >= limitBytes) {
                    truncated = true
                    break
                }
                out.write(buffer, 0, read)
                total += read
            }
            return out.toByteArray() to truncated
        }

        /** Decodifica UTF-8 preservando fronteira de caractere quando truncado. */
        internal fun decodeUtf8Safely(bytes: ByteArray, truncated: Boolean): String {
            if (bytes.isEmpty()) return ""
            if (!truncated) return String(bytes, Charsets.UTF_8)
            var end = bytes.size
            var start = end - 1
            while (start >= 0 && (bytes[start].toInt() and 0xC0) == 0x80) {
                start--
            }
            if (start >= 0) {
                val lead = bytes[start].toInt() and 0xFF
                val expectedLen = when {
                    lead < 0x80 -> 1
                    (lead and 0xE0) == 0xC0 -> 2
                    (lead and 0xF0) == 0xE0 -> 3
                    (lead and 0xF8) == 0xF0 -> 4
                    else -> 1
                }
                if (start + expectedLen > end) {
                    end = start
                }
            }
            return String(bytes, 0, end, Charsets.UTF_8)
        }
    }
}
