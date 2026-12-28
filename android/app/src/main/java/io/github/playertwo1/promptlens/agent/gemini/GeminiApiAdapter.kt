package io.github.playertwo1.promptlens.agent.gemini

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.ApiHttpClients
import io.github.playertwo1.promptlens.agent.ApiKeyAccountMapper
import io.github.playertwo1.promptlens.agent.ApiKeyCatalogLifecycle
import io.github.playertwo1.promptlens.agent.ApiKeyCatalogPolicy
import io.github.playertwo1.promptlens.agent.ApiKeyVaultOps
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.OnceBody
import io.github.playertwo1.promptlens.agent.cancellingWith
import io.github.playertwo1.promptlens.agent.catalog.CatalogCapableAdapter
import io.github.playertwo1.promptlens.agent.catalog.CatalogFailure
import io.github.playertwo1.promptlens.agent.catalog.CatalogModel
import io.github.playertwo1.promptlens.agent.catalog.CatalogState
import io.github.playertwo1.promptlens.agent.catalog.ModelCatalog
import io.github.playertwo1.promptlens.agent.catalog.ModelPage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.FlowCollector
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.ResponseBody
import okio.Buffer
import okio.BufferedSource
import java.io.File
import java.io.IOException

/**
 * API oficial do Gemini (Google AI Studio) com chave do próprio usuário via cabeçalho `x-goog-api-key`.
 * A chave nunca vai na query string, em log, exceção ou toString.
 *
 * [connect] não serve a este provedor (não há navegador): use [connectKey].
 */
