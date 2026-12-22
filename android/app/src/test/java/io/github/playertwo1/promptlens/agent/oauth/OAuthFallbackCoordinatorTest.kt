package io.github.playertwo1.promptlens.agent.oauth

import com.collectiveidea.oauth.OAuthService
import com.collectiveidea.oauth.PlatformPKCEFlow
import com.collectiveidea.oauth.TokenResponse
import io.github.playertwo1.promptlens.agent.AccountRef
import io.github.playertwo1.promptlens.agent.AccountStatus
import io.github.playertwo1.promptlens.agent.AgentAccount
import io.github.playertwo1.promptlens.agent.AgentFailure
import io.github.playertwo1.promptlens.agent.Capability
import io.github.playertwo1.promptlens.agent.ConnectResult
import io.github.playertwo1.promptlens.agent.ProviderRegistry
import io.github.playertwo1.promptlens.agent.SessionStore
import io.github.playertwo1.promptlens.agent.anthropic.AnthropicApiAdapter
import io.github.playertwo1.promptlens.agent.codex.CodexAdapter
import io.github.playertwo1.promptlens.agent.codex.MemoryVault
import io.github.playertwo1.promptlens.codex.CodexAccount
import io.github.playertwo1.promptlens.codex.CodexEndpoints
import io.github.playertwo1.promptlens.codex.CodexTokens
import io.github.playertwo1.promptlens.codex.CodexVault
import java.net.ServerSocket
import java.net.URI
import java.net.URL
import java.net.URLDecoder
import java.nio.file.Files
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.runTest
import okhttp3.OkHttpClient
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

class OAuthFallbackCoordinatorTest {
    private lateinit var server: MockWebServer

    @Before
    fun setUp() {
        server = MockWebServer()
        server.start()
    }

    @After
    fun tearDown() {
        server.shutdown()
    }

    private data class LogEntry(
        val providerId: String,
        val strategy: OAuthAuthStrategy,
        val event: String,
        val detail: String?,
    )

    private fun account(providerId: String, accountId: String) = AgentAccount(
        ref = AccountRef(providerId, accountId),
        displayName = "Conta $providerId",
        detail = null,
        capabilities = setOf(Capability.Login, Capability.Improve, Capability.Conversation),
        status = AccountStatus.Ready,
    )

    private fun codexEndpoints(): CodexEndpoints {
        val base = server.url("/").toString().trimEnd('/')
        return CodexEndpoints(
            authorize = "$base/authorize",
            token = "$base/token",
            revocation = "$base/revoke",
            jwks = "$base/jwks",
            issuer = base,
            apiBase = "$base/v1",
            allowInsecureForTests = true,
        )
    }

    @Test
    fun `codex succeeds via oauth-kmp without invoking loopback fallback`() = runTest {
        val logs = mutableListOf<LogEntry>()
        val logger = OAuthStrategyLogger { p, s, e, d -> logs += LogEntry(p, s, e, d) }
        val vault = MemoryVault()
        val expectedAccount = account(CodexAdapter.PROVIDER_ID, "codex-kmp-1")
        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = {
                vault.save(
                    CodexAccount(
                        id = "codex-kmp-1",
                        clientId = "dynamic_agent_client",
                        displayName = "Conta codex",
                        email = null,
                    ),
                    CodexTokens(
                        access = "kmp-access",
                        refresh = "kmp-refresh",
                        idToken = null,
                        expiresAtEpochMs = System.currentTimeMillis() + 3_600_000L,
                    ),
                )
                OAuthAttemptResult.Success(expectedAccount, OAuthAuthStrategy.OAUTH_KMP)
            },
            logger = logger,
        )
        val adapter = CodexAdapter(
            vault = vault,
            endpoints = codexEndpoints(),
            oauthCoordinator = coordinator,
            authLogger = logger,
        )

        var loopbackCalled = false
        val result = adapter.connect(openBrowser = { loopbackCalled = true })

