package io.github.playertwo1.promptlens.agent.oauth

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.Uri
import com.collectiveidea.oauth.AndroidPKCEFlow
import com.collectiveidea.oauth.OAuthService
import com.collectiveidea.oauth.PKCEFlow
import com.collectiveidea.oauth.PlatformPKCEFlow
import com.collectiveidea.oauth.TokenResponse
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentFailure
import java.io.BufferedReader
import java.io.InputStreamReader
import java.lang.ref.WeakReference
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder
import java.security.SecureRandom
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeout

/**
 * Configuração de um provedor OAuth PKCE para o fluxo `collectiveidea/oauth-kmp` (0.1.2).
 */
data class OAuthKmpProviderConfig(
    val providerId: String,
    val clientId: String,
    val oauthBaseUrl: String,
    val redirectUrl: String,
    val scopes: List<String> = emptyList(),
    val authorizeUrl: String? = null,
    val extraAuthParams: Map<String, String> = emptyMap(),
    val timeoutMs: Long = DEFAULT_TIMEOUT_MS,
    val preferExternalBrowser: Boolean = false,
) {
    internal fun acceptsLoopbackPath(path: String?): Boolean {
        val expected = URI(redirectUrl).path.orEmpty().ifBlank { "/callback" }
        return path == expected || (redirectUrl == CLAUDE_REDIRECT_URL && path == "/auth/callback")
    }

    companion object {
        const val DEFAULT_TIMEOUT_MS = 180_000L
        const val REDIRECT_SCHEME = "promptlens"
        const val CODEX_REDIRECT_URL = "http://localhost:1455/auth/callback"
        const val CLAUDE_REDIRECT_URL = "http://localhost:1455/callback"
        val CODEX_EXTRA_AUTH_PARAMS: Map<String, String> = linkedMapOf(
            "id_token_add_organizations" to "true",
            "codex_cli_simplified_flow" to "true",
            "originator" to "codex_cli_rs",
        )
        val CLAUDE_EXTRA_AUTH_PARAMS: Map<String, String> = linkedMapOf(
            "code" to "true",
        )
    }
}

/**
 * Adaptador Android para [PlatformPKCEFlow] baseado em [AndroidPKCEFlow] (Custom Tabs).
 *
 * Mantém a [Activity] atual apenas via [WeakReference] para evitar vazamento de memória e
 * encaminha redirects recebidos por `MainActivity` (`promptlens://oauth/...`) para o fluxo
 * [PKCEFlow] correspondente. Sem [Activity] ativa (ex.: chamada vinda de serviço/overlay),
 * falha de forma limpa para que o [OAuthFallbackCoordinator] acione o `LOOPBACK_FALLBACK`.
 */
class AndroidOAuthKmpSessionHost(
    @Suppress("UNUSED_PARAMETER") context: Context? = null,
    private val flowFactory: (Activity) -> PlatformPKCEFlow = { AndroidPKCEFlow(it) },
    private val isActivityUsable: (Activity) -> Boolean = { !it.isFinishing && !it.isDestroyed },
    private val externalBrowserLauncher: (Activity, String) -> Boolean = { activity, url ->
        runCatching {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            activity.startActivity(intent)
            true
        }.getOrDefault(false)
    },
) : PlatformPKCEFlow {
    @Volatile
    private var activeActivityRef: WeakReference<Activity>? = null

    private val redirectHandlers = ConcurrentHashMap<String, (String) -> Unit>()

    fun attachActivity(activity: Activity) {
        activeActivityRef = WeakReference(activity)
    }

    fun detachActivity(activity: Activity) {
        if (activeActivityRef?.get() === activity) {
            activeActivityRef = null
        }
    }

    fun activeActivity(): Activity? = activeActivityRef?.get()?.takeIf { isActivityUsable(it) }

    fun isHostReady(): Boolean = activeActivity() != null

    /** Abre a URL OAuth no navegador padrão completo (`Intent.ACTION_VIEW`), sem Chrome Custom Tab. */
    fun openExternalBrowser(url: String): Boolean {
        val activity = activeActivity() ?: return false
        return externalBrowserLauncher(activity, url)
    }

    /** Registra o handler responsável por um prefixo de redirect (ex.: `promptlens://oauth/codex/callback`). */
    fun registerRedirectHandler(redirectUrl: String, handler: (String) -> Unit) {
        redirectHandlers[redirectUrl] = handler
    }

    /** Encaminha uma URL de redirect recebida por deep link para o fluxo registrado correspondente. */
    fun handleRedirectCallback(callbackUrl: String): Boolean {
        val matched = redirectHandlers.entries
            .filter { (prefix, _) -> callbackUrl.startsWith(prefix) }
            .maxByOrNull { (prefix, _) -> prefix.length }
            ?: return false
        matched.value(callbackUrl)
        return true
    }

    override fun startSignIn(
        signInUrl: String,
        redirectUrl: String,
        completionHandler: (String?, String?) -> Unit,
    ) {
        val activity = activeActivity()
        if (activity == null) {
            completionHandler(null, "custom_tabs_host_not_ready")
            return
        }
        flowFactory(activity).startSignIn(signInUrl, redirectUrl, completionHandler)
    }

    companion object {
        @Volatile
        private var sharedInstance: AndroidOAuthKmpSessionHost? = null

        fun shared(context: Context): AndroidOAuthKmpSessionHost {
            return sharedInstance ?: synchronized(this) {
                sharedInstance ?: AndroidOAuthKmpSessionHost(context.applicationContext).also {
                    sharedInstance = it
                }
            }
        }
    }
}

