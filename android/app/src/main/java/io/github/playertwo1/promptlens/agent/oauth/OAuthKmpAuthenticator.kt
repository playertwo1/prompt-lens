package io.github.playertwo1.promptlens.agent.oauth

import android.app.Activity
import android.content.Context
import com.collectiveidea.oauth.AndroidPKCEFlow
import com.collectiveidea.oauth.OAuthService
import com.collectiveidea.oauth.PKCEFlow
import com.collectiveidea.oauth.PlatformPKCEFlow
import com.collectiveidea.oauth.TokenResponse
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentFailure
import java.lang.ref.WeakReference
import java.util.concurrent.ConcurrentHashMap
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
    val timeoutMs: Long = DEFAULT_TIMEOUT_MS,
) {
    companion object {
        const val DEFAULT_TIMEOUT_MS = 180_000L
        const val REDIRECT_SCHEME = "promptlens"
        const val CODEX_REDIRECT_URL = "$REDIRECT_SCHEME://oauth/codex/callback"
        const val CLAUDE_REDIRECT_URL = "$REDIRECT_SCHEME://oauth/claude/callback"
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
) : PrimaryOAuthAuthenticator {

    val pkceFlow: PKCEFlow = PKCEFlow(
        platformPKCEFlow = platformPKCEFlow,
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

    /** Encaminha um redirect recebido por `onNewIntent` para o [PKCEFlow]. */
    fun handleRedirectCallback(callbackUrl: String) {
        pkceFlow.continueSignInWithCallbackOrError(callbackUrl = callbackUrl, errorMessage = null)
    }

    override suspend fun authenticate(reauth: AccountRef?): OAuthAttemptResult {
        if (!isReadyCheck()) {
            return OAuthAttemptResult.Failed(
                failure = AgentFailure.BrowserUnavailable,
                strategy = OAuthAuthStrategy.OAUTH_KMP,
                sanitizedReason = "custom_tabs_host_not_ready",
            )
        }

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
                val sanitized = OAuthStrategyLogger.sanitizeReason(rawError.ifBlank { "oauth_kmp_empty_response" })
                OAuthAttemptResult.Failed(
                    failure = mapFailure(rawError),
                    strategy = OAuthAuthStrategy.OAUTH_KMP,
                    sanitizedReason = sanitized,
                )
            }
        } catch (_: TimeoutCancellationException) {
            OAuthAttemptResult.Failed(
                failure = AgentFailure.LoginTimedOut,
                strategy = OAuthAuthStrategy.OAUTH_KMP,
                sanitizedReason = "oauth_kmp_timeout",
            )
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
            pkceFlow.resetState()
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
}