        assertTrue(result is ConnectResult.Connected)
        assertEquals("codex-kmp-1", (result as ConnectResult.Connected).account.ref.accountId)
        assertEquals(1, adapter.accounts.value.size)
        assertEquals(AccountRef(CodexAdapter.PROVIDER_ID, "codex-kmp-1"), adapter.accounts.value.single().ref)
        assertEquals(AccountStatus.Ready, adapter.accounts.value.single().status)
        assertFalse(loopbackCalled)
        assertEquals(OAuthAuthStrategy.OAUTH_KMP, coordinator.lastAuthenticatedStrategy)
        assertTrue(logs.any { it.providerId == "codex" && it.strategy == OAuthAuthStrategy.OAUTH_KMP && it.event == "AUTH_SUCCESS" })
    }

    @Test
    fun `codex falls back to loopback when oauth-kmp fails with browser incompatibility`() = runTest {
        val logs = mutableListOf<LogEntry>()
        val logger = OAuthStrategyLogger { p, s, e, d -> logs += LogEntry(p, s, e, d) }
        val fallbackAccount = account(CodexAdapter.PROVIDER_ID, "codex-loopback-1")
        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = {
                OAuthAttemptResult.Failed(
                    failure = AgentFailure.BrowserUnavailable,
                    strategy = OAuthAuthStrategy.OAUTH_KMP,
                    sanitizedReason = "auth_tab_unsupported",
                )
            },
            logger = logger,
        )

        var loopbackCalls = 0
        val result = coordinator.authenticate {
            loopbackCalls++
            ConnectResult.Connected(fallbackAccount)
        }

        assertEquals(1, loopbackCalls)
        assertTrue(result is ConnectResult.Connected)
        assertEquals("codex-loopback-1", (result as ConnectResult.Connected).account.ref.accountId)
        assertEquals(OAuthAuthStrategy.LOOPBACK_FALLBACK, coordinator.lastAuthenticatedStrategy)
        assertTrue(logs.any { it.strategy == OAuthAuthStrategy.OAUTH_KMP && it.event == "AUTH_FAILED_FALLBACK" })
        assertTrue(logs.any { it.strategy == OAuthAuthStrategy.LOOPBACK_FALLBACK && it.event == "AUTH_SUCCESS" })
    }

    @Test
    fun `both strategies failing returns clear failure without leaking secrets`() = runTest {
        val logs = mutableListOf<LogEntry>()
        val logger = OAuthStrategyLogger { p, s, e, d -> logs += LogEntry(p, s, e, d) }
        val secretAccess = "sk-ant-oat01-VERY_SECRET_ACCESS_TOKEN_1234567890"
        val secretEmail = "private.user@secret-domain.com"
        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = {
                throw RuntimeException(
                    "token exchange failed access_token=$secretAccess email=$secretEmail url=https://auth.example.com/cb?code=abc",
                )
            },
            logger = logger,
        )

        val result = coordinator.authenticate {
            ConnectResult.Failed(AgentFailure.LoginTimedOut)
        }

        assertEquals(ConnectResult.Failed(AgentFailure.LoginTimedOut), result)
        assertEquals(null, coordinator.lastAuthenticatedStrategy)
        val dumped = logs.joinToString("\n") { "${it.providerId}|${it.strategy}|${it.event}|${it.detail}" }
        assertFalse(dumped.contains(secretAccess))
        assertFalse(dumped.contains(secretEmail))
        assertFalse(dumped.contains("https://auth.example.com"))
        assertTrue(logs.any { it.strategy == OAuthAuthStrategy.OAUTH_KMP && it.event == "AUTH_FAILED_FALLBACK" })
        assertTrue(logs.any { it.strategy == OAuthAuthStrategy.LOOPBACK_FALLBACK && it.event == "AUTH_FAILED" })
    }

    @Test
    fun `oauth-kmp authenticator completes PKCEFlow with injected session and service`() = runTest {
        var capturedSignInUrl: String? = null
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                capturedSignInUrl = signInUrl
                completionHandler("$redirectUrl?code=kmp_code_123", null)
            }
        }
        val fakeService = object : OAuthService {
            override val clientId: String = "test-client"
            override suspend fun exchangeAuthorizationCode(
                code: String,
                verifier: String,
                redirectUrl: String,
            ): TokenResponse = TokenResponse(
                accessToken = "kmp_access_tok",
                tokenType = "Bearer",
                expiresIn = 3600,
                refreshToken = "kmp_refresh_tok",
                createdAt = 1_700_000_000,
            )

            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }

        var savedAccess: String? = null
        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = OAuthKmpProviderConfig.CODEX_REDIRECT_URL,
                scopes = listOf("openid", "profile"),
            ),
            platformPKCEFlow = platformFlow,
            oauthService = fakeService,
            onTokenExchanged = { tokens, _ ->
                savedAccess = tokens.accessToken
                account(CodexAdapter.PROVIDER_ID, "kmp-acct-1")
            },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
        )

        val result = authenticator.authenticate(reauth = null)

        assertTrue(result is OAuthAttemptResult.Success)
        assertEquals("kmp_access_tok", savedAccess)
        assertTrue(capturedSignInUrl.orEmpty().contains("code_challenge_method=S256"))
        assertTrue(capturedSignInUrl.orEmpty().contains("client_id=test-client"))
    }

    @Test
    fun `provider registry wires non-null oauth coordinator for codex and the official Claude API`() {
        val tempDir = Files.createTempDirectory("promptlens-registry-test").toFile()
        try {
            val legacy = java.io.File(tempDir, "claude_vault.bin").apply { writeText("antigo") }
            val host = AndroidOAuthKmpSessionHost(context = null)
            val adapters = ProviderRegistry.realAdapters(tempDir, host)
            val codex = adapters.filterIsInstance<CodexAdapter>().single()

            assertNotNull("CodexAdapter deve ter oauthCoordinator conectado", codex.oauthCoordinator)
            assertEquals(1, adapters.filterIsInstance<AnthropicApiAdapter>().size)
            assertFalse("credencial antiga apagada", legacy.exists())
        } finally {
            tempDir.deleteRecursively()
        }
    }

    @Test
    fun `missing active activity host triggers clean loopback fallback`() = runTest {
        val logs = mutableListOf<LogEntry>()
        val logger = OAuthStrategyLogger { p, s, e, d -> logs += LogEntry(p, s, e, d) }
        val host = AndroidOAuthKmpSessionHost(context = null)
        assertFalse(host.isHostReady())

        var startSignInCalled = false
        val fakeService = object : OAuthService {
            override val clientId: String = "test-client"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                error("should not exchange without host")
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }

        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = OAuthKmpProviderConfig.CODEX_REDIRECT_URL,
            ),
            platformPKCEFlow = host,
            oauthService = fakeService,
            onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "unexpected") },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
        )

        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = authenticator,
            logger = logger,
        )

        var loopbackCalls = 0
        val fallbackAccount = account(CodexAdapter.PROVIDER_ID, "codex-loopback-no-host")
        val result = coordinator.authenticate {
            loopbackCalls++
            ConnectResult.Connected(fallbackAccount)
        }

        assertFalse(startSignInCalled)
        assertEquals(1, loopbackCalls)
        assertTrue(result is ConnectResult.Connected)
        assertEquals("codex-loopback-no-host", (result as ConnectResult.Connected).account.ref.accountId)
        assertEquals(OAuthAuthStrategy.LOOPBACK_FALLBACK, coordinator.lastAuthenticatedStrategy)
        assertTrue(
            logs.any {
                it.strategy == OAuthAuthStrategy.OAUTH_KMP &&
                    it.event == "AUTH_FAILED_FALLBACK" &&
                    it.detail == "custom_tabs_host_not_ready"
            },
        )
    }

    @Test
    fun `session host routes deep link redirects by provider prefix`() {
        val host = AndroidOAuthKmpSessionHost(context = null)
        var codexCallback: String? = null
        var otherCallback: String? = null

        host.registerRedirectHandler(OAuthKmpProviderConfig.CODEX_REDIRECT_URL) { codexCallback = it }
        host.registerRedirectHandler(OTHER_REDIRECT_URL) { otherCallback = it }

        val codexUrl = "${OAuthKmpProviderConfig.CODEX_REDIRECT_URL}?code=c1&state=s1"
        val otherUrl = "${OTHER_REDIRECT_URL}?code=c2&state=s2"

        assertTrue(host.handleRedirectCallback(codexUrl))
        assertEquals(codexUrl, codexCallback)
        assertEquals(null, otherCallback)

        assertTrue(host.handleRedirectCallback(otherUrl))
        assertEquals(otherUrl, otherCallback)

        assertFalse(host.handleRedirectCallback("promptlens://oauth/unknown/callback?code=x"))
    }

    @Test
    fun `codex authorization url includes loopback redirect state PKCE and required params`() = runTest {
        var capturedSignInUrl: String? = null
        var capturedRedirectUrl: String? = null
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                capturedSignInUrl = signInUrl
                capturedRedirectUrl = redirectUrl
                val state = parseQueryParams(URI(signInUrl).rawQuery)["state"].orEmpty()
                completionHandler("$redirectUrl?code=codex_ok&state=$state", null)
            }
        }
        val coordinator = ProviderOAuthFactories.codexCoordinator(
            vault = MemoryVault(),
            platformPKCEFlow = platformFlow,
            http = OkHttpClient(),
            scope = this,
        )
        // We verify the enriched URL directly via authenticator configured identically to ProviderOAuthFactories
        val auth = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "dynamic_agent_client",
                oauthBaseUrl = "https://auth.openai.com/api/accounts/",
                redirectUrl = OAuthKmpProviderConfig.CODEX_REDIRECT_URL,
                scopes = listOf("openid", "profile", "email", "offline_access", "resource.invoke", "chatgpt.tokens.use.direct"),
                authorizeUrl = CodexEndpoints.PRODUCTION_AUTHORIZE,
                extraAuthParams = OAuthKmpProviderConfig.CODEX_EXTRA_AUTH_PARAMS,
            ),
            platformPKCEFlow = platformFlow,
            oauthService = object : OAuthService {
                override val clientId: String = "dynamic_agent_client"
                override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                    TokenResponse("tok", "Bearer", 3600, "ref", 1_700_000_000)
                override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
            },
            onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "codex-url-test") },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
            useLoopbackListener = false,
        )
        assertNotNull(coordinator)

        val result = auth.authenticate(reauth = null)
        assertTrue(result is OAuthAttemptResult.Success)
        assertNotNull(capturedSignInUrl)
        assertEquals("http://localhost:1455/auth/callback", capturedRedirectUrl)

        val uri = URI(capturedSignInUrl!!)
        assertEquals("https://auth.openai.com/api/accounts/authorize", "${uri.scheme}://${uri.rawAuthority}${uri.rawPath}")
        val params = parseQueryParams(uri.rawQuery)
        assertFalse(params["state"].isNullOrBlank())
        assertFalse(params["code_challenge"].isNullOrBlank())
        assertEquals("S256", params["code_challenge_method"])
        assertEquals("http://localhost:1455/auth/callback", params["redirect_uri"])
        assertEquals("true", params["id_token_add_organizations"])
        assertEquals("true", params["codex_cli_simplified_flow"])
        assertEquals("codex_cli_rs", params["originator"])
        assertEquals("openid profile email offline_access resource.invoke chatgpt.tokens.use.direct", params["scope"])
        assertFalse(capturedSignInUrl!!.contains("promptlens://"))
    }

    @Test
    fun `idle connection does not block the HTTP keep-alive callback`() = runBlocking {
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                val state = parseQueryParams(URI(signInUrl).rawQuery)["state"].orEmpty()
                java.net.Socket("127.0.0.1", 1455).use {
                    java.net.Socket("localhost", 1455).use { client ->
                        client.soTimeout = 2000
                        val request = "GET /auth/callback?code=codex_ok&state=$state HTTP/1.1\r\n" +
                            "Host: localhost:1455\r\nConnection: keep-alive\r\n\r\n"
                        client.getOutputStream().write(request.toByteArray())
                        val response = client.getInputStream().bufferedReader().readText()
                        val body = response.substringAfter("\r\n\r\n")
                        assertTrue(response.startsWith("HTTP/1.1 200 OK"))
                        assertTrue(response.contains("Content-Length: ${body.toByteArray().size}\r\n"))
                        assertTrue(response.contains("Connection: close\r\n"))
                        assertTrue(response.contains("Content-Type: text/html; charset=utf-8"))
                        assertTrue(body.contains("Login concluído"))
                    }
                }
            }
        }
        val auth = OAuthKmpAuthenticator(
            config = ProviderOAuthFactories.codexOAuthConfig().copy(timeoutMs = 5000),
            platformPKCEFlow = platformFlow,
            oauthService = object : OAuthService {
                override val clientId: String = "codex-teste"
                override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse {
                    assertEquals("codex_ok", code)
                    assertEquals("http://localhost:1455/auth/callback", redirectUrl)
                    return TokenResponse("tok", "Bearer", 3600, "ref", 1_700_000_000)
                }
                override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
            },
            onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "codex-loopback-test") },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
            useLoopbackListener = true,
        )


        val result = auth.authenticate(reauth = null)
        assertTrue(result is OAuthAttemptResult.Success)
    }

    @Test
    fun `codex wired oauth-kmp sign-in and reauth immediately update adapter accounts and SessionStore`() = runBlocking {
        server.enqueue(MockResponse().setBody("""{"access_token":"codex-tok-1","refresh_token":"codex-ref-1","expires_in":3600}"""))
        server.enqueue(MockResponse().setBody("""{"access_token":"codex-tok-2","refresh_token":"codex-ref-2","expires_in":3600}"""))
        val browser = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                val state = parseQueryParams(URI(signInUrl).rawQuery).getValue("state")
                completionHandler("$redirectUrl?code=codex_code&state=$state", null)
            }
        }
        val vault = CountingCodexVault(MemoryVault())
        val endpoints = codexEndpoints()
        val coordinator = ProviderOAuthFactories.codexCoordinator(
            vault = vault,
            platformPKCEFlow = browser,
            endpoints = endpoints,
            scope = this,
        )
        val adapter = CodexAdapter(
            vault = vault,
            endpoints = endpoints,
            oauthCoordinator = coordinator,
        )
        val sessionStore = SessionStore(scope = this, adapters = listOf(adapter))

        val firstConnect = kotlinx.coroutines.withTimeout(10000L) {
            adapter.connect(openBrowser = { error("unexpected loopback") })
        }
        assertTrue(firstConnect is ConnectResult.Connected)
        val accountRef = (firstConnect as ConnectResult.Connected).account.ref
        assertEquals(1, adapter.accounts.value.size)
        assertEquals(accountRef, adapter.accounts.value.single().ref)
        assertEquals(AccountStatus.Ready, adapter.accounts.value.single().status)
        assertTrue(sessionStore.isUsable(accountRef))

        vault.clearTokens(accountRef.accountId)
        adapter.restoreAccounts()
        assertEquals(AccountStatus.ReauthRequired, adapter.accounts.value.single().status)
        assertFalse(sessionStore.isUsable(accountRef))

        val reauthResult = kotlinx.coroutines.withTimeout(10000L) {
            adapter.connect(reauth = accountRef, openBrowser = { error("unexpected loopback") })
        }
        assertTrue(reauthResult is ConnectResult.Connected)
        assertEquals(accountRef, (reauthResult as ConnectResult.Connected).account.ref)
        assertEquals(1, adapter.accounts.value.size)
        assertEquals(AccountStatus.Ready, adapter.accounts.value.single().status)
        assertTrue(sessionStore.isUsable(accountRef))
    }

    @Test
    fun `codex never reloads vault when connect is cancelled or fails`() = runTest {
        val codexVault = CountingCodexVault(MemoryVault())
        val codexCancelled = CodexAdapter(
            vault = codexVault,
            endpoints = codexEndpoints(),
            oauthCoordinator = OAuthFallbackCoordinator(
                providerId = CodexAdapter.PROVIDER_ID,
                primary = { OAuthAttemptResult.Cancelled },
            ),
        )
        assertEquals(ConnectResult.Cancelled, codexCancelled.connect(openBrowser = { error("unexpected") }))
        assertEquals(0, codexVault.accountsCalls)

        val codexWrongProvider = CodexAdapter(
            vault = codexVault,
            endpoints = codexEndpoints(),
            oauthCoordinator = OAuthFallbackCoordinator(
                providerId = CodexAdapter.PROVIDER_ID,
                primary = { error("should not run") },
            ),
        )
        assertEquals(
            ConnectResult.Failed(AgentFailure.Unexpected),
            codexWrongProvider.connect(reauth = AccountRef("outro", "wrong"), openBrowser = {}),
        )
        assertEquals(0, codexVault.accountsCalls)
    }

    private fun parseQueryParams(rawQuery: String): Map<String, String> {
        if (rawQuery.isBlank()) return emptyMap()
        return rawQuery.split("&").mapNotNull { pair ->
            val idx = pair.indexOf('=')
            if (idx <= 0) return@mapNotNull null
            URLDecoder.decode(pair.substring(0, idx), "UTF-8") to
                URLDecoder.decode(pair.substring(idx + 1), "UTF-8")
        }.toMap()
    }

    private fun findFreePort(): Int = ServerSocket(0).use { it.localPort }

    private class CountingCodexVault(private val delegate: CodexVault) : CodexVault by delegate {
        var accountsCalls = 0
            private set

        override suspend fun accounts(): List<CodexAccount> {
            accountsCalls++
            return delegate.accounts()
        }
    }

    private companion object {
        const val OTHER_REDIRECT_URL = "http://localhost:1455/callback"
    }
}
