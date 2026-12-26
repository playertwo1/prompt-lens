package io.github.playertwo1.promptlens.agent.anthropic

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentFunction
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
import io.github.playertwo1.promptlens.agent.history.SessionCodec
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
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.Response
import okio.BufferedSink
import okio.BufferedSource
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * API oficial da Anthropic com chave do próprio usuário (`x-api-key`). Não se apresenta como outro
 * cliente: sem User-Agent, cabeçalhos, betas ou OAuth do Claude Code.
 * A chave só sai no cabeçalho do pedido; nunca em log, exceção ou toString.
 *
 * [connect] não serve a este provedor (não há navegador): use [connectKey].
 */
class AnthropicApiAdapter(
    private val vault: AnthropicKeyVault,
    catalogDir: File,
    http: OkHttpClient = OkHttpClient(),
    private val baseUrl: String = BASE_URL,
    clock: () -> Long = { System.currentTimeMillis() },
    catalogTtlMs: Long = ModelCatalog.DEFAULT_TTL_MS,
) : CatalogCapableAdapter {
    override val providerId: String = PROVIDER_ID
    override val displayName: String = "Claude (API)"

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

    /** Chaves recusadas nesta execução. */
    private val rejected: MutableSet<String> = ConcurrentHashMap.newKeySet()

    /** Conectar e desconectar um de cada vez: cofre, catálogo e lista de contas mudam juntos. */
    private val changes = Mutex()

    /** Pedidos abertos por conta. Sair da lista tira do pedido o direito de mexer no estado da conta. */
    private val running = ConcurrentHashMap<String, MutableSet<Call>>()

    private val _accounts = MutableStateFlow<List<AgentAccount>>(emptyList())
    override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()

    override suspend fun restoreAccounts() {
        reload()
        vault.accounts().forEach { catalog.load(it.ref) }
    }

    override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult = ConnectResult.Failed(AgentFailure.Unexpected)

    /**
     * Valida a chave com `GET /v1/models` e só então guarda. A mesma chave mantém o mesmo accountId;
     * outra chave é outra conta.
     */
    suspend fun connectKey(key: String): ConnectResult = withContext(Dispatchers.IO) {
        val secret = key.trim()
        // Antes do OkHttp: caractere inválido em cabeçalho vira exceção com o valor na mensagem.
        if (secret.length !in KEY_LENGTH || secret.any { it !in '!'..'~' }) {
            return@withContext ConnectResult.Failed(AgentFailure.ReauthRequired)
        }
        try {
            val found = ModelCatalog.discover { fetchPage(secret, it) }
            // Validada a chave, cofre, catálogo e lista mudam juntos mesmo que a tela feche agora.
            withContext(NonCancellable) {
                changes.withLock {
                    val account = AnthropicAccount(accountId(vault.salt(), secret), secret.takeLast(4), found.organizationId)
                    val previous = vault.accounts().firstOrNull { it.id == account.id }
                    vault.save(account, secret)
                    if (previous != null && previous.ref != account.ref) catalog.invalidate(previous.ref)
                    catalog.put(account.ref, found.models)
                    rejected.remove(account.id)
                    running.remove(account.id)
                    reload()
                    ConnectResult.Connected(toAgentAccount(account))
                }
            }
        } catch (failure: CatalogFailure) {
            ConnectResult.Failed(failure.failure)
        } catch (storage: IOException) {
            ConnectResult.Failed(AgentFailure.StorageUnavailable)
        }
    }

    /** Apaga a chave e o catálogo neste aparelho. A chave continua válida no console da Anthropic. */
    override suspend fun disconnect(ref: AccountRef): DisconnectResult = changes.withLock {
        if (ref.providerId != providerId) return DisconnectResult.NotConnected
        val account = vault.accounts().firstOrNull { it.id == ref.accountId }
            ?: return DisconnectResult.NotConnected
        // Sair da tela no meio não pode deixar a conta listada sem a chave.
        withContext(NonCancellable) {
            vault.delete(account.id)
            running.remove(account.id)?.forEach(Call::cancel)
            catalog.invalidate(account.ref)
            rejected.remove(account.id)
            reload()
        }
        DisconnectResult.Disconnected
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

    /** Atualização pedida pelo usuário. */
    override suspend fun refreshModels(ref: AccountRef): CatalogState = refresh(ref, force = true)

    private suspend fun refresh(ref: AccountRef, force: Boolean): CatalogState = catalog.refresh(ref, force).also {
        if (it == CatalogState.Failed(AgentFailure.ReauthRequired)) markReauthRequired(ref)
    }

    override fun supportedEfforts(ref: AccountRef, modelId: String, function: AgentFunction): List<String> = catalog.cached(ref)?.models?.firstOrNull { it.id == modelId }?.efforts.orEmpty()

    override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
        if (request.account.providerId != providerId) {
            emit(AgentEvent.Failed(AgentFailure.Unexpected))
            return@flow
        }
        emit(AgentEvent.Started)
        val failure = post(request)
        if (failure != null) emit(AgentEvent.Failed(failure))
    }.flowOn(Dispatchers.IO)

    /** Emite Delta e Completed; devolve a falha que encerra o pedido, se houver. */
    private suspend fun FlowCollector<AgentEvent>.post(request: AgentRequest): AgentFailure? {
        val ref = request.account
        // Com catálogo confirmado (mesmo vencido) não há rede antes do POST.
        var record = catalog.load(ref)
        if (record == null) {
            when (val state = refresh(ref, force = false)) {
                is CatalogState.Offline -> return AgentFailure.Offline
                is CatalogState.Failed -> return state.failure
                else -> record = catalog.cached(ref)
            }
        }
        // O ID vai como foi escolhido. Fora do catálogo, falha: nunca há substituto.
        val model = record?.models?.firstOrNull { it.id == request.model }
            ?: return AgentFailure.ModelUnavailable

        // A chave é lida por último: a conta pode ter sido desconectada enquanto o catálogo carregava.
        val key = try {
            storedKey(ref)
        } catch (storage: IOException) {
            return AgentFailure.StorageUnavailable
        } ?: return AgentFailure.ReauthRequired

        val body = OnceBody(requestJson(request, model).toByteArray(Charsets.UTF_8))
        val call = streamClient.newCall(
            apiRequest("$baseUrl/v1/messages", key).post(body).build(),
        )
        val open = running.getOrPut(ref.accountId) { ConcurrentHashMap.newKeySet() }
        open += call
        return try {
            // Desconectou entre a leitura da chave e o registro do pedido.
            if (storedKey(ref) == null) return AgentFailure.ReauthRequired
            cancellingWith(call) {
                val response = try {
                    call.execute()
                } catch (network: IOException) {
                    currentCoroutineContext().ensureActive()
                    return@cancellingWith if (body.started) AgentFailure.OutcomeUnknown else AgentFailure.Offline
                }
                response.use { read(it, ref) { running[ref.accountId]?.contains(call) == true } }
            }
        } catch (storage: IOException) {
            AgentFailure.StorageUnavailable
        } finally {
            open -= call
        }
    }

    private suspend fun storedKey(ref: AccountRef): String? = vault.accounts().firstOrNull { it.ref == ref }?.let { vault.key(it.id) }

    private fun requestJson(request: AgentRequest, model: CatalogModel): String = buildJsonObject {
        put("model", request.model)
        put("max_tokens", model.maxTokens?.coerceIn(1, MAX_TOKENS_CEILING) ?: FALLBACK_MAX_TOKENS)
        request.system?.takeIf { it.isNotBlank() }?.let { put("system", it) }
        put(
            "messages",
            buildJsonArray {
                request.history.forEach { message ->
                    add(
                        buildJsonObject {
                            put("role", if (message.role == AgentRole.User) "user" else "assistant")
                            put("content", message.text)
                        },
                    )
                }
            },
        )
        request.effort?.takeIf { it in model.efforts }?.let { effort ->
            put("output_config", buildJsonObject { put("effort", effort) })
        }
        put("stream", true)
    }.toString()

    /** [current] é falso quando a conta foi desconectada ou reconectada depois do envio. */
    private suspend fun FlowCollector<AgentEvent>.read(
        response: Response,
        ref: AccountRef,
        current: () -> Boolean,
    ): AgentFailure? {
        if (!response.isSuccessful) {
            if (response.code == 401 && current()) markReauthRequired(ref)
            if (response.code == 404) {
                // Modelo retirado depois da descoberta: a lista precisa ser refeita.
                if (current()) catalog.expire(ref)
                return AgentFailure.ModelUnavailable
            }
            return httpFailure(response)
        }
        val source = response.body?.source()
        if (source == null || response.body?.contentType()?.subtype != "event-stream") {
            return AgentFailure.Unexpected
        }
        return readEvents(source).also { if (it == AgentFailure.ReauthRequired && current()) markReauthRequired(ref) }
    }

    /**
     * SSE de Messages. Só há resposta completa com `message_stop` depois de `end_turn` ou
     * `stop_sequence`; corte, recusa e fluxo interrompido nunca viram Completed.
     */
    private suspend fun FlowCollector<AgentEvent>.readEvents(source: BufferedSource): AgentFailure? {
        val text = StringBuilder()
        val data = StringBuilder()
        var stopReason: String? = null
        while (true) {
            val line = try {
                source.readUtf8Line()
            } catch (network: IOException) {
                currentCoroutineContext().ensureActive()
                null
            } ?: return AgentFailure.OutcomeUnknown
            currentCoroutineContext().ensureActive()
            if (line.startsWith("data:")) {
                if (data.isNotEmpty()) data.append('\n')
                data.append(line.removePrefix("data:").removePrefix(" "))
                continue
            }
            // Linha vazia fecha o evento; `event:` e comentários não importam (o tipo vem no JSON).
            if (line.isNotEmpty() || data.isEmpty()) continue
            val event = SessionCodec.parse(data.toString()) ?: return AgentFailure.Unexpected
            data.clear()
            when (event.text("type")) {
                "content_block_delta" -> {
                    val delta = event["delta"] as? JsonObject
                    val piece = delta?.takeIf { it.text("type") == "text_delta" }?.text("text")
                    if (!piece.isNullOrEmpty()) {
                        text.append(piece)
                        emit(AgentEvent.Delta(piece))
                    }
                }
                "message_delta" -> (event["delta"] as? JsonObject)?.text("stop_reason")?.let { stopReason = it }
                "message_stop" -> return when (stopReason) {
                    // Resposta vazia não entra no histórico: a API recusa turnos sem texto nos pedidos seguintes.
                    "end_turn", "stop_sequence" -> if (text.isBlank()) {
                        AgentFailure.Unexpected
                    } else {
                        emit(AgentEvent.Completed(text.toString()))
                        null
                    }
                    "refusal" -> AgentFailure.Refused
                    "max_tokens", "model_context_window_exceeded" -> AgentFailure.OutputLimit
                    // Motivo sem suporte: o texto parcial fica, marcado como falha.
                    else -> AgentFailure.Unexpected
                }
                "error" -> return streamFailure((event["error"] as? JsonObject)?.text("type"))
            }
        }
    }

    private suspend fun fetchStoredPage(ref: AccountRef, afterId: String?): ModelPage {
        val key = try {
            storedKey(ref)
        } catch (storage: IOException) {
            throw CatalogFailure(AgentFailure.StorageUnavailable)
        } ?: throw CatalogFailure(AgentFailure.ReauthRequired)
        return fetchPage(key, afterId)
    }

    private suspend fun fetchPage(key: String, afterId: String?): ModelPage = withContext(Dispatchers.IO) {
        val url = "$baseUrl/v1/models".toHttpUrl().newBuilder()
            .addQueryParameter("limit", PAGE_SIZE.toString())
            .apply { if (afterId != null) addQueryParameter("after_id", afterId) }
            .build()
        val call = shortClient.newCall(apiRequest(url.toString(), key).build())
        cancellingWith(call) {
            try {
                call.execute().use { response ->
                    if (!response.isSuccessful) throw CatalogFailure(httpFailure(response))
                    parsePage(response.body?.string().orEmpty(), response.header("anthropic-organization-id"))
                }
            } catch (network: IOException) {
                currentCoroutineContext().ensureActive()
                throw CatalogFailure(AgentFailure.Offline)
            }
        }
    }

    private fun parsePage(body: String, organizationId: String?): ModelPage {
        val root = SessionCodec.parse(body)
        val data = root?.get("data") as? JsonArray ?: throw CatalogFailure(AgentFailure.Unexpected)
        val models = data.mapNotNull { item ->
            val model = item as? JsonObject ?: return@mapNotNull null
            val id = model.text("id")?.takeIf { it.isNotBlank() } ?: return@mapNotNull null
            val effort = (model["capabilities"] as? JsonObject)?.get("effort") as? JsonObject
            CatalogModel(
                id = id,
                name = model.text("display_name") ?: id,
                maxTokens = (model["max_tokens"] as? JsonPrimitive)?.longOrNull?.takeIf { it > 0 },
                efforts = if (effort?.supported() == true) {
                    EFFORT_LEVELS.filter { (effort[it] as? JsonObject)?.supported() == true }
                } else {
                    emptyList()
                },
            )
        }
        val hasMore = (root["has_more"] as? JsonPrimitive)?.booleanOrNull ?: false
        return ModelPage(models, hasMore, root.text("last_id"), organizationId)
    }

    private fun apiRequest(url: String, key: String): Request.Builder = Request.Builder()
        .url(url)
        .header("x-api-key", key)
        .header("anthropic-version", ANTHROPIC_VERSION)

    private fun httpFailure(response: Response): AgentFailure = when {
        response.code == 401 -> AgentFailure.ReauthRequired
        response.code == 402 -> AgentFailure.Forbidden("cobrança pendente na conta")
        response.code == 403 -> AgentFailure.Forbidden("sem permissão")
        response.code == 413 -> AgentFailure.RequestTooLarge
        response.code == 429 -> AgentFailure.UsageLimit(response.header("retry-after")?.trim()?.toLongOrNull()?.takeIf { it >= 0 }, null)
        response.code >= 500 -> AgentFailure.ServiceUnavailable
        else -> AgentFailure.Unexpected
    }

    /** Erro dentro de um fluxo já aberto (HTTP 200): o tipo vem no corpo do evento. */
    private fun streamFailure(type: String?): AgentFailure = when (type) {
        "authentication_error" -> AgentFailure.ReauthRequired
        "permission_error", "billing_error" -> AgentFailure.Forbidden("sem permissão")
        "rate_limit_error" -> AgentFailure.UsageLimit(null, null)
        "request_too_large" -> AgentFailure.RequestTooLarge
        "overloaded_error", "api_error", "timeout_error" -> AgentFailure.ServiceUnavailable
        else -> AgentFailure.Unexpected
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

    private suspend fun reload() {
        _accounts.value = vault.accounts().map(::toAgentAccount)
    }

    private fun markReauthRequired(ref: AccountRef) {
        rejected.add(ref.accountId)
        _accounts.update { list ->
            list.map { if (it.ref == ref) it.copy(status = AccountStatus.ReauthRequired) else it }
        }
    }

    private fun toAgentAccount(account: AnthropicAccount): AgentAccount = AgentAccount(
        ref = account.ref,
        displayName = "API ····${account.keySuffix}",
        detail = null,
        capabilities = setOf(
            Capability.Login,
            Capability.Improve,
            Capability.Conversation,
            Capability.AttachText,
            Capability.Cancel,
        ),
        status = if (account.id in rejected) AccountStatus.ReauthRequired else AccountStatus.Ready,
    )

    /** ID opaco: hash truncado com o sal do cofre. Não revela nem reproduz a chave. */
    private fun accountId(salt: ByteArray, key: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
        digest.update(salt)
        return digest.digest(key.toByteArray(Charsets.UTF_8)).take(16).joinToString("") { "%02x".format(it) }
    }

    /** Corpo de envio único: o OkHttp não reenvia sozinho, e [started] diz se o envio começou. */
    private class OnceBody(private val bytes: ByteArray) : RequestBody() {
        @Volatile
        var started = false
            private set

        override fun contentType(): MediaType = JSON_MEDIA_TYPE

        override fun contentLength(): Long = bytes.size.toLong()

        override fun isOneShot(): Boolean = true

        override fun writeTo(sink: BufferedSink) {
            started = true
            sink.write(bytes)
        }
    }

    companion object {
        const val PROVIDER_ID = "anthropic"
        const val BASE_URL = "https://api.anthropic.com"
        const val ANTHROPIC_VERSION = "2026-10-21"

        /** Teto do `max_tokens` pedido: cabe resposta longa com raciocínio sem deixar a saída sem limite. */
        const val MAX_TOKENS_CEILING = 32_000L

        /** `max_tokens` quando o catálogo não informa o limite do modelo. */
        const val FALLBACK_MAX_TOKENS = 4_096L

        private const val PAGE_SIZE = 100
        private val KEY_LENGTH = 8..512
        private val EFFORT_LEVELS = listOf("low", "medium", "high", "xhigh", "max")
        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()
    }
}

private fun JsonObject.text(key: String): String? = (this[key] as? JsonPrimitive)?.contentOrNull

private fun JsonObject.supported(): Boolean = (this["supported"] as? JsonPrimitive)?.booleanOrNull == true
