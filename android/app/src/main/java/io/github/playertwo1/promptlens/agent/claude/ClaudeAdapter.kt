package io.github.playertwo1.promptlens.agent.claude

import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentAdapter
import io.github.playertwo1.promptlens.agent.AgentEvent
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.AgentModel
import io.github.playertwo1.promptlens.agent.AgentRequest
import io.github.playertwo1.promptlens.agent.AgentRole
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.DisconnectResult
import io.github.playertwo1.promptlens.agent.ModelsUnavailableException
import io.github.playertwo1.promptlens.agent.oauth.OAuthAuthStrategy
import io.github.playertwo1.promptlens.agent.oauth.OAuthFallbackCoordinator
import io.github.playertwo1.promptlens.agent.oauth.OAuthStrategyLogger
import java.io.BufferedReader
import java.io.IOException
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import java.util.Collections
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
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
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.Call
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

data class ClaudeEndpoints(
    val authorizeUrl: String = ClaudeAdapter.AUTHORIZE_URL,
    val tokenUrl: String = ClaudeAdapter.TOKEN_URL,
    val messagesUrl: String = ClaudeAdapter.MESSAGES_URL,
)

/**
 * Adaptador Claude OAuth (PKCE S256).
 * Nenhum token, URL de login ou e-mail sai daqui por log, exceção ou toString.
 */
