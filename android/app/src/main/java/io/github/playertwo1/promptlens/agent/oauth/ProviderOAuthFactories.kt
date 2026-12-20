package io.github.playertwo1.promptlens.agent.oauth

import com.collectiveidea.oauth.OAuthService
import com.collectiveidea.oauth.PlatformPKCEFlow
import com.collectiveidea.oauth.TokenResponse
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.claude.ClaudeAccount
import io.github.playertwo1.promptlens.agent.claude.ClaudeAdapter
import io.github.playertwo1.promptlens.agent.claude.ClaudeEndpoints
import io.github.playertwo1.promptlens.agent.claude.ClaudeTokens
import io.github.playertwo1.promptlens.agent.claude.ClaudeVault
import io.github.playertwo1.promptlens.agent.codex.CodexAdapter
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexEndpoints
import io.github.playertwo1.promptlens.codex.CodexTokens
import io.github.playertwo1.promptlens.codex.CodexVault
import java.io.IOException
import java.util.UUID
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import okhttp3.FormBody
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/**
 * Fábricas que conectam `oauth-kmp` (0.1.2) aos contratos e cofres cifrados (Keystore) de Codex e Claude,
 * preservando client IDs, escopos e headers OAuth de cada provedor.
 */
object ProviderOAuthFactories {
    private val JSON = Json { ignoreUnknownKeys = true }
    private val JSON_MEDIA_TYPE = "application/json; charset=utf-8".toMediaType()

    private const val CODEX_CLIENT_ID = "dynamic_agent_client"
    private const val CODEX_SCOPES = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"

    internal fun codexOAuthConfig(endpoints: CodexEndpoints = CodexEndpoints()): OAuthKmpProviderConfig =
        OAuthKmpProviderConfig(
            providerId = CodexAdapter.PROVIDER_ID,
            clientId = CODEX_CLIENT_ID,
            oauthBaseUrl = deriveOAuthBaseUrl(endpoints.authorize),
            redirectUrl = OAuthKmpProviderConfig.CODEX_REDIRECT_URL,
            scopes = CODEX_SCOPES.split(' '),
            authorizeUrl = endpoints.authorize,
            extraAuthParams = OAuthKmpProviderConfig.CODEX_EXTRA_AUTH_PARAMS,
            preferExternalBrowser = false,
        )

    internal fun claudeOAuthConfig(endpoints: ClaudeEndpoints = ClaudeEndpoints()): OAuthKmpProviderConfig =
        OAuthKmpProviderConfig(
            providerId = ClaudeAdapter.PROVIDER_ID,
            clientId = ClaudeAdapter.CLIENT_ID,
            oauthBaseUrl = deriveOAuthBaseUrl(endpoints.authorizeUrl),
            redirectUrl = OAuthKmpProviderConfig.CLAUDE_REDIRECT_URL,
            scopes = ClaudeAdapter.SCOPES.split(' '),
            authorizeUrl = endpoints.authorizeUrl,
            extraAuthParams = OAuthKmpProviderConfig.CLAUDE_EXTRA_AUTH_PARAMS,
            preferExternalBrowser = true,
        )

