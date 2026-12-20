package io.github.playertwo1.promptlens.agent.oauth

import android.util.Log
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.ConnectResult
import kotlin.coroutines.cancellation.CancellationException

/**
 * Estratégia usada para autenticar uma sessão OAuth PKCE.
 * Registrada em log sanitizado (sem tokens, códigos, URLs ou e-mails).
 */
enum class OAuthAuthStrategy {
    /** Fluxo primário via `collectiveidea/oauth-kmp` (Chrome Auth Tab / Custom Tab). */
    OAUTH_KMP,

    /** Fluxo de fallback via servidor loopback local (`127.0.0.1`) + navegador do sistema. */
    LOOPBACK_FALLBACK,
}

/**
 * Resultado interno de uma tentativa OAuth antes de virar [ConnectResult].
 * [sanitizedReason] nunca contém token, código, verifier, state, URL ou e-mail.
 */
sealed interface OAuthAttemptResult {
    data class Success(
        val account: AgentAccount,
        val strategy: OAuthAuthStrategy,
    ) : OAuthAttemptResult

    data object Cancelled : OAuthAttemptResult

    data class Failed(
        val failure: AgentFailure,
        val strategy: OAuthAuthStrategy,
        val sanitizedReason: String,
    ) : OAuthAttemptResult
}

/**
 * Porta de autenticação primária (implementada por [OAuthKmpAuthenticator]).
 * Separada para permitir testes unitários determinísticos de fallback sem Android/browser real.
 */
fun interface PrimaryOAuthAuthenticator {
    suspend fun authenticate(reauth: AccountRef?): OAuthAttemptResult
}

/**
 * Logger estruturado e sanitizado para eventos de estratégia OAuth.
 * Contrato: nunca registrar access_token, refresh_token, id_token, code, verifier, URL ou e-mail.
 */
fun interface OAuthStrategyLogger {
    fun log(
        providerId: String,
        strategy: OAuthAuthStrategy,
        event: String,
        detail: String?,
    )

    companion object {
        private const val TAG = "PromptLensOAuth"

        /** Logger padrão seguro para Android (ignora ausência do android.util.Log em testes JVM). */
        val ANDROID_DEFAULT: OAuthStrategyLogger = OAuthStrategyLogger { providerId, strategy, event, detail ->
            val sanitizedDetail = detail?.let { sanitizeReason(it) }
            val msg = if (sanitizedDetail.isNullOrBlank()) {
                "provider=$providerId strategy=${strategy.name} event=$event"
            } else {
                "provider=$providerId strategy=${strategy.name} event=$event detail=$sanitizedDetail"
            }
            runCatching { Log.i(TAG, msg) }
        }

        /** Remove possíveis segredos/tokens/URLs de mensagens de erro antes de logar ou propagar. */
        fun sanitizeReason(raw: String): String {
            val withoutSecrets = raw
                .replace(SECRET_VALUE_REGEX, "$1=[REDACTED]")
                .replace(BEARER_REGEX, "Bearer [REDACTED]")
                .replace(URL_REGEX, "[URL_REDACTED]")
                .replace(EMAIL_REGEX, "[EMAIL_REDACTED]")
                .replace(LONG_TOKEN_REGEX, "[TOKEN_REDACTED]")
                .trim()
            return if (withoutSecrets.length > MAX_REASON_LENGTH) {
                withoutSecrets.take(MAX_REASON_LENGTH) + "..."
            } else {
                withoutSecrets
            }
        }

        private const val MAX_REASON_LENGTH = 160
        private val SECRET_VALUE_REGEX = Regex(
            "(?i)(access_token|refresh_token|id_token|code_verifier|client_secret|authorization|code|state|nonce)\\s*[=:]\\s*[\"']?[^\\s&,;\"']+",
        )
        private val BEARER_REGEX = Regex("(?i)bearer\\s+[A-Za-z0-9._\\-~+/=]+")
        private val URL_REGEX = Regex("https?://\\S+")
        private val EMAIL_REGEX = Regex("[A-Za-z0-9._%+\\-]+@[A-Za-z0-9.\\-]+\\.[A-Za-z]{2,}")
        private val LONG_TOKEN_REGEX = Regex("[A-Za-z0-9._\\-]{32,}")
    }
}

