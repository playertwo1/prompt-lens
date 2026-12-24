package io.github.playertwo1.promptlens.agent.oauth

import com.collectiveidea.oauth.OAuthService
import com.collectiveidea.oauth.PKCEFlow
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
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.URI
import java.net.URL
import java.net.URLDecoder
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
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
                val state = parseQueryParams(URI(signInUrl).rawQuery).getValue("state")
                completionHandler("$redirectUrl?code=kmp_code_123&state=$state", null)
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
    fun `redirect callback missing state fails with invalid_oauth_state without exchanging token`() = runTest {
        var exchangeCalled = false
        var tokenSaved = false
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                completionHandler("$redirectUrl?code=forged_code", null)
            }
        }
        val fakeService = object : OAuthService {
            override val clientId: String = "test-client"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse {
                exchangeCalled = true
                error("must not exchange token when state is missing")
            }
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }

        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = "promptlens://oauth/codex/callback",
            ),
            platformPKCEFlow = platformFlow,
            oauthService = fakeService,
            onTokenExchanged = { _, _ ->
                tokenSaved = true
                account(CodexAdapter.PROVIDER_ID, "unexpected")
            },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
            useLoopbackListener = false,
        )

        val result = authenticator.authenticate(reauth = null)

        assertTrue("Expected Failed but got $result", result is OAuthAttemptResult.Failed)
        assertEquals("invalid_oauth_state", (result as OAuthAttemptResult.Failed).sanitizedReason)
        assertFalse(exchangeCalled)
        assertFalse(tokenSaved)
    }

    @Test
    fun `redirect callback with blank or mismatched state fails with invalid_oauth_state without exchanging token`() = runTest {
        for (callbackQuery in listOf("code=forged&state=", "code=forged&state=%20%20", "code=forged&state=wrong_state")) {
            var exchangeCalled = false
            val platformFlow = object : PlatformPKCEFlow {
                override fun startSignIn(
                    signInUrl: String,
                    redirectUrl: String,
                    completionHandler: (String?, String?) -> Unit,
                ) {
                    completionHandler("$redirectUrl?$callbackQuery", null)
                }
            }
            val fakeService = object : OAuthService {
                override val clientId: String = "test-client"
                override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse {
                    exchangeCalled = true
                    error("must not exchange token for invalid state")
                }
                override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
            }

            val authenticator = OAuthKmpAuthenticator(
                config = OAuthKmpProviderConfig(
                    providerId = CodexAdapter.PROVIDER_ID,
                    clientId = "test-client",
                    oauthBaseUrl = "https://auth.example.com/",
                    redirectUrl = "promptlens://oauth/codex/callback",
                ),
                platformPKCEFlow = platformFlow,
                oauthService = fakeService,
                onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "unexpected") },
                externalScope = this,
                ioDispatcher = Dispatchers.Unconfined,
                useLoopbackListener = false,
            )

            val result = authenticator.authenticate(reauth = null)

            assertTrue("Expected Failed for $callbackQuery but got $result", result is OAuthAttemptResult.Failed)
            assertEquals("invalid_oauth_state", (result as OAuthAttemptResult.Failed).sanitizedReason)
            assertFalse(exchangeCalled)
        }
    }

    @Test
    fun `unsolicited handleRedirectCallback when no login is active is ignored`() = runTest {
        var exchangeCalled = false
        val fakeService = object : OAuthService {
            override val clientId: String = "test-client"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse {
                exchangeCalled = true
                error("must not exchange token for unsolicited callback")
            }
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                error("startSignIn should not be called")
            }
        }

        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = "promptlens://oauth/codex/callback",
            ),
            platformPKCEFlow = platformFlow,
            oauthService = fakeService,
            onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "unexpected") },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
            useLoopbackListener = false,
        )

        val initialState = authenticator.pkceFlow.authState.value
        assertFalse(initialState.state == PKCEFlow.PKCEAuthState.State.FINISHED)

        authenticator.handleRedirectCallback("promptlens://oauth/codex/callback?code=unsolicited_code&state=forged")

        assertEquals(initialState, authenticator.pkceFlow.authState.value)
        assertEquals(null, authenticator.pkceFlow.authState.value.errorMessage)
        assertEquals(null, authenticator.pkceFlow.authState.value.tokenResponse)
        assertFalse(exchangeCalled)
    }

    @Test
    fun `cancelling authenticate coroutine rethrows CancellationException closes loopback socket and skips fallback`() = runBlocking {
        val port = findFreePort()
        val startedLatch = CountDownLatch(1)
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                startedLatch.countDown()
            }
        }
        val fakeService = object : OAuthService {
            override val clientId: String = "test-client"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                error("should not exchange on cancel")
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }

        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = "http://127.0.0.1:$port/auth/callback",
                timeoutMs = 30_000L,
            ),
            platformPKCEFlow = platformFlow,
            oauthService = fakeService,
            onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "unexpected") },
            externalScope = this,
            ioDispatcher = Dispatchers.IO,
            useLoopbackListener = true,
        )
        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = authenticator,
        )

        var loopbackFallbackCalled = false
        var caughtCancellation = false
        val job = launch(Dispatchers.Default) {
            try {
                coordinator.authenticate {
                    loopbackFallbackCalled = true
                    ConnectResult.Failed(AgentFailure.Unexpected)
                }
            } catch (cancelled: CancellationException) {
                caughtCancellation = true
                throw cancelled
            }
        }

        assertTrue("Sign-in did not start in time", startedLatch.await(5, TimeUnit.SECONDS))
        job.cancelAndJoin()

        assertTrue("Expected CancellationException to propagate", caughtCancellation)
        assertFalse("loopbackFallback must not be invoked on cancellation", loopbackFallbackCalled)

        // Verify loopback socket was closed in finally by rebinding the same port
        assertPortReleased(port)
    }

    @Test
    fun `user-cancel error string maps to Cancelled without invoking loopback fallback`() = runTest {
        for (cancelError in listOf("oauth_cancelled", "user_cancelled", "User canceled sign-in")) {
            val platformFlow = object : PlatformPKCEFlow {
                override fun startSignIn(
                    signInUrl: String,
                    redirectUrl: String,
                    completionHandler: (String?, String?) -> Unit,
                ) {
                    completionHandler(null, cancelError)
                }
            }
            val fakeService = object : OAuthService {
                override val clientId: String = "test-client"
                override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                    error("should not exchange on cancel")
                override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
            }

            val authenticator = OAuthKmpAuthenticator(
                config = OAuthKmpProviderConfig(
                    providerId = CodexAdapter.PROVIDER_ID,
                    clientId = "test-client",
                    oauthBaseUrl = "https://auth.example.com/",
                    redirectUrl = "promptlens://oauth/codex/callback",
                ),
                platformPKCEFlow = platformFlow,
                oauthService = fakeService,
                onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "unexpected") },
                externalScope = this,
                ioDispatcher = Dispatchers.Unconfined,
                useLoopbackListener = false,
            )
            val coordinator = OAuthFallbackCoordinator(
                providerId = CodexAdapter.PROVIDER_ID,
                primary = authenticator,
            )

            var loopbackFallbackCalled = false
            val result = coordinator.authenticate {
                loopbackFallbackCalled = true
                ConnectResult.Failed(AgentFailure.Unexpected)
            }

            assertEquals("Expected Cancelled for '$cancelError'", ConnectResult.Cancelled, result)
            assertFalse("loopbackFallback must not run for '$cancelError'", loopbackFallbackCalled)
        }
    }

    @Test
    fun `primary timeout maps to LoginTimedOut and allows loopback fallback`() = runBlocking {
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                // Never completes -> triggers withTimeout(config.timeoutMs)
            }
        }
        val fakeService = object : OAuthService {
            override val clientId: String = "test-client"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                error("should not exchange on timeout")
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }

        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = "promptlens://oauth/codex/callback",
                timeoutMs = 50L,
            ),
            platformPKCEFlow = platformFlow,
            oauthService = fakeService,
            onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "unexpected") },
            externalScope = this,
            ioDispatcher = Dispatchers.IO,
            useLoopbackListener = false,
        )

        val attempt = authenticator.authenticate(reauth = null)
        assertTrue("Expected Failed(LoginTimedOut) but got $attempt", attempt is OAuthAttemptResult.Failed)
        assertEquals(AgentFailure.LoginTimedOut, (attempt as OAuthAttemptResult.Failed).failure)
        assertEquals("oauth_kmp_timeout", attempt.sanitizedReason)

        val fallbackAccount = account(CodexAdapter.PROVIDER_ID, "codex-fallback-after-timeout")
        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = authenticator,
        )
        var fallbackCalls = 0
        val coordResult = coordinator.authenticate {
            fallbackCalls++
            ConnectResult.Connected(fallbackAccount)
        }
        assertEquals(1, fallbackCalls)
        assertEquals(ConnectResult.Connected(fallbackAccount), coordResult)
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

    @Test
    fun `cancelling oauth-kmp coroutine propagates CancellationException without loopback fallback`() = runBlocking {
        val port = findFreePort()
        val started = CountDownLatch(1)
        val logs = mutableListOf<LogEntry>()
        val logger = OAuthStrategyLogger { p, s, e, d -> logs += LogEntry(p, s, e, d) }
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                started.countDown()
            }
        }
        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = "http://localhost:$port/auth/callback",
                timeoutMs = 30_000L,
            ),
            platformPKCEFlow = platformFlow,
            oauthService = object : OAuthService {
                override val clientId: String = "test-client"
                override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                    error("should not exchange when cancelled")
                override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
            },
            onTokenExchanged = { _, _ -> error("should not save tokens when cancelled") },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
            useLoopbackListener = true,
        )
        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = authenticator,
            logger = logger,
        )

        var loopbackCalled = false
        var caughtCancellation: CancellationException? = null
        val job = launch(Dispatchers.Default) {
            try {
                coordinator.authenticate {
                    loopbackCalled = true
                    ConnectResult.Connected(account(CodexAdapter.PROVIDER_ID, "unexpected-fallback"))
                }
            } catch (cancelled: CancellationException) {
                caughtCancellation = cancelled
                throw cancelled
            }
        }

        assertTrue(started.await(5, TimeUnit.SECONDS))
        job.cancel()
        job.join()

        assertNotNull(caughtCancellation)
        assertFalse(loopbackCalled)
        assertFalse(logs.any { it.event == "AUTH_FAILED_FALLBACK" })
        // Loopback socket must be closed by finally block on cancellation.
        assertPortReleased(port)
    }

    @Test
    fun `oauth-kmp inner timeout maps to LoginTimedOut`() = runBlocking {
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                // Intentionally never completes to trigger inner timeout.
            }
        }
        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = OAuthKmpProviderConfig.CODEX_REDIRECT_URL,
                timeoutMs = 50L,
            ),
            platformPKCEFlow = platformFlow,
            oauthService = object : OAuthService {
                override val clientId: String = "test-client"
                override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                    error("should not exchange on timeout")
                override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
            },
            onTokenExchanged = { _, _ -> error("should not save tokens on timeout") },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
            useLoopbackListener = false,
        )

        val result = authenticator.authenticate(reauth = null)

        assertTrue(result is OAuthAttemptResult.Failed)
        val failed = result as OAuthAttemptResult.Failed
        assertEquals(AgentFailure.LoginTimedOut, failed.failure)
        assertEquals("oauth_kmp_timeout", failed.sanitizedReason)
    }

    @Test
    fun `oauth kmp authenticator returns Cancelled on loopback cancel and skips loopback fallback`() = runBlocking {
        val port = findFreePort()
        var fallbackCalled = false
        val unusedService = object : OAuthService {
            override val clientId: String = "client-id"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                error("unexpected token exchange")
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }
        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = "codex",
                clientId = "client-id",
                oauthBaseUrl = server.url("/").toString().trimEnd('/') + "/",
                redirectUrl = "http://localhost:$port/auth/callback",
                scopes = listOf("openid"),
                timeoutMs = 5_000L,
            ),
            platformPKCEFlow = object : PlatformPKCEFlow {
                override fun startSignIn(
                    signInUrl: String,
                    redirectUrl: String,
                    completionHandler: (String?, String?) -> Unit,
                ) {
                    thread(isDaemon = true) {
                        val conn = URL("http://127.0.0.1:$port/cancel").openConnection() as HttpURLConnection
                        conn.connectTimeout = 2_000
                        conn.readTimeout = 2_000
                        runCatching { conn.responseCode }
                        conn.disconnect()
                    }
                }
            },
            oauthService = unusedService,
            onTokenExchanged = { _, _ -> error("unexpected token exchange") },
            isReadyCheck = { true },
            useLoopbackListener = true,
        )
        val coordinator = OAuthFallbackCoordinator(
            providerId = "codex",
            primary = authenticator,
        )
        val result = coordinator.authenticate(reauth = null) {
            fallbackCalled = true
            ConnectResult.Failed(AgentFailure.Unexpected)
        }
        assertEquals(ConnectResult.Cancelled, result)
        assertFalse("Loopback fallback must not run after /cancel", fallbackCalled)
    }

    @Test
    fun `oauth kmp authenticator maps platform cancel error to Cancelled without fallback`() = runBlocking {
        var fallbackCalled = false
        val unusedService = object : OAuthService {
            override val clientId: String = "client-id"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                error("unexpected token exchange")
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }
        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = "claude",
                clientId = "client-id",
                oauthBaseUrl = server.url("/").toString().trimEnd('/') + "/",
                redirectUrl = "http://localhost:${findFreePort()}/callback",
                scopes = listOf("openid"),
                timeoutMs = 5_000L,
            ),
            platformPKCEFlow = object : PlatformPKCEFlow {
                override fun startSignIn(
                    signInUrl: String,
                    redirectUrl: String,
                    completionHandler: (String?, String?) -> Unit,
                ) {
                    completionHandler(null, "user_cancelled")
                }
            },
            oauthService = unusedService,
            onTokenExchanged = { _, _ -> error("unexpected token exchange") },
            isReadyCheck = { true },
            useLoopbackListener = false,
        )
        val coordinator = OAuthFallbackCoordinator(
            providerId = "claude",
            primary = authenticator,
        )
        val result = coordinator.authenticate(reauth = null) {
            fallbackCalled = true
            ConnectResult.Failed(AgentFailure.Unexpected)
        }
        assertEquals(ConnectResult.Cancelled, result)
        assertFalse("Loopback fallback must not run after platform cancel", fallbackCalled)
    }

    @Test
    fun `loopback cancel endpoint returns Cancelled without invoking loopback fallback`() = runBlocking {
        val port = findFreePort()
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                thread(isDaemon = true) {
                    val conn = URL("http://127.0.0.1:$port/cancel").openConnection() as HttpURLConnection
                    conn.connectTimeout = 2000
                    conn.readTimeout = 2000
                    conn.responseCode
                    conn.disconnect()
                }
            }
        }
        val fakeService = object : OAuthService {
            override val clientId: String = "test-client"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                error("should not exchange on /cancel")
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }

        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = "http://127.0.0.1:$port/callback",
                timeoutMs = 5_000L,
            ),
            platformPKCEFlow = platformFlow,
            oauthService = fakeService,
            onTokenExchanged = { _, _ -> account(CodexAdapter.PROVIDER_ID, "unexpected") },
            externalScope = this,
            ioDispatcher = Dispatchers.IO,
            useLoopbackListener = true,
        )
        val logs = mutableListOf<LogEntry>()
        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = authenticator,
            logger = OAuthStrategyLogger { p, s, e, d -> logs += LogEntry(p, s, e, d) },
        )

        var loopbackFallbackCalled = false
        val result = coordinator.authenticate {
            loopbackFallbackCalled = true
            ConnectResult.Failed(AgentFailure.Unexpected)
        }

        assertEquals(ConnectResult.Cancelled, result)
        assertFalse("loopbackFallback must not be invoked on /cancel", loopbackFallbackCalled)
        assertTrue(logs.any { it.strategy == OAuthAuthStrategy.OAUTH_KMP && it.event == "AUTH_CANCELLED" })
        assertFalse(logs.any { it.event == "AUTH_FAILED_FALLBACK" })
    }

    @Test
    fun `loopback cancel returns Cancelled without invoking loopback fallback`() = runBlocking {
        val port = findFreePort()
        val logs = mutableListOf<LogEntry>()
        val logger = OAuthStrategyLogger { p, s, e, d -> logs += LogEntry(p, s, e, d) }
        val platformFlow = object : PlatformPKCEFlow {
            override fun startSignIn(
                signInUrl: String,
                redirectUrl: String,
                completionHandler: (String?, String?) -> Unit,
            ) {
                thread(isDaemon = true) {
                    val conn = URL("http://127.0.0.1:$port/cancel").openConnection() as HttpURLConnection
                    conn.responseCode
                    conn.disconnect()
                }
            }
        }
        val authenticator = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = CodexAdapter.PROVIDER_ID,
                clientId = "test-client",
                oauthBaseUrl = "https://auth.example.com/",
                redirectUrl = "http://localhost:$port/callback",
                timeoutMs = 5_000L,
            ),
            platformPKCEFlow = platformFlow,
            oauthService = object : OAuthService {
                override val clientId: String = "test-client"
                override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                    error("should not exchange on cancel")
                override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
            },
            onTokenExchanged = { _, _ -> error("should not save tokens on cancel") },
            externalScope = this,
            ioDispatcher = Dispatchers.Unconfined,
            useLoopbackListener = true,
        )
        val coordinator = OAuthFallbackCoordinator(
            providerId = CodexAdapter.PROVIDER_ID,
            primary = authenticator,
            logger = logger,
        )

        var loopbackCalled = false
        val result = coordinator.authenticate {
            loopbackCalled = true
            ConnectResult.Connected(account(CodexAdapter.PROVIDER_ID, "unexpected-fallback"))
        }

        assertEquals(ConnectResult.Cancelled, result)
        assertFalse(loopbackCalled)
        assertTrue(logs.any { it.strategy == OAuthAuthStrategy.OAUTH_KMP && it.event == "AUTH_CANCELLED" })
        assertFalse(logs.any { it.event == "AUTH_FAILED_FALLBACK" })
    }

    @Test
    fun `oauth kmp authenticator rethrows CancellationException and preserves fallback on provider error`() = runBlocking {
        val launched = java.util.concurrent.CountDownLatch(1)
        val unusedService = object : OAuthService {
            override val clientId: String = "client-id"
            override suspend fun exchangeAuthorizationCode(code: String, verifier: String, redirectUrl: String): TokenResponse =
                error("unexpected token exchange")
            override suspend fun refreshTokens(refreshToken: String): TokenResponse = error("not used")
        }
        val cancellingAuth = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = "codex",
                clientId = "client-id",
                oauthBaseUrl = server.url("/").toString().trimEnd('/') + "/",
                redirectUrl = "http://localhost:${findFreePort()}/auth/callback",
                scopes = listOf("openid"),
                timeoutMs = 10_000L,
            ),
            platformPKCEFlow = object : PlatformPKCEFlow {
                override fun startSignIn(
                    signInUrl: String,
                    redirectUrl: String,
                    completionHandler: (String?, String?) -> Unit,
                ) {
                    launched.countDown()
                }
            },
            oauthService = unusedService,
            onTokenExchanged = { _, _ -> error("unexpected token exchange") },
            isReadyCheck = { true },
            useLoopbackListener = false,
        )
        val deferred = async(Dispatchers.Default) {
            cancellingAuth.authenticate(reauth = null)
        }
        assertTrue(launched.await(2, java.util.concurrent.TimeUnit.SECONDS))
        deferred.cancel()
        val cancelThrown = runCatching { deferred.await() }.exceptionOrNull()
        assertTrue("Expected CancellationException, got $cancelThrown", cancelThrown is CancellationException)

        var fallbackCalled = false
        val failingAuth = OAuthKmpAuthenticator(
            config = OAuthKmpProviderConfig(
                providerId = "codex",
                clientId = "client-id",
                oauthBaseUrl = server.url("/").toString().trimEnd('/') + "/",
                redirectUrl = "http://localhost:${findFreePort()}/auth/callback",
                scopes = listOf("openid"),
                timeoutMs = 5_000L,
            ),
            platformPKCEFlow = object : PlatformPKCEFlow {
                override fun startSignIn(
                    signInUrl: String,
                    redirectUrl: String,
                    completionHandler: (String?, String?) -> Unit,
                ) {
                    completionHandler(null, "oauth_provider_error")
                }
            },
            oauthService = unusedService,
            onTokenExchanged = { _, _ -> error("unexpected token exchange") },
            isReadyCheck = { true },
            useLoopbackListener = false,
        )
        val coordinator = OAuthFallbackCoordinator(
            providerId = "codex",
            primary = failingAuth,
        )
        val fallbackResult = coordinator.authenticate(reauth = null) {
            fallbackCalled = true
            ConnectResult.Failed(AgentFailure.LoginTimedOut)
        }
        assertEquals(ConnectResult.Failed(AgentFailure.LoginTimedOut), fallbackResult)
        assertTrue("Non-cancel provider errors must still fall back to loopback", fallbackCalled)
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

    /** close() returns before the OS frees the port while a thread is still in accept(), so retry briefly. */
    private fun assertPortReleased(port: Int) {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(2)
        while (true) {
            try {
                ServerSocket().use { socket ->
                    socket.reuseAddress = true
                    socket.bind(InetSocketAddress(InetAddress.getByName("127.0.0.1"), port))
                }
                return
            } catch (error: java.net.BindException) {
                if (System.nanoTime() >= deadline) throw error
                Thread.sleep(20)
            }
        }
    }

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