/**
 * Implementação primária de [PrimaryOAuthAuthenticator] baseada em [PKCEFlow] (`oauth-kmp`).
 *
 * Responsabilidades:
 * - Gerenciar PKCE S256 e Custom Tabs via `oauth-kmp`.
 * - Delegar a troca de código para [oauthService], preservando client IDs, escopos e headers do provedor.
 * - Delegar o salvamento cifrado no Android Keystore para [onTokenExchanged].
 * - Nunca vazar tokens, códigos, URLs ou e-mails em mensagens de erro.
 */
class OAuthKmpAuthenticator(
    private val config: OAuthKmpProviderConfig,
    private val platformPKCEFlow: PlatformPKCEFlow,
    private val oauthService: OAuthService,
    private val onTokenExchanged: suspend (tokens: TokenResponse, reauth: AccountRef?) -> AgentAccount,
    private val externalScope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val isReadyCheck: () -> Boolean = {
        if (platformPKCEFlow is AndroidOAuthKmpSessionHost) platformPKCEFlow.isHostReady() else true
    },
    private val useLoopbackListener: Boolean = platformPKCEFlow is AndroidOAuthKmpSessionHost,
    private val stateRef: AtomicReference<String?> = AtomicReference(null),
) : PrimaryOAuthAuthenticator {

    private val activeServers = AtomicReference<List<ServerSocket>?>(null)
    private val activeCompletion = AtomicReference<((String?, String?) -> Unit)?>(null)
    private val secureRandom = SecureRandom()

    private val enrichingPlatformFlow: PlatformPKCEFlow = object : PlatformPKCEFlow {
        override fun startSignIn(
            signInUrl: String,
            redirectUrl: String,
            completionHandler: (String?, String?) -> Unit,
        ) {
            val state = stateRef.get()?.takeIf { it.isNotBlank() } ?: generateState().also {
                stateRef.set(it)
            }
            val enrichedUrl = buildAuthorizationUrl(signInUrl, state)
            val completed = AtomicBoolean(false)
            val safeComplete: (String?, String?) -> Unit = { callbackUrl, error ->
                if (completed.compareAndSet(false, true)) {
                    closeActiveLoopback()
                    if (error != null) {
                        completionHandler(null, error)
                    } else if (callbackUrl != null) {
                        val validated = validateAndNormalizeCallback(callbackUrl, state)
                        if (validated.error != null) {
                            completionHandler(null, validated.error)
                        } else {
                            completionHandler(validated.callbackUrl, null)
                        }
                    } else {
                        completionHandler(null, "oauth_kmp_empty_callback")
                    }
                }
            }
            activeCompletion.set(safeComplete)

            val loopbackUri = parseLoopbackRedirect(config.redirectUrl)
            if (loopbackUri != null && useLoopbackListener) {
                startLoopbackListener(loopbackUri, state, safeComplete)
                if (completed.get()) return
            }

            if (config.preferExternalBrowser && platformPKCEFlow is AndroidOAuthKmpSessionHost) {
                val opened = platformPKCEFlow.openExternalBrowser(enrichedUrl)
                if (!opened) {
                    safeComplete(null, "external_browser_unavailable")
                }
                return
            }

            platformPKCEFlow.startSignIn(enrichedUrl, config.redirectUrl) { cb, err ->
                // Em Custom Tabs com redirect_uri loopback, a aba pode retornar sem callback URL;
                // ignorar apenas se cb == null && err == null enquanto o loopback aguarda.
                if (cb != null || err != null) {
                    safeComplete(cb, err)
                }
            }
        }
    }

    val pkceFlow: PKCEFlow = PKCEFlow(
        platformPKCEFlow = enrichingPlatformFlow,
        oauthService = oauthService,
        oauthBaseUrl = config.oauthBaseUrl,
        redirectUrl = config.redirectUrl,
        externalScope = externalScope,
        ioDispatcher = ioDispatcher,
    )

    init {
        if (platformPKCEFlow is AndroidOAuthKmpSessionHost) {
            platformPKCEFlow.registerRedirectHandler(config.redirectUrl) { callbackUrl ->
                handleRedirectCallback(callbackUrl)
            }
        }
    }

    /** Encaminha um redirect recebido por `onNewIntent` para o [PKCEFlow] com validação de `state`. */
    fun handleRedirectCallback(callbackUrl: String) {
        val complete = activeCompletion.get()
        if (complete != null) {
            complete(callbackUrl, null)
            return
        }
        val expectedState = stateRef.get()
        if (!expectedState.isNullOrBlank()) {
            val validated = validateAndNormalizeCallback(callbackUrl, expectedState)
            if (validated.error != null) {
                pkceFlow.continueSignInWithCallbackOrError(callbackUrl = null, errorMessage = validated.error)
                return
            }
            pkceFlow.continueSignInWithCallbackOrError(callbackUrl = validated.callbackUrl, errorMessage = null)
        } else {
            pkceFlow.continueSignInWithCallbackOrError(callbackUrl = callbackUrl, errorMessage = null)
        }
    }

    /**
     * Enriquece a URL gerada por `PKCEFlow` (0.1.2) com:
     * - URL de autorização exata ([OAuthKmpProviderConfig.authorizeUrl]) quando configurada;
     * - `client_id`, `redirect_uri` exato, `response_type=code`, `scope` do provedor;
     * - `code_challenge` e `code_challenge_method=S256` preservados;
     * - `state` aleatório (CSRF);
     * - parâmetros extras obrigatórios do provedor ([OAuthKmpProviderConfig.extraAuthParams]).
     */
    internal fun buildAuthorizationUrl(rawSignInUrl: String, state: String): String {
        val rawUri = URI(rawSignInUrl)
        val rawParams = parseQuery(rawUri.rawQuery.orEmpty())
        val baseUrl = config.authorizeUrl?.takeIf { it.isNotBlank() }
            ?: "${rawUri.scheme}://${rawUri.rawAuthority}${rawUri.rawPath}"

        val params = LinkedHashMap<String, String>()
        // Preserva PKCE gerado pelo PKCEFlow
        rawParams.forEach { (key, value) ->
            if (key != "scope" && key != "redirect_uri" && key != "state") {
                params[key] = value
            }
        }
        if (config.clientId.isNotBlank()) {
            params["client_id"] = config.clientId
        }
        params["response_type"] = "code"
        params["redirect_uri"] = config.redirectUrl
        if (config.scopes.isNotEmpty()) {
            params["scope"] = config.scopes.joinToString(" ")
        } else {
            rawParams["scope"]?.let { params["scope"] = it }
        }
        params["code_challenge_method"] = params["code_challenge_method"]?.takeIf { it.isNotBlank() } ?: "S256"
        params["state"] = state
        config.extraAuthParams.forEach { (key, value) ->
            params[key] = value
        }

        val query = params.entries.joinToString("&") { (key, value) ->
            "${encodeQueryComponent(key)}=${encodeQueryComponent(value)}"
        }
        val separator = if (baseUrl.contains('?')) "&" else "?"
        return "$baseUrl$separator$query"
    }

    override suspend fun authenticate(reauth: AccountRef?): OAuthAttemptResult {
        if (!isReadyCheck()) {
            return OAuthAttemptResult.Failed(
                failure = AgentFailure.BrowserUnavailable,
                strategy = OAuthAuthStrategy.OAUTH_KMP,
                sanitizedReason = "custom_tabs_host_not_ready",
            )
        }

        closeActiveLoopback()
        activeCompletion.set(null)
        stateRef.set(generateState())
        pkceFlow.resetState()
        return try {
            pkceFlow.startSignIn()
            val finishedState = withTimeout(config.timeoutMs) {
                pkceFlow.authState.first { it.state == PKCEFlow.PKCEAuthState.State.FINISHED }
            }

            val tokenResponse = finishedState.tokenResponse
            if (tokenResponse != null) {
                val account = onTokenExchanged(tokenResponse, reauth)
                OAuthAttemptResult.Success(account, OAuthAuthStrategy.OAUTH_KMP)
            } else {
                val rawError = finishedState.errorMessage.orEmpty()
                if (isCancellationError(rawError)) {
                    OAuthAttemptResult.Cancelled
                } else {
                    val sanitized = OAuthStrategyLogger.sanitizeReason(rawError.ifBlank { "oauth_kmp_empty_response" })
                    OAuthAttemptResult.Failed(
                        failure = mapFailure(rawError),
                        strategy = OAuthAuthStrategy.OAUTH_KMP,
                        sanitizedReason = sanitized,
                    )
                }
            }
        } catch (_: TimeoutCancellationException) {
            OAuthAttemptResult.Failed(
                failure = AgentFailure.LoginTimedOut,
                strategy = OAuthAuthStrategy.OAUTH_KMP,
                sanitizedReason = "oauth_kmp_timeout",
            )
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Throwable) {
            val sanitized = OAuthStrategyLogger.sanitizeReason(
                error.message ?: error::class.simpleName.orEmpty(),
            )
            OAuthAttemptResult.Failed(
                failure = mapFailure(error.message.orEmpty()),
                strategy = OAuthAuthStrategy.OAUTH_KMP,
                sanitizedReason = sanitized,
            )
        } finally {
            closeActiveLoopback()
            activeCompletion.set(null)
            stateRef.set(null)
            pkceFlow.resetState()
        }
    }

    private fun startLoopbackListener(
        loopbackUri: URI,
        expectedState: String,
        onComplete: (String?, String?) -> Unit,
    ) {
        val addresses = when (loopbackUri.host) {
            "127.0.0.1" -> listOf("127.0.0.1")
            else -> listOf("127.0.0.1", "::1")
        }
        val servers = addresses.mapNotNull { address ->
            val server = ServerSocket()
            try {
                server.reuseAddress = true
                server.bind(InetSocketAddress(InetAddress.getByName(address), loopbackUri.port), 8)
                server
            } catch (_: java.io.IOException) {
                server.close()
                null
            }
        }
        if (servers.isEmpty()) {
            onComplete(null, "loopback_port_unavailable")
            return
        }
        activeServers.getAndSet(servers)?.forEach { runCatching { it.close() } }
        // Browsers may preconnect without sending a request. Keep accepting the actual callback.
        val slots = java.util.concurrent.Semaphore(8)
        servers.forEach { server ->
            thread(isDaemon = true, name = "oauth-kmp-loopback-${config.providerId}") {
                try {
                    while (!server.isClosed) {
                        val socket = server.accept()
                        if (!slots.tryAcquire()) {
                            socket.close()
                            continue
                        }
                        thread(isDaemon = true, name = "oauth-kmp-request") {
                            try {
                                socket.use {
                                    it.soTimeout = 3000
                                    if (activeServers.get() === servers) {
                                        handleLoopbackSocket(it, expectedState) { url, error ->
                                            it.close()
                                            if (activeServers.get() === servers) onComplete(url, error)
                                        }
                                    }
                                }
                            } catch (_: java.io.IOException) {
                                // A stale or disconnected client must not terminate the login.
                            } finally {
                                slots.release()
                            }
                        }
                    }
                } catch (_: java.io.IOException) {
                    if (!server.isClosed) onComplete(null, "loopback_listener_error")
                }
            }
        }
    }

    private fun handleLoopbackSocket(
        socket: Socket,
        expectedState: String,
        onComplete: (String?, String?) -> Unit,
    ) {
        val reader = BufferedReader(InputStreamReader(socket.getInputStream(), Charsets.UTF_8))
        val requestLine = reader.readLine() ?: return
        var remaining = 16384
        while (true) {
            val header = reader.readLine() ?: return
            if (header.isEmpty()) break
            remaining -= header.length
            if (remaining < 0) return
        }

        val target = requestLine.split(" ").getOrNull(1) ?: return
        val uri = runCatching { URI("http://localhost$target") }.getOrNull() ?: return
        val path = uri.path.orEmpty()

        if (path == "/cancel") {
            writeHtmlResponse(socket, "<html><body><h2>Login cancelado</h2></body></html>")
            onComplete(null, "oauth_cancelled")
            return
        }
        if (!config.acceptsLoopbackPath(path)) {
            writeHtmlResponse(socket, "<html><body>Not found</body></html>", status = "404 Not Found")
            return
        }

        val params = parseQuery(uri.rawQuery.orEmpty())
        if (params.containsKey("error")) {
            writeHtmlResponse(socket, "<html><body><h2>Erro no login</h2></body></html>")
            onComplete(null, "oauth_provider_error")
            return
        }

        val rawCode = params["code"]
        val cleanCode = rawCode?.substringBefore('#')
        val receivedState = params["state"] ?: rawCode?.takeIf { it.contains('#') }?.substringAfter('#')
        if (receivedState.isNullOrBlank() || receivedState != expectedState) {
            writeHtmlResponse(socket, "<html><body><h2>Estado inválido</h2></body></html>")
            onComplete(null, "invalid_oauth_state")
            return
        }

        if (cleanCode.isNullOrBlank()) {
            writeHtmlResponse(socket, "<html><body><h2>Código ausente</h2></body></html>")
            onComplete(null, "oauth_code_missing")
            return
        }

        writeHtmlResponse(
            socket,
            """
            <!DOCTYPE html>
            <html lang="pt-BR">
            <head>
              <meta charset="utf-8" />
              <meta name="viewport" content="width=device-width, initial-scale=1" />
              <title>PromptLens — Login concluído</title>
              <style>
                body { font-family: system-ui, -apple-system, sans-serif; background: #111318; color: #f4f6fa; display: flex; min-height: 100vh; margin: 0; align-items: center; justify-content: center; padding: 24px; box-sizing: border-box; text-align: center; }
                .card { max-width: 360px; width: 100%; background: #1a1e26; border: 1px solid #2b3240; border-radius: 16px; padding: 28px 22px; }
                h2 { margin: 0 0 10px; font-size: 20px; }
                p { margin: 0 0 22px; color: #aeb6c7; font-size: 14px; line-height: 1.45; }
                a.btn { display: inline-block; width: 100%; box-sizing: border-box; background: #f97316; color: #111318; font-weight: 700; text-decoration: none; padding: 14px 18px; border-radius: 12px; font-size: 15px; }
              </style>
              <script>
                window.addEventListener('load', function () {
                  setTimeout(function () {
                    window.location.href = 'intent://oauth/done#Intent;scheme=promptlens;package=io.github.playertwo1.promptlens;end';
                  }, 150);
                });
              </script>
            </head>
            <body>
              <div class="card">
                <h2>Login concluído!</h2>
                <p>Sua conta foi conectada ao PromptLens. Se o aplicativo não abrir automaticamente, toque no botão abaixo.</p>
                <a class="btn" href="intent://oauth/done#Intent;scheme=promptlens;package=io.github.playertwo1.promptlens;end">Voltar para o PromptLens</a>
              </div>
            </body>
            </html>
            """.trimIndent(),
        )
        val normalizedUrl = "${config.redirectUrl}?code=${encodeQueryComponent(cleanCode)}&state=${encodeQueryComponent(receivedState)}"
        onComplete(normalizedUrl, null)
        return
    }

    private fun validateAndNormalizeCallback(callbackUrl: String, expectedState: String): CallbackValidation {
        val uri = runCatching { URI(callbackUrl) }.getOrNull()
            ?: return CallbackValidation(callbackUrl = null, error = "invalid_callback_url")
        val params = parseQuery(uri.rawQuery.orEmpty())
        if (params.containsKey("error")) {
            return CallbackValidation(callbackUrl = null, error = "oauth_provider_error")
        }
        val rawCode = params["code"]
        val cleanCode = rawCode?.substringBefore('#')
        val receivedState = params["state"] ?: rawCode?.takeIf { it.contains('#') }?.substringAfter('#')
        if (receivedState != null && receivedState != expectedState) {
            return CallbackValidation(callbackUrl = null, error = "invalid_oauth_state")
        }
        if (cleanCode.isNullOrBlank()) {
            return CallbackValidation(callbackUrl = null, error = "oauth_code_missing")
        }
        val base = callbackUrl.substringBefore('?')
        val normalized = "$base?code=${encodeQueryComponent(cleanCode)}" +
            (receivedState?.let { "&state=${encodeQueryComponent(it)}" }.orEmpty())
        return CallbackValidation(callbackUrl = normalized, error = null)
    }

    private fun closeActiveLoopback() {
        activeServers.getAndSet(null)?.forEach { socket ->
            runCatching { socket.close() }
        }
    }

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

    private fun parseLoopbackRedirect(redirectUrl: String): URI? {
        val uri = runCatching { URI(redirectUrl) }.getOrNull() ?: return null
        val host = uri.host?.lowercase() ?: return null
        if (uri.scheme?.lowercase() != "http") return null
        if (host != "localhost" && host != "127.0.0.1") return null
        if (uri.port <= 0) return null
        return uri
    }

    private fun parseQuery(rawQuery: String): Map<String, String> {
        if (rawQuery.isEmpty()) return emptyMap()
        return rawQuery.split("&").mapNotNull { pair ->
            val idx = pair.indexOf('=')
            if (idx <= 0) return@mapNotNull null
            val key = URLDecoder.decode(pair.substring(0, idx), "UTF-8")
            val value = URLDecoder.decode(pair.substring(idx + 1), "UTF-8")
            key to value
        }.toMap(LinkedHashMap())
    }

    private fun encodeQueryComponent(value: String): String =
        URLEncoder.encode(value, "UTF-8").replace("+", "%20")

    private fun generateState(): String {
        return buildString(STATE_LENGTH) {
            repeat(STATE_LENGTH) {
                append(STATE_CHARSET[secureRandom.nextInt(STATE_CHARSET.length)])
            }
        }
    }

    private fun mapFailure(rawError: String): AgentFailure {
        val lower = rawError.lowercase()
        return when {
            "timed out" in lower || "timeout" in lower -> AgentFailure.LoginTimedOut
            "browser" in lower || "activity" in lower || "auth tab" in lower || "custom tab" in lower ->
                AgentFailure.BrowserUnavailable
            else -> AgentFailure.Unexpected
        }
    }

    private fun isCancellationError(rawError: String): Boolean {
        val normalized = rawError.trim().lowercase()
        if (normalized.isEmpty()) return false
        return normalized == "oauth_cancelled" ||
            normalized == "oauth_canceled" ||
            normalized == "cancelled" ||
            normalized == "canceled" ||
            normalized == "user_cancelled" ||
            normalized == "user_canceled" ||
            normalized == "login_cancelled" ||
            normalized == "login_canceled" ||
            "user cancel" in normalized ||
            "auth cancelled" in normalized ||
            "auth canceled" in normalized ||
            "authentication cancelled" in normalized ||
            "authentication canceled" in normalized
    }

    private data class CallbackValidation(
        val callbackUrl: String?,
        val error: String?,
    )

    companion object {
        private const val STATE_LENGTH = 32
        private const val STATE_CHARSET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~"
    }
}
