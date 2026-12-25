package io.github.playertwo1.promptlens.agent.gemini

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.ModelsUnavailableException
import io.github.playertwo1.promptlens.agent.catalog.CatalogCapableAdapter
import io.github.playertwo1.promptlens.agent.catalog.CatalogFailure
import io.github.playertwo1.promptlens.agent.catalog.CatalogModel
import io.github.playertwo1.promptlens.agent.catalog.CatalogState
import io.github.playertwo1.promptlens.agent.catalog.ModelCatalog
import io.github.playertwo1.promptlens.agent.catalog.ModelPage
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.serialization.json.Json
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.FlowCollector
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okio.BufferedSource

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

    // Sem redirecionar (a chave não vai a outro host) e sem repetir pedido por conta própria.
    private val streamClient: OkHttpClient = http.newBuilder()
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(false)
        .connectTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .readTimeout(5, TimeUnit.MINUTES)
        .callTimeout(0, TimeUnit.SECONDS)
        .build()

    private val shortClient: OkHttpClient = streamClient.newBuilder()
        .readTimeout(30, TimeUnit.SECONDS)
        .callTimeout(30, TimeUnit.SECONDS)
        .build()

    private val catalog = ModelCatalog(catalogDir, baseUrl, ::fetchStoredPage, clock, catalogTtlMs)

    private val rejected: MutableSet<String> = ConcurrentHashMap.newKeySet()
    private val changes = Mutex()
    private val running = ConcurrentHashMap<String, MutableSet<Call>>()

    private val _accounts = MutableStateFlow<List<AgentAccount>>(emptyList())
    override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()

    override suspend fun restoreAccounts() {
        reload()
        val accounts = try {
            vault.accounts()
        } catch (_: IOException) {
            emptyList()
        }
        accounts.forEach { catalog.load(it.ref) }
    }

    override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult =
        ConnectResult.Failed(AgentFailure.Unexpected)

    /**
     * Valida a chave com `GET /v1beta/models` (cabeçalho `x-goog-api-key`) e só então guarda.
     * A mesma chave mantém o mesmo accountId; outra chave é outra conta.
     */
    suspend fun connectKey(key: String): ConnectResult = withContext(Dispatchers.IO) {
        val secret = key.trim()
        if (secret.length !in KEY_LENGTH || secret.any { it !in '!'..'~' }) {
            return@withContext ConnectResult.Failed(AgentFailure.ReauthRequired)
        }
        try {
            val found = ModelCatalog.discover { fetchPage(secret, it) }
            withContext(NonCancellable) {
                changes.withLock {
                    val account = GeminiAccount(accountId(vault.salt(), secret), secret.takeLast(4))
                    vault.save(account, secret)
                    catalog.put(account.ref, found.models)
                    rejected.remove(account.id)
                    running.remove(account.id)
                    reload()
                    ConnectResult.Connected(toAgentAccount(account))
                }
            }
        } catch (failure: CatalogFailure) {
            ConnectResult.Failed(failure.failure)
        } catch (_: IOException) {
            ConnectResult.Failed(AgentFailure.StorageUnavailable)
        }
    }

    override suspend fun disconnect(ref: AccountRef): DisconnectResult = changes.withLock {
        if (ref.providerId != providerId) return DisconnectResult.NotConnected
        val account = vault.accounts().firstOrNull { it.id == ref.accountId }
            ?: return DisconnectResult.NotConnected
        withContext(NonCancellable) {
            vault.delete(account.id)
            running.remove(account.id)?.forEach(Call::cancel)
            catalog.invalidate(account.ref)
            rejected.remove(account.id)
            reload()
            DisconnectResult.LocalOnly
        }
    }

    /** Só devolve lista confirmada e dentro da validade. */
    override suspend fun models(ref: AccountRef): List<AgentModel> {
        if (ref.providerId != providerId) throw ModelsUnavailableException(AgentFailure.Unexpected)
        return when (val state = refresh(ref, force = false)) {
            is CatalogState.Loaded -> state.models.map { AgentModel(it.id, it.name) }
            CatalogState.Empty -> emptyList()
            is CatalogState.Offline -> throw ModelsUnavailableException(AgentFailure.Offline)
            is CatalogState.Failed -> throw ModelsUnavailableException(state.failure)
            CatalogState.Loading -> throw ModelsUnavailableException(AgentFailure.Unexpected)
        }
    }

    /** Estado do catálogo da conta, para a tela mostrar carregando, vazio, sem rede ou vencido. */
    override fun catalogState(ref: AccountRef): StateFlow<CatalogState> = catalog.state(ref)

    /** Atualização manual pedida pelo usuário. */
    override suspend fun refreshModels(ref: AccountRef): CatalogState = refresh(ref, force = true)

    private suspend fun refresh(ref: AccountRef, force: Boolean): CatalogState =
        catalog.refresh(ref, force).also {
            if (it == CatalogState.Failed(AgentFailure.ReauthRequired)) markRejected(ref)
        }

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
            markRejected(request.account)
            emit(AgentEvent.Failed(AgentFailure.ReauthRequired))
            return@flow
        }
        val modelId = request.model.trim().removePrefix("models/")
        if (modelId.isEmpty() || !SAFE_MODEL_ID.matches(modelId)) {
            emit(AgentEvent.Failed(AgentFailure.ModelUnavailable))
            return@flow
        }
        val body = buildGenerateBody(request).toRequestBody(JSON_MEDIA_TYPE)
        val url = baseUrl.toHttpUrl().newBuilder()
            .addPathSegment("v1beta")
            .addPathSegment("models")
            .addPathSegment("$modelId:streamGenerateContent")
            .addQueryParameter("alt", "sse")
            .build()
        val httpRequest = Request.Builder()
            .url(url)
            .header(API_KEY_HEADER, key)
            .header("Accept", "text/event-stream")
            .post(body)
            .build()

        val call = streamClient.newCall(httpRequest)
        val activeCalls = running.computeIfAbsent(request.account.accountId) { ConcurrentHashMap.newKeySet() }
        activeCalls.add(call)
        emit(AgentEvent.Started)
        var receivedAny = false
        try {
            coroutineScope {
                val canceller = launch(start = CoroutineStart.UNDISPATCHED) {
                    try {
                        awaitCancellation()
                    } finally {
                        call.cancel()
                    }
                }
                try {
                    call.execute().use { response ->
                        if (!response.isSuccessful) {
                            val failure = classifyHttpFailure(response)
                            if (failure == AgentFailure.ReauthRequired) markRejected(request.account)
                            if (response.code == 404) catalog.expire(request.account)
                            emit(AgentEvent.Failed(failure))
                            return@use
                        }
                        val source = response.body?.source()
                        if (source == null) {
                            emit(AgentEvent.Failed(AgentFailure.ServiceUnavailable))
                            return@use
                        }
                        receivedAny = streamSse(source)
                    }
                } finally {
                    canceller.cancel()
                }
            }
        } catch (_: IOException) {
            currentCoroutineContext().ensureActive()
            emit(AgentEvent.Failed(if (receivedAny) AgentFailure.OutcomeUnknown else AgentFailure.Offline))
        } finally {
            activeCalls.remove(call)
        }
    }.flowOn(Dispatchers.IO)

    private suspend fun FlowCollector<AgentEvent>.streamSse(source: BufferedSource): Boolean {
        val full = StringBuilder()
        var receivedAny = false
        var finishReason: String? = null
        val dataLines = mutableListOf<String>()

        suspend fun flushEvent(): Boolean {
            if (dataLines.isEmpty()) return false
            val payload = dataLines.joinToString("\n").trim()
            dataLines.clear()
            if (payload.isEmpty() || payload == "[DONE]") return false
            val root = runCatching { JSON.parseToJsonElement(payload) as? JsonObject }.getOrNull()
                ?: return false
            val candidates = root["candidates"] as? JsonArray ?: return false
            val first = candidates.firstOrNull() as? JsonObject ?: return false
            val reason = (first["finishReason"] as? JsonPrimitive)?.contentOrNull
            if (!reason.isNullOrBlank()) finishReason = reason
            val content = first["content"] as? JsonObject
            val parts = content?.get("parts") as? JsonArray
            parts?.forEach { part ->
                val text = ((part as? JsonObject)?.get("text") as? JsonPrimitive)?.contentOrNull
                if (!text.isNullOrEmpty()) {
                    receivedAny = true
                    full.append(text)
                    emit(AgentEvent.Delta(text))
                }
            }
            return false
        }

        while (true) {
            currentCoroutineContext().ensureActive()
            val line = source.readUtf8Line() ?: break
            when {
                line.isEmpty() -> flushEvent()
                line.startsWith("data:") -> dataLines.add(line.removePrefix("data:").trimStart())
            }
        }
        flushEvent()

        when (finishReason) {
            "MAX_TOKENS" -> emit(AgentEvent.Failed(AgentFailure.OutputLimit))
            "SAFETY", "RECITATION", "BLOCKLIST", "PROHIBITED_CONTENT", "SPII" ->
                emit(AgentEvent.Failed(AgentFailure.Refused))
            else -> {
                if (full.isNotEmpty() || finishReason == "STOP") {
                    emit(AgentEvent.Completed(full.toString()))
                } else {
                    emit(AgentEvent.Failed(AgentFailure.ServiceUnavailable))
                }
            }
        }
        return receivedAny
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
        val call = shortClient.newCall(request)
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
                val text = res.body?.string().orEmpty()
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

    /** Cancela a chamada HTTP quando a coroutine é cancelada, mesmo presa numa leitura. */
    private suspend fun <T> cancellingWith(call: Call, block: suspend () -> T): T = coroutineScope {
        val done = AtomicBoolean(false)
        val watcher = launch(Dispatchers.IO, start = CoroutineStart.ATOMIC) {
            try {
                awaitCancellation()
            } finally {
                if (!done.get()) call.cancel()
            }
        }
        try {
            block().also { done.set(true) }
        } finally {
            watcher.cancel()
        }
    }

    private fun buildGenerateBody(request: AgentRequest): String = buildJsonObject {
        val sys = request.system?.trim().orEmpty()
        if (sys.isNotEmpty()) {
            put("systemInstruction", buildJsonObject {
                put("parts", buildJsonArray {
                    add(buildJsonObject { put("text", sys) })
                })
            })
        }
        put("contents", buildJsonArray {
            request.history.forEach { msg ->
                add(buildJsonObject {
                    put("role", if (msg.role == AgentRole.Assistant) "model" else "user")
                    put("parts", buildJsonArray {
                        add(buildJsonObject { put("text", msg.text) })
                    })
                })
            }
        })
    }.toString()

    private fun classifyHttpFailure(response: Response): AgentFailure {
        val code = response.code
        val body = runCatching { response.body?.string().orEmpty() }.getOrDefault("")
        val lower = body.lowercase()
        return when (code) {
            401 -> AgentFailure.ReauthRequired
            403 -> if ("api_key_invalid" in lower || "api key not valid" in lower) {
                AgentFailure.ReauthRequired
            } else {
                AgentFailure.Forbidden("Acesso negado pela API Gemini")
            }
            400 -> when {
                "api_key_invalid" in lower || "api key not valid" in lower -> AgentFailure.ReauthRequired
                "context length" in lower || "token" in lower && "limit" in lower -> AgentFailure.RequestTooLarge
                else -> AgentFailure.Unexpected
            }
            404 -> AgentFailure.ModelUnavailable
            413 -> AgentFailure.RequestTooLarge
            429 -> {
                val retryAfter = response.header("Retry-After")?.trim()?.toLongOrNull()
                AgentFailure.UsageLimit(retryAfterSec = retryAfter, url = AI_STUDIO_KEYS_URL)
            }
            in 500..599 -> AgentFailure.ServiceUnavailable
            else -> AgentFailure.Unexpected
        }
    }

    private suspend fun reload() {
        val accounts = try {
            vault.accounts()
        } catch (_: IOException) {
            emptyList()
        }
        _accounts.value = accounts.map(::toAgentAccount)
    }

    private fun markRejected(ref: AccountRef) {
        rejected.add(ref.accountId)
        _accounts.update { list ->
            list.map { if (it.ref == ref) it.copy(status = AccountStatus.ReauthRequired) else it }
        }
    }

    private fun toAgentAccount(account: GeminiAccount): AgentAccount = AgentAccount(
        ref = account.ref,
        displayName = "Gemini ••••${account.keySuffix}",
        detail = "Google AI Studio (API)",
        capabilities = setOf(Capability.Login, Capability.Improve, Capability.Conversation, Capability.Cancel),
        status = if (account.id in rejected) AccountStatus.ReauthRequired else AccountStatus.Ready,
    )

    private fun accountId(salt: ByteArray, key: String): String {
        val digest = MessageDigest.getInstance("SHA-256").apply {
            update(salt)
            update(key.toByteArray(Charsets.UTF_8))
        }.digest()
        return digest.take(12).joinToString("") { "%02x".format(it) }
    }

    companion object {
        const val PROVIDER_ID = "gemini_api"
        const val BASE_URL = "https://generativelanguage.googleapis.com"
        const val AI_STUDIO_KEYS_URL = "https://aistudio.google.com/apikey"
        private const val API_KEY_HEADER = "x-goog-api-key"
        private val KEY_LENGTH = 10..256
        private val SAFE_MODEL_ID = Regex("^[A-Za-z0-9._-]+$")
        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()
        private val JSON = Json { ignoreUnknownKeys = true }
    }
}