class GeminiApiAdapter(
    private val vault: GeminiKeyVault,
    catalogDir: File,
    http: OkHttpClient = OkHttpClient(),
    private val baseUrl: String = BASE_URL,
    clock: () -> Long = { System.currentTimeMillis() },
    catalogTtlMs: Long = ModelCatalog.DEFAULT_TTL_MS,
) : CatalogCapableAdapter {
    override val providerId: String = PROVIDER_ID
    override val displayName: String = "Gemini (API)"

    private val clients = ApiHttpClients(http)

    private val lifecycle = ApiKeyCatalogLifecycle(
        catalog = ModelCatalog(catalogDir, baseUrl, ::fetchStoredPage, clock, catalogTtlMs),
        policy = ApiKeyCatalogPolicy(
            providerId = PROVIDER_ID,
            keyLength = KEY_LENGTH,
            accountIdBytes = ACCOUNT_ID_BYTES,
            disconnectResult = DisconnectResult.LocalOnly,
            ignoreReloadIoErrors = true,
        ),
        vault = ApiKeyVaultOps(
            listAccounts = vault::accounts,
            salt = vault::salt,
            save = vault::save,
            delete = vault::delete,
        ),
        mapper = ApiKeyAccountMapper(
            build = { id, suffix, _ -> GeminiAccount(id, suffix) },
            idOf = GeminiAccount::id,
            refOf = GeminiAccount::ref,
            toAgentAccount = ::toAgentAccount,
        ),
        fetchPage = ::fetchPage,
    )

    override val accounts: StateFlow<List<AgentAccount>> = lifecycle.accounts

    override suspend fun restoreAccounts() = lifecycle.restoreAccounts()

    override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult = ConnectResult.Failed(AgentFailure.Unexpected)

    /**
     * Valida a chave com `GET /v1beta/models` (cabeçalho `x-goog-api-key`) e só então guarda.
     * A mesma chave mantém o mesmo accountId; outra chave é outra conta.
     */
    suspend fun connectKey(key: String): ConnectResult = lifecycle.connectKey(key)

    override suspend fun disconnect(ref: AccountRef): DisconnectResult = lifecycle.disconnect(ref)

    /** Só devolve lista confirmada e dentro da validade. */
    override suspend fun models(ref: AccountRef): List<AgentModel> = lifecycle.models(ref)

    /** Estado do catálogo da conta, para a tela mostrar carregando, vazio, sem rede ou vencido. */
    override fun catalogState(ref: AccountRef): StateFlow<CatalogState> = lifecycle.catalogState(ref)

    /** Atualização manual pedida pelo usuário. */
    override suspend fun refreshModels(ref: AccountRef): CatalogState = lifecycle.refreshModels(ref)

    override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
        if (request.account.providerId != providerId) {
            emit(AgentEvent.Failed(AgentFailure.Unexpected))
            return@flow
        }
        val key = try {
            vault.key(request.account.accountId)
        } catch (_: IOException) {
            emit(AgentEvent.Failed(AgentFailure.StorageUnavailable))
            return@flow
        }
        if (key.isNullOrBlank()) {
            lifecycle.markReauthRequired(request.account)
            emit(AgentEvent.Failed(AgentFailure.ReauthRequired))
            return@flow
        }
        val modelId = request.model.trim().removePrefix("models/")
        if (modelId.isEmpty() || !SAFE_MODEL_ID.matches(modelId)) {
            emit(AgentEvent.Failed(AgentFailure.ModelUnavailable))
            return@flow
        }
        val body = OnceBody(buildGenerateBody(request).toByteArray(Charsets.UTF_8))
        val call = clients.streamClient.newCall(buildStreamHttpRequest(modelId, key, body))
        val activeCalls = lifecycle.trackCall(request.account.accountId, call)
        val isCurrent: () -> Boolean = { lifecycle.isCallCurrent(request.account.accountId, call) }
        try {
            executeRegisteredStream(request, call, body, isCurrent)
        } finally {
            activeCalls.remove(call)
        }
    }.flowOn(Dispatchers.IO)

    private fun buildStreamHttpRequest(modelId: String, key: String, body: OnceBody): Request {
        val url = baseUrl.toHttpUrl().newBuilder()
            .addPathSegment("v1beta")
            .addPathSegment("models")
            .addPathSegment("$modelId:streamGenerateContent")
            .addQueryParameter("alt", "sse")
            .build()
        return Request.Builder()
            .url(url)
            .header(API_KEY_HEADER, key)
            .header("Accept", "text/event-stream")
            .post(body)
            .build()
    }

    private suspend fun FlowCollector<AgentEvent>.executeRegisteredStream(
        request: AgentRequest,
        call: Call,
        body: OnceBody,
        isCurrent: () -> Boolean,
    ) {
        val stillPresent = try {
            vault.key(request.account.accountId)
        } catch (_: IOException) {
            emit(AgentEvent.Failed(AgentFailure.StorageUnavailable))
            return
        }
        if (stillPresent.isNullOrBlank() || !isCurrent()) {
            emit(AgentEvent.Failed(AgentFailure.ReauthRequired))
            return
        }
        emit(AgentEvent.Started)
        cancellingWith(call) {
            val response = try {
                call.execute()
            } catch (_: IOException) {
                currentCoroutineContext().ensureActive()
                emit(AgentEvent.Failed(if (body.started) AgentFailure.OutcomeUnknown else AgentFailure.Offline))
                return@cancellingWith
            }
            response.use { res ->
                handleStreamResponse(request, res, isCurrent)
            }
        }
    }

    private suspend fun FlowCollector<AgentEvent>.handleStreamResponse(
        request: AgentRequest,
        res: Response,
        isCurrent: () -> Boolean,
    ) {
        if (!res.isSuccessful) {
            val failure = classifyHttpFailure(res)
            if (failure == AgentFailure.ReauthRequired && isCurrent()) {
                lifecycle.markReauthRequired(request.account)
            }
            if (res.code == 404) lifecycle.catalog.expire(request.account)
            emit(AgentEvent.Failed(failure))
            return
        }
        val source = res.body?.source()
        if (source == null) {
            emit(AgentEvent.Failed(AgentFailure.ServiceUnavailable))
            return
        }
        val failure = streamSse(source)
        if (failure != null) {
            if (failure == AgentFailure.ReauthRequired && isCurrent()) {
                lifecycle.markReauthRequired(request.account)
            }
            emit(AgentEvent.Failed(failure))
        }
    }

    private sealed interface SseFrame {
        data object Ignore : SseFrame
        data class Error(val failure: AgentFailure) : SseFrame
        data class Candidate(val finishReason: String?, val deltas: List<String>) : SseFrame
    }

    private fun parseSsePayload(payload: String): SseFrame {
        if (payload.isEmpty() || payload == "[DONE]") return SseFrame.Ignore
        val root = runCatching { JSON.parseToJsonElement(payload) as? JsonObject }.getOrNull()
            ?: return SseFrame.Ignore
        val errorObj = root["error"] as? JsonObject
        if (errorObj != null) return SseFrame.Error(classifySseError(errorObj))
        val first = (root["candidates"] as? JsonArray)?.firstOrNull() as? JsonObject
            ?: return SseFrame.Ignore
        val reason = (first["finishReason"] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }
        val parts = (first["content"] as? JsonObject)?.get("parts") as? JsonArray
        val deltas = parts.orEmpty().mapNotNull { part ->
            ((part as? JsonObject)?.get("text") as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotEmpty() }
        }
        return SseFrame.Candidate(reason, deltas)
    }

    private suspend fun FlowCollector<AgentEvent>.streamSse(source: BufferedSource): AgentFailure? {
        val full = StringBuilder()
        var finishReason: String? = null
        val dataLines = mutableListOf<String>()

        suspend fun flushEvent(): AgentFailure? {
            if (dataLines.isEmpty()) return null
            val payload = dataLines.joinToString("\n").trim()
            dataLines.clear()
            return when (val frame = parseSsePayload(payload)) {
                SseFrame.Ignore -> null
                is SseFrame.Error -> frame.failure
                is SseFrame.Candidate -> {
                    if (frame.finishReason != null) finishReason = frame.finishReason
                    frame.deltas.forEach { text ->
                        full.append(text)
                        emit(AgentEvent.Delta(text))
                    }
                    null
                }
            }
        }

        while (true) {
            currentCoroutineContext().ensureActive()
            val line = try {
                source.readUtf8Line()
            } catch (_: IOException) {
                currentCoroutineContext().ensureActive()
                return AgentFailure.OutcomeUnknown
            } ?: break
            when {
                line.isEmpty() -> flushEvent()?.let { return it }
                line.startsWith("data:") -> dataLines.add(line.removePrefix("data:").trimStart())
            }
        }
        flushEvent()?.let { return it }
        return finishStream(finishReason, full)
    }

    private suspend fun FlowCollector<AgentEvent>.finishStream(
        finishReason: String?,
        full: StringBuilder,
    ): AgentFailure? = when (finishReason) {
        "STOP" -> if (full.isNotBlank()) {
            emit(AgentEvent.Completed(full.toString()))
            null
        } else {
            AgentFailure.ServiceUnavailable
        }
        "MAX_TOKENS" -> AgentFailure.OutputLimit
        "SAFETY", "RECITATION", "BLOCKLIST", "PROHIBITED_CONTENT", "SPII" -> AgentFailure.Refused
        null -> AgentFailure.OutcomeUnknown
        else -> AgentFailure.Unexpected
    }

    private suspend fun fetchStoredPage(ref: AccountRef, pageToken: String?): ModelPage {
        val key = try {
            vault.key(ref.accountId)
        } catch (_: IOException) {
            throw CatalogFailure(AgentFailure.StorageUnavailable)
        } ?: throw CatalogFailure(AgentFailure.ReauthRequired)
        return fetchPage(key, pageToken)
    }

    private suspend fun fetchPage(key: String, pageToken: String?): ModelPage = withContext(Dispatchers.IO) {
        currentCoroutineContext().ensureActive()
        val urlBuilder = baseUrl.toHttpUrl().newBuilder()
            .addPathSegment("v1beta")
            .addPathSegment("models")
            .addQueryParameter("pageSize", "100")
        if (!pageToken.isNullOrBlank()) {
            urlBuilder.addQueryParameter("pageToken", pageToken)
        }
        val request = Request.Builder()
            .url(urlBuilder.build())
            .header(API_KEY_HEADER, key)
            .get()
            .build()
        val call = clients.shortClient.newCall(request)
        cancellingWith(call) {
            val response = try {
                call.execute()
            } catch (_: IOException) {
                currentCoroutineContext().ensureActive()
                throw CatalogFailure(AgentFailure.Offline)
            }
            response.use { res ->
                if (!res.isSuccessful) {
                    throw CatalogFailure(classifyHttpFailure(res))
                }
                val text = try {
                    readBoundedUtf8(res.body, MAX_MODELS_RESPONSE_BYTES, throwOnOverflow = true)
                } catch (_: ResponseTooLargeException) {
                    throw CatalogFailure(AgentFailure.ServiceUnavailable)
                } catch (_: IOException) {
                    currentCoroutineContext().ensureActive()
                    throw CatalogFailure(AgentFailure.Offline)
                }
                val root = runCatching { JSON.parseToJsonElement(text) as? JsonObject }.getOrNull()
                    ?: throw CatalogFailure(AgentFailure.ServiceUnavailable)
                val list = root["models"] as? JsonArray ?: JsonArray(emptyList())
                val models = mutableListOf<CatalogModel>()
                list.forEach { item ->
                    val obj = item as? JsonObject ?: return@forEach
                    val methods = (obj["supportedGenerationMethods"] as? JsonArray)
                        ?.mapNotNull { (it as? JsonPrimitive)?.contentOrNull }
                        .orEmpty()
                    if ("generateContent" !in methods) return@forEach
                    val rawName = (obj["name"] as? JsonPrimitive)?.contentOrNull ?: return@forEach
                    val id = rawName.removePrefix("models/").trim()
                    if (id.isEmpty()) return@forEach
                    val label = (obj["displayName"] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() } ?: id
                    models.add(CatalogModel(id = id, name = label))
                }
                val nextPageToken = (root["nextPageToken"] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }
                ModelPage(
                    models = models,
                    hasMore = nextPageToken != null,
                    lastId = nextPageToken,
                    organizationId = null,
                )
            }
        }
    }

    private fun buildGenerateBody(request: AgentRequest): String = buildJsonObject {
        val sys = request.system?.trim().orEmpty()
        if (sys.isNotEmpty()) {
            put(
                "systemInstruction",
                buildJsonObject {
                    put(
                        "parts",
                        buildJsonArray {
                            add(buildJsonObject { put("text", sys) })
                        },
                    )
                },
            )
        }
        put(
            "contents",
            buildJsonArray {
                request.history.forEach { msg ->
                    add(
                        buildJsonObject {
                            put("role", if (msg.role == AgentRole.Assistant) "model" else "user")
                            put(
                                "parts",
                                buildJsonArray {
                                    add(buildJsonObject { put("text", msg.text) })
                                },
                            )
                        },
                    )
                }
            },
        )
    }.toString()

    private fun classifyHttpFailure(response: Response): AgentFailure {
        val code = response.code
        val body = runCatching {
            readBoundedUtf8(response.body, MAX_ERROR_BODY_BYTES, throwOnOverflow = false)
        }.getOrDefault("")
        val retryAfter = response.header("Retry-After")?.trim()?.toLongOrNull()
        return classifyApiFailure(code = code, status = null, detail = body, retryAfterSec = retryAfter)
    }

    private fun classifySseError(errorObj: JsonObject): AgentFailure {
        val code = (errorObj["code"] as? JsonPrimitive)?.contentOrNull?.toIntOrNull()
        val status = (errorObj["status"] as? JsonPrimitive)?.contentOrNull
        val message = (errorObj["message"] as? JsonPrimitive)?.contentOrNull.orEmpty()
        val detail = "$status $message $errorObj"
        return classifyApiFailure(code = code, status = status, detail = detail, retryAfterSec = null)
    }

    private fun classifyApiFailure(
        code: Int?,
        status: String?,
        detail: String,
        retryAfterSec: Long?,
    ): AgentFailure {
        val lower = detail.lowercase()
        val isInvalidKey = "api_key_invalid" in lower || "api key not valid" in lower
        val isTooLarge = "context length" in lower || ("token" in lower && "limit" in lower)
        return if (code != null) {
            classifyHttpCode(code, isInvalidKey, isTooLarge, retryAfterSec)
        } else {
            classifyGrpcStatus(status, isInvalidKey, isTooLarge, retryAfterSec)
        }
    }

    private fun classifyHttpCode(
        code: Int,
        isInvalidKey: Boolean,
        isTooLarge: Boolean,
        retryAfterSec: Long?,
    ): AgentFailure = when (code) {
        401 -> AgentFailure.ReauthRequired
        403 -> if (isInvalidKey) {
            AgentFailure.ReauthRequired
        } else {
            AgentFailure.Forbidden("Acesso negado pela API Gemini")
        }
        400 -> when {
            isInvalidKey -> AgentFailure.ReauthRequired
            isTooLarge -> AgentFailure.RequestTooLarge
            else -> AgentFailure.Unexpected
        }
        404 -> AgentFailure.ModelUnavailable
        413 -> AgentFailure.RequestTooLarge
        429 -> AgentFailure.UsageLimit(retryAfterSec = retryAfterSec, url = AI_STUDIO_KEYS_URL)
        in 500..599 -> AgentFailure.ServiceUnavailable
        else -> AgentFailure.Unexpected
    }

    private fun classifyGrpcStatus(
        status: String?,
        isInvalidKey: Boolean,
        isTooLarge: Boolean,
        retryAfterSec: Long?,
    ): AgentFailure = when (status?.uppercase()) {
        "UNAUTHENTICATED" -> AgentFailure.ReauthRequired
        "PERMISSION_DENIED" -> if (isInvalidKey) {
            AgentFailure.ReauthRequired
        } else {
            AgentFailure.Forbidden("Acesso negado pela API Gemini")
        }
        "INVALID_ARGUMENT" -> when {
            isInvalidKey -> AgentFailure.ReauthRequired
            isTooLarge -> AgentFailure.RequestTooLarge
            else -> AgentFailure.Unexpected
        }
        "NOT_FOUND" -> AgentFailure.ModelUnavailable
        "RESOURCE_EXHAUSTED" -> AgentFailure.UsageLimit(retryAfterSec = retryAfterSec, url = AI_STUDIO_KEYS_URL)
        "UNAVAILABLE", "INTERNAL", "DEADLINE_EXCEEDED" -> AgentFailure.ServiceUnavailable
        else -> AgentFailure.Unexpected
    }

    private fun readBoundedUtf8(body: ResponseBody?, maxBytes: Long, throwOnOverflow: Boolean): String {
        if (body == null) return ""
        val contentLength = body.contentLength()
        if (throwOnOverflow && contentLength > maxBytes) throw ResponseTooLargeException()
        val source = body.source()
        val buffer = Buffer()
        var total = 0L
        while (throwOnOverflow || total < maxBytes) {
            val toRead = if (throwOnOverflow) 8_192L else minOf(8_192L, maxBytes - total)
            val read = source.read(buffer, toRead)
            if (read == -1L) break
            total += read
            if (throwOnOverflow && total > maxBytes) throw ResponseTooLargeException()
        }
        return buffer.readUtf8()
    }

    private fun toAgentAccount(account: GeminiAccount, status: AccountStatus): AgentAccount = AgentAccount(
        ref = account.ref,
        displayName = "Gemini ••••${account.keySuffix}",
        detail = "Google AI Studio (API)",
        capabilities = setOf(Capability.Login, Capability.Improve, Capability.Conversation, Capability.Cancel),
        status = status,
    )

    private class ResponseTooLargeException : IOException("Response body exceeded size limit")

    companion object {
        const val PROVIDER_ID = "gemini_api"
        const val BASE_URL = "https://generativelanguage.googleapis.com"
        const val AI_STUDIO_KEYS_URL = "https://aistudio.google.com/apikey"
        private const val API_KEY_HEADER = "x-goog-api-key"
        private const val ACCOUNT_ID_BYTES = 12
        internal const val MAX_MODELS_RESPONSE_BYTES = 2L * 1024 * 1024
        private const val MAX_ERROR_BODY_BYTES = 64L * 1024
        private val KEY_LENGTH = 10..256
        private val SAFE_MODEL_ID = Regex("^[A-Za-z0-9._-]+$")
        private val JSON = Json { ignoreUnknownKeys = true }
    }
}