class ClaudeAdapter(
    private val vault: ClaudeVault,
    private val endpoints: ClaudeEndpoints = ClaudeEndpoints(),
    http: OkHttpClient = OkHttpClient(),
    private val clock: () -> Long = { System.currentTimeMillis() },
    private val callbackPort: Int = DEFAULT_CALLBACK_PORT,
    internal val oauthCoordinator: OAuthFallbackCoordinator? = null,
    private val authLogger: OAuthStrategyLogger = OAuthStrategyLogger.ANDROID_DEFAULT,
) : AgentAdapter {
    override val providerId: String = PROVIDER_ID
    override val displayName: String = "Claude"

    internal val shortClient: OkHttpClient = http.newBuilder()
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(false)
        .connectTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .callTimeout(30, TimeUnit.SECONDS)
        .build()

    internal val streamClient: OkHttpClient = http.newBuilder()
        .followRedirects(false)
        .followSslRedirects(false)
        .retryOnConnectionFailure(false)
        .connectTimeout(30, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .readTimeout(5, TimeUnit.MINUTES)
        .callTimeout(0, TimeUnit.SECONDS)
        .build()

    private val refreshLocks = ConcurrentHashMap<String, Mutex>()

    private val _accounts = MutableStateFlow<List<AgentAccount>>(emptyList())
    override val accounts: StateFlow<List<AgentAccount>> = _accounts.asStateFlow()

    override suspend fun restoreAccounts() = reload()

    suspend fun reload() {
        val restored = vault.loadAll().map { (account, tokens) ->
            val status = if (tokens == null) AccountStatus.ReauthRequired else AccountStatus.Ready
            toAgentAccount(account, status)
        }
        _accounts.value = restored
    }

    override suspend fun connect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult {
        if (reauth != null && reauth.providerId != providerId) {
            return ConnectResult.Failed(AgentFailure.Unexpected)
        }
        val coordinator = oauthCoordinator
        if (coordinator != null) {
            return coordinator.authenticate(reauth = reauth) {
                loopbackConnect(reauth, openBrowser)
            }
        }
        return loopbackConnect(reauth, openBrowser).also { result ->
            when (result) {
                is ConnectResult.Connected -> authLogger.log(providerId, OAuthAuthStrategy.LOOPBACK_FALLBACK, "AUTH_SUCCESS", null)
                ConnectResult.Cancelled -> authLogger.log(providerId, OAuthAuthStrategy.LOOPBACK_FALLBACK, "AUTH_CANCELLED", null)
                is ConnectResult.Failed -> authLogger.log(
                    providerId,
                    OAuthAuthStrategy.LOOPBACK_FALLBACK,
                    "AUTH_FAILED",
                    result.failure::class.simpleName,
                )
            }
        }
    }

    private suspend fun loopbackConnect(reauth: AccountRef?, openBrowser: (String) -> Unit): ConnectResult {
        val state = generateRandomString(32)
        val codeVerifier = generateRandomString(64)
        val codeChallenge = generateCodeChallenge(codeVerifier)
        val authUrl = buildAuthorizeUrl(codeChallenge, state)

        val callbackResult = withContext(Dispatchers.IO) {
            val server = ServerSocket()
            val openSockets = Collections.synchronizedSet(mutableSetOf<Socket>())
            fun closeAll() {
                runCatching { server.close() }
                synchronized(openSockets) { openSockets.toList() }.forEach { runCatching { it.close() } }
            }
            try {
                server.reuseAddress = true
                server.bind(InetSocketAddress(InetAddress.getByName("127.0.0.1"), callbackPort), 8)
                server.soTimeout = CALLBACK_TIMEOUT_MS
                runWithCancelHook(onCancel = ::closeAll) {
                    openBrowser(authUrl)
                    awaitCallback(server, state, openSockets)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: SocketTimeoutException) {
                CallbackOutcome.TimedOut
            } catch (_: IOException) {
                currentCoroutineContext().ensureActive()
                CallbackOutcome.Failed
            } finally {
                closeAll()
            }
        }

        val code = when (callbackResult) {
            is CallbackOutcome.Code -> callbackResult.code
            CallbackOutcome.Cancelled -> return ConnectResult.Cancelled
            CallbackOutcome.TimedOut -> return ConnectResult.Failed(AgentFailure.LoginTimedOut)
            CallbackOutcome.Failed -> return ConnectResult.Failed(AgentFailure.Unexpected)
        }

        val tokenResponse = exchangeCode(code, codeVerifier, state)
            ?: return ConnectResult.Failed(AgentFailure.Unexpected)

        val accountId = reauth?.accountId ?: tokenResponse.accountId ?: UUID.randomUUID().toString()
        val account = ClaudeAccount(
            id = accountId,
            email = tokenResponse.email,
            displayName = tokenResponse.displayName ?: tokenResponse.email ?: "Claude",
        )
        vault.save(account, tokenResponse.tokens)
        reload()
        return ConnectResult.Connected(toAgentAccount(account, AccountStatus.Ready))
    }

    override suspend fun disconnect(ref: AccountRef): DisconnectResult {
        if (ref.providerId != providerId) return DisconnectResult.NotConnected
        if (vault.accounts().none { it.id == ref.accountId }) return DisconnectResult.NotConnected
        vault.delete(ref.accountId)
        reload()
        return DisconnectResult.Disconnected
    }

    override suspend fun models(ref: AccountRef): List<AgentModel> {
        if (ref.providerId != providerId) throw ModelsUnavailableException(AgentFailure.Unexpected)
        return CLAUDE_MODELS
    }

    override fun send(request: AgentRequest): Flow<AgentEvent> = flow {
        if (request.account.providerId != providerId) {
            emit(AgentEvent.Failed(AgentFailure.Unexpected))
            return@flow
        }
        emit(AgentEvent.Started)

        val accessToken = ensureValidToken(request.account)
        if (accessToken == null) {
            markReauthRequired(request.account)
            emit(AgentEvent.Failed(AgentFailure.ReauthRequired))
            return@flow
        }

        val bodyJson = buildJsonObject {
            put("model", request.model)
            put("max_tokens", MAX_TOKENS)
            request.system?.takeIf { it.isNotBlank() }?.let { put("system", it) }
            put("messages", buildJsonArray {
                request.history.forEach { msg ->
                    add(buildJsonObject {
                        put("role", if (msg.role == AgentRole.User) "user" else "assistant")
                        put("content", msg.text)
                    })
                }
            })
            put("stream", true)
        }.toString()

        val cancelled = AtomicBoolean(false)
        val activeCall = AtomicReference<Call?>(null)
        fun cancelActiveCall() {
            cancelled.set(true)
            activeCall.get()?.cancel()
        }
        suspend fun executeMessages(token: String): Response {
            val call = streamClient.newCall(buildMessagesRequest(token, bodyJson))
            activeCall.set(call)
            if (cancelled.get()) {
                call.cancel()
                currentCoroutineContext().ensureActive()
            }
            return call.execute()
        }

        try {
            runWithCancelHook(onCancel = ::cancelActiveCall) {
                currentCoroutineContext().ensureActive()
                var response = executeMessages(accessToken)
                if (response.code == 401) {
                    response.close()
                    val refreshedToken = ensureValidToken(request.account, staleAccessToken = accessToken)
                    currentCoroutineContext().ensureActive()
                    if (refreshedToken == null) {
                        markReauthRequired(request.account)
                        emit(AgentEvent.Failed(AgentFailure.ReauthRequired))
                        return@runWithCancelHook
                    }
                    response = executeMessages(refreshedToken)
                }

                response.use { res ->
                    if (res.code == 401 || res.code == 403) {
                        markReauthRequired(request.account)
                        emit(AgentEvent.Failed(AgentFailure.ReauthRequired))
                        return@runWithCancelHook
                    }
                    if (res.code == 429) {
                        val retryAfter = res.header("retry-after")?.toLongOrNull()
                        emit(AgentEvent.Failed(AgentFailure.UsageLimit(retryAfter, null)))
                        return@runWithCancelHook
                    }
                    if (!res.isSuccessful) {
                        val failure = if (res.code >= 500) AgentFailure.ServiceUnavailable else AgentFailure.Unexpected
                        emit(AgentEvent.Failed(failure))
                        return@runWithCancelHook
                    }

                    val body = res.body ?: run {
                        emit(AgentEvent.Failed(AgentFailure.Unexpected))
                        return@runWithCancelHook
                    }

                    val contentType = res.header("Content-Type").orEmpty()
                    if (contentType.contains("text/event-stream", ignoreCase = true)) {
                        val fullText = StringBuilder()
                        val reader = body.charStream().buffered()
                        var line: String?
                        while (reader.readLine().also { line = it } != null) {
                            currentCoroutineContext().ensureActive()
                            val raw = line?.trim().orEmpty()
                            if (!raw.startsWith("data:")) continue
                            val payload = raw.removePrefix("data:").trim()
                            if (payload == "[DONE]" || payload.isEmpty()) continue
                            val obj = runCatching { JSON.parseToJsonElement(payload).jsonObject }.getOrNull() ?: continue
                            val type = obj["type"]?.jsonPrimitive?.contentOrNull
                            if (type == "content_block_delta") {
                                val deltaText = obj["delta"]?.jsonObject?.get("text")?.jsonPrimitive?.contentOrNull
                                if (!deltaText.isNullOrEmpty()) {
                                    fullText.append(deltaText)
                                    emit(AgentEvent.Delta(deltaText))
                                }
                            }
                        }
                        emit(AgentEvent.Completed(fullText.toString()))
                    } else {
                        val rawJson = body.string()
                        val text = runCatching {
                            val root = JSON.parseToJsonElement(rawJson).jsonObject
                            root["content"]?.jsonArray?.firstOrNull()?.jsonObject?.get("text")?.jsonPrimitive?.contentOrNull
                        }.getOrNull()
                        if (text != null) {
                            if (text.isNotEmpty()) emit(AgentEvent.Delta(text))
                            emit(AgentEvent.Completed(text))
                        } else {
                            emit(AgentEvent.Failed(AgentFailure.Unexpected))
                        }
                    }
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: IOException) {
            currentCoroutineContext().ensureActive()
            emit(AgentEvent.Failed(AgentFailure.Offline))
        }
    }.flowOn(Dispatchers.IO)

    private fun buildMessagesRequest(accessToken: String, bodyJson: String): Request =
        Request.Builder()
            .url(endpoints.messagesUrl)
            .header("Authorization", "Bearer $accessToken")
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("anthropic-beta", ANTHROPIC_BETA)
            .header("User-Agent", USER_AGENT)
            .header(
                "x-anthropic-billing-header",
                "cc_version=2.1.296.406; cc_entrypoint=sdk-cli; cch=00000; cc_prompt_id=${clock()}; cc_turn_origin=sdk; cc_prompt_index=0; cc_turn_index=1;",
            )
            .header("Content-Type", "application/json")
            .post(bodyJson.toRequestBody(JSON_MEDIA_TYPE))
            .build()

    private fun refreshLockFor(accountId: String): Mutex =
        refreshLocks.computeIfAbsent(accountId) { Mutex() }

    private suspend fun ensureValidToken(ref: AccountRef, staleAccessToken: String? = null): String? {
        if (staleAccessToken == null) {
            val initial = vault.load(ref.accountId) ?: return null
            if (initial.expiresAtMs > clock() + REFRESH_MARGIN_MS) {
                return initial.accessToken
            }
        }
        return refreshLockFor(ref.accountId).withLock {
            val current = vault.load(ref.accountId) ?: return@withLock null
            val needsRefresh = (staleAccessToken != null && current.accessToken == staleAccessToken) ||
                current.expiresAtMs <= clock() + REFRESH_MARGIN_MS
            if (!needsRefresh) {
                return@withLock current.accessToken
            }
            if (current.refreshToken.isEmpty()) return@withLock null
            withContext(NonCancellable) {
                val refreshed = refreshTokens(current.refreshToken) ?: return@withContext null
                val existingAccount = vault.accounts().firstOrNull { it.id == ref.accountId }
                    ?: ClaudeAccount(id = ref.accountId)
                vault.save(existingAccount, refreshed)
                refreshed.accessToken
            }
        }
    }

    private suspend fun exchangeCode(code: String, codeVerifier: String, state: String): TokenExchangeResult? {
        val payload = buildJsonObject {
            put("grant_type", "authorization_code")
            put("code", code)
            put("redirect_uri", REDIRECT_URI)
            put("client_id", CLIENT_ID)
            put("code_verifier", codeVerifier)
            put("state", state)
        }.toString()
        val req = Request.Builder()
            .url(endpoints.tokenUrl)
            .header("Content-Type", "application/json")
            .post(payload.toRequestBody(JSON_MEDIA_TYPE))
            .build()
        return executeTokenRequest(req)
    }

    private suspend fun refreshTokens(refreshToken: String): ClaudeTokens? {
        val payload = buildJsonObject {
            put("grant_type", "refresh_token")
            put("refresh_token", refreshToken)
            put("client_id", CLIENT_ID)
            put("scope", SCOPES)
        }.toString()
        val req = Request.Builder()
            .url(endpoints.tokenUrl)
            .header("Content-Type", "application/json")
            .post(payload.toRequestBody(JSON_MEDIA_TYPE))
            .build()
        return executeTokenRequest(req, fallbackRefreshToken = refreshToken)?.tokens
    }

    private suspend fun executeTokenRequest(
        request: Request,
        fallbackRefreshToken: String = "",
    ): TokenExchangeResult? = withContext(Dispatchers.IO) {
        val call = shortClient.newCall(request)
        try {
            runWithCancelHook(onCancel = { call.cancel() }) {
                call.execute().use { res ->
                    if (!res.isSuccessful) return@use null
                    val raw = res.body?.string() ?: return@use null
                    val obj = runCatching { JSON.parseToJsonElement(raw).jsonObject }.getOrNull() ?: return@use null
                    val accessToken = obj["access_token"]?.jsonPrimitive?.contentOrNull ?: return@use null
                    val refreshToken = obj["refresh_token"]?.jsonPrimitive?.contentOrNull
                        ?.takeIf { it.isNotEmpty() }
                        ?: fallbackRefreshToken
                    val expiresInSec = obj["expires_in"]?.jsonPrimitive?.longOrNull ?: 3600L
                    val accountObj = obj["account"]?.jsonObject
                    val accountId = accountObj?.get("uuid")?.jsonPrimitive?.contentOrNull
                        ?: accountObj?.get("id")?.jsonPrimitive?.contentOrNull
                    val email = accountObj?.get("email_address")?.jsonPrimitive?.contentOrNull
                        ?: accountObj?.get("email")?.jsonPrimitive?.contentOrNull
                    val displayName = accountObj?.get("display_name")?.jsonPrimitive?.contentOrNull
                    TokenExchangeResult(
                        tokens = ClaudeTokens(
                            accessToken = accessToken,
                            refreshToken = refreshToken,
                            expiresAtMs = clock() + expiresInSec * 1000L,
                        ),
                        accountId = accountId,
                        email = email,
                        displayName = displayName,
                    )
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: IOException) {
            currentCoroutineContext().ensureActive()
            null
        }
    }

    private fun buildAuthorizeUrl(codeChallenge: String, state: String): String {
        val params = linkedMapOf(
            "code" to "true",
            "client_id" to CLIENT_ID,
            "response_type" to "code",
            "redirect_uri" to REDIRECT_URI,
            "scope" to SCOPES,
            "code_challenge" to codeChallenge,
            "code_challenge_method" to "S256",
            "state" to state,
        )
        val query = params.entries.joinToString("&") { (k, v) ->
            "${URLEncoder.encode(k, "UTF-8")}=${URLEncoder.encode(v, "UTF-8")}"
        }
        return "${endpoints.authorizeUrl}?$query"
    }

    private suspend fun <T> runWithCancelHook(onCancel: () -> Unit, block: suspend () -> T): T = coroutineScope {
        val completed = AtomicBoolean(false)
        val watcher = launch(Dispatchers.IO, start = CoroutineStart.ATOMIC) {
            try {
                awaitCancellation()
            } finally {
                if (!completed.get()) onCancel()
            }
        }
        try {
            block()
        } finally {
            completed.set(true)
            watcher.cancel()
        }
    }

    private fun awaitCallback(
        server: ServerSocket,
        expectedState: String,
        openSockets: MutableSet<Socket>,
    ): CallbackOutcome {
        while (true) {
            val socket = server.accept()
            openSockets.add(socket)
            try {
                socket.use { s ->
                    s.soTimeout = CLIENT_SOCKET_TIMEOUT_MS
                    val reader = BufferedReader(InputStreamReader(s.getInputStream(), Charsets.UTF_8))
                    val requestLine = reader.readLine() ?: return@use
                    val target = requestLine.split(" ").getOrNull(1) ?: return@use
                    val uri = runCatching { URI("http://localhost$target") }.getOrNull() ?: return@use
                    val path = uri.path.orEmpty()

                    if (path == "/cancel") {
                        writeHtmlResponse(s, "<html><body><h2>Login cancelado</h2></body></html>")
                        return CallbackOutcome.Cancelled
                    }
                    if (path != "/callback" && path != "/auth/callback") {
                        writeHtmlResponse(s, "<html><body>Not found</body></html>", status = "404 Not Found")
                        return@use
                    }

                    val queryParams = parseQuery(uri.rawQuery.orEmpty())
                    if (queryParams.containsKey("error")) {
                        writeHtmlResponse(s, "<html><body><h2>Erro no login</h2></body></html>")
                        return CallbackOutcome.Failed
                    }

                    val rawCode = queryParams["code"]
                    val cleanCode = rawCode?.substringBefore('#')
                    val receivedState = queryParams["state"] ?: rawCode?.takeIf { it.contains('#') }?.substringAfter('#')

                    if (receivedState == null || !constantTimeEquals(receivedState, expectedState)) {
                        writeHtmlResponse(
                            s,
                            "<html><body><h2>Estado inválido</h2></body></html>",
                            status = "400 Bad Request",
                        )
                        return CallbackOutcome.Failed
                    }

                    if (!cleanCode.isNullOrEmpty()) {
                        writeHtmlResponse(s, "<html><body><h2>Login concluído! Pode voltar ao PromptLens.</h2></body></html>")
                        return CallbackOutcome.Code(cleanCode)
                    }

                    writeHtmlResponse(
                        s,
                        "<html><body><h2>Código ausente</h2></body></html>",
                        status = "400 Bad Request",
                    )
                    return CallbackOutcome.Failed
                }
            } catch (e: IOException) {
                if (server.isClosed) throw e
            } finally {
                openSockets.remove(socket)
            }
        }
    }

    private fun constantTimeEquals(a: String, b: String): Boolean =
        MessageDigest.isEqual(a.toByteArray(Charsets.UTF_8), b.toByteArray(Charsets.UTF_8))

    private fun writeHtmlResponse(socket: Socket, html: String, status: String = "200 OK") {
        val bodyBytes = html.toByteArray(Charsets.UTF_8)
        val headers = buildString {
            append("HTTP/1.1 $status\r\n")
            append("Content-Type: text/html; charset=utf-8\r\n")
            append("Content-Length: ${bodyBytes.size}\r\n")
            append("Connection: close\r\n\r\n")
        }.toByteArray(Charsets.UTF_8)
        socket.getOutputStream().apply {
            write(headers)
            write(bodyBytes)
            flush()
        }
    }

    private fun parseQuery(rawQuery: String): Map<String, String> {
        if (rawQuery.isEmpty()) return emptyMap()
        return rawQuery.split("&").mapNotNull { pair ->
            val idx = pair.indexOf('=')
            if (idx <= 0) return@mapNotNull null
            val key = runCatching { URLDecoder.decode(pair.substring(0, idx), "UTF-8") }.getOrNull()
                ?: return@mapNotNull null
            val value = runCatching { URLDecoder.decode(pair.substring(idx + 1), "UTF-8") }.getOrNull()
                ?: return@mapNotNull null
            key to value
        }.toMap()
    }

    private fun generateRandomString(length: Int): String {
        val random = SecureRandom()
        return buildString(length) {
            repeat(length) {
                append(PKCE_CHARSET[random.nextInt(PKCE_CHARSET.length)])
            }
        }
    }

    private fun generateCodeChallenge(verifier: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray(Charsets.UTF_8))
        return Base64.getUrlEncoder().withoutPadding().encodeToString(digest)
    }

    private fun markReauthRequired(ref: AccountRef) {
        _accounts.update { list ->
            list.map { if (it.ref == ref) it.copy(status = AccountStatus.ReauthRequired) else it }
        }
    }

    private fun toAgentAccount(account: ClaudeAccount, status: AccountStatus): AgentAccount = AgentAccount(
        ref = AccountRef(providerId, account.id),
        displayName = account.displayName ?: "Claude",
        detail = account.email,
        capabilities = setOf(Capability.Login, Capability.Improve, Capability.Conversation, Capability.Cancel),
        status = status,
    )

    private sealed interface CallbackOutcome {
        data class Code(val code: String) : CallbackOutcome
        data object Cancelled : CallbackOutcome
        data object TimedOut : CallbackOutcome
        data object Failed : CallbackOutcome
    }

    private data class TokenExchangeResult(
        val tokens: ClaudeTokens,
        val accountId: String?,
        val email: String?,
        val displayName: String?,
    )

    companion object {
        const val PROVIDER_ID = "claude"
        const val CLIENT_ID = "9d1c250a-e61b-44d9-88ed-5944d1962f5e"
        const val AUTHORIZE_URL = "https://claude.ai/oauth/authorize"
        const val TOKEN_URL = "https://platform.claude.com/v1/oauth/token"
        const val MESSAGES_URL = "https://api.anthropic.com/v1/messages"
        const val REDIRECT_URI = "http://localhost:1455/callback"
        const val SCOPES = "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload"

        private const val DEFAULT_CALLBACK_PORT = 1455
        private const val CALLBACK_TIMEOUT_MS = 300_000
        private const val CLIENT_SOCKET_TIMEOUT_MS = 5_000
        private const val REFRESH_MARGIN_MS = 60_000L
        private const val MAX_TOKENS = 4096
        private const val ANTHROPIC_VERSION = "2023-06-01"
        private const val ANTHROPIC_BETA = "claude-code-20250219,oauth-2025-04-20,interleaved-thinking-2025-05-14"
        private const val USER_AGENT = "claude-cli/2.1.296 (external, cli)"
        private const val PKCE_CHARSET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~"
        private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()
        private val JSON = Json { ignoreUnknownKeys = true }

        private val CLAUDE_MODELS = listOf(
            AgentModel(id = "claude-sonnet-4-5", name = "Claude Sonnet 4.5"),
            AgentModel(id = "claude-opus-4-5", name = "Claude Opus 4.5"),
            AgentModel(id = "claude-haiku-4-5", name = "Claude Haiku 4.5"),
            AgentModel(id = "claude-sonnet-4-20250514", name = "Claude Sonnet 4 (2025-05-14)"),
        )
    }
}