    /** Cria o coordenador `oauth-kmp` -> loopback fallback para o Codex. */
    fun codexCoordinator(
        vault: CodexVault,
        platformPKCEFlow: PlatformPKCEFlow,
        endpoints: CodexEndpoints = CodexEndpoints(),
        http: OkHttpClient = OkHttpClient(),
        clock: () -> Long = { System.currentTimeMillis() },
        logger: OAuthStrategyLogger = OAuthStrategyLogger.ANDROID_DEFAULT,
        scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
    ): OAuthFallbackCoordinator {
        val oauthService = OkHttpOAuthService(
            http = http,
            clientId = CODEX_CLIENT_ID,
            tokenUrl = endpoints.token,
            clock = clock,
            extraFormParams = mapOf("resource" to endpoints.apiBase),
        )
        val authenticator = OAuthKmpAuthenticator(
            config = codexOAuthConfig(endpoints),
            platformPKCEFlow = platformPKCEFlow,
            oauthService = oauthService,
            onTokenExchanged = { tokenResponse, reauth ->
                val accountId = reauth?.accountId ?: UUID.randomUUID().toString()
                val existing = vault.accounts().firstOrNull { it.id == accountId }
                val account = CodexAccount(
                    id = accountId,
                    clientId = existing?.clientId ?: CODEX_CLIENT_ID,
                    displayName = existing?.displayName ?: "Conta ChatGPT",
                    email = existing?.email,
                )
                vault.save(
                    account,
                    CodexTokens(
                        access = tokenResponse.accessToken,
                        refresh = tokenResponse.refreshToken.orEmpty(),
                        idToken = null,
                        expiresAtEpochMs = clock() + tokenResponse.expiresIn.toLong() * 1000L,
                    ),
                )
                AgentAccount(
                    ref = AccountRef(CodexAdapter.PROVIDER_ID, account.id),
                    displayName = account.displayName ?: account.email ?: "Conta ChatGPT",
                    detail = account.email?.takeIf { account.displayName != null },
                    capabilities = CodexAdapter.CAPABILITIES,
                    status = AccountStatus.Ready,
                )
            },
            externalScope = scope,
        )
        return OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = authenticator,
            logger = logger,
        )
    }

    /** Cria o coordenador `oauth-kmp` -> loopback fallback para o Claude. */
    fun claudeCoordinator(
        vault: ClaudeVault,
        platformPKCEFlow: PlatformPKCEFlow,
        endpoints: ClaudeEndpoints = ClaudeEndpoints(),
        http: OkHttpClient = OkHttpClient(),
        clock: () -> Long = { System.currentTimeMillis() },
        logger: OAuthStrategyLogger = OAuthStrategyLogger.ANDROID_DEFAULT,
        scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO),
    ): OAuthFallbackCoordinator {
        val stateRef = AtomicReference<String?>(null)
        val oauthService = OkHttpClaudeOAuthService(
            http = http,
            clientId = ClaudeAdapter.CLIENT_ID,
            tokenUrl = endpoints.tokenUrl,
            scopes = ClaudeAdapter.SCOPES,
            clock = clock,
            stateProvider = { stateRef.get() },
        )
        val authenticator = OAuthKmpAuthenticator(
            config = claudeOAuthConfig(endpoints),
            platformPKCEFlow = platformPKCEFlow,
            oauthService = oauthService,
            onTokenExchanged = { tokenResponse, reauth ->
                val accountId = reauth?.accountId ?: UUID.randomUUID().toString()
                val existing = vault.accounts().firstOrNull { it.id == accountId }
                val account = ClaudeAccount(
                    id = accountId,
                    email = existing?.email,
                    displayName = existing?.displayName ?: existing?.email ?: "Claude",
                )
                vault.save(
                    account,
                    ClaudeTokens(
                        accessToken = tokenResponse.accessToken,
                        refreshToken = tokenResponse.refreshToken.orEmpty(),
                        expiresAtMs = clock() + tokenResponse.expiresIn.toLong() * 1000L,
                    ),
                )
                AgentAccount(
                    ref = AccountRef(ClaudeAdapter.PROVIDER_ID, account.id),
                    displayName = account.displayName ?: "Claude",
                    detail = account.email,
                    capabilities = setOf(Capability.Login, Capability.Improve, Capability.Conversation, Capability.Cancel),
                    status = AccountStatus.Ready,
                )
            },
            externalScope = scope,
            stateRef = stateRef,
        )
        return OAuthFallbackCoordinator(
            providerId = ClaudeAdapter.PROVIDER_ID,
            primary = authenticator,
            logger = logger,
        )
    }

    private fun deriveOAuthBaseUrl(authorizeUrl: String): String {
        val marker = "oauth/authorize"
        val idx = authorizeUrl.indexOf(marker)
        return if (idx >= 0) {
            authorizeUrl.substring(0, idx)
        } else {
            authorizeUrl.substringBeforeLast('/').trimEnd('/') + "/"
        }
    }

    private class OkHttpOAuthService(
        private val http: OkHttpClient,
        override val clientId: String,
        private val tokenUrl: String,
        private val clock: () -> Long,
        private val extraFormParams: Map<String, String> = emptyMap(),
    ) : OAuthService {
        override suspend fun exchangeAuthorizationCode(
            code: String,
            verifier: String,
            redirectUrl: String,
        ): TokenResponse {
            val form = FormBody.Builder()
                .add("grant_type", "authorization_code")
                .add("client_id", clientId)
                .add("code", code)
                .add("code_verifier", verifier)
                .add("redirect_uri", redirectUrl)
                .apply { extraFormParams.forEach { (k, v) -> add(k, v) } }
                .build()
            val req = Request.Builder().url(tokenUrl).post(form).build()
            return executeTokenRequest(http, req, clock)
        }

        override suspend fun refreshTokens(refreshToken: String): TokenResponse {
            val form = FormBody.Builder()
                .add("grant_type", "refresh_token")
                .add("client_id", clientId)
                .add("refresh_token", refreshToken)
                .build()
            val req = Request.Builder().url(tokenUrl).post(form).build()
            return executeTokenRequest(http, req, clock)
        }
    }

    private class OkHttpClaudeOAuthService(
        private val http: OkHttpClient,
        override val clientId: String,
        private val tokenUrl: String,
        private val scopes: String,
        private val clock: () -> Long,
        private val stateProvider: () -> String? = { null },
    ) : OAuthService {
        override suspend fun exchangeAuthorizationCode(
            code: String,
            verifier: String,
            redirectUrl: String,
        ): TokenResponse {
            val payload = buildJsonObject {
                put("grant_type", "authorization_code")
                put("code", code)
                put("redirect_uri", redirectUrl)
                put("client_id", clientId)
                put("code_verifier", verifier)
                stateProvider()?.takeIf { it.isNotBlank() }?.let { put("state", it) }
            }.toString()
            val req = Request.Builder()
                .url(tokenUrl)
                .header("Content-Type", "application/json")
                .post(payload.toRequestBody(JSON_MEDIA_TYPE))
                .build()
            return executeTokenRequest(http, req, clock)
        }

        override suspend fun refreshTokens(refreshToken: String): TokenResponse {
            val payload = buildJsonObject {
                put("grant_type", "refresh_token")
                put("refresh_token", refreshToken)
                put("client_id", clientId)
                put("scope", scopes)
            }.toString()
            val req = Request.Builder()
                .url(tokenUrl)
                .header("Content-Type", "application/json")
                .post(payload.toRequestBody(JSON_MEDIA_TYPE))
                .build()
            return executeTokenRequest(http, req, clock)
        }
    }

    private fun executeTokenRequest(
        http: OkHttpClient,
        request: Request,
        clock: () -> Long,
    ): TokenResponse {
        http.newCall(request).execute().use { res ->
            if (!res.isSuccessful) {
                throw IOException("token_exchange_http_${res.code}")
            }
            val raw = res.body?.string() ?: throw IOException("token_exchange_empty_body")
            val obj = JSON.parseToJsonElement(raw).jsonObject
            val accessToken = obj["access_token"]?.jsonPrimitive?.contentOrNull
                ?: throw IOException("token_exchange_missing_access_token")
            val nowSec = (clock() / 1000L).toInt()
            return TokenResponse(
                accessToken = accessToken,
                tokenType = obj["token_type"]?.jsonPrimitive?.contentOrNull ?: "Bearer",
                expiresIn = obj["expires_in"]?.jsonPrimitive?.intOrNull ?: 3600,
                refreshToken = obj["refresh_token"]?.jsonPrimitive?.contentOrNull,
                createdAt = obj["created_at"]?.jsonPrimitive?.intOrNull ?: nowSec,
                scope = obj["scope"]?.jsonPrimitive?.contentOrNull,
            )
        }
    }
}