/**
 * Coordena autenticação OAuth PKCE resiliente com fallback automático:
 * 1. Tenta o fluxo primário `oauth-kmp` ([OAuthAuthStrategy.OAUTH_KMP]).
 * 2. Se `oauth-kmp` falhar (exceção, browser incompatível, timeout ou erro de troca de token),
 *    cai automaticamente para o fluxo loopback PKCE existente ([OAuthAuthStrategy.LOOPBACK_FALLBACK]).
 * 3. Registra em log sanitizado qual estratégia concluiu ou falhou.
 *
 * Cancelamento de coroutine ([CancellationException]) sempre é propagado.
 */
class OAuthFallbackCoordinator(
    private val providerId: String,
    private val primary: PrimaryOAuthAuthenticator,
    private val logger: OAuthStrategyLogger = OAuthStrategyLogger.ANDROID_DEFAULT,
) {
    /** Última estratégia que autenticou com sucesso nesta instância, se houver. */
    @Volatile
    var lastAuthenticatedStrategy: OAuthAuthStrategy? = null
        private set

    suspend fun authenticate(
        reauth: AccountRef? = null,
        loopbackFallback: suspend () -> ConnectResult,
    ): ConnectResult {
        val primaryFailure: OAuthAttemptResult.Failed? = try {
            when (val primaryResult = primary.authenticate(reauth)) {
                is OAuthAttemptResult.Success -> {
                    lastAuthenticatedStrategy = OAuthAuthStrategy.OAUTH_KMP
                    logger.log(providerId, OAuthAuthStrategy.OAUTH_KMP, "AUTH_SUCCESS", null)
                    return ConnectResult.Connected(primaryResult.account)
                }

                OAuthAttemptResult.Cancelled -> {
                    logger.log(providerId, OAuthAuthStrategy.OAUTH_KMP, "AUTH_CANCELLED", null)
                    return ConnectResult.Cancelled
                }

                is OAuthAttemptResult.Failed -> primaryResult
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Throwable) {
            OAuthAttemptResult.Failed(
                failure = AgentFailure.Unexpected,
                strategy = OAuthAuthStrategy.OAUTH_KMP,
                sanitizedReason = OAuthStrategyLogger.sanitizeReason(
                    error.message ?: error::class.simpleName.orEmpty(),
                ),
            )
        }

        val reason = primaryFailure?.sanitizedReason?.ifBlank { "primary_failed" } ?: "primary_failed"
        logger.log(providerId, OAuthAuthStrategy.OAUTH_KMP, "AUTH_FAILED_FALLBACK", reason)

        return try {
            when (val fallbackResult = loopbackFallback()) {
                is ConnectResult.Connected -> {
                    lastAuthenticatedStrategy = OAuthAuthStrategy.LOOPBACK_FALLBACK
                    logger.log(providerId, OAuthAuthStrategy.LOOPBACK_FALLBACK, "AUTH_SUCCESS", null)
                    fallbackResult
                }

                ConnectResult.Cancelled -> {
                    logger.log(providerId, OAuthAuthStrategy.LOOPBACK_FALLBACK, "AUTH_CANCELLED", null)
                    ConnectResult.Cancelled
                }

                is ConnectResult.Failed -> {
                    val failureName = fallbackResult.failure::class.simpleName ?: "Unknown"
                    logger.log(providerId, OAuthAuthStrategy.LOOPBACK_FALLBACK, "AUTH_FAILED", failureName)
                    fallbackResult
                }
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Throwable) {
            val sanitized = OAuthStrategyLogger.sanitizeReason(
                error.message ?: error::class.simpleName.orEmpty(),
            )
            logger.log(providerId, OAuthAuthStrategy.LOOPBACK_FALLBACK, "AUTH_FAILED", sanitized)
            ConnectResult.Failed(AgentFailure.Unexpected)
        }
    }
}
